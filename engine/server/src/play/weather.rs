//! Rain, snow and thunderstorms. How long they last and what they do is written from Minecraft's wiki.

use std::path::PathBuf;

use frost_net::{Nbt, Writer};
use frost_world::{AIR, Fluid};
use glam::DVec3;

use super::World;
use super::survive::Harm;
use crate::grow::upto;
use crate::land::random::Random;
use crate::place::beside;
use crate::save::{self, compound};

const FILE: &str = "data/minecraft/weather.dat";
/// Ticks between two rains or storms, and how long they last, at least and at most.
const PAUSE: [i32; 2] = [12_000, 180_000];
const RAIN: [i32; 2] = [12_000, 24_000];
const STORM: [i32; 2] = [3_600, 15_600];
/// For how many ticks a lightning can be seen.
const FLASH: u8 = 10;

fn between(random: &mut Random, [least, most]: [i32; 2]) -> i32 {
    least + upto(random, most - least)
}

/// Something that comes and goes by itself, and the ticks until it changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Turn {
    on: bool,
    left: i32,
}

impl Turn {
    fn tick(&mut self, lasts: [i32; 2], random: &mut Random) {
        // A new world, or the end.
        if self.left > 0 {
            self.left -= 1;
            self.on ^= self.left == 0;
        }
        if self.left <= 0 {
            self.left = between(random, if self.on { lasts } else { PAUSE });
        }
    }
}

#[derive(Debug, Default)]
pub struct Weather {
    rain: Turn,
    /// A storm needs rain too.
    storm: Turn,
    /// Ticks for which a command keeps the sky clear.
    clear: i32,
    /// How strong rain and storm are, 0 to 1. They need five seconds to come or go.
    pub levels: [f32; 2],
    bolts: Vec<(i32, u8)>,
}

impl Weather {
    fn tick(&mut self, random: &mut Random) {
        if self.clear > 0 {
            self.clear -= 1;
        } else {
            self.rain.tick(RAIN, random);
            self.storm.tick(STORM, random);
        }
        for (level, on) in self.levels.iter_mut().zip([self.rain.on, self.rain.on && self.storm.on]) {
            *level = (*level + if on { 0.01 } else { -0.01 }).clamp(0.0, 1.0);
        }
    }

    pub fn is_raining(&self) -> bool {
        self.levels[0] > 0.2
    }

    fn storms(&self) -> bool {
        self.levels[1] > 0.9
    }

    /// How much darker it is for creatures: a little in rain, like in the evening in a storm.
    pub fn darkness(&self) -> i32 {
        if self.storms() { 10 } else { (self.levels[0] * 3.0) as i32 }
    }

    /// `None` if there is no such weather.
    fn set(&mut self, kind: &str, ticks: Option<i32>, random: &mut Random) -> Option<()> {
        let mut time = |usual| ticks.unwrap_or_else(|| between(random, usual));
        let still = Turn::default();
        (self.clear, self.rain, self.storm) = match kind {
            "clear" => (time(PAUSE), still, still),
            "rain" => (0, Turn { on: true, left: time(RAIN) }, Turn { on: false, left: time(PAUSE) }),
            "thunder" => {
                let left = time(STORM);
                (0, Turn { on: true, left }, Turn { on: true, left })
            }
            _ => return None,
        };
        Some(())
    }

    pub fn read(folder: &std::path::Path) -> Result<Self, String> {
        let file = save::read(&folder.join(FILE))?;
        let Some(data) = file.as_ref().and_then(|f| f.get("data")) else { return Ok(Self::default()) };
        let int = |key| save::number(key, data).unwrap_or(0) as i32;
        let turn = |on, left| Turn { on: int(on) != 0, left: int(left) };
        let (rain, storm) = (turn("raining", "rain_time"), turn("thundering", "thunder_time"));
        let levels = [rain.on, rain.on && storm.on].map(|on| f32::from(u8::from(on)));
        Ok(Self { rain, storm, clear: int("clear_weather_time"), levels, bolts: Vec::new() })
    }

    pub fn save(&self, folder: &std::path::Path) -> (PathBuf, Nbt) {
        let data = compound([
            ("raining", Nbt::Int(self.rain.on.into())),
            ("rain_time", Nbt::Int(self.rain.left.into())),
            ("thundering", Nbt::Int(self.storm.on.into())),
            ("thunder_time", Nbt::Int(self.storm.left.into())),
            ("clear_weather_time", Nbt::Int(self.clear.into())),
        ]);
        (folder.join(FILE), compound([("DataVersion", Nbt::Int(save::DATA_VERSION)), ("data", data)]))
    }
}

impl World {
    pub(super) fn show_weather(&self) {
        let Some(player) = &self.player else { return };
        for (event, level) in [7, 8].into_iter().zip(self.weather.levels) {
            player.send(&Writer::packet(40).u8(event).f32(level));
        }
    }

    pub(super) fn set_weather(&mut self, kind: &str, seconds: Option<i32>) -> bool {
        self.weather.set(kind, seconds.map(|s| s.saturating_mul(20)), &mut self.ways.random).is_some()
    }

    /// Whether rain, not snow, falls on this place.
    pub(super) fn rains_on(&self, [x, y, z]: [i32; 3]) -> bool {
        self.weather.is_raining()
            && self.map.light([x, y, z])[0] == 15
            && self.top(x, z).is_some_and(|top| top <= y + 1)
            && !self.works.grower.is_cold(self.biome([x, y, z]) as u16, y)
            && self.works.grower.is_wet(self.biome([x, y, z]) as u16)
    }

