//! Blocks that are more than their model: chests with lids, signs with text, banners, heads, bells and so on.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use frost_assets::{Models, View};
use frost_net::{Item, Nbt, V26_2, before};
use frost_render::{Atlas, BRIGHT, PORTAL, Point};
use frost_world::BlockTable;
use glam::{DVec3, IVec3, Mat4, Vec3};

use crate::art::{DYES, Paint, Situation, dye, multiply, rgb};
use crate::bodies::Stage;
use crate::entities::Entity;
use crate::facts::{Facts, local};
use crate::game::Game;
use crate::guest::Drawn;

/// What has to be drawn besides the model.
#[derive(Clone, Debug, PartialEq)]
enum Shape {
    /// The picture, and whether it has a dress for Christmas.
    Chest(String, bool),
    Shulker(String),
    Sign {
        hanging: bool,
    },
    /// Model and picture.
    Head(&'static str, &'static str),
    Banner(usize),
    /// Its colour. Newer versions have models for beds.
    Bed(String),
    Bell,
    Conduit,
    Enchanting,
    Lectern,
    Pot,
    Statue(String),
    Portal,
    Gateway,
    Beacon,
    Brushed,
    Campfire,
    Shelf,
    Spawner,
    Vault,
    /// The number of its item. Only a mod's own code knows how to draw the block.
    Stranger(u16),
}

fn shape(name: &str) -> Option<Shape> {
    let copper = |name: &str| {
        let name = name.trim_start_matches("waxed_");
        ["exposed", "weathered", "oxidized"].into_iter().find(|age| name.starts_with(age))
    };
    Some(match name {
        "chest" => Shape::Chest("normal".into(), true),
        "trapped_chest" => Shape::Chest("trapped".into(), true),
        "ender_chest" => Shape::Chest("ender".into(), false),
        "shulker_box" => Shape::Shulker("entity/shulker/shulker".into()),
        "skeleton_skull" | "skeleton_wall_skull" => Shape::Head("skeleton_skull#main", "entity/skeleton/skeleton"),
        "wither_skeleton_skull" | "wither_skeleton_wall_skull" => {
            Shape::Head("wither_skeleton_skull#main", "entity/skeleton/wither_skeleton")
        }
        "zombie_head" | "zombie_wall_head" => Shape::Head("zombie_head#main", "entity/zombie/zombie"),
        // The picture is in the block's profile.
        "player_head" | "player_wall_head" => Shape::Head("player_head#main", ""),
        "creeper_head" | "creeper_wall_head" => Shape::Head("creeper_head#main", "entity/creeper/creeper"),
        "dragon_head" | "dragon_wall_head" => Shape::Head("dragon_skull#main", "entity/enderdragon/dragon"),
        "piglin_head" | "piglin_wall_head" => Shape::Head("piglin_head#main", "entity/piglin/piglin"),
        "bell" => Shape::Bell,
        "conduit" => Shape::Conduit,
        "enchanting_table" => Shape::Enchanting,
        "lectern" => Shape::Lectern,
        "decorated_pot" => Shape::Pot,
        "end_portal" => Shape::Portal,
        "end_gateway" => Shape::Gateway,
        "beacon" => Shape::Beacon,
        "suspicious_sand" | "suspicious_gravel" => Shape::Brushed,
        "campfire" | "soul_campfire" => Shape::Campfire,
        "spawner" | "trial_spawner" => Shape::Spawner,
        "vault" => Shape::Vault,
        _ if name.ends_with("copper_chest") => {
            Shape::Chest(copper(name).map_or("copper".into(), |age| format!("copper_{age}")), false)
        }
        _ if name.ends_with("copper_golem_statue") => {
            let age = copper(name).map_or(String::new(), |age| format!("_{age}"));
            Shape::Statue(format!("entity/copper_golem/copper_golem{age}"))
        }
        _ if name.ends_with("_shelf") => Shape::Shelf,
        _ if name.ends_with("_hanging_sign") => Shape::Sign { hanging: true },
        _ if name.ends_with("_sign") => Shape::Sign { hanging: false },
        _ => {
            if let Some(color) = name.strip_suffix("_shulker_box") {
                return Some(Shape::Shulker(format!("entity/shulker/shulker_{color}")));
            }
            if let Some(color) = name.strip_suffix("_bed").filter(|_| before(V26_2)) {
                return Some(Shape::Bed(color.to_owned()));
            }
            let color = name.strip_suffix("_wall_banner").or_else(|| name.strip_suffix("_banner"))?;
            Shape::Banner(DYES.iter().position(|d| *d == color)?)
        }
    })
}

#[derive(Debug)]
pub struct Thing {
    /// Place in [`Things::shapes`].
    block: u16,
    data: Nbt,
    /// Somebody looks into it.
    used: bool,
    /// How far it is open, one tick ago and now.
    open: [f32; 2],
    /// The way a book looks, one tick ago and now.
    turn: [f32; 2],
    /// Ticks since the bell was rung, and the side it was hit from.
    rung: (u32, u8),
    /// The mob in a spawner.
    mob: Option<Box<Entity>>,
    /// A beacon's beam: height above the block and colour of each part. A conduit has one part when it works.
    beam: Vec<(f32, [u8; 4])>,
}

