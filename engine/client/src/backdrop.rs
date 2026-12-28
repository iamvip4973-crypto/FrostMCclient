//! The banners: winter landscapes behind the main menu, drawn pixel by pixel, and Frost's logo.
//!
//! The same scenes as in the launcher (`launcher/src/art/scene.ts`), pixel for pixel. A test compares both.

use std::f64::consts::TAU;

use frost_assets::Image;
use serde_json::Value;

type Color = [u8; 3];

const LOGO: &str = include_str!("../../../launcher/src/art/logo.json");

/// What the launcher keeps, and what the player sees. The order is the launcher's.
pub const SCENES: [(&str, &str); 10] = [
    ("peaks", "Moonlit peaks"),
    ("aurora", "Aurora"),
    ("dawn", "First light"),
    ("spires", "Ice spires"),
    ("cabin", "Cabin valley"),
    ("icebergs", "Iceberg sea"),
    ("eclipse", "Eclipse"),
    ("cavern", "Ice cave"),
    ("citadel", "Citadel"),
    ("blizzard", "Blizzard"),
];

/// The number of the scene and the number its landscape grows from, of a text such as "aurora:412".
pub fn parse(banner: &str) -> Option<(usize, u32)> {
    let (scene, seed) = banner.split_once(':')?;
    let digits = (1..=3).contains(&seed.len()) && seed.bytes().all(|b| b.is_ascii_digit());
    Some((SCENES.iter().position(|s| s.0 == scene)?, seed.parse().ok().filter(|_| digits)?))
}

const fn rgb(color: u32) -> Color {
    let [_, r, g, b] = color.to_be_bytes();
    [r, g, b]
}

const STAR: Color = rgb(0xb4d2de);

const BAYER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

fn dither(x: i32, y: i32) -> f64 {
    (f64::from(BAYER[((y & 3) * 4 + (x & 3)) as usize]) + 0.5) / 16.0
}

/// Halves go up, as in the launcher.
fn round(v: f64) -> i32 {
    (v + 0.5).floor() as i32
}

/// Small numbers that are the same at every start.
struct Random(u32);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = (self.0 ^ self.0 >> 15).wrapping_mul(1 | self.0);
        t = t.wrapping_add((t ^ t >> 7).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ t >> 14) / 4_294_967_296.0
    }
}

/// Smooth noise along a line, between -1 and 1.
fn noise(seed: u32) -> impl Fn(f64) -> f64 {
    let mut random = Random(seed);
    let values: Vec<f64> = (0..256).map(|_| random.next() * 2.0 - 1.0).collect();
    move |x| {
        let (cell, part) = (x.floor(), x - x.floor());
        let blend = part * part * (3.0 - 2.0 * part);
        let at = |c: i32| values[(c & 255) as usize];
        at(cell as i32) * (1.0 - blend) + at(cell as i32 + 1) * blend
    }
}

/// Snow in the light and in the shade, rock in the light and in the shade.
type Range = [u32; 4];

/// Colours of a crystal or an iceberg: light, middle, dark and the edge.
type Ice = [u32; 4];

struct Crystal {
    x: f64,
    foot: f64,
    tall: f64,
    wide: f64,
    lean: f64,
}

/// All places, row by row.
fn pixels(width: i32, height: i32) -> impl Iterator<Item = (i32, i32)> {
    (0..height).flat_map(move |y| (0..width).map(move |x| (x, y)))
}

struct Painter {
    image: Image,
    width: i32,
    height: i32,
    /// The same as numbers with a fraction.
    w: f64,
    h: f64,
    seed: u32,
    /// Small numbers for this picture.
    random: Random,
    /// Size of a moon, a tree and so on, compared with the launcher's home page.
    scale: f64,
    /// Where in its loop the picture is, from 0 to 1.
    time: f64,
}

impl Painter {
    fn next(&mut self) -> f64 {
        self.random.next()
    }

    /// A part of the picture moved by up to `by`.
    fn moved(&mut self, value: f64, by: f64) -> f64 {
        if self.seed == 0 { value } else { value + (self.next() - 0.5) * 2.0 * by }
    }

    /// Swings between -1 and 1, `rounds` times in a loop, so that the end meets the start.
    fn wave(&self, rounds: f64, own: f64) -> f64 {
        ((self.time * rounds + own) * TAU).sin()
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        ((0..self.width).contains(&x) && (0..self.height).contains(&y)).then(|| (y * self.width + x) as usize)
    }

    fn put(&mut self, x: i32, y: i32, [r, g, b]: Color) {
        if let Some(at) = self.at(x, y) {
            self.image.rgba[at] = [r, g, b, 255];
        }
    }

    /// Puts a part of a colour over what is there.
    fn tint(&mut self, x: i32, y: i32, color: u32, strength: f64) {
        let Some(at) = self.at(x, y) else { return };
        for (old, new) in self.image.rgba[at].iter_mut().zip(rgb(color)) {
            let old_value = f64::from(*old);
            *old = (old_value + (f64::from(new) - old_value) * strength).round_ties_even() as u8;
        }
    }

    /// Ice that catches the light for a moment.
    fn glint(&mut self, x: i32, y: i32, own: f64) {
        let light = self.wave(1.0, own);
        if light < 0.86 {
            return;
        }
        self.put(x, y, [255; 3]);
        if light >= 0.95 {
            [[1, 0], [-1, 0], [0, 1], [0, -1]].iter().for_each(|[dx, dy]| self.tint(x + dx, y + dy, 0xffffff, 0.6));
        }
    }

    /// Loose snow. Every flake falls to where the next one below it began.
    fn snow(&mut self, seed: u32) {
        let mut random = Random(seed);
        for _ in 0..(self.w / 7.0).ceil() as i32 {
            let x = random.next() * self.w;
            let near = random.next() > 0.5;
            let (gap, color) = if near { (44.0, rgb(0xd9eef6)) } else { (26.0, rgb(0x7fa3b2)) };
            let own = random.next();
            let mut y = (own + self.time - 1.0) * gap;
            while y < self.h {
                self.put((x + self.wave(1.0, own) * 1.5).floor() as i32, y.floor() as i32, color);
                y += gap;
            }
        }
    }

