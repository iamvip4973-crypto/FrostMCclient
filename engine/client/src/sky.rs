//! Colours of sky, fog and light. Minecraft describes them as data: a base value from the dimension or the biome, changed
//! by timelines over the day. The server sends all of it, so data packs work too.

use std::collections::HashMap;

use frost_net::Nbt;
use glam::Vec4;

/// How a timeline changes the value it finds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Modifier {
    Replace,
    Multiply,
    Maximum,
}

#[derive(Debug)]
struct Track {
    period: f32,
    modifier: Modifier,
    /// Tick and value, by tick.
    frames: Vec<(f32, Vec4)>,
    /// Control points of a curve between the frames.
    bezier: Option<[f32; 4]>,
}

impl Track {
    fn read(timeline: &Nbt, track: &Nbt) -> Option<Self> {
        let mut frames: Vec<_> = track
            .get("keyframes")?
            .list()
            .iter()
            .filter_map(|f| Some((f.get("ticks")?.float()? as f32, value(f.get("value")?)?)))
            .collect();
        frames.sort_by(|a, b| a.0.total_cmp(&b.0));
        let modifier = match track.get("modifier").and_then(Nbt::str) {
            Some("multiply") => Modifier::Multiply,
            Some("maximum") => Modifier::Maximum,
            _ => Modifier::Replace,
        };
        let curve = track.get("ease").and_then(|e| e.get("cubic_bezier")).map(Nbt::list);
        let bezier = curve.and_then(|c| c.iter().filter_map(Nbt::float).map(|v| v as f32).collect::<Vec<_>>().try_into().ok());
        let period = timeline.get("period_ticks").and_then(Nbt::float).unwrap_or(f64::from(f32::MAX)) as f32;
        (!frames.is_empty()).then_some(Self { period, modifier, frames, bezier })
    }

    fn at(&self, ticks: i64, partial: f32) -> Vec4 {
        let now = ticks.rem_euclid(self.period as i64) as f32 + partial;
        // Two frames at the same tick are a jump: what comes after it starts with the second.
        let next = self.frames.partition_point(|f| f.0 <= now);
        let (start, from) = self.frames[(next + self.frames.len() - 1) % self.frames.len()];
        let (end, to) = self.frames[next % self.frames.len()];
        let length = (end - start).rem_euclid(self.period);
        let length = if length == 0.0 { self.period } else { length };
        let progress = (now - start).rem_euclid(self.period) / length;
        from.lerp(to, self.bezier.map_or(progress, |curve| ease(curve, progress)))
    }
}

/// The height of a curve from (0, 0) to (1, 1) at `x`.
fn ease([x1, y1, x2, y2]: [f32; 4], x: f32) -> f32 {
    let along = |a: f32, b: f32, t: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let middle = (low + high) / 2.0;
        *(if along(x1, x2, middle) < x { &mut low } else { &mut high }) = middle;
    }
    along(y1, y2, low)
}

/// `#rrggbb`, `#aarrggbb` or a number, as red, green, blue, alpha.
fn value(nbt: &Nbt) -> Option<Vec4> {
    let Some(text) = nbt.str() else {
        return Some(Vec4::splat(nbt.float()? as f32));
    };
    let digits = text.strip_prefix('#')?;
    let mut bytes = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    if digits.len() <= 6 {
        bytes[0] = 255;
    }
    let [a, r, g, b] = bytes.map(|v| f32::from(v) / 255.0);
    Some(Vec4::new(r, g, b, a))
}

pub fn color(nbt: &Nbt) -> Option<[u8; 3]> {
    if let Some(number) = nbt.int().filter(|_| nbt.str().is_none()) {
        let [_, r, g, b] = (number as u32).to_be_bytes();
        return Some([r, g, b]);
    }
    let v = value(nbt)?;
    Some([v.x, v.y, v.z].map(|v| (v * 255.0).round() as u8))
}

/// The timelines and base values of a dimension.
#[derive(Debug, Default)]
pub struct Environment {
    base: HashMap<String, Vec4>,
    tracks: Vec<(String, Track)>,
}

fn attributes(source: &Nbt) -> impl Iterator<Item = (String, Vec4)> + '_ {
    let entries = if let Some(Nbt::Compound(entries)) = source.get("attributes") { &entries[..] } else { &[] };
    entries.iter().filter_map(|(key, v)| Some((key.trim_start_matches("minecraft:").to_owned(), value(v)?)))
}

