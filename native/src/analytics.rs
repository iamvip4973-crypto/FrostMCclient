//! Frame time analytics over a sliding window. Pure Rust, no JNI types.
//!
//! The method is documented in `docs/PERFORMANCE.md`. The Java twin is
//! `JavaFrameAnalytics`; both must return **bit-identical** results, so keep the order of
//! the floating point operations the same when you change one of them.

use std::fmt;

/// Number of values [`FrameWindow::compute`] writes. Part of the JNI contract.
pub const FIELD_COUNT: usize = 14;
/// Longest accepted frame. The Java recorder treats anything longer as an interruption.
pub const MAX_FRAME_NANOS: i64 = 60_000_000_000;
/// Upper limits for a window, so a wrong argument cannot ask for unbounded memory.
pub const MAX_CAPACITY: usize = 1 << 20;
pub const MAX_WINDOW_NANOS: i64 = 3_600_000_000_000;

/// A frame is a stutter when it takes more than this many times the recent frame time...
const STUTTER_FACTOR: f64 = 2.0;
/// ...and is also longer than it by this much (half a refresh of a 60 Hz screen).
const STUTTER_MIN_EXTRA_NANOS: f64 = 8_000_000.0;
/// Weight of one frame in the moving reference, and the most one frame may count.
const REFERENCE_WEIGHT: f64 = 1.0 / 16.0;
const REFERENCE_CLAMP: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalyticsError {
    Capacity,
    Window,
    Sample(i64),
    Memory,
}

impl fmt::Display for AnalyticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capacity => write!(f, "window capacity must be 1 to {MAX_CAPACITY} frames"),
            Self::Window => write!(f, "window length must be 1 to {MAX_WINDOW_NANOS} ns"),
            Self::Sample(value) => write!(f, "frame time {value} ns is out of range"),
            Self::Memory => write!(f, "not enough memory for the frame window"),
        }
    }
}

impl std::error::Error for AnalyticsError {}

/// The most recent frames: at most `capacity` of them and about `window_nanos` of time.
/// All memory is allocated in [`FrameWindow::new`]; later calls never allocate.
#[derive(Debug)]
pub struct FrameWindow {
    /// Ring buffer; `start` is the oldest frame.
    ring: Vec<i64>,
    start: usize,
    len: usize,
    covered: i64,
    window_nanos: i64,
    sorted: Vec<i64>,
}

impl FrameWindow {
    pub fn new(capacity: usize, window_nanos: i64) -> Result<Self, AnalyticsError> {
        if !(1..=MAX_CAPACITY).contains(&capacity) {
            return Err(AnalyticsError::Capacity);
        }
        if !(1..=MAX_WINDOW_NANOS).contains(&window_nanos) {
            return Err(AnalyticsError::Window);
        }
        let mut ring = Vec::new();
        let mut sorted = Vec::new();
        // try_reserve: a plain allocation failure would abort the whole game.
        ring.try_reserve_exact(capacity)
            .and_then(|()| sorted.try_reserve_exact(capacity))
            .map_err(|_| AnalyticsError::Memory)?;
        ring.resize(capacity, 0);
        Ok(Self {
            ring,
            start: 0,
            len: 0,
            covered: 0,
            window_nanos,
            sorted,
        })
    }

    /// Adds frame times in the order they happened. Checks all of them before adding any.
    pub fn add(&mut self, frames: &[i64]) -> Result<(), AnalyticsError> {
        if let Some(&bad) = frames
            .iter()
            .find(|frame| !(1..=MAX_FRAME_NANOS).contains(*frame))
        {
            return Err(AnalyticsError::Sample(bad));
        }
        for &frame in frames {
            if self.len == self.ring.len() {
                self.drop_oldest();
            }
            let end = (self.start + self.len) % self.ring.len();
            self.ring[end] = frame;
            self.len += 1;
            self.covered += frame;
            while self.covered > self.window_nanos && self.len > 1 {
                self.drop_oldest();
            }
        }
        Ok(())
    }

    fn drop_oldest(&mut self) {
        self.covered -= self.ring[self.start];
        self.start = (self.start + 1) % self.ring.len();
        self.len -= 1;
    }

    pub fn reset(&mut self) {
        self.start = 0;
        self.len = 0;
        self.covered = 0;
    }

    /// Statistics of the current window, in the order of `FrameStats.of(double[])` in Java.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // frame times and counts are far below 2^53
    pub fn compute(&mut self) -> [f64; FIELD_COUNT] {
        let mut out = [f64::NAN; FIELD_COUNT];
        let n = self.len;
        out[0] = n as f64;
        out[1] = self.covered as f64;
        out[12] = 0.0;
        out[13] = 0.0;
        if n == 0 {
            return out;
        }

        let first = (self.ring.len() - self.start).min(n);
        let older = &self.ring[self.start..self.start + first];
        let newer = &self.ring[..n - first];
        self.sorted.clear();
        self.sorted.extend_from_slice(older);
        self.sorted.extend_from_slice(newer);
        self.sorted.sort_unstable();
        let sorted = &self.sorted;

        let mean = self.covered as f64 / n as f64;
        let median = percentile(sorted, 500);
        out[2] = mean;
        out[3] = sorted[0] as f64;
        out[4] = sorted[n - 1] as f64;
        out[5] = median;
        out[6] = percentile(sorted, 950);
        out[7] = percentile(sorted, 990);
        out[8] = percentile(sorted, 999);
        out[9] = slowest_mean(sorted, 100);
        out[10] = slowest_mean(sorted, 1000);

        let mut squares = 0.0;
        let mut reference = median;
        let mut stutters = 0_u32;
        let mut stutter_nanos = 0_i64;
        let mut in_stutter = false;
        for &frame in older.iter().chain(newer) {
            let time = frame as f64;
            let difference = time - mean;
            squares += difference * difference;

            let slow =
                time > reference * STUTTER_FACTOR && time > reference + STUTTER_MIN_EXTRA_NANOS;
            if slow {
                stutter_nanos += frame;
                if !in_stutter {
                    stutters += 1;
                }
            }
            in_stutter = slow;
            reference += (time.min(reference * REFERENCE_CLAMP) - reference) * REFERENCE_WEIGHT;
        }
        out[11] = squares / n as f64;
        out[12] = f64::from(stutters);
        out[13] = stutter_nanos as f64;
        out
    }
}