    /// A blend of colours from the top down to the horizon.
    fn sky(&mut self, colors: &[u32], horizon: f64, curve: f64) {
        let steps = colors.len() - 1;
        for y in 0..horizon.ceil() as i32 {
            let position = (f64::from(y) / horizon).powf(curve) * steps as f64;
            let band = (position as usize).min(steps - 1);
            for x in 0..self.width {
                self.put(x, y, rgb(colors[band + usize::from(position - band as f64 > dither(x, y))]));
            }
        }
    }

    fn stars(&mut self, seed: u32, count: f64, depth: f64, bright: Color, faint: Color) {
        let mut random = Random(seed + self.seed);
        for star in 0..count.ceil() as i32 {
            let (x, y) = (random.next() * self.w, random.next() * depth);
            let shine = self.wave(f64::from(1 + star % 3), f64::from(star) * 0.618);
            let limit = if random.next() > 0.7 { -0.6 } else { 0.93 };
            self.put(x as i32, y as i32, if shine > limit { bright } else { faint });
        }
    }

    fn disc(&mut self, [cx, cy]: [i32; 2], radius: i32, color: u32) {
        for (x, y) in (-radius..=radius).flat_map(|y| (-radius..=radius).map(move |x| (x, y))) {
            if f64::from(x * x + y * y) <= f64::from(radius * radius) + f64::from(radius) * 0.45 {
                self.put(cx + x, cy + y, rgb(color));
            }
        }
    }

    fn moon(&mut self, px: f64, py: f64) {
        let radius = round(9.0 * self.scale);
        let center = [round(self.moved(px, 0.06) * self.w), round(self.moved(py, 0.04) * self.h)];
        self.disc(center, radius, 0xd6ecf3);
        let k = 9.0 / f64::from(radius);
        for (x, y) in (-radius..=radius).flat_map(|y| (-radius..=radius).map(move |x| (x, y))) {
            let from = |dx: f64, dy: f64| (f64::from(x) * k + dx).powi(2) + (f64::from(y) * k + dy).powi(2);
            let inside = f64::from(x * x + y * y) <= f64::from(radius * radius) + f64::from(radius) * 0.45;
            if inside && (from(3.0, 2.0) < 7.0 || from(-4.0, -4.0) < 5.0 || from(2.0, 1.0) > 81.0) {
                self.put(center[0] + x, center[1] + y, rgb(0xa8cbd8));
            }
        }
    }

    /// Fills an outline.
    fn shape(&mut self, points: &[[f64; 2]], color: u32) {
        let rows = || points.iter().map(|p| p[1]);
        let (top, bottom) = (rows().fold(f64::MAX, f64::min), rows().fold(f64::MIN, f64::max));
        for y in top.floor() as i32..=bottom.floor() as i32 {
            let middle = f64::from(y) + 0.5;
            let mut crossings: Vec<f64> = Vec::new();
            for (i, [ax, ay]) in points.iter().enumerate() {
                let [bx, by] = points[(i + points.len() - 1) % points.len()];
                if (*ay > middle) != (by > middle) {
                    crossings.push(((bx - ax) * (middle - ay)) / (by - ay) + ax);
                }
            }
            crossings.sort_by(f64::total_cmp);
            for [from, to] in crossings.as_chunks().0 {
                (round(*from)..round(*to)).for_each(|x| self.put(x, y, rgb(color)));
            }
        }
    }

    /// A hill line with everything below it filled. Returns the height of the line at x.
    fn ridge(
        &mut self,
        seed: u32,
        base: f64,
        amount: f64,
        length: f64,
        [color, cap]: [u32; 2],
        deep: i32,
    ) -> impl Fn(i32) -> i32 + use<> {
        let (big, small) = (noise(seed + self.seed), noise(seed + self.seed + 1));
        let top = move |x: i32| {
            let x = f64::from(x);
            round(base - big(x / length + 40.0) * amount - small(x / (length / 4.0) + 40.0) * amount * 0.28)
        };
        for x in 0..self.width {
            let from = top(x);
            (from..self.height).for_each(|y| self.put(x, y, rgb(if y < from + deep { cap } else { color })));
        }
        top
    }

    /// Mountains: place of the summit as a part of the picture, and how wide they are.
    fn peaks(&mut self, list: &[[f64; 3]], [snow_lit, snow_dark, rock_lit, rock_dark]: Range, base: i32, salt: u32) {
        for (index, [px, py, spread]) in list.iter().enumerate() {
            let own = salt + index as u32 + self.seed * 31;
            let (wobble, rough) = (noise(own), noise(own + 500));
            let summit_x = f64::from(round(self.moved(*px, 0.05) * self.w));
            let summit_y = round(self.moved(*py, 0.05) * self.h);
            let tall = f64::from(base - summit_y);
            for y in summit_y.max(0)..base {
                let (down, h) = (f64::from(y - summit_y), f64::from(y));
                let left = summit_x - down * spread + wobble(h / 5.0) * (down * 0.35).min(6.0);
                let right = summit_x + down * spread * 1.08 + wobble(h / 4.0 + 90.0) * (down * 0.35).min(7.0);
                // The ridge between the lit side and the shaded side runs down in a zigzag.
                let ridge = summit_x - down * 0.16 + wobble(h / 7.0 + 40.0) * (down * 0.4).min(9.0);
                for x in round(left)..=round(right) {
                    let w = f64::from(x);
                    let lit = w > ridge;
                    let line = tall * 0.46 + rough(w / 3.0) * tall * 0.17 + rough(w / 1.3 + 30.0) * 3.0;
                    let gully = rough((w - down * if lit { 0.75 } else { -0.6 }) / 4.0 + 120.0) > 0.5;
                    let snow = down < line && !(gully && down > tall * 0.14);
                    let streak = down < line * 1.75 && rough((w - down * 0.8) / 2.5 + 60.0) > 0.5;
                    let color = match (snow || streak, lit) {
                        (true, true) => snow_lit,
                        (true, false) => snow_dark,
                        (false, true) => rock_lit,
                        (false, false) => rock_dark,
                    };
                    self.put(x, y, rgb(color));
                }
            }
        }
    }