/// Everything of this kind in the loaded chunks.
#[derive(Debug, Default)]
pub struct Things {
    /// By number of the block.
    shapes: Vec<Option<Shape>>,
    all: HashMap<[i32; 3], Thing>,
}

impl Things {
    pub fn new(table: &BlockTable, models: &Models, facts: &Facts) -> Self {
        let stranger = |name: &str| {
            table.find(name).filter(|s| name.contains(':') && models.quads(*s, 0).next().is_none())?;
            facts.id("item", name).map(|item| Shape::Stranger(item as u16))
        };
        let shapes = table.blocks.iter().map(|b| shape(&b.name).or_else(|| stranger(&b.name))).collect();
        Self { shapes, all: HashMap::new() }
    }

    pub fn clear(&mut self) {
        self.all.clear();
    }

    pub fn forget_chunk(&mut self, [x, z]: [i32; 2]) {
        self.all.retain(|pos, _| [pos[0] >> 4, pos[2] >> 4] != [x, z]);
    }

    /// There is another block now.
    pub fn changed(&mut self, pos: [i32; 3], block: u16) {
        let known = self.all.get(&pos).map(|t| t.block);
        if known == Some(block) {
            return;
        }
        if known.is_some() {
            self.all.remove(&pos);
        }
        if self.shapes[usize::from(block)].is_some() {
            let thing = Thing {
                block,
                data: Nbt::End,
                used: false,
                open: [0.0; 2],
                turn: [0.0; 2],
                rung: (1000, 0),
                mob: None,
                beam: Vec::new(),
            };
            self.all.insert(pos, thing);
        }
    }

    /// `block` is the one at this place.
    pub fn told(&mut self, pos: [i32; 3], block: u16, data: Nbt) {
        self.changed(pos, block);
        if let Some(thing) = self.all.get_mut(&pos) {
            thing.data = data;
            thing.mob = None;
        }
    }

    pub fn action(&mut self, pos: [i32; 3], action: u8, value: u8) {
        let Some(thing) = self.all.get_mut(&pos) else { return };
        match &self.shapes[usize::from(thing.block)] {
            Some(Shape::Bell) if action == 1 => thing.rung = (0, value),
            Some(Shape::Chest(..) | Shape::Shulker(_)) if action == 1 => thing.used = value > 0,
            Some(Shape::Pot) if action == 1 => thing.rung = (0, value),
            _ => {}
        }
    }

    pub fn data(&self, pos: [i32; 3]) -> Option<&Nbt> {
        self.all.get(&pos).map(|t| &t.data)
    }
}