/// Nearest-rank percentile: the smallest value that at least `permille`/1000 of all values
/// do not exceed.
#[allow(clippy::cast_precision_loss)]
fn percentile(sorted: &[i64], permille: usize) -> f64 {
    sorted[(sorted.len() * permille).div_ceil(1000) - 1] as f64
}

/// Mean of the slowest 1/`part` of the frames, or NaN with fewer than `part` frames.
#[allow(clippy::cast_precision_loss)]
fn slowest_mean(sorted: &[i64], part: usize) -> f64 {
    if sorted.len() < part {
        return f64::NAN;
    }
    let count = sorted.len().div_ceil(part);
    let sum: i64 = sorted[sorted.len() - count..].iter().sum();
    sum as f64 / count as f64
}

#[cfg(test)]
#[allow(clippy::float_cmp)] // the results are exact by design
mod tests {
    use super::*;

    const MS: i64 = 1_000_000;

    fn stats(frames: &[i64]) -> [f64; FIELD_COUNT] {
        let mut window = FrameWindow::new(10_000, MAX_WINDOW_NANOS).unwrap();
        window.add(frames).unwrap();
        window.compute()
    }

    #[test]
    fn empty_window_has_no_numbers() {
        let out = stats(&[]);
        assert_eq!((out[0], out[1], out[12], out[13]), (0.0, 0.0, 0.0, 0.0));
        assert!(out[2..12].iter().all(|value| value.is_nan()));
    }

    #[test]
    fn known_values() {
        // 1 to 100 in a mixed order.
        let frames: Vec<i64> = (0..100).map(|i| (i * 37) % 100 + 1).collect();
        let out = stats(&frames);
        assert_eq!(out[0], 100.0);
        assert_eq!(out[1], 5050.0);
        assert_eq!(out[2], 50.5);
        assert_eq!((out[3], out[4]), (1.0, 100.0));
        assert_eq!((out[5], out[6], out[7], out[8]), (50.0, 95.0, 99.0, 100.0));
        assert_eq!(out[9], 100.0, "slowest 1% of 100 frames is one frame");
        assert!(out[10].is_nan(), "0.1% low needs 1000 frames");
        assert!((out[11] - 833.25).abs() < 1e-9);
    }

    #[test]
    fn lows_average_the_slowest_frames() {
        let mut frames = vec![10 * MS; 1980];
        frames.extend([20 * MS; 18]);
        frames.extend([50 * MS, 70 * MS]);
        let out = stats(&frames);
        assert_eq!(out[9], (18.0 * 20.0 + 50.0 + 70.0) / 20.0 * 1e6);
        assert_eq!(out[10], 60.0e6);
    }

    #[test]
    fn stutters_are_counted_as_events() {
        let mut frames = vec![10 * MS; 100];
        frames[20] = 60 * MS; // one event
        frames[60] = 60 * MS; // one event of two frames
        frames[61] = 60 * MS;
        frames[90] = 17 * MS; // slow, but less than twice as slow
        let out = stats(&frames);
        assert_eq!(out[12], 2.0);
        assert_eq!(out[13], 180.0e6);

        // Doubling from 1 to 3 ms is not something a person can see.
        let mut fast = vec![MS; 100];
        fast[50] = 3 * MS;
        assert_eq!(stats(&fast)[12], 0.0);
    }

    #[test]
    fn lasting_change_of_speed_is_one_event() {
        let mut frames = vec![2 * MS; 500];
        frames.extend([17 * MS; 500]);
        assert_eq!(stats(&frames)[12], 1.0);
    }

    #[test]
    fn window_is_bounded_by_count_and_time() {
        let mut window = FrameWindow::new(4, MAX_WINDOW_NANOS).unwrap();
        window.add(&[1, 2, 3, 4, 5, 6]).unwrap();
        let out = window.compute();
        assert_eq!((out[0], out[1], out[3]), (4.0, 18.0, 3.0));

        let mut window = FrameWindow::new(100, 10).unwrap();
        window.add(&[4, 4, 4]).unwrap();
        assert_eq!(window.compute()[0], 2.0);
        window.add(&[50]).unwrap();
        assert_eq!(window.compute()[0], 1.0, "the newest frame always stays");
        window.reset();
        assert_eq!(window.compute()[0], 0.0);
    }

    #[test]
    fn rejects_bad_input_without_changing_the_window() {
        assert_eq!(
            FrameWindow::new(0, 1).unwrap_err(),
            AnalyticsError::Capacity
        );
        assert!(FrameWindow::new(MAX_CAPACITY + 1, 1).is_err());
        assert_eq!(FrameWindow::new(1, 0).unwrap_err(), AnalyticsError::Window);
        let mut window = FrameWindow::new(8, 1000).unwrap();
        for bad in [0, -1, i64::MIN, i64::MAX, MAX_FRAME_NANOS + 1] {
            assert_eq!(window.add(&[5, bad]), Err(AnalyticsError::Sample(bad)));
        }
        assert_eq!(window.compute()[0], 0.0);
    }
}