    fn pine(&mut self, x: i32, foot: i32, tall: i32, body: Color, snow: Option<Color>) {
        let tier = round(f64::from(tall) / 4.0).max(3);
        for row in 0..tall {
            let within = row % tier;
            let half = (f64::from(row) * 0.24 + f64::from(within) * 0.55) as i32;
            let y = foot - tall + row;
            (-half..=half).for_each(|offset| self.put(x + offset, y, body));
            if let Some(snow) = snow.filter(|_| within == tier - 1 && half > 1) {
                self.put(x + half, y, snow);
                self.put(x + half - 1, y, snow);
                if half > 3 {
                    self.put(x - half + 2, y, snow);
                }
            }
        }
        self.put(x, foot, body);
        self.put(x, foot + 1, body);
    }

    /// A row of small trees along a shore.
    fn treeline(&mut self, foot: i32, color: u32) {
        let mut x = -2;
        while x < self.width {
            let tall = round((5.0 + self.next() * 6.0) * self.scale);
            self.pine(x, foot, tall, rgb(color), None);
            x += 2 + (self.next() * 3.0) as i32;
        }
    }

    /// Ice or water: the picture above the shore, darker and broken into strips.
    fn lake(&mut self, seed: u32, shore: i32, tint: Color, strength: f64) {
        let shift = noise(seed + self.seed);
        for y in shore..self.height {
            let (depth, h) = (f64::from(y - shore + 1), f64::from(y));
            let source = (shore - round(depth * 1.5)).max(0);
            let slide = round(shift(h * 0.9 + self.wave(1.0, h * 0.07) * 0.7) * (depth * 0.4).min(4.0));
            let light = shift(h * 3.1 + 70.0 + self.wave(1.0, h * 0.11) * 0.4) > 0.62;
            let part = if light { strength + 0.22 } else { strength };
            for x in 0..self.width {
                let from = source * self.width + (x + slide).clamp(0, self.width - 1);
                let [r, g, b, _] = self.image.rgba[from as usize];
                let [tr, tg, tb] = tint;
                self.put(
                    x,
                    y,
                    [(r, tr), (g, tg), (b, tb)].map(|(c, t)| round(f64::from(c) * part + f64::from(t)).min(255) as u8),
                );
            }
        }
    }

    /// A tall pointed crystal with a lit, a middle and a dark face.
    fn crystal(&mut self, Crystal { x, foot, tall, wide, lean }: &Crystal, [light, middle, dark, edge]: Ice) {
        let tip = [x + lean, foot - tall];
        let neck = |side: f64| [x + lean * 0.78 + side * wide, foot - tall * (0.78 - side.abs() * 0.07)];
        let base = |side: f64| [x + side * wide * 0.9, *foot];
        self.shape(&[tip, neck(0.15), base(0.1), base(-1.0), neck(-1.0)], dark);
        self.shape(&[tip, neck(1.0), base(1.0), base(0.1), neck(0.15)], middle);
        self.shape(&[tip, neck(1.0), base(1.0), base(0.62), neck(0.6)], light);
        // The front edge, from the tip to the neck to the foot.
        let (bend, end) = (neck(0.15), base(0.1));
        for y in round(tip[1])..foot.ceil() as i32 {
            let h = f64::from(y);
            let (from, to) = if h < bend[1] { (tip, bend) } else { (bend, end) };
            let along = (h - from[1]) / (to[1] - from[1]).max(1.0);
            self.put(round(from[0] + (to[0] - from[0]) * along), y, rgb(edge));
        }
    }

    fn iceberg(&mut self, px: f64, sea: i32, tall: f64, wide: f64, [light, middle, dark, edge]: Ice) {
        let sea = f64::from(sea);
        let x = self.moved(px, 0.05) * self.w;
        let peak = x + (self.next() - 0.4) * wide * 0.5;
        let step = sea - tall * (0.45 + self.next() * 0.2);
        let left = [[x - wide, sea + 1.0], [x - wide * 0.8, step + tall * 0.2], [peak - wide * 0.2, sea - tall]];
        let shoulder = [[x + wide * 0.4, step], [x + wide * 0.85, step + tall * 0.12]];
        let top = [peak + wide * 0.12, sea - tall * 0.92];
        self.shape(&[left[0], left[1], left[2], top, shoulder[0], shoulder[1], [x + wide, sea + 1.0]], middle);
        self.shape(&[left[0], left[1], left[2], [peak - wide * 0.05, step], [x - wide * 0.2, sea + 1.0]], dark);
        self.shape(&[left[2], top, shoulder[0], [x + wide * 0.16, step + tall * 0.16]], light);
        let foot = step + tall * 0.2;
        self.shape(&[shoulder[0], shoulder[1], [x + wide * 0.9, foot], [x + wide * 0.3, foot]], edge);
    }

    /// A log cabin with light in its windows and smoke from its chimney.
    fn cabin(&mut self, x: i32, foot: i32) {
        let scale = self.scale;
        let (wide, wall, roof) = (round(13.0 * scale), round(9.0 * scale), round(9.0 * scale));
        for y in 0..wall {
            let color = if y % 3 == 0 { 0x2b2226 } else { 0x4a3533 };
            (-wide..=wide).for_each(|part| self.put(x + part, foot - y, rgb(color)));
        }
        for y in 0..=roof {
            let half = round(f64::from(wide + 3) * (1.0 - f64::from(y) / f64::from(roof) * 0.75));
            for part in -half..=half {
                let lit = f64::from(part) > f64::from(half) * 0.3;
                let color = if y == 0 {
                    0x6d93a8
                } else if lit {
                    0xf1fafd
                } else {
                    0xb9d7e3
                };
                self.put(x + part, foot - wall - y, rgb(color));
            }
        }
        let fire = if self.wave(5.0, 0.0) + self.wave(3.0, 0.4) > 0.7 { 0.5 } else { 0.38 };
        let pane = round(3.0 * scale).max(1);
        for side in [-0.55, 0.45] {
            let left = x + round(side * f64::from(wide));
            for across in left..left + pane {
                (0..pane).for_each(|y| self.put(across, foot - round(f64::from(wall) * 0.35) - y, rgb(0xffd27a)));
                // Light on the snow in front.
                (1..(5.0 * scale).ceil() as i32).for_each(|y| self.tint(across, foot + y, 0xffc56a, fire));
            }
        }
        let drift = noise(130 + self.seed);
        let long = 26.0 * scale;
        for y in 0..long.ceil() as i32 {
            let part = f64::from(y);
            let aside =
                f64::from(wide) * 0.4 + drift(part / 6.0) * part * 0.22 + part * 0.2 + self.wave(2.0, -part / 16.0) * part * 0.09;
            let (at, y) = (x + round(aside), foot - wall - roof - y);
            self.tint(at, y, 0xc9dbe2, 0.65 - (part / long) * 0.5);
            self.tint(at + 1, y, 0xc9dbe2, 0.4 - (part / long) * 0.35);
        }
    }