impl Game {
    pub fn tick_things(&mut self) {
        let Self { things: Things { shapes, all }, map, look, facts, player, ticks, tags, .. } = self;
        let table = &look.table;
        let is_beacon_base = |state: u16| {
            let block = i32::from(table.state(state).block);
            tags.get("block").and_then(|t| t.get("beacon_base_blocks")).is_some_and(|t| t.contains(&block))
        };
        for (pos, thing) in all.iter_mut() {
            let Some(shape) = &shapes[usize::from(thing.block)] else { continue };
            let toward = |open: &mut [f32; 2], goal: bool| {
                *open = [open[1], (open[1] + if goal { 0.1 } else { -0.1 }).clamp(0.0, 1.0)];
            };
            let around = (*ticks + (pos[0] * 7 + pos[2] * 13) as u64).is_multiple_of(40);
            match shape {
                Shape::Chest(..) | Shape::Shulker(_) => toward(&mut thing.open, thing.used),
                Shape::Bell | Shape::Pot => thing.rung.0 = thing.rung.0.saturating_add(1),
                Shape::Enchanting => {
                    let to = player.body.position - (IVec3::from(*pos).as_dvec3() + DVec3::splat(0.5));
                    let near = to.length_squared() < 9.0;
                    toward(&mut thing.open, near);
                    let goal = if near { (-to.z).atan2(to.x) as f32 } else { thing.turn[1] + 0.02 };
                    let change = (goal - thing.turn[1] + PI).rem_euclid(TAU) - PI;
                    thing.turn[0] = thing.turn[1];
                    thing.turn[1] += change * 0.4;
                }
                Shape::Spawner if thing.mob.is_none() => {
                    let entity = thing.data.get("SpawnData").or_else(|| thing.data.get("spawn_data"));
                    let entity = entity.and_then(|d| d.get("entity")).and_then(|e| e.get("id")).and_then(Nbt::str);
                    let kind = entity.and_then(|name| facts.id("entity_type", name));
                    let at = (IVec3::from(*pos).as_dvec3() + DVec3::new(0.5, 0.0, 0.5)).to_array();
                    thing.mob =
                        kind.map(|kind| Box::new(Entity::new(facts, 0, [0; 16], kind as u16, at, [0.0; 3], [0.0; 2], 0.0, 0)));
                }
                Shape::Beacon if around => {
                    let base = (0..9)
                        .all(|i| map.block([pos[0] + i % 3 - 1, pos[1] - 1, pos[2] + i / 3 - 1]).is_some_and(is_beacon_base));
                    thing.beam.clear();
                    let top = (map.min_section + map.section_count as i32) * 16;
                    let mut color = [255; 4];
                    let mut open = true;
                    for y in pos[1] + 1..if base { top } else { 0 } {
                        let state = map.block([pos[0], y, pos[2]]).unwrap_or(0);
                        let name = &table.block(state).name;
                        let glass = name.strip_suffix("_stained_glass").or(name.strip_suffix("_stained_glass_pane"));
                        if let Some(glass) = glass.and_then(|g| DYES.iter().position(|d| *d == g)) {
                            let new = dye(glass);
                            let mixed = std::array::from_fn(|i| ((u16::from(color[i]) + u16::from(new[i])) / 2) as u8);
                            color = if thing.beam.is_empty() { new } else { mixed };
                            thing.beam.push(((y - pos[1]) as f32, color));
                        }
                        open &= table.state(state).dampening < 15 || name == "bedrock";
                    }
                    if !base || !open {
                        thing.beam.clear();
                    } else {
                        if thing.beam.first().is_none_or(|b| b.0 > 1.0) {
                            thing.beam.insert(0, (1.0, [255; 4]));
                        }
                        // Far beyond the sky.
                        thing.beam.push((1024.0, color));
                    }
                }
                Shape::Conduit if around => {
                    let at = |x: i32, y: i32, z: i32| map.block([pos[0] + x, pos[1] + y, pos[2] + z]).unwrap_or(0);
                    let cells = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).flat_map(move |y| (-r..=r).map(move |z| (x, y, z))));
                    let wet = cells(1).all(|(x, y, z)| {
                        let state = table.state(at(x, y, z));
                        state.fluid == frost_world::Fluid::Water
                    });
                    // Three rings, one around each axis.
                    let ring = cells(2).filter(|&(x, y, z)| {
                        let sides = [x.abs(), y.abs(), z.abs()];
                        sides.contains(&2) && sides.contains(&0)
                    });
                    let frame = ring.filter(|&(x, y, z)| {
                        let name = table.block(at(x, y, z)).name.as_str();
                        matches!(name, "prismarine" | "prismarine_bricks" | "dark_prismarine" | "sea_lantern")
                    });
                    let works = wet && frame.count() >= 16;
                    thing.beam = if works { vec![(0.0, [255; 4])] } else { Vec::new() };
                }
                _ => {}
            }
        }
    }
}

/// Degrees from south, clockwise from above.
fn degrees(facing: &str) -> f32 {
    match facing {
        "west" => 90.0,
        "north" => 180.0,
        "east" => 270.0,
        _ => 0.0,
    }
}

fn between([from, to]: [f32; 2], partial: f32) -> f32 {
    from + (to - from) * partial
}

fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// An item that a block entity's data describes.
fn stored(facts: &Facts, data: &Nbt) -> Option<Item> {
    // shortcut: without its components, so enchanted or dyed things on shelves look plain.
    let id = facts.id("item", data.get("id")?.str()?)? as u16;
    Some(Item { id, count: 1, ..Item::default() })
}

pub fn sign_color(name: &str) -> [u8; 4] {
    rgb(match name {
        "white" => 0xffffff,
        "orange" => 0xff681f,
        "magenta" => 0xff00ff,
        "light_blue" => 0x9ac0cd,
        "yellow" => 0xffff00,
        "lime" => 0xbfff00,
        "pink" => 0xff69b4,
        "gray" => 0x808080,
        "light_gray" => 0xd3d3d3,
        "cyan" => 0x00ffff,
        "purple" => 0xa020f0,
        "blue" => 0x0000ff,
        "brown" => 0x8b4513,
        "green" => 0x00ff00,
        "red" => 0xff0000,
        _ => 0,
    })
}

