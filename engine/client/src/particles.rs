//! Smoke, sparks, splinters of blocks and everything else that is small, flies about and vanishes.

use std::f32::consts::TAU;

use frost_net::{Data, Nbt};
use frost_physics::{World, sweep};
use frost_render::{BRIGHT, Point, Rect};
use frost_world::{Fluid, Tint};
use glam::{DVec3, IVec3, Mat4, Vec3};

use crate::art::{Situation, multiply, rgb};
use crate::bodies::Stage;
use crate::entities::Entity;
use crate::facts::local;
use crate::game::Game;

/// More would hide the world and cost too much time.
const MOST: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Picture {
    /// One of the kind's own pictures. `None` goes through all of them during its life.
    Kind(u16, Option<u8>),
    /// A quarter of a side of the texture that a block breaks into, and where it begins in quarters.
    Block(u16, [f32; 2]),
    /// The whole texture.
    Marker(u16),
    Item(u16, [f32; 2]),
}

/// How the size changes during its life.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Growth {
    Same,
    /// Appears within the first moments.
    Appears,
    Shrinks,
    Grows,
}

/// How it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Free,
    /// Comes from afar and ends at its origin, like the letters around an enchanting table.
    Home {
        sink: f32,
    },
    /// Flies to a place.
    To(DVec3),
    /// Sways down like a leaf.
    Leaf,
}

#[derive(Clone, Debug)]
pub struct Particle {
    picture: Picture,
    position: DVec3,
    before: DVec3,
    origin: DVec3,
    velocity: Vec3,
    age: u32,
    life: u32,
    /// Half of its side in blocks.
    size: f32,
    growth: Growth,
    way: Way,
    /// Added to the velocity in each tick.
    gravity: f32,
    /// What is left of the velocity after each tick.
    drag: f32,
    color: [u8; 4],
    /// Shines by itself.
    bright: bool,
    /// Fades during the last part of its life, 0 to 1.
    fades: f32,
    collides: bool,
    turn: f32,
    turns: f32,
    /// What becomes of it when it reaches the ground.
    lands: Option<&'static str>,
}

#[derive(Debug)]
pub struct Particles {
    pub all: Vec<Particle>,
    seed: u64,
    /// Explosions that go on for some ticks: place, ticks left, and the kind and spread of what they emit.
    emitters: Vec<(DVec3, u32, &'static str, f64)>,
}

impl Default for Particles {
    fn default() -> Self {
        Self { all: Vec::new(), seed: 0x9e37_79b9_7f4a_7c15, emitters: Vec::new() }
    }
}

impl Particles {
    /// 0 to 1.
    pub fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn below(&mut self, end: u32) -> u32 {
        ((self.random() * end as f32) as u32).min(end.saturating_sub(1))
    }

    /// -1 to 1.
    pub fn around(&mut self) -> f32 {
        self.random() * 2.0 - 1.0
    }

    /// Mostly near 0, seldom beyond 2.
    fn bell(&mut self) -> f32 {
        let (a, b) = (self.random().max(1e-6), self.random());
        (-2.0 * a.ln()).sqrt() * (b * TAU).cos()
    }

    fn add(&mut self, particle: Particle) {
        if self.all.len() < MOST {
            self.all.push(particle);
        }
    }

    fn plain(&mut self, picture: Picture, position: DVec3, velocity: Vec3) -> Particle {
        Particle {
            picture,
            position,
            before: position,
            origin: position,
            velocity,
            age: 0,
            life: (4.0 / (self.random() * 0.9 + 0.1)) as u32,
            size: 0.1 * (self.random() * 0.5 + 0.5),
            growth: Growth::Same,
            way: Way::Free,
            gravity: 0.0,
            drag: 0.98,
            color: [255; 4],
            bright: false,
            fades: 0.0,
            collides: false,
            turn: 0.0,
            turns: 0.0,
            lands: None,
        }
    }

    /// A velocity in any direction.
    fn puff(&mut self, speed: f32) -> Vec3 {
        Vec3::new(self.around(), self.around(), self.around()) * speed
    }

    /// Splinters of a block. `strength` is 1 when it breaks.
    fn splinter(&mut self, position: DVec3, velocity: Vec3, state: u16, color: [u8; 4], strength: f32) {
        let velocity = (velocity + self.puff(0.4)).normalize_or_zero() * (self.random() + self.random() + 1.0) * 0.06;
        let velocity = (velocity + Vec3::Y * 0.1) * Vec3::new(strength, 1.0, strength);
        let picture = Picture::Block(state, [self.random() * 3.0, self.random() * 3.0]);
        let mut p = self.plain(picture, position, velocity);
        p.size *= 0.5 * if strength < 1.0 { 0.6 + 0.4 * strength } else { 1.0 };
        p.size *= 2.0;
        (p.gravity, p.collides) = (0.04, true);
        p.color = multiply(color, [153, 153, 153, 255]);
        self.add(p);
    }
}

/// Colours of the drops that hang and fall.
fn drop_color(name: &str) -> Option<[u8; 4]> {
    let name = name.strip_prefix("dripping_").or(name.strip_prefix("falling_")).or(name.strip_prefix("landing_"))?;
    Some(rgb(match name {
        "water" | "dripstone_water" => 0x334cff,
        "lava" | "dripstone_lava" => 0xff4914,
        "honey" => 0xffc20c,
        "obsidian_tear" => 0x8208e3,
        "nectar" => 0xead76e,
        "spore_blossom" => 0x52693b,
        _ => return None,
    }))
}

impl Game {
    /// Colour that a block's splinters take from the biome.
    fn splinter_color(&self, state: u16, at: DVec3) -> [u8; 4] {
        let table = &self.look.table;
        if table.block(state).name == "grass_block" {
            return [255; 4];
        }
        let biome = self.biome_at(at).and_then(|b| self.biomes.get(b)).copied().unwrap_or_default();
        let [r, g, b] = match table.state(state).tints.first() {
            Some(Tint::Color(color)) => *color,
            Some(Tint::Grass) => biome.grass_at(at.x as i32, at.z as i32),
            Some(Tint::Foliage) => biome.foliage,
            Some(Tint::DryFoliage) => biome.dry_foliage,
            Some(Tint::Water) => biome.water,
            None => [255; 3],
        };
        [r, g, b, 255]
    }

    /// The splinters of a whole block.
    pub fn shatter(&mut self, pos: [i32; 3], state: u16) {
        let corner = IVec3::from(pos).as_dvec3();
        let color = self.splinter_color(state, corner);
        let boxes = self.look.table.outline(state).to_vec();
        for shape in boxes {
            let (low, high) = (DVec3::from_slice(&shape[..3]), DVec3::from_slice(&shape[3..]));
            let size = high - low;
            let count = (size.min(DVec3::ONE) / 0.25).ceil().max(DVec3::splat(2.0)).as_ivec3();
            for i in 0..count.x * count.y * count.z {
                let cell = IVec3::new(i % count.x, i / count.x % count.y, i / count.x / count.y);
                let part = (cell.as_dvec3() + 0.5) / count.as_dvec3();
                let velocity = (part - 0.5).as_vec3();
                self.particles.splinter(corner + low + size * part, velocity, state, color, 1.0);
            }
        }
    }

    /// One splinter from the side that is being dug.
    pub fn chip(&mut self, pos: [i32; 3], side: usize, state: u16) {
        let corner = IVec3::from(pos).as_dvec3();
        let Some(shape) = self.look.table.outline(state).first().copied() else { return };
        let mut at = DVec3::ZERO;
        for axis in 0..3 {
            let (low, high) = (shape[axis], shape[axis + 3]);
            at[axis] = low + 0.1 + f64::from(self.particles.random()) * (high - low - 0.2).max(0.0);
        }
        // Down, up, north, south, west, east.
        let axis = [1, 1, 2, 2, 0, 0][side];
        at[axis] = if side.is_multiple_of(2) { shape[axis] - 0.1 } else { shape[axis + 3] + 0.1 };
        let color = self.splinter_color(state, corner);
        self.particles.splinter(corner + at, Vec3::ZERO, state, color, 0.2);
    }

    pub fn spark(&mut self, name: &str, position: DVec3, velocity: Vec3) {
        self.particle(name, position, velocity, &Nbt::End);
    }

