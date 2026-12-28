//! What the data files say about numbers, conditions, blocks and places, in a form that is quick to use.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use frost_world::Fluid;
use serde_json::Value;

use super::area::Area;
use super::feature::{Feature, Placed};
use super::{Grower, SEA};
use crate::facts::{Facts, short};
use crate::land::noise::Noise;
use crate::land::random::Random;
use crate::land::rules::Rules;
use crate::place::{NAMES, beside};

/// Whether a block belongs to something, by its number.
pub type Set = Arc<[bool]>;

/// A number that is drawn anew each time.
pub enum Num {
    Is(f64),
    /// Whole numbers, both ends included.
    Even(f64, f64),
    /// Up to the second, which is not included.
    Part(f64, f64),
    /// The most in the middle, over a width that is all the same.
    Hill(f64, f64, f64),
    Low(i32, i32),
    VeryLow(i32, i32, i32),
    Among(Vec<(Num, u32)>),
    Within(Box<Num>, f64, f64),
    /// Middle, how far around it, and the ends.
    Bell(f64, f64, f64, f64),
}

/// Up to `most`, which is included.
pub fn upto(random: &mut Random, most: i32) -> i32 {
    if most <= 0 { 0 } else { random.below(most as u32 + 1) as i32 }
}

pub fn chance(random: &mut Random, part: f32) -> bool {
    random.float() < part
}

impl Num {
    pub fn int(&self, random: &mut Random) -> i32 {
        match self {
            Self::Even(low, high) => *low as i32 + upto(random, (high - low) as i32),
            Self::Hill(low, high, flat) => {
                let wide = (high - low) as i32;
                let slope = ((wide - *flat as i32) / 2).max(0);
                *low as i32 + upto(random, wide - slope) + upto(random, slope)
            }
            Self::Low(low, high) => {
                let most = upto(random, high - low);
                low + upto(random, most)
            }
            Self::VeryLow(low, high, inner) => {
                let most = inner + upto(random, high - low - inner);
                let most = upto(random, most);
                low + upto(random, most)
            }
            Self::Among(all) => pick(random, all, |a| a.1).map_or(0, |a| a.0.int(random)),
            Self::Within(from, low, high) => from.int(random).clamp(*low as i32, *high as i32),
            _ => self.float(random).round() as i32,
        }
    }

    pub fn float(&self, random: &mut Random) -> f64 {
        match self {
            Self::Is(v) => *v,
            Self::Part(low, high) => low + (high - low) * random.double(),
            Self::Hill(low, high, flat) if high - low < 8.0 => {
                let slope = (high - low - flat) / 2.0;
                low + random.double() * (high - low - slope) + random.double() * slope
            }
            Self::Within(from, low, high) => from.float(random).clamp(*low, *high),
            Self::Bell(middle, wide, low, high) => {
                // Box and Muller.
                let (a, b) = (1.0 - random.double(), random.double());
                let normal = (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos();
                (middle + wide * normal).clamp(*low, *high)
            }
            _ => self.int(random).into(),
        }
    }
}

/// One of several things of different weight.
pub fn pick<'a, T>(random: &mut Random, all: &'a [T], weight: impl Fn(&T) -> u32) -> Option<&'a T> {
    let total: u32 = all.iter().map(&weight).sum();
    let mut left = if total == 0 { return None } else { random.below(total) };
    all.iter().find(|one| {
        let own = weight(one);
        let found = left < own;
        left = left.saturating_sub(own);
        found
    })
}

#[derive(Clone, Copy, PartialEq)]
pub enum Top {
    Any,
    /// Ground, also below water.
    Floor,
    /// Ground or water.
    Motion,
    MotionBare,
}

pub enum Test {
    Yes,
    Blocks(Set, [i32; 3]),
    Fluid(Fluid, bool, [i32; 3]),
    Solid([i32; 3]),
    Sturdy(usize, [i32; 3]),
    Survives(u16, [i32; 3]),
    Replaceable([i32; 3]),
    Heights(i32, i32),
    Below(Top),
    Inside([i32; 3]),
    Volume(Box<Test>, [i32; 3], [i32; 3]),
    All(Vec<Test>),
    Any(Vec<Test>),
    Not(Box<Test>),
}

