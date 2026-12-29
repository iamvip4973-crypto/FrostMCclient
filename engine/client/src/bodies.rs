//! How mobs look: models, textures, clothes and movement of the limbs.

use std::f32::consts::{FRAC_PI_2, PI};
use std::rc::Rc;

use frost_assets::View;
use frost_net::{Item, Nbt};
use frost_render::{Atlas, Point, Rect, Scene};
use glam::{DVec3, Mat4, Vec3};

use crate::art::{Animation, Art, DYES, Paint, Situation, dye, has_glint, multiply, rgb, spot};
use crate::entities::{Entity, between};
use crate::facts::{Facts, local};
use crate::game::Game;
use crate::guest::Drawn;
use crate::poses::Move;
use crate::skins::Skin;
use crate::text::{Span, Words};

/// One model with its texture. A mob wears several above each other.
struct Layer {
    model: String,
    texture: String,
    color: [u8; 4],
    bright: bool,
    translucent: bool,
}

fn layer(model: impl Into<String>, texture: impl Into<String>) -> Layer {
    Layer { model: model.into(), texture: texture.into(), color: [255; 4], bright: false, translucent: false }
}

/// Where the limbs are at one moment. Angles in radians.
struct Motion<'a> {
    e: &'a Entity,
    partial: f32,
    kind: &'a str,
    walk: f32,
    stride: f32,
    age: f32,
    head: f32,
    pitch: f32,
    /// 0 to 1 and whether it is the left arm.
    swing: Option<(f32, bool)>,
    sneaks: bool,
    sits: bool,
    swims: bool,
    /// With the wings of an elytra open, 0 to 1.
    glides: f32,
    rowed: [f32; 2],
    /// Reaches forward, as zombies do.
    reaches: bool,
    holds: [bool; 2],
    /// Aims a bow or crossbow.
    aims: bool,
    /// The arm that lifts something to throw it, look through it or blow it, and how far.
    lifts: Option<(bool, f32)>,
    blocks: Option<bool>,
    on_ground: bool,
    /// Since a hit or jump, 0 to 1.
    event: f32,
    openness: f32,
    baby: bool,
    /// Something on the chest, under the cape.
    wears: bool,
    stand: Option<[[f32; 3]; 6]>,
    moves: Vec<(Rc<Animation>, Move)>,
}

const BIPEDS: [&str; 27] = [
    "player",
    "mannequin",
    "zombie",
    "husk",
    "drowned",
    "frostbite",
    "zombie_villager",
    "skeleton",
    "stray",
    "bogged",
    "parched",
    "wither_skeleton",
    "piglin",
    "piglin_brute",
    "zombified_piglin",
    "giant",
    "enderman",
    "armor_stand",
    "villager",
    "wandering_trader",
    "witch",
    "pillager",
    "vindicator",
    "evoker",
    "illusioner",
    "iron_golem",
    "creaking",
];

/// How far somebody has turned into the wind after opening the wings.
fn glides(e: &Entity, partial: f32) -> f32 {
    if e.glides == 0 { 0.0 } else { ((e.glides as f32 + partial) / 10.0).min(1.0).powi(2) }
}

/// Swimming, or crawling through a gap.
fn swims(e: &Entity) -> bool {
    e.flag(4) || e.number(6) == 3
}

impl Motion<'_> {
    /// Moves one bone from its place of rest.
    fn pose(&self, bone: &str, p: &mut [f32; 9]) {
        for (animation, m) in &self.moves {
            animation.pose(bone, m.seconds, m.repeats, m.weight, p);
        }
        if crate::poses::is_animated(self.e) {
            if bone == "head" && self.kind != "frog" {
                p[4] += self.head;
                p[3] += self.pitch;
            }
            return;
        }
        const X: usize = 3;
        const Y: usize = 4;
        const Z: usize = 5;
        let left = bone.starts_with("left");
        let side = if left { -1.0 } else { 1.0 };
        let step = (self.walk * 0.6662).cos() * 1.4 * self.stride * (1.0 - 0.95 * self.glides);
        if let Some(stand) = &self.stand {
            let which = ["head", "body", "left_arm", "right_arm", "left_leg", "right_leg"].iter().position(|b| *b == bone);
            if let Some(which) = which {
                (p[X], p[Y], p[Z]) = (stand[which][0].to_radians(), stand[which][1].to_radians(), stand[which][2].to_radians());
            }
            return;
        }
        let biped = BIPEDS.contains(&self.kind);
        match bone {
            // shortcut: capes lean by the speed of the legs, without swinging after turns and falls.
            "cape" => {
                p[2] += if self.wears { 1.0 } else { 0.0 };
                p[X] -= 0.1 + self.stride.min(1.0) * 0.9 + if self.sneaks { 0.4 } else { 0.0 };
            }
            "head" | "head_parts" | "center_head"
                if !matches!(self.kind, "guardian" | "elder_guardian" | "cod" | "salmon" | "dolphin") =>
            {
                let nested =
                    matches!(self.kind, "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse") && bone == "head";
                if !nested {
                    p[Y] += self.head;
                    // Lying in the air one looks ahead.
                    let lies = if self.swims { 1.0 } else { self.glides };
                    p[X] += self.pitch * (1.0 - lies) - PI / 4.0 * lies;
                }
                if self.sneaks && biped {
                    p[1] += 4.2;
                }
            }
            "body" if biped && self.sneaks => {
                p[X] += 0.5;
                p[1] += 3.2;
            }
            "body" if matches!(self.kind, "squid" | "glow_squid") => {}
            "body" if self.kind == "chicken" || self.kind == "parrot" => {}
            "left_leg" | "right_leg" if biped || !bone.contains("front") => {
                if self.sits {
                    (p[X], p[Y], p[Z]) = (-1.4137, side * PI / 10.0, side * 0.0785);
                } else if self.swims && biped {
                    p[X] += side * (self.walk * 0.5).cos() * 0.35;
                } else if self.kind == "iron_golem" {
                    p[X] = -side * 1.5 * triangle(self.walk, 13.0) * self.stride;
                } else {
                    p[X] += side * step * if self.kind == "enderman" { 0.5 } else { 1.0 };
                }
                if self.sneaks {
                    p[2] += 4.0;
                    p[1] += 0.2;
                }
            }
            "left_arm" | "right_arm" if biped => self.arm(left, side, step, p),
            "arms" => {}
            _ if self.spider() && bone.ends_with("leg") => {
                let front = bone.contains("front") as u8 as f32;
                let middle = bone.contains("middle") as u8 as f32;
                let phase = (front * 2.0 + middle) * FRAC_PI_2;
                p[Y] += -side * (self.walk * 1.3324 + phase).cos() * 0.4 * self.stride;
                p[Z] += side * ((self.walk * 0.6662 + phase).sin() * 0.4).abs() * self.stride;
            }
            "left_front_leg" | "right_front_leg" | "left_hind_leg" | "right_hind_leg" | "left_mid_leg" | "right_mid_leg" => {
                let hind = bone.contains("hind");
                let diagonal = if hind == left { -1.0 } else { 1.0 };
                p[X] += diagonal * step;
            }
            "left_wing" | "right_wing" => self.wing(side, p),
            "left_wing_base" | "right_wing_base" | "left_wing_tip" | "right_wing_tip" if self.kind == "phantom" => {
                p[Z] = -side * (self.age * 0.13).cos() * 0.28;
            }
            "tail_fin" | "back_fin" | "tail" if self.fish() => {
                p[Y] += -(self.age * 0.6).sin() * if self.swims || !self.on_ground { 0.45 } else { 0.7 };
            }
            "tail" if self.kind == "tadpole" => p[Y] = (self.age * 0.3).sin() * 0.25,
            "tail" | "tail1" if self.stride > 0.05 => p[Y] += (self.walk * 0.6662).cos() * 0.3 * self.stride,
            "lid" if self.kind == "shulker" => {
                p[1] -= self.openness * 8.0;
                p[Y] = self.openness * PI * 0.5;
            }
            "left_paddle" | "right_paddle" => {
                let time = self.rowed[usize::from(!left)];
                p[X] -= 0.8 + 0.4 * time.sin();
                p[Y] += side * 0.75 * (1.0 - time).sin();
            }
            _ if bone.starts_with("tentacle") => {
                let number: f32 = bone[8..].parse().unwrap_or(0.0);
                p[X] = if self.kind.contains("squid") {
                    (self.age * 0.12).sin().abs() * 0.6
                } else {
                    0.2 * (self.age * 0.3 + number).sin() + 0.4
                };
            }
            _ if self.kind == "blaze" && bone.starts_with("part") => {
                let number: f32 = bone[4..].parse().unwrap_or(0.0);
                let (row, radius, height, speed) = match number {
                    0.0..4.0 => (0.0, 9.0, -2.0, -0.1),
                    4.0..8.0 => (PI / 4.0, 7.0, 2.0, 0.03),
                    _ => (0.47, 5.0, 11.0, -0.05),
                };
                let angle = self.age * PI * speed + row + number * FRAC_PI_2;
                p[0] = angle.cos() * radius;
                p[1] = height + ((number * 2.0 + self.age) * 0.25).cos();
                p[2] = angle.sin() * radius;
            }
            _ if self.kind == "silverfish" && bone.starts_with("segment") => {
                let number: f32 = bone[7..].parse().unwrap_or(0.0);
                p[Y] = (self.age * 0.9 + number * 0.15 * PI).cos() * PI * 0.05 * (1.0 + (number - 2.0).abs());
            }
            _ if self.kind == "endermite" && bone.starts_with("segment") => {
                let number: f32 = bone[7..].parse().unwrap_or(0.0);
                p[Y] = (self.age * 0.9 + number * 0.15 * PI).cos() * PI * 0.01 * (1.0 + (number - 2.0).abs());
            }
            "outer_glass" | "inner_glass" | "cube" if self.kind == "end_crystal" => {
                p[Y] = (self.age * 3.0).to_radians();
                p[X] = std::f32::consts::FRAC_PI_3;
            }
            "tail0" | "tail2" if self.kind.contains("guardian") => p[Y] += self.age.sin() * 0.05 * PI,
            "tail1" if self.kind.contains("guardian") => p[Y] += self.age.sin() * 0.1 * PI,
            _ => {}
        }
        crate::poses::bone(self.e, bone, self.partial, p);
    }

    fn spider(&self) -> bool {
        self.kind.ends_with("spider")
    }

    fn fish(&self) -> bool {
        matches!(self.kind, "cod" | "salmon" | "tropical_fish" | "dolphin")
    }

    fn wing(&self, side: f32, p: &mut [f32; 9]) {
        match self.kind {
            // Of an elytra: folded on the back, spread in the air.
            "player" | "zombie" | "armor_stand" | "piglin" if self.glides > 0.0 => {
                p[3] += 0.09 * self.glides;
                p[5] = -side * (0.26 + 1.31 * self.glides);
            }
            "chicken" | "parrot" if !self.on_ground => p[5] = side * ((self.age * 1.2).sin() + 1.0) * 0.9,
            "bee" if !self.on_ground => p[5] = side * (self.age * 120.32_f32.to_radians()).cos() * PI * 0.15,
            "allay" | "vex" => p[4] = -side * (0.47 + (self.age * 0.8).cos() * 0.3),
            "ender_dragon" => {
                let beat = self.age * 0.2;
                p[3] = 0.125 - beat.cos() * 0.2;
                p[5] = -side * (beat.sin() + 0.125) * 0.8;
            }
            _ => {}
        }
    }

    fn arm(&self, left: bool, side: f32, step: f32, p: &mut [f32; 9]) {
        let holds = self.holds[usize::from(left)];
        if self.kind == "iron_golem" {
            p[3] = if self.event < 1.0 {
                -2.0 + 1.5 * triangle(self.event * 10.0, 10.0)
            } else {
                (-0.2 - side * 1.5 * triangle(self.walk, 13.0)) * self.stride
            };
            return;
        }
        p[3] = -side * step * if self.kind == "enderman" { 0.35 } else { 0.71 };
        if holds {
            p[3] = p[3] * 0.5 - PI / 10.0;
        }
        if self.sits {
            p[3] -= PI / 5.0;
        }
        if self.reaches {
            (p[3], p[4]) = (-FRAC_PI_2, side * 0.1);
        }
        if self.aims {
            p[3] = -FRAC_PI_2 + self.pitch;
            p[4] = self.head + if left { 0.5 } else { -0.1 };
        }
        if self.blocks == Some(left) {
            (p[3], p[4]) = (p[3] * 0.5 - 0.9425, -side * PI / 6.0);
        }
        if let Some((_, height)) = self.lifts.filter(|l| l.0 == left) {
            (p[3], p[4]) = (self.pitch.clamp(-1.0, 1.0) - height, self.head);
        }
        if self.swims {
            // Reaches ahead, sweeps out to the side and comes back under the chest.
            let stroke = (self.walk * 0.3).rem_euclid(PI * 2.0);
            let sweep = 0.5 - 0.5 * stroke.cos();
            p[3] = if stroke > PI { -PI * 0.5 * -stroke.sin() } else { 0.0 };
            (p[4], p[5]) = (0.0, side * (PI - 1.8 * sweep));
        }
        if self.sneaks {
            p[3] += 0.4;
            p[1] += 3.2;
        }
        // Breathing.
        p[5] += side * ((self.age * 0.09).cos() * 0.05 + 0.05);
        p[3] += side * (self.age * 0.067).sin() * 0.05;
        if let Some((progress, _)) = self.swing.filter(|s| s.1 == left) {
            let fast = 1.0 - (1.0 - progress).powi(4);
            let reach = (fast * PI).sin() * 1.2 + (progress * PI).sin() * -(self.pitch - 0.7) * 0.75;
            p[3] -= reach;
            p[4] += side * -(progress.sqrt() * PI * 2.0).sin() * 0.4;
            p[5] -= side * (progress * PI).sin() * 0.4;
        }
    }
}

