//! Puts it all together: the land of one chunk.

use serde_json::Value;

use super::aquifer::{Aquifers, Cells, Fill};
use super::biome::{Borders, Climates};
use super::density::{Functions, Id, Memory, Places};
use super::material::{Materials, Spot};
use super::random::{Family, Random};
use super::rules::Rules;

const AIR: u16 = 0;
const STONE: u16 = 1;

/// Everything about the land of one world that does not change. It can be shared by threads.
pub struct Maker {
    pub seed: i64,
    functions: Functions,
    aquifers: Aquifers,
    pub climates: Climates,
    pub materials: Materials,
    borders: Borders,
    density: Id,
    /// The lowest block, and the one above the highest.
    pub heights: [i32; 2],
    water: u16,
    lava: u16,
}

/// What Minecraft itself has worked out for a chunk.
#[derive(Default)]
pub struct Given {
    /// How much higher the density is because of villages and the like, by y, then z, then x. Empty for none.
    pub bend: Vec<f32>,
    /// Whether a cave was dug there, one bit for each block, by x, then z, then y. Empty for none.
    pub dug: Vec<u8>,
}

pub struct Land {
    /// Numbers of [`Materials::blocks`]: y, then z, then x.
    pub blocks: Vec<u16>,
    /// Numbers of [`Climates::names`], in the same order.
    pub biomes: Vec<u16>,
    /// Water and lava that may have to flow, as places in `blocks`.
    pub flowing: Vec<u32>,
}

impl Maker {
    /// `climate` is the file `climate.json` of `engine/prepare`.
    pub fn new(rules: &Rules, climate: &Value, seed: i64) -> Result<Self, String> {
        let settings = rules.read("worldgen/noise_settings", "overworld")?;
        let family: Family = Random::new(seed).fork();
        let mut functions = Functions::new(family);
        let number = |key: &str| settings["noise"][key].as_i64().map(|v| v as i32).ok_or("a world without a height");
        let heights = [number("min_y")?, number("min_y")? + number("height")?];
        let climates = Climates::new(&settings, rules, &climate["overworld"], &mut functions)?;
        let mut materials = Materials::new(&settings, rules, &climates.names, heights, family, &mut functions)?;
        let mut number = |name: &str| {
            materials.blocks.iter().position(|b| b == name).unwrap_or_else(|| {
                materials.blocks.push(name.to_owned());
                materials.blocks.len() - 1
            }) as u16
        };
        let (water, lava) = (number("minecraft:water"), number("minecraft:lava"));
        Ok(Self {
            seed,
            density: functions.read(rules, &settings["noise_router"]["final_density"])?,
            aquifers: Aquifers::new(&settings, rules, &mut functions, &family)?,
            functions,
            climates,
            materials,
            borders: Borders::new(seed),
            heights,
            water,
            lava,
        })
    }

    pub fn memory(&self) -> Memory {
        Memory::new(&self.functions)
    }

    /// The first height above the ground of a column, also under water, without caves that were dug and without what was built.
    /// [`Memory::turn_to`] has to be called for its chunk before, by [`Maker::turn_to`].
    pub fn floor(&self, [x, z]: [i32; 2], memory: &mut Memory) -> i32 {
        let [bottom, top] = self.heights;
        let mut densities = vec![0.0; (top - bottom) as usize];
        let places = Places { from: [x, bottom, z], count: [1, top - bottom, 1], step: [1; 3] };
        self.functions.fill(self.density, places, &mut densities, memory);
        densities.iter().rposition(|d| *d > 0.0).map_or(bottom, |i| bottom + i as i32 + 1)
    }

    pub fn turn_to(&self, chunk: [i32; 2], memory: &mut Memory) {
        memory.turn_to(&self.functions, chunk, self.heights);
    }

