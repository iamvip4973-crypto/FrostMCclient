//! Blows, arrows, explosions, and the experience that comes of them.

use frost_net::{Item, Nbt, Writer};
use frost_physics::look;
use frost_world::Fluid;
use glam::DVec3;

use super::creatures::is_solid;
use super::survive::{Harm, SEEN};
use super::{World, chunk_of, middle};
use crate::bag::{HOTBAR, OFF_HAND};
use crate::grow::{chance, upto};
use crate::land::random::Random;

pub struct Arrow {
    id: i32,
    position: DVec3,
    velocity: DVec3,
    /// Harm for each block per tick.
    force: f64,
    push: f64,
    burns: bool,
    critical: bool,
    /// Who shot it: 1 is the player.
    by: i32,
    /// Whether the player can take it.
    taken: bool,
    stuck: bool,
    age: i32,
    pub shown: bool,
}

/// How much experience a level takes.
pub fn needed(level: i32) -> i32 {
    match level {
        ..=14 => 2 * level + 7,
        15..=29 => 5 * level - 38,
        _ => 9 * level - 158,
    }
}

/// What a mined block gives, at least and at most.
fn lesson(block: &str) -> Option<[i32; 2]> {
    Some(match block.trim_start_matches("deepslate_") {
        "coal_ore" => [0, 2],
        "diamond_ore" | "emerald_ore" => [3, 7],
        "lapis_ore" | "nether_quartz_ore" => [2, 5],
        "redstone_ore" => [1, 5],
        "nether_gold_ore" => [0, 1],
        "spawner" => [15, 43],
        "sculk" => [1, 1],
        _ => return None,
    })
}

/// Where a line meets a box, as a part of its length.
fn meets(from: DVec3, step: DVec3, area: &frost_world::Aabb) -> Option<f64> {
    let (mut first, mut last) = (0.0_f64, 1.0_f64);
    for i in 0..3 {
        if step[i].abs() < 1e-9 {
            if from[i] < area[i] || from[i] > area[i + 3] {
                return None;
            }
            continue;
        }
        let (a, b) = ((area[i] - from[i]) / step[i], (area[i + 3] - from[i]) / step[i]);
        (first, last) = (first.max(a.min(b)), last.min(a.max(b)));
    }
    (first <= last).then_some(first)
}

fn wider(area: frost_world::Aabb, by: f64) -> frost_world::Aabb {
    std::array::from_fn(|i| if i < 3 { area[i] - by } else { area[i] + by })
}

impl World {
    fn own_box(&self) -> Option<frost_world::Aabb> {
        let p = self.player.as_ref()?.position;
        Some([p[0] - 0.3, p[1], p[2] - 0.3, p[0] + 0.3, p[1] + 1.8, p[2] + 0.3])
    }