/// Goes from 1 to -1 and back.
fn triangle(at: f32, period: f32) -> f32 {
    ((at.rem_euclid(period) - period * 0.5).abs() - period * 0.25) / (period * 0.25)
}

fn skin(e: &Entity, game: &Game, art: &mut Art) -> Skin {
    match e.kind.as_str() {
        "player" => art.skins.of(game.players.get(&e.uuid).and_then(|p| p.textures.as_deref()), &e.uuid),
        "mannequin" => art.skins.of_profile(e.value(17).unwrap_or(&Nbt::End)),
        _ => Skin::default(),
    }
}

/// Whether players chose to show this part of the outer layer.
fn shows(e: &Entity, bone: &str) -> bool {
    let parts = ["cape", "jacket", "left_sleeve", "right_sleeve", "left_pants", "right_pants", "hat"];
    let all = if e.kind == "mannequin" { 127 } else { 0 };
    let shown = e.value(16).and_then(Nbt::int).unwrap_or(all);
    if !matches!(e.kind.as_str(), "player" | "mannequin") {
        return crate::poses::has(e, bone);
    }
    parts.iter().position(|p| *p == bone).is_none_or(|i| shown >> i & 1 != 0)
}

/// The entry of one of the server's registries that a mob's variant names. The server leaves out what is `usual`.
fn variant<'a>(registry: &'a [(String, Nbt)], told: Option<i64>, usual: &str) -> &'a Nbt {
    let entry = match told {
        Some(id) => usize::try_from(id).ok().and_then(|id| registry.get(id)),
        None => registry.iter().find(|(name, _)| local(name) == usual),
    };
    entry.map_or(&Nbt::End, |(_, entry)| entry)
}