    /// Whatever a server or the game itself wants to show. `details` are what the kind needs besides its name.
    pub fn particle(&mut self, name: &str, position: DVec3, velocity: Vec3, details: &Nbt) {
        let far = position.distance_squared(self.eyes(1.0));
        if far > if name.contains("signal") || name.contains("explosion") { 512.0 * 512.0 } else { 32.0 * 32.0 } {
            return;
        }
        let Some(kind) = self.facts.id("particle_type", name).map(|k| k as u16) else { return };
        let part = |i: usize| details.list().get(i);
        let number = |i: usize| part(i).and_then(Nbt::float).unwrap_or(1.0) as f32;
        let whole = details.int().or(part(0).and_then(Nbt::int)).unwrap_or(0xff_ffff);
        let alpha = (whole >> 24 & 0xff) as u8;
        let state = whole as u16;
        let block_color = match name {
            "block" | "block_crumble" | "dust_pillar" | "falling_dust" => self.splinter_color(state, position),
            _ => [255; 4],
        };
        let water = self.look.table.state(self.map.block(position.floor().as_ivec3().to_array()).unwrap_or(0)).fluid;
        let dust = self.look.table.block(state).name.clone();
        let all = &mut self.particles;
        let mut p = all.plain(Picture::Kind(kind, None), position, velocity);
        let r = all.random();
        let any = Picture::Kind(kind, Some(all.below(256) as u8));
        let gray = |v: f32| [(v * 255.0) as u8, (v * 255.0) as u8, (v * 255.0) as u8, 255];
        let short = (8.0 / (all.random() * 0.8 + 0.2)) as u32;
        match name {
            "block" => return all.splinter(position, velocity, state, block_color, 1.0),
            "block_crumble" => return all.splinter(position, Vec3::ZERO, state, block_color, 0.3),
            "dust_pillar" => {
                let velocity = Vec3::new(all.bell() / 30.0, velocity.y + all.bell() / 2.0, all.bell() / 30.0);
                let picture = Picture::Block(state, [r * 3.0, all.random() * 3.0]);
                p = all.plain(picture, position, velocity);
                (p.gravity, p.collides, p.life) = (0.04, true, 20 + all.below(20));
                p.color = multiply(block_color, [153, 153, 153, 255]);
            }
            "block_marker" => {
                p.picture = Picture::Marker(state);
                (p.size, p.life, p.velocity) = (0.5, 80, Vec3::ZERO);
            }
            "item" | "item_slime" | "item_cobweb" => {
                let item = match name {
                    "item" => whole as u16,
                    "item_slime" => self.facts.id("item", "slime_ball").unwrap_or(0) as u16,
                    _ => self.facts.id("item", "cobweb").unwrap_or(0) as u16,
                };
                p.picture = Picture::Item(item, [r * 3.0, all.random() * 3.0]);
                p.velocity = velocity + all.puff(0.04);
                (p.gravity, p.collides) = (0.04, true);
                p.life = 10 + all.below(20);
            }
            "smoke" | "large_smoke" | "white_smoke" | "dust_plume" => {
                p.velocity += all.puff(0.02);
                (p.life, p.gravity, p.drag, p.growth) = (short, -0.004, 0.96, Growth::Appears);
                p.size *= 0.75;
                p.color = gray(r * 0.3);
                match name {
                    "large_smoke" => (p.size, p.life) = (p.size * 2.5, short * 5 / 2),
                    "white_smoke" => p.color = multiply(gray(0.75 + r * 0.25), [0xba, 0xb1, 0xc2, 255]),
                    "dust_plume" => {
                        p.color = multiply(gray(1.0 - r * 0.2), [0xba, 0xb1, 0xc2, 255]);
                        p.gravity = 0.02;
                        p.velocity.y += 0.15;
                    }
                    _ => {}
                }
            }
            "flame" | "soul_fire_flame" | "copper_fire_flame" | "small_flame" => {
                p.velocity += all.puff(0.01);
                p.position += all.puff(0.05).as_dvec3();
                (p.life, p.drag, p.growth, p.bright) = (short + 4, 0.96, Growth::Shrinks, true);
                p.size *= if name == "small_flame" { 0.75 } else { 1.5 };
            }
            "lava" => {
                p.velocity = Vec3::new(all.around() * 0.08, 0.05 + all.random() * 0.4, all.around() * 0.08);
                (p.life, p.gravity, p.drag) = ((16.0 / (r * 0.8 + 0.2)) as u32, 0.03, 0.999);
                (p.growth, p.bright, p.collides) = (Growth::Shrinks, true, true);
                p.size *= 0.4 + all.random() * 2.0;
            }
            "cloud" | "sneeze" | "poof" | "spit" | "squid_ink" | "glow_squid_ink" => {
                p.velocity += all.puff(if name == "poof" || name == "spit" { 0.05 } else { 0.01 });
                (p.life, p.drag) = ((8.0 / (r * 0.8 + 0.3)) as u32 * 5 / 2, 0.96);
                p.size *= 1.9;
                p.color = gray(1.0 - all.random() * 0.3);
                match name {
                    "sneeze" => p.color = [r8(r, 200), 255, r8(r, 120), 100],
                    "poof" | "spit" => (p.life, p.drag, p.gravity) = ((16.0 / (r * 0.8 + 0.2)) as u32 + 2, 0.9, -0.004),
                    "squid_ink" => (p.color, p.life) = ([0, 0, 0, 255], (12.0 / (r * 0.8 + 0.2)) as u32),
                    "glow_squid_ink" => {
                        (p.color, p.life, p.bright) = ([51, 153, 128, 255], (12.0 / (r * 0.8 + 0.2)) as u32, true);
                    }
                    _ => {}
                }
                if name == "spit" {
                    p.gravity = 0.02;
                }
            }
            "crit" | "enchanted_hit" | "damage_indicator" => {
                p.velocity = velocity * 0.4 + all.puff(0.04);
                (p.life, p.gravity, p.drag, p.growth) = ((6.0 / (r * 0.8 + 0.6)) as u32 + 2, 0.02, 0.7, Growth::Appears);
                p.size *= 0.75;
                p.color = gray(0.6 + all.random() * 0.3);
                if name == "enchanted_hit" {
                    p.color = multiply(p.color, [77, 204, 255, 255]);
                }
                if name == "damage_indicator" {
                    p.velocity.y += 0.4;
                    p.life = 20;
                }
            }
            "heart" | "angry_villager" => {
                p.velocity = velocity * 0.01 + Vec3::Y * 0.1;
                (p.life, p.drag, p.growth) = (16, 0.86, Growth::Appears);
                p.size *= 1.5;
                if name == "angry_villager" {
                    p.position.y += 0.5;
                }
            }
            "note" => {
                p.velocity = Vec3::Y * 0.2;
                (p.life, p.drag, p.growth) = (6, 0.66, Growth::Appears);
                p.size *= 1.5;
                let wave = |shift: f32| (((velocity.x + shift) * TAU).sin() * 0.65 + 0.35).max(0.0);
                p.color = [0.0, 0.333, 0.667]
                    .map(|s| (wave(s) * 255.0) as u8)
                    .into_iter()
                    .fold(([0; 4], 0), |(mut c, i), v| {
                        c[i] = v;
                        (c, i + 1)
                    })
                    .0;
                p.color[3] = 255;
            }
            "happy_villager" | "composter" | "egg_crack" | "mycelium" | "dolphin" | "pause_mob_growth" | "reset_mob_growth" => {
                p.velocity = (velocity + all.puff(0.03)) * 0.1;
                (p.life, p.drag, p.picture) = ((20.0 / (all.random() * 0.8 + 0.2)) as u32, 0.99, any);
                p.size *= 0.5 + r * 0.6;
                match name {
                    "mycelium" => p.color = gray(0.35 + r * 0.2),
                    "dolphin" => (p.color, p.life) = ([77, 128, 255, 255], p.life / 2),
                    "composter" => p.life = 3 + all.below(5),
                    _ => {}
                }
            }
            "dust" | "dust_color_transition" => {
                let scale = number(details.list().len().saturating_sub(1)).clamp(0.01, 4.0);
                let shade = all.random() * 0.4 + 0.6;
                let one = |v: u8, r: f32| (f32::from(v) * (r * 0.2 + 0.8) * shade) as u8;
                let [red, green, blue, _] = rgb(whole);
                p.color = [one(red, all.random()), one(green, all.random()), one(blue, all.random()), 255];
                p.velocity = (velocity + all.puff(0.02)) * 0.1;
                (p.life, p.drag, p.growth) = (((short as f32 * scale) as u32).max(1), 0.96, Growth::Appears);
                p.size *= 0.75 * scale;
            }
            "falling_dust" => {
                // shortcut: sand and concrete powder have the colours of their maps in Minecraft. Here it is a list of the usual.
                p.color = match dust.as_str() {
                    "sand" | "suspicious_sand" => rgb(0xdbd3a0),
                    "red_sand" => rgb(0xa95821),
                    "gravel" | "suspicious_gravel" => rgb(0x807c7b),
                    "dragon_egg" => rgb(0x0c090f),
                    "scaffolding" => rgb(0xd9c27a),
                    _ if dust.contains("anvil") => rgb(0x403f3f),
                    _ => {
                        let name = dust.strip_suffix("_concrete_powder").unwrap_or("light_gray");
                        crate::art::dye(crate::art::DYES.iter().position(|d| *d == name).unwrap_or(8))
                    }
                };
                p.velocity = Vec3::ZERO;
                (p.life, p.gravity, p.growth) = ((32.0 / (r * 0.8 + 0.2)) as u32, 0.003, Growth::Appears);
                (p.size, p.collides, p.turns) = (p.size * 0.9, true, all.around() * 0.1);
            }
            "effect" | "instant_effect" | "witch" | "entity_effect" | "infested" | "raid_omen" | "trial_omen" => {
                p.velocity = velocity * Vec3::new(0.1, 1.0, 0.1) + all.puff(0.02);
                p.velocity.y = p.velocity.y * 0.2 + 0.01;
                (p.life, p.gravity, p.drag) = (short, -0.004, 0.96);
                p.size *= 0.75;
                if name == "witch" {
                    let v = r * 0.5 + 0.35;
                    p.color = [(v * 255.0) as u8, 0, (v * 230.0) as u8, 255];
                } else if name.ends_with("effect") {
                    p.color = rgb(whole);
                    if name == "entity_effect" {
                        p.color[3] = alpha;
                    }
                    if name == "instant_effect" || name == "effect" {
                        p.velocity = velocity * number(1).min(2.0) * 0.5 + Vec3::Y * 0.02;
                    }
                } else {
                    p.size *= 1.4;
                }
            }
            "explosion" => {
                (p.life, p.velocity, p.bright) = (6 + all.below(4), Vec3::ZERO, true);
                (p.color, p.size) = (gray(r * 0.6 + 0.4), 2.0 * (1.0 - velocity.x * 0.5).max(0.1));
            }
            "explosion_emitter" => return all.emitters.push((position, 8, "explosion", 4.0)),
            "gust_emitter_large" => return all.emitters.push((position, 7, "gust", 3.0)),
            "gust_emitter_small" => return all.emitters.push((position, 3, "gust", 1.0)),
            "gust" | "small_gust" => {
                (p.life, p.velocity, p.size) = (12 + all.below(4), Vec3::ZERO, if name == "gust" { 1.0 } else { 0.15 });
            }
            "sonic_boom" => (p.life, p.velocity, p.size, p.bright) = (16, Vec3::ZERO, 1.5, true),
            "sweep_attack" => {
                (p.life, p.velocity) = (4, Vec3::ZERO);
                (p.color, p.size) = (gray(r * 0.6 + 0.4), 1.0 - velocity.x * 0.5);
            }
            "elder_guardian" => {
                // shortcut: a flash. Minecraft shows the guardian's face.
                (p.life, p.size, p.picture) = (30, 0.0, any);
            }
            "flash" => {
                (p.life, p.velocity, p.size, p.growth, p.bright) = (4, Vec3::ZERO, 3.5, Growth::Shrinks, true);
                p.color = rgb(whole);
                p.color[3] = 150;
            }
            "firework" | "end_rod" | "totem_of_undying" | "electric_spark" => {
                (p.life, p.drag, p.bright, p.fades) = (48 + all.below(12), 0.91, true, 0.5);
                p.size *= 0.75;
                match name {
                    "firework" => p.gravity = 0.004,
                    "end_rod" => p.life = 60 + all.below(12),
                    "totem_of_undying" => {
                        (p.drag, p.gravity) = (0.6, 0.05);
                        let one = r8(all.random(), 50);
                        p.color =
                            if all.below(4) == 0 { [153 + one, 153 + one, one, 255] } else { [26 + one, 102 + one, one, 255] };
                    }
                    _ => (p.life, p.color, p.velocity) = (2 + all.below(2), [255, 230, 255, 255], velocity * 0.25),
                }
            }
            "glow" | "wax_on" | "wax_off" | "scrape" => {
                (p.life, p.drag, p.bright, p.fades) = ((8.0 / (r * 0.8 + 0.2)) as u32, 0.96, true, 0.5);
                p.velocity = velocity * 0.1;
                p.size *= 0.75;
                p.color = match name {
                    "wax_on" => [232, 142, 47, 255],
                    "wax_off" => [255, 240, 230, 255],
                    "scrape" if all.below(2) == 0 => [74, 148, 130, 255],
                    "scrape" => [110, 194, 168, 255],
                    _ if all.below(2) == 0 => [153, 255, 204, 255],
                    _ => [20, 102, 102, 255],
                };
            }
            "portal" | "reverse_portal" => {
                p.size = 0.1 * (all.random() * 0.2 + 0.5);
                p.color = [r8(r * 0.6 + 0.4, 230), r8(r * 0.6 + 0.4, 77), r8(r * 0.6 + 0.4, 255), 255];
                (p.life, p.picture, p.bright) = (40 + all.below(10), any, true);
                if name == "portal" {
                    (p.way, p.growth) = (Way::Home { sink: 0.0 }, Growth::Appears);
                } else {
                    (p.life, p.growth) = (60 + all.below(12), Growth::Shrinks);
                }
            }
            "enchant" | "nautilus" | "vault_connection" | "ominous_spawning" => {
                p.size = 0.1 * (all.random() * 0.5 + 0.2);
                (p.life, p.picture, p.way) = (30 + all.below(10), any, Way::Home { sink: 1.2 });
                p.color = gray(r * 0.6 + 0.4);
                p.bright = name != "enchant";
            }
            "bubble" | "bubble_column_up" | "current_down" | "sulfur_bubbles" => {
                if water != Fluid::Water {
                    return;
                }
                p.velocity = velocity * 0.2 + all.puff(0.02);
                (p.gravity, p.drag) = (if name == "current_down" { 0.003 } else { -0.002 }, 0.85);
                if name == "bubble_column_up" {
                    (p.gravity, p.life) = (-0.005, (40.0 / (r * 0.8 + 0.2)) as u32);
                } else {
                    p.life = short;
                }
                p.size *= r * 0.6 + 0.2;
            }
            "bubble_pop" => (p.life, p.gravity) = (4, 0.0003),
            "splash" | "rain" | "fishing" => {
                p.velocity = Vec3::new(all.around() * 0.03, 0.1 + all.random() * 0.1, all.around() * 0.03) + velocity;
                (p.life, p.gravity, p.picture, p.collides) = (short, 0.06, any, true);
                p.lands = Some("");
            }
            "underwater" | "ash" | "white_ash" | "crimson_spore" | "warped_spore" | "spore_blossom_air" => {
                p.picture = any;
                (p.life, p.drag) = ((20.0 / (r * 0.8 + 0.2)) as u32 * 2, 1.0);
                p.size *= 0.3 + all.random() * 0.5;
                match name {
                    "underwater" => p.color = [102, 102, 179, 255],
                    "ash" | "white_ash" => {
                        p.velocity = Vec3::new(all.around() * 0.05, -0.02 - all.random() * 0.05, all.around() * 0.05);
                        p.color = if name == "ash" { rgb(0x2b2b2b + 0x101010 * i64::from(all.below(3))) } else { rgb(0xbab1c2) };
                        p.life = p.life * 3 / 2;
                    }
                    "crimson_spore" => (p.color, p.velocity) = ([230, 102, 77, 255], all.puff(0.02)),
                    "warped_spore" => (p.color, p.velocity) = ([26, 26, 77, 255], Vec3::NEG_Y * 0.05 * r),
                    _ => {
                        p.color = [82, 105, 59, 255];
                        (p.life, p.velocity.y) = (500 + all.below(500), -0.01 - 0.01 * r);
                    }
                }
            }
            "campfire_cosy_smoke" | "campfire_signal_smoke" => {
                p.picture = any;
                p.size *= 3.0;
                p.color[3] = 230;
                p.life = if name.contains("signal") { 280 } else { 80 } + all.below(50);
                p.velocity += Vec3::new(all.around() * 0.001, 0.0, all.around() * 0.001);
                (p.drag, p.fades, p.collides) = (1.0, 60.0 / p.life as f32, true);
            }
            "sculk_soul" | "soul" | "sculk_charge" | "sculk_charge_pop" => {
                (p.life, p.drag, p.bright) = ((8.0 / (r * 0.8 + 0.2)) as u32 + 8, 0.96, name != "soul");
                p.size *= 1.5;
                if name == "sculk_charge" {
                    p.turn = number(0);
                }
            }
            "freezing" | "snowflake" => {
                p.velocity += all.puff(0.05);
                (p.life, p.gravity, p.drag) = ((16.0 / (r * 0.8 + 0.2)) as u32 + 2, 0.009, 0.95);
                p.size *= r + 1.0;
                if name == "snowflake" {
                    p.color = [236, 247, 254, 255];
                }
            }
            "dragon_breath" => {
                p.color = [r8(r * 0.15 + 0.72, 255), 0, r8(r * 0.15 + 0.82, 255), 255];
                (p.life, p.drag, p.growth) = ((20.0 / (r * 0.8 + 0.2)) as u32, 0.96, Growth::Appears);
                p.size *= 0.75;
            }
            "trial_spawner_detection" | "trial_spawner_detection_ominous" => {
                (p.life, p.gravity, p.drag, p.bright) = (short + 4, -0.004, 0.96, true);
                p.velocity.y += 0.02;
                p.size *= 1.5;
            }
            "vibration" | "trail" => {
                let goal = if name == "trail" {
                    &details.list()[..3.min(details.list().len())]
                } else {
                    part(0).map_or(&[][..], Nbt::list)
                };
                let goal: Vec<f64> = goal.iter().filter_map(Nbt::float).collect();
                let shift = if name == "trail" { 0.0 } else { 0.5 };
                let Ok([x, y, z]) = <[f64; 3]>::try_from(goal) else { return };
                p.way = Way::To(DVec3::new(x, y, z) + shift);
                p.life = part(details.list().len().saturating_sub(1)).and_then(Nbt::int).unwrap_or(20).clamp(1, 400) as u32;
                (p.bright, p.size) = (true, if name == "trail" { 0.06 } else { 0.3 });
                if name == "trail" {
                    p.color = rgb(part(3).and_then(Nbt::int).unwrap_or(0xff_ffff));
                }
            }
            "shriek" => {
                (p.life, p.velocity, p.bright, p.fades) = (30, Vec3::Y * 0.1, true, 1.0);
                (p.size, p.growth, p.drag) = (0.85, Growth::Grows, 1.0);
            }
            "firefly" => {
                p.velocity = all.puff(0.03);
                (p.life, p.drag, p.bright, p.fades) = (200 + all.below(100), 0.98, true, 0.3);
                p.size *= 0.75;
            }
            "cherry_leaves"
            | "pale_oak_leaves"
            | "tinted_leaves"
            | "red_poplar_leaves"
            | "orange_poplar_leaves"
            | "yellow_poplar_leaves" => {
                p.picture = any;
                p.size = if r < 0.5 { 0.05 } else { 0.075 } * if name == "cherry_leaves" { 1.0 } else { 1.6 };
                (p.life, p.way, p.collides) = (300, Way::Leaf, true);
                (p.turns, p.lands) = (all.around() * 0.1, Some(""));
                p.velocity = Vec3::NEG_Y * 0.02;
                if name == "tinted_leaves" {
                    p.color = rgb(whole);
                }
            }
            _ if name.starts_with("noxious_gas") || name.starts_with("geyser") => {
                (p.life, p.drag, p.size) = (20 + all.below(12), 0.94, 0.5 + r * 0.3);
                if name.starts_with("geyser") {
                    p.velocity.y += 0.2;
                }
            }
            _ => {
                if let Some(color) = drop_color(name) {
                    (p.color, p.picture, p.velocity, p.collides) = (color, any, Vec3::ZERO, true);
                    p.bright = name.contains("lava") || name.contains("tear");
                    p.size *= 1.5;
                    if name.starts_with("dripping") {
                        // Hangs for a while. What it becomes is decided at the end of its life.
                        (p.life, p.gravity, p.drag) = (40, 0.0001, 0.6);
                        p.lands = Some(match &name[9..] {
                            "water" => "falling_water",
                            "lava" => "falling_lava",
                            "honey" => "falling_honey",
                            "obsidian_tear" => "falling_obsidian_tear",
                            "dripstone_water" => "falling_dripstone_water",
                            _ => "falling_dripstone_lava",
                        });
                    } else if name.starts_with("falling") {
                        (p.life, p.gravity) = (
                            (64.0 / (r * 0.8 + 0.2)) as u32,
                            if name.contains("nectar") || name.contains("spore") { 0.004 } else { 0.06 },
                        );
                        p.lands = Some(match &name[8..] {
                            "water" | "dripstone_water" => "splash",
                            "lava" | "dripstone_lava" => "landing_lava",
                            "honey" => "landing_honey",
                            "obsidian_tear" => "landing_obsidian_tear",
                            _ => "",
                        });
                    } else {
                        p.life = (16.0 / (r * 0.8 + 0.2)) as u32;
                    }
                }
            }
        }
        self.particles.add(p);
    }