    fn tower(&mut self, px: f64, foot: i32, tall: f64, half: i32, roofed: bool) {
        let x = round(px * self.w);
        let top = round(f64::from(foot) - tall);
        for y in top..self.height {
            for part in -half..=half {
                let joint = (y + (part + half) / 3 % 2) % 4 == 0;
                let lit = f64::from(part) > f64::from(half) * 0.35;
                self.put(
                    x + part,
                    y,
                    rgb(if lit {
                        0x9fb6ec
                    } else if joint {
                        0x39437f
                    } else {
                        0x4c5a9c
                    }),
                );
            }
        }
        for part in -half - 1..=half + 1 {
            self.put(x + part, top, rgb(0xe2edff));
            self.put(x + part, top - 1, rgb(0xe2edff));
            if (part + half + 1) % 3 != 2 {
                self.put(x + part, top - 2, rgb(0xc3d3fb));
            }
        }
        if roofed {
            let eaves = f64::from(top - 2);
            let [left, middle, right] = [f64::from(x - half - 1), f64::from(x) + 0.5, f64::from(x + half + 2)];
            let tip = [middle, eaves - f64::from(half) * 3.2];
            self.shape(&[[left, eaves], tip, [right, eaves]], 0x5f86d8);
            self.shape(&[[middle, eaves], tip, [right, eaves]], 0xb9dcff);
        }
        let window = x - round(f64::from(half) * 0.3);
        let mut y = top + round(5.0 * self.scale) + 2;
        while y < foot - 2 {
            let lit = self.wave(1.0, f64::from(y) * 0.37 + px * 5.0) < 0.8;
            self.put(window, y, rgb(if lit { 0xffe2a0 } else { 0xc99a5e }));
            self.put(window, y + 1, rgb(if lit { 0xffc871 } else { 0xa87748 }));
            y += round(9.0 * self.scale).max(5);
        }
    }

    /// A dark hill in front, with trees at both sides.
    fn foreground(&mut self, color: u32, snow: u32) {
        let (w, h, scale) = (self.w, self.h, self.scale);
        let hill = noise(33 + self.seed);
        let mut random = Random(12 + self.seed);
        let side = |x: i32| (f64::from(x) / w - 0.56).abs() * 2.0;
        let top = |x: i32| round(h * 0.97 - side(x).powf(1.7) * h * 0.2 + hill(f64::from(x) / (26.0 * scale)) * 3.0 * scale);
        let [r, g, b] = rgb(color);
        let mut x = -4;
        while x < self.width + 4 {
            if side(x) >= 0.34 {
                let tall = round(h * (0.08 + side(x) * 0.2 * (0.6 + random.next() * 0.6)));
                self.pine(x, top(x) + 2, tall, [r + 2, g + 9, b + 12], Some(rgb(snow)));
            }
            x += round((4.0 + (random.next() * 7.0).floor()) * scale).max(2);
        }
        for x in 0..self.width {
            (top(x)..self.height).for_each(|y| self.put(x, y, rgb(color)));
        }
    }

    fn draw_peaks(&mut self) {
        let shore = round(self.h * 0.68);
        let edge = f64::from(shore);
        self.sky(&[0x0f1214, 0x12191e, 0x16232b, 0x1c303b, 0x264250, 0x385c6c], edge, 1.3);
        self.stars(3, self.w / 5.0, edge * 0.5, STAR, rgb(0x385c6c));
        self.moon(0.79, 0.2);
        let far = [[0.08, 0.36, 1.2], [0.31, 0.29, 1.15], [0.56, 0.4, 1.3], [0.93, 0.33, 1.2]];
        let near = [[0.2, 0.43, 1.05], [0.47, 0.35, 0.95], [0.69, 0.16, 0.88], [0.88, 0.45, 1.1]];
        self.peaks(&far, [0x8eb8c8, 0x567c8d, 0x3e5e6d, 0x304c5a], shore, 40);
        self.peaks(&near, [0xcde7ef, 0x6893a5, 0x314651, 0x1e2d36], shore, 70);
        self.treeline(shore + 1, 0x1b2b33);
        self.lake(21, shore, [6, 10, 14], 0.5);
    }