pub fn moved(pos: [i32; 3], by: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|i| pos[i] + by[i])
}

impl Test {
    pub fn holds(&self, g: &Grower, area: &Area, pos: [i32; 3]) -> bool {
        let table = &g.facts.table;
        let at = |by: &[i32; 3]| area.at(moved(pos, *by));
        match self {
            Self::Yes => true,
            Self::Blocks(set, by) => at(by).is_some_and(|s| set[usize::from(table.state(s).block)]),
            Self::Fluid(fluid, source, by) => at(by).is_some_and(|s| {
                let state = table.state(s);
                state.fluid == *fluid && (!source || state.fluid_amount == 8)
            }),
            Self::Solid(by) => at(by).is_some_and(|s| !table.collision(s).is_empty()),
            Self::Sturdy(side, by) => at(by).is_some_and(|s| table.is_full(s, *side)),
            Self::Survives(state, by) => g.stands(area, moved(pos, *by), *state),
            Self::Replaceable(by) => at(by).is_some_and(|s| table.state(s).is(frost_world::flags::REPLACEABLE)),
            Self::Heights(low, high) => (*low..=*high).contains(&pos[1]),
            Self::Below(top) => pos[1] < area.top(g, *top, [pos[0], pos[2]]),
            Self::Inside(by) => at(by).is_some(),
            Self::Volume(test, low, high) => {
                let all = (low[0]..=high[0])
                    .flat_map(|x| (low[1]..=high[1]).flat_map(move |y| (low[2]..=high[2]).map(move |z| [x, y, z])));
                all.into_iter().all(|by| test.holds(g, area, moved(pos, by)))
            }
            Self::All(all) => all.iter().all(|t| t.holds(g, area, pos)),
            Self::Any(all) => all.iter().any(|t| t.holds(g, area, pos)),
            Self::Not(test) => !test.holds(g, area, pos),
        }
    }
}

/// Where the block comes from that is put somewhere.
pub enum Source {
    Is(u16),
    Among(Vec<(u16, u32)>),
    /// The first whose condition holds, or the last, if there is one.
    Rules(Vec<(Test, Source)>, Option<Box<Source>>),
    /// A property gets a number.
    Counted(Num, String, Box<Source>),
    Noise(Box<Noise>, f64, Vec<u16>),
    /// Few of the first kinds or many of the second, by a noise.
    Threshold {
        noise: Box<Noise>,
        scale: f64,
        level: f64,
        low: Vec<u16>,
        high: Vec<u16>,
        high_chance: f32,
        usual: u16,
    },
    /// To one side, or along any axis.
    Turned(Box<Source>, Option<usize>),
}

impl Source {
    pub fn get(&self, g: &Grower, area: &Area, pos: [i32; 3], random: &mut Random) -> Option<u16> {
        let along = |noise: &Noise, scale: f64| {
            noise.at([f64::from(pos[0]) * scale, f64::from(pos[1]) * scale, f64::from(pos[2]) * scale])
        };
        Some(match self {
            Self::Is(state) => *state,
            Self::Among(all) => pick(random, all, |a| a.1)?.0,
            Self::Rules(rules, last) => {
                let found = rules.iter().find(|r| r.0.holds(g, area, pos)).map(|r| &r.1).or(last.as_deref());
                return found?.get(g, area, pos, random);
            }
            Self::Counted(num, property, source) => {
                let state = source.get(g, area, pos, random)?;
                g.facts.table.with(state, property, &num.int(random).to_string())
            }
            Self::Noise(noise, scale, states) => {
                let part = (along(noise, *scale).clamp(-0.9999, 0.9999) + 1.0) / 2.0;
                states[(part * states.len() as f64) as usize]
            }
            Self::Threshold { noise, scale, level, low, high, high_chance, usual } => {
                if along(noise, *scale) < *level {
                    low[random.below(low.len() as u32) as usize]
                } else if chance(random, *high_chance) {
                    high[random.below(high.len() as u32) as usize]
                } else {
                    *usual
                }
            }
            Self::Turned(source, side) => {
                let state = source.get(g, area, pos, random)?;
                match side {
                    Some(side) => g.facts.table.with(state, "facing", NAMES[*side]),
                    None => g.facts.table.with(state, "axis", ["x", "y", "z"][random.below(3) as usize]),
                }
            }
        })
    }
}