    /// Several at once, as the server asks for them.
    pub fn particle_cloud(
        &mut self,
        kind: u16,
        details: &Nbt,
        position: [f64; 3],
        spread: [f32; 3],
        speed: [f32; 3],
        count: i32,
    ) {
        let name = self.facts.name("particle_type", kind).to_owned();
        let (spread, speed) = (Vec3::from(spread), Vec3::from(speed));
        if count == 0 {
            return self.particle(&name, position.into(), spread * speed, details);
        }
        for _ in 0..count.min(MOST as i32) {
            let mut bell = || Vec3::new(self.particles.bell(), self.particles.bell(), self.particles.bell());
            let (shift, velocity) = (bell() * spread, bell() * speed);
            self.particle(&name, DVec3::from(position) + shift.as_dvec3(), velocity, details);
        }
    }

    /// Smoke and dust that fly away from an explosion.
    pub fn scatter(&mut self, center: DVec3, radius: f32, blocks: i32, debris: &[frost_net::Debris]) {
        let all: i32 = debris.iter().map(|d| d.2.max(0)).sum();
        for _ in 0..if all > 0 { blocks.clamp(0, 512) } else { 0 } {
            let mut left = self.particles.below(all as u32) as i32;
            let Some(((kind, details), [size, speed], _)) = debris.iter().find(|d| {
                left -= d.2.max(0);
                left < 0
            }) else {
                continue;
            };
            let way = self.particles.puff(1.0);
            let way = way.normalize_or_zero() * self.particles.random().cbrt() * radius;
            let push = speed * 0.5 / (way.length() / radius.max(0.1) + 0.1) * (self.particles.random().powi(2) + 0.3);
            let name = self.facts.name("particle_type", *kind).to_owned();
            self.particle(&name, center + (way * *size).as_dvec3(), way.normalize_or_zero() * push * 0.5, details);
        }
    }