impl Environment {
    /// `timelines` are the ones this dimension uses.
    pub fn new<'a>(dimension: &Nbt, timelines: impl Iterator<Item = &'a Nbt>) -> Self {
        let mut tracks = Vec::new();
        for timeline in timelines {
            if let Some(Nbt::Compound(entries)) = timeline.get("tracks") {
                for (key, track) in entries.iter().filter(|(key, _)| key.contains("visual/")) {
                    tracks.extend(Track::read(timeline, track).map(|t| (key.trim_start_matches("minecraft:").to_owned(), t)));
                }
            }
        }
        Self { base: attributes(dimension).collect(), tracks }
    }

    /// The value of an attribute such as `visual/sky_color` at a time. `biome` replaces the dimension's value.
    pub fn get(&self, name: &str, biome: Option<Vec4>, default: Vec4, ticks: i64, partial: f32) -> Vec4 {
        let mut value = biome.or_else(|| self.base.get(name).copied()).unwrap_or(default);
        for (_, track) in self.tracks.iter().filter(|(key, _)| key == name) {
            let change = track.at(ticks, partial);
            value = match track.modifier {
                Modifier::Replace => change,
                Modifier::Multiply => value * change,
                Modifier::Maximum => value.max(change),
            };
        }
        value
    }
}

/// The attributes that a biome sets itself.
pub fn biome_attributes(biome: &Nbt) -> HashMap<String, Vec4> {
    attributes(biome).collect()
}

/// Today, as Minecraft's files write it. Chests look different at Christmas.
pub fn month_and_day() -> String {
    let [_, month, day, ..] = crate::system::now();
    format!("{month:02}-{day:02}")
}

/// Month and day of a day since the start of 1970.
#[cfg(any(test, not(windows)))]
pub fn date(mut day: u64) -> [u64; 3] {
    for year in 1970.. {
        let leap = u64::from(year % 4 == 0 && (year % 100 != 0 || year % 400 == 0));
        if day >= 365 + leap {
            day -= 365 + leap;
            continue;
        }
        for (month, length) in [31, 28 + leap, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31].into_iter().enumerate() {
            if day < length {
                return [year, month as u64 + 1, day + 1];
            }
            day -= length;
        }
    }
    [1970, 1, 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_know_leap_years() {
        assert_eq!(date(0), [1970, 1, 1]);
        assert_eq!(date(11016), [2000, 2, 29]);
        assert_eq!(date(20812), [2026, 12, 25]);
    }

    fn compound(entries: &[(&str, Nbt)]) -> Nbt {
        Nbt::Compound(entries.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect())
    }

    #[test]
    fn timelines_wrap_around_midnight_and_multiply() {
        let frame = |ticks, v| compound(&[("ticks", Nbt::Int(ticks)), ("value", Nbt::Float(v))]);
        let track = compound(&[
            ("modifier", Nbt::String("multiply".into())),
            ("keyframes", Nbt::List(vec![frame(1000, 1.0), frame(23000, 0.5)])),
        ]);
        let timeline = compound(&[("period_ticks", Nbt::Int(24000)), ("tracks", compound(&[("minecraft:visual/light", track)]))]);
        let dimension = compound(&[("attributes", compound(&[("minecraft:visual/light", Nbt::Float(0.8))]))]);
        let environment = Environment::new(&dimension, [&timeline].into_iter());
        let at = |ticks| environment.get("visual/light", None, Vec4::ONE, ticks, 0.0).x;
        for (ticks, wanted) in [(1000, 0.8), (12000, 0.6), (23000, 0.4), (24000, 0.6), (48000, 0.6)] {
            assert!((at(ticks) - wanted).abs() < 1e-4, "{ticks}: {}", at(ticks));
        }
    }

    #[test]
    fn a_jump_starts_with_its_second_value() {
        let frames = vec![(6000.0, Vec4::splat(360.0)), (6000.0, Vec4::splat(0.0))];
        let track = Track { period: 24000.0, modifier: Modifier::Replace, frames, bezier: None };
        assert_eq!(track.at(6000, 0.0).x, 0.0);
        assert_eq!(track.at(18000, 0.0).x, 180.0);
        assert_eq!(color(&Nbt::String("#78a7ff".into())), Some([0x78, 0xA7, 0xFF]));
    }
}