    /// The player hits a creature.
    pub(super) fn attack(&mut self, id: i32) {
        let ticks = self.ticks;
        let Some(i) = self.creatures.iter().position(|c| c.id == id && c.alive()) else { return };
        let Some(player) = self.player.as_mut().filter(|p| p.body.health > 0.0) else { return };
        if self.mode == super::SPECTATOR {
            return;
        }
        let place = DVec3::from(player.position);
        let eyes = place + DVec3::Y * player.eyes();
        let area = self.creatures[i].body.bounds();
        let nearest = eyes.clamp(DVec3::new(area[0], area[1], area[2]), DVec3::new(area[3], area[4], area[5]));
        // Both have moved on since the click.
        if nearest.distance(eyes) > if self.mode == super::CREATIVE { 6.5 } else { 4.5 } {
            return;
        }
        let slot = HOTBAR + player.slot;
        let held = player.items[slot].clone();
        let changes = |what: &str| -> f64 {
            let own = held.as_ref().map(|h| self.facts.component(h.id, "attribute_modifiers"));
            let own = own.and_then(|a| a.as_array()).into_iter().flatten().filter(|a| a["type"] == what);
            own.filter_map(|a| a["amount"].as_f64()).sum()
        };
        let level = |name: &str| held.as_ref().map_or(0, |h| self.facts.enchantment(h, name));
        let kind = self.kinds.species[self.creatures[i].species].name.clone();
        let is = |tag: &str| self.facts.tagged("entity_type", tag, &kind);
        let pause = 20.0 / (4.0 + changes("minecraft:attack_speed")).max(0.1);
        let ready = (((ticks - player.struck) as f64 + 0.5) / pause).clamp(0.0, 1.0);
        player.struck = ticks;
        let mut much = (1.0 + changes("minecraft:attack_damage")) * (0.2 + ready * ready * 0.8);
        let falls = player.body.fallen > 0.0 && !player.on_ground && !player.sprinting && !player.flying;
        let strong = ready > 0.9;
        let critical = strong && falls;
        if critical {
            much *= 1.5;
        }
        let mut more = f64::from(level("sharpness"));
        more = if more > 0.0 { more * 0.5 + 0.5 } else { 0.0 };
        if is("sensitive_to_smite") {
            more += 2.5 * f64::from(level("smite"));
        }
        if is("sensitive_to_bane_of_arthropods") {
            more += 2.5 * f64::from(level("bane_of_arthropods"));
        }
        much += more * ready;
        let runs = strong && player.sprinting;
        let push = 0.4 + 0.5 * f64::from(level("knockback")) + if runs { 0.5 } else { 0.0 };
        player.body.tired += 0.1;
        let sweeps = strong && !critical && !runs && player.on_ground;
        let sword = held.as_ref().and_then(|h| self.facts.name("item", h.id)).is_some_and(|n| n.ends_with("_sword"));
        let (burns, at) = (level("fire_aspect"), self.creatures[i].body.position);
        let wear = held.as_ref().map(|h| self.facts.component(h.id, "weapon")).filter(|w| w.is_object());
        let wear = wear.map_or(0, |w| w["item_damage_per_attack"].as_i64().unwrap_or(1) as i32);
        if !self.strike(i, Harm::Blow, much as f32, Some((place, push))) {
            return;
        }
        self.creatures[i].burning = self.creatures[i].burning.max(burns * 80);
        if sweeps && sword {
            let near = |c: &super::Creature| {
                let by = (c.body.position - at).abs();
                c.id != id && by.x < 1.5 && by.z < 1.5 && by.y < 0.75 && c.body.position.distance(place) < 3.0
            };
            let others: Vec<usize> = (0..self.creatures.len()).filter(|o| near(&self.creatures[*o])).collect();
            for other in others {
                self.strike(other, Harm::Blow, 1.0, Some((place, 0.4)));
            }
            self.noise_as("entity.player.attack.sweep", place.into(), 1.0, 7);
        } else {
            let sound = if critical {
                "crit"
            } else if strong {
                "strong"
            } else {
                "weak"
            };
            self.noise_as(&format!("entity.player.attack.{sound}"), place.into(), 1.0, 7);
        }
        if critical && let Some(player) = &self.player {
            player.send(&Writer::packet(3).var(id).u8(4));
        }
        self.wear(slot, wear);
    }

    /// A creature or its arrow hits the player. `from` is where it came from. `false` if a shield was in the way.
    pub(super) fn bite(&mut self, much: f32, from: DVec3, push: f64) -> bool {
        let much = match self.difficulty {
            0 => return true,
            1 => (much / 2.0 + 1.0).min(much),
            2 => much,
            _ => much * 1.5,
        };
        let ticks = self.ticks;
        let survives = self.survives();
        let Some(player) = self.player.as_ref().filter(|p| survives && p.body.health > 0.0) else { return true };
        let place = DVec3::from(player.position);
        let way = place - from;
        let flat = DVec3::new(way.x, 0.0, way.z).normalize_or_zero();
        let raised = player.using.filter(|u| !self.facts.component(u.1, "blocks_attacks").is_null());
        if let Some((slot, ..)) = raised.filter(|_| ticks >= player.since + 5 && look(player.yaw, 0.0).dot(-flat) > 0.0) {
            player.send(&Writer::packet(35).raw(&1_i32.to_be_bytes()).u8(29));
            if much >= 3.0 {
                self.wear(slot, 1 + much as i32);
            }
            return false;
        }
        let health = player.body.health;
        self.hurt(Harm::Blow, much);
        let Some(player) = self.player.as_mut().filter(|p| p.body.health < health) else { return true };
        let v = player.velocity;
        let up = if player.on_ground { (v.y / 2.0 + push).min(0.4) } else { v.y };
        let to = DVec3::new(v.x / 2.0, up, v.z / 2.0) + flat * push;
        player.send(&Writer::packet(104).var(1).packed_vec3(to.into()));
        true
    }

    // ---- Arrows