    pub fn tick_particles(&mut self) {
        let emitters = std::mem::take(&mut self.particles.emitters);
        for (at, left, kind, spread) in emitters {
            for _ in 0..6 {
                let all = &mut self.particles;
                let by = Vec3::new(all.random() - all.random(), all.random() - all.random(), all.random() - all.random());
                let size = 1.0 - left as f32 / 8.0;
                self.spark(kind, at + by.as_dvec3() * spread, Vec3::X * size);
            }
            if left > 1 {
                self.particles.emitters.push((at, left - 1, kind, spread));
            }
        }
        let mut landed: Vec<(&str, DVec3)> = Vec::new();
        let world = World { map: &self.map, table: &self.look.table, surfaces: &self.surfaces, on_lava: false, moving: &[] };
        let ticks = self.ticks;
        self.particles.all.retain_mut(|p| {
            p.age += 1;
            p.before = p.position;
            if p.age >= p.life {
                if p.life == 40
                    && let Some(next) = p.lands.filter(|l| l.starts_with("falling"))
                {
                    landed.push((next, p.position));
                }
                return false;
            }
            p.turn += p.turns;
            match p.way {
                Way::Home { sink } => {
                    let done = p.age as f32 / p.life as f32;
                    let (out, rise) = if sink == 0.0 {
                        (1.0 + done - 2.0 * done * done, 1.0 - done)
                    } else {
                        (1.0 - done, -done.powi(4) * sink)
                    };
                    p.position = p.origin + (p.velocity * out + Vec3::Y * rise).as_dvec3();
                    return true;
                }
                Way::To(goal) => {
                    p.position += (goal - p.position) / f64::from(p.life - p.age + 1);
                    return true;
                }
                Way::Leaf => {
                    let sway = (p.age as f32 / 18.0 + p.origin.x as f32).sin();
                    p.velocity.x += sway * 0.0012;
                    p.velocity.z += (p.age as f32 / 23.0 + p.origin.z as f32).cos() * 0.0012;
                    p.velocity.y = (p.velocity.y - 0.0008).max(-0.07);
                }
                Way::Free => p.velocity.y -= p.gravity,
            }
            let wanted = p.velocity.as_dvec3();
            if p.collides {
                let half = 0.04;
                let at = p.position;
                let area = [at.x - half, at.y - half, at.z - half, at.x + half, at.y + half, at.z + half];
                let went = sweep(&world, area, wanted);
                p.position += went;
                let ground = wanted.y < 0.0 && went.y > wanted.y + 1e-9;
                let block = p.position.floor().as_ivec3();
                let fluid = world.table.state(world.map.block(block.to_array()).unwrap_or(0)).fluid != Fluid::None;
                if let Some(next) = p.lands.filter(|_| ground || fluid && p.gravity > 0.01) {
                    if !next.is_empty() && !next.starts_with("falling") {
                        landed.push((next, p.position));
                    }
                    return next.starts_with("falling");
                }
                if ground {
                    p.velocity *= Vec3::new(0.7, 0.0, 0.7);
                    p.turns = 0.0;
                }
                for axis in [0, 2] {
                    if (went[axis] - wanted[axis]).abs() > 1e-9 {
                        p.velocity[axis] = 0.0;
                    }
                }
            } else {
                p.position += wanted;
            }
            p.velocity *= p.drag;
            // Splinters far below are never seen again.
            p.position.y > -256.0 || ticks == 0
        });
        for (name, at) in landed {
            self.spark(name, at, Vec3::ZERO);
        }
    }

    /// Sparks and smoke that blocks give off by themselves, as Minecraft does: at random places near the player.
    pub fn tick_surroundings(&mut self) {
        let middle = self.player.body.position.floor().as_ivec3();
        let biome = self.biome_at(self.eyes(1.0)).and_then(|b| self.registry("worldgen/biome").get(b));
        let floating = biome.and_then(|(_, b)| b.get("attributes")).and_then(|a| a.get("minecraft:visual/ambient_particles"));
        let floating = floating.map(|f| f.get("argument").unwrap_or(f).list().to_vec()).unwrap_or_default();
        for i in 0..1334 {
            let range = if i % 2 == 0 { 16.0 } else { 32.0 };
            let all = &mut self.particles;
            let by = Vec3::new(all.random() - all.random(), all.random() - all.random(), all.random() - all.random()) * range;
            let pos = (middle + by.as_ivec3()).to_array();
            let Some(state) = self.map.block(pos) else { continue };
            if state != 0 {
                self.block_gives_off(pos, state);
            }
            for kind in &floating {
                let chance = kind.get("probability").and_then(Nbt::float).unwrap_or(0.0) as f32;
                let name = kind.get("particle").and_then(|p| p.get("type")).and_then(Nbt::str).unwrap_or_default();
                if self.look.table.collision(state).is_empty() && self.particles.random() < chance {
                    let inside = Vec3::new(self.particles.random(), self.particles.random(), self.particles.random());
                    self.spark(local(name), IVec3::from(pos).as_dvec3() + inside.as_dvec3(), Vec3::ZERO);
                }
            }
        }
        if self.seen_rain()[0] > 0.0 {
            for _ in 0..(self.weather.rain * self.weather.rain * 40.0) as u32 {
                let columns = self.weather.columns.len() as u32;
                if columns == 0 {
                    break;
                }
                let column = self.weather.columns[self.particles.below(columns) as usize];
                let below = self.map.block([column.x, column.low - 1, column.z]).unwrap_or(0);
                if column.snow || self.look.table.state(below).flags & 1 != 0 {
                    continue;
                }
                let top = self.look.table.outline(below).iter().map(|b| b[4]).fold(0.0, f64::max);
                let (x, z) = (f64::from(self.particles.random()), f64::from(self.particles.random()));
                let at = DVec3::new(f64::from(column.x) + x, f64::from(column.low - 1) + top.max(0.9), f64::from(column.z) + z);
                let hot = self.look.table.state(below).fluid == Fluid::Lava || self.look.table.block(below).name == "magma_block";
                self.spark(if hot { "smoke" } else { "rain" }, at, Vec3::ZERO);
            }
        }
    }

