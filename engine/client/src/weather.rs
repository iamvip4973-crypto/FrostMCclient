//! Sun, moon, stars, clouds, rain and snow, and what the air looks like from inside water or lava.

use std::f32::consts::{PI, TAU};

use frost_net::Nbt;
use frost_render::{Atlas, BRIGHT, Batch, NO_FOG, Point, Sky};
use frost_world::Fluid;
use glam::{DVec3, IVec3, Vec3, Vec4};

use crate::bodies::Stage;
use crate::game::Game;

/// How hard it rains, and the open columns around the player.
#[derive(Debug, Default)]
pub struct Weather {
    pub rain: f32,
    pub thunder: f32,
    /// Ticks for which the sky is bright from a lightning.
    pub flash: u32,
    pub columns: Vec<Column>,
}

#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub x: i32,
    pub z: i32,
    /// The lowest block with nothing but sky above, and the end of what is drawn.
    pub low: i32,
    pub high: i32,
    pub snow: bool,
}

/// How far rain is drawn.
const RADIUS: i32 = 10;
/// A cloud's cell in blocks.
const CELL: f32 = 12.0;
/// How many cells away clouds are drawn.
const CLOUDS: i32 = 85;

/// A number that is always the same for the same place, 0 to 1.
fn random(x: i32, z: i32) -> f32 {
    let n = (x.wrapping_mul(374_761_393)).wrapping_add(z.wrapping_mul(668_265_263));
    let n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65536.0
}

fn point(position: Vec3, uv: [f32; 2], color: Vec4) -> Point {
    let color = color.to_array().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8);
    Point { position, uv, color, flags: BRIGHT | NO_FOG, ..Point::default() }
}

/// The sides of the clouds that can be seen from a place, kept from frame to frame.
#[derive(Default)]
pub struct Sides {
    /// The cell above the eyes, and whether the clouds are above or below.
    seen: Option<([i32; 2], bool, bool)>,
    from: DVec3,
    /// Near to far: distance, corners from there and brightness.
    quads: Vec<(f32, [Vec3; 4], f32)>,
}

impl Game {
    /// A value of the surroundings, such as `visual/sky_color`.
    /// Near other biomes it is a mixture.
    pub fn visual(&self, name: &str, at: DVec3, default: Vec4, partial: f32) -> Vec4 {
        let clock = self.seen_clock();
        let value = |biome: Option<usize>| {
            let own = biome.and_then(|b| self.biome_attributes.get(b)).and_then(|b| b.get(name)).copied();
            self.environment.get(name, own, default, clock, partial)
        };
        let near = self.biomes_near(at);
        if near.len() < 2 {
            return value(near.first().map(|b| b.0));
        }
        let all: f32 = near.iter().map(|b| b.1).sum();
        near.iter().map(|&(biome, weight)| value(Some(biome)) * (weight / all)).sum()
    }

