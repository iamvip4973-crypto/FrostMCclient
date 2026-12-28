//! Water and lava underground: every cell of 16 by 12 by 16 blocks has one point with a level of its own, and walls of stone
//! stand where two levels meet. Written from the public description in misode's deepslate (MIT), checked against saved worlds.

use serde_json::Value;

use super::density::{Functions, Id, Memory};
use super::noise::lerp;
use super::random::Family;
use super::rules::Rules;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    Solid,
    Air,
    Water,
    Lava,
}

/// Below `level` there is water or lava.
#[derive(Clone, Copy, Debug)]
struct Pool {
    level: i32,
    lava: bool,
}

impl Pool {
    fn at(self, y: i32) -> Fill {
        if y >= self.level {
            Fill::Air
        } else if self.lava {
            Fill::Lava
        } else {
            Fill::Water
        }
    }
}

const DRY: i32 = i32::MIN / 2;
const LAVA_SEA: i32 = -54;
/// Chunks whose surface matters for the level in a cell.
const AROUND: [[i32; 2]; 13] =
    [[0, 0], [-2, -1], [-1, -1], [0, -1], [1, -1], [-3, 0], [-2, 0], [-1, 0], [1, 0], [-2, 1], [-1, 1], [0, 1], [1, 1]];

/// The functions it asks.
pub struct Aquifers {
    barrier: Id,
    exclusion: Id,
    floodedness: Id,
    spread: Id,
    lava: Id,
    surface: Id,
    sea: i32,
    family: Family,
}

impl Aquifers {
    /// `settings` is a file of `worldgen/noise_settings`.
    pub fn new(settings: &Value, rules: &Rules, functions: &mut Functions, family: &Family) -> Result<Self, String> {
        let mut get = |key: &str| functions.read(rules, &settings["aquifers"][key]);
        Ok(Self {
            barrier: get("barrier")?,
            exclusion: get("exclusion")?,
            floodedness: get("fluid_level_floodedness")?,
            spread: get("fluid_level_spread")?,
            lava: get("lava")?,
            surface: get("surface_level")?,
            sea: settings["sea_level"].as_i64().ok_or("no sea level")? as i32,
            family: family.named("minecraft:aquifer").fork(),
        })
    }

    fn everywhere(&self, y: i32) -> Pool {
        if y < LAVA_SEA.min(self.sea) { Pool { level: LAVA_SEA, lava: true } } else { Pool { level: self.sea, lava: false } }
    }

    fn surface(&self, functions: &Functions, x: i32, z: i32, memory: &mut Memory) -> i32 {
        functions.at(self.surface, [x & !3, 0, z & !3], memory).floor() as i32
    }

    fn pool(&self, functions: &Functions, [x, y, z]: [i32; 3], memory: &mut Memory) -> Pool {
        let everywhere = self.everywhere(y);
        let mut lowest = i32::MAX;
        let mut under_water = false;
        for [dx, dz] in AROUND {
            let surface = self.surface(functions, x + dx * 16, z + dz * 16, memory);
            let top = surface + 8;
            let here = dx == 0 && dz == 0;
            if here && y - 12 > top {
                return everywhere;
            }
            if here || y + 12 > top {
                let there = self.everywhere(top);
                if there.at(top) != Fill::Air {
                    if !here {
                        return there;
                    }
                    under_water = true;
                }
            }
            lowest = lowest.min(surface);
        }
        let level = if functions.at(self.exclusion, [x, y, z], memory) > 0.0 {
            DRY
        } else {
            let depth = f64::from(lowest + 8 - y);
            let near = if under_water { 1.0 - (depth / 64.0).clamp(0.0, 1.0) } else { 0.0 };
            let flooded = functions.at(self.floodedness, [x, y, z], memory).clamp(-1.0, 1.0);
            if flooded > lerp(near, 0.8, -0.3) {
                everywhere.level
            } else if flooded > lerp(near, 0.4, -0.8) {
                let cell = [x.div_euclid(16), y.div_euclid(40), z.div_euclid(16)];
                let spread = functions.at(self.spread, cell, memory) * 10.0;
                lowest.min(cell[1] * 40 + 20 + (spread / 3.0).floor() as i32 * 3)
            } else {
                DRY
            }
        };
        let lava = everywhere.lava
            || level <= -10 && level != DRY && {
                let cell = [x.div_euclid(64), y.div_euclid(40), z.div_euclid(64)];
                functions.at(self.lava, cell, memory).abs() > 0.3
            };
        Pool { level, lava }
    }
}

/// The cells around one chunk.
pub struct Cells<'a> {
    aquifers: &'a Aquifers,
    functions: &'a Functions,
    from: [i32; 3],
    size: [i32; 3],
    cells: Vec<Option<([i32; 3], Option<Pool>)>>,
    /// Above this nothing but the level of the sea matters.
    high: i32,
    /// The column that was asked for last, and the points around it: height and distance along the ground, for each layer of cells.
    column: [i32; 2],
    around: Vec<[(i32, i32); 4]>,
    /// Two different levels meet near the place that was asked for last.
    pub meeting: bool,
}

