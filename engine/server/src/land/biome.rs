//! Which biome is where.

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::density::{Functions, Id, Memory};
use super::rules::Rules;

/// Which biome belongs to which climate, from `climate.json` of `engine/prepare`.
pub struct Climates {
    pub names: Vec<String>,
    /// Points with the same range of depths. In a column only the depth changes.
    layers: Vec<([i64; 2], Vec<Group>)>,
    /// Temperature, vegetation, continents, erosion, ridges.
    flat: [Id; 5],
    depth: Id,
}

/// Points with the same temperature and vegetation.
struct Group {
    ranges: [[i64; 2]; 2],
    points: Vec<Point>,
}

struct Point {
    order: usize,
    biome: u16,
    /// Continents, erosion, ridges.
    ranges: [[i64; 2]; 3],
    /// Squared.
    offset: i64,
}

fn beyond(value: i64, [from, to]: [i64; 2]) -> i64 {
    let far = (value - to).max(from - value).max(0);
    far * far
}

impl Climates {
    /// `settings` is a file of `worldgen/noise_settings`, `points` the part of `climate.json` for this world.
    pub fn new(settings: &Value, rules: &Rules, points: &Value, functions: &mut Functions) -> Result<Self, String> {
        let mut get = |key: &str| functions.read(rules, &settings["noise_router"][key]);
        let flat = [get("temperature")?, get("vegetation")?, get("continents")?, get("erosion")?, get("ridges")?];
        let mut all = Self { names: Vec::new(), layers: Vec::new(), flat, depth: get("depth")? };
        for (order, point) in points.as_array().ok_or("no climates")?.iter().enumerate() {
            let name = point[0].as_str().ok_or("a climate without a biome")?;
            let numbers: Vec<i64> = (1..14).filter_map(|i| point[i].as_i64()).collect();
            let &[t0, t1, h0, h1, c0, c1, e0, e1, d0, d1, w0, w1, offset] = &numbers[..] else {
                return Err("a climate with too few numbers".into());
            };
            let biome = all.names.iter().position(|n| n == name).unwrap_or_else(|| {
                all.names.push(name.to_owned());
                all.names.len() - 1
            }) as u16;
            let point = Point { order, biome, ranges: [[c0, c1], [e0, e1], [w0, w1]], offset: offset * offset };
            let layer = all.layers.iter().position(|l| l.0 == [d0, d1]).unwrap_or_else(|| {
                all.layers.push(([d0, d1], Vec::new()));
                all.layers.len() - 1
            });
            let groups = &mut all.layers[layer].1;
            match groups.iter_mut().find(|g| g.ranges == [[t0, t1], [h0, h1]]) {
                Some(group) => group.points.push(point),
                None => groups.push(Group { ranges: [[t0, t1], [h0, h1]], points: vec![point] }),
            }
        }
        Ok(all)
    }

    /// The biomes of a column of cells of 4 blocks, from the cell `bottom` up.
    pub fn column(&self, functions: &Functions, [x, z]: [i32; 2], bottom: i32, out: &mut [u16], memory: &mut Memory) {
        let mut at = |id: Id, y: i32| (functions.at(id, [x * 4, y * 4, z * 4], memory) as f32 * 10_000.0) as i64;
        let flat = self.flat.map(|id| at(id, 0));
        let nearest = |groups: &Vec<Group>| {
            let mut best = None;
            let far = |g: &Group| beyond(flat[0], g.ranges[0]) + beyond(flat[1], g.ranges[1]);
            // Mostly the nearest point is in the climate that fits, and no other has to be looked at.
            for fits in [true, false] {
                for group in groups {
                    let near = far(group);
                    if (near == 0) != fits || best.is_some_and(|(b, _, _)| near > b) {
                        continue;
                    }
                    let far = |p: &Point| {
                        let [c, e, w] = p.ranges;
                        near + beyond(flat[2], c) + beyond(flat[3], e) + beyond(flat[4], w) + p.offset
                    };
                    let here = group.points.iter().map(|p| (far(p), std::cmp::Reverse(p.order), p.biome)).min();
                    best = best.into_iter().chain(here).min();
                }
            }
            best
        };
        let layers: Vec<_> = self.layers.iter().filter_map(|(range, points)| Some((*range, nearest(points)?))).collect();
        for (y, out) in (bottom..).zip(out) {
            let depth = at(self.depth, y);
            let best = layers.iter().map(|(range, (far, order, biome))| (far + beyond(depth, *range), *order, *biome)).min();
            *out = best.map_or(0, |b| b.2);
        }
    }
}

/// Biomes are known for cells of 4 blocks. Their borders are roughened, as described by cubiomes (MIT).
pub struct Borders(u64);

fn step(seed: u64, salt: u64) -> u64 {
    seed.wrapping_mul(seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407)).wrapping_add(salt)
}

impl Borders {
    pub fn new(seed: i64) -> Self {
        let hash = Sha256::digest(seed.to_le_bytes());
        Self(u64::from_le_bytes(std::array::from_fn(|i| hash[i])))
    }

    /// The cell whose biome a block has.
    pub fn cell(&self, block: [i32; 3]) -> [i32; 3] {
        let from = block.map(|v| (v - 2) >> 2);
        let part = block.map(|v| i64::from((v - 2) & 3) * 10_240);
        let mut best = (i64::MAX, from);
        for i in 0..8 {
            let side = [i >> 2 & 1, i >> 1 & 1, i & 1];
            let cell: [i32; 3] = std::array::from_fn(|k| from[k] + side[k]);
            let mut seed = self.0;
            for v in cell.iter().chain(&cell) {
                seed = step(seed, i64::from(*v) as u64);
            }
            let mut far = 0;
            for k in 0..3 {
                let moved = ((seed >> 24 & 1023) as i64 - 512) * 36;
                far += (moved + part[k] - 40_960 * i64::from(side[k])).pow(2);
                seed = step(seed, self.0);
            }
            if far < best.0 {
                best = (far, cell);
            }
        }
        best.1
    }
}