    /// A creature shoots at the player.
    pub(super) fn shoot(&mut self, i: usize) {
        let Some(player) = &self.player else { return };
        let (c, target) = (&self.creatures[i], DVec3::from(player.position) + DVec3::Y * 0.6);
        let from = c.eyes(&self.kinds.species[c.species]) - DVec3::Y * 0.1;
        let (id, way) = (c.id, target - from);
        // Higher for what is further away.
        let way = way + DVec3::Y * way.x.hypot(way.z) * 0.2;
        let hard = f64::from(self.difficulty);
        let force = 2.0 + hard * 0.11 + (self.ways.random.double() - self.ways.random.double()) * 0.57;
        self.loose(from, way, 1.6, 14.0 - 4.0 * hard, Arrow { force, by: id, ..Arrow::new() });
        self.noise_as("entity.skeleton.shoot", from.into(), 1.0, 5);
    }

    fn loose(&mut self, from: DVec3, way: DVec3, speed: f64, stray: f64, arrow: Arrow) {
        self.last_id = self.last_id.wrapping_add(1).max(2);
        let mut off = || (self.ways.random.double() - self.ways.random.double()) * 0.0172 * stray;
        let velocity = (way.normalize_or_zero() + DVec3::new(off(), off(), off())) * speed;
        self.arrows.push(Arrow { id: self.last_id, position: from, velocity, ..arrow });
    }

    /// An arrow out of a dispenser.
    pub(super) fn launch(&mut self, from: DVec3, way: DVec3) {
        self.loose(from, way, 1.1, 6.0, Arrow { taken: true, ..Arrow::new() });
    }

    /// The player lets go of what was drawn.
    pub(super) fn let_go(&mut self) {
        let creative = self.mode == super::CREATIVE;
        let ticks = self.ticks;
        let Some(player) = &mut self.player else { return };
        let Some((slot, id, _)) = player.using.take() else { return };
        if self.facts.name("item", id) != Some("bow") {
            return;
        }
        let time = (ticks - player.since) as f64 / 20.0;
        let power = ((time * time + time * 2.0) / 3.0).min(1.0);
        let Some(bow) = player.items[slot].clone().filter(|_| power >= 0.1) else { return };
        let is_arrow = |i: &Option<Item>| i.as_ref().is_some_and(|i| self.facts.name("item", i.id) == Some("arrow"));
        let quiver = [OFF_HAND].into_iter().chain(HOTBAR..HOTBAR + 9).chain(9..HOTBAR).find(|s| is_arrow(&player.items[*s]));
        if quiver.is_none() && !creative {
            return;
        }
        let level = |name: &str| self.facts.enchantment(&bow, name);
        let (strong, endless) = (level("power"), level("infinity") > 0);
        let arrow = Arrow {
            force: 2.0 + if strong > 0 { f64::from(strong) * 0.5 + 0.5 } else { 0.0 },
            push: 0.6 * f64::from(level("punch")),
            burns: level("flame") > 0,
            critical: power >= 1.0,
            by: 1,
            taken: !endless && !creative,
            ..Arrow::new()
        };
        let from = DVec3::from(player.position) + DVec3::Y * (player.eyes() - 0.1);
        let way = look(player.yaw, player.pitch);
        self.loose(from, way, power * 3.0, 1.0, arrow);
        self.noise_as("entity.arrow.shoot", from.into(), 1.0, 7);
        self.wear(slot, 1);
        if let Some(quiver) = quiver.filter(|_| !endless) {
            self.spend(quiver, None);
        }
    }

    /// One tick of all arrows.
    pub(super) fn fly_arrows(&mut self) {
        let mut arrows = std::mem::take(&mut self.arrows);
        let mut gone = Vec::new();
        arrows.retain_mut(|arrow| {
            let stays = self.fly_arrow(arrow);
            if !stays && arrow.shown {
                gone.push(arrow.id);
            }
            stays
        });
        // Those that somebody has shot meanwhile.
        arrows.append(&mut self.arrows);
        self.arrows = arrows;
        let (Some(player), Some(kind)) = (&self.player, self.facts.number("entity_type", "arrow")) else { return };
        if !gone.is_empty() {
            player.send(&gone.iter().fold(Writer::packet(79).var(gone.len() as i32), |p, id| p.var(*id)));
        }
        for arrow in &mut self.arrows {
            let near = arrow.position.distance_squared(player.position.into()) < SEEN
                && player.sent.contains(&chunk_of(arrow.position.into()));
            if near && !arrow.shown {
                let mut own = [2; 16];
                own[..4].copy_from_slice(&arrow.id.to_be_bytes());
                let v = arrow.velocity;
                let turn = |v: f64| (v.to_degrees() / 360.0 * 256.0).floor() as i32 as u8;
                let packet = Writer::packet(1).var(arrow.id).raw(&own).var(kind).vec3(arrow.position.into());
                let packet = packet.packed_vec3(v.into()).u8(turn(v.y.atan2(v.x.hypot(v.z)))).u8(turn(v.x.atan2(v.z)));
                player.send(&packet.u8(0).var(arrow.by + 1));
                player.send(&arrow.data());
            } else if !near && arrow.shown {
                player.send(&Writer::packet(79).var(1).var(arrow.id));
            }
            arrow.shown = near;
        }
    }