    fn block_gives_off(&mut self, pos: [i32; 3], state: u16) {
        let look = std::sync::Arc::clone(&self.look);
        let table = &look.table;
        let name = table.block(state).name.as_str();
        let corner = IVec3::from(pos).as_dvec3();
        let is = |key: &str, value: &str| table.property(state, key) == Some(value);
        let all = &mut self.particles;
        let mut dice = |n: u32| all.below(n) == 0;
        let (one_in_5, one_in_10, one_in_100) = (dice(5), dice(10), dice(100));
        let inside = Vec3::new(all.random(), all.random(), all.random()).as_dvec3();
        let away = table.property(state, "facing").map_or(DVec3::ZERO, |facing| match facing {
            "north" => DVec3::NEG_Z,
            "south" => DVec3::Z,
            "west" => DVec3::NEG_X,
            "east" => DVec3::X,
            _ => DVec3::ZERO,
        });
        let at = |x: f64, y: f64, z: f64| corner + DVec3::new(x, y, z);
        let below = |game: &Self| game.map.block([pos[0], pos[1] - 1, pos[2]]).unwrap_or(0);
        let open_below = |game: &Self| table.collision(below(game)).is_empty();
        let flame = |name: &str| {
            if name.starts_with("soul") {
                "soul_fire_flame"
            } else if name.starts_with("copper") {
                "copper_fire_flame"
            } else {
                "flame"
            }
        };
        match name {
            "torch" | "soul_torch" | "copper_torch" => {
                self.spark("smoke", at(0.5, 0.7, 0.5), Vec3::ZERO);
                self.spark(flame(name), at(0.5, 0.7, 0.5), Vec3::ZERO);
            }
            "wall_torch" | "soul_wall_torch" | "copper_wall_torch" => {
                let place = at(0.5, 0.92, 0.5) - away * 0.27;
                self.spark("smoke", place, Vec3::ZERO);
                self.spark(flame(name), place, Vec3::ZERO);
            }
            "redstone_torch" | "redstone_wall_torch" if is("lit", "true") => {
                let place = at(0.5, 0.7, 0.5) - away * 0.27 + if name.contains("wall") { DVec3::Y * 0.22 } else { DVec3::ZERO };
                self.red_dust(place + (inside - 0.5) * 0.2);
            }
            "redstone_wire" if !is("power", "0") => self.red_dust(at(inside.x, 0.06, inside.z)),
            "repeater" | "comparator" if is("powered", "true") => {
                self.red_dust(at(0.3 + inside.x * 0.4, 0.4, 0.3 + inside.z * 0.4))
            }
            _ if name.ends_with("redstone_ore") && is("lit", "true") => self.on_sides(pos, "", 0.06),
            "fire" | "soul_fire" => {
                if dice_of(&mut self.particles, 24) {
                    self.noise("block.fire.ambient", at(0.5, 0.5, 0.5), "block", 1.0, 0.7);
                }
                for _ in 0..3 {
                    let r = Vec3::new(self.particles.random(), self.particles.random(), self.particles.random()).as_dvec3();
                    self.spark("large_smoke", at(r.x, 0.5 + r.y * 0.5, r.z), Vec3::ZERO);
                }
            }
            "campfire" | "soul_campfire" if is("lit", "true") => {
                if one_in_10 {
                    self.noise("block.campfire.crackle", at(0.5, 0.5, 0.5), "block", 0.8, 0.9);
                }
                if name == "campfire" && one_in_5 {
                    self.spark("lava", at(0.5, 0.5, 0.5), Vec3::ZERO);
                }
            }
            "furnace" | "smoker" | "blast_furnace" if is("lit", "true") => {
                if one_in_10 {
                    let sound = match name {
                        "furnace" => "block.furnace.fire_crackle",
                        "smoker" => "block.smoker.smoke",
                        _ => "block.blastfurnace.fire_crackle",
                    };
                    self.noise(sound, at(0.5, 0.0, 0.5), "block", 1.0, 1.0);
                }
                let side = DVec3::new(away.z, 0.0, away.x) * (inside.x * 0.6 - 0.3);
                let place = at(0.5, inside.y * 6.0 / 16.0, 0.5) + away * 0.52 + side;
                if name == "smoker" {
                    self.spark("smoke", at(0.5, 1.1, 0.5), Vec3::ZERO);
                } else {
                    self.spark("smoke", place, Vec3::ZERO);
                    if name == "furnace" {
                        self.spark("flame", place, Vec3::ZERO);
                    }
                }
            }
            _ if name.ends_with("candle") && is("lit", "true") => {
                let count = table.property(state, "candles").and_then(|c| c.parse().ok()).unwrap_or(1);
                const PLACES: [&[[f64; 3]]; 4] = [
                    &[[0.5, 0.5, 0.5]],
                    &[[0.375, 0.44, 0.5], [0.625, 0.5, 0.44]],
                    &[[0.5, 0.313, 0.625], [0.375, 0.44, 0.5], [0.56, 0.5, 0.44]],
                    &[[0.44, 0.313, 0.56], [0.625, 0.44, 0.56], [0.375, 0.44, 0.375], [0.56, 0.5, 0.375]],
                ];
                for [x, y, z] in PLACES[(count - 1usize).min(3)] {
                    if dice_of(&mut self.particles, 3) {
                        self.spark("smoke", at(*x, *y, *z), Vec3::ZERO);
                    }
                    self.spark("small_flame", at(*x, *y, *z), Vec3::ZERO);
                }
            }
            _ if name.ends_with("candle_cake") && is("lit", "true") => self.spark("small_flame", at(0.5, 1.0, 0.5), Vec3::ZERO),
            "lava" => {
                let above = [pos[0], pos[1] + 1, pos[2]];
                if self.map.block(above) == Some(0) {
                    if one_in_100 {
                        self.spark("lava", at(inside.x, 1.0, inside.z), Vec3::ZERO);
                        self.noise("block.lava.pop", at(inside.x, 1.0, inside.z), "block", 0.3, 1.0);
                    }
                    if dice_of(&mut self.particles, 200) {
                        self.noise("block.lava.ambient", at(0.5, 0.5, 0.5), "block", 0.3, 1.0);
                    }
                }
            }
            "water" => {
                if is("level", "0") {
                    if one_in_10 {
                        self.spark("underwater", corner + inside, Vec3::ZERO);
                    }
                } else if dice_of(&mut self.particles, 64) {
                    self.noise("block.water.ambient", at(0.5, 0.5, 0.5), "block", 0.9, 1.0);
                }
            }
            "bubble_column" => {
                self.spark(if is("drag", "true") { "current_down" } else { "bubble_column_up" }, corner + inside, Vec3::Y * 0.04);
            }
            "nether_portal" => {
                if one_in_100 {
                    self.noise("block.portal.ambient", at(0.5, 0.5, 0.5), "block", 0.5, 1.0);
                }
                for _ in 0..4 {
                    let velocity = self.particles.puff(0.25);
                    let r = Vec3::new(self.particles.random(), self.particles.random(), self.particles.random()).as_dvec3();
                    let side = if self.particles.below(2) == 0 { 1.0 } else { -1.0 };
                    let away = Vec3::splat(self.particles.random() * 2.0 * side);
                    let across = is("axis", "x");
                    let place = if across {
                        at(r.x, r.y, 0.5 + 0.25 * f64::from(side))
                    } else {
                        at(0.5 + 0.25 * f64::from(side), r.y, r.z)
                    };
                    let velocity = if across {
                        Vec3::new(velocity.x, velocity.y, away.z)
                    } else {
                        Vec3::new(away.x, velocity.y, velocity.z)
                    };
                    self.spark("portal", place, velocity);
                }
            }
            "ender_chest" => {
                for _ in 0..3 {
                    let velocity = self.particles.puff(1.0);
                    self.spark("portal", corner + inside, velocity);
                }
            }
            "end_rod" if one_in_5 => {
                let velocity = Vec3::new(self.particles.bell(), self.particles.bell(), self.particles.bell()) * 0.005;
                self.spark("end_rod", at(0.5, 0.5, 0.5) + (inside - 0.5) * 0.4, velocity);
            }
            "enchanting_table" => {
                // Letters come from bookshelves two blocks away, unless something is between.
                for (x, z) in
                    (-2..=2i32).flat_map(|x| (-2..=2i32).map(move |z| (x, z))).filter(|(x, z)| x.abs() == 2 || z.abs() == 2)
                {
                    let y = self.particles.below(2) as i32;
                    let block = |x: i32, z: i32| table.block(self.map.block([pos[0] + x, pos[1] + y, pos[2] + z]).unwrap_or(0));
                    let free =
                        table.collision(self.map.block([pos[0] + x / 2, pos[1] + y, pos[2] + z / 2]).unwrap_or(0)).is_empty();
                    if block(x, z).name == "bookshelf" && free && dice_of(&mut self.particles, 16) {
                        let r = Vec3::new(self.particles.random(), -self.particles.random(), self.particles.random());
                        let from = Vec3::new(x as f32 - 0.5, y as f32 - 1.0, z as f32 - 0.5) + r;
                        self.spark("enchant", at(0.5, 2.0, 0.5), from);
                    }
                }
            }
            "brewing_stand" => {
                self.spark("smoke", at(0.4 + inside.x * 0.2, 0.7 + inside.y * 0.3, 0.4 + inside.z * 0.2), Vec3::ZERO)
            }
            "mycelium" if one_in_10 => self.spark("mycelium", at(inside.x, 1.1, inside.z), Vec3::ZERO),
            "spore_blossom" => {
                self.spark("falling_spore_blossom", at(inside.x, 0.7, inside.z), Vec3::ZERO);
                for _ in 0..14 {
                    let r = self.particles.puff(10.0).as_dvec3();
                    let place = at(r.x, -r.y.abs(), r.z);
                    if self.map.block(place.floor().as_ivec3().to_array()) == Some(0) {
                        self.spark("spore_blossom_air", place, Vec3::ZERO);
                    }
                }
            }
            "crying_obsidian" if one_in_5 && open_below(self) => {
                self.spark("dripping_obsidian_tear", at(inside.x, -0.05, inside.z), Vec3::ZERO);
            }
            "respawn_anchor" if !is("charges", "0") => {
                if one_in_100 {
                    self.noise("block.respawn_anchor.ambient", at(0.5, 0.5, 0.5), "block", 1.0, 1.0);
                }
                let up = Vec3::Y * (self.particles.random() * 0.04);
                self.spark("reverse_portal", at(inside.x, 1.0 + inside.y * 0.6, inside.z), up);
            }
            "pointed_dripstone" if is("vertical_direction", "down") && is("thickness", "tip") && is("waterlogged", "false") => {
                if dice_of(&mut self.particles, 8) {
                    self.spark("dripping_dripstone_water", at(0.5, 0.3, 0.5), Vec3::ZERO);
                }
            }
            "beehive" | "bee_nest" if is("honey_level", "5") => {
                self.spark("dripping_honey", at(inside.x, -0.05, inside.z), Vec3::ZERO);
            }
            "firefly_bush" if self.map.light(pos)[0] == 0 || self.clock.rem_euclid(24000) > 12600 => {
                if one_in_5 {
                    let r = self.particles.puff(4.0).as_dvec3();
                    self.spark("firefly", at(0.5 + r.x, 0.5 + r.y.abs(), 0.5 + r.z), Vec3::ZERO);
                }
            }
            "cherry_leaves" if one_in_10 && open_below(self) => {
                self.spark("cherry_leaves", at(inside.x, -0.05, inside.z), Vec3::ZERO)
            }
            "pale_oak_leaves" if one_in_10 && open_below(self) => {
                self.spark("pale_oak_leaves", at(inside.x, -0.05, inside.z), Vec3::ZERO);
            }
            _ if name.ends_with("_leaves") => {
                if one_in_100 && open_below(self) {
                    if name.contains("poplar") {
                        self.spark(name, at(inside.x, -0.05, inside.z), Vec3::ZERO);
                    } else {
                        let [r, g, b, _] = self.splinter_color(state, corner).map(i64::from);
                        let color = Nbt::Int(0xff << 24 | r << 16 | g << 8 | b);
                        self.particle("tinted_leaves", at(inside.x, -0.05, inside.z), Vec3::ZERO, &color);
                    }
                }
                // Rain runs through.
                if self.weather.rain > 0.5
                    && one_in_10
                    && self.map.light([pos[0], pos[1] + 1, pos[2]])[0] == 15
                    && open_below(self)
                {
                    self.spark("dripping_water", at(inside.x, -0.05, inside.z), Vec3::ZERO);
                }
            }
            "suspicious_sand" | "suspicious_gravel" | "gravel" | "sand" | "red_sand" => {
                if dice_of(&mut self.particles, 16) && below(self) == 0 {
                    let details = Nbt::Int(state.into());
                    self.particle("falling_dust", at(inside.x, -0.05, inside.z), Vec3::ZERO, &details);
                }
            }
            "barrier" | "light" => {
                let holds = self.held().map(|i| self.facts.item(i.id).name.as_str() == name);
                if holds == Some(true) && self.player.creative() {
                    self.particle("block_marker", at(0.5, 0.5, 0.5), Vec3::ZERO, &Nbt::Int(state.into()));
                }
            }
            "spawner" => {
                for kind in ["smoke", "flame"] {
                    self.spark(kind, corner + inside, Vec3::ZERO);
                }
            }
            _ => {
                // Fluids drip through a block.
                if table.state(state).is(frost_world::flags::SOLID) && one_in_10 && open_below(self) {
                    let above = self.map.block([pos[0], pos[1] + 1, pos[2]]).unwrap_or(0);
                    let kind = match table.state(above).fluid {
                        Fluid::Water => "dripping_water",
                        Fluid::Lava => "dripping_lava",
                        Fluid::None => return,
                    };
                    if table.state(below(self)).fluid == Fluid::None {
                        self.spark(kind, at(inside.x, -0.05, inside.z), Vec3::ZERO);
                    }
                }
            }
        }
    }