    /// Biomes up to ten blocks away. Those that are near count more, so that nothing jumps on the way.
    fn biomes_near(&self, at: DVec3) -> Vec<(usize, f32)> {
        let mut near: Vec<(usize, f32)> = Vec::new();
        for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (f64::from(x), f64::from(z)))) {
            // Biomes are kept for cubes of four blocks.
            let middle = DVec3::new(((at.x / 4.0).floor() + x + 0.5) * 4.0, at.y, ((at.z / 4.0).floor() + z + 0.5) * 4.0);
            let away = (middle - at).abs();
            let weight = ((1.0 - away.x / 10.0) * (1.0 - away.z / 10.0)) as f32;
            let Some(biome) = self.biome_at(middle) else { continue };
            match near.iter_mut().find(|b| b.0 == biome) {
                Some(known) => known.1 += weight,
                None => near.push((biome, weight)),
            }
        }
        near
    }

    /// The hour that the sky shows.
    pub(crate) fn seen_clock(&self) -> i64 {
        // The day begins at six.
        let fixed = self.settings.modules.active("fixed_time", "hour").map(|h| ((h * 1000.0) as i64 + 18000) % 24000);
        fixed.map_or(self.clock, |time| self.clock - self.clock.rem_euclid(24000) + time)
    }

    /// Rain and thunder as far as the player wants to see them.
    pub fn seen_rain(&self) -> [f32; 2] {
        if self.settings.modules.on("clear_weather") { [0.0; 2] } else { [self.weather.rain, self.weather.thunder] }
    }

    pub fn biome_at(&self, at: DVec3) -> Option<usize> {
        let block = at.floor().as_ivec3().to_array();
        let section = self.map.section(block.map(|v| v >> 4))?;
        let [x, y, z] = block.map(|v| (v & 15) as usize);
        Some(section.biomes.get(frost_world::Blocks::index(x, y, z)).into())
    }

    /// The fluid that the eyes are in.
    pub fn eyes_in(&self, eyes: DVec3) -> Fluid {
        let block = eyes.floor().as_ivec3();
        let state = self.look.table.state(self.map.block(block.to_array()).unwrap_or(0));
        let above = self.map.block((block + IVec3::Y).to_array()).map(|s| self.look.table.state(s).fluid);
        let height = if above == Some(state.fluid) { 1.0 } else { f64::from(state.fluid_amount) / 9.0 };
        if eyes.y - f64::from(block.y) < height { state.fluid } else { Fluid::None }
    }

    pub fn sky(&self, eyes: DVec3, look: Vec3, partial: f32) -> Sky {
        let get = |name: &str, default: Vec4| self.visual(name, eyes, default, partial);
        let [rain, thunder] = self.seen_rain();
        let view = (self.view_distance * 16) as f32;
        let mut color = get("visual/sky_color", Vec4::ZERO).truncate();
        let mut fog = get("visual/fog_color", Vec4::ZERO).truncate();
        // The horizon takes on a little of the sky's colour, more so when it is near.
        let near = 1.0 - (0.25 + 0.75 * (self.view_distance as f32 / 32.0).min(1.0)).powf(0.25);
        fog = fog.lerp(color, near);
        let sunrise = get("visual/sunrise_sunset_color", Vec4::ZERO);
        if sunrise.w > 0.0 {
            let toward = look.dot(self.sun_side(eyes, partial)).max(0.0);
            fog = fog.lerp(sunrise.truncate(), toward * sunrise.w * (1.0 - rain));
        }
        let gray = |c: Vec3, much: f32, light: f32| c.lerp(Vec3::splat(c.dot(Vec3::new(0.3, 0.59, 0.11)) * light), much);
        color = gray(gray(color, 0.75 * rain, 0.6), 0.75 * thunder, 0.2);
        fog *= Vec3::new(1.0 - 0.5 * rain, 1.0 - 0.5 * rain, 1.0 - 0.4 * rain) * (1.0 - 0.5 * thunder);
        let mut daylight = get("visual/sky_light_factor", Vec4::ONE).x * (1.0 - 0.3 * rain) * (1.0 - 0.3 * thunder);
        let mut ambient = get("visual/ambient_light_color", Vec4::ZERO).truncate();
        if self.weather.flash > 0 {
            color = color.lerp(Vec3::new(0.8, 0.8, 1.0), 0.45);
            daylight = 1.0;
        }
        // The last blocks fade out, so that the edge of the world is not visible.
        let mut range = [view - (view / 10.0).clamp(4.0, 64.0), view];
        let mut haze = [("start", 0.0), ("end", 1024.0)].map(|(n, v)| get(&format!("visual/fog_{n}_distance"), Vec4::splat(v)).x);
        haze[1] = haze[1].max(haze[0] + 1.0);
        let air = range;
        let head = eyes.floor().as_ivec3().to_array();
        let light = f32::from(self.map.light(head).into_iter().max().unwrap_or(15)) / 15.0;
        match self.eyes_in(eyes) {
            Fluid::Water => {
                fog = get("visual/water_fog_color", Vec4::new(0.02, 0.02, 0.2, 1.0)).truncate() * (0.3 + 0.7 * light);
                color = fog;
                let clear = if self.effect("water_breathing") + self.effect("conduit_power") > 0 { 1.3 } else { 1.0 };
                range = [-8.0, (get("visual/water_fog_end_distance", Vec4::splat(96.0)).x * clear).min(view)];
            }
            Fluid::Lava => {
                (fog, range) = (Vec3::new(0.6, 0.1, 0.0), [0.25, 1.0]);
                if self.effect("fire_resistance") > 0 {
                    range = [0.0, 5.0];
                }
            }
            Fluid::None if self.look.table.block(self.map.block(head).unwrap_or(0)).name == "powder_snow" => {
                (fog, range) = (Vec3::new(0.62, 0.73, 0.77), [0.0, 2.0]);
            }
            Fluid::None => {}
        }
        for (effect, end) in [("blindness", 5.0), ("darkness", 15.0)] {
            if self.effect(effect) > 0 {
                (fog, color, range) = (Vec3::ZERO, Vec3::ZERO, [end * 0.25, end]);
            }
        }
        if range != air {
            // Water, lava and the like have only their own.
            haze = [0.0, f32::MAX];
        }
        if self.effect("night_vision") > 0 {
            ambient = Vec3::ONE;
            let most = fog.max_element();
            if most > 0.0 {
                fog = fog.lerp(fog / most, 0.7);
            }
        }
        if let Some(strength) = self.settings.modules.active("fullbright", "strength") {
            ambient = ambient.max(Vec3::splat(strength));
        }
        Sky {
            color,
            fog,
            fog_start: range[0],
            fog_end: range[1],
            haze,
            daylight,
            tint: get("visual/sky_light_color", Vec4::ONE).truncate(),
            ambient,
        }
    }

    /// Where the sun rises or sets, whatever is nearer.
    fn sun_side(&self, eyes: DVec3, partial: f32) -> Vec3 {
        let angle = self.visual("visual/sun_angle", eyes, Vec4::ZERO, partial).x.to_radians();
        Vec3::X * if angle.sin() < 0.0 { 1.0 } else { -1.0 }
    }

    /// `none`, `end`, or the usual one with sun and moon.
    fn skybox(&self) -> &str {
        let dimension = self.registry("dimension_type").get(self.spawn.dimension_type);
        dimension.and_then(|(_, d)| d.get("skybox")).and_then(Nbt::str).unwrap_or("overworld")
    }

    pub fn tick_weather(&mut self) {
        self.weather.flash = self.weather.flash.saturating_sub(1);
        self.weather.columns.clear();
        if self.weather.rain <= 0.0 {
            return;
        }
        let eyes = self.eyes(1.0).floor().as_ivec3();
        for (dx, dz) in (-RADIUS..=RADIUS).flat_map(|x| (-RADIUS..=RADIUS).map(move |z| (x, z))) {
            if dx * dx + dz * dz > RADIUS * RADIUS {
                continue;
            }
            let (x, z) = (eyes.x + dx, eyes.z + dz);
            let [wet, cold] = self.biome_weather(IVec3::new(x, eyes.y, z));
            let high = eyes.y + RADIUS;
            // Only where nothing dims the sky there is nothing above.
            let open = (eyes.y - RADIUS..high).rev().take_while(|&y| self.map.light([x, y, z])[0] == 15).last();
            if let Some(low) = open.filter(|_| wet) {
                self.weather.columns.push(Column { x, z, low, high, snow: cold });
            }
        }
    }

    /// Whether it rains there, and whether it is cold enough for snow.
    fn biome_weather(&self, at: IVec3) -> [bool; 2] {
        let biome = self.biome_at(at.as_dvec3()).and_then(|b| self.registry("worldgen/biome").get(b));
        let Some((_, biome)) = biome else { return [false; 2] };
        let wet = biome.get("has_precipitation").and_then(Nbt::int) == Some(1);
        let warm = biome.get("temperature").and_then(Nbt::float).unwrap_or(0.5);
        // It gets colder above the hills.
        let height = f64::from((at.y - self.spawn.sea_level - 17).max(0));
        [wet, warm - height * 0.00125 < 0.15]
    }
}