    fn draw_aurora(&mut self) {
        let (w, h, scale) = (self.w, self.h, self.scale);
        let shore = round(h * 0.72);
        let edge = f64::from(shore);
        self.sky(&[0x080d1a, 0x0b1526, 0x0e2133, 0x12323f, 0x17474c], edge, 1.1);
        self.stars(5, w / 3.0, edge * 0.8, STAR, rgb(0x4d7186));
        // Height of the lower edge, length of the rays, colour below and above.
        let curtains = [(0.5, 0.34, 0x3f6fb5, 0x6d4fa8), (0.4, 0.42, 0x37c6a0, 0x2f7fa0), (0.58, 0.3, 0x7cf0bd, 0x37a6a0)];
        for (index, (at, length, low, high)) in curtains.into_iter().enumerate() {
            let wave = noise(self.seed * 7 + index as u32 * 13 + 1);
            let own = index as f64 * 0.3;
            let (sway, flow) = (self.wave(1.0, own) * 0.35, self.wave(1.0, own + 0.25) * 0.8);
            for x in 0..self.width {
                let u = f64::from(x) / scale;
                let foot = h * (at + wave(u / 34.0 + sway) * 0.17 + wave(u / 9.0 + 50.0 + flow) * 0.03);
                let rays = wave(u / 5.0 + 90.0 + flow) * 0.3 + wave(u / 1.7 + 120.0 + flow) * 0.15;
                let tall = h * length * (0.75 + rays);
                let bright = 0.55 + wave(u / 40.0 + 150.0 + sway * 2.0) * 0.5;
                for part in 0..tall.ceil().max(0.0) as i32 {
                    let part = f64::from(part);
                    let y = round(foot - part);
                    if y >= shore {
                        continue;
                    }
                    // Bright just above the lower edge, fading out upwards.
                    let shape = ((part + 1.0) / (9.0 * scale)).min(1.0) * (1.0 - part / tall).powf(1.4);
                    let steps = shape * bright * 6.0;
                    let strength = (steps.floor() + if steps % 1.0 > dither(x, y) { 1.0 } else { 0.0 }) / 5.0;
                    if strength > 0.0 {
                        self.tint(x, y, if part / tall > 0.45 { high } else { low }, strength.min(0.85));
                    }
                }
            }
        }
        let low = [[0.12, 0.5, 1.7], [0.38, 0.56, 1.9], [0.66, 0.53, 1.7], [0.9, 0.46, 1.5]];
        self.peaks(&low, [0x4d8d96, 0x24505e, 0x1a3947, 0x122a36], shore, 140);
        self.treeline(shore + 1, 0x0b1a22);
        self.lake(31, shore, [4, 12, 16], 0.62);
    }

    fn draw_dawn(&mut self) {
        let (w, h, scale) = (self.w, self.h, self.scale);
        let shore = round(h * 0.7);
        let edge = f64::from(shore);
        self.sky(&[0x161a33, 0x2a2549, 0x4b335f, 0x7d4468, 0xb75f69, 0xe58e70, 0xf6c48b], edge, 1.05);
        self.stars(8, w / 9.0, edge * 0.35, rgb(0xd9c9dc), rgb(0x6b5c86));
        let sun = [round(self.moved(0.73, 0.06) * w), round(h * 0.5)];
        self.disc(sun, round(15.0 * scale), 0xf6b184);
        self.disc(sun, round(12.0 * scale), 0xffe9bd);
        let cloud = noise(60 + self.seed);
        let drift = self.wave(1.0, 0.0) * 0.16;
        let mut y = round(h * 0.12);
        while f64::from(y) < edge * 0.7 {
            for x in 0..self.width {
                let at = f64::from(x) / (24.0 * scale) + f64::from(y * 7);
                if cloud(at + drift) > 0.42 {
                    self.tint(x, y, 0xf2a58a, 0.42);
                }
                if cloud(at + 0.15 + drift) > 0.5 {
                    self.tint(x, y + 1, 0x7a4a76, 0.5);
                }
            }
            y += 2 + round(5.0 * scale);
        }
        let far = [[0.1, 0.4, 1.4], [0.34, 0.45, 1.5], [0.92, 0.42, 1.4]];
        let near = [[0.24, 0.3, 1.0], [0.5, 0.5, 1.2], [0.98, 0.5, 1.1]];
        self.peaks(&far, [0xe7a596, 0x8a5a7c, 0x6d4a72, 0x523b63], shore, 240);
        self.peaks(&near, [0xffd9c0, 0x8d6a94, 0x4a365a, 0x2e2543], shore, 270);
        self.treeline(shore + 1, 0x251d36);
        self.lake(41, shore, [14, 8, 20], 0.66);
    }

    fn draw_spires(&mut self) {
        let (w, h, scale) = (self.w, self.h, self.scale);
        let floor = f64::from(round(h * 0.8));
        self.sky(&[0x0a0f22, 0x101a3a, 0x172a56, 0x21407a, 0x33609c], h * 0.9, 1.2);
        self.stars(11, w / 4.0, floor * 0.6, rgb(0xcfe0ff), rgb(0x4a69a6));
        self.moon(0.3, 0.2);
        for index in 0..13 {
            let tall = h * (0.2 + self.next() * 0.26);
            let x = ((f64::from(index) + self.next() * 0.7) / 12.5) * w;
            let wide = (5.0 + self.next() * 4.0) * scale;
            let lean = (self.next() - 0.5) * 14.0 * scale;
            self.crystal(&Crystal { x, foot: floor, tall, wide, lean }, [0x4a7dbb, 0x33609c, 0x26497f, 0x5b90cb]);
        }
        let _ = self.ridge(80, h * 0.79, h * 0.03, 30.0 * scale, [0x1b3766, 0x4f86bf], 1);
        // Low in the middle, and tall at the sides.
        let mut close: Vec<Crystal> = (0..12)
            .map(|index| {
                let px = (f64::from(index) + 0.2 + self.next() * 0.6) / 12.0;
                let side = (px - 0.5).abs() * 2.0;
                let tall = h * (0.12 + side * (0.4 + self.next() * 0.34));
                let foot = h * (0.86 + self.next() * 0.1);
                let wide = (tall * (0.1 + self.next() * 0.06)).max(2.0);
                let lean = (px - 0.5) * tall * 0.55 + (self.next() - 0.5) * 6.0 * scale;
                Crystal { x: px * w, foot, tall, wide, lean }
            })
            .collect();
        close.sort_by(|a, b| a.foot.total_cmp(&b.foot));
        for (index, each) in close.iter().enumerate() {
            self.crystal(each, [0xd8f2ff, 0x86c4ee, 0x3f74b4, 0xf4fcff]);
            self.glint(round(each.x + each.lean), round(each.foot - each.tall), index as f64 * 0.618);
        }
        let _ = self.ridge(90, h * 0.91, h * 0.03, 22.0 * scale, [0x142a50, 0x9fd2f2], 1);
    }

