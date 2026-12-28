//! Perlin's improved noise (2002), and sums of it.

use serde_json::Value;

use super::random::{Family, Random};

const SLOPES: [[f64; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, -1.0],
];

pub fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

fn smooth(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Far from the middle of the world numbers would lose their small digits.
fn wrapped(v: f64) -> f64 {
    const SPAN: f64 = 33_554_432.0;
    if v.abs() < SPAN / 2.0 { v } else { v - (v / SPAN + 0.5).floor() * SPAN }
}

/// `f64::floor` is a call into a library on processors for which nothing newer than SSE2 may be assumed.
fn floor(v: f64) -> i64 {
    let whole = v as i64;
    whole - i64::from(v < whole as f64)
}

struct Perlin {
    order: Box<[u8; 256]>,
    offset: [f64; 3],
}

impl Perlin {
    fn new(random: &mut Random) -> Self {
        let offset = std::array::from_fn(|_| random.double() * 256.0);
        let mut order = Box::new(std::array::from_fn(|i| i as u8));
        for i in 0..256 {
            order.swap(i, i + random.below(256 - i as u32) as usize);
        }
        Self { order, offset }
    }

    /// `step` flattens the noise into layers of this height, but not above `most`. 0 for none.
    fn at(&self, [x, y, z]: [f64; 3], step: f64, most: f64) -> f64 {
        let [x, y, z] = [x + self.offset[0], y + self.offset[1], z + self.offset[2]];
        let [cx, cy, cz] = [floor(x), floor(y), floor(z)];
        let [x, y, z] = [x - cx as f64, y - cy as f64, z - cz as f64];
        let layer = layer(y, step, most);
        let order = |i: i64| i64::from(self.order[(i & 255) as usize]);
        let (a, b) = (order(cx), order(cx + 1));
        let [aa, ab, ba, bb] = [order(a + cy), order(a + cy + 1), order(b + cy), order(b + cy + 1)];
        let low = y - layer;
        let slope = |hash: i64, x: f64, y: f64, z: f64| {
            let [a, b, c] = SLOPES[(order(hash) & 15) as usize];
            a * x + b * y + c * z
        };
        let (u, v, w) = (smooth(x), smooth(y), smooth(z));
        let side = |c: i64, z: f64| {
            let below = lerp(u, slope(aa + c, x, low, z), slope(ba + c, x - 1.0, low, z));
            let above = lerp(u, slope(ab + c, x, low - 1.0, z), slope(bb + c, x - 1.0, low - 1.0, z));
            lerp(v, below, above)
        };
        lerp(w, side(cz, z), side(cz + 1, z - 1.0))
    }

    /// Adds a whole column, `weight` times. Between the corners of a cell the noise is a simple function of the height, so
    /// they are looked up only once for each cell.
    fn add(&self, x: f64, z: f64, layers: &Layers, weight: f32, out: &mut [f32]) {
        let (x, z) = (x + self.offset[0], z + self.offset[2]);
        let (cx, cz) = (floor(x), floor(z));
        let (x, z) = (x - cx as f64, z - cz as f64);
        let (u, w) = (smooth(x) as f32, smooth(z) as f32);
        let (x, z) = (x as f32, z as f32);
        let order = |i: i64| i64::from(self.order[(i & 255) as usize]);
        let (a, b) = (order(cx), order(cx + 1));
        let mix = |t: f32, a: f32, b: f32| a + t * (b - a);
        let mut start = 0;
        for &(cell, end) in &layers.cells {
            // What the four corners at one height give, apart from the height, and for each unit of height.
            let side = |up: i64| {
                let (a, b) = (order(a + cell + up), order(b + cell + up));
                let corner = |hash: i64, x: f32, z: f32| {
                    let [a, b, c] = SLOPES[(order(hash) & 15) as usize].map(|v| v as f32);
                    [a * x + c * z, b]
                };
                let corners = [corner(a + cz, x, z), corner(b + cz, x - 1.0, z)];
                let far = [corner(a + cz + 1, x, z - 1.0), corner(b + cz + 1, x - 1.0, z - 1.0)];
                [0, 1].map(|i| mix(w, mix(u, corners[0][i], corners[1][i]), mix(u, far[0][i], far[1][i])))
            };
            let ([near, rise], [far, fall]) = (side(0), side(1));
            let far = far - fall;
            let heights = layers.low[start..end].iter().zip(&layers.way[start..end]);
            for (out, (low, way)) in out[start..end].iter_mut().zip(heights) {
                *out += mix(*way, near + rise * low, far + fall * low) * weight;
            }
            start = end;
        }
    }
}

/// The heights of a column in one octave.
#[derive(Default)]
struct Layers {
    /// The cell of noise, and where the next one begins in the lists below.
    cells: Vec<(i64, usize)>,
    /// Height in the cell, flattened, and how far it is on the way to the next cell.
    low: Vec<f32>,
    way: Vec<f32>,
}

impl Layers {
    /// Steps and limits as for [`Perlin::at`].
    fn set(&mut self, octave: &Perlin, heights: impl Iterator<Item = f64>, step: f64, limit: impl Fn(usize) -> f64) {
        self.cells.clear();
        self.low.clear();
        self.way.clear();
        for (i, y) in heights.enumerate() {
            let y = y + octave.offset[1];
            let cell = floor(y);
            let y = y - cell as f64;
            let flat = layer(y, step, limit(i));
            self.low.push((y - flat) as f32);
            self.way.push(smooth(y) as f32);
            match self.cells.last_mut() {
                Some(last) if last.0 == cell => last.1 = i + 1,
                _ => self.cells.push((cell, i + 1)),
            }
        }
    }
}

fn layer(y: f64, step: f64, most: f64) -> f64 {
    if step == 0.0 {
        return 0.0;
    }
    let top = if most >= 0.0 && most < y { most } else { y };
    floor(top / step + f64::from(1.0e-7f32)) as f64 * step
}

/// Two sums of octaves, the second a little finer, so that their grids never meet.
pub struct Noise {
    /// Two noises, their frequency and their weight.
    octaves: Vec<([Perlin; 2], f64, f64)>,
}

/// How much larger the amplitudes in the files are than a single octave comes out.
const SINGLE: f64 = 1.146_466_659_552_078;
const SECOND: f64 = 1.018_126_888_217_522_7;

impl Noise {
    /// `name` as in Minecraft's files, for example `minecraft:temperature`.
    pub fn new(family: &Family, name: &str, form: &Value) -> Option<Self> {
        let base = form["base_octave"].as_i64()? as i32;
        let count = form["octave_count"].as_u64().unwrap_or(1) as usize;
        let weights: Vec<f64> = (0..count)
            .map(|i| form["amplitude_modifiers"].get(i).and_then(Value::as_f64).unwrap_or(1.0) * 0.5f64.powi(i as i32))
            .collect();
        // Found by comparing with the values that Minecraft gives: the base is for octaves of even weight.
        let even = 2.0 - 0.5f64.powi(count as i32 - 1);
        let uneven = weights.iter().sum::<f64>() / even / weights.iter().map(|w| w * w).sum::<f64>().sqrt();
        let scale = form["base_amplitude"].as_f64()? / SINGLE * uneven;
        let mut random = family.named(name);
        let mut layer = || {
            let family = random.fork();
            let octave = |i: usize| Perlin::new(&mut family.named(&format!("octave_{}", base + i as i32)));
            (0..count).map(|i| (weights[i] != 0.0).then(|| octave(i))).collect::<Vec<_>>()
        };
        let (first, second) = (layer(), layer());
        let octaves = first.into_iter().zip(second).enumerate();
        let octaves = octaves.filter_map(|(i, (a, b))| Some(([a?, b?], 2f64.powi(base + i as i32), weights[i] * scale)));
        Some(Self { octaves: octaves.collect() })
    }

    /// Columns next to each other: places on the ground, heights, and the values, one column after the other.
    pub fn columns(&self, places: &[[f64; 2]], heights: impl Iterator<Item = f64> + Clone, out: &mut [f32]) {
        out.fill(0.0);
        let mut layers = Layers::default();
        for ([a, b], frequency, weight) in &self.octaves {
            for (octave, frequency) in [(a, *frequency), (b, SECOND * frequency)] {
                layers.set(octave, heights.clone().map(|y| wrapped(y * frequency)), 0.0, |_| 0.0);
                for ([x, z], out) in places.iter().zip(out.chunks_exact_mut(layers.low.len())) {
                    octave.add(wrapped(x * frequency), wrapped(z * frequency), &layers, *weight as f32, out);
                }
            }
        }
    }

    #[inline(never)]
    pub fn at(&self, place: [f64; 3]) -> f64 {
        let octave = |([a, b], frequency, weight): &([Perlin; 2], f64, f64)| {
            let one = a.at(place.map(|v| wrapped(v * frequency)), 0.0, 0.0);
            let two = b.at(place.map(|v| wrapped(v * SECOND * frequency)), 0.0, 0.0);
            (one + two) * weight
        };
        self.octaves.iter().map(octave).sum()
    }
}

/// The noise that has shaped hills and overhangs since the first versions: two noises, and a third that chooses between them.
pub struct Blended {
    low: Vec<Perlin>,
    high: Vec<Perlin>,
    choice: Vec<Perlin>,
    /// How fast it changes along the ground and upwards.
    scale: [f64; 2],
    /// How much slower the choice does.
    factor: [f64; 2],
    smear: f64,
}

impl Blended {
    pub fn new(random: &mut Random, form: &Value) -> Option<Self> {
        // The finest is made last.
        let mut octaves = |count: usize| (0..count).map(|_| Perlin::new(random)).collect::<Vec<_>>();
        let (low, high, choice) = (octaves(16), octaves(16), octaves(8));
        let number = |key: &str| form[key].as_f64();
        Some(Self {
            low,
            high,
            choice,
            scale: [number("xz_scale")? * 684.412, number("y_scale")? * 684.412],
            factor: [number("xz_factor")?, number("y_factor")?],
            smear: number("smear_scale_multiplier")?,
        })
    }

    /// As [`Noise::columns`].
    pub fn columns(&self, places: &[[f64; 2]], heights: &[f64], out: &mut [f32]) {
        let step = self.scale[1] * self.smear;
        let [flat, up] = self.factor;
        let tall = heights.len();
        // The layers are the same for all columns, so that one octave after the other is worked out.
        let sum = |octaves: &[Perlin], slower: [f64; 2], out: &mut [f32], wanted: &[bool]| {
            let mut layers = Layers::default();
            let mut frequency = 1.0;
            out.fill(0.0);
            for octave in octaves {
                let y = |i: usize| heights[i] * self.scale[1] / slower[1];
                let at = (0..tall).map(|i| wrapped(y(i) * frequency));
                layers.set(octave, at, step / slower[1] * frequency, |i| y(i) * frequency);
                for (i, ([x, z], out)) in places.iter().zip(out.chunks_exact_mut(tall)).enumerate() {
                    if wanted[i] {
                        let [x, z] = [x, z].map(|v| wrapped(v * self.scale[0] / slower[0] * frequency));
                        octave.add(x, z, &layers, (1.0 / frequency) as f32, out);
                    }
                }
                frequency /= 2.0;
            }
        };
        let mut choice = vec![0.0; out.len()];
        sum(&self.choice, [flat, up], &mut choice, &vec![true; places.len()]);
        choice.iter_mut().for_each(|c| *c = ((*c / 10.0 + 1.0) / 2.0).clamp(0.0, 1.0));
        let wanted = |test: fn(&f32) -> bool| choice.chunks_exact(tall).map(|c| c.iter().any(test)).collect::<Vec<_>>();
        sum(&self.low, [1.0; 2], out, &wanted(|c| *c < 1.0));
        let mut high = vec![0.0; out.len()];
        sum(&self.high, [1.0; 2], &mut high, &wanted(|c| *c > 0.0));
        for ((out, high), choice) in out.iter_mut().zip(high).zip(choice) {
            *out = (*out + choice * (high - *out)) / (512.0 * 128.0);
        }
    }

    #[inline(never)]
    pub fn at(&self, [x, y, z]: [f64; 3]) -> f64 {
        let place = [x * self.scale[0], y * self.scale[1], z * self.scale[0]];
        let step = self.scale[1] * self.smear;
        let sum = |octaves: &[Perlin], [x, y, z]: [f64; 3], step: f64| {
            let mut frequency = 1.0;
            let mut sum = 0.0;
            for octave in octaves {
                let at = [x, y, z].map(|v| wrapped(v * frequency));
                sum += octave.at(at, step * frequency, y * frequency) / frequency;
                frequency /= 2.0;
            }
            sum
        };
        let [flat, up] = self.factor;
        let choice = (sum(&self.choice, [place[0] / flat, place[1] / up, place[2] / flat], step / up) / 10.0 + 1.0) / 2.0;
        let low = if choice < 1.0 { sum(&self.low, place, step) / 512.0 } else { 0.0 };
        let high = if choice > 0.0 { sum(&self.high, place, step) / 512.0 } else { 0.0 };
        let chosen = if choice <= 0.0 {
            low
        } else if choice >= 1.0 {
            high
        } else {
            lerp(choice, low, high)
        };
        chosen / 128.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::land::random::Random;

    /// What Minecraft 26.4.1 gave at two places in a world of this seed.
    #[test]
    fn noise_is_the_same_as_in_minecraft() {
        let family = Random::new(-3_316_621_225_938_128_213).fork();
        let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
        let form = serde_json::json!({"amplitude_modifiers": [1.0, 1.0, 1.0, 0.0], "base_amplitude": 0.938_173_258_775_100_5, "base_octave": -3, "octave_count": 4});
        let offset = Noise::new(&family, "minecraft:offset", &form).unwrap();
        assert!(near(offset.at([-48.0, 0.0, -57.0]) * 4.0, 0.8374555));
        assert!(near(offset.at([250.0, 0.0, -750.0]) * 4.0, -0.12900683));
        let form = serde_json::json!({ "base_amplitude": 0.955388882960065, "base_octave": -5 });
        let gap = Noise::new(&family, "minecraft:ore_gap", &form).unwrap();
        assert!(near(-0.3 - gap.at([-192.0, -43.0, -228.0]), -0.282_650_6));
        assert!(near(-0.3 - gap.at([1000.0, 60.0, -3000.0]), 0.074_080_35));
    }

    #[test]
    fn columns_are_the_same_as_single_places() {
        let family = Random::new(5).fork();
        let form = serde_json::json!({ "base_amplitude": 1.0, "base_octave": -4, "octave_count": 5 });
        let noise = Noise::new(&family, "minecraft:any", &form).unwrap();
        let form = serde_json::json!({ "xz_scale": 0.25, "y_scale": 0.125, "xz_factor": 80, "y_factor": 160, "smear_scale_multiplier": 8 });
        let blended = Blended::new(&mut Random::new(7), &form).unwrap();
        let (places, heights) = ([[-17.0, 4000.0], [90_000.0, -3.0]], [-64.0, -61.0, 0.0, 8.0, 200.0]);
        let (mut a, mut b) = ([0.0; 10], [0.0; 10]);
        noise.columns(&places, heights.iter().copied(), &mut a);
        blended.columns(&places, &heights, &mut b);
        for i in 0..10 {
            let ([x, z], y) = (places[i / 5], heights[i % 5]);
            assert!((f64::from(a[i]) - noise.at([x, y, z])).abs() < 1e-5);
            assert!((f64::from(b[i]) - blended.at([x, y, z])).abs() < 1e-5);
        }
    }
}