/// All layers of a mob, the lowest first.
fn layers(e: &Entity, game: &Game, facts: &Facts, skin: &Skin) -> Vec<Layer> {
    let kind = e.kind.as_str();
    let baby = e.is_baby();
    let grown = |name: &str| if baby { format!("{name}_baby") } else { name.to_owned() };
    let model = |name: &str| format!("{}#main", grown(name));
    let own = |folder: &str, file: &str| layer(model(kind), format!("entity/{folder}/{}", grown(file)));
    let pick = |names: &'static [&str], id: i64| names[usize::try_from(id).unwrap_or(0).min(names.len() - 1)];
    let asset = |entry: &Nbt| {
        let key = if baby { "baby_asset_id" } else { "asset_id" };
        entry.get(key).or(entry.get("asset_id")).and_then(Nbt::str).map(|a| local(a).to_owned())
    };
    let eyes = |model: String, texture: &str| Layer { bright: true, translucent: true, ..layer(model, texture) };
    let told = |index: usize| e.value(index).and_then(Nbt::int);
    let mut out = Vec::new();
    match kind {
        "player" | "mannequin" => {
            out.push(layer(if skin.slim { "player_slim#main" } else { "player#main" }, skin.texture.as_str()));
            let covered =
                e.equipment[4].as_ref().is_some_and(|i| facts.component(i, "equippable")["asset_id"] == "minecraft:elytra");
            if let Some(cape) = skin.cape.as_ref().filter(|_| !covered && shows(e, "cape")) {
                out.push(layer("player#cape", cape.as_str()));
            }
        }
        "cow" | "pig" | "chicken" => {
            let entry =
                variant(game.registry(&format!("{kind}_variant")), told(if kind == "pig" { 19 } else { 18 }), "temperate");
            let form = entry.get("model").and_then(Nbt::str).filter(|m| matches!(*m, "cold" | "warm"));
            let shape = form.map_or_else(|| kind.to_owned(), |form| format!("{form}_{kind}"));
            let texture = asset(entry).unwrap_or_else(|| format!("entity/{kind}/{}", grown(&format!("{kind}_temperate"))));
            // Only young cows have a body of their own in each climate.
            out.push(layer(if baby && kind != "cow" { model(kind) } else { model(&shape) }, texture));
        }
        "cat" => {
            let texture =
                asset(variant(game.registry("cat_variant"), told(20), "black")).unwrap_or("entity/cat/cat_tabby".into());
            out.push(layer(model(kind), texture));
            if e.number(18) & 4 != 0 {
                out.push(Layer {
                    color: dye(told(23).unwrap_or(14) as usize),
                    ..layer(format!("{}#collar", grown("cat")), format!("entity/cat/{}", grown("cat_collar")))
                });
            }
        }
        "wolf" => {
            let entry = variant(game.registry("wolf_variant"), told(23), "pale");
            let mood = if e.number(18) & 4 != 0 {
                "tame"
            } else if e.number(22) > game.clock {
                "angry"
            } else {
                "wild"
            };
            let texture = entry.get(if baby { "baby_assets" } else { "assets" }).and_then(|a| a.get(mood)).and_then(Nbt::str);
            out.push(layer(model(kind), local(texture.unwrap_or("entity/wolf/wolf"))));
            if mood == "tame" {
                let collar = format!("entity/wolf/{}", grown("wolf_collar"));
                out.push(Layer { color: dye(told(21).unwrap_or(14) as usize), ..layer(model(kind), collar) });
            }
        }
        "frog" => out.push(layer(
            model(kind),
            asset(variant(game.registry("frog_variant"), told(18), "temperate")).unwrap_or("entity/frog/frog_temperate".into()),
        )),
        "zombie_nautilus" => {
            let texture = asset(variant(game.registry("zombie_nautilus_variant"), told(21), "temperate"))
                .unwrap_or("entity/nautilus/zombie_nautilus".into());
            out.push(layer("zombie_nautilus#main", texture));
        }
        "mooshroom" => out.push(own("cow", if e.number(18) == 1 { "mooshroom_brown" } else { "mooshroom_red" })),
        "sheep" => {
            out.push(own("sheep", "sheep"));
            let wool = e.number(18);
            let color = dye((wool & 15) as usize);
            if wool & 16 == 0 {
                out.push(Layer {
                    color,
                    ..layer(format!("{}#wool", grown("sheep")), format!("entity/sheep/{}", grown("sheep_wool")))
                });
            }
            if wool & 15 != 0 && !baby {
                out.push(Layer { color, ..layer("sheep#wool_undercoat", "entity/sheep/sheep_wool_undercoat") });
            }
        }
        "horse" => {
            let look = e.number(19);
            let color = pick(&["white", "creamy", "chestnut", "brown", "black", "gray", "darkbrown"], look & 255);
            out.push(own("horse", &format!("horse_{color}")));
            if let Some(marks) = ["white", "whitefield", "whitedots", "blackdots"].get((look >> 8 & 255).wrapping_sub(1) as usize)
            {
                out.push(Layer { translucent: true, ..own("horse", &format!("horse_markings_{marks}")) });
            }
        }
        "donkey" | "mule" => out.push(own("horse", kind)),
        "skeleton_horse" => out.push(own("horse", "horse_skeleton")),
        "zombie_horse" => out.push(own("horse", "horse_zombie")),
        "llama" | "trader_llama" => {
            out.push(own("llama", &format!("llama_{}", pick(&["creamy", "white", "brown", "gray"], e.number(21)))));
            if kind == "trader_llama" && e.equipment[6].is_none() {
                out.push(layer(
                    format!("{}#decor", grown("llama")),
                    format!("entity/equipment/llama_body/{}", grown("trader_llama")),
                ));
            }
        }
        "rabbit" => {
            let id = e.number(18);
            let name =
                if id == 99 { "caerbannog" } else { pick(&["brown", "white", "black", "white_splotched", "gold", "salt"], id) };
            out.push(own("rabbit", &format!("rabbit_{name}")));
        }
        "parrot" => out.push(layer(
            "parrot#main",
            format!("entity/parrot/parrot_{}", pick(&["red_blue", "blue", "green", "yellow_blue", "grey"], e.number(20))),
        )),
        "axolotl" => {
            out.push(own("axolotl", &format!("axolotl_{}", pick(&["lucy", "wild", "gold", "cyan", "blue"], e.number(18)))))
        }
        "fox" => {
            let snow = if e.number(18) == 1 { "_snow" } else { "" };
            let sleep = if e.number(19) & 32 != 0 { "_sleep" } else { "" };
            out.push(own("fox", &format!("fox{snow}{sleep}")));
        }
        "panda" => {
            const GENES: &[&str] = &["", "lazy", "worried", "playful", "brown", "weak", "aggressive"];
            let genes = [e.number(22), e.number(23)];
            // Brown and weak are only seen when both genes say so.
            let gene = if matches!(genes[0], 4 | 5) && genes[0] != genes[1] { "" } else { pick(GENES, genes[0]) };
            let texture = match (gene, baby) {
                ("", _) => grown("panda"),
                (gene, false) => format!("panda_{gene}"),
                (gene, true) => format!("{gene}_panda_baby"),
            };
            out.push(layer(model(kind), format!("entity/panda/{texture}")));
        }
        "bee" => {
            let angry = if e.number(19) > game.clock { "_angry" } else { "" };
            let nectar = if e.number(18) & 8 != 0 { "_nectar" } else { "" };
            out.push(own("bee", &format!("bee{angry}{nectar}")));
        }
        "villager" | "zombie_villager" => {
            out.push(own(kind, kind));
            let numbers = e.value(if kind == "villager" { 19 } else { 21 }).map_or(&[][..], Nbt::list);
            let number = |i: usize| numbers.get(i).and_then(Nbt::int).unwrap_or(0);
            let place = if numbers.is_empty() { "" } else { facts.name("villager_type", number(0)) };
            let place = if place.is_empty() { "plains" } else { place };
            let folder = if baby { "baby" } else { "type" };
            out.push(layer(model(kind), format!("entity/{kind}/{folder}/{place}")));
            let work = facts.name("villager_profession", number(1));
            if !baby && !work.is_empty() && work != "none" {
                out.push(layer(model(kind), format!("entity/{kind}/profession/{work}")));
                if work != "nitwit" {
                    let level = pick(&["stone", "iron", "gold", "emerald", "diamond"], number(2) - 1);
                    out.push(layer(model(kind), format!("entity/{kind}/profession_level/{level}")));
                }
            }
        }
        "shulker" => {
            let color = told(18).and_then(|c| DYES.get(c as usize)).map_or(String::new(), |d| format!("_{d}"));
            out.push(layer("shulker#main", format!("entity/shulker/shulker{color}")));
        }
        "tropical_fish" => {
            let look = e.number(17);
            let (name, letter) = if look & 255 == 1 { ("tropical_fish_large", "b") } else { ("tropical_fish_small", "a") };
            out.push(Layer {
                color: dye((look >> 16 & 15) as usize),
                ..layer(format!("{name}#main"), format!("entity/fish/tropical_{letter}"))
            });
            let pattern = format!("entity/fish/tropical_{letter}_pattern_{}", (look >> 8 & 255).min(5) + 1);
            out.push(Layer { color: dye((look >> 24 & 15) as usize), ..layer(format!("{name}#pattern"), pattern) });
        }
        "cod" => out.push(layer("cod#main", "entity/fish/cod")),
        "salmon" => {
            let size = pick(&["salmon_small", "salmon", "salmon_large"], if e.value(17).is_some() { e.number(17) } else { 1 });
            out.push(layer(format!("{size}#main"), "entity/fish/salmon"));
        }
        "pufferfish" => {
            let size = pick(&["small", "medium", "big"], e.number(17));
            out.push(layer(format!("pufferfish_{size}#main"), "entity/fish/pufferfish"));
        }
        "slime" => {
            out.push(layer("slime#main", "entity/slime/slime"));
            out.push(Layer { translucent: true, ..layer("slime#outer", "entity/slime/slime") });
        }
        "magma_cube" => out.push(Layer { bright: true, ..layer("magma_cube#main", "entity/slime/magmacube") }),
        "sulfur_cube" => {
            let small = if baby { "_small" } else { "" };
            out.push(layer(format!("sulfur_cube{small}#main"), format!("entity/sulfur_cube/sulfur_cube{small}")));
        }
        "skeleton" => out.push(own("skeleton", "skeleton")),
        "stray" | "bogged" => {
            out.push(own("skeleton", kind));
            out.push(layer(format!("{kind}#outer"), format!("entity/skeleton/{kind}_overlay")));
        }
        "parched" | "wither_skeleton" => out.push(own("skeleton", kind)),
        "zombie" | "husk" => out.push(own("zombie", kind)),
        "giant" => out.push(layer("giant#main", "entity/zombie/zombie")),
        "drowned" | "frostbite" => {
            out.push(own("zombie", kind));
            out.push(layer(format!("{}#outer", grown(kind)), format!("entity/zombie/{}", grown(&format!("{kind}_outer_layer")))));
        }
        "zombified_piglin" | "piglin" | "piglin_brute" => out.push(own("piglin", kind)),
        "hoglin" | "zoglin" => out.push(own("hoglin", kind)),
        "ghast" => {
            out.push(layer("ghast#main", if e.number(16) != 0 { "entity/ghast/ghast_shooting" } else { "entity/ghast/ghast" }))
        }
        "happy_ghast" => out.push(own("ghast", kind)),
        "polar_bear" => out.push(own("bear", "polarbear")),
        "ocelot" => out.push(own("cat", "ocelot")),
        "squid" | "glow_squid" => out.push(Layer { bright: kind == "glow_squid", ..own("squid", kind) }),
        "guardian" => out.push(layer("guardian#main", "entity/guardian/guardian")),
        "elder_guardian" => out.push(layer("elder_guardian#main", "entity/guardian/guardian_elder")),
        "ender_dragon" => {
            out.push(layer("ender_dragon#main", "entity/enderdragon/dragon"));
            out.push(eyes("ender_dragon#main".into(), "entity/enderdragon/dragon_eyes"));
        }
        "wither" => out.push(layer(
            "wither#main",
            if e.number(19) > 0 { "entity/wither/wither_invulnerable" } else { "entity/wither/wither" },
        )),
        "ravager" | "pillager" | "vindicator" | "evoker" | "illusioner" => {
            out.push(layer(format!("{kind}#main"), format!("entity/illager/{kind}")))
        }
        "vex" => {
            out.push(layer("vex#main", if e.number(16) & 1 != 0 { "entity/illager/vex_charging" } else { "entity/illager/vex" }))
        }
        "evoker_fangs" => out.push(layer("evoker_fangs#main", "entity/illager/evoker_fangs")),
        "camel_husk" => out.push(layer("camel#main", "entity/camel/camel_husk")),
        "sniffer" => out.push(layer(model(kind), if baby { "entity/sniffer/snifflet" } else { "entity/sniffer/sniffer" })),
        "copper_golem" => {
            let state = pick(&["", "_exposed", "_weathered", "_oxidized"], e.number(16));
            out.push(layer("copper_golem#main", format!("entity/copper_golem/copper_golem{state}")));
            out.push(eyes("copper_golem#eyes".into(), &format!("entity/copper_golem/copper_golem_eyes{state}")));
        }
        "strider" => out.push(own("strider", if e.number(19) != 0 { "strider_cold" } else { "strider" })),
        "armor_stand" => {
            let model = if baby { "armor_stand_small#main" } else { "armor_stand#main" };
            out.push(layer(model, "entity/armorstand/armorstand"));
        }
        "end_crystal" => out.push(layer("end_crystal#main", "entity/end_crystal/end_crystal")),
        "shulker_bullet" => out.push(layer("shulker_bullet#main", "entity/shulker/spark")),
        "llama_spit" => out.push(layer("llama_spit#main", "entity/llama/llama_spit")),
        "wind_charge" | "breeze_wind_charge" => {
            out.push(Layer { translucent: true, ..layer("wind_charge#main", "entity/projectiles/wind_charge") })
        }
        "wither_skull" => out.push(layer(
            "wither_skull#main",
            if e.number(8) != 0 { "entity/wither/wither_invulnerable" } else { "entity/wither/wither" },
        )),
        "leash_knot" => out.push(layer("leash_knot#main", "entity/lead_knot/lead_knot")),
        "cushion" => out.push(layer("cushion#main", format!("entity/cushion/{}_cushion", DYES[(e.number(8) & 15) as usize]))),
        "arrow" => out.push(layer(
            "arrow#main",
            if e.number(11) > 0 { "entity/projectiles/arrow_tipped" } else { "entity/projectiles/arrow" },
        )),
        "spectral_arrow" => out.push(layer("arrow#main", "entity/projectiles/arrow_spectral")),
        "trident" => out.push(layer("trident#main", "entity/trident/trident")),
        _ if kind.ends_with("minecart") => out.push(layer("minecart#main", "entity/minecart/minecart")),
        _ if kind.ends_with("_raft") || kind.ends_with("_boat") => {
            let chest = kind.contains("_chest_");
            let wood = kind.trim_end_matches("_raft").trim_end_matches("_boat").trim_end_matches("_chest");
            let folder = if chest { "chest_boat" } else { "boat" };
            out.push(layer(format!("{folder}/{wood}#main"), format!("entity/{folder}/{wood}")));
        }
        "cave_spider" => out.push(own("spider", kind)),
        // Everything else has a folder with its own name.
        _ => out.push(own(kind, kind)),
    }
    match kind {
        "spider" | "cave_spider" => out.push(eyes(format!("{kind}#main"), "entity/spider/spider_eyes")),
        "enderman" => out.push(eyes("enderman#main".into(), "entity/enderman/enderman_eyes")),
        "phantom" => out.push(eyes("phantom#main".into(), "entity/phantom/phantom_eyes")),
        "creaking" if e.number(17) != 0 => out.push(eyes("creaking#eyes".into(), "entity/creaking/creaking_eyes")),
        "breeze" => {
            out.push(Layer { translucent: true, ..layer("breeze#wind", "entity/breeze/breeze_wind") });
            out.push(eyes("breeze#eyes".into(), "entity/breeze/breeze_eyes"));
        }
        "warden" => out.push(eyes("warden#bioluminescent".into(), "entity/warden/warden_bioluminescent_layer")),
        "creeper" if e.number(17) != 0 => out.push(Layer {
            bright: true,
            translucent: true,
            color: [128, 128, 128, 90],
            ..layer("creeper#armor", "entity/creeper/creeper_armor")
        }),
        _ => {}
    }
    out
}

