//! Tunnels, rooms and canyons that are dug into the finished ground. How many, how deep and how thick is said by the data
//! files; the way they wind is our own.

use std::f64::consts::{PI, TAU};

use super::read::{Files, Num, chance, number, upto};
use crate::land::random::{Family, Random};

/// So many chunks away a tunnel may have begun.
const FAR: i32 = 8;

pub struct Digger {
    canyon: bool,
    probability: f32,
    height: Num,
    thickness: Num,
    /// Caves of one chunk, and below which part of its radius a tunnel is flat.
    count: Num,
    floor: Num,
    wide: Num,
    tall: Num,
    room: Num,
    /// How steep a canyon is, and how much higher than wide.
    slope: Num,
    long: Num,
    scale: f64,
}

/// The ground of one chunk, by x, then z, then y, as [`crate::land::maker::Given::dug`].
pub struct Hole {
    corner: [i32; 3],
    high: i32,
    bits: Vec<u8>,
}

impl Hole {
    /// Digs what `inside` says of a box, by the distance from its middle as part of its radius.
    fn dig(&mut self, at: [f64; 3], [wide, tall]: [f64; 2], inside: impl Fn([f64; 3]) -> bool) {
        let size = [wide, tall, wide];
        let ends = [16, self.high, 16];
        let from: [f64; 3] = std::array::from_fn(|i| at[i] - f64::from(self.corner[i]));
        let [xs, ys, zs]: [_; 3] = std::array::from_fn(|i| {
            // The lowest blocks stay, so that nothing falls out of the world.
            let low = if i == 1 { 1 } else { 0 };
            ((from[i] - size[i]).floor() as i32).max(low)..((from[i] + size[i]).ceil() as i32).min(ends[i])
        });
        for x in xs {
            for z in zs.clone() {
                let part = |v: i32, i: usize| (f64::from(v) + 0.5 - from[i]) / size[i];
                let (px, pz) = (part(x, 0), part(z, 2));
                if px * px + pz * pz >= 1.0 {
                    continue;
                }
                for y in ys.clone().filter(|y| inside([px, part(*y, 1), pz])) {
                    let bit = ((x << 4 | z) * self.high + y) as usize;
                    self.bits[bit / 8] |= 1 << (bit % 8);
                }
            }
        }
    }

    fn is_near(&self, at: [f64; 3], wide: f64) -> bool {
        [0, 2].iter().all(|i| (at[*i] - f64::from(self.corner[*i]) - 8.0).abs() < wide + 9.0)
    }
}

impl Digger {
    /// All that dig in the overworld. Every biome there names the same.
    pub fn all(f: &Files) -> Result<Vec<Self>, String> {
        ["cave", "cave_extra_underground", "canyon"].iter().map(|name| Self::read(f, name)).collect()
    }

    fn read(f: &Files, name: &str) -> Result<Self, String> {
        let form = f.rules.read("worldgen/carver", name)?;
        let shape = if form["shape"].is_null() { &form } else { &form["shape"] };
        let num = |value: &serde_json::Value, usual: f64| if value.is_null() { Ok(Num::Is(usual)) } else { f.num(value) };
        Ok(Self {
            canyon: form["type"].as_str().is_some_and(|t| t.ends_with("canyon")),
            probability: number(&form, "probability") as f32,
            height: f.num(&form["y"])?,
            thickness: f.num(&shape["thickness"])?,
            count: num(&form["count"], 1.0)?,
            floor: num(&form["floor_level"], -1.0)?,
            wide: num(
                if form["shape"].is_null() { &form["horizontal_radius_multiplier"] } else { &shape["horizontal_radius_factor"] },
                1.0,
            )?,
            tall: num(&form["vertical_radius_multiplier"], 1.0)?,
            room: num(&form["room_vertical_radius_multiplier"], 1.0)?,
            slope: num(&form["vertical_rotation"], 0.0)?,
            long: num(&shape["distance_factor"], 1.0)?,
            scale: if shape["y_scale"].is_null() { 1.0 } else { number(shape, "y_scale") },
        })
    }

    fn start(&self, hole: &mut Hole, [x, z]: [i32; 2], random: &mut Random) {
        let most = f64::from(FAR * 16 - 16);
        for _ in 0..self.count.int(random) {
            let at = [x * 16 + upto(random, 15), self.height.int(random), z * 16 + upto(random, 15)].map(f64::from);
            if self.canyon {
                let (long, slope) = (most * self.long.float(random), self.slope.float(random));
                let thick = self.thickness.float(random);
                self.canyon(hole, at, [random.double() * TAU, slope], thick, long, random);
                continue;
            }
            let (wide, tall, floor) = (self.wide.float(random), self.tall.float(random), self.floor.float(random));
            let mut tunnels = 1;
            if random.below(4) == 0 {
                let radius = 2.5 + random.double() * 6.0;
                let high = radius * self.room.float(random);
                hole.dig(at, [radius, high], |[x, y, z]| y > floor && x * x + y * y + z * z < 1.0);
                tunnels += upto(random, 3);
            }
            for _ in 0..tunnels {
                let mut thick = self.thickness.float(random);
                // Now and then a much larger one.
                if random.below(10) == 0 {
                    thick *= 1.0 + 3.0 * random.double() * random.double();
                }
                let way = [random.double() * TAU, (random.double() - 0.5) * 0.25];
                let long = most * (0.75 + 0.25 * random.double());
                let tunnel = Tunnel { thick, size: [wide, tall], floor, long };
                tunnel.dig(hole, at, way, 0.0, random);
            }
        }
    }

