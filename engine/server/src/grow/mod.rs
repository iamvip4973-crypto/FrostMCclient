//! What grows on the land: ores, trees, plants, springs. What there is, how much of it and where is said by the data files
//! of the player's own Minecraft. The shapes are our own, made after what one sees in the game, so things stand in other
//! places than in Minecraft's world with the same seed.

mod area;
mod dig;
mod feature;
mod read;
mod shapes;
mod tree;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use frost_world::{Blocks, Chunk, Fluid, Section, flags};
use serde_json::{Value, json};

use self::area::{Area, Raw};
pub(crate) use self::feature::Placed;
pub(crate) use self::read::Files;
use self::read::{Set, Top};
pub(crate) use self::read::{chance, pick, upto};
use crate::build::Extra;
use crate::facts::Facts;
use crate::land::noise::Noise;
use crate::land::random::{Family, Random};
use crate::land::rules::Rules;
use crate::nature::Nature;

/// The first height above the sea.
pub const SEA: i32 = 63;

/// What the player's saplings and mushrooms become, by the names of the data files.
const PLANTED: [&str; 20] = [
    "oak",
    "fancy_oak",
    "birch",
    "spruce",
    "mega_spruce",
    "mega_pine",
    "jungle_tree_no_vine",
    "mega_jungle_tree",
    "acacia",
    "cherry",
    "dark_oak",
    "pale_oak_bonemeal",
    "mangrove",
    "tall_mangrove",
    "yellow_poplar",
    "orange_poplar",
    "red_poplar",
    "azalea_tree",
    "huge_brown_mushroom",
    "huge_red_mushroom",
];

type Changes = [Vec<(u32, u16)>; 9];

/// Remembers the last ones. A chunk needs what is around it, and its neighbours need the same again.
pub(crate) struct Last<T> {
    all: HashMap<[i32; 2], Arc<OnceLock<T>>>,
    order: VecDeque<[i32; 2]>,
    most: usize,
}

impl<T> Last<T> {
    pub(crate) fn new(most: usize) -> Mutex<Self> {
        Mutex::new(Self { all: HashMap::new(), order: VecDeque::new(), most })
    }

    /// Other threads that want the same wait inside of the cell, not here.
    pub(crate) fn get(this: &Mutex<Self>, pos: [i32; 2]) -> Arc<OnceLock<T>> {
        let mut this = this.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = this.all.get(&pos) {
            return Arc::clone(known);
        }
        if this.order.len() >= this.most
            && let Some(old) = this.order.pop_front()
        {
            this.all.remove(&old);
        }
        this.order.push_back(pos);
        Arc::clone(this.all.entry(pos).or_default())
    }
}

pub struct Grower {
    pub facts: Arc<Facts>,
    pub nature: Nature,
    pub heights: [i32; 2],
    noise: Noise,
    family: Family,
    diggers: Vec<dig::Digger>,
    /// All things that grow, in the order in which they do.
    things: Vec<Arc<Placed>>,
    planted: HashMap<&'static str, Arc<Placed>>,
    /// Which of them grow in a biome, by its number.
    biomes: HashMap<u16, Vec<bool>>,
    /// Temperature by the number of a biome.
    warmth: HashMap<u16, f32>,
    /// Biomes in which it rains or snows.
    wet: HashSet<u16>,
    floor: Set,
    motion: Set,
    bare: Set,
    /// Where trees can be.
    free: Set,
    leaves: Set,
    logs: Set,
    dirt: Set,
    bamboo_ground: Set,
    podzol_ground: Set,
    sculk_ground: Set,
    /// Chests and cages.
    holds: Vec<bool>,
    /// Leaves by how far they are from a log, and logs by their axis.
    distances: HashMap<u16, [u16; 8]>,
    axes: HashMap<u16, [u16; 3]>,
    water: u16,
    /// Things that Frost cannot grow yet.
    pub unknown: Vec<String>,
    lands: Mutex<Last<Arc<Raw>>>,
    grown: Mutex<Last<Changes>>,
}

/// See [`Grower::chunk`].
pub type Grown = (Chunk, Vec<[i32; 3]>, Vec<[i32; 3]>, Arc<Raw>);