/// Everything needed to draw one frame of mobs.
pub struct Stage<'a> {
    pub art: &'a mut Art,
    pub atlas: &'a mut Atlas,
    pub scene: &'a mut Scene,
    pub game: &'a Game,
    pub eyes: DVec3,
    /// Where the camera looks.
    pub turn: [f32; 2],
    pub partial: f32,
}

impl Stage<'_> {
    pub fn light(&self, at: DVec3) -> [u8; 2] {
        self.game.map.light(at.floor().as_ivec3().to_array())
    }

    pub fn entity(&mut self, e: &Entity) {
        // Between two ticks nothing moves either.
        let partial = self.partial;
        if e.still {
            self.partial = 1.0;
        }
        self.figure(e);
        self.lead(e);
        self.rays(e);
        if !e.flag(5) {
            self.shadow(e, e.place(self.partial));
        }
        self.partial = partial;
    }

    /// The beam of a guardian to what it aims at, and that of an end crystal.
    fn rays(&mut self, e: &Entity) {
        let age = e.age as f32 + self.partial;
        let place = e.place(self.partial);
        let (from, to, color, texture, radius) = match e.kind.as_str() {
            "guardian" | "elder_guardian" if e.aimed > 0 => {
                let id = e.number(17) as i32;
                let Some(at) = self.game.place_of(id, self.partial) else { return };
                let height = self.game.crowd.all.get(&id).map_or(1.8, |t| t.size[1]);
                // Its colour goes from violet to yellow until it strikes.
                let time = if e.kind == "guardian" { 80.0 } else { 60.0 };
                let full = ((e.aimed as f32 + self.partial) / time).min(1.0).powi(2);
                let color = [64.0 + full * 191.0, 32.0 + full * 191.0, 128.0 - full * 64.0].map(|c| c as u8);
                (place + DVec3::Y * e.size[2], at + DVec3::Y * (height * 0.5), color, "entity/guardian/guardian_beam", 0.2)
            }
            "end_crystal" => {
                let Some(to) = e.block(8) else { return };
                let to = glam::IVec3::from_array(to).as_dvec3() + 0.5;
                (place + DVec3::Y * 1.5, to, [255; 3], "entity/end_crystal/end_crystal_beam", 0.35)
            }
            _ => return,
        };
        let Some(texture) = self.art.texture(self.atlas, texture) else { return };
        let [start, end] = [from, to].map(|p| (p - self.eyes).as_vec3());
        let way = end - start;
        let length = way.length();
        let ahead = way.normalize_or(Vec3::Y);
        let across = ahead.any_orthonormal_vector();
        let up = ahead.cross(across);
        // In pieces of a block, so that the picture repeats, and moving along.
        let slip = (age * 0.1).fract();
        let mut from = 0.0;
        while from < length {
            let to = ((from + slip).floor() + 1.0 - slip).min(length).max(from + 0.001);
            let height = texture.height;
            let top = (from + slip).fract() * height;
            let picture = texture.part(0.0, top, texture.width, ((to - from) * height).min(height - top).max(0.01));
            for k in 0..4 {
                let side = |k: i32| {
                    let (sin, cos) = (age * 0.05 + k as f32 * FRAC_PI_2).sin_cos();
                    (across * cos + up * sin) * radius
                };
                let (a, b) = (side(k), side(k + 1));
                let corners =
                    [start + ahead * from + a, start + ahead * to + a, start + ahead * to + b, start + ahead * from + b];
                let uv = picture.corners();
                self.scene.solid.quad(std::array::from_fn(|i| Point {
                    position: corners[i],
                    uv: uv[i],
                    color: [color[0], color[1], color[2], 255],
                    flags: frost_render::BRIGHT,
                    ..Point::default()
                }));
            }
            from = to;
        }
    }

    /// The rope between a creature and who leads it.
    // shortcut: one rope from the neck. Minecraft ties large things, such as boats, with four.
    fn lead(&mut self, e: &Entity) {
        let Some(by) = e.led_by else { return };
        let game = self.game;
        let from = e.place(self.partial) + DVec3::Y * e.size[2] * 0.85;
        let to = if by == game.player.entity_id && game.camera == 0 {
            // The hand, below the picture.
            let look = game.look();
            let right = look.cross(Vec3::Y).normalize_or_zero();
            self.eyes + (look * 0.4 + right * 0.35 - Vec3::Y * 0.4).as_dvec3()
        } else if let Some(at) = game.place_of(by, self.partial) {
            let holder = game.crowd.all.get(&by);
            let height = holder.map_or(1.2, |h| if h.kind == "leash_knot" { 0.2 } else { h.size[1] * 0.65 });
            at + DVec3::Y * height
        } else {
            return;
        };
        let [start, end] = [from, to].map(|p| (p - self.eyes).as_vec3());
        let lights = [from, to].map(|p| self.light(p));
        let way = end - start;
        let side = way.cross(Vec3::Y).normalize_or(Vec3::X) * 0.025;
        const PARTS: usize = 24;
        let at = |i: usize| {
            let t = i as f32 / PARTS as f32;
            // It hangs through, the more the longer it is.
            let sag = t * (1.0 - t) * 4.0 * (way.length() * 0.06).min(0.5);
            (
                start + way * t - Vec3::Y * sag,
                std::array::from_fn(|k| (f32::from(lights[0][k]) * (1.0 - t) + f32::from(lights[1][k]) * t) as u8 * 17),
            )
        };
        for i in 0..PARTS {
            let ((a, light_a), (b, light_b)): ((Vec3, [u8; 2]), (Vec3, [u8; 2])) = (at(i), at(i + 1));
            let color = if i % 2 == 0 { [128, 102, 76, 255] } else { [90, 71, 53, 255] };
            for across in [side, Vec3::Y * 0.025] {
                let corners = [(a + across, light_a), (a - across, light_a), (b - across, light_b), (b + across, light_b)];
                self.scene.solid.quad(corners.map(|(position, light)| Point {
                    position,
                    uv: [Atlas::WHITE.x, Atlas::WHITE.y],
                    color,
                    light,
                    ..Point::default()
                }));
            }
        }
    }

    /// Without its shadow.
    pub fn figure(&mut self, e: &Entity) {
        let place = e.place(self.partial);
        let at = (place - self.eyes).as_vec3();
        let light = self.light(place + DVec3::Y * (e.size[2]));
        let mut paint = Paint::new(light);
        if let Some(light) = e.value(16).and_then(Nbt::int).filter(|l| e.is_display() && *l >= 0) {
            paint = Paint::new([light >> 20, light >> 4].map(|l| (l & 15) as u8));
        }
        if e.hurt > 0 || e.dying > 0 {
            paint.hurt = 90;
        }
        if e.flag(5) {
            // Invisible. Clothes and tools stay visible.
            if e.is_living() {
                self.living(e, at, paint, true);
            }
            return;
        }
        let facts = &self.game.facts;
        let origin = Mat4::from_translation(at);
        let age = e.age as f32 + self.partial;
        match e.kind.as_str() {
            "item" => {
                let Some(item) = e.item(8) else { return };
                let offset = (e.id as f32 * 0.7).rem_euclid(std::f32::consts::TAU);
                let bob = (age / 10.0 + offset).sin() * 0.1 + 0.1 + 0.125;
                let place = origin * Mat4::from_translation(Vec3::Y * bob) * Mat4::from_rotation_y(age / 20.0 + offset);
                // Several of them lie beside each other.
                let copies = match item.count {
                    1 => 1,
                    2..=16 => 2,
                    17..=32 => 3,
                    33..=48 => 4,
                    _ => 5,
                };
                let how = Situation::default();
                let thin = self.art.parts(facts, item, View::Ground, how).first().is_some_and(|p| p.0.front_light);
                for i in 0..copies {
                    let shift = if thin {
                        Vec3::Z * (i as f32 - (copies - 1) as f32 / 2.0) * 0.045
                    } else {
                        let random = |k: i32| ((e.id * 31 + i * 17 + k * 7) as f32 * 0.618).fract() * 0.3 - 0.15;
                        if i == 0 { Vec3::ZERO } else { Vec3::new(random(1), random(2), random(3)) }
                    };
                    let place = place * Mat4::from_translation(shift);
                    self.art.item(self.atlas, facts, item, View::Ground, how, place, paint, &mut self.scene.solid);
                }
            }
            "snowball"
            | "egg"
            | "ender_pearl"
            | "ice_ball"
            | "splash_potion"
            | "lingering_potion"
            | "experience_bottle"
            | "eye_of_ender"
            | "fireball"
            | "small_fireball"
            | "firework_rocket"
            | "ominous_item_spawner" => {
                let Some(item) = e.item(8) else { return };
                let size = if e.kind == "fireball" {
                    3.0
                } else if e.kind == "small_fireball" {
                    0.75
                } else {
                    1.0
                };
                let place = origin * self.facing() * Mat4::from_scale(Vec3::splat(size));
                let paint = if e.kind.ends_with("fireball") { paint.bright() } else { Paint { lamps: None, ..paint } };
                self.art.item(self.atlas, facts, item, View::Ground, Situation::default(), place, paint, &mut self.scene.solid);
            }
            "falling_block" => {
                let place = origin * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5));
                self.art.block(e.extra as u16, place, paint, self.scene);
            }
            "tnt" => {
                let place = origin * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5));
                self.primed(e.value(9).and_then(Nbt::int).unwrap_or(0) as u16, e.number(8), place, paint);
            }
            "experience_orb" => self.orb(e, origin, paint, age),
            "block_display" => {
                let place = origin * self.display(e);
                self.art.block(e.number(23) as u16, place, paint, self.scene);
            }
            "item_display" => {
                let Some(item) = e.item(23) else { return };
                let place = origin * self.display(e) * Mat4::from_rotation_y(PI);
                let views = [
                    View::Fixed,
                    View::ThirdPersonLeft,
                    View::ThirdPersonRight,
                    View::FirstPersonLeft,
                    View::FirstPersonRight,
                    View::Head,
                    View::Interface,
                    View::Ground,
                    View::Fixed,
                ];
                let view = views[(e.number(24) as usize).min(8)];
                self.art.item(self.atlas, facts, item, view, Situation::default(), place, paint, &mut self.scene.solid);
            }
            "item_frame" | "glow_item_frame" => self.item_frame(e, paint),
            "painting" => self.painting(e, origin, paint),
            "lightning_bolt" => self.lightning(e, at),
            "fishing_bobber" => {
                if let Some(texture) = self.art.texture(self.atlas, "entity/fishing/fishing_hook") {
                    self.sprite(origin, 0.5, texture, paint);
                }
                let owner = self.game.place_of(e.extra, self.partial);
                if let Some(owner) = owner {
                    let hand = (owner + DVec3::Y * 1.1 - self.eyes).as_vec3();
                    self.scene.solid.line(at + Vec3::Y * 0.2, hand, 0.004, [0, 0, 0, 255]);
                }
            }
            "dragon_fireball" => {
                if let Some(texture) = self.art.texture(self.atlas, "entity/enderdragon/dragon_fireball") {
                    self.sprite(origin, 2.0, texture, paint.bright());
                }
            }
            "text_display" => self.text_display(e, origin, paint),
            "marker" | "interaction" | "area_effect_cloud" => {}
            // How a mod draws its creatures is known only to its own code, which runs in the client next to Frost.
            _ if self.drawn_by_mod(Drawn::Creature(e.id), origin, paint) => {}
            // Until that is there, its item stands for them.
            kind if kind.contains(':') => {
                let Some(id) = [format!("{kind}_spawn_egg"), kind.to_owned()].iter().find_map(|i| facts.id("item", i)) else {
                    return;
                };
                let item = Item { id: id as u16, count: 1, ..Item::default() };
                let size = e.size[1].clamp(0.5, 3.0) as f32 * 2.5;
                let place = origin * self.facing() * Mat4::from_scale(Vec3::splat(size));
                self.art.item(self.atlas, facts, &item, View::Ground, Situation::default(), place, paint, &mut self.scene.solid);
            }
            _ => self.living(e, at, paint, false),
        }
        if e.flag(0) {
            self.flames(e, origin);
        }
    }

    /// Whether there is something to draw. `place` puts it to its feet, or a block to its corner.
    pub fn drawn_by_mod(&mut self, which: Drawn, place: Mat4, paint: Paint) -> bool {
        let Some(shape) = self.game.shapes.get(&which) else { return false };
        for layer in &shape.layers {
            let Some(texture) = self.art.texture(self.atlas, &layer.texture) else { continue };
            let paint = if layer.bright { paint.bright() } else { paint };
            let batch = if layer.translucent { &mut self.scene.translucent } else { &mut self.scene.solid };
            for quad in &layer.quads {
                let color = paint.tinted(multiply(paint.color, quad.color)).shaded(place.transform_vector3(quad.normal));
                batch.quad(quad.corners.map(|(at, uv)| Point {
                    position: place.transform_point3(at),
                    uv: spot(texture, uv),
                    color,
                    light: paint.light,
                    flags: paint.flags,
                    hurt: paint.hurt,
                    layer: 0,
                }));
            }
        }
        true
    }

    /// The name above a mob or player.
    pub fn name_tag(&mut self, e: &Entity) {
        let words = &self.game.words;
        let listed = self.game.players.get(&e.uuid).filter(|_| e.kind == "player");
        let own = e.value(2).filter(|n| {
            !matches!(n, Nbt::End)
                && (e.number(3) != 0 || e.kind == "player" || self.game.target_entity.is_some_and(|t| t.0 == e.id))
        });
        let spans = match (own, listed) {
            (Some(name), _) => words.spans(name),
            (None, Some(player)) => match &player.display_name {
                Some(name) if *name != Nbt::End => words.spans(name),
                _ => self.game.dressed(player.name.as_deref().unwrap_or_default()),
            },
            _ => return,
        };
        let place = e.place(self.partial);
        let distance = place.distance(self.eyes);
        let hidden = listed.and_then(|p| p.name.as_deref()).is_some_and(|n| !self.game.sees_name(n));
        if hidden || spans.is_empty() || distance > if e.sneaking() { 32.0 } else { 64.0 } {
            return;
        }
        let height = e.bounds()[4] - e.bounds()[1] + 0.5;
        let at = (place + DVec3::Y * height - self.eyes).as_vec3();
        let place = Mat4::from_translation(at) * self.facing() * Mat4::from_scale(Vec3::new(0.025, -0.025, 0.025));
        let half = words.width(&spans) / 2.0;
        let Self { art, atlas, scene, .. } = self;
        let ends = [[-half - 1.0, -1.0], [-half - 1.0, 9.0], [half + 1.0, 9.0], [half + 1.0, -1.0]];
        let paint = Paint::new([15; 2]).bright();
        let front = place * Mat4::from_translation(Vec3::new(-half, 0.0, 0.4));
        // Names are seen through walls, only fainter. Not those of players who sneak.
        let through = !e.sneaking();
        if through {
            std::mem::swap(&mut scene.through, &mut scene.translucent);
        }
        surface(scene, place, ends, Atlas::WHITE, paint.tinted([0, 0, 0, 64]));
        if through {
            write(words, art, atlas, scene, front, &spans, paint.tinted([255, 255, 255, 48]), self.game.ticks, false);
            std::mem::swap(&mut scene.through, &mut scene.translucent);
        }
        let place = front;
        write(words, art, atlas, scene, place, &spans, paint, self.game.ticks, false);
    }

    fn text_display(&mut self, e: &Entity, origin: Mat4, paint: Paint) {
        let Some(text) = e.value(23) else { return };
        let words = &self.game.words;
        let longest = e.value(24).and_then(Nbt::int).unwrap_or(200);
        let lines = words.wrap(&words.spans(text), longest.max(1) as f32);
        let widths: Vec<f32> = lines.iter().map(|l| words.width(l)).collect();
        let (width, height) = (widths.iter().copied().fold(0.0, f32::max), lines.len() as f32 * 10.0);
        let place = origin
            * self.display(e)
            * Mat4::from_scale(Vec3::new(0.025, -0.025, 0.025))
            * Mat4::from_translation(Vec3::new(-width / 2.0, -height, 0.0));
        // Only seen from the front.
        if place.z_axis.dot(place.w_axis) > 0.0 {
            return;
        }
        let flags = e.number(27);
        let back = if flags & 4 != 0 { 0x4000_0000 } else { e.value(25).and_then(Nbt::int).unwrap_or(0x4000_0000) } as u32;
        let [alpha, red, green, blue] = back.to_be_bytes();
        let opacity = e.value(26).and_then(Nbt::int).unwrap_or(-1) as u8;
        let Self { art, atlas, scene, .. } = self;
        let through = flags & 2 != 0;
        if through {
            std::mem::swap(&mut scene.through, &mut scene.translucent);
        }
        if alpha > 0 {
            let ends = [[-1.0, -1.0], [-1.0, height], [width, height], [width, -1.0]];
            surface(scene, place, ends, Atlas::WHITE, paint.tinted([red, green, blue, alpha]));
        }
        for (i, (line, own)) in lines.iter().zip(widths).enumerate() {
            let left = match flags & 24 {
                8 => 0.0,
                16 => width - own,
                _ => (width - own) / 2.0,
            };
            let mut show = |shift: f32, near: f32, dark| {
                let place = place * Mat4::from_translation(Vec3::new(left + shift, i as f32 * 10.0 + shift, near));
                write(words, art, atlas, scene, place, line, paint.tinted([255, 255, 255, opacity]), self.game.ticks, dark);
            };
            if flags & 1 != 0 {
                show(1.0, 0.2, true);
            }
            show(0.0, 0.4, false);
        }
        if through {
            std::mem::swap(&mut scene.through, &mut scene.translucent);
        }
    }

    /// Turns the picture's side towards the viewer.
    pub fn facing(&self) -> Mat4 {
        let [yaw, pitch] = self.turn.map(f32::to_radians);
        Mat4::from_rotation_y(PI - yaw) * Mat4::from_rotation_x(-pitch)
    }

    pub fn sprite(&mut self, origin: Mat4, size: f32, texture: frost_render::Rect, paint: Paint) {
        let place = origin * Mat4::from_translation(Vec3::Y * size * 0.5) * self.facing();
        let uv = texture.corners();
        let ends = [(-0.5, 0.5), (-0.5, -0.5), (0.5, -0.5), (0.5, 0.5)];
        self.scene.solid.quad(std::array::from_fn(|i| frost_render::Point {
            position: place.transform_point3(Vec3::new(ends[i].0, ends[i].1, 0.0) * size),
            uv: uv[i],
            color: paint.color,
            light: paint.light,
            flags: paint.flags,
            hurt: paint.hurt,
            layer: 0,
        }));
    }

    fn orb(&mut self, e: &Entity, origin: Mat4, paint: Paint, age: f32) {
        let Some(texture) = self.art.texture(self.atlas, "entity/experience/experience_orb") else { return };
        let steps = [3, 7, 17, 37, 73, 149, 307, 617, 1237, 2477];
        let size = steps.iter().filter(|s| e.number(8) >= **s).count();
        let cell = texture.width / 4.0;
        let texture = texture.part((size % 4) as f32 * cell, (size / 4) as f32 * cell, cell, cell);
        let wave = |shift: f32| (((age / 2.0 + shift).sin() + 1.0) * 0.5 * 255.0) as u8;
        let paint = Paint {
            color: [wave(0.0), 255, (f32::from(wave(4.19)) * 0.2) as u8, 200],
            light: [paint.light[0], paint.light[1].max(119)],
            ..paint
        };
        self.sprite(origin, 0.3, texture, paint);
    }

    /// The change of place that a display entity describes.
    fn display(&self, e: &Entity) -> Mat4 {
        let [mut yaw, mut pitch] = [e.yaw, e.pitch].map(|v| between(v, self.partial));
        // It may turn towards the viewer around one axis or both.
        let follows = e.number(15);
        if matches!(follows, 1 | 3) {
            yaw = self.turn[0] - 180.0;
        }
        if matches!(follows, 2 | 3) {
            pitch = -self.turn[1];
        }
        let look = Mat4::from_rotation_y(-yaw.to_radians()) * Mat4::from_rotation_x(pitch.to_radians());
        look * e.transform(self.partial)
    }

    fn item_frame(&mut self, e: &Entity, paint: Paint) {
        let glows = e.kind.starts_with("glow");
        let side = if e.value(8).is_some() { e.number(8) } else { e.extra.into() };
        let turn = wall_turn(side);
        // It hangs on the wall behind it, wherever in its block the server has it.
        let block = (e.position.floor() + 0.5 - self.eyes).as_vec3();
        let place = Mat4::from_translation(block) * turn * Mat4::from_translation(Vec3::Z * -0.5);
        let map = e.item(9).and_then(crate::maps::map_id).filter(|id| self.game.knows_map(*id));
        // A map covers the whole block, and its frame as well.
        let [half, inner] = if map.is_some() { [8.0, 7.0] } else { [6.0, 5.0] };
        let texture = |s: &mut Self, name| s.art.texture(s.atlas, name);
        let frame = texture(self, "block/birch_planks");
        let back = texture(self, if glows { "block/glow_item_frame" } else { "block/item_frame" });
        if let (Some(frame), Some(back)) = (frame, back)
            && !e.flag(5)
        {
            // Four bars around the back, which lies deeper.
            for bar in [
                [-half, inner, half, half],
                [-half, -half, half, -inner],
                [-half, -inner, -inner, inner],
                [inner, -inner, half, inner],
            ] {
                let [x1, y1, x2, y2] = bar;
                slab(self.scene, place, [x1, y1, 0.0, x2, y2, 1.0], frame, paint);
            }
            slab(self.scene, place, [-inner, -inner, 0.0, inner, inner, 0.5], back, paint);
        }
        let facts = &self.game.facts;
        if let Some(id) = map {
            let place = place
                * Mat4::from_translation(Vec3::Z * 0.066)
                * Mat4::from_rotation_z(-(e.number(10) as f32 % 4.0) * PI / 2.0)
                * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0) / 128.0)
                * Mat4::from_translation(Vec3::new(-64.0, -64.0, 0.0));
            let paint = if glows { paint.bright() } else { Paint { lamps: None, ..paint } };
            self.map(id, place, paint, false);
        } else if let Some(item) = e.item(9) {
            let place = place
                * Mat4::from_translation(Vec3::Z * 0.05)
                * Mat4::from_rotation_z(-(e.number(10) as f32) * PI / 4.0)
                * Mat4::from_scale(Vec3::splat(0.5))
                * Mat4::from_rotation_y(PI);
            let paint = if glows { paint.bright() } else { paint };
            self.art.item(self.atlas, facts, item, View::Fixed, Situation::default(), place, paint, &mut self.scene.solid);
        }
    }

    fn painting(&mut self, e: &Entity, origin: Mat4, paint: Paint) {
        let entry = variant(self.game.registry("painting_variant"), Some(e.number(9)), "");
        let size = ["width", "height"].map(|key| entry.get(key).and_then(Nbt::float).unwrap_or(1.0) as f32 * 8.0);
        let Some(name) = entry.get("asset_id").and_then(Nbt::str).map(local) else { return };
        let side = if e.value(8).is_some() { e.number(8) } else { e.extra.into() };
        let place = origin * wall_turn(side);
        let front = self.art.texture(self.atlas, &format!("painting/{name}"));
        let back = self.art.texture(self.atlas, "painting/back");
        if let (Some(front), Some(back)) = (front, back) {
            slab(self.scene, place, [-size[0], -size[1], -0.5, size[0], size[1], 0.45], back, paint);
            let ends = [(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)];
            let uv = front.corners();
            self.scene.solid.quad(std::array::from_fn(|i| frost_render::Point {
                position: place.transform_point3(Vec3::new(ends[i].0 * size[0], ends[i].1 * size[1], 0.5) / 16.0),
                uv: uv[i],
                color: paint.color,
                light: paint.light,
                ..Default::default()
            }));
        }
    }

    fn lightning(&mut self, e: &Entity, at: Vec3) {
        let mut random = e.id as u32 ^ (e.age * 7919);
        let mut next = || {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 16 & 255) as f32 / 255.0 - 0.5
        };
        for _ in 0..3 {
            let mut from = at;
            for i in 0..16 {
                let to = at + Vec3::new(next() * i as f32 * 0.8, (i + 1) as f32 * 8.0, next() * i as f32 * 0.8);
                self.scene.glow.line(from, to, 0.012, [115, 115, 128, 200]);
                from = to;
            }
        }
    }

    fn flames(&mut self, e: &Entity, origin: Mat4) {
        let models = &self.art.look.models;
        let Some(fire) = self.art.look.table.find("fire") else { return };
        let Some(layer) = models.quads(fire, 0).next().map(|q| q.layer) else { return };
        let bounds = e.bounds();
        let (width, height) = ((bounds[3] - bounds[0]) as f32 * 1.4, (bounds[4] - bounds[1]) as f32);
        let turn = Mat4::from_rotation_y(PI - self.game.player.yaw.to_radians());
        let mut y = 0.0;
        let mut scale = 1.0;
        while y < height {
            let place = origin * turn * Mat4::from_translation(Vec3::new(0.0, y, 0.3 * width - y * 0.1));
            let w = width * 0.5 * scale;
            let ends = [(-w, 1.4 * width), (-w, 0.0), (w, 0.0), (w, 1.4 * width)];
            let uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
            self.scene.solid.quad(std::array::from_fn(|i| frost_render::Point {
                position: place.transform_point3(Vec3::new(ends[i].0, ends[i].1, 0.0)),
                uv: uv[i],
                color: [255; 4],
                flags: frost_render::BRIGHT,
                layer: u32::from(layer) + 1,
                ..Default::default()
            }));
            y += 0.45 * width;
            scale *= 0.9;
        }
    }

    /// A dark spot on the ground below.
    fn shadow(&mut self, e: &Entity, place: DVec3) {
        let radius = match e.kind.as_str() {
            "item" | "experience_orb" => 0.15,
            "end_crystal" | "falling_block" | "tnt" => 0.5,
            _ if e.is_living() => (e.bounds()[3] - e.bounds()[0]) as f32 * 0.65,
            _ if e.kind.ends_with("minecart") || e.kind.ends_with("boat") || e.kind.ends_with("raft") => 0.7,
            _ => return,
        };
        let distance = place.distance_squared(self.eyes);
        if distance > 32.0 * 32.0 || radius > 4.0 {
            return;
        }
        let Some(texture) = self.art.texture(self.atlas, "misc/shadow") else { return };
        let strength = 0.5 * (1.0 - distance as f32 / 1024.0);
        let r = f64::from(radius);
        let (low, high) = ((place - DVec3::splat(r)).floor().as_ivec3(), (place + DVec3::splat(r)).floor().as_ivec3());
        let table = &self.game.look.table;
        for x in low.x..=high.x {
            for z in low.z..=high.z {
                for y in (place.y.floor() as i32 - 2..=place.y.floor() as i32).rev() {
                    let state = self.game.map.block([x, y, z]).unwrap_or(0);
                    let Some(top) = table.collision(state).iter().map(|b| b[4]).max_by(f64::total_cmp) else { continue };
                    let ground = f64::from(y) + top;
                    let below = (place.y - ground) as f32;
                    if below < -0.01 {
                        continue;
                    }
                    let alpha = (strength - below * 0.25).max(0.0) * 0.9;
                    let level = f32::from(self.game.map.light([x, y + 1, z]).into_iter().max().unwrap_or(15)) / 15.0;
                    let color = [255, 255, 255, (alpha * level.max(0.3) * 255.0) as u8];
                    let (x1, x2) = (f64::from(x).max(place.x - r), f64::from(x + 1).min(place.x + r));
                    let (z1, z2) = (f64::from(z).max(place.z - r), f64::from(z + 1).min(place.z + r));
                    if x1 < x2 && z1 < z2 && color[3] > 4 {
                        let points = [(x1, z1), (x1, z2), (x2, z2), (x2, z1)].map(|(px, pz)| {
                            let uv = [(px - place.x) / r * 0.5 + 0.5, (pz - place.z) / r * 0.5 + 0.5].map(|v| v as f32);
                            frost_render::Point {
                                position: (DVec3::new(px, ground + 0.004, pz) - self.eyes).as_vec3(),
                                uv: crate::art::spot(texture, uv.map(|v| v * 0.999)),
                                color,
                                flags: frost_render::BRIGHT,
                                ..Default::default()
                            }
                        });
                        self.scene.translucent.quad(points);
                    }
                    break;
                }
            }
        }
    }

    fn motion<'a>(&self, e: &'a Entity) -> Motion<'a> {
        let partial = self.partial;
        let mix = |v: [f32; 2]| v[0] + (v[1] - v[0]) * partial;
        let body = between(e.body, partial);
        let head = between(e.head, partial);
        let turned = crate::entities::turn(body, head).to_radians();
        let hands = [&e.equipment[0], &e.equipment[1]];
        let name = |i: usize| hands[i].as_ref().map_or("", |i| self.game.facts.item(i.id).name.as_str());
        let using = e.number(8) & 1 != 0 && e.is_living();
        let off = e.number(8) & 2 != 0;
        let aggressive = e.number(15) & 4 != 0 && e.kind != "player";
        let bow = |n: &str| matches!(n, "bow" | "crossbow");
        let used = if off { name(1) } else { name(0) };
        let loaded = |i: &Item| i.component("charged_projectiles").is_some_and(|c| !c.list().is_empty());
        let height = match used {
            "trident" => 2.8,
            "spyglass" => 1.9,
            "goat_horn" => 1.5,
            _ => 0.0,
        };
        let moves = crate::poses::moves(e, mix(e.walked), mix(e.stride).min(1.0), partial);
        let moves = moves.into_iter().filter_map(|m| Some((self.art.animation(m.name)?, m))).collect();
        Motion {
            e,
            moves,
            partial,
            kind: &e.kind,
            walk: mix(e.walked),
            stride: mix(e.stride).min(1.0),
            age: e.age as f32 + partial,
            head: turned,
            pitch: mix(e.pitch).to_radians(),
            swing: e.swing.map(|(t, left)| (((t as f32 + partial) / 6.0).min(1.0), left)),
            sneaks: e.sneaking(),
            sits: e.vehicle.is_some(),
            swims: swims(e),
            glides: glides(e, partial),
            rowed: e.rowed.map(|r| r[0] + (r[1] - r[0]) * partial),
            reaches: matches!(e.kind.as_str(), "zombie" | "husk" | "drowned" | "frostbite" | "zombie_villager" | "giant"),
            holds: [hands[0].is_some(), hands[1].is_some()],
            aims: using && bow(used) || aggressive && bow(name(0)) || !using && hands[0].as_ref().is_some_and(loaded),
            lifts: (using && height > 0.0).then_some((off, height)),
            blocks: (using && used == "shield").then_some(off),
            on_ground: e.on_ground,
            event: ((e.event[0] as f32 + partial) / 10.0).min(1.0),
            wears: e.equipment[4].is_some(),
            openness: e.number(17) as f32 / 100.0,
            baby: e.is_baby(),
            stand: (e.kind == "armor_stand").then(|| {
                let rest = [[0.0; 3], [0.0; 3], [-10.0, 0.0, -10.0], [-15.0, 0.0, 10.0], [-1.0, 0.0, -1.0], [1.0, 0.0, 1.0]];
                std::array::from_fn(|i| e.floats(16 + i).unwrap_or(rest[i]))
            }),
        }
    }

    /// From the model, whose y points down and whose feet are at 24 sixteenths, to the world.
    fn stand(&self, e: &Entity, at: Vec3) -> Mat4 {
        let partial = self.partial;
        let origin = Mat4::from_translation(at);
        let (yaw, pitch) = (between(e.yaw, partial), between(e.pitch, partial));
        let kind = e.kind.as_str();
        if matches!(kind, "arrow" | "spectral_arrow" | "trident") {
            let look = Mat4::from_rotation_y((yaw - 90.0).to_radians()) * Mat4::from_rotation_z(pitch.to_radians());
            return if kind == "trident" {
                look_at(origin, look) * Mat4::from_rotation_z(FRAC_PI_2)
            } else {
                look_at(origin, look)
            };
        }
        if kind.ends_with("minecart") {
            let rock = (e.number(8) as f32 - partial).max(0.0);
            return origin
                * Mat4::from_translation(Vec3::Y * 0.375)
                * Mat4::from_rotation_y(-yaw.to_radians())
                * Mat4::from_rotation_x((rock.sin() * rock * e.number(10) as f32 / 10.0).to_radians())
                * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
        }
        if kind.ends_with("_boat") || kind.ends_with("_raft") {
            let rock = (e.number(8) as f32 - partial).max(0.0);
            return origin
                * Mat4::from_translation(Vec3::Y * 0.375)
                * Mat4::from_rotation_y((180.0 - yaw).to_radians())
                * Mat4::from_rotation_x((rock.sin() * rock * e.number(10) as f32 / 10.0 * e.number(9) as f32).to_radians())
                * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
                * Mat4::from_rotation_y(FRAC_PI_2);
        }
        let living = e.is_living();
        let body = if living { between(e.body, partial) } else { yaw };
        // Fangs bite to the side.
        let body = if kind == "evoker_fangs" { body + 90.0 } else { body };
        let mut place = origin * Mat4::from_rotation_y((180.0 - body).to_radians()) * crate::poses::whole(e, partial);
        if e.stance[0] == "sleeps"
            && let Some([x, y, z]) = e.block(14)
            && let Some(state) = self.game.map.block([x, y, z])
        {
            // On the back, with the head on the pillow.
            let way = match self.game.look.table.property(state, "facing") {
                Some("north") => -Vec3::Z,
                Some("south") => Vec3::Z,
                Some("west") => -Vec3::X,
                _ => Vec3::X,
            };
            let feet = at - way * (e.size[2] as f32 - 0.1);
            place =
                Mat4::from_cols(way.cross(Vec3::NEG_Y).extend(0.0), way.extend(0.0), Vec3::NEG_Y.extend(0.0), feet.extend(1.0));
        }
        if e.dying > 0 {
            let fall = ((e.dying as f32 + partial - 1.0) / 20.0 * 1.6).max(0.0).sqrt().min(1.0);
            place *= Mat4::from_rotation_z(fall * FRAC_PI_2);
        }
        if BIPEDS.contains(&kind) && swims(e) {
            // Whoever crawls lies flat, whoever swims points to where they look.
            let pitch = if e.flag(4) { between(e.pitch, partial).to_radians() } else { 0.0 };
            place *= Mat4::from_rotation_x(-FRAC_PI_2 - pitch) * Mat4::from_translation(Vec3::new(0.0, -0.9, 0.3));
        }
        let glides = glides(e, partial);
        if glides > 0.0 {
            place *= Mat4::from_rotation_x(-(90.0 + between(e.pitch, partial)).to_radians() * glides);
        }
        if e.is_living() && e.number(8) & 4 != 0 {
            place *= Mat4::from_rotation_x(-(90.0 + between(e.pitch, partial)).to_radians())
                * Mat4::from_rotation_y(-(e.age as f32 + partial) * 75_f32.to_radians());
        }
        if matches!(e.name(), Some("Dinnerbone" | "Grumm")) {
            place *= Mat4::from_translation(Vec3::Y * (e.size[1] as f32 + 0.1)) * Mat4::from_rotation_z(PI);
        }
        let size = match kind {
            "slime" | "magma_cube" => e.number(18).clamp(1, 127) as f32,
            "phantom" => 1.0 + 0.15 * e.number(16) as f32,
            "player" | "mannequin" => 0.9375,
            _ => 1.0,
        };
        let lift = if living { 1.501 } else { 1.5 };
        let lift = match kind {
            "squid" | "glow_squid" | "end_crystal" | "shulker_bullet" | "llama_spit" | "wither_skull" | "wind_charge"
            | "breeze_wind_charge" | "leash_knot" => {
                if kind.contains("squid") || kind == "end_crystal" {
                    1.5
                } else {
                    0.0
                }
            }
            _ => lift,
        };
        let size = size * e.scale as f32;
        let [wide, high] = if kind == "creeper" { crate::poses::swell(e, partial).0 } else { [1.0; 2] };
        place * Mat4::from_scale(Vec3::new(-size * wide, -size * high, size * wide)) * Mat4::from_translation(Vec3::Y * -lift)
    }

    fn living(&mut self, e: &Entity, at: Vec3, paint: Paint, invisible: bool) {
        let game = self.game;
        let facts = &game.facts;
        let root = self.stand(e, at);
        let motion = self.motion(e);
        if e.kind.ends_with("_boat") && !self.game.map.block(e.position.floor().as_ivec3().to_array()).is_some_and(|b| b == 0) {
            // No water inside.
            let corners = [[-14.0, -8.0], [14.0, -8.0], [14.0, 8.0], [-14.0, 8.0]];
            let white = Atlas::WHITE.corners();
            self.scene.mask.quad(std::array::from_fn(|i| frost_render::Point {
                position: root.transform_point3(Vec3::new(corners[i][0], -3.0, corners[i][1]) / 16.0),
                uv: white[i],
                color: [255; 4],
                ..Default::default()
            }));
        }
        let mut arms = [None, None];
        let mut head = None;
        let skin = skin(e, game, self.art);
        for (i, layer) in layers(e, game, facts, &skin).into_iter().enumerate() {
            let adult = || layer.model.replace("_baby", "");
            let Some(skeleton) = self.art.skeleton(&layer.model).or_else(|| self.art.skeleton(&adult())) else { continue };
            let mut places = skeleton.places(root, |bone, p| motion.pose(&bone.name, p));
            let hidden = skeleton.bones.iter().zip(&mut places).filter(|(b, _)| !shows(e, &b.name));
            hidden.for_each(|(_, place)| *place = Mat4::ZERO);
            if i == 0 {
                arms = ["right_arm", "left_arm"].map(|n| skeleton.find(n).map(|b| places[b]));
                head = skeleton.find("head").map(|b| places[b]);
            }
            let picture = self
                .art
                .texture(self.atlas, &layer.texture)
                .or_else(|| self.art.texture(self.atlas, &layer.texture.replace("_baby", "")));
            let Some(picture) = picture.filter(|_| !invisible) else { continue };
            let mut paint = paint.tinted(multiply(paint.color, layer.color));
            if layer.bright {
                paint = paint.bright();
            }
            let batch = if layer.translucent { &mut self.scene.translucent } else { &mut self.scene.solid };
            skeleton.draw(&places, picture, paint, batch);
            let white = if e.kind == "creeper" && i == 0 { crate::poses::swell(e, self.partial).1 } else { 0.0 };
            if white > 0.0 {
                let shine = paint.tinted([255, 255, 255, (white * 255.0) as u8]);
                let nearer = Mat4::from_scale(Vec3::splat(0.998));
                let places: Vec<Mat4> = places.iter().map(|p| nearer * *p).collect();
                skeleton.draw(&places, Atlas::WHITE, shine, &mut self.scene.translucent);
            }
        }
        if e.flower()
            && let (Some(arm), Some(poppy)) = (arms[0], game.look.table.find("poppy"))
        {
            let place = arm
                * Mat4::from_translation(Vec3::new(-0.7, 1.75, -0.3))
                * Mat4::from_rotation_x(FRAC_PI_2)
                * Mat4::from_scale(Vec3::new(0.7, -0.7, 0.7))
                * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5));
            self.art.block(poppy, place, paint, self.scene);
        }
        for slot in 2..8 {
            if let Some(item) = &e.equipment[slot] {
                self.clothes(e, slot, item, root, &motion, paint);
            }
        }
        if let (Some(item), Some(head)) = (&e.equipment[5], head)
            && facts.component(item, "equippable")["asset_id"].is_null()
        {
            let place = head * Mat4::from_translation(Vec3::Y * -0.25) * Mat4::from_scale(Vec3::new(0.625, -0.625, -0.625));
            self.art.item(self.atlas, facts, item, View::Head, Situation::default(), place, paint, &mut self.scene.solid);
        }
        let used = (e.used > 0).then_some(e.used as f32 + self.partial);
        for (slot, arm) in arms.into_iter().enumerate() {
            let (Some(item), Some(arm)) = (&e.equipment[slot], arm) else { continue };
            let left = slot == 1;
            let side = if left { -1.0 } else { 1.0 };
            let place = arm
                * Mat4::from_rotation_x(-FRAC_PI_2)
                * Mat4::from_rotation_y(PI)
                * Mat4::from_translation(Vec3::new(side / 16.0, 0.125, -0.625));
            let view = if left { View::ThirdPersonLeft } else { View::ThirdPersonRight };
            let how = Situation { used: used.filter(|_| left == (e.number(8) & 2 != 0)), ..Situation::default() };
            self.art.item(self.atlas, facts, item, view, how, place, paint, &mut self.scene.solid);
        }
        if e.kind.ends_with("minecart") {
            let custom = e.number(11);
            let block = match e.kind.as_str() {
                _ if custom > 0 => Some(custom as u16),
                "tnt_minecart" => game.look.table.find("tnt"),
                "hopper_minecart" => game.look.table.find("hopper"),
                "furnace_minecart" => game.look.table.find("furnace"),
                "spawner_minecart" => game.look.table.find("spawner"),
                "command_block_minecart" => game.look.table.find("command_block"),
                _ => None,
            };
            if let Some(state) = block {
                let place = root
                    * Mat4::from_scale(Vec3::new(-0.75, -0.75, 0.75))
                    * Mat4::from_translation(Vec3::new(-0.5, -0.125, -0.5));
                // It explodes 80 ticks after the server said that it burns.
                match e.since(70).filter(|_| e.kind == "tnt_minecart") {
                    Some(burning) => self.primed(state, 80 - i64::from(burning), place, paint),
                    None => self.art.block(state, place, paint, self.scene),
                }
            }
        }
        if let (Some(state), Some(arm)) =
            (e.value(16).filter(|_| e.kind == "enderman").and_then(Nbt::int).filter(|s| *s > 0), arms[0])
        {
            let _ = arm;
            let place =
                root * Mat4::from_translation(Vec3::new(-0.25, 0.75, -0.75)) * Mat4::from_scale(Vec3::new(0.5, -0.5, 0.5));
            self.art.block(state as u16, place, paint, self.scene);
        }
    }

    /// TNT that burns: it blinks, and grows at the end. `place` is that of the block's corner.
    fn primed(&mut self, state: u16, fuse: i64, place: Mat4, paint: Paint) {
        let grow = 1.0 + (1.0 - (fuse as f32 - self.partial) / 10.0).clamp(0.0, 1.0).powi(4) * 0.3;
        let place = place * Mat4::from_translation(Vec3::new(0.5, 0.0, 0.5)) * Mat4::from_scale(Vec3::splat(grow));
        self.art.block(state, place * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5)), paint, self.scene);
        if (fuse / 5) % 2 == 0 {
            let white = Paint { color: [255, 255, 255, 180], lamps: None, ..paint.bright() };
            cube(self.scene, place * Mat4::from_translation(Vec3::Y * 0.5), 0.501, Atlas::WHITE, white);
        }
    }

    /// Armour, saddles and carpets.
    fn clothes(&mut self, e: &Entity, slot: usize, item: &Item, root: Mat4, motion: &Motion, paint: Paint) {
        let facts = &self.game.facts;
        let Some(asset) = facts.component(item, "equippable")["asset_id"].as_str() else { return };
        let kind = match e.kind.as_str() {
            "mannequin" => "player",
            "trader_llama" => "llama",
            kind => kind,
        };
        let paint = if has_glint(facts, item) { paint.enchanted() } else { paint };
        let description = self.art.equipment(asset);
        let baby = if motion.baby { "_baby" } else { "" };
        let (form, model) = match slot {
            2 => (format!("humanoid{baby}"), format!("{kind}{baby}#boots")),
            3 => {
                (if motion.baby { "humanoid_baby".into() } else { "humanoid_leggings".into() }, format!("{kind}{baby}#leggings"))
            }
            4 if asset == "minecraft:elytra" => ("wings".to_owned(), format!("elytra{baby}#main")),
            4 => (format!("humanoid{baby}"), format!("{kind}{baby}#chestplate")),
            5 => (format!("humanoid{baby}"), format!("{kind}{baby}#helmet")),
            6 => match kind {
                "horse" => ("horse_body".to_owned(), "horse_armor#main".to_owned()),
                "skeleton_horse" | "zombie_horse" => ("horse_body".to_owned(), "undead_horse_armor#main".to_owned()),
                "llama" => ("llama_body".to_owned(), format!("llama{baby}#decor")),
                "nautilus" | "zombie_nautilus" => ("nautilus_body".to_owned(), "nautilus_armor#main".to_owned()),
                "happy_ghast" => ("happy_ghast_body".to_owned(), format!("happy_ghast{baby}_harness#main")),
                _ => (format!("{kind}_body"), format!("{kind}_armor#main")),
            },
            _ => (format!("{kind}_saddle"), format!("{kind}#saddle")),
        };
        for layer in description["layers"][&form].as_array().into_iter().flatten() {
            let Some(name) = layer["texture"].as_str().map(local) else { continue };
            let dyed = item.component("dyed_color").and_then(Nbt::int);
            let color = match &layer["dyeable"] {
                serde_json::Value::Null => [255; 4],
                dyeable => match dyed.or(dyeable["color_when_undyed"].as_i64()) {
                    Some(color) => rgb(color),
                    None => continue,
                },
            };
            let mut file = format!("entity/equipment/{form}/{name}");
            if layer["use_player_texture"] == true {
                let skin = skin(e, self.game, self.art);
                file = skin.wings.or(skin.cape.filter(|_| shows(e, "cape"))).unwrap_or(file);
            }
            let (Some(skeleton), Some(picture)) = (self.art.skeleton(&model), self.art.texture(self.atlas, &file)) else {
                continue;
            };
            let places = skeleton.places(root, |bone, p| {
                if slot == 4 && form == "wings" {
                    p[2] += 2.0;
                }
                motion.pose(&bone.name, p);
            });
            skeleton.draw(&places, picture, paint.tinted(multiply(paint.color, color)), &mut self.scene.solid);
        }
        let Some((metal, palette, pattern)) = self.art.named.trim(item) else { return };
        // On armour of the same metal another shade is used.
        let other = description["trim_overrides"].as_array().into_iter().flatten().find(|o| o["when"]["material"] == *metal);
        let other = other.and_then(|o| o["palette"].as_str()).map(local);
        // Older versions note that at the material, and only for its own armour.
        let darker = format!("{palette}_darker");
        let old = (frost_net::before(frost_net::V26_3) && local(asset) == local(&metal)).then_some(darker.as_str());
        let palette = other.or(old).unwrap_or(&palette);
        let picture = self.art.trim(self.atlas, &format!("trims/entity/{form}/{pattern}"), palette);
        if let (Some(skeleton), Some(picture)) = (self.art.skeleton(&model), picture) {
            let places = skeleton.places(root, |bone, p| motion.pose(&bone.name, p));
            skeleton.draw(&places, picture, paint, &mut self.scene.solid);
        }
    }
}