    pub(super) fn turn_weather(&mut self) {
        let before = self.weather.levels;
        self.weather.tick(&mut self.ways.random);
        if self.weather.levels != before {
            self.show_weather();
        }
        self.weather.bolts.iter_mut().for_each(|b| b.1 -= 1);
        let over: Vec<i32> = self.weather.bolts.iter().filter(|b| b.1 == 0).map(|b| b.0).collect();
        self.weather.bolts.retain(|b| b.1 > 0);
        self.forget(&over);
        let Some(center) = self.player.as_ref().map(|p| super::chunk_of(p.position)) else { return };
        let near = |p: &[i32; 2]| (p[0] - center[0]).abs().max((p[1] - center[1]).abs()) <= super::growing::REACH;
        let chunks: Vec<[i32; 2]> = self.map.positions().filter(near).collect();
        for chunk in chunks {
            let storms = self.weather.storms() && self.ways.random.below(100_000) == 0;
            let freezes = self.ways.random.below(16) == 0;
            if !storms && !freezes {
                continue;
            }
            let [x, z] = chunk.map(|v| v * 16 + upto(&mut self.ways.random, 15));
            let Some(y) = self.top(x, z) else { continue };
            if freezes {
                self.freeze([x, y, z]);
            }
            if storms && self.rains_on([x, y, z]) {
                self.strike_down([x, y, z]);
            }
        }
    }

    /// Ice on the water, and snow on the ground while it falls. `pos` is the first free place.
    fn freeze(&mut self, pos: [i32; 3]) {
        let (biome, below) = (self.biome(pos) as u16, beside(pos, 0));
        if !self.works.grower.is_cold(biome, pos[1]) || self.map.light(pos)[1] >= 10 {
            return;
        }
        let table = &self.facts.table;
        let is_water = |state: u16| state == self.nature.source(Fluid::Water);
        let state = |pos| self.map.block(pos).unwrap_or(AIR);
        let there = state(below);
        let named = |name| table.read_state(name).unwrap_or(AIR);
        if is_water(there) {
            // It begins at the shore.
            if (2..6).any(|side| !is_water(state(beside(below, side)))) {
                self.change(&[(below, named("ice"))]);
            }
        } else if self.weather.is_raining() && self.works.grower.is_wet(biome) && state(pos) == AIR {
            let snow = named("snow");
            if self.nature.stands(&self.facts, &|p| self.map.block(p), pos, snow) {
                let white = table.with(there, "snowy", "true");
                self.change(&[(pos, snow), (below, white)]);
            }
        }
    }

    /// A lightning. It harms everything within three blocks.
    // shortcut: no fire, no charged creepers and nothing that turns into something else, until this server has them.
    fn strike_down(&mut self, pos: [i32; 3]) {
        let Some(kind) = self.facts.number("entity_type", "lightning_bolt") else { return };
        self.last_id = self.last_id.wrapping_add(1).max(2);
        let id = self.last_id;
        let at = super::middle(pos);
        if let Some(player) = &self.player {
            let mut own = [0; 16];
            own[..4].copy_from_slice(&id.to_be_bytes());
            let packet = Writer::packet(1).var(id).raw(&own).var(kind).vec3(at).packed_vec3([0.0; 3]);
            player.send(&packet.raw(&[0; 3]).var(0));
        }
        self.weather.bolts.push((id, FLASH));
        let is_near = |place: DVec3| {
            let away = place - DVec3::from(at);
            away.x.abs().max(away.z.abs()) <= 3.0 && (-3.0..9.0).contains(&away.y)
        };
        for i in 0..self.creatures.len() {
            if is_near(self.creatures[i].body.position) && self.strike(i, Harm::Fire, 5.0, None) {
                self.creatures[i].burning = self.creatures[i].burning.max(160);
            }
        }
        if self.survives() && self.player.as_ref().is_some_and(|p| is_near(p.position.into())) {
            self.hurt(Harm::Fire, 5.0);
            if let Some(player) = &mut self.player {
                player.body.burning = player.body.burning.max(160);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_comes_and_goes_and_is_kept() {
        let (mut random, mut weather) = (Random::new(1), Weather::default());
        let mut wet = 0;
        for _ in 0..2_000_000 {
            weather.tick(&mut random);
            wet += u32::from(weather.is_raining());
        }
        // 18,000 of 114,000 ticks on average, over about 17 rains.
        assert!((150_000..550_000).contains(&wet), "{wet}");

        assert_eq!(weather.set("hail", None, &mut random), None);
        weather.set("thunder", Some(200), &mut random).unwrap();
        (0..150).for_each(|_| weather.tick(&mut random));
        assert_eq!((weather.levels, weather.darkness()), ([1.0; 2], 10));

        let folder = std::env::temp_dir().join(format!("frost-weather-{}", std::process::id()));
        let (path, nbt) = weather.save(&folder);
        save::write(&path, &nbt).unwrap();
        let read = Weather::read(&folder).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!((read.rain, read.storm, read.clear, read.levels), (weather.rain, weather.storm, 0, [1.0; 2]));

        weather.set("clear", Some(1000), &mut random).unwrap();
        (0..500).for_each(|_| weather.tick(&mut random));
        assert_eq!((weather.levels, weather.darkness()), ([0.0; 2], 0));
    }
}