impl Grower {
    /// `own` are the biomes of this world.
    pub fn new(rules: &Rules, facts: Arc<Facts>, seed: i64, heights: [i32; 2], own: &[String]) -> Result<Self, String> {
        // Not the numbers of the land itself.
        let family = Random::new(seed ^ 0x46_72_6F_73_74).fork();
        let files = Files { rules, facts: &facts, heights, unknown: Default::default(), known: Default::default() };
        let mut steps: Vec<Vec<String>> = Vec::new();
        let mut grows: Vec<(u16, Vec<String>)> = Vec::new();
        let (mut warmth, mut wet) = (HashMap::new(), HashSet::new());
        for name in own {
            let Some(number) = facts.number("worldgen/biome", name) else { continue };
            let biome = rules.read("worldgen/biome", name)?;
            warmth.insert(number as u16, biome["temperature"].as_f64().unwrap_or(0.5) as f32);
            if biome["has_precipitation"] == true {
                wet.insert(number as u16);
            }
            let mut own = Vec::new();
            for (step, these) in biome["features"].as_array().into_iter().flatten().enumerate() {
                steps.resize_with(steps.len().max(step + 1), Vec::new);
                let these = these.as_array().map_or(std::slice::from_ref(these), Vec::as_slice);
                for thing in these.iter().filter_map(Value::as_str) {
                    own.push(thing.to_owned());
                    if !steps[step].iter().any(|t| t == thing) {
                        steps[step].push(thing.to_owned());
                    }
                }
            }
            grows.push((number as u16, own));
        }
        let names: Vec<String> = steps.concat();
        let things = names.iter().map(|n| files.placed(&json!(n))).collect::<Result<_, _>>()?;
        let plant = |name: &'static str| Ok::<_, String>((name, files.placed(&rules.read("worldgen/feature", name)?)?));
        let planted = PLANTED.into_iter().map(plant).collect::<Result<_, _>>()?;
        let biomes = grows.into_iter().map(|(n, own)| (n, names.iter().map(|name| own.contains(name)).collect())).collect();
        let table = &facts.table;
        let tagged = |state: u16, tag: &str| facts.tagged("block", tag, &table.block(state).name);
        let all = 0..table.states.len() as u16;
        let distance = |s: u16| std::array::from_fn(|i| table.with(s, "distance", &i.to_string()));
        let axis = |s: u16| ["x", "y", "z"].map(|a| table.with(s, "axis", a));
        let distances = all.clone().filter(|s| tagged(*s, "leaves")).map(|s| (s, distance(s))).collect();
        let axes = all.filter(|s| tagged(*s, "logs")).map(|s| (s, axis(s))).collect();
        let mut free = files.tag("replaceable_by_trees").to_vec();
        free[usize::from(table.state(0).block)] = true;
        let noise = Noise::new(&family, "places", &json!({ "base_amplitude": 1.0, "base_octave": 0 }));
        let diggers = dig::Digger::all(&files)?;
        let mut grower = Self {
            diggers,
            nature: Nature::new(&facts),
            heights,
            noise: noise.ok_or("no noise")?,
            family,
            things,
            planted,
            biomes,
            warmth,
            wet,
            floor: files.tag("blocks_motion_in_heightmap"),
            motion: files.tag("blocks_motion_in_heightmap"),
            bare: files.tag("blocks_motion_in_heightmap_no_leaves"),
            free: free.into(),
            leaves: files.tag("leaves"),
            logs: files.tag("logs"),
            dirt: files.tag("substrate_overworld"),
            bamboo_ground: files.tag("supports_bamboo"),
            podzol_ground: files.tag("beneath_bamboo_podzol_replaceable"),
            sculk_ground: files.tag("sculk_replaceable_world_gen"),
            holds: table.blocks.iter().map(|b| ["chest", "spawner"].contains(&b.name.as_str())).collect(),
            distances,
            axes,
            water: table.read_state("water").unwrap_or(0),
            unknown: Vec::new(),
            lands: Last::new(700),
            grown: Last::new(500),
            facts: Arc::clone(&facts),
        };
        grower.unknown = files.unknown.take().into_iter().collect();
        Ok(grower)
    }

    pub fn is(&self, set: &Set, state: u16) -> bool {
        set[usize::from(self.facts.table.state(state).block)]
    }

    fn counts(&self, top: Top, state: u16) -> bool {
        match top {
            Top::Any => state != 0,
            Top::Floor => self.is(&self.floor, state),
            Top::Motion => self.is(&self.motion, state) || self.facts.table.state(state).fluid != Fluid::None,
            Top::MotionBare => self.is(&self.bare, state) || self.facts.table.state(state).fluid != Fluid::None,
        }
    }

    /// Where tunnels and canyons go through a chunk, for [`crate::land::maker::Given`].
    pub fn dug(&self, pos: [i32; 2]) -> Vec<u8> {
        dig::dug(&self.diggers, &self.family, pos, self.heights)
    }

