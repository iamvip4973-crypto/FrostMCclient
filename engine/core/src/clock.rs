//! Fixed-step clock: turns uneven frame times into a steady number of ticks.

use std::time::{Duration, Instant};

use crate::{Engine, TICKS_PER_SECOND};

/// After a long stall the game skips ahead instead of running hundreds of ticks at once.
pub const MAX_TICKS_PER_FRAME: u32 = 10;

pub struct FixedStep {
    step: Duration,
    pending: Duration,
}

impl FixedStep {
    pub fn new(ticks_per_second: u32) -> Self {
        Self { step: Duration::from_secs(1) / ticks_per_second, pending: Duration::ZERO }
    }

    /// Adds elapsed time and returns how many ticks are due now.
    pub fn advance(&mut self, elapsed: Duration) -> u32 {
        self.pending += elapsed;
        let due = (self.pending.as_nanos() / self.step.as_nanos()) as u64;
        if due > u64::from(MAX_TICKS_PER_FRAME) {
            self.pending = Duration::ZERO;
            return MAX_TICKS_PER_FRAME;
        }
        self.pending -= self.step * due as u32;
        due as u32
    }

    /// How far the current frame lies between two ticks, 0.0 to 1.0, for interpolation.
    pub fn alpha(&self) -> f64 {
        self.pending.as_secs_f64() / self.step.as_secs_f64()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LoopReport {
    pub ticks: u64,
    pub frames: u64,
    pub elapsed: Duration,
}

/// Runs the engine in real time. `frame` is where rendering would go: it sees the state and the
/// interpolation factor, and is called once per iteration no matter how many ticks ran.
pub fn run(engine: &mut Engine, duration: Duration, mut frame: impl FnMut(&mut Engine, f64)) -> LoopReport {
    let mut clock = FixedStep::new(TICKS_PER_SECOND);
    let start = Instant::now();
    let first_tick = engine.tick_count();
    let mut last = start;
    let mut frames = 0;
    while start.elapsed() < duration {
        let now = Instant::now();
        for _ in 0..clock.advance(now - last) {
            engine.tick();
        }
        last = now;
        frame(engine, clock.alpha());
        frames += 1;
        // shortcut: sleeps instead of vsync, replace when a window exists (N1).
        std::thread::sleep(Duration::from_millis(1));
    }
    LoopReport { ticks: engine.tick_count() - first_tick, frames, elapsed: start.elapsed() }
}