/// One step from a chunk to the places where something grows.
pub enum Way {
    Count(Num),
    Rarity(u32),
    Chance(f32),
    Square,
    Height(Num),
    Top(Top),
    /// Down or up until a condition holds, as long as another one does.
    Scan {
        side: usize,
        steps: i32,
        until: Test,
        through: Option<Test>,
    },
    Only(Test),
    By([Num; 3]),
    NoiseCount {
        ratio: f64,
        scale: f64,
        more: f64,
    },
    NoiseLevel {
        level: f64,
        below: i32,
        above: i32,
    },
    Depth(i32),
    FromTop(Top, i32, i32),
    Biome,
    OneOf(Vec<Way>),
    Box {
        wide: Num,
        high: Num,
        edges: bool,
        inside: bool,
    },
}

/// Reads all of it once at the start.
pub struct Files<'a> {
    pub rules: &'a Rules,
    pub facts: &'a Facts,
    pub heights: [i32; 2],
    /// Kinds of features that Frost does not know.
    pub unknown: RefCell<BTreeSet<String>>,
    pub known: RefCell<HashMap<String, Arc<Placed>>>,
}

pub fn kind(form: &Value) -> &str {
    short(form["type"].as_str().or(form["predicate_type"].as_str()).unwrap_or(""))
}

pub fn number(form: &Value, key: &str) -> f64 {
    form[key].as_f64().unwrap_or(0.0)
}

fn offset(form: &Value) -> [i32; 3] {
    std::array::from_fn(|i| form["offset"][i].as_i64().unwrap_or(0) as i32)
}

fn list(form: &Value) -> &[Value] {
    form.as_array().map_or(std::slice::from_ref(form), Vec::as_slice)
}

type Read<T> = Result<T, String>;