    fn red_dust(&mut self, at: DVec3) {
        self.particle("dust", at, Vec3::ZERO, &Nbt::List(vec![Nbt::Int(0xff_0000), Nbt::Float(1.0)]));
    }

    /// One on each open side of a block. Without a name it is red dust.
    fn on_sides(&mut self, pos: [i32; 3], name: &str, out: f64) {
        for side in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            let next = self.map.block((IVec3::from(pos) + side).to_array()).unwrap_or(0);
            if self.look.table.state(next).is(frost_world::flags::SOLID) {
                continue;
            }
            let r = Vec3::new(self.particles.around(), self.particles.around(), self.particles.around()).as_dvec3() * 0.5;
            let flat = r * (DVec3::ONE - side.as_dvec3().abs());
            let at = IVec3::from(pos).as_dvec3() + 0.5 + side.as_dvec3() * (0.5 + out) + flat;
            if name.is_empty() {
                self.red_dust(at);
            } else {
                self.spark(name, at, Vec3::ZERO);
            }
        }
    }

    /// Some sparks spread over a body.
    pub fn sparks_on(&mut self, e: &Entity, name: &str, count: u32, speed: f32) {
        let area = e.bounds();
        for _ in 0..count {
            let r = [self.particles.random(), self.particles.random(), self.particles.random()].map(f64::from);
            let at = DVec3::from_array(std::array::from_fn(|i| area[i] + (area[i + 3] - area[i]) * r[i]));
            let velocity = Vec3::new(self.particles.bell(), self.particles.bell(), self.particles.bell()) * speed;
            self.spark(name, at, velocity);
        }
    }

    /// The mist of lingering potions and dragon's breath: one particle for each square block of it.
    fn cloud(&mut self, e: &Entity) {
        let Some([kind, details]) = e.value(10).map(Nbt::list) else { return };
        let name = self.facts.name("particle_type", kind.int().unwrap_or(0) as usize).to_owned();
        let radius = e.value(8).and_then(Nbt::float).unwrap_or(3.0).clamp(0.0, 32.0);
        // It is about to begin.
        let waits = e.number(9) != 0;
        let (radius, count) = if waits { (0.2, 2) } else { (radius, (std::f64::consts::PI * radius * radius).ceil() as u32) };
        if waits && self.particles.below(2) == 0 {
            return;
        }
        for _ in 0..count {
            let angle = f64::from(self.particles.random()) * std::f64::consts::TAU;
            let far = f64::from(self.particles.random()).sqrt() * radius;
            let velocity = self.particles.puff(0.02) + Vec3::Y * 0.01;
            self.particle(&name, e.position + DVec3::new(angle.cos() * far, 0.0, angle.sin() * far), velocity, details);
        }
    }

    /// What mobs give off without being told by the server.
    pub fn tick_auras(&mut self) {
        let near = self.player.body.position;
        let seen = self.crowd.all.values().filter(|e| e.position.distance_squared(near) < 32.0 * 32.0);
        let seen: Vec<Entity> = seen.chain((self.camera > 0).then_some(&self.me)).cloned().collect();
        for e in &seen {
            // Colours of potion effects.
            if e.is_living()
                && let Some(effects) = e.value(10).map(Nbt::list).filter(|l| !l.is_empty())
                && self.particles.below(if e.flag(5) { 15 } else { 4 }) == 0
            {
                let one = &effects[self.particles.below(effects.len() as u32) as usize];
                if let [kind, details] = one.list() {
                    let name = self.facts.name("particle_type", kind.int().unwrap_or(0) as usize).to_owned();
                    let area = e.bounds();
                    let r = [self.particles.random(), self.particles.random(), self.particles.random()].map(f64::from);
                    let at = DVec3::from_array(std::array::from_fn(|i| area[i] + (area[i + 3] - area[i]) * r[i]));
                    self.particle(&name, at, Vec3::ONE, details);
                }
            }
            let moved = (e.position - e.before).as_vec3();
            match e.kind.as_str() {
                "blaze" => self.sparks_on(e, "large_smoke", 2, 0.0),
                "enderman" | "endermite" => {
                    for _ in 0..2 {
                        let velocity = self.particles.puff(1.0) - Vec3::Y * 0.5;
                        let r = self.particles.puff(0.3).as_dvec3();
                        let height = e.size[1] * f64::from(self.particles.random());
                        self.spark("portal", e.position + r + DVec3::Y * height, velocity);
                    }
                }
                "magma_cube" if e.on_ground && moved.y < -0.05 => self.sparks_on(e, "flame", 8, 0.02),
                "slime" if e.on_ground && moved.y < -0.05 => self.sparks_on(e, "item_slime", 8, 0.02),
                "firework_rocket" if e.age % 2 == 0 => {
                    let velocity = Vec3::new(self.particles.bell() * 0.05, -moved.y * 0.5, self.particles.bell() * 0.05);
                    self.spark("firework", e.position, velocity);
                }
                "arrow" | "spectral_arrow" if moved.length() > 0.5 && e.number(8) & 1 != 0 => {
                    for i in 0..4 {
                        self.spark("crit", e.position + moved.as_dvec3() * f64::from(i) / 4.0, -moved + Vec3::Y * 0.2);
                    }
                }
                "area_effect_cloud" => self.cloud(e),
                "wither_skull" | "fireball" => self.spark("smoke", e.position + DVec3::Y * 0.5, Vec3::ZERO),
                "dragon_fireball" => self.spark("dragon_breath", e.position + DVec3::Y * 0.5, Vec3::ZERO),
                "wind_charge" | "breeze_wind_charge" => {}
                "ender_pearl" if e.age % 2 == 0 => {}
                "tnt" => self.spark("smoke", e.position + DVec3::Y * 0.5, Vec3::ZERO),
                "glow_squid" => self.sparks_on(e, "glow", 1, 0.0),
                "witch" if self.particles.below(60) == 0 => self.sparks_on(e, "witch", 3, 0.05),
                "squid" | "dolphin" => {}
                _ => {}
            }
            // Sprinting stirs up the ground.
            if e.flag(3) && e.on_ground && !e.sneaking() {
                self.stir(e.position, moved, e.size[0]);
            }
        }
        let p = &self.player;
        if p.body.sprinting && p.body.on_ground && !p.spectator() {
            let velocity = p.body.velocity.as_vec3();
            self.stir(p.body.position, velocity, 0.6);
        }
    }

    fn stir(&mut self, at: DVec3, velocity: Vec3, width: f64) {
        let state = self.map.block((at - DVec3::Y * 0.2).floor().as_ivec3().to_array()).unwrap_or(0);
        if state == 0 || self.look.table.state(state).fluid != Fluid::None {
            return;
        }
        let r = DVec3::new(f64::from(self.particles.around()), 0.0, f64::from(self.particles.around())) * width * 0.5;
        let color = self.splinter_color(state, at);
        let velocity = Vec3::new(velocity.x * -4.0, 1.5, velocity.z * -4.0);
        self.particles.splinter(at + r + DVec3::Y * 0.1, velocity, state, color, 1.0);
    }