    /// Moves one arrow. `false` if it is gone.
    fn fly_arrow(&mut self, arrow: &mut Arrow) -> bool {
        arrow.age += 1;
        let here = arrow.position.floor().as_ivec3().to_array();
        if self.map.block(here).is_none() || arrow.age > 1200 || arrow.position.y < f64::from(self.map.min_section * 16 - 64) {
            return false;
        }
        if arrow.stuck {
            if arrow.age % 10 == 0 && !is_solid(self, arrow.position) {
                (arrow.stuck, arrow.velocity) = (false, DVec3::ZERO);
                self.tell_arrow(arrow);
            }
            let near = self.own_box().is_some_and(|b| meets(arrow.position, DVec3::ZERO, &wider(b, 1.0)).is_some());
            let alive = self.player.as_ref().is_some_and(|p| p.body.health > 0.0);
            if arrow.taken && near && alive && self.mode != super::SPECTATOR {
                let Some(item) = self.facts.item("arrow", 1) else { return false };
                if let Some(player) = self.player.as_ref().filter(|_| arrow.shown) {
                    player.send(&Writer::packet(128).var(arrow.id).var(1).var(1));
                }
                self.throw(item, arrow.position.into(), [0.0; 3], 0);
                return false;
            }
            return true;
        }
        let step = arrow.velocity;
        let parts = (step.length() * 10.0).ceil().max(1.0) as i32;
        let wall = (1..=parts).map(|i| f64::from(i) / f64::from(parts)).find(|t| is_solid(self, arrow.position + step * *t));
        let speed = step.length();
        let mut hit: Option<(f64, Option<usize>)> = None;
        let mut try_box = |area: frost_world::Aabb, who: Option<usize>| {
            if let Some(t) = meets(arrow.position, step, &wider(area, 0.3)).filter(|t| wall.is_none_or(|w| *t < w))
                && hit.is_none_or(|h| t < h.0)
            {
                hit = Some((t, who));
            }
        };
        // It leaves the one who shot it first.
        for (i, c) in self.creatures.iter().enumerate().filter(|(_, c)| c.alive() && (c.id != arrow.by || arrow.age > 5)) {
            try_box(c.body.bounds(), Some(i));
        }
        if arrow.by != 1 || arrow.age > 5 {
            self.own_box().filter(|_| self.survives()).into_iter().for_each(|b| try_box(b, None));
        }
        if let Some((_, who)) = hit {
            let mut much = (speed * arrow.force).ceil();
            if arrow.critical {
                much += f64::from(upto(&mut self.ways.random, much as i32 / 2 + 1));
            }
            let from = arrow.position - step;
            let hurt = match who {
                Some(i) => {
                    let by = (arrow.by == 1).then_some((from, 0.4 + arrow.push));
                    let hurt = self.strike(i, Harm::Blow, much as f32, by);
                    if hurt && arrow.burns {
                        self.creatures[i].burning = self.creatures[i].burning.max(100);
                    }
                    hurt
                }
                None => self.bite(much as f32, from, 0.4),
            };
            if hurt {
                self.noise_as("entity.arrow.hit", arrow.position.into(), 1.0, 6);
                return false;
            }
            arrow.velocity *= -0.1;
            self.tell_arrow(arrow);
            return true;
        }
        if let Some(t) = wall {
            arrow.position += step * t;
            (arrow.stuck, arrow.critical) = (true, false);
            arrow.velocity = DVec3::ZERO;
            self.tell_arrow(arrow);
            self.noise_as("entity.arrow.hit", arrow.position.into(), 1.0, 6);
            return true;
        }
        arrow.position += step;
        arrow.velocity *= if self.fluid(arrow.position) == Fluid::Water { 0.6 } else { 0.99 };
        arrow.velocity.y -= 0.05;
        true
    }