fn look_at(origin: Mat4, look: Mat4) -> Mat4 {
    origin * look
}

/// Turns something flat with its front to the south so that it hangs on a wall and faces `side`.
fn wall_turn(side: i64) -> Mat4 {
    match side {
        0 => Mat4::from_rotation_x(FRAC_PI_2),
        1 => Mat4::from_rotation_x(-FRAC_PI_2),
        2 => Mat4::from_rotation_y(PI),
        4 => Mat4::from_rotation_y(-FRAC_PI_2),
        5 => Mat4::from_rotation_y(FRAC_PI_2),
        _ => Mat4::IDENTITY,
    }
}

/// A box in sixteenths of a block. Each side shows as much of the texture as it is large.
fn slab(scene: &mut Scene, place: Mat4, [x1, y1, z1, x2, y2, z2]: [f32; 6], texture: frost_render::Rect, paint: Paint) {
    let sides = [
        ([(x1, y2, z2), (x1, y1, z2), (x2, y1, z2), (x2, y2, z2)], [x2 - x1, y2 - y1]),
        ([(x2, y2, z1), (x2, y1, z1), (x1, y1, z1), (x1, y2, z1)], [x2 - x1, y2 - y1]),
        ([(x1, y2, z1), (x1, y1, z1), (x1, y1, z2), (x1, y2, z2)], [z2 - z1, y2 - y1]),
        ([(x2, y2, z2), (x2, y1, z2), (x2, y1, z1), (x2, y2, z1)], [z2 - z1, y2 - y1]),
        ([(x1, y2, z1), (x1, y2, z2), (x2, y2, z2), (x2, y2, z1)], [x2 - x1, z2 - z1]),
        ([(x1, y1, z2), (x1, y1, z1), (x2, y1, z1), (x2, y1, z2)], [x2 - x1, z2 - z1]),
    ];
    for (corners, [width, height]) in sides {
        let middle = [(texture.width - width.min(texture.width)) / 2.0, (texture.height - height.min(texture.height)) / 2.0];
        let uv = texture.part(middle[0], middle[1], width.min(texture.width), height.min(texture.height)).corners();
        scene.solid.quad(std::array::from_fn(|i| frost_render::Point {
            position: place.transform_point3(Vec3::from(corners[i]) / 16.0),
            uv: uv[i],
            color: paint.color,
            light: paint.light,
            flags: paint.flags,
            hurt: paint.hurt,
            layer: 0,
        }));
    }
}