impl Stage<'_> {
    pub fn things(&mut self) {
        let game = self.game;
        let look = Vec3::from_array({
            let [yaw, pitch] = self.turn.map(f32::to_radians);
            [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()]
        });
        for (pos, thing) in &game.things.all {
            let Some(shape) = &game.things.shapes[usize::from(thing.block)] else { continue };
            let at = (IVec3::from(*pos).as_dvec3() - self.eyes).as_vec3();
            let middle = at + Vec3::splat(0.5);
            // shortcut: as far as 64 blocks, like Minecraft's, whatever the view distance is. Beams are seen from afar.
            let far = middle.length_squared() > 64.0 * 64.0 || middle.dot(look) < -2.0;
            let own = matches!(shape, Shape::Stranger(_)) && game.shapes.contains_key(&Drawn::Block(*pos));
            if far && *shape != Shape::Beacon || own {
                continue;
            }
            self.thing(*pos, thing, shape, at);
        }
        for which in game.shapes.keys() {
            let Drawn::Block(pos) = *which else { continue };
            let at = IVec3::from(pos).as_dvec3();
            let place = Mat4::from_translation((at - self.eyes).as_vec3());
            self.drawn_by_mod(*which, place, Paint::new(self.light(at)));
        }
    }

    fn part(&mut self, model: &str, texture: &str, place: Mat4, paint: Paint, pose: impl FnMut(&str, &mut [f32; 9])) {
        let mut pose = pose;
        if let (Some(skeleton), Some(picture)) = (self.art.skeleton(model), self.art.texture(self.atlas, texture)) {
            let places = skeleton.places(place, |bone, p| pose(&bone.name, p));
            skeleton.draw(&places, picture, paint, &mut self.scene.solid);
        }
    }

    /// The wood of a sign, which newer versions have as a model like others. `place` has its top below.
    fn old_board(&mut self, name: &str, attached: bool, place: Mat4, paint: Paint) {
        let ends = ["_wall_hanging_sign", "_hanging_sign", "_wall_sign", "_sign"];
        let Some((end, wood)) = ends.iter().find_map(|end| Some((*end, name.strip_suffix(end)?))) else { return };
        let small = Mat4::from_scale(Vec3::splat(2.0 / 3.0));
        let hangs = shift(0.0, -0.625, 0.0);
        let (model, folder, own) = match end {
            "_wall_hanging_sign" => (format!("hanging_sign/{wood}/wall"), "signs/hanging", hangs),
            "_hanging_sign" if attached => (format!("hanging_sign/{wood}/ceiling_middle"), "signs/hanging", hangs),
            "_hanging_sign" => (format!("hanging_sign/{wood}/ceiling"), "signs/hanging", hangs),
            "_wall_sign" => (format!("sign/wall/{wood}"), "signs", shift(0.0, -0.1875, 0.4375) * small),
            _ => (format!("sign/standing/{wood}"), "signs", shift(0.0, -0.5, 0.0) * small),
        };
        self.part(&format!("{model}#main"), &format!("entity/{folder}/{wood}"), place * own, paint, |_, _| {});
    }

    fn stored_item(&mut self, item: &Item, place: Mat4, paint: Paint) {
        let how = Situation::default();
        self.art.item(self.atlas, &self.game.facts, item, View::Fixed, how, place, paint, &mut self.scene.solid);
    }

    fn thing(&mut self, pos: [i32; 3], thing: &Thing, shape: &Shape, at: Vec3) {
        let (game, partial) = (self.game, self.partial);
        let table = &game.look.table;
        let state = game.map.block(pos).unwrap_or(0);
        let property = |name: &str| table.property(state, name).unwrap_or_default();
        let paint = Paint::new(game.map.light(pos));
        let corner = Mat4::from_translation(at);
        let facing = property("facing");
        let yaw = match property("rotation").parse::<f32>() {
            Ok(rotation) => rotation * 22.5,
            Err(_) => degrees(facing),
        };
        // Around the middle of the block, so that the south becomes the front.
        let turned = corner * shift(0.5, 0.0, 0.5) * Mat4::from_rotation_y(-yaw.to_radians());
        // The models of mobs stand on their head.
        let flip = Mat4::from_rotation_x(PI);
        let time = game.ticks as f32 % 24000.0 + partial;
        match shape {
            Shape::Chest(name, dressed) => {
                let (model, side) = match property("type") {
                    "left" => ("double_chest_left#main", "_left"),
                    "right" => ("double_chest_right#main", "_right"),
                    _ => ("chest#main", ""),
                };
                let festive = *dressed && ["12-24", "12-25", "12-26"].contains(&game.today.as_str());
                let texture = format!("entity/chest/{}{side}", if festive { "christmas" } else { name });
                let shut = 1.0 - between(thing.open, partial);
                let angle = (1.0 - shut * shut * shut) * FRAC_PI_2;
                self.part(model, &texture, turned * shift(-0.5, 0.0, -0.5), paint, |bone, p| {
                    if bone != "bottom" && !bone.is_empty() {
                        p[3] = -angle;
                    }
                });
            }
            Shape::Shulker(texture) => {
                let turn = match facing {
                    "down" => Mat4::from_rotation_x(PI),
                    "north" => Mat4::from_rotation_x(-FRAC_PI_2),
                    "south" => Mat4::from_rotation_x(FRAC_PI_2),
                    "west" => Mat4::from_rotation_z(FRAC_PI_2),
                    "east" => Mat4::from_rotation_z(-FRAC_PI_2),
                    _ => Mat4::IDENTITY,
                };
                // A little smaller than the block, so that it does not flicker with its neighbours.
                let size = Mat4::from_scale(Vec3::splat(0.9995));
                let place = corner * shift(0.5, 0.5, 0.5) * turn * size * shift(0.0, 1.0, 0.0) * flip;
                let open = between(thing.open, partial);
                self.part("shulker_box#main", texture, place, paint, |bone, p| {
                    if bone == "lid" {
                        p[1] -= open * 8.0;
                        p[4] = open * 1.5 * PI;
                    }
                });
            }
            Shape::Sign { hanging } => {
                // Height and distance of the text from the middle of the block, size of a letter's pixel, height of a line.
                let wall = table.block(state).name.contains("_wall_");
                let (height, away, size, line) = match (hanging, wall) {
                    (true, _) => (5.0 / 16.0, 1.0 / 16.0 + 0.003, 0.9 / 64.0, 9.0),
                    (_, true) => (8.333 / 16.0, -6.333 / 16.0 + 0.003, 1.0 / 96.0, 10.0),
                    _ => (13.333 / 16.0, 0.667 / 16.0 + 0.003, 1.0 / 96.0, 10.0),
                };
                if before(V26_2) {
                    self.old_board(&table.block(state).name, property("attached") == "true", turned * flip, paint);
                }
                for (side, turn) in [("front_text", 0.0), ("back_text", PI)] {
                    // The back of a sign on a wall cannot be seen.
                    if turn != 0.0 && wall && !hanging {
                        continue;
                    }
                    let Some(text) = thing.data.get(side) else { continue };
                    let place = turned * Mat4::from_rotation_y(turn) * shift(0.0, height, away);
                    self.sign(text, place * Mat4::from_scale(Vec3::new(size, -size, size)), line, paint);
                }
            }
            Shape::Head(model, texture) => {
                let place = if facing.is_empty() {
                    // Placed heads look to where the player came from.
                    turned * Mat4::from_rotation_y(PI) * flip
                } else {
                    turned * shift(0.0, 0.25, -0.25) * flip
                };
                if texture.is_empty() {
                    let skin = self.art.skins.of_profile(thing.data.get("profile").unwrap_or(&Nbt::End));
                    self.part(model, &skin.texture, place, paint, |_, _| {});
                } else {
                    self.part(model, texture, place, paint, |_, _| {});
                }
            }
            Shape::Banner(color) => {
                let wall = !facing.is_empty();
                let place = turned * flip * Mat4::from_scale(Vec3::splat(2.0 / 3.0));
                let (pole, flag) = if wall {
                    ("wall_banner#main", "wall_banner#flag")
                } else {
                    ("standing_banner#main", "standing_banner#flag")
                };
                self.part(pole, "entity/banner/banner_base", place, paint, |_, _| {});
                let phase = (pos[0] * 7 + pos[1] * 9 + pos[2] * 13) as f32 / 100.0 + time / 100.0;
                let wave = (0.01 * (phase * TAU).cos() - 0.0125) * PI;
                let sway = |bone: &str, p: &mut [f32; 9]| {
                    if bone == "flag" {
                        p[3] = wave;
                    }
                };
                let ground = paint.tinted(multiply(paint.color, dye(*color)));
                self.part(flag, "entity/banner/base", place, ground, sway);
                for layer in thing.data.get("patterns").map_or(&[][..], Nbt::list) {
                    let color = layer.get("color").and_then(Nbt::str).and_then(|c| DYES.iter().position(|d| *d == c));
                    let pattern = layer.get("pattern").and_then(Nbt::str);
                    let known = pattern.and_then(|p| game.registry("banner_pattern").iter().find(|(id, _)| id == p));
                    let Some(asset) = known.and_then(|(_, p)| p.get("asset_id")).and_then(Nbt::str) else { continue };
                    let paint = paint.tinted(multiply(paint.color, dye(color.unwrap_or(0))));
                    self.part(flag, &format!("entity/banner/{}", local(asset)), place, paint, sway);
                }
            }
            Shape::Bed(color) => {
                let model = if property("part") == "head" { "bed_head#main" } else { "bed_foot#main" };
                // The model stands on its end.
                let lying = shift(-0.5, 0.5625, -0.5) * Mat4::from_rotation_x(FRAC_PI_2);
                let place = turned * Mat4::from_rotation_y(PI) * lying;
                self.part(model, &format!("entity/bed/{color}"), place, paint, |_, _| {});
            }
            Shape::Bell => {
                let t = thing.rung.0 as f32 + partial;
                let swing = if t < 50.0 { (t / PI).sin() / (4.0 + t / 3.0) } else { 0.0 };
                self.part("bell#main", "entity/bell/bell_body", corner, paint, |bone, p| {
                    if bone == "bell_body" {
                        match thing.rung.1 {
                            2 => p[3] = -swing,
                            3 => p[3] = swing,
                            4 => p[5] = swing,
                            5 => p[5] = -swing,
                            _ => {}
                        }
                    }
                });
            }
            Shape::Conduit => {
                let middle = corner * shift(0.5, 0.5, 0.5);
                if thing.beam.is_empty() {
                    return self.part("conduit#shell", "entity/conduit/base", middle, paint, |_, _| {});
                }
                let bob = ((time * 0.1).sin() / 2.0 + 0.5).powi(2) * 0.2 + 0.1;
                let axis = Vec3::new(0.5, 1.0, 0.5).normalize();
                let place = middle * shift(0.0, bob, 0.0);
                let cage = place * Mat4::from_axis_angle(axis, time * 0.0375);
                self.part("conduit#cage", "entity/conduit/cage", cage, paint, |_, _| {});
                let eye = place * self.facing() * Mat4::from_scale(Vec3::splat(4.0 / 3.0));
                self.part("conduit#eye", "entity/conduit/open_eye", eye, paint, |_, _| {});
                if let (Some(wind), Some(all)) =
                    (self.art.skeleton("conduit#wind"), self.art.texture(self.atlas, "entity/conduit/wind"))
                {
                    let step = (game.ticks % 22) as f32;
                    let picture = all.part(0.0, step * 32.0, all.width, 32.0);
                    for (turn, size) in [(0.0, 1.0), (PI, 0.875)] {
                        let place = middle * Mat4::from_rotation_x(turn) * Mat4::from_scale(Vec3::splat(size));
                        wind.draw(&wind.places(place, |_, _| {}), picture, paint, &mut self.scene.translucent);
                    }
                }
            }
            Shape::Enchanting => {
                let turn = thing.turn[0] + (thing.turn[1] - thing.turn[0]) * partial;
                let place = corner
                    * shift(0.5, 0.85 + (time * 0.1).sin() * 0.01, 0.5)
                    * Mat4::from_rotation_y(turn)
                    * Mat4::from_rotation_z(80_f32.to_radians());
                let open = between(thing.open, partial);
                let flip = |shift: f32| ((time * 0.02 + shift).sin() * 1.6 + 0.5).clamp(0.0, 1.0) * open;
                self.book(place, open * ((time * 0.02).sin() * 0.1 + 1.25), [flip(0.0), flip(1.5)], paint);
            }
            Shape::Lectern => {
                if property("has_book") == "true" {
                    let place = turned
                        * shift(0.0, 1.0625, 0.0)
                        * Mat4::from_rotation_y(-FRAC_PI_2)
                        * Mat4::from_rotation_z(67.5_f32.to_radians())
                        * shift(0.0, -0.125, 0.0);
                    self.book(place, 1.2, [0.1, 0.9], paint);
                }
            }
            Shape::Pot => {
                let t = thing.rung.0 as f32 + partial;
                // A pot that takes an item nods, one that does not shakes its head.
                let tilt = match thing.rung.1 {
                    1 if t < 7.0 => Mat4::from_rotation_x((t / 7.0 * TAU).sin() * 0.03 * (1.0 - t / 7.0)),
                    0 if t < 10.0 => Mat4::from_rotation_y((t / 10.0 * TAU * 1.5).sin() * 0.12 * (1.0 - t / 10.0)),
                    _ => Mat4::IDENTITY,
                };
                let place = turned * Mat4::from_rotation_y(PI) * tilt * shift(-0.5, 0.0, -0.5);
                self.part("decorated_pot_base#main", "entity/decorated_pot/decorated_pot_base", place, paint, |_, _| {});
                let sherds = thing.data.get("sherds").map_or(&[][..], Nbt::list);
                for (i, side) in ["back", "left", "right", "front"].into_iter().enumerate() {
                    let sherd = sherds.get(i).and_then(Nbt::str).map(local);
                    let texture = match sherd.and_then(|s| s.strip_suffix("_pottery_sherd")) {
                        Some(name) => format!("entity/decorated_pot/{name}_pottery_pattern"),
                        None => "entity/decorated_pot/decorated_pot_side".to_owned(),
                    };
                    let skeleton = self.art.skeleton("decorated_pot_sides#main");
                    if let (Some(skeleton), Some(picture)) = (skeleton, self.art.texture(self.atlas, &texture))
                        && let Some(bone) = skeleton.find(side)
                    {
                        let places = skeleton.places(place, |_, _| {});
                        skeleton.bones[bone].draw(places[bone], picture, paint, &mut self.scene.solid);
                    }
                }
            }
            Shape::Statue(texture) => {
                let model = match property("copper_golem_pose") {
                    "running" => "copper_golem_running#main",
                    "sitting" => "copper_golem_sitting#main",
                    "star" => "copper_golem_star#main",
                    _ => "copper_golem#main",
                };
                self.part(model, texture, turned * shift(0.0, 1.5, 0.0) * flip, paint, |_, _| {});
            }
            Shape::Portal => {
                self.stars(corner * shift(0.0, 0.75, 1.0) * Mat4::from_rotation_x(-FRAC_PI_2));
                self.stars(corner * shift(0.0, 0.375, 0.0) * Mat4::from_rotation_x(FRAC_PI_2));
            }
            Shape::Gateway => {
                let middle = corner * shift(0.5, 0.5, 0.5);
                let around = [0.0, FRAC_PI_2, PI, -FRAC_PI_2].map(Mat4::from_rotation_y);
                let ends = [FRAC_PI_2, -FRAC_PI_2].map(Mat4::from_rotation_x);
                for turn in around.into_iter().chain(ends) {
                    self.stars(middle * turn * shift(-0.5, -0.5, 0.5));
                }
            }
            Shape::Beacon => self.beam(thing, at, time),
            Shape::Brushed => {
                let dusted = property("dusted").parse().unwrap_or(0.0);
                let item = thing.data.get("item").and_then(|i| stored(&game.facts, i));
                let side = thing.data.get("hit_direction").and_then(Nbt::int);
                if let (Some(item), Some(side), true) = (item, side, dusted > 0.0) {
                    let out = [Vec3::NEG_Y, Vec3::Y, Vec3::NEG_Z, Vec3::Z, Vec3::NEG_X, Vec3::X][(side as usize).min(5)];
                    let light = game.map.light((IVec3::from(pos) + out.as_ivec3()).to_array());
                    let turn = if out.x != 0.0 { FRAC_PI_2 } else { 0.0 };
                    let place = corner
                        * Mat4::from_translation(Vec3::splat(0.5) + out * (0.25 + dusted * 0.1))
                        * Mat4::from_rotation_y(turn + 0.19)
                        * Mat4::from_scale(Vec3::splat(0.5));
                    self.stored_item(&item, place, Paint::new(light));
                }
            }
            Shape::Campfire => {
                for entry in thing.data.get("Items").map_or(&[][..], Nbt::list) {
                    let slot = entry.get("Slot").and_then(Nbt::int).unwrap_or(0) as f32;
                    let Some(item) = stored(&game.facts, entry) else { continue };
                    let place = turned
                        * shift(0.0, 0.449, 0.0)
                        * Mat4::from_rotation_y(-slot * FRAC_PI_2)
                        * Mat4::from_rotation_x(FRAC_PI_2)
                        * shift(-0.3125, -0.3125, 0.0)
                        * Mat4::from_scale(Vec3::splat(0.375));
                    self.stored_item(&item, place, paint);
                }
            }
            Shape::Shelf => {
                for entry in thing.data.get("Items").map_or(&[][..], Nbt::list) {
                    let slot = entry.get("Slot").and_then(Nbt::int).unwrap_or(0) as f32;
                    let Some(item) = stored(&game.facts, entry) else { continue };
                    let place = turned
                        * shift((slot - 1.0) * 0.3125, 0.5, -0.25)
                        * Mat4::from_rotation_y(PI)
                        * Mat4::from_scale(Vec3::splat(0.25));
                    self.stored_item(&item, place, paint);
                }
            }
            Shape::Stranger(id) => {
                let item = Item { id: *id, count: 1, ..Item::default() };
                self.stored_item(&item, turned * shift(0.0, 0.5, 0.0) * Mat4::from_scale(Vec3::splat(2.0)), paint);
            }
            Shape::Spawner => {
                if let Some(mob) = &thing.mob {
                    let largest = mob.size[0].max(mob.size[1]).max(1.0) as f32;
                    let place = corner
                        * shift(0.5, 0.4, 0.5)
                        * Mat4::from_rotation_y((time * 6.0).to_radians())
                        * shift(0.0, -0.2, 0.0)
                        * Mat4::from_rotation_x((-30_f32).to_radians())
                        * Mat4::from_scale(Vec3::splat(0.53125 / largest))
                        * Mat4::from_translation(-(mob.position - self.eyes).as_vec3());
                    let starts = [self.scene.solid.0.len(), self.scene.translucent.0.len()];
                    self.figure(mob);
                    for (batch, start) in [&mut self.scene.solid, &mut self.scene.translucent].into_iter().zip(starts) {
                        batch.0[start..].iter_mut().for_each(|p| p.position = place.transform_point3(p.position));
                    }
                }
            }
            Shape::Vault => {
                let item = thing.data.get("shared_data").and_then(|d| d.get("display_item"));
                if let Some(item) = item.and_then(|i| stored(&game.facts, i)) {
                    let place = corner
                        * shift(0.5, 0.4, 0.5)
                        * Mat4::from_rotation_y((time * 6.0).to_radians())
                        * Mat4::from_scale(Vec3::splat(0.5));
                    self.stored_item(&item, place, paint);
                }
            }
        }
    }

    /// `open` is the angle between a lid and the middle. Pages are at 0 to 1 between the lids.
    fn book(&mut self, place: Mat4, open: f32, pages: [f32; 2], paint: Paint) {
        self.part("book#main", "entity/enchantment/enchanting_table_book", place, paint, |bone, p| {
            let angle = match bone {
                "left_lid" => PI + open,
                "right_lid" => -open,
                "left_pages" => open,
                "right_pages" => -open,
                "flip_page1" => open * (1.0 - 2.0 * pages[0]),
                "flip_page2" => open * (1.0 - 2.0 * pages[1]),
                _ => return,
            };
            p[4] = angle;
            if bone.contains("page") {
                // The pages lie on the lids and rise with them from the back of the book.
                p[0] = open.sin();
            }
        });
    }

    /// `place` puts the text's middle at the origin, with y down and one unit for a pixel.
    fn sign(&mut self, text: &Nbt, place: Mat4, line: f32, paint: Paint) {
        let words = &self.game.words;
        let own = sign_color(text.get("color").and_then(Nbt::str).unwrap_or("black"));
        let glows = text.get("has_glowing_text").and_then(Nbt::int).is_some_and(|g| g != 0);
        let dark = own.map(|c| (f32::from(c) * 0.4) as u8);
        let dark = [dark[0], dark[1], dark[2], 255];
        // Black text that glows is light on a dark edge.
        let edge = if own[..3] == [0; 3] { rgb(0xf0ebcc) } else { dark };
        let place_near = place.transform_point3(Vec3::ZERO).length_squared() < 256.0;
        let messages = text.get("messages").map_or(&[][..], Nbt::list);
        for (i, message) in messages.iter().take(4).enumerate() {
            let spans = words.spans(message);
            if spans.iter().all(|s| s.text.is_empty()) {
                continue;
            }
            let (left, top) = (-words.width(&spans) / 2.0, (i as f32 - 2.0) * line + (line - 8.0) / 2.0);
            let Self { art, atlas, scene, .. } = self;
            let mut show = |by: [f32; 2], near: f32, color: [u8; 4], fixed: bool| {
                words.draw(&spans, color, self.game.ticks, |corners, picture, painted| {
                    let sheet = match picture {
                        Some((sheet, part)) => art.letters(atlas, sheet).map(|s| s.part(part[0], part[1], part[2], part[3])),
                        None => Some(Atlas::WHITE),
                    };
                    let Some(sheet) = sheet else { return };
                    let uv = sheet.corners();
                    scene.solid.quad(std::array::from_fn(|i| Point {
                        position: place.transform_point3(Vec3::new(
                            corners[i][0] + left + by[0],
                            corners[i][1] + top + by[1],
                            near,
                        )),
                        uv: uv[i],
                        color: if fixed { color } else { painted },
                        light: paint.light,
                        flags: if glows { BRIGHT } else { 0 },
                        ..Point::default()
                    }));
                });
            };
            if glows && place_near {
                for by in (0..9).filter(|i| *i != 4).map(|i| [(i % 3 - 1) as f32, (i / 3 - 1) as f32]) {
                    show(by, 0.0, edge, true);
                }
            }
            show([0.0; 2], 0.1, if glows { own } else { dark }, false);
        }
    }

    /// The inside of an end portal: a square of one block with its lower left corner at the origin, seen from +z.
    fn stars(&mut self, place: Mat4) {
        let Some(sheet) = self.art.texture(self.atlas, "entity/end_portal/end_portal") else { return };
        let ends = [Vec3::Y, Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0)].map(|e| place.transform_point3(e));
        self.scene.solid.quad(ends.map(|position| Point {
            position,
            uv: [sheet.x, sheet.y],
            color: [255; 4],
            light: ((sheet.width * sheet.zoom) as u16).to_le_bytes(),
            flags: BRIGHT | PORTAL,
            ..Point::default()
        }));
    }

    fn beam(&mut self, thing: &Thing, at: Vec3, time: f32) {
        let Some(texture) = self.art.texture(self.atlas, "entity/beacon/beacon_beam") else { return };
        let axis = at + Vec3::new(0.5, 0.0, 0.5);
        // The picture climbs, so the cuts between its copies do too.
        let rise = (time * 0.2).rem_euclid(1.0);
        for pair in thing.beam.windows(2) {
            let (from, color, to) = (pair[0].0, pair[0].1, pair[1].0);
            let mut y = from;
            while y < to {
                // Long pieces far above, where nobody can tell.
                let step = if y < 64.0 { 1.0 } else { 32.0 };
                let next = (((y - rise) / step + 1.0).floor() * step + rise).min(to).max(y + 0.001);
                let cut = |y: f32| (1.0 - (y - rise).rem_euclid(1.0)) * 16.0;
                let (bottom, top) = if step == 1.0 { (cut(y), 16.0 - (next - y) * 16.0) } else { (16.0, 0.0) };
                let top = if step == 1.0 { (bottom - (next - y) * 16.0).max(0.0) } else { top };
                let picture = texture.part(0.0, top, 16.0, (bottom - top).max(0.01));
                for (radius, turn, alpha, solid) in [(0.2, time * 0.04, 255, true), (0.25, 0.0, 32, false)] {
                    for side in 0..4 {
                        let end = |k: i32| {
                            let angle = turn + k as f32 * FRAC_PI_2;
                            Vec3::new(angle.cos(), 0.0, angle.sin()) * radius * std::f32::consts::SQRT_2
                        };
                        let (a, b) = (axis + end(side + 1), axis + end(side));
                        let up = |v: Vec3, y: f32| v + Vec3::Y * y;
                        let places = [up(a, next), up(a, y), up(b, y), up(b, next)];
                        let uv = picture.corners();
                        let batch = if solid { &mut self.scene.solid } else { &mut self.scene.translucent };
                        batch.quad(std::array::from_fn(|i| Point {
                            position: places[i],
                            uv: uv[i],
                            color: [color[0], color[1], color[2], alpha],
                            flags: BRIGHT | frost_render::NO_FOG,
                            ..Point::default()
                        }));
                    }
                }
                y = next;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_what_is_drawn() {
        assert_eq!(shape("waxed_oxidized_copper_chest"), Some(Shape::Chest("copper_oxidized".into(), false)));
        assert_eq!(shape("light_blue_wall_banner"), Some(Shape::Banner(3)));
        assert_eq!(shape("red_shulker_box"), Some(Shape::Shulker("entity/shulker/shulker_red".into())));
        assert_eq!(shape("oak_wall_hanging_sign"), Some(Shape::Sign { hanging: true }));
        assert_eq!(shape("piston_head"), None);
        assert_eq!(shape("stone"), None);
    }
}