    fn tell_arrow(&self, arrow: &Arrow) {
        if let Some(player) = self.player.as_ref().filter(|_| arrow.shown) {
            let v = arrow.velocity;
            let packet = Writer::packet(36).var(arrow.id).var(0).vec3(arrow.position.into());
            if v != DVec3::ZERO {
                let packet = packet.f32(v.x.atan2(v.z).to_degrees() as f32).f32(v.y.atan2(v.x.hypot(v.z)).to_degrees() as f32);
                player.send(&packet.f32(0.0).bool(false));
            }
            player.send(&Writer::packet(104).var(arrow.id).packed_vec3(v.into()));
            player.send(&arrow.data());
        }
    }

    // ---- Explosions

    /// As Minecraft's wiki describes it: from the middle go 1352 rays, each as far as the blocks let it.
    /// Those of monsters leave only a part of the blocks, that of TNT `all`.
    pub(super) fn explode(&mut self, center: DVec3, power: f64, all: bool) {
        let mut random = std::mem::replace(&mut self.ways.random, Random::new(0));
        let mut found = std::collections::HashSet::new();
        for i in 0..16 * 16 * 16 {
            let at = [i & 15, i >> 4 & 15, i >> 8];
            if !at.iter().any(|v| *v == 0 || *v == 15) {
                continue;
            }
            let way = DVec3::from(at.map(|v| f64::from(v) / 7.5 - 1.0)).normalize();
            let mut left = power * (0.7 + 0.6 * random.double());
            let mut place = center;
            while left > 0.0 {
                let pos = place.floor().as_ivec3().to_array();
                let state = self.map.block(pos).unwrap_or(0);
                if state != 0 {
                    let kind = self.facts.table.state(state).block;
                    let holds = f64::from(self.kinds.resistance.get(usize::from(kind)).copied().unwrap_or(0.0));
                    left -= (holds + 0.3) * 0.3;
                    if left > 0.0 && self.facts.table.state(state).fluid == Fluid::None {
                        found.insert(pos);
                    }
                }
                place += way * 0.3;
                left -= 0.225;
            }
        }
        // Everything alive that is near, and how much of it nothing covers.
        let harm = |world: &Self, area: frost_world::Aabb| {
            let feet = DVec3::new((area[0] + area[3]) / 2.0, area[1], (area[2] + area[5]) / 2.0);
            let far = feet.distance(center) / (power * 2.0);
            let points = (0..27).map(|i| {
                let part = [i % 3, i / 3 % 3, i / 9].map(|v| f64::from(v) / 2.0);
                DVec3::from(std::array::from_fn(|k| area[k] + (area[k + 3] - area[k]) * part[k]))
            });
            let open = points.filter(|p| super::creatures::is_clear(world, *p, center)).count() as f64 / 27.0;
            let much = (1.0 - far).max(0.0) * open;
            (much > 0.0).then(|| ((much * much + much) / 2.0 * 7.0 * power * 2.0 + 1.0, much))
        };
        let hits: Vec<_> = self.creatures.iter().map(|c| harm(self, c.body.bounds()).filter(|_| c.alive())).collect();
        let own = self.own_box().and_then(|b| harm(self, b));
        let others: Vec<_> = self.primed.iter().map(|t| harm(self, t.area())).collect();
        for (one, hit) in self.primed.iter_mut().zip(others) {
            if let Some((_, push)) = hit {
                let middle = (DVec3::from_slice(&one.area()[..3]) + DVec3::from_slice(&one.area()[3..])) / 2.0;
                one.throw((middle - center).normalize_or_zero() * push);
            }
        }
        for (i, hit) in hits.into_iter().enumerate() {
            if let Some((much, push)) = hit {
                self.ways.random = random.clone();
                let _ = random.long();
                self.strike(i, Harm::Blow, much as f32, None);
                let c = &mut self.creatures[i];
                c.body.velocity += (c.body.position - center).normalize_or_zero() * push;
            }
        }
        if let Some((much, push)) = own {
            self.bite(much as f32, center, push);
        }
        let blocks: Vec<_> = found.into_iter().map(|p| (p, self.map.block(p).unwrap_or(0))).collect();
        let (lit, rest): (Vec<_>, Vec<_>) = blocks.iter().copied().partition(|b| self.facts.table.block(b.1).name == "tnt");
        let drops = self.drops_of(&rest, false);
        self.change(&blocks.iter().map(|b| (b.0, 0)).collect::<Vec<_>>());
        for (mut item, pos) in drops {
            // The larger the explosion, the less is left.
            item.count = (0..item.count).filter(|_| all || chance(&mut random, 1.0 / power as f32)).count() as i32;
            if item.count > 0 {
                self.spill(item, pos);
            }
        }
        self.ways.random = random;
        for (pos, _) in lit {
            let ticks = 10 + self.ways.random.below(20) as i32;
            self.kindle(pos, ticks);
        }
        let kind = |list: &str, name: &str| self.facts.number(list, name).unwrap_or(0);
        if let Some(player) = &self.player {
            let packet = Writer::packet(37).vec3(center.into()).f32(power as f32).raw(&(blocks.len() as i32).to_be_bytes());
            let packet = packet.bool(true).var(kind("particle_type", "explosion_emitter"));
            player.send(&packet.bool(true).var(kind("sound_event", "entity.generic.explode") + 1).var(0));
        }
    }