    fn canyon(
        &self,
        hole: &mut Hole,
        mut at: [f64; 3],
        [mut yaw, mut pitch]: [f64; 2],
        thick: f64,
        long: f64,
        random: &mut Random,
    ) {
        // Ledges on the walls, the same all the way.
        let mut width = 1.0;
        let ledges: Vec<f64> = (0..hole.high)
            .map(|_| {
                if random.below(3) == 0 {
                    width = 1.0 + random.double() * random.double();
                }
                width * width
            })
            .collect();
        let mut turn = [0.0; 2];
        for i in 0..long as i32 {
            let along = f64::from(i) / long;
            let radius = (1.5 + (along * PI).sin() * thick) * self.wide.float(random);
            at = [at[0] + yaw.cos() * pitch.cos(), at[1] + pitch.sin(), at[2] + yaw.sin() * pitch.cos()];
            pitch = pitch * 0.7 + turn[1] * 0.05;
            yaw += turn[0] * 0.05;
            turn[0] = turn[0] * 0.5 + (random.double() - random.double()) * random.double() * 4.0;
            turn[1] = turn[1] * 0.8 + (random.double() - random.double()) * random.double() * 2.0;
            if random.below(4) == 0 || !hole.is_near(at, radius) {
                continue;
            }
            let (low, tall) = (at[1] - f64::from(hole.corner[1]), radius * self.scale);
            hole.dig(at, [radius, tall], |[x, y, z]| {
                let layer = ((low + y * tall) as usize).min(ledges.len() - 1);
                (x * x + z * z) * ledges[layer] + y * y / 6.0 < 1.0
            });
        }
    }
}

struct Tunnel {
    thick: f64,
    size: [f64; 2],
    floor: f64,
    long: f64,
}

impl Tunnel {
    /// From some part of its length to the end. Thick ones fork once.
    fn dig(&self, hole: &mut Hole, mut at: [f64; 3], [mut yaw, mut pitch]: [f64; 2], from: f64, random: &mut Random) {
        let fork = self.long * (0.25 + 0.5 * random.double());
        // Some go down steeply.
        let steep = if random.below(6) == 0 { 0.92 } else { 0.7 };
        let mut turn = [0.0; 2];
        for i in from as i32..self.long as i32 {
            let radius = 1.5 + (f64::from(i) / self.long * PI).sin() * self.thick;
            at = [at[0] + yaw.cos() * pitch.cos(), at[1] + pitch.sin(), at[2] + yaw.sin() * pitch.cos()];
            pitch = pitch * steep + turn[1] * 0.1;
            yaw += turn[0] * 0.1;
            turn[0] = turn[0] * 0.75 + (random.double() - random.double()) * random.double() * 4.0;
            turn[1] = turn[1] * 0.9 + (random.double() - random.double()) * random.double() * 2.0;
            if from == 0.0 && f64::from(i) >= fork && self.thick > 1.0 {
                for side in [-PI / 2.0, PI / 2.0] {
                    let tunnel = Tunnel { thick: 0.5 + random.double() * 0.5, ..*self };
                    tunnel.dig(hole, at, [yaw + side, pitch / 3.0], f64::from(i.max(1)), random);
                }
                return;
            }
            if random.below(4) == 0 || !hole.is_near(at, radius * self.size[0]) {
                continue;
            }
            let size = [radius * self.size[0], radius * self.size[1]];
            hole.dig(at, size, |[x, y, z]| y > self.floor && x * x + y * y + z * z < 1.0);
        }
    }
}

/// What is dug in a chunk by all tunnels that begin around it.
pub fn dug(diggers: &[Digger], family: &Family, [cx, cz]: [i32; 2], [bottom, top]: [i32; 2]) -> Vec<u8> {
    let high = top - bottom;
    let mut hole = Hole { corner: [cx * 16, bottom, cz * 16], high, bits: vec![0; high as usize * 32] };
    for (x, z) in (-FAR..=FAR).flat_map(|x| (-FAR..=FAR).map(move |z| (cx + x, cz + z))) {
        for (i, digger) in diggers.iter().enumerate() {
            let mut random = family.at([x, -1 - i as i32, z]);
            if chance(&mut random, digger.probability) {
                digger.start(&mut hole, [x, z], &mut random);
            }
        }
    }
    hole.bits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tunnel_goes_on_in_the_next_chunk() {
        let digger = Digger {
            canyon: false,
            probability: 0.2,
            height: Num::Even(0.0, 60.0),
            thickness: Num::Is(2.0),
            count: Num::Is(3.0),
            floor: Num::Is(-0.7),
            wide: Num::Is(1.0),
            tall: Num::Is(1.0),
            room: Num::Is(0.5),
            slope: Num::Is(0.0),
            long: Num::Is(1.0),
            scale: 1.0,
        };
        let family = Random::new(5).fork();
        let high = 128;
        let one = |pos| dug(std::slice::from_ref(&digger), &family, pos, [-64, 64]);
        let is = |bits: &[u8], x: usize, y: usize, z: usize| {
            let bit = (x << 4 | z) * high + y;
            bits[bit / 8] >> (bit % 8) & 1 == 1
        };
        let (mut open, mut goes_on) = (0, 0);
        for x in 0..12 {
            let (here, next) = (one([x, 0]), one([x + 1, 0]));
            for (y, z) in (0..high).flat_map(|y| (0..16).map(move |z| (y, z))).filter(|(y, z)| is(&here, 15, *y, *z)) {
                open += 1;
                goes_on += usize::from(is(&next, 0, y, z));
            }
            assert!((0..256).all(|i| !is(&here, i & 15, 0, i >> 4)), "the bottom has a hole");
        }
        // Beside a dug block there is mostly another one.
        assert!(open > 200 && goes_on * 10 > open * 7, "{goes_on} of {open}");
    }
}