impl Stage<'_> {
    pub fn heaven(&mut self, sky: &Sky, view_distance: f32) {
        let (game, eyes, partial) = (self.game, self.eyes, self.partial);
        let blind = game.eyes_in(eyes) != Fluid::None || game.effect("blindness") + game.effect("darkness") > 0;
        if blind {
            return;
        }
        match game.skybox() {
            "none" => return,
            "end" => return self.end_sky(),
            _ => {}
        }
        // A flat ceiling just above, that takes on the colour of the horizon with the distance.
        const EDGES: usize = 24;
        let rings = [0.0, 0.05, 0.1, 0.2, 0.3, 0.45, 0.6, 0.8, 1.0];
        let spot = |ring: f32, edge: usize| {
            let (z, x) = (edge as f32 / EDGES as f32 * TAU).sin_cos();
            let color = sky.color.lerp(sky.fog, ring).extend(1.0);
            point(Vec3::new(x * ring * view_distance, 16.0, z * ring * view_distance), [Atlas::WHITE.x; 2], color)
        };
        for pair in rings.windows(2) {
            for edge in 0..EDGES {
                let (inner, outer) = (pair[0], pair[1]);
                self.scene.sky.quad([spot(inner, edge), spot(inner, edge + 1), spot(outer, edge + 1), spot(outer, edge)]);
            }
        }
        let clear = 1.0 - game.seen_rain()[0];
        let get = |name: &str| game.visual(name, eyes, Vec4::ZERO, partial);
        let sunrise = get("visual/sunrise_sunset_color") * Vec4::new(1.0, 1.0, 1.0, clear);
        if sunrise.w > 0.003 {
            let ahead = game.sun_side(eyes, partial);
            let middle = point(ahead * 100.0, [Atlas::WHITE.x; 2], sunrise);
            let edge = |i: usize| {
                let (side, front) = (i as f32 / 16.0 * TAU).sin_cos();
                let place = ahead * front * 120.0 + Vec3::Z * side * 120.0 * ahead.x + Vec3::Y * front * 40.0 * sunrise.w;
                point(place, [Atlas::WHITE.x; 2], sunrise * Vec4::new(1.0, 1.0, 1.0, 0.0))
            };
            for i in 0..16 {
                self.scene.sky.quad([middle, edge(i), edge(i + 1), edge(i + 1)]);
            }
        }
        let light = get("visual/star_brightness").x * clear;
        if light > 0.0 {
            let turn = glam::Quat::from_rotation_z(get("visual/star_angle").x.to_radians());
            for i in 0..1500 {
                // Evenly spread over a ball.
                let (up, around) = (random(i, 1) * 2.0 - 1.0, random(i, 2) * TAU);
                let flat = (1.0 - up * up).sqrt();
                let at = Vec3::new(around.cos() * flat, up, around.sin() * flat);
                let (a, b) = at.any_orthonormal_pair();
                let (sin, cos) = (random(i, 3) * PI).sin_cos();
                let size = 0.15 + random(i, 4) * 0.1;
                let (a, b) = ((a * cos + b * sin) * size, (b * cos - a * sin) * size);
                let color = Vec4::new(1.0, 1.0, 1.0, light);
                let corners = [a + b, a - b, -a - b, b - a];
                plate(&mut self.scene.glow, corners.map(|c| turn * (at * 100.0 + c)), [[Atlas::WHITE.x; 2]; 4], color);
            }
        }
        const PHASES: [&str; 8] = [
            "full_moon",
            "waning_gibbous",
            "third_quarter",
            "waning_crescent",
            "new_moon",
            "waxing_crescent",
            "first_quarter",
            "waxing_gibbous",
        ];
        // shortcut: the phase follows the days. Data packs could change it.
        let phase = PHASES[game.clock.div_euclid(24000).rem_euclid(8) as usize];
        let moon = format!("environment/celestial/moon/{phase}");
        for (name, angle, size) in [("environment/celestial/sun", "sun", 30.0), (&moon, "moon", 20.0)] {
            let Some(texture) = self.art.texture(self.atlas, name) else { continue };
            let (sin, cos) = get(&format!("visual/{angle}_angle")).x.to_radians().sin_cos();
            let (at, along) = (Vec3::new(-sin, cos, 0.0) * 100.0, Vec3::new(cos, sin, 0.0) * size);
            let side = Vec3::Z * size;
            let corners = [at + along - side, at - along - side, at - along + side, at + along + side];
            plate(&mut self.scene.glow, corners, texture.corners(), Vec4::new(1.0, 1.0, 1.0, clear));
        }
        self.clouds();
    }

    fn end_sky(&mut self) {
        let Some(texture) = self.art.texture(self.atlas, "environment/end_sky") else { return };
        // Eight copies along each side of a cube.
        for side in 0..6 {
            let axis = [Vec3::X, Vec3::Y, Vec3::Z][side / 2] * if side % 2 == 0 { 100.0 } else { -100.0 };
            let (a, b) = axis.normalize().any_orthonormal_pair();
            for (i, j) in (0..8).flat_map(|i| (0..8).map(move |j| (i, j))) {
                let at = |i: i32, j: i32| axis + a * (i as f32 * 25.0 - 100.0) + b * (j as f32 * 25.0 - 100.0);
                let corners = [at(i, j + 1), at(i, j), at(i + 1, j), at(i + 1, j + 1)];
                plate(&mut self.scene.sky, corners, texture.corners(), Vec4::new(0.157, 0.157, 0.157, 1.0));
            }
        }
    }

    fn clouds(&mut self) {
        let (game, eyes) = (self.game, self.eyes);
        let mut color = game.visual("visual/cloud_color", eyes, Vec4::ZERO, self.partial);
        let height = game.visual("visual/cloud_height", eyes, Vec4::splat(192.33), self.partial).x;
        if color.w <= 0.0 {
            return;
        }
        let [rain, thunder] = game.seen_rain();
        let gray = |c: Vec4, much: f32, light: f32| {
            let flat = c.truncate().dot(Vec3::new(0.3, 0.59, 0.11)) * light;
            c.truncate().lerp(Vec3::splat(flat), much).extend(c.w)
        };
        color = gray(gray(color, 0.95 * rain, 0.6), 0.95 * thunder, 0.2);
        let Some(map) = self.art.clouds() else { return };
        // They drift to the west.
        let drift = (game.ticks % (256 * 400)) as f64 + f64::from(self.partial);
        let (x, z) = (eyes.x + drift * 0.03, eyes.z + 4.0);
        let cell = f64::from(CELL);
        let middle = [(x / cell).floor() as i32, (z / cell).floor() as i32];
        let is_cloud = |i: i32, j: i32| map[(j.rem_euclid(256) * 256 + i.rem_euclid(256)) as usize];
        let bottom = height - eyes.y as f32;
        let top = bottom + 4.0;
        let left = |i: i32| (f64::from(i) * cell - x) as f32;
        let back = |j: i32| (f64::from(j) * cell - z) as f32;
        // Most frames show the same sides as the one before, only a little moved.
        let (at, seen) = (DVec3::new(x, f64::from(-bottom), z), (middle, bottom > 0.0, top < 0.0));
        let mut sides = std::mem::take(&mut self.art.cloud_sides);
        if sides.seen != Some(seen) || sides.from.distance(at) > f64::from(bottom.abs() / 16.0).clamp(1.0, 6.0) {
            (sides.seen, sides.from) = (Some(seen), at);
            sides.quads.clear();
            let mut add = |corners: [Vec3; 4], shade: f32| {
                sides.quads.push(((corners[0] + corners[2]).length_squared(), corners, shade));
            };
            for j in middle[1] - CLOUDS..=middle[1] + CLOUDS {
                let (z1, z2) = (back(j), back(j + 1));
                let mut i = middle[0] - CLOUDS;
                while i <= middle[0] + CLOUDS {
                    if !is_cloud(i, j) {
                        i += 1;
                        continue;
                    }
                    // Neighbours in a row share a surface, but short ones, so that they fade evenly.
                    let end = (i + 1..i + 8).find(|&i| !is_cloud(i, j)).unwrap_or(i + 8);
                    let (x1, x2) = (left(i), left(end));
                    let at = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
                    if bottom > 0.0 {
                        add([at(x1, bottom, z1), at(x2, bottom, z1), at(x2, bottom, z2), at(x1, bottom, z2)], 0.7);
                    }
                    if top < 0.0 {
                        add([at(x1, top, z1), at(x1, top, z2), at(x2, top, z2), at(x2, top, z1)], 1.0);
                    }
                    if x1 > 0.0 && !is_cloud(i - 1, j) {
                        add([at(x1, top, z1), at(x1, bottom, z1), at(x1, bottom, z2), at(x1, top, z2)], 0.9);
                    }
                    if x2 < 0.0 && !is_cloud(end, j) {
                        add([at(x2, top, z2), at(x2, bottom, z2), at(x2, bottom, z1), at(x2, top, z1)], 0.9);
                    }
                    for i in i..end {
                        let (x1, x2) = (left(i), left(i + 1));
                        if z1 > 0.0 && !is_cloud(i, j - 1) {
                            add([at(x2, top, z1), at(x2, bottom, z1), at(x1, bottom, z1), at(x1, top, z1)], 0.8);
                        }
                        if z2 < 0.0 && !is_cloud(i, j + 1) {
                            add([at(x1, top, z2), at(x1, bottom, z2), at(x2, bottom, z2), at(x2, top, z2)], 0.8);
                        }
                    }
                    i = end;
                }
            }
            // The nearest first: what is behind another cloud does not shine through.
            sides.quads.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        }
        let moved = (sides.from - at).as_vec3();
        let ahead = crate::game::toward(self.turn);
        let far = CLOUDS as f32 * CELL;
        for &(_, corners, shade) in &sides.quads {
            let corners = corners.map(|c| c + moved);
            if corners.iter().all(|c| c.dot(ahead) < 0.0) {
                continue;
            }
            self.scene.translucent.quad(corners.map(|c| {
                let fade = (1.0 - c.length() / far).max(0.0);
                let cloud = point(c, [Atlas::WHITE.x; 2], (color.truncate() * shade).extend(color.w * fade));
                Point { flags: cloud.flags | frost_render::CLOUD, ..cloud }
            }));
        }
        self.art.cloud_sides = sides;
    }

    pub fn rain(&mut self) {
        let (game, eyes) = (self.game, self.eyes);
        let [strength, _] = game.seen_rain();
        if strength <= 0.0 || game.weather.columns.is_empty() {
            return;
        }
        let textures = ["rain", "snow"].map(|name| self.art.texture(self.atlas, &format!("environment/{name}")));
        for column in &game.weather.columns {
            let Some(texture) = textures[usize::from(column.snow)] else { continue };
            let own = random(column.x, column.z);
            let time = (game.ticks % 65536) as f32 + self.partial;
            // How many pictures have fallen by, each four blocks high.
            let fallen = if column.snow { time / 512.0 * (1.0 + own) } else { time / 32.0 * (3.0 + own) } + own;
            let aside = if column.snow { (own * TAU + time * 0.01).sin() * 0.3 } else { 0.0 };
            let middle = (DVec3::new(f64::from(column.x) + 0.5, 0.0, f64::from(column.z) + 0.5) - eyes).as_vec3();
            let flat = Vec3::new(middle.x, 0.0, middle.z);
            let side = Vec3::new(-flat.z, 0.0, flat.x).normalize_or(Vec3::X) * 0.5;
            let far = (flat.length() / RADIUS as f32).min(1.0);
            let most = if column.snow { 0.8 } else { 1.0 };
            let alpha = ((1.0 - far * far) * 0.3 + 0.5) * most * strength;
            let high = column.high as f32;
            let mut y = column.low as f32;
            let light = game.map.light([column.x, column.low.max(eyes.y as i32), column.z]).map(|l| l * 17);
            while y < high {
                // Cut where the picture starts anew.
                let place = y / 4.0 + fallen;
                let next = (((place + 0.0001).floor() + 1.0 - fallen) * 4.0).min(high);
                let v = |y: f32, down: f32| ((down - (y / 4.0 + fallen)) * 256.0).clamp(0.0, 256.0);
                let down = place.floor() + 1.0;
                let (upper, lower) = (v(next, down), v(y, down));
                let u = ((own + aside) * 64.0).rem_euclid(48.0);
                let part = texture.part(u, upper, 16.0, (lower - upper).max(0.1)).corners();
                let at = |side: Vec3, y: f32| middle + side + Vec3::Y * y;
                let corners = [at(-side, next), at(-side, y), at(side, y), at(side, next)];
                self.scene.translucent.quad(std::array::from_fn(|i| Point {
                    light,
                    flags: NO_FOG | frost_render::WEATHER,
                    ..point(corners[i], part[i], Vec4::new(1.0, 1.0, 1.0, alpha))
                }));
                y = next.max(y + 0.01);
            }
        }
    }
}

fn plate(batch: &mut Batch, corners: [Vec3; 4], uv: [[f32; 2]; 4], color: Vec4) {
    batch.quad(std::array::from_fn(|i| point(corners[i], uv[i], color)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_numbers_are_spread_evenly() {
        let all: Vec<f32> = (0..1000).map(|i| random(i, 7)).collect();
        assert!(all.iter().all(|v| (0.0..1.0).contains(v)));
        assert!((all.iter().sum::<f32>() / 1000.0 - 0.5).abs() < 0.05);
    }
}
