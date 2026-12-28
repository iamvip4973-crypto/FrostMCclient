//! What is built on the land and under it: villages and all else that is joined from plans. What there is, how often and in
//! which biomes is said by the data files of the player's own Minecraft, and the plans lie there too. Where exactly
//! something stands is our own, so it is elsewhere than in Minecraft's world with the same seed.

mod drawn;
mod join;
mod lone;
mod plan;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use frost_net::Nbt;
use frost_world::{Blocks, Chunk, Fluid};
use serde_json::Value;

use self::plan::{Change, Plan, turned_place, turned_size, turned_state};
use crate::facts::{Facts, short};
use crate::grow::{Last, Placed, chance, pick, upto};
use crate::land::density::Memory;
use crate::land::maker::Maker;
use crate::land::random::{Family, Random};
use crate::land::rules::Rules;

/// How far from its first chunk a building can reach, in chunks, with the ground around it.
const REACH: i32 = 9;
/// How far around a building the ground is changed.
const AROUND: i32 = 12;

/// The lowest and the highest place that belong to it.
pub type Cuboid = [[i32; 3]; 2];

fn meets(a: &Cuboid, b: &Cuboid) -> bool {
    (0..3).all(|i| a[0][i] <= b[1][i] && b[0][i] <= a[1][i])
}

fn holds(a: &Cuboid, b: &Cuboid) -> bool {
    (0..3).all(|i| a[0][i] <= b[0][i] && b[1][i] <= a[1][i])
}

fn cuboid(corner: [i32; 3], size: [i32; 3]) -> Cuboid {
    [corner, std::array::from_fn(|i| corner[i] + size[i] - 1)]
}

/// How the ground goes on around a building.
#[derive(Clone, Copy, PartialEq)]
enum Bend {
    None,
    /// Flat around each house.
    Flat,
    /// A hall with a floor.
    Hall,
    /// Rock on all sides.
    Rock,
}

struct Kind {
    /// Biomes by the numbers of the land.
    biomes: Vec<bool>,
    bend: Bend,
    form: Form,
}

enum Form {
    Joined(join::Form),
    Lone(lone::Lone),
}

/// Buildings that share their places.
struct Set {
    spacing: i32,
    separation: i32,
    /// More of them in the middle of their area than at its sides.
    middle: bool,
    frequency: f32,
    kinds: Vec<(Kind, u32)>,
    /// Not so close to those of another set, in chunks.
    apart: Option<(String, i32)>,
    name: String,
    known: Mutex<Last<Option<Arc<Building>>>>,
}

/// One plan of a piece.
struct Layer {
    plan: Arc<Plan>,
    /// Whether the air of the plan leaves what is there.
    airless: bool,
    changes: Arc<Vec<Change>>,
}

enum Part {
    Layers(Vec<Layer>),
    /// Something that grows, like a tree.
    Grows(Arc<Placed>),
}

struct Piece {
    part: Arc<Part>,
    turns: u8,
    /// Before it was turned.
    size: [i32; 3],
    corner: [i32; 3],
    /// Whether each of its columns follows the land.
    follows: bool,
    /// The first height above the ground around it, if the ground is made even for it.
    floor: Option<i32>,
}

pub struct Building {
    pieces: Vec<Piece>,
    bend: Bend,
    bounds: Cuboid,
}

/// What else a chunk with buildings has.
#[derive(Default)]
pub struct Extra {
    /// What grows there, and where.
    pub grows: Vec<(Arc<Placed>, [i32; 3])>,
    /// Chests with the name of what is in them.
    pub chests: Vec<([i32; 3], String)>,
    /// Cages of monsters, with the kind that they make.
    pub cages: Vec<([i32; 3], String)>,
    pub lives: Vec<Nbt>,
}

pub struct Builder {
    rules: Mutex<Rules>,
    facts: Arc<Facts>,
    heights: [i32; 2],
    family: Family,
    sets: Vec<Set>,
    pools: Mutex<HashMap<String, Arc<join::Pool>>>,
}