    /// Things that the server says about an entity by a number.
    pub fn entity_status(&mut self, id: i32, status: u8) {
        let own = id == self.player.entity_id;
        let Some(e) = (if own { Some(&self.me) } else { self.crowd.all.get(&id) }).cloned() else { return };
        match status {
            60 | 20 => self.sparks_on(&e, "poof", 20, 0.02),
            6 => self.sparks_on(&e, "smoke", 7, 0.02),
            7 | 18 | 12 | 41 => self.sparks_on(&e, "heart", if status == 12 { 5 } else { 7 }, 0.02),
            40 => self.sparks_on(&e, "smoke", 7, 0.02),
            38 => self.sparks_on(&e, "happy_villager", 7, 0.01),
            8 => {
                self.sparks_on(&e, "splash", 24, 0.1);
                self.noise("entity.wolf.shake", e.position, "neutral", 0.4, 1.0);
            }
            3 if matches!(e.kind.as_str(), "snowball" | "egg") => {
                let whole = self.facts.id("item", &e.kind).unwrap_or(0) as u16;
                self.crumbs(e.item(8).map_or(whole, |i| i.id), e.position, 8);
            }
            16 => {
                let pitch = 0.3 + self.particles.random() * 0.7;
                self.noise("entity.zombie_villager.cure", e.position, "hostile", 1.5, pitch);
            }
            21 => self.noise("entity.guardian.attack", e.position, "hostile", 1.0, 1.0),
            29 | 30 => {
                let pitch = 0.8 + self.particles.random() * 0.4;
                let name = if status == 29 { "item.shield.block" } else { "item.shield.break" };
                self.noise(name, e.position, "player", 0.8, pitch);
            }
            32 => self.noise("entity.armor_stand.hit", e.position, "neutral", 0.3, 1.0),
            45 => {
                if let Some(food) = &e.equipment[0] {
                    let (sin, cos) = e.body[1].to_radians().sin_cos();
                    let mouth = e.position + DVec3::new(-f64::from(sin), 0.4, f64::from(cos)) * 0.5;
                    self.crumbs(food.id, mouth, 8);
                }
            }
            // Something worn or held breaks: hands, head, chest, legs, feet.
            47..=52 => {
                if let Some(item) = &e.equipment[[0, 1, 5, 4, 3, 2][usize::from(status - 47)]] {
                    let sound = self.facts.component(item, "break_sound").as_str().unwrap_or("entity.item.break").to_owned();
                    let pitch = 0.8 + self.particles.random() * 0.4;
                    self.noise(crate::facts::local(&sound), e.position, "player", 0.8, pitch);
                    self.crumbs(item.id, e.position + DVec3::Y * e.size[2], 5);
                }
            }
            53 | 54 => {
                let honey = self.look.table.find("honey_block").unwrap_or(0);
                for _ in 0..if status == 53 { 5 } else { 10 } {
                    self.particle("block", e.position, Vec3::ZERO, &Nbt::List(vec![Nbt::Int(honey.into())]));
                }
            }
            63 => self.noise("entity.sniffer.digging", e.position, "neutral", 1.0, 1.0),
            13 => self.sparks_on(&e, "angry_villager", 5, 0.02),
            14 => self.sparks_on(&e, "happy_villager", 5, 0.02),
            15 => self.sparks_on(&e, "witch", 10, 0.13),
            42 => self.sparks_on(&e, "splash", 5, 0.02),
            46 => {
                for _ in 0..128 {
                    let velocity = self.particles.puff(0.2);
                    let r = [self.particles.around(), self.particles.random(), self.particles.around()].map(f64::from);
                    let (by, height) = (e.size[0], e.size[1]);
                    let at = e.position + DVec3::new(r[0] * by, r[1] * height, r[2] * by);
                    self.spark("portal", at, velocity);
                }
            }
            35 => {
                for _ in 0..150 {
                    let velocity = self.particles.puff(1.0).normalize_or_zero() * (0.3 + self.particles.random() * 0.5);
                    self.spark("totem_of_undying", e.position + DVec3::Y * 1.0, velocity + Vec3::Y * 0.2);
                }
                self.noise("item.totem.use", e.position, "player", 1.0, 1.0);
                if own {
                    self.totem = Some(self.ticks);
                }
            }
            17 if e.kind == "firework_rocket" => self.firework(&e),
            _ => {}
        }
    }

    /// Bits of an item that fly about.
    fn crumbs(&mut self, item: u16, at: DVec3, count: u32) {
        for _ in 0..count {
            let velocity = self.particles.puff(0.1) + Vec3::Y * 0.1;
            self.particle("item", at, velocity, &Nbt::List(vec![Nbt::Int(item.into())]));
        }
    }