    fn draw_cabin(&mut self) {
        let (w, h, scale) = (self.w, self.h, self.scale);
        self.sky(&[0x0c1322, 0x121f33, 0x1b3047, 0x29465c, 0x3f6273, 0x5b7f8a], h * 0.75, 1.1);
        self.stars(17, w / 5.0, h * 0.4, STAR, rgb(0x5a7c90));
        self.moon(0.2, 0.2);
        let _ = self.ridge(100, h * 0.5, h * 0.13, 46.0 * scale, [0x3c5c6d, 0x86a9b5], 2);
        let hill = self.ridge(110, h * 0.62, h * 0.09, 34.0 * scale, [0x2a4656, 0x6f97a6], 2);
        let mut x = -2;
        while x < self.width {
            let tall = round((9.0 + self.next() * 9.0) * scale);
            self.pine(x, hill(x) + 2, tall, rgb(0x1d3543), None);
            x += 3 + (self.next() * 4.0 * scale) as i32;
        }
        let snow = self.ridge(120, h * 0.78, h * 0.05, 50.0 * scale, [0x7ba2b6, 0xdff1f7], 2);
        for x in 0..self.width {
            for y in snow(x) + 2..self.height {
                if f64::from(y - snow(x)) / (h * 0.2) < dither(x, y) {
                    self.put(x, y, rgb(0xa9cbd9));
                }
            }
        }
        let home = round(self.moved(0.76, 0.06) * w);
        let mut x = round(3.0 * scale);
        while x < self.width {
            if f64::from((x - home).abs()) >= 22.0 * scale && (f64::from(x) / w - 0.5).abs() >= 0.16 {
                let tall = round((20.0 + self.next() * 16.0) * scale);
                self.pine(x, snow(x) + 3, tall, rgb(0x142733), Some(rgb(0xcfe6ee)));
            }
            x += round((9.0 + self.next() * 16.0) * scale);
        }
        self.cabin(home, snow(home) + 3);
    }

    fn draw_icebergs(&mut self) {
        let (w, h, scale) = (self.w, self.h, self.scale);
        let sea = round(h * 0.6);
        let edge = f64::from(sea);
        self.sky(&[0x0d1c2b, 0x123044, 0x1b4a5c, 0x2d6d7b, 0x58979b, 0x9cc4b8], edge, 1.15);
        self.stars(23, w / 8.0, edge * 0.4, STAR, rgb(0x4d7e90));
        for px in [0.06, 0.28, 0.48, 0.66, 0.94] {
            let tall = h * (0.07 + self.next() * 0.1);
            let wide = (12.0 + self.next() * 12.0) * scale;
            self.iceberg(px, sea, tall, wide, [0x9fcdce, 0x7cb2b8, 0x568e99, 0xb3dcda]);
        }
        let bright = [0xe6f7f7, 0xa5d8df, 0x4f93a6, 0xf7ffff];
        self.iceberg(0.17, sea, h * 0.42, 34.0 * scale, bright);
        self.iceberg(0.84, sea, h * 0.34, 40.0 * scale, bright);
        self.iceberg(0.6, sea, h * 0.12, 18.0 * scale, bright);
        self.lake(51, sea, [2, 20, 30], 0.56);
        let waves = noise(140 + self.seed);
        for y in (sea + 2..self.height).step_by(2) {
            let v = f64::from(y);
            let depth = (v - edge) / (h - edge);
            let swell = self.wave(1.0, v * 0.09) * 0.5;
            for x in 0..self.width {
                if waves(f64::from(x) / ((3.0 + depth * 9.0) * scale) + v * 5.0 + swell) > 0.62 {
                    self.tint(x, y, 0xa6dbe0, 0.5 - depth * 0.3);
                }
            }
        }
        for floe in 0..7 {
            let y = round(edge + (0.2 + self.next() * 0.6) * (h - edge));
            let x = round(self.next() * w + self.wave(1.0, f64::from(floe) * 0.3) * 1.6 * scale);
            let half = round((3.0 + self.next() * 7.0) * scale);
            for part in -half..=half {
                self.put(x + part, y, rgb(0xd6f0f1));
                if part.abs() < half {
                    self.put(x + part, y + 1, rgb(0x5f9fae));
                }
            }
        }
    }

    fn draw_eclipse(&mut self) {
        let (w, h) = (self.w, self.h);
        let shore = round(h * 0.74);
        let edge = f64::from(shore);
        self.sky(&[0x0b0812, 0x150d1f, 0x25122c, 0x421a38, 0x6d2a43, 0xa3484a], edge, 1.5);
        self.stars(29, w / 4.0, edge * 0.7, rgb(0xe6cfe0), rgb(0x6d4468));
        let [cx, cy] = [round(w / 2.0), round(h * 0.42)];
        let radius = h * 0.36;
        let rim = (2.2 * self.scale).max(1.4);
        let flare = noise(150 + self.seed);
        let (slow, fast) = (self.wave(1.0, 0.0) * 0.3, self.wave(2.0, 0.2) * 0.5);
        for (x, y) in pixels(self.width, shore) {
            let [dx, dy] = [f64::from(x - cx), f64::from(y - cy)];
            let distance = dx.hypot(dy);
            if distance < radius {
                self.put(x, y, rgb(0x07050c));
            } else if distance < radius + rim {
                self.put(x, y, rgb(0xffe6cf));
            } else {
                let turn = dy.atan2(dx);
                let reach = flare(turn * 5.0 + 20.0 + slow) * 0.32 + flare(turn * 17.0 + 60.0 + fast) * 0.14;
                let glow = 1.0 - (distance - radius) / (radius * (0.45 + reach));
                if glow * 0.95 > dither(x, y) {
                    self.tint(x, y, if glow > 0.55 { 0xf4a27c } else { 0xb4505a }, 0.75);
                }
            }
        }
        let list = [[0.06, 0.4, 1.0], [0.24, 0.55, 1.2], [0.78, 0.52, 1.1], [0.95, 0.36, 1.0]];
        self.peaks(&list, [0xd9787a, 0x57304a, 0x3a2036, 0x241528], shore, 340);
        self.treeline(shore + 1, 0x1a0f1f);
        self.lake(61, shore, [8, 3, 10], 0.6);
    }