    // ---- Experience

    /// Leaves experience at a place.
    pub(super) fn reward(&mut self, mut worth: i32, at: DVec3) {
        while worth > 0 {
            // The sizes that Minecraft's orbs have.
            let sizes = [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1];
            let part = sizes.into_iter().find(|s| *s <= worth).unwrap_or(1);
            worth -= part;
            let mut near = |size: f64| (self.ways.random.double() - 0.5) * size;
            let velocity = [near(0.4), 0.2 + near(0.2), near(0.4)];
            self.throw(Item { count: 1, ..Item::default() }, at.into(), velocity, 2);
            if let Some(orb) = self.lying.last_mut() {
                orb.worth = part;
            }
        }
    }

    /// What mining a block teaches.
    pub(super) fn learn(&mut self, block: &str, pos: [i32; 3]) {
        if let Some([least, most]) = lesson(block) {
            let worth = least + upto(&mut self.ways.random, most - least);
            self.reward(worth, DVec3::from(middle(pos)) + DVec3::Y * 0.5);
        }
    }

    /// Something drops where a creature is.
    pub(super) fn scatter(&mut self, item: Item, at: DVec3) {
        let mut near = |size: f64| (self.ways.random.double() - 0.5) * size;
        let velocity = [near(0.2), 0.2, near(0.2)];
        self.throw(item, at.into(), velocity, 10);
    }
}

impl Arrow {
    fn new() -> Self {
        Self {
            id: 0,
            position: DVec3::ZERO,
            velocity: DVec3::ZERO,
            force: 2.0,
            push: 0.0,
            burns: false,
            critical: false,
            by: 0,
            taken: false,
            stuck: false,
            age: 0,
            shown: false,
        }
    }

    fn data(&self) -> Writer {
        let packet = Writer::packet(102).var(self.id).u8(0).var(0).u8(self.burns.into());
        packet.u8(8).var(0).u8(self.critical.into()).u8(10).var(8).bool(self.stuck).u8(255)
    }
}

impl super::survive::Body {
    /// Learns something.
    pub fn earn(&mut self, worth: i32) {
        self.earned += worth;
        while self.earned >= needed(self.level) {
            self.earned -= needed(self.level);
            self.level += 1;
        }
    }

    pub fn show_level(&self) -> Writer {
        Writer::packet(106).f32(self.earned as f32 / needed(self.level) as f32).var(self.level).var(0)
    }

    pub fn read_level(nbt: &Nbt) -> [i32; 2] {
        let int = |key: &str| nbt.get(key).and_then(Nbt::int).unwrap_or(0) as i32;
        let level = int("level").clamp(0, 1_000_000);
        [level, int("earned").clamp(0, needed(level) - 1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_take_more_and_more() {
        // Minecraft's wiki: 30 levels are 1395 points.
        assert_eq!((0..30).map(needed).sum::<i32>(), 1395);
        let mut body = super::super::survive::Body::default();
        body.earn(1395);
        assert_eq!((body.level, body.earned), (30, 0));
    }

    #[test]
    fn an_arrow_meets_what_is_in_its_way() {
        let area = [2.0, 0.0, -0.5, 3.0, 2.0, 0.5];
        assert_eq!(meets(DVec3::Y, DVec3::X * 4.0, &area), Some(0.5));
        assert_eq!(meets(DVec3::Y, DVec3::X, &area), None);
        assert_eq!(meets(DVec3::Y * 3.0, DVec3::X * 4.0, &area), None);
        assert_eq!(meets(DVec3::new(2.5, 1.0, 0.0), DVec3::ZERO, &area), Some(0.0));
    }
}