fn cube(scene: &mut Scene, place: Mat4, half: f32, texture: frost_render::Rect, paint: Paint) {
    for turn in [
        Mat4::IDENTITY,
        Mat4::from_rotation_y(PI),
        Mat4::from_rotation_y(FRAC_PI_2),
        Mat4::from_rotation_y(-FRAC_PI_2),
        Mat4::from_rotation_x(FRAC_PI_2),
        Mat4::from_rotation_x(-FRAC_PI_2),
    ] {
        let ends = [(-half, half), (-half, -half), (half, -half), (half, half)];
        scene.translucent.quad(ends.map(|(x, y)| frost_render::Point {
            position: (place * turn).transform_point3(Vec3::new(x, y, half)),
            uv: [texture.x, texture.y],
            color: paint.color,
            flags: paint.flags,
            ..Default::default()
        }));
    }
}

/// Only the right arm, whose shoulder is at the origin and whose hand is along y.
pub fn own_arm(stage: &mut Stage, place: Mat4, paint: Paint) {
    let skin = skin(&stage.game.me, stage.game, stage.art);
    let layers = layers(&stage.game.me, stage.game, &stage.game.facts, &skin);
    let Some(layer) = layers.first() else { return };
    let (Some(skeleton), Some(picture)) = (stage.art.skeleton(&layer.model), stage.art.texture(stage.atlas, &layer.texture))
    else {
        return;
    };
    let arm = skeleton.find("right_arm");
    let rest = skeleton.places(Mat4::IDENTITY, |_, _| {});
    let Some(own) = arm.map(|a| rest[a].inverse()) else { return };
    // Everything else shrinks to nothing.
    let places: Vec<Mat4> = skeleton
        .bones
        .iter()
        .zip(&rest)
        .map(|(bone, rest)| {
            let part = matches!(bone.name.as_str(), "right_arm" | "right_sleeve") && shows(&stage.game.me, &bone.name);
            if part { place * own * *rest } else { Mat4::ZERO }
        })
        .collect();
    skeleton.draw(&places, picture, paint, &mut stage.scene.hand);
}