impl<'a> Cells<'a> {
    /// `heights` are those of the lowest and the highest block.
    pub fn new(
        aquifers: &'a Aquifers,
        functions: &'a Functions,
        [cx, cz]: [i32; 2],
        heights: [i32; 2],
        memory: &mut Memory,
    ) -> Self {
        let from = [cx - 1, heights[0].div_euclid(12) - 1, cz - 1];
        let size = [3, heights[1].div_euclid(12) + 2 - from[1] + 1, 3];
        // A point can be this far from the chunk whose blocks it matters for.
        let around = (0..144).map(|i| [(cx - 1) * 16 + i % 12 * 4, (cz - 1) * 16 + i / 12 * 4]);
        let highest = around.map(|[x, z]| aquifers.surface(functions, x, z, memory)).max().unwrap_or(heights[1]);
        // Points above the surface have the level of the sea. None below them is near enough from here on.
        let high = ((highest + 8 + 12).div_euclid(12) + 2) * 12;
        let cells = vec![None; size.iter().product::<i32>() as usize];
        Self { aquifers, functions, from, size, cells, high, column: [i32::MIN; 2], around: Vec::new(), meeting: false }
    }

    fn index(&self, cell: [i32; 3]) -> usize {
        let [x, y, z]: [i32; 3] = std::array::from_fn(|i| cell[i] - self.from[i]);
        ((y * self.size[2] + z) * self.size[0] + x) as usize
    }

    fn point(&mut self, cell: [i32; 3]) -> [i32; 3] {
        let index = self.index(cell);
        if let Some((point, _)) = self.cells[index] {
            return point;
        }
        let mut random = self.aquifers.family.at(cell);
        let [dx, dy, dz] = [10, 9, 10].map(|bound| random.below(bound) as i32);
        let point = [cell[0] * 16 + dx, cell[1] * 12 + dy, cell[2] * 16 + dz];
        self.cells[index] = Some((point, None));
        point
    }

    fn pool(&mut self, cell: [i32; 3], memory: &mut Memory) -> Pool {
        let point = self.point(cell);
        let index = self.index(cell);
        if let Some((_, Some(pool))) = self.cells[index] {
            return pool;
        }
        let pool = self.aquifers.pool(self.functions, point, memory);
        self.cells[index] = Some((point, Some(pool)));
        pool
    }

    /// What is at a place where the land has this density.
    pub fn fill(&mut self, place: [i32; 3], density: f64, memory: &mut Memory) -> Fill {
        if density > 0.0 {
            return Fill::Solid;
        }
        self.meeting = false;
        let [x, y, z] = place;
        let everywhere = self.aquifers.everywhere(y).at(y);
        if everywhere == Fill::Lava || y > self.high {
            return everywhere;
        }
        let [cx, cy, cz] = [(x - 5).div_euclid(16), (y + 1).div_euclid(12), (z - 5).div_euclid(16)];
        if self.column != [x, z] {
            self.column = [x, z];
            self.around.clear();
            for up in self.from[1]..self.from[1] + self.size[1] {
                let points = [0, 1, 2, 3].map(|i| self.point([cx + i / 2, up, cz + i % 2]));
                self.around.push(points.map(|p| (p[1], (p[0] - x).pow(2) + (p[2] - z).pow(2))));
            }
        }
        // Distance, and the number of the cell.
        let mut near = [(i32::MAX, 0); 3];
        let layers = &self.around[(cy - 1 - self.from[1]) as usize..][..3];
        for i in 0..12 {
            let (height, flat) = layers[i / 2 % 3][i / 6 * 2 + i % 2];
            let far = flat + (height - y).pow(2);
            // Of two points equally far away, the later one counts as nearer.
            if far <= near[0].0 {
                near = [(far, i), near[0], near[1]];
            } else if far <= near[1].0 {
                near = [near[0], (far, i), near[1]];
            } else if far <= near[2].0 {
                near[2] = (far, i);
            }
        }
        let cell = |i: usize| [cx + i as i32 / 6, cy + i as i32 / 2 % 3 - 1, cz + i as i32 % 2];
        let alike = |a: usize, b: usize| 1.0 - f64::from(near[b].0 - near[a].0) / 25.0;
        let first = self.pool(cell(near[0].1), memory);
        let fill = first.at(y);
        let both = alike(0, 1);
        if both <= 0.0 || fill == Fill::Water && self.aquifers.everywhere(y - 1).at(y - 1) == Fill::Lava {
            return fill;
        }
        let second = self.pool(cell(near[1].1), memory);
        self.meeting = first.level != second.level || first.lava != second.lava;
        if density + both * self.wall(place, first, second, memory) > 0.0 {
            return Fill::Solid;
        }
        for (a, one) in [(0, first), (1, second)] {
            let part = alike(a, 2);
            if part > 0.0 {
                let third = self.pool(cell(near[2].1), memory);
                if density + both * part * self.wall(place, one, third, memory) > 0.0 {
                    return Fill::Solid;
                }
            }
        }
        fill
    }

    fn wall(&self, place: [i32; 3], a: Pool, b: Pool, memory: &mut Memory) -> f64 {
        let y = place[1];
        if let (Fill::Lava, Fill::Water) | (Fill::Water, Fill::Lava) = (a.at(y), b.at(y)) {
            return 2.0;
        }
        if a.level == b.level {
            return 0.0;
        }
        let above = f64::from(y) + 0.5 - f64::from(a.level + b.level) / 2.0;
        let inside = f64::from((a.level - b.level).abs()) / 2.0 - above.abs();
        let push = if above > 0.0 {
            inside / if inside > 0.0 { 1.5 } else { 2.5 }
        } else {
            (inside + 3.0) / if inside + 3.0 > 0.0 { 3.0 } else { 10.0 }
        };
        let rough = if (-2.0..=2.0).contains(&push) { self.functions.at(self.aquifers.barrier, place, memory) } else { 0.0 };
        2.0 * (push + rough)
    }
}