    fn firework(&mut self, e: &Entity) {
        let Some(Some(Data::Item(Some(item)))) = e.data.get(8) else { return };
        let explosions = item.component("fireworks").and_then(|f| f.list().get(1)).map(Nbt::list).unwrap_or_default().to_vec();
        if explosions.is_empty() {
            self.sparks_on(e, "poof", 4, 0.05);
            return;
        }
        let far = e.position.distance_squared(self.eyes(1.0)) > 256.0;
        let large = explosions.len() >= 3 || explosions.iter().any(|x| x.list().first().and_then(Nbt::int) == Some(1));
        let sound = format!("entity.firework_rocket.{}blast{}", if large { "large_" } else { "" }, if far { "_far" } else { "" });
        let pitch = 0.95 + self.particles.random() * 0.1;
        self.noise(&sound, e.position, "ambient", 20.0, pitch);
        for explosion in &explosions {
            let [shape, colors, fades, trail, twinkle] = explosion.list() else { continue };
            let colors: Vec<i64> = colors.list().iter().filter_map(Nbt::int).collect();
            let colors = if colors.is_empty() { vec![0x1e1b1b] } else { colors };
            if twinkle.int() == Some(1) {
                self.noise("entity.firework_rocket.twinkle", e.position, "ambient", 20.0, 1.0);
            }
            let mut ways: Vec<Vec3> = Vec::new();
            match shape.int() {
                // A star and a creeper's face stand upright.
                Some(shape @ (2 | 3)) => {
                    let line: Vec<[f32; 2]> = if shape == 2 {
                        let tip = |i: usize| {
                            let radius = if i.is_multiple_of(2) { 1.0 } else { 0.4 };
                            let (sin, cos) = (i as f32 / 10.0 * TAU).sin_cos();
                            [sin * radius, cos * radius]
                        };
                        (0..10)
                            .flat_map(|i| (0..6).map(move |k| (i, k as f32 / 6.0)))
                            .map(|(i, k)| {
                                let (a, b) = (tip(i), tip(i + 1));
                                [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
                            })
                            .collect()
                    } else {
                        // Eyes, nose and mouth.
                        let boxes = [
                            [-0.6, 0.0, 0.4, 0.4],
                            [0.2, 0.0, 0.4, 0.4],
                            [-0.2, -0.4, 0.4, 0.4],
                            [-0.4, -0.8, 0.2, 0.6],
                            [0.2, -0.8, 0.2, 0.6],
                            [-0.2, -0.6, 0.4, 0.2],
                        ];
                        boxes
                            .iter()
                            .flat_map(|b: &[f32; 4]| {
                                (0..16).map(move |i| [b[0] + b[2] * (i % 4) as f32 / 3.0, b[1] + b[3] * (i / 4) as f32 / 3.0])
                            })
                            .collect()
                    };
                    let (sin, cos) = (self.particles.random() * TAU).sin_cos();
                    for depth in [-0.12, 0.0, 0.12] {
                        ways.extend(line.iter().map(|[x, y]| Vec3::new(x * cos + depth * sin, *y, x * sin - depth * cos) * 0.5));
                    }
                }
                Some(4) => {
                    let push = Vec3::new(self.particles.bell(), 0.0, self.particles.bell()) * 0.05;
                    for _ in 0..70 {
                        ways.push(
                            push + Vec3::new(
                                self.particles.bell() * 0.15,
                                0.5 * self.particles.random(),
                                self.particles.bell() * 0.15,
                            ),
                        );
                    }
                }
                shape => {
                    let (count, speed) = if shape == Some(1) { (400, 0.5) } else { (100, 0.25) };
                    for _ in 0..count {
                        let way =
                            Vec3::new(self.particles.bell(), self.particles.bell(), self.particles.bell()).normalize_or_zero();
                        ways.push(way * speed * (0.9 + 0.1 * self.particles.bell()));
                    }
                }
            }
            // shortcut: the trail is a second, slower ball and the last colour comes halfway for some of the sparks.
            let steps = if trail.int() == Some(1) { 2 } else { 1 };
            let fades: Vec<i64> = fades.list().iter().filter_map(Nbt::int).collect();
            for way in ways {
                for step in 0..steps {
                    let start = self.particles.all.len();
                    self.spark("firework", e.position, way * if step == 0 { 1.0 } else { 0.6 });
                    let late = !fades.is_empty() && self.particles.below(2) == 0;
                    let from = if late { &fades } else { &colors };
                    let color = rgb(from[self.particles.below(from.len() as u32) as usize]);
                    if let Some(p) = self.particles.all.get_mut(start) {
                        (p.color, p.size) = (color, p.size * 1.5);
                    }
                }
            }
            self.particle("flash", e.position, Vec3::ZERO, &Nbt::Int(colors[0]));
        }
    }

    /// What the server says about a place by a number.
    pub fn level_event(&mut self, kind: i32, pos: [i32; 3], data: i32) {
        let corner = IVec3::from(pos).as_dvec3();
        let middle = corner + 0.5;
        self.level_sound(kind, middle, data);
        let many = |game: &mut Self, name: &str, count: u32, spread: f32, speed: f32| {
            for _ in 0..count {
                let shift = game.particles.puff(spread).as_dvec3();
                let velocity = game.particles.puff(speed);
                game.spark(name, middle + shift, velocity);
            }
        };
        match kind {
            2001 => {
                let state = data as u16;
                self.shatter(pos, state);
            }
            2000 | 2010 => {
                let way =
                    [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X][(data as usize).min(5)].as_vec3();
                for _ in 0..10 {
                    let speed = self.particles.random() * 0.2 + 0.01;
                    let shift = self.particles.puff(0.25);
                    let name = if kind == 2000 { "smoke" } else { "white_smoke" };
                    self.spark(name, middle + (way * 0.6 + shift).as_dvec3(), way * speed + shift * 0.1);
                }
            }
            2002 | 2007 => {
                let glass = self.facts.id("item", "splash_potion").unwrap_or(0) as i64;
                for _ in 0..8 {
                    let r = Vec3::new(self.particles.bell() * 0.15, self.particles.random() * 0.2, self.particles.bell() * 0.15);
                    self.particle("item", corner + DVec3::new(0.5, 0.0, 0.5), r, &Nbt::List(vec![Nbt::Int(glass)]));
                }
                let name = if kind == 2007 { "instant_effect" } else { "effect" };
                for _ in 0..100 {
                    let (speed, angle) = (self.particles.random() * 4.0, self.particles.random() * TAU);
                    let way = Vec3::new(angle.cos() * speed, 0.01 + self.particles.random() * 0.5, angle.sin() * speed);
                    let details = Nbt::List(vec![Nbt::Int(data.into()), Nbt::Float(f64::from(speed / 4.0))]);
                    self.particle(name, corner + DVec3::new(0.5, 0.3, 0.5) + (way * 0.1).as_dvec3(), way * 0.5, &details);
                }
            }
            2003 => {
                for i in 0..40 {
                    let (sin, cos) = (i as f32 / 40.0 * TAU).sin_cos();
                    self.spark(
                        "portal",
                        middle + DVec3::new(f64::from(cos) * 5.0, -0.1, f64::from(sin) * 5.0),
                        Vec3::new(cos * -5.0, 0.0, sin * -5.0),
                    );
                }
            }
            2004 => {
                many(self, "smoke", 20, 1.0, 0.0);
                many(self, "flame", 20, 1.0, 0.0);
            }
            1505 | 2011 | 2012 => {
                for _ in 0..if kind == 1505 { data.clamp(0, 100) } else { 15 } {
                    let r =
                        Vec3::new(self.particles.around() * 0.6, self.particles.random() * 0.6, self.particles.around() * 0.6);
                    self.spark("happy_villager", corner + DVec3::new(0.5, 0.1, 0.5) + r.as_dvec3(), Vec3::ZERO);
                }
            }
            2006 => {
                for _ in 0..200 {
                    let (speed, angle) = (self.particles.random() * 4.0, self.particles.random() * TAU);
                    let way = Vec3::new(angle.cos() * speed, 0.01 + self.particles.random() * 0.5, angle.sin() * speed) * 0.1;
                    self.spark("dragon_breath", middle + way.as_dvec3(), way);
                }
            }
            2008 => self.spark("explosion", middle, Vec3::ZERO),
            2009 => many(self, "cloud", 8, 0.5, 0.0),
            2013 => {
                let state = self.map.block(pos).unwrap_or(0);
                for _ in 0..data.clamp(0, 300) {
                    let r = Vec3::new(self.particles.bell(), 0.0, self.particles.bell()) * 1.2;
                    let velocity = Vec3::new(0.0, self.particles.random() * 0.3, 0.0);
                    self.particle(
                        "dust_pillar",
                        corner + DVec3::new(0.5, 1.0, 0.5) + r.as_dvec3(),
                        velocity,
                        &Nbt::Int(state.into()),
                    );
                }
            }
            1500 => {
                for _ in 0..10 {
                    let r = Vec3::new(self.particles.random(), 0.3 + self.particles.random() * 0.7, self.particles.random());
                    self.spark("composter", corner + r.as_dvec3(), Vec3::ZERO);
                }
            }
            1501 => {
                for _ in 0..8 {
                    let r = Vec3::new(self.particles.random(), 1.2, self.particles.random());
                    self.spark("large_smoke", corner + r.as_dvec3(), Vec3::ZERO);
                }
            }
            1502 => many(self, "smoke", 5, 0.2, 0.0),
            1503 => {
                for _ in 0..16 {
                    let r = Vec3::new(self.particles.random() * 0.4 + 0.3, 0.8125, self.particles.random() * 0.4 + 0.3);
                    self.spark("smoke", corner + r.as_dvec3(), Vec3::ZERO);
                }
            }
            1504 => self.spark("dripping_dripstone_water", corner + DVec3::new(0.5, 0.3, 0.5), Vec3::ZERO),
            3002 => (0..3).for_each(|_| self.on_sides(pos, "electric_spark", 0.05)),
            3003 => (0..4).for_each(|_| self.on_sides(pos, "wax_on", 0.05)),
            3004 => (0..4).for_each(|_| self.on_sides(pos, "wax_off", 0.05)),
            3005 => (0..4).for_each(|_| self.on_sides(pos, "scrape", 0.05)),
            3006 => self.on_sides(pos, "sculk_charge_pop", 0.05),
            3007 => {
                (0..10).for_each(|i| self.spark("shriek", corner + DVec3::new(0.5, 0.5 + f64::from(i) * 0.05, 0.5), Vec3::ZERO))
            }
            3008 => {
                self.shatter(pos, data as u16);
            }
            3009 => (0..4).for_each(|_| self.on_sides(pos, "egg_crack", 0.05)),
            3011 | 3012 | 3021 => many(self, if data == 1 { "soul_fire_flame" } else { "flame" }, 20, 1.0, 0.0),
            3013 | 3019 => {
                many(
                    self,
                    if kind == 3019 { "trial_spawner_detection_ominous" } else { "trial_spawner_detection" },
                    30 + data.clamp(0, 10) as u32 * 5,
                    0.65,
                    0.0,
                );
            }
            3014..=3018 => many(self, "small_flame", 20, 0.4, 0.02),
            _ => {}
        }
    }
}

fn r8(part: f32, of: u8) -> u8 {
    (part * f32::from(of)) as u8
}

fn dice_of(all: &mut Particles, n: u32) -> bool {
    all.below(n) == 0
}

impl Stage<'_> {
    pub fn particles(&mut self) {
        let look = self.facing();
        let [right, up] = [Vec3::X, Vec3::Y].map(|v| look.transform_vector3(v));
        let forward = -look.transform_vector3(Vec3::Z);
        let game = self.game;
        for p in &game.particles.all {
            let at = (p.before.lerp(p.position, f64::from(self.partial)) - self.eyes).as_vec3();
            if at.dot(forward) < 0.0 {
                continue;
            }
            let age = (p.age as f32 + self.partial) / p.life as f32;
            let size = p.size
                * match p.growth {
                    Growth::Same => 1.0,
                    Growth::Appears => (age * 32.0).clamp(0.0, 1.0),
                    Growth::Shrinks => 1.0 - age * age * 0.5,
                    Growth::Grows => (age * 0.75).clamp(0.0, 1.0),
                };
            let (texture, layer) = match p.picture {
                Picture::Kind(kind, which) => {
                    let name = game.facts.name("particle_type", kind);
                    let frames = self.art.particle(name);
                    let count = frames.len();
                    if count == 0 {
                        continue;
                    }
                    let frame = which.map_or((age * count as f32) as usize, |w| usize::from(w) % count).min(count - 1);
                    let Some(texture) = self.art.texture(self.atlas, &frames[frame]) else { continue };
                    (Rect { height: texture.height.min(texture.width), ..texture }, 0)
                }
                Picture::Block(state, [u, v]) => {
                    let layer = game.look.models.particles.get(usize::from(state)).copied().unwrap_or(0);
                    (Rect { x: u / 4.0, y: v / 4.0, width: 0.25, height: 0.25, zoom: 1.0 }, u32::from(layer) + 1)
                }
                Picture::Marker(state) => {
                    let layer = game.look.models.particles.get(usize::from(state)).copied().unwrap_or(0);
                    (Rect { x: 0.0, y: 0.0, width: 1.0, height: 1.0, zoom: 1.0 }, u32::from(layer) + 1)
                }
                Picture::Item(id, [u, v]) => {
                    let item = frost_net::Item { id, count: 1, ..Default::default() };
                    let how = Situation::default();
                    let parts = self.art.parts(&game.facts, &item, frost_assets::View::Ground, how);
                    let quad = parts.first().and_then(|(part, _)| part.quads.first().map(|q| q.texture));
                    let Some(texture) = quad.and_then(|q| self.art.items_texture(self.atlas, q)) else { continue };
                    let cell = texture.width / 4.0;
                    (texture.part((u * cell).floor(), (v * cell).floor(), cell, cell), 0)
                }
            };
            let mut color = p.color;
            if p.fades > 0.0 && age > 1.0 - p.fades {
                color[3] = (f32::from(color[3]) * ((1.0 - age) / p.fades).clamp(0.0, 1.0)) as u8;
            }
            let (sin, cos) = p.turn.sin_cos();
            let (a, b) = ((right * cos + up * sin) * size, (up * cos - right * sin) * size);
            let light = self.light(p.position).map(|l| l * 17);
            let places = [at - a + b, at - a - b, at + a - b, at + a + b];
            let uv = texture.corners();
            let solid = color[3] == 255 && !matches!(p.picture, Picture::Kind(..));
            let batch = if solid { &mut self.scene.solid } else { &mut self.scene.translucent };
            batch.quad(std::array::from_fn(|i| Point {
                position: places[i],
                uv: uv[i],
                color,
                light,
                flags: if p.bright { BRIGHT } else { 0 },
                hurt: 0,
                layer,
            }));
        }
    }

    /// Cracks in blocks that are being dug.
    pub fn cracks(&mut self) {
        let game = self.game;
        let own = game.digging.block.filter(|_| game.digging.progress > 0.0);
        let own = own.map(|pos| (pos, (game.digging.progress * 10.0) as u8));
        let others = game.cracks.iter().filter(|(by, _)| **by != game.player.entity_id).map(|(_, c)| (c.0, c.1));
        for (pos, stage) in own.into_iter().chain(others) {
            if stage == 0 && own.is_some_and(|o| o.0 == pos) || stage > 10 {
                continue;
            }
            let texture = format!("block/destroy_stage_{}", stage.saturating_sub(1).min(9));
            let Some(texture) = self.art.texture(self.atlas, &texture) else { continue };
            let state = game.map.block(pos).unwrap_or(0);
            let place = Mat4::from_translation((IVec3::from(pos).as_dvec3() - self.eyes).as_vec3());
            for quad in game.look.models.quads(state, 0) {
                // The cracks run over the block without regard to its own pictures.
                let normal = (quad.corners[1] - quad.corners[0]).cross(quad.corners[2] - quad.corners[0]).abs();
                let flat = |c: Vec3| {
                    let [u, v] = if normal.y > normal.x && normal.y > normal.z {
                        [c.x, c.z]
                    } else if normal.x > normal.z {
                        [c.z, 1.0 - c.y]
                    } else {
                        [c.x, 1.0 - c.y]
                    };
                    [texture.x + u.clamp(0.0, 1.0) * 16.0, texture.y + v.clamp(0.0, 1.0) * 16.0]
                };
                self.scene.cracks.quad(quad.corners.map(|c| Point {
                    position: place.transform_point3(c),
                    uv: flat(c),
                    color: [255; 4],
                    flags: BRIGHT,
                    ..Point::default()
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_numbers_stay_in_range() {
        let mut all = Particles::default();
        for _ in 0..10_000 {
            assert!((0.0..1.0).contains(&all.random()));
            assert!(all.below(3) < 3);
        }
        let mean = (0..10_000).map(|_| all.bell()).sum::<f32>() / 10_000.0;
        assert!(mean.abs() < 0.05, "{mean}");
    }

    #[test]
    fn drops_have_the_colour_of_their_fluid() {
        assert_eq!(drop_color("falling_dripstone_water"), drop_color("dripping_water"));
        assert_eq!(drop_color("flame"), None);
    }
}