impl Files<'_> {
    /// A height as a number or from one of the ends of the world.
    fn anchor(&self, form: &Value) -> Option<f64> {
        let [low, high] = self.heights.map(f64::from);
        let at = |key: &str| form[key].as_f64();
        form.as_f64()
            .or_else(|| at("absolute"))
            .or_else(|| Some(low + at("above_bottom")?))
            .or_else(|| Some(high - 1.0 - at("below_top")?))
            .or_else(|| Some(f64::from(SEA) + at("relative_to_sea_level")?))
    }

    pub fn num(&self, form: &Value) -> Read<Num> {
        if let Some(fixed) = self.anchor(form) {
            return Ok(Num::Is(fixed));
        }
        let end = |keys: [&str; 2]| {
            let found = keys.iter().find_map(|k| self.anchor(&form[*k]));
            found.ok_or_else(|| format!("a number without {}: {form}", keys[0]))
        };
        let (low, high) = (|| end(["min_inclusive", "min"]), || end(["max_inclusive", "max"]));
        Ok(match kind(form) {
            "uniform" | "" => match form["max_exclusive"].as_f64() {
                Some(high) => Num::Part(low()?, high),
                None => Num::Even(low()?, high()?),
            },
            "trapezoid" => Num::Hill(low()?, high()?, number(form, "plateau")),
            "biased_to_bottom" => Num::Low(low()? as i32, high()? as i32),
            "very_biased_to_bottom" => Num::VeryLow(low()? as i32, high()? as i32, form["inner"].as_i64().unwrap_or(1) as i32),
            "weighted_list" => {
                let one = |e: &Value| Ok((self.num(&e["data"])?, e["weight"].as_u64().unwrap_or(1) as u32));
                Num::Among(list(&form["distribution"]).iter().map(one).collect::<Read<_>>()?)
            }
            "clamped" => Num::Within(Box::new(self.num(&form["source"])?), low()?, high()?),
            "clamped_normal" => Num::Bell(number(form, "mean"), number(form, "deviation"), low()?, high()?),
            other => return Err(format!("the unknown kind of number {other}")),
        })
    }

    /// From names, tags with `#`, or a list of both.
    pub fn set(&self, form: &Value) -> Set {
        let names: Vec<&str> = list(form).iter().filter_map(Value::as_str).collect();
        let is = |name: &str| {
            names.iter().any(|n| match n.strip_prefix('#') {
                Some(tag) => self.facts.tagged("block", short(tag), name),
                None => short(n) == name,
            })
        };
        self.facts.table.blocks.iter().map(|b| is(&b.name)).collect()
    }

    pub fn tag(&self, name: &str) -> Set {
        self.set(&Value::String(format!("#{name}")))
    }

    pub fn state(&self, form: &Value) -> Read<u16> {
        let unknown = || format!("the unknown block {form}");
        if let Some(name) = form.as_str() {
            return self.facts.table.read_state(name).ok_or_else(unknown);
        }
        let pairs = form["properties"].as_object().into_iter().flatten();
        let pairs: Vec<_> = pairs.filter_map(|(k, v)| Some(format!("{k}={}", v.as_str()?))).collect();
        let name = form["id"].as_str().ok_or_else(unknown)?;
        self.facts.table.read_state(&format!("{name}[{}]", pairs.join(","))).ok_or_else(unknown)
    }

    pub fn test(&self, form: &Value) -> Read<Test> {
        let by = offset(form);
        let side = |key: &str| NAMES.iter().position(|n| form[key] == *n).unwrap_or(1);
        let all = |key: &str| list(&form[key]).iter().map(|t| self.test(t)).collect::<Read<Vec<_>>>();
        let many = || if form["predicates"].is_null() { all("rules") } else { all("predicates") };
        let point = |key: &str| std::array::from_fn(|i| form[key][i].as_i64().unwrap_or(0) as i32);
        Ok(match kind(form) {
            "true" | "always_true" => Test::Yes,
            "matching_blocks" => Test::Blocks(self.set(&form["blocks"]), by),
            "block_match" => Test::Blocks(self.set(&form["block"]), by),
            "matching_block_tag" | "tag_match" => Test::Blocks(self.tag(short(form["tag"].as_str().unwrap_or(""))), by),
            "matching_fluids" => {
                let lava = list(&form["fluids"]).iter().any(|f| f.as_str().is_some_and(|f| f.contains("lava")));
                let source = form["state"]["source"] == "true";
                Test::Fluid(if lava { Fluid::Lava } else { Fluid::Water }, source, by)
            }
            "solid" => Test::Solid(by),
            "has_sturdy_face" => Test::Sturdy(side("direction"), by),
            "would_survive" => Test::Survives(self.state(&form["state"])?, by),
            "replaceable" => Test::Replaceable(by),
            "height_range" | "height_match" => {
                let end = |key: &str, other: f64| self.anchor(&form[key]).unwrap_or(other) as i32;
                Test::Heights(end("min_inclusive", -4096.0), end("max_inclusive", 4096.0))
            }
            "below_heightmap" => Test::Below(self.top(&form["heightmap"])),
            "inside_world_bounds" => Test::Inside(by),
            "volume_match" => Test::Volume(Box::new(self.test(&form["match"])?), point("min"), point("max")),
            "all_of" => Test::All(many()?),
            "any_of" => Test::Any(many()?),
            "not" => Test::Not(Box::new(self.test(&form["predicate"])?)),
            other => return Err(format!("the unknown condition {other}")),
        })
    }

    fn top(&self, form: &Value) -> Top {
        match form.as_str().unwrap_or("") {
            "OCEAN_FLOOR" | "OCEAN_FLOOR_WG" => Top::Floor,
            "MOTION_BLOCKING" => Top::Motion,
            "MOTION_BLOCKING_NO_LEAVES" => Top::MotionBare,
            _ => Top::Any,
        }
    }

    fn noise(&self, form: &Value) -> Read<Box<Noise>> {
        // The seed stands in the file, so that these are the same in every world.
        let family = Random::new(form["seed"].as_i64().unwrap_or(0)).fork();
        Noise::new(&family, "blocks", &form["noise"]).map(Box::new).ok_or_else(|| "a noise that cannot be read".into())
    }

    pub fn source(&self, form: &Value) -> Read<Source> {
        if let Some(name) = form.as_str()
            && let Ok(more) = self.rules.read("worldgen/block_state_provider", name)
        {
            return self.source(&more);
        }
        let states = |key: &str| list(&form[key]).iter().map(|s| self.state(s)).collect::<Read<Vec<_>>>();
        Ok(match kind(form) {
            "" => Source::Is(self.state(form)?),
            "weighted" => {
                let one = |e: &Value| Ok((self.state(&e["data"])?, e["weight"].as_u64().unwrap_or(1) as u32));
                Source::Among(list(&form["entries"]).iter().map(one).collect::<Read<_>>()?)
            }
            "random_block" => {
                let set = self.set(&form["blocks"]);
                let all = self.facts.table.blocks.iter().zip(set.iter()).filter(|(_, is)| **is);
                Source::Among(all.map(|(block, _)| (block.usual, 1)).collect())
            }
            "rule_based" => {
                let one = |r: &Value| Ok((self.test(&r["if_true"])?, self.source(&r["then"])?));
                let last = &form["fallback"];
                let last = if last.is_null() { None } else { Some(Box::new(self.source(last)?)) };
                Source::Rules(list(&form["rules"]).iter().map(one).collect::<Read<_>>()?, last)
            }
            "randomized_int" => {
                let property = form["property"].as_str().unwrap_or("").to_owned();
                Source::Counted(self.num(&form["values"])?, property, Box::new(self.source(&form["source"])?))
            }
            // shortcut: the second, slower noise that chooses among the kinds is left out. It only changes where which flowers are.
            "noise" | "dual_noise" => Source::Noise(self.noise(form)?, number(form, "scale"), states("states")?),
            "noise_threshold" => Source::Threshold {
                noise: self.noise(form)?,
                scale: number(form, "scale"),
                level: number(form, "threshold"),
                low: states("low_states")?,
                high: states("high_states")?,
                high_chance: number(form, "high_chance") as f32,
                usual: self.state(&form["default_state"])?,
            },
            "rotated" => {
                let side = NAMES.iter().position(|n| form["direction"] == *n);
                Source::Turned(Box::new(self.source(&form["state"])?), side)
            }
            other => return Err(format!("the unknown source of blocks {other}")),
        })
    }

    pub fn way(&self, form: &Value) -> Read<Way> {
        let num = |key: &str| self.num(&form[key]);
        Ok(match kind(form) {
            "count" => Way::Count(num("count")?),
            "rarity_filter" => Way::Rarity(form["chance"].as_u64().unwrap_or(1).max(1) as u32),
            "random_chance" => Way::Chance(number(form, "chance") as f32),
            "in_square" => Way::Square,
            "height_range" => Way::Height(num("height")?),
            "heightmap" => Way::Top(self.top(&form["heightmap"])),
            "environment_scan" => Way::Scan {
                side: usize::from(form["direction_of_search"] == "up"),
                steps: form["max_steps"].as_i64().unwrap_or(1) as i32,
                until: self.test(&form["target_condition"])?,
                through: form.get("allowed_search_condition").map(|t| self.test(t)).transpose()?,
            },
            "block_predicate_filter" => Way::Only(self.test(&form["predicate"])?),
            "offset" => Way::By([num("x")?, num("y")?, num("z")?]),
            "noise_based_count" => Way::NoiseCount {
                ratio: number(form, "noise_to_count_ratio"),
                scale: 1.0 / number(form, "noise_factor").max(1.0),
                more: number(form, "noise_offset"),
            },
            "noise_threshold_count" => Way::NoiseLevel {
                level: number(form, "noise_level"),
                below: number(form, "below_noise") as i32,
                above: number(form, "above_noise") as i32,
            },
            "surface_water_depth_filter" => Way::Depth(number(form, "max_water_depth") as i32),
            "surface_relative_threshold_filter" => {
                let end = |key: &str, other: i64| form[key].as_i64().unwrap_or(other) as i32;
                Way::FromTop(self.top(&form["heightmap"]), end("min_inclusive", -4096), end("max_inclusive", 4096))
            }
            "biome" => Way::Biome,
            "randomly_selected" => Way::OneOf(list(&form["placements"]).iter().map(|w| self.way(w)).collect::<Read<_>>()?),
            "cuboid" => Way::Box {
                wide: num("xz_size")?,
                high: num("y_size")?,
                edges: form["include_edges"] != false,
                inside: form["include_interior"] != false,
            },
            other => return Err(format!("the unknown way to a place {other}")),
        })
    }

    /// A thing with its ways to a place: by name, or written out.
    pub fn placed(&self, form: &Value) -> Read<Arc<Placed>> {
        let Some(name) = form.as_str().map(short) else {
            if form.get("placement").is_none() {
                return Ok(Arc::new(Placed { ways: Vec::new(), feature: self.feature(form)? }));
            }
            let ways = list(&form["placement"]).iter().map(|w| self.way(w)).collect::<Read<_>>()?;
            let feature = &form["feature"];
            let feature = match feature.as_str() {
                Some(name) => self.feature(&self.rules.read("worldgen/feature", name)?)?,
                None => self.feature(feature)?,
            };
            return Ok(Arc::new(Placed { ways, feature }));
        };
        if let Some(known) = self.known.borrow().get(name) {
            return Ok(Arc::clone(known));
        }
        let read = self.rules.read("worldgen/placed_feature", name).or_else(|_| self.rules.read("worldgen/feature", name))?;
        let placed = self.placed(&read).map_err(|e| format!("{name}: {e}"))?;
        self.known.borrow_mut().insert(name.to_owned(), Arc::clone(&placed));
        Ok(placed)
    }

    fn feature(&self, form: &Value) -> Read<Feature> {
        Feature::read(self, form)
    }

    pub fn many(&self, form: &Value) -> Read<Vec<Arc<Placed>>> {
        list(form).iter().map(|f| self.placed(f)).collect()
    }
}