impl Kind {
    /// `None` if Frost cannot build it yet.
    fn read(rules: &Rules, facts: &Facts, own: &[String], name: &str) -> Result<Option<Self>, String> {
        let form = rules.read("worldgen/structure", name)?;
        let wish = &form["biomes"];
        let wish: Vec<&str> =
            wish.as_array().map_or(std::slice::from_ref(wish), Vec::as_slice).iter().filter_map(Value::as_str).collect();
        let biomes: Vec<bool> = own.iter().map(|b| wish.iter().any(|w| facts.names("worldgen/biome", w, b))).collect();
        if !biomes.contains(&true) {
            return Ok(None);
        }
        let bend = match form["terrain_adaptation"].as_str().unwrap_or("none") {
            "beard_thin" => Bend::Flat,
            "beard_box" => Bend::Hall,
            "bury" | "encapsulate" => Bend::Rock,
            _ => Bend::None,
        };
        let form = if short(form["type"].as_str().unwrap_or("")) == "jigsaw" {
            Form::Joined(join::Form::read(&form)?)
        } else if let Some(lone) = lone::Lone::read(&form) {
            Form::Lone(lone)
        } else {
            return Ok(None);
        };
        Ok(Some(Self { biomes, bend, form }))
    }
}

impl Set {
    fn read(rules: &Rules, facts: &Facts, own: &[String], name: &str) -> Result<Option<Self>, String> {
        let form = rules.read("worldgen/structure_set", name)?;
        let place = &form["placement"];
        let number = |key: &str, usual: i64| place[key].as_i64().unwrap_or(usual) as i32;
        let mut kinds = Vec::new();
        for one in form["structures"].as_array().into_iter().flatten() {
            let kind = Kind::read(rules, facts, own, one["structure"].as_str().unwrap_or(""))?;
            kinds.extend(kind.map(|k| (k, one["weight"].as_u64().unwrap_or(1) as u32)));
        }
        if kinds.is_empty() || short(place["type"].as_str().unwrap_or("")) != "random_spread" {
            return Ok(None);
        }
        let apart = &place["exclusion_zone"];
        let spacing = number("spacing", 1).max(1);
        Ok(Some(Self {
            spacing,
            separation: number("separation", 0).clamp(0, spacing - 1),
            middle: place["spread_type"] == "triangular",
            frequency: place["frequency"].as_f64().unwrap_or(1.0) as f32,
            kinds,
            apart: apart["other_set"].as_str().map(|o| (short(o).to_owned(), apart["chunk_count"].as_i64().unwrap_or(1) as i32)),
            name: name.to_owned(),
            known: Last::new(300),
        }))
    }

    /// The only chunk of an area of the grid where one may begin.
    fn place(&self, family: &Family, area: [i32; 2]) -> Option<[i32; 2]> {
        let mut random = family.named(&format!("{} {} {}", self.name, area[0], area[1]));
        let free = self.spacing - self.separation - 1;
        let mut by =
            || if self.middle { (upto(&mut random, free) + upto(&mut random, free)) / 2 } else { upto(&mut random, free) };
        let to = [by(), by()];
        chance(&mut random, self.frequency).then_some([0, 1].map(|i| area[i] * self.spacing + to[i]))
    }

    /// All such chunks not further away than `reach`.
    fn places(&self, family: &Family, [x, z]: [i32; 2], reach: i32) -> Vec<[i32; 2]> {
        let areas = |v: i32| (v - reach).div_euclid(self.spacing)..=(v + reach).div_euclid(self.spacing);
        let all = areas(z).flat_map(|az| areas(x).map(move |ax| [ax, az]));
        let near = |p: &[i32; 2]| (p[0] - x).abs().max((p[1] - z).abs()) <= reach;
        all.filter_map(|area| self.place(family, area)).filter(near).collect()
    }
}

impl Builder {
    /// `own` are the biomes of the land by their numbers.
    pub fn new(rules: &Rules, facts: Arc<Facts>, seed: i64, heights: [i32; 2], own: &[String]) -> Result<Self, String> {
        let mut sets = Vec::new();
        for name in rules.list("worldgen/structure_set") {
            sets.extend(Set::read(rules, &facts, own, &name).map_err(|e| format!("{name}: {e}"))?);
        }
        let family = Random::new(seed ^ 0x6275_696C_64FF).fork();
        Ok(Self { rules: Mutex::new(rules.again()?), facts, heights, family, sets, pools: Mutex::default() })
    }