    fn draw_cavern(&mut self) {
        let (w, h, scale) = (self.w, self.h, self.scale);
        let shore = round(h * 0.7);
        self.sky(&[0x12344a, 0x1d5069, 0x2f7489, 0x56a0ac, 0x93cdcb], f64::from(shore), 1.1);
        let outside = [[0.36, 0.44, 1.2], [0.62, 0.38, 1.1]];
        self.peaks(&outside, [0xd5f0f2, 0x6ca9b8, 0x4a8497, 0x37697d], shore, 440);
        self.lake(71, shore, [2, 22, 32], 0.6);
        // Everything outside a rough opening is wall, in bands that darken outwards.
        let (rough, facet) = (noise(160 + self.seed), noise(170 + self.seed));
        let walls = [0x8ad3e4, 0x3f93b0, 0x256a88, 0x174a65, 0x103449, 0x0b2432].map(rgb);
        for (x, y) in pixels(self.width, self.height) {
            let [fx, fy] = [x, y].map(f64::from);
            let [dx, dy] = [(fx / w - 0.5) / 0.4, (fy / h - 0.46) / 0.5];
            let turn = dy.atan2(dx);
            let edge = 1.0 + rough(turn * 4.0 + 20.0) * 0.13 + rough(turn * 13.0 + 70.0) * 0.06;
            let out = (dx.hypot(dy) - edge) / 0.95;
            if out < 0.0 {
                continue;
            }
            let block = ((fx - fy) / scale / 13.0).floor() * 3.7;
            let cut = facet((fx + fy * 0.7) / scale / 9.0 + block) * 0.11;
            let level = if out < 0.035 { 0.0 } else { (1.0 + (out + cut) * 6.0).max(1.0) };
            let band = level as usize + usize::from(level % 1.0 > dither(x, y));
            self.put(x, y, walls[band.min(5)]);
        }
        let mut x = 0;
        while x < self.width {
            let fx = f64::from(x);
            let side = (fx / w - 0.5).abs() * 2.0;
            let tall = h * (0.06 + self.next() * 0.12 + side * 0.16);
            let half = (tall * 0.13).max(1.5);
            self.shape(&[[fx - half, -1.0], [fx, tall], [fx + half, -1.0]], 0x2f7c9a);
            self.shape(&[[fx, -1.0], [fx, tall], [fx + half, -1.0]], 0x8fd6e8);
            self.glint(x, tall as i32, fx * 0.618);
            x += round((5.0 + self.next() * 9.0) * scale);
        }
        for px in [0.05, 0.12, 0.19, 0.83, 0.9, 0.97] {
            let tall = h * (0.2 + self.next() * 0.24);
            let lean = (0.5 - px) * tall * 0.5;
            let each = Crystal { x: px * w, foot: h, tall, wide: tall * 0.14, lean };
            self.crystal(&each, [0xd2f6ff, 0x69c5e0, 0x2b7d9e, 0xf2fdff]);
            self.glint(round(px * w + lean), round(h - tall), px * 7.0);
        }
    }

    fn draw_citadel(&mut self) {
        let (w, h, scale) = (self.w, self.h, self.scale);
        self.sky(&[0x0c0d20, 0x151736, 0x222552, 0x363b78, 0x565b9d, 0x8285bd], h * 0.78, 1.25);
        self.stars(37, w / 4.0, h * 0.5, rgb(0xdfe2ff), rgb(0x6167a6));
        let middle = [round(w / 2.0), round(h * 0.42)];
        self.disc(middle, round(h * 0.34), 0x494e8c);
        self.disc(middle, round(h * 0.31), 0x7278b8);
        let _ = self.ridge(180, h * 0.64, h * 0.1, 40.0 * scale, [0x3a3f7a, 0x7c82c0], 2);
        let foot = round(h * 0.84);
        for x in round(w * 0.04)..(w * 0.96).ceil() as i32 {
            let top = round(f64::from(foot) - h * 0.1) - if x / 3 % 2 == 1 { 2 } else { 0 };
            for y in top..self.height {
                let joint = (y + x / 4 % 2 * 2) % 4 == 0;
                self.put(
                    x,
                    y,
                    rgb(if y == top {
                        0xcddafc
                    } else if joint {
                        0x2f376c
                    } else {
                        0x414c8c
                    }),
                );
            }
        }
        // Position, height and half width as shares, and whether it has a roof.
        let towers = [
            (0.07, 0.3, 6.0, true),
            (0.16, 0.5, 8.0, true),
            (0.26, 0.26, 5.0, false),
            (0.76, 0.28, 6.0, false),
            (0.86, 0.44, 7.0, true),
            (0.95, 0.24, 5.0, true),
        ];
        for (px, tall, half, roof) in towers {
            let tall = (tall + self.next() * 0.12) * h;
            self.tower(px, foot, tall, round(half * scale).max(2), roof);
        }
    }

    fn draw_blizzard(&mut self) {
        let (w, h, scale) = (self.w, self.h, self.scale);
        self.sky(&[0x2a3a45, 0x3b505d, 0x506976, 0x6b8591, 0x8aa2ab], h * 0.8, 1.0);
        let layers = [
            (0.46, [0x728c98, 0x8ba4ae], 0x5f7986, None),
            (0.57, [0x5b7581, 0x8da6b0], 0x48616e, None),
            (0.69, [0x435c69, 0x9bb3bc], 0x2c434f, Some(rgb(0xbfd2da))),
        ];
        for (index, (base, hill, pine, snow)) in layers.into_iter().enumerate() {
            let step = index as f64;
            let top = self.ridge(190 + index as u32 * 9, h * base, h * 0.12, (40.0 - step * 6.0) * scale, hill, 2);
            let mut x = 0;
            while x < self.width {
                let tall = round((7.0 + step * 5.0 + self.next() * 7.0) * scale);
                self.pine(x, top(x) + 2, tall, rgb(pine), snow);
                x += round((4.0 + self.next() * 7.0) * scale).max(2);
            }
        }
        let _ = self.ridge(230, h * 0.84, h * 0.05, 40.0 * scale, [0xa9bec7, 0xdbe8ec], 2);
        let gust = noise(240 + self.seed);
        let (rise, rush) = (self.wave(1.0, 0.0) * 0.5, self.wave(1.0, 0.25) * 0.6);
        for (x, y) in pixels(self.width, self.height) {
            let [fx, fy] = [x, y].map(f64::from);
            let band =
                gust((fy + fx * 0.35) / (13.0 * scale) + rise) * 0.5 + gust((fx - fy * 0.5) / (37.0 * scale) + 80.0 + rush) * 0.5;
            if (band - 0.1) * 1.3 > dither(x, y) {
                self.tint(x, y, 0xb4c8d0, 0.45);
            }
        }
        for _ in 0..(w * h / 90.0).ceil() as i32 {
            // Against the slope of the streaks: once across and twice down in a loop.
            let x = (((self.next() + 1.0 - self.time) % 1.0) * w) as i32;
            let y = (((self.next() + self.time * 2.0) % 1.0) * h) as i32;
            let long = if self.next() > 0.6 { 3 } else { 1 };
            for part in 0..long {
                self.put(x + part * 2, y - part, rgb(0xeef6f8));
                if long > 1 {
                    self.tint(x + part * 2 + 1, y - part, 0xeef6f8, 0.6);
                }
            }
        }
    }
}