impl Placed {
    /// Goes all ways from a place and lets it grow at each end. Whether it did anywhere.
    pub fn grow(&self, g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random) -> bool {
        self.go(g, area, 0, pos, random)
    }

    fn go(&self, g: &Grower, area: &mut Area, step: usize, pos: [i32; 3], random: &mut Random) -> bool {
        let Some(way) = self.ways.get(step) else { return self.feature.grow(g, area, pos, random) };
        self.along(way, g, area, step + 1, pos, random)
    }

    fn along(&self, way: &Way, g: &Grower, area: &mut Area, next: usize, pos: [i32; 3], random: &mut Random) -> bool {
        let [x, y, z] = pos;
        let mut times = |count: i32, random: &mut Random| {
            let mut any = false;
            for _ in 0..count {
                any |= self.go(g, area, next, pos, random);
            }
            any
        };
        let noise = |scale: f64| g.noise.at([f64::from(x) * scale, 0.0, f64::from(z) * scale]);
        let to = match way {
            Way::Count(num) => {
                let count = num.int(random);
                return times(count, random);
            }
            Way::NoiseCount { ratio, scale, more } => return times(((noise(*scale) + more) * ratio).ceil() as i32, random),
            Way::NoiseLevel { level, below, above } => {
                return times(if noise(1.0 / 200.0) < *level { *below } else { *above }, random);
            }
            Way::Rarity(one_in) => (random.below(*one_in) == 0).then_some(pos),
            Way::Chance(part) => chance(random, *part).then_some(pos),
            Way::Square => Some([x + random.below(16) as i32, y, z + random.below(16) as i32]),
            Way::Height(num) => Some([x, num.int(random), z]),
            Way::Top(top) => Some([x, area.top(g, *top, [x, z]), z]).filter(|p| p[1] > g.heights[0]),
            Way::Scan { side, steps, until, through } => {
                let mut at = pos;
                let through = |area: &Area, at| through.as_ref().is_none_or(|t| t.holds(g, area, at));
                let mut left = *steps;
                loop {
                    if !through(area, at) {
                        break None;
                    }
                    if until.holds(g, area, at) {
                        break Some(at);
                    }
                    at = beside(at, *side);
                    left -= 1;
                    if left <= 0 {
                        break (until.holds(g, area, at)).then_some(at);
                    }
                }
            }
            Way::Only(test) => test.holds(g, area, pos).then_some(pos),
            Way::By(by) => Some(moved(pos, std::array::from_fn(|i| by[i].int(random)))),
            Way::Depth(most) => (area.top(g, Top::Any, [x, z]) - area.top(g, Top::Floor, [x, z]) <= *most).then_some(pos),
            Way::FromTop(top, low, high) => {
                let top = area.top(g, *top, [x, z]);
                (top.saturating_add(*low)..=top.saturating_add(*high)).contains(&y).then_some(pos)
            }
            Way::Biome => g.belongs(area, pos).then_some(pos),
            Way::OneOf(ways) => {
                let one = &ways[random.below(ways.len() as u32) as usize];
                return self.along(one, g, area, next, pos, random);
            }
            Way::Box { wide, high, edges, inside } => {
                let size = [wide.int(random), high.int(random), wide.int(random)];
                let mut any = false;
                for i in 0..size.iter().product() {
                    let by = [i % size[0], i / size[0] % size[1], i / size[0] / size[1]];
                    let ends = (0..3).filter(|k| by[*k] == 0 || by[*k] == size[*k] - 1).count();
                    if (ends > 0 || *inside) && (ends < 2 || *edges) {
                        any |= self.go(g, area, next, moved(pos, by), random);
                    }
                }
                return any;
            }
        };
        to.is_some_and(|to| self.go(g, area, next, to, random))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_stay_between_their_ends_and_reach_them() {
        let mut random = Random::new(7);
        let mut ends = |num: Num| {
            let all: Vec<i32> = (0..4000).map(|_| num.int(&mut random)).collect();
            [*all.iter().min().unwrap(), *all.iter().max().unwrap()]
        };
        assert_eq!(ends(Num::Even(-2.0, 3.0)), [-2, 3]);
        assert_eq!(ends(Num::Hill(-4.0, 4.0, 0.0)), [-4, 4]);
        assert_eq!(ends(Num::Hill(0.0, 0.0, 0.0)), [0, 0]);
        assert_eq!(ends(Num::Low(1, 3)), [1, 3]);
        assert_eq!(ends(Num::Among(vec![(Num::Is(2.0), 1), (Num::Is(9.0), 3)])), [2, 9]);
        assert_eq!(ends(Num::Within(Box::new(Num::Even(0.0, 9.0)), 3.0, 5.0)), [3, 5]);
    }

    #[test]
    fn what_weighs_nothing_is_never_picked() {
        let mut random = Random::new(1);
        assert!((0..500).all(|_| pick(&mut random, &[(1, 0), (2, 5), (3, 0)], |a| a.1).unwrap().0 == 2));
        assert!(pick(&mut random, &[(1, 0)], |a| a.1).is_none());
    }
}