/// A flat area with four corners from the upper left on.
fn surface(scene: &mut Scene, place: Mat4, corners: [[f32; 2]; 4], texture: Rect, paint: Paint) {
    let uv = texture.corners();
    scene.translucent.quad(std::array::from_fn(|i| frost_render::Point {
        position: place.transform_point3(Vec3::new(corners[i][0], corners[i][1], 0.0)),
        uv: uv[i],
        color: paint.color,
        light: paint.light,
        flags: paint.flags,
        ..Default::default()
    }));
}

#[allow(clippy::too_many_arguments)]
fn write(
    words: &Words,
    art: &mut Art,
    atlas: &mut Atlas,
    scene: &mut Scene,
    place: Mat4,
    line: &[Span],
    paint: Paint,
    tick: u64,
    dark: bool,
) {
    words.draw(line, paint.color, tick, |corners, picture, color| {
        let texture = match picture {
            Some((sheet, part)) => art.letters(atlas, sheet).map(|s| s.part(part[0], part[1], part[2], part[3])),
            None => Some(Atlas::WHITE),
        };
        let [r, g, b, a] = color;
        let color = if dark { [r / 4, g / 4, b / 4, a] } else { color };
        if let Some(texture) = texture {
            surface(scene, place, corners, texture, paint.tinted(color));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variant_that_is_not_mentioned_is_the_usual_one() {
        let registry = [("minecraft:cold".to_owned(), Nbt::Int(1)), ("minecraft:temperate".to_owned(), Nbt::Int(2))];
        let of = |told| variant(&registry, told, "temperate").int();
        assert_eq!([of(None), of(Some(0)), of(Some(1)), of(Some(7)), of(Some(-1))], [Some(2), Some(1), Some(2), None, None]);
    }
}