/// A scene in this many art pixels, at a time from 0 to 1 of its loop.
pub fn scene((scene, seed): (usize, u32), width: i32, height: i32, time: f64) -> Image {
    let empty = Image { width: width as usize, height: height as usize, rgba: vec![[0; 4]; (width * height) as usize] };
    let (w, h) = (f64::from(width), f64::from(height));
    let scale = (h / 145.0).clamp(0.3, 1.4);
    let mut painter = Painter { image: empty, width, height, w, h, seed, random: Random(seed * 977 + 5), scale, time };
    // The colours of the hill in front and of the snow on its trees, and whether snow falls.
    let (front, snow) = match SCENES[scene].0 {
        "aurora" => {
            painter.draw_aurora();
            (Some([0x0b1a20, 0x4f9c97]), false)
        }
        "dawn" => {
            painter.draw_dawn();
            (Some([0x1c1626, 0xb98296]), false)
        }
        "spires" => {
            painter.draw_spires();
            (Some([0x0d1930, 0x6fa6df]), true)
        }
        "cabin" => {
            painter.draw_cabin();
            (None, true)
        }
        "icebergs" => {
            painter.draw_icebergs();
            (Some([0x0a1a24, 0x5fb0bd]), false)
        }
        "eclipse" => {
            painter.draw_eclipse();
            (Some([0x150d18, 0x8c4a5c]), false)
        }
        "cavern" => {
            painter.draw_cavern();
            (None, false)
        }
        "citadel" => {
            painter.draw_citadel();
            (Some([0x10142a, 0x7f8fd0]), true)
        }
        "blizzard" => {
            painter.draw_blizzard();
            (Some([0x1c2a33, 0xb9cfd8]), false)
        }
        _ => {
            painter.draw_peaks();
            (Some([0x11191e, 0x78a0b0]), true)
        }
    };
    if let Some([ground, trees]) = front {
        painter.foreground(ground, trees);
    }
    if snow {
        painter.snow(55 + seed);
    }
    if seed % 2 == 1 {
        painter.image.rgba.chunks_exact_mut(width as usize).for_each(<[_]>::reverse);
    }
    painter.image
}

type Outline = Vec<[f32; 2]>;

/// Whether a point is inside. Even and odd crossings, so that holes stay open.
fn covers(shapes: &[Outline], x: f32, y: f32) -> bool {
    let mut inside = false;
    for points in shapes {
        for (i, [ax, ay]) in points.iter().enumerate() {
            let [bx, by] = points[(i + points.len() - 1) % points.len()];
            if (*ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
                inside = !inside;
            }
        }
    }
    inside
}

/// Parts of the logo, as wide as `width` pixels: the mark alone, or the words beside it.
pub fn logo(words: bool, width: usize) -> Image {
    let outlines: Value = serde_json::from_str(LOGO).unwrap_or_default();
    let part = |name: &str| serde_json::from_value::<Vec<Outline>>(outlines[name].clone()).unwrap_or_default();
    // The part of the original picture, and the shapes with their colours.
    let (area, shapes) = if words {
        ([472.0, 577.0, 593.0, 64.0], vec![(part("wordmark"), rgb(0xf2f6f9))])
    } else {
        ([653.0, 309.0, 272.5, 234.0], vec![(part("mark"), rgb(0xf2f6f9)), (part("shard"), rgb(0x8ccbf0))])
    };
    let unit = area[2] / width as f32;
    let height = (area[3] / unit).ceil() as usize;
    let mut rgba = Vec::with_capacity(width * height);
    for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
        let best = shapes.iter().map(|(shape, color)| {
            let inside = |i: usize| {
                let within = |at: usize, step: usize| (at as f32 + (step as f32 + 0.5) / 4.0) * unit;
                covers(shape, area[0] + within(x, i % 4), area[1] + within(y, i / 4))
            };
            ((0..16).filter(|i| inside(*i)).count(), *color)
        });
        let (hits, [r, g, b]) = best.max_by_key(|b| b.0).unwrap_or((0, [0; 3]));
        rgba.push([r, g, b, (hits * 255 / 16) as u8]);
    }
    Image { width, height, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_is_the_same_as_in_the_launcher() {
        let lines: Vec<(String, u32, f64, u32)> =
            serde_json::from_str(include_str!("../../../launcher/src/art/scene.check.json")).unwrap();
        assert_eq!(lines.len(), SCENES.len() * 3);
        let wrong: Vec<_> = lines
            .iter()
            .filter(|(name, seed, time, expected)| {
                let banner = parse(&format!("{name}:{seed}")).unwrap();
                let bytes = scene(banner, 160, 90, *time).rgba;
                let sum = bytes.iter().flatten().fold(0x811c_9dc5, |sum: u32, b| (sum ^ u32::from(*b)).wrapping_mul(0x0100_0193));
                sum != *expected
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn a_banner_is_read_as_the_launcher_writes_it() {
        assert_eq!(parse("aurora:412"), Some((1, 412)));
        for bad in ["", "aurora", "aurora:", "aurora:-1", "aurora:+1", "aurora:1000", "volcano:7"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_logo_has_both_colours() {
        let mark = logo(false, 60);
        assert_eq!((mark.width, mark.height), (60, 52));
        assert!([[0xf2, 0xf6, 0xf9, 255], [0x8c, 0xcb, 0xf0, 255]].iter().all(|c| mark.rgba.contains(c)));
        assert!(logo(true, 120).rgba.iter().filter(|p| p[3] == 255).count() > 300);
    }
}