    fn stands(&self, area: &Area, pos: [i32; 3], state: u16) -> bool {
        self.nature.stands(&self.facts, &|p| area.at(p), pos, state)
    }

    /// Whether what grows now belongs into the biome of this place.
    fn belongs(&self, area: &Area, pos: [i32; 3]) -> bool {
        area.biome(pos).and_then(|b| self.biomes.get(&b)).is_some_and(|b| b[area.growing])
    }

    /// Cold enough for snow and ice. It gets colder with the height.
    pub fn is_cold(&self, biome: u16, height: i32) -> bool {
        let warmth = self.warmth.get(&biome).copied().unwrap_or(0.5);
        warmth - (height - SEA - 17).max(0) as f32 * 0.00125 < 0.15
    }

    pub fn is_wet(&self, biome: u16) -> bool {
        self.wet.contains(&biome)
    }

    /// A chunk with everything in it. `land` makes the bare ones, with what was built there. Also gives the places of water and
    /// lava that came out of a rock, those of chests and cages in dungeons, and the land for what else is in it.
    pub fn chunk(&self, pos: [i32; 2], mut land: impl FnMut([i32; 2]) -> (Chunk, Extra)) -> Grown {
        let mut raw = |pos: [i32; 2]| {
            Arc::clone(Last::get(&self.lands, pos).get_or_init(|| {
                let (chunk, extra) = land(pos);
                Arc::new(Raw { extra, ..Raw::new(chunk) })
            }))
        };
        let own = raw(pos);
        let mut sections: Vec<Section> = own.chunk.sections.iter().map(|s| Section::clone(s)).collect();
        let mut dungeons = Vec::new();
        let bare = |place: u32| own.chunk.sections[place as usize >> 12].blocks.get(place as usize & 4095);
        // What grows beside a chunk reaches into it. Always in the same order, so that it is the same each time.
        for i in 0..9 {
            let from = [pos[0] + i % 3 - 1, pos[1] + i / 3 - 1];
            let grown = Last::get(&self.grown, from);
            let grown = grown.get_or_init(|| {
                let lands = std::array::from_fn(|i| raw([from[0] + i as i32 % 3 - 1, from[1] + i as i32 / 3 - 1]));
                self.grow(from, lands)
            });
            for &(place, state) in &grown[8 - i as usize] {
                let blocks = &mut sections[place as usize >> 12].blocks;
                let (now, before) = (blocks.get(place as usize & 4095), bare(place));
                // Something from another chunk is there: only something solid goes through leaves and plants.
                let soft = |s: u16| self.is(&self.leaves, s) || self.facts.table.state(s).is(flags::REPLACEABLE);
                if now != before && !(soft(now) && !soft(state)) {
                    continue;
                }
                blocks.set(place as usize & 4095, state);
                if self.holds[usize::from(self.facts.table.state(state).block)] {
                    let [x, z, y] = [place & 15, place >> 4 & 15, place >> 8].map(|v| v as i32);
                    dungeons.push([pos[0] * 16 + x, self.heights[0] + y, pos[1] * 16 + z]);
                }
            }
        }
        let around = [[-1, 0], [1, 0], [0, -1], [0, 1]].map(|[x, z]| raw([pos[0] + x, pos[1] + z]));
        let springs = self.springs(pos, &sections, &around);
        (Chunk { sections: sections.into_iter().map(Arc::new).collect(), ..Chunk::default() }, springs, dungeons, own)
    }