    /// A number of [`Climates::names`].
    pub fn biome(&self, [x, y, z]: [i32; 3], memory: &mut Memory) -> u16 {
        let mut one = [0];
        self.climates.column(&self.functions, [x >> 2, z >> 2], y >> 2, &mut one, memory);
        one[0]
    }

    pub fn land(&self, [cx, cz]: [i32; 2], given: &Given, memory: &mut Memory) -> Land {
        let [bottom, top] = self.heights;
        memory.turn_to(&self.functions, [cx, cz], self.heights);
        let tall = (top - bottom) as usize;
        let mut blocks = vec![AIR; tall * 256];
        let mut cells = Cells::new(&self.aquifers, &self.functions, [cx, cz], [bottom, top - 1], memory);
        let mut flowing = Vec::new();
        let index = |x: i32, y: i32, z: i32| ((y - bottom) << 8 | z << 4 | x) as usize;
        let dug = |x: i32, y: i32, z: i32| {
            let bit = (x << 4 | z) as usize * tall + (y - bottom) as usize;
            given.dug.get(bit / 8).is_some_and(|b| b >> (bit % 8) & 1 == 1)
        };
        // Ground that a cave has taken away.
        let mut removed = vec![false; blocks.len()];
        // For a few columns at a time, so that all lists fit into the fast part of the processor's memory.
        let mut densities = vec![0.0; tall * 4];
        // Column by column, because much depends on the column only.
        for z in 0..16 {
            for x in 0..16 {
                if x % 4 == 0 {
                    let places = Places { from: [cx * 16 + x, bottom, cz * 16 + z], count: [4, top - bottom, 1], step: [1; 3] };
                    self.functions.fill(self.density, places, &mut densities, memory);
                }
                for y in bottom..top {
                    let place = [cx * 16 + x, y, cz * 16 + z];
                    let mut density = f64::from(densities[(x as usize % 4) * tall + (y - bottom) as usize]);
                    if let Some(more) = given.bend.get(index(x, y, z)) {
                        density += f64::from(*more);
                    }
                    let taken = density > 0.0 && dug(x, y, z);
                    if taken {
                        density = 0.0;
                    }
                    let fill = cells.fill(place, density, memory);
                    // Walls between waters stay.
                    removed[index(x, y, z)] = taken && !matches!(fill, Fill::Solid);
                    let edge = x == 0 || x == 15 || z == 0 || z == 15;
                    if edge && cells.meeting && matches!(fill, Fill::Water | Fill::Lava) {
                        flowing.push(index(x, y, z) as u32);
                    }
                    blocks[index(x, y, z)] = match fill {
                        Fill::Solid => STONE,
                        Fill::Air => AIR,
                        Fill::Water => self.water,
                        Fill::Lava => self.lava,
                    };
                }
            }
        }
        // One cell more on each side, because borders are rough.
        let (from, wide, high) = ([cx * 4 - 1, bottom / 4 - 1, cz * 4 - 1], 6, tall / 4 + 2);
        let mut around = vec![0; wide * wide * high];
        for (i, column) in around.chunks_mut(high).enumerate() {
            let at = [from[0] + (i % wide) as i32, from[2] + (i / wide) as i32];
            self.climates.column(&self.functions, at, from[1], column, memory);
        }
        let cell = |[x, y, z]: [i32; 3]| {
            let y = (y - from[1]).clamp(1, high as i32 - 2);
            around[((z - from[2]) as usize * wide + (x - from[0]) as usize) * high + y as usize]
        };
        let mut biomes = vec![0; blocks.len()];
        // Blocks between the middles of the same eight cells.
        let last = [cx * 4 + 3, top / 4 - 1, cz * 4 + 3];
        for i in 0..25 * (tall / 4 + 1) as i32 {
            let near = [from[0] + i % 5, from[1] + i / 25, from[2] + i / 5 % 5];
            let first = cell(near);
            let same = (1..8).all(|k| cell([near[0] + (k & 1), near[1] + (k >> 1 & 1), near[2] + (k >> 2)]) == first);
            let [xs, ys, zs]: [_; 3] = std::array::from_fn(|k| {
                let [low, high] = [(from[k] + 1) * 4, last[k] * 4 + 4];
                (near[k] * 4 + 2).max(low)..(near[k] * 4 + 6).min(high)
            });
            for (y, z) in ys.flat_map(|y| zs.clone().map(move |z| (y, z))) {
                for x in xs.clone() {
                    let biome = if same { first } else { cell(self.borders.cell([x, y, z])) };
                    biomes[index(x - cx * 16, y, z - cz * 16)] = biome;
                }
            }
        }
        let is_open = |block: u16| block == AIR || block == self.water || block == self.lava;
        for i in 256..blocks.len() {
            let (x, z) = (i & 15, i >> 4 & 15);
            let air = |yes: bool, i: usize| yes && blocks[i] == AIR;
            let near =
                || blocks[i - 256] == AIR || air(x > 0, i - 1) || air(x < 15, i + 1) || air(z > 0, i - 16) || air(z < 15, i + 16);
            if blocks[i] != AIR && is_open(blocks[i]) && near() {
                flowing.push(i as u32);
            }
        }
        let height = |blocks: &[u16], x: i32, z: i32| {
            (bottom..top).rev().find(|y| blocks[index(x, *y, z)] != AIR || removed[index(x, *y, z)]).unwrap_or(bottom)
        };
        let heights: Vec<i32> = (0..256).map(|i| height(&blocks, i & 15, i >> 4)).collect();
        for (z, x) in (0..16).flat_map(|z| (0..16).map(move |x| (z, x))) {
            let mut column = self.materials.column(&self.functions, [cx * 16 + x, cz * 16 + z], memory);
            let height = |x: i32, z: i32| heights[(z << 4 | x) as usize];
            column.steep = height(x, (z + 1).min(15)) >= height(x, (z - 1).max(0)) + 4
                || height((x - 1).max(0), z) >= height((x + 1).min(15), z) + 4;
            let (mut above, mut water, mut floor, mut bare) = (0, None, i32::MAX, false);
            for y in (bottom..=height(x, z)).rev() {
                let block = blocks[index(x, y, z)];
                // The covers are those from before the cave.
                let was_ground = removed[index(x, y, z)];
                if block == AIR && !was_ground {
                    (above, water) = (0, None);
                    continue;
                }
                if is_open(block) && !was_ground {
                    water = water.or(Some(y + 1));
                    continue;
                }
                if floor >= y {
                    floor = (bottom..y)
                        .rev()
                        .find(|y| is_open(blocks[index(x, *y, z)]) && !removed[index(x, *y, z)])
                        .map_or(i32::MIN / 2, |y| y + 1);
                }
                above += 1;
                let place = [cx * 16 + x, y, cz * 16 + z];
                let biome = biomes[index(x, y, z)];
                let spot = |above| Spot { place, column: &column, biome, above, below: y - floor + 1, water };
                let mut new = self.materials.block(&self.functions, &spot(above), memory);
                let is = |new: Option<u16>, name: &str| new.is_some_and(|b| self.materials.blocks[usize::from(b)] == name);
                if was_ground {
                    // Caves do not reach through the bottom of the world.
                    if is(new, "minecraft:bedrock") {
                        blocks[index(x, y, z)] = new.unwrap_or(block);
                    }
                    bare |= above == 1;
                    continue;
                }
                // Grass, or gravel below water, comes back where a cave took it and left the earth below.
                if bare && removed.get(index(x, y + 1, z)) == Some(&true) && is(new, "minecraft:dirt") {
                    new = self.materials.block(&self.functions, &spot(1), memory);
                }
                bare = false;
                if let Some(new) = new {
                    blocks[index(x, y, z)] = new;
                }
            }
        }
        Land { blocks, biomes, flowing }
    }
}