    pub fn build_nothing(&mut self) {
        self.sets.clear();
    }

    /// The names of all sets, for tests and the like.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.sets.iter().map(|s| s.name.as_str())
    }

    /// Where buildings of a set stand not further than `reach` chunks away.
    pub fn find(&self, name: &str, pos: [i32; 2], reach: i32, maker: &Maker, memory: &mut Memory) -> Vec<Cuboid> {
        let Some(set) = self.sets.iter().find(|s| s.name == name) else { return Vec::new() };
        let places = set.places(&self.family, pos, reach);
        places.into_iter().filter_map(|p| Some(self.building(set, p, maker, memory)?.bounds)).collect()
    }

    fn building(&self, set: &Set, pos: [i32; 2], maker: &Maker, memory: &mut Memory) -> Option<Arc<Building>> {
        let known: Arc<OnceLock<_>> = Last::get(&set.known, pos);
        let make = || {
            if let Some((other, reach)) = &set.apart
                && let Some(other) = self.sets.iter().find(|s| s.name == *other)
                && !other.places(&self.family, pos, *reach).is_empty()
            {
                return None;
            }
            let mut random = self.family.named(&format!("{} at {} {}", set.name, pos[0], pos[1]));
            let mut left: Vec<&(Kind, u32)> = set.kinds.iter().collect();
            let ground = &mut join::Ground::new(maker, memory);
            while let Some(kind) = pick(&mut random, &left, |k| k.1).copied() {
                let building = match &kind.0.form {
                    Form::Joined(form) => self.join(&kind.0, form, pos, ground, &mut random),
                    Form::Lone(lone) => self.alone(&kind.0, lone, pos, ground, &mut random).unwrap_or_else(|e| {
                        eprintln!("One of the {} is left out: {e}", set.name);
                        None
                    }),
                };
                if let Some(building) = building {
                    return Some(Arc::new(building));
                }
                left.retain(|k| !std::ptr::eq(*k, kind));
            }
            None
        };
        known.get_or_init(make).clone()
    }

    /// The buildings that change something in a chunk.
    pub fn near(&self, pos: [i32; 2], maker: &Maker, memory: &mut Memory) -> Vec<Arc<Building>> {
        let [low, high] = self.heights;
        let [x, z] = pos.map(|v| v * 16);
        let area = [[x - AROUND, low, z - AROUND], [x + 15 + AROUND, high, z + 15 + AROUND]];
        let mut all = Vec::new();
        for set in &self.sets {
            for place in set.places(&self.family, pos, REACH) {
                all.extend(self.building(set, place, maker, memory).filter(|b| meets(&b.bounds, &area)));
            }
        }
        all
    }

    /// How much denser the ground of a chunk gets, for [`crate::land::maker::Given`].
    pub fn bend(&self, [cx, cz]: [i32; 2], all: &[Arc<Building>]) -> Vec<f32> {
        let [bottom, top] = self.heights;
        let mut bend = Vec::new();
        for building in all.iter().filter(|b| b.bend != Bend::None) {
            for piece in &building.pieces {
                let Some(floor) = piece.floor else { continue };
                let [low, high] = piece.bounds();
                let aside = |v: i32, i: usize| (low[i] - v).max(v - high[i]).max(0);
                let range = |c: i32, i: usize| (low[i] - AROUND).max(c * 16)..(high[i] + AROUND + 1).min(c * 16 + 16);
                for z in range(cz, 2) {
                    for x in range(cx, 0) {
                        let away = f64::from(aside(x, 0).pow(2) + aside(z, 2).pow(2));
                        let inside = away == 0.0;
                        for y in (low[1].min(floor) - AROUND).max(bottom)..(high[1].max(floor) + AROUND + 1).min(top) {
                            let up = f64::from(y - floor) + 0.5;
                            let (height, sign) = match building.bend {
                                // It slopes down to lower land and up to higher land.
                                Bend::Flat => {
                                    let slope = away.sqrt() * 0.4;
                                    if up.abs() < slope {
                                        continue;
                                    }
                                    (up.abs() - slope, -up.signum())
                                }
                                Bend::Hall => (if up < 0.0 { up } else { f64::from(aside(y, 1)) }, -up.signum()),
                                _ => (f64::from(aside(y, 1)), 1.0),
                            };
                            let near = 1.0 - (away + height * height).sqrt() / f64::from(AROUND);
                            if near <= 0.0 {
                                continue;
                            }
                            // Inside of a hall nothing may be left.
                            let much = if inside && building.bend == Bend::Hall && sign < 0.0 { 2.0 } else { near * near };
                            bend.resize(((top - bottom) * 256) as usize, 0.0);
                            bend[((y - bottom) << 8 | (z & 15) << 4 | (x & 15)) as usize] += (sign * much * 0.8) as f32;
                        }
                    }
                }
            }
        }
        bend
    }

    /// Puts what stands in a chunk into its bare land.
    pub fn put(&self, pos: [i32; 2], chunk: &mut Chunk, all: &[Arc<Building>]) -> Extra {
        let mut extra = Extra::default();
        if all.is_empty() {
            return extra;
        }
        let mut work = Work { builder: self, chunk, bottom: self.heights[0], tops: Vec::new() };
        work.tops = (0..256).map(|i| work.top(i & 15, i >> 4)).collect();
        let [x, z] = pos.map(|v| v * 16);
        let area = [[x, self.heights[0], z], [x + 15, self.heights[1] - 1, z + 15]];
        for building in all {
            for piece in building.pieces.iter().filter(|p| meets(&p.reach(), &area)) {
                work.piece(piece, building.bounds[0], &area, &mut extra);
            }
        }
        extra
    }
}