    /// Water and lava beside or above a hole. Springs are, and tunnels go right through ponds underground.
    fn springs(&self, pos: [i32; 2], sections: &[Section], around: &[Arc<Raw>; 4]) -> Vec<[i32; 3]> {
        let is_free = |[x, y, z]: [i32; 3]| {
            let place = Blocks::index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize);
            let number = (y >> 4) as usize;
            let blocks = match [x >> 4, z >> 4] {
                [0, 0] => &sections[number].blocks,
                [x, z] => &around[if x == 0 { 2 + usize::from(z > 0) } else { usize::from(x > 0) }].chunk.sections[number].blocks,
            };
            blocks.get(place) == 0
        };
        let mut springs = Vec::new();
        for (number, section) in sections.iter().enumerate() {
            if matches!(section.blocks, Blocks::One(state) if !self.nature.is_spring(state)) {
                continue;
            }
            for i in (0..4096).filter(|i| self.nature.is_spring(section.blocks.get(*i))) {
                let [x, z, y] = [i & 15, i >> 4 & 15, number << 4 | i >> 8].map(|v| v as i32);
                let sides = [[x, y - 1, z], [x - 1, y, z], [x + 1, y, z], [x, y, z - 1], [x, y, z + 1]];
                if y > 0 && sides.into_iter().any(is_free) {
                    springs.push([pos[0] * 16 + x, self.heights[0] + y, pos[1] * 16 + z]);
                }
            }
        }
        springs
    }

    /// A tree that grows in the middle one of nine chunks. `gone` are the saplings. `None` if there is no room.
    pub fn plant(
        &self,
        name: &str,
        mut around: Vec<Chunk>,
        pos: [i32; 3],
        gone: &[[i32; 3]],
        random: &mut Random,
    ) -> Option<Vec<([i32; 3], u16)>> {
        let thing = self.planted.get(name)?;
        let corner = [(pos[0] >> 4) - 1, (pos[2] >> 4) - 1];
        for [x, y, z] in gone {
            let chunk = &mut around[(((z >> 4) - corner[1]) * 3 + (x >> 4) - corner[0]) as usize];
            let height = y - self.heights[0];
            let section = Arc::make_mut(chunk.sections.get_mut((height >> 4) as usize)?);
            section.blocks.set(Blocks::index((x & 15) as usize, (height & 15) as usize, (z & 15) as usize), 0);
        }
        let lands: Vec<_> = around.into_iter().map(|c| Arc::new(Raw::new(c))).collect();
        let mut area = Area::new(lands.try_into().ok()?, [pos[0] >> 4, pos[2] >> 4], self.heights[0]);
        if !thing.grow(self, &mut area, pos, random) {
            return None;
        }
        let part = |(i, all): (i32, Vec<(u32, u16)>)| {
            all.into_iter().map(move |(p, state)| {
                let [x, z, y] = [p & 15, p >> 4 & 15, p >> 8].map(|v| v as i32);
                ([(corner[0] + i % 3) * 16 + x, self.heights[0] + y, (corner[1] + i / 3) * 16 + z], state)
            })
        };
        Some((0..).zip(area.finish()).flat_map(part).collect())
    }

    /// One thing by its name on a wide field of grass, to look at its shape.
    pub fn sample(&self, rules: &Rules, name: &str, number: i32) -> Result<Vec<([i32; 3], u16)>, String> {
        let files =
            Files { rules, facts: &self.facts, heights: self.heights, unknown: Default::default(), known: Default::default() };
        let thing = files.placed(&rules.read("worldgen/feature", name)?)?;
        let grass = self.facts.table.read_state("grass_block").unwrap_or(0);
        let mut chunk = Chunk { sections: vec![Arc::default(); 20], ..Chunk::default() };
        for i in 0..256 {
            Arc::make_mut(&mut chunk.sections[5]).blocks.set(15 << 8 | i, grass);
        }
        let land = Arc::new(Raw::new(chunk));
        let mut area = Area::new(std::array::from_fn(|_| Arc::clone(&land)), [0, 0], self.heights[0]);
        let ground = self.heights[0] + 96;
        thing.grow(self, &mut area, [8, ground, 8], &mut self.family.at([number, 0, 0]));
        let part = |(i, all): (i32, Vec<(u32, u16)>)| {
            all.into_iter().map(move |(p, state)| {
                let [x, z, y] = [p & 15, p >> 4 & 15, p >> 8].map(|v| v as i32);
                ([(i % 3 - 1) * 16 + x - 8, y - 96, (i / 3 - 1) * 16 + z - 8], state)
            })
        };
        Ok((0..).zip(area.finish()).flat_map(part).collect())
    }

    fn grow(&self, pos: [i32; 2], lands: [Arc<Raw>; 9]) -> Changes {
        let mut here: Vec<&Vec<bool>> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for section in &lands[4].chunk.sections {
            // Biomes change slowly, so a few places are enough.
            for i in (0..4096).step_by(21) {
                let biome = section.biomes.get(i);
                if seen.insert(biome) {
                    here.extend(self.biomes.get(&biome));
                }
            }
        }
        let own = Arc::clone(&lands[4]);
        let mut area = Area::new(lands, pos, self.heights[0]);
        for (thing, at) in &own.extra.grows {
            thing.grow(self, &mut area, *at, &mut self.family.at(*at));
        }
        for (i, thing) in self.things.iter().enumerate().filter(|(i, _)| here.iter().any(|b| b[*i])) {
            area.growing = i;
            let mut random = self.family.at([pos[0], i as i32, pos[1]]);
            thing.grow(self, &mut area, [pos[0] * 16, self.heights[0], pos[1] * 16], &mut random);
        }
        area.finish()
    }
}
