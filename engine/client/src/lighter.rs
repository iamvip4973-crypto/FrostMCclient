//! Light mode for shader packs: which settings are tried, and how fast the game is with them. Everything is measured in the
//! player's own world, because what a pack costs cannot be told from the name of a graphics card.

use std::time::{Duration, Instant};

/// Frames in a second that light mode looks for. Trying stops at the first settings that reach it.
pub const WANTED: f32 = 40.0;
/// With fewer than these the player is told that the pack is too much.
pub const TOO_FEW: f32 = 30.0;

/// What is tried: one of the pack's own profiles, or what the player had, and a part of the screen's pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Rung {
    pub profile: Option<String>,
    pub resolution: f32,
}

/// From the best looking to the fastest.
#[derive(Debug)]
pub struct Ladder {
    rungs: Vec<Rung>,
    /// Frames in a second for those that have been tried.
    rates: Vec<Option<f32>>,
    at: usize,
    wanted: f32,
}

impl Ladder {
    /// `profiles` from the lightest on, as packs write them. `now` is the one that fits what the player has set.
    pub fn new(profiles: &[String], now: Option<&str>, resolution: f32, wanted: f32) -> Self {
        let rung = |profile: Option<&String>, resolution| Rung { profile: profile.cloned(), resolution };
        let mut rungs = vec![rung(None, resolution)];
        rungs.extend([0.85, 0.7].into_iter().filter(|r| *r < resolution).map(|r| rung(None, r)));
        // Own settings are on no list. The lighter half of the profiles is most likely faster.
        let below = profiles.iter().position(|p| Some(p.as_str()) == now).unwrap_or(profiles.len() / 2);
        let low = resolution.min(0.7);
        rungs.extend(profiles[..below].iter().rev().map(|p| rung(Some(p), low)));
        if low > 0.5 {
            rungs.push(Rung { resolution: 0.5, ..rungs[rungs.len() - 1].clone() });
        }
        Self { rates: vec![None; rungs.len()], rungs, at: 0, wanted }
    }

    pub fn rung(&self) -> &Rung {
        &self.rungs[self.at]
    }

    /// How fast the one that is tried is. Goes to the next one, or to the best one and gives how fast that is.
    pub fn next(&mut self, rate: f32) -> Option<f32> {
        self.rates[self.at] = Some(rate);
        let tried = self.rung().clone();
        if rate < self.wanted && self.at + 1 < self.rungs.len() {
            self.at += 1;
            // Fewer pixels cannot make it faster than by their number, so this one would be tried for nothing.
            let hopeless = |r: &Rung| rate * (tried.resolution / r.resolution).powi(2) < self.wanted;
            while self.at + 1 < self.rungs.len() && self.rungs[self.at].profile == tried.profile && hopeless(self.rung()) {
                self.at += 1;
            }
            return None;
        }
        let mut best = (0, 0.0);
        for (i, rate) in self.rates.iter().enumerate().filter_map(|(i, r)| Some((i, (*r)?))) {
            // The better looking one stays if it is nearly as fast.
            if best.1 < self.wanted && rate > best.1 * 1.05 {
                best = (i, rate);
            }
        }
        self.at = best.0;
        Some(best.1)
    }

    /// Whether the best is what the player had.
    pub fn is_first(&self) -> bool {
        self.at == 0
    }

    pub fn first_rate(&self) -> f32 {
        self.rates[0].unwrap_or_default()
    }
}

/// Measures frames in a second while nothing else slows the game down.
#[derive(Debug)]
pub struct Gauge {
    since: Instant,
    last: Option<Instant>,
    calm: Duration,
    frames: u32,
}

impl Default for Gauge {
    fn default() -> Self {
        Self { since: Instant::now(), last: None, calm: Duration::ZERO, frames: 0 }
    }
}

impl Gauge {
    const SETTLE: Duration = Duration::from_secs(1);
    const MEASURE: Duration = Duration::from_secs(2);

    /// One more frame. `calm` if no terrain is being built. Gives an answer after three calm seconds.
    pub fn frame(&mut self, now: Instant, calm: bool) -> Option<f32> {
        let passed = self.last.replace(now).map_or(Duration::ZERO, |last| now - last);
        if !calm {
            return None;
        }
        self.calm += passed;
        if self.calm <= Self::SETTLE {
            return None;
        }
        self.frames += 1;
        let measured = self.calm - Self::SETTLE;
        (measured >= Self::MEASURE).then(|| self.frames as f32 / measured.as_secs_f32())
    }

    pub fn age(&self) -> Duration {
        self.since.elapsed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tries until the end with a made up computer.
    fn climb(mut ladder: Ladder, speed: impl Fn(&Rung) -> f32) -> (Rung, f32) {
        loop {
            if let Some(rate) = ladder.next(speed(ladder.rung())) {
                return (ladder.rung().clone(), rate);
            }
        }
    }

    #[test]
    fn the_best_looking_that_is_fast_enough_wins() {
        let profiles = ["LOW", "MEDIUM", "HIGH"].map(str::to_owned);
        let ladder = || Ladder::new(&profiles, Some("HIGH"), 1.0, WANTED);
        let had = |resolution| Rung { profile: None, resolution };
        assert_eq!(climb(ladder(), |_| 55.0), (had(1.0), 55.0));
        assert_eq!(climb(ladder(), |r| 30.0 / r.resolution.powi(2)).0, had(0.85));
        let slow = |r: &Rung| if r.profile.as_deref() == Some("LOW") { 20.0 } else { 7.0 } / r.resolution;
        assert_eq!(climb(ladder(), slow), (Rung { profile: Some("LOW".into()), resolution: 0.5 }, 40.0));
        // Where nothing helps, everything stays.
        assert_eq!(climb(ladder(), |_| 12.0), (had(1.0), 12.0));
        assert_eq!(climb(Ladder::new(&[], None, 0.4, WANTED), |_| 9.0), (had(0.4), 9.0));
    }

    #[test]
    fn frames_count_only_while_it_is_calm() {
        let (mut gauge, start) = (Gauge::default(), Instant::now());
        let rate = (0..200u32).find_map(|i| gauge.frame(start + Duration::from_millis(50) * i, i >= 20));
        assert!((rate.unwrap() - 20.0).abs() < 1.0);
    }
}