impl Building {
    fn of(mut pieces: Vec<Piece>, bend: Bend) -> Self {
        let mut bounds = pieces[0].bounds();
        for piece in &mut pieces {
            // The ground is only made even for what stands on it.
            let own = piece.bounds();
            piece.floor = piece.floor.filter(|f| !piece.follows && (bend != Bend::Flat || own[0][1] <= *f));
            bounds[0] = std::array::from_fn(|i| bounds[0][i].min(own[0][i]));
            bounds[1] = std::array::from_fn(|i| bounds[1][i].max(own[1][i]));
        }
        Self { pieces, bend, bounds }
    }
}

impl Piece {
    fn bounds(&self) -> Cuboid {
        cuboid(self.corner, turned_size(self.size, self.turns))
    }

    /// Where its blocks can be.
    fn reach(&self) -> Cuboid {
        let [mut low, mut high] = self.bounds();
        if self.follows {
            (low[1], high[1]) = (i32::MIN, i32::MAX);
        }
        [low, high]
    }
}

/// A chunk while something is put into it.
struct Work<'a> {
    builder: &'a Builder,
    chunk: &'a mut Chunk,
    bottom: i32,
    /// The first free height of each column before anything was built.
    tops: Vec<i32>,
}

impl Work<'_> {
    fn top(&self, x: i32, z: i32) -> i32 {
        let count = self.chunk.sections.len() as i32 * 16;
        (0..count).rev().map(|y| y + self.bottom).find(|y| self.at([x, *y, z]) != 0).map_or(self.bottom, |y| y + 1)
    }

    fn at(&self, [x, y, z]: [i32; 3]) -> u16 {
        let y = y - self.bottom;
        let section = usize::try_from(y >> 4).ok().and_then(|i| self.chunk.sections.get(i));
        section.map_or(0, |s| s.blocks.get(Blocks::index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize)))
    }

    fn set(&mut self, [x, y, z]: [i32; 3], state: u16) {
        let y = y - self.bottom;
        if let Some(section) = usize::try_from(y >> 4).ok().and_then(|i| self.chunk.sections.get_mut(i)) {
            let place = Blocks::index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize);
            Arc::make_mut(section).blocks.set(place, state);
        }
    }

    fn piece(&mut self, piece: &Piece, first: [i32; 3], area: &Cuboid, extra: &mut Extra) {
        let layers = match &*piece.part {
            Part::Grows(thing) => {
                if holds(area, &[piece.corner; 2]) {
                    extra.grows.push((Arc::clone(thing), piece.corner));
                }
                return;
            }
            Part::Layers(layers) => layers,
        };
        let (facts, family) = (&self.builder.facts, &self.builder.family);
        let table = &facts.table;
        for layer in layers {
            let plan = &layer.plan;
            // The same for all chunks that the piece is in.
            let mut own = family.at(piece.corner);
            let palette = &plan.palettes[own.below(plan.palettes.len() as u32) as usize];
            let palette: Vec<u16> = palette.iter().map(|s| turned_state(table, *s, piece.turns)).collect();
            let few = few(facts, layer, &palette, &mut own);
            for (i, (at, number, nbt)) in plan.blocks.iter().enumerate() {
                let by = turned_place(*at, plan.size, piece.turns);
                let mut to: [i32; 3] = std::array::from_fn(|i| piece.corner[i] + by[i]);
                if to[0] >> 4 != area[0][0] >> 4 || to[2] >> 4 != area[0][2] >> 4 {
                    continue;
                }
                if piece.follows {
                    to[1] = self.tops[((to[2] & 15) << 4 | to[0] & 15) as usize] - 1 + by[1];
                }
                let mut state = palette[usize::from(*number)];
                let name = table.block(state).name.as_str();
                if ["structure_void", "structure_block"].contains(&name) || layer.airless && state == 0 {
                    continue;
                }
                let mut random = family.at(to);
                let there = self.at(to);
                let far = (0..3).map(|k| (to[k] - first[k]).abs()).sum();
                let changed = layer.changes.iter().try_fold(state, |s, c| c.apply(facts, s, there, far, &mut random));
                let Some(changed) = changed else { continue };
                state = few.get(&i).copied().unwrap_or(changed);
                if table.state(there).fluid == Fluid::Water && table.property(state, "waterlogged") == Some("false") {
                    state = table.with(state, "waterlogged", "true");
                }
                self.set(to, state);
                if let Some(loot) = nbt.as_ref().and_then(|n| n.get("LootTable")?.str()) {
                    extra.chests.push((to, short(loot).to_owned()));
                }
                if let Some(kind) = nbt.as_ref().and_then(|n| n.get("SpawnData")?.get("entity")?.get("id")?.str()) {
                    extra.cages.push((to, short(kind).to_owned()));
                }
            }
            for (at, live) in &plan.lives {
                let size = plan.size.map(f64::from);
                let [x, y, z] = *at;
                let [x, z] = match piece.turns % 4 {
                    0 => [x, z],
                    1 => [size[2] - z, x],
                    2 => [size[0] - x, size[2] - z],
                    _ => [z, size[0] - x],
                };
                let mut to = [x + f64::from(piece.corner[0]), y + f64::from(piece.corner[1]), z + f64::from(piece.corner[2])];
                let [cx, cz] = [to[0], to[2]].map(|v| v.floor() as i32);
                if cx >> 4 != area[0][0] >> 4 || cz >> 4 != area[0][2] >> 4 {
                    continue;
                }
                if piece.follows {
                    to[1] = f64::from(self.tops[((cz & 15) << 4 | cx & 15) as usize] - 1) + y;
                }
                if let Nbt::Compound(all) = live {
                    let mut all: Vec<_> = all.iter().filter(|(k, _)| k != "Pos").cloned().collect();
                    all.push(("Pos".into(), Nbt::List(to.map(Nbt::Float).to_vec())));
                    extra.lives.push(Nbt::Compound(all));
                }
            }
        }
    }
}

/// Of some changes there may only be a few in a piece: which blocks these are.
fn few(facts: &Facts, layer: &Layer, palette: &[u16], random: &mut Random) -> HashMap<usize, u16> {
    let mut all = HashMap::new();
    for change in layer.changes.iter() {
        let Change::Few(most, change) = change else { continue };
        let mut left: Vec<usize> = (0..layer.plan.blocks.len()).collect();
        let mut count = 0;
        while count < *most && !left.is_empty() {
            let i = left.swap_remove(random.below(left.len() as u32) as usize);
            let own = palette[usize::from(layer.plan.blocks[i].1)];
            if let Some(to) = change.apply(facts, own, 0, 0, random).filter(|to| *to != own && !all.contains_key(&i)) {
                all.insert(i, to);
                count += 1;
            }
        }
    }
    all
}
