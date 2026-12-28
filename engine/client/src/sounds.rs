//! What there is to hear: the player's own steps and blow, the surroundings, music and the server's numbered events.

use frost_net::{Nbt, SoundPlace};
use frost_world::Fluid;
use glam::{DVec3, IVec3, Vec3};

use crate::audio::{Ears, Noise, Order, Place, SOURCES};
use crate::facts::local;
use crate::game::Game;

/// What happens to a block when it sounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    Break,
    Step,
    Place,
    Hit,
    Fall,
}

/// What the player's body did last, to hear the difference.
#[derive(Debug, Default)]
pub struct Body {
    walked: f32,
    /// Way at which the next step sounds.
    next: f32,
    swum: f32,
    in_water: bool,
    eyes_in_water: bool,
    on_ground: bool,
    fallen: f64,
    /// 0 to 1, how long the player has been in the dark.
    gloom: f32,
}

/// Older versions have no names for these sets. Frost keeps them as one text: volume, pitch and the sounds.
fn old_noise(set: &str, key: &str) -> Option<(f32, f32, String)> {
    let mut parts = set.split(' ');
    let (volume, pitch) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let place = ["break_sound", "step_sound", "place_sound", "hit_sound", "fall_sound"].iter().position(|k| *k == key)?;
    Some((volume, pitch, parts.nth(place)?.to_owned()))
}

impl Game {
    pub fn noise(&mut self, name: &str, at: DVec3, source: &str, volume: f32, pitch: f32) {
        self.sound(name, Place::At(at), source, volume, pitch);
    }

    /// Something in the player's own head, such as a click.
    pub fn chime(&mut self, name: &str, volume: f32) {
        self.sound(name, Place::Here, "ui", volume, 1.0);
    }

    fn sound(&mut self, name: &str, at: Place, source: &str, volume: f32, pitch: f32) {
        let source = SOURCES.iter().position(|s| *s == source).unwrap_or(0) as u8;
        self.orders.push(Order::Play(Noise { name: name.to_owned(), at, source, volume, pitch }));
    }

    pub(crate) fn server_sound(&mut self, id: Option<u16>, name: Option<String>, source: u8, at: SoundPlace, how: [f32; 2]) {
        let name = name.unwrap_or_else(|| id.map_or("", |id| self.facts.name("sound_event", id)).to_owned());
        let at = match at {
            SoundPlace::At(at) => Place::At(at.into()),
            SoundPlace::Entity(id) => Place::With(id),
        };
        self.orders.push(Order::Play(Noise { name, at, source, volume: how[0], pitch: how[1] }));
    }

    pub fn block_noise(&mut self, state: u16, pos: [i32; 3], touch: Touch) {
        let set = &self.look.table.block(state).sounds;
        let (key, volume, pitch) = match touch {
            Touch::Break => ("break_sound", 0.5, 0.8),
            Touch::Place => ("place_sound", 0.5, 0.8),
            Touch::Hit => ("hit_sound", 0.125, 0.5),
            Touch::Step => ("step_sound", 0.15, 1.0),
            Touch::Fall => ("fall_sound", 0.5, 0.75),
        };
        let found = if set.contains(' ') {
            old_noise(set, key)
        } else {
            let found = self.registry("block_sound_set").iter().find(|(name, _)| local(name) == set);
            found.and_then(|(_, set)| {
                let number = |key: &str| set.get(key).and_then(Nbt::float).unwrap_or(1.0) as f32;
                Some((number("volume"), number("pitch"), set.get(key).and_then(Nbt::str)?.to_owned()))
            })
        };
        let Some((own_volume, own_pitch, name)) = found else { return };
        // A broken or placed block is as loud as (volume + 1) / 2.
        let loud = if matches!(touch, Touch::Break | Touch::Place) { own_volume + 1.0 } else { own_volume };
        let (volume, pitch) = (volume * loud, pitch * own_pitch);
        let source = if matches!(touch, Touch::Step | Touch::Fall) { "player" } else { "block" };
        self.noise(&name, IVec3::from(pos).as_dvec3() + 0.5, source, volume, pitch);
    }

    /// The sounds of the player's own body. The server tells them only to the others.
    fn tick_body(&mut self) {
        let (before, body) = (self.me.before, &self.player.body);
        let (at, water, ground) = (body.position, body.in_water, body.on_ground);
        let (eyes_wet, velocity) = (body.eyes_in_water, body.velocity.as_vec3());
        let quiet = self.player.spectator() || self.player.flying || self.me.vehicle.is_some();
        let moved = (at - before).as_vec3();
        let sneaks = body.pose == frost_physics::Pose::Sneaking;
        if water && !self.heard.in_water && !self.player.spectator() {
            let speed = (velocity.x * velocity.x * 0.2 + velocity.y * velocity.y + velocity.z * velocity.z * 0.2).sqrt();
            let volume = (speed * 0.2).min(1.0);
            let name = if volume < 0.25 { "entity.player.splash" } else { "entity.player.splash.high_speed" };
            let pitch = 1.0 + (self.particles.random() - self.particles.random()) * 0.4;
            self.noise(name, at, "player", volume, pitch);
            for i in 0..14 {
                let r = Vec3::new(self.particles.around() * 0.6, 0.0, self.particles.around() * 0.6).as_dvec3();
                let place = DVec3::new(at.x + r.x, at.y.floor() + 1.0, at.z + r.z);
                self.spark(if i % 2 == 0 { "bubble" } else { "splash" }, place, velocity);
            }
        }
        if eyes_wet != self.heard.eyes_in_water {
            self.sound(
                if eyes_wet { "ambient.underwater.enter" } else { "ambient.underwater.exit" },
                Place::Here,
                "ambient",
                0.5,
                1.0,
            );
        }
        if ground && !self.heard.on_ground && self.heard.fallen > 3.0 && !quiet && !self.player.creative() {
            let damage = self.heard.fallen - 3.0;
            let name = if damage > 4.0 { "entity.player.big_fall" } else { "entity.player.small_fall" };
            self.noise(name, at, "player", 1.0, 1.0);
            let below = (at - DVec3::Y * 0.2).floor().as_ivec3().to_array();
            if let Some(state) = self.map.block(below).filter(|s| *s != 0) {
                self.block_noise(state, below, Touch::Fall);
            }
        }
        let climbs = self.climbs(at);
        let heard = &mut self.heard;
        heard.fallen = if ground || water || quiet { 0.0 } else { (heard.fallen + before.y - at.y).max(0.0) };
        (heard.in_water, heard.eyes_in_water, heard.on_ground) = (water, eyes_wet, ground);
        if quiet {
            return;
        }
        heard.walked += moved.x.hypot(moved.z) * 0.6;
        if water {
            heard.swum += moved.length() * 0.6;
            if heard.swum > 1.0 {
                heard.swum = 0.0;
                let speed = (velocity.x * velocity.x * 0.2 + velocity.y * velocity.y + velocity.z * velocity.z * 0.2).sqrt();
                let pitch = 1.0 + (self.particles.random() - self.particles.random()) * 0.4;
                self.noise("entity.player.swim", at, "player", (speed * 0.35).min(1.0), pitch);
            }
        } else if heard.walked > heard.next && (ground || moved.y.abs() > 0.05 && climbs) {
            heard.next = heard.walked.floor() + 1.0;
            if !sneaks {
                self.step(at);
            }
        }
    }

    fn climbs(&self, at: DVec3) -> bool {
        let state = self.map.block(at.floor().as_ivec3().to_array()).unwrap_or(0);
        self.tagged("block", "climbable", self.look.table.state(state).block.into())
    }

    fn step(&mut self, at: DVec3) {
        let feet = at.floor().as_ivec3().to_array();
        let below = (at - DVec3::Y * 0.2).floor().as_ivec3().to_array();
        let block = |game: &Self, pos| game.map.block(pos).unwrap_or(0);
        let inside = block(self, feet);
        let is = |tag: &str| self.tagged("block", tag, self.look.table.state(inside).block.into());
        let (only, both) = (is("inside_step_sound_blocks"), is("combination_step_sound_blocks"));
        if only || both || self.climbs(at) {
            self.block_noise(inside, feet, Touch::Step);
            if !both {
                return;
            }
        }
        let state = block(self, below);
        if self.look.table.state(state).fluid == Fluid::None && state != 0 {
            self.block_noise(state, below, Touch::Step);
        }
    }

    /// A value of the surroundings that is no number.
    fn surroundings(&self, name: &str) -> Option<&Nbt> {
        let biome = self.biome_at(self.eyes(1.0)).and_then(|b| self.registry("worldgen/biome").get(b));
        let dimension = self.registry("dimension_type").get(self.spawn.dimension_type);
        // The biome goes before the dimension.
        let of_biome = biome.and_then(|(_, b)| b.get("attributes")).and_then(|a| a.get(name));
        let found = of_biome.or_else(|| dimension.and_then(|(_, d)| d.get("attributes")).and_then(|a| a.get(name)))?;
        Some(found.get("argument").unwrap_or(found))
    }

    /// Once in each tick: what surrounds the player.
    pub fn tick_sounds(&mut self) {
        self.tick_body();
        let eyes = self.eyes(1.0);
        let mut loops = Vec::new();
        let mut going = |name: &str, at: Place, source: u8, volume: f32, pitch: f32| {
            loops.push(Noise { name: name.to_owned(), at, source, volume, pitch });
        };
        let ambient = self.surroundings("minecraft:audio/ambient_sounds").cloned().unwrap_or(Nbt::End);
        if let Some(name) = ambient.get("loop").and_then(Nbt::str) {
            going(name, Place::Here, 8, 1.0, 1.0);
        }
        if self.player.body.eyes_in_water {
            going("ambient.underwater.loop", Place::Here, 8, 1.0, 1.0);
        }
        if self.me.glides > 20 {
            let speed = (self.player.body.position - self.me.before).length() as f32;
            going("item.elytra.flying", Place::Here, 8, (speed * speed / 4.0).clamp(0.0, 1.0), 1.0);
        }
        for e in self.crowd.all.values().filter(|e| e.position.distance_squared(eyes) < 32.0 * 32.0) {
            let speed = (e.position - e.before).as_vec3();
            let speed = speed.x.hypot(speed.z);
            let riding = self.me.vehicle == Some(e.id);
            match e.kind.as_str() {
                kind if kind.contains("minecart") && speed > 0.01 => {
                    let part = (speed / 0.5).min(1.0);
                    if riding {
                        going("entity.minecart.inside", Place::Here, 6, part * 0.75, 1.0);
                    } else {
                        going("entity.minecart.riding", Place::With(e.id), 6, part * 0.7, 1.0);
                    }
                }
                "bee" => {
                    let angry = e.number(18) > 0;
                    going(
                        if angry { "entity.bee.loop_aggressive" } else { "entity.bee.loop" },
                        Place::With(e.id),
                        6,
                        (speed * 4.0).clamp(0.2, 1.2),
                        1.0,
                    );
                }
                _ => {}
            }
        }
        let chance = ambient.get("additions").and_then(|a| a.get("tick_chance")).and_then(Nbt::float).unwrap_or(0.0) as f32;
        if self.particles.random() < chance
            && let Some(name) = ambient.get("additions").and_then(|a| a.get("sound")).and_then(Nbt::str)
        {
            self.sound(name, Place::Here, "ambient", 1.0, 1.0);
        }
        if self.player.body.eyes_in_water {
            let r = self.particles.random();
            let rare = [(0.0001, ".ultra_rare"), (0.001, ".rare"), (0.01, "")];
            if let Some((_, kind)) = rare.iter().find(|(chance, _)| r < *chance) {
                self.sound(&format!("ambient.underwater.loop.additions{kind}"), Place::Here, "ambient", 1.0, 1.0);
            }
        }
        self.tick_gloom(ambient.get("mood"), eyes);
        self.tick_rain_noise(eyes);
        self.tick_use();
        let music = self.music();
        let yaw = self.player.yaw.to_radians();
        let near = self.crowd.all.values().filter(|e| e.position.distance_squared(eyes) < 96.0 * 96.0);
        let mut places: std::collections::HashMap<i32, DVec3> = near.map(|e| (e.id, e.position)).collect();
        places.insert(self.player.entity_id, self.player.body.position);
        let right = Vec3::new(-yaw.cos(), 0.0, -yaw.sin());
        self.orders.push(Order::Hear(Box::new(Ears { eyes, right, places, loops, music, paused: false })));
    }

    /// Eerie sounds after a long time in the dark.
    fn tick_gloom(&mut self, mood: Option<&Nbt>, eyes: DVec3) {
        let Some(mood) = mood else { return };
        let number = |key: &str, default: f64| mood.get(key).and_then(Nbt::float).unwrap_or(default) as f32;
        let (delay, extent) = (number("tick_delay", 6000.0), number("block_search_extent", 8.0));
        let way = Vec3::new(self.particles.around(), self.particles.around(), self.particles.around()) * extent;
        let [sky, block] = self.map.light((eyes + way.as_dvec3()).floor().as_ivec3().to_array());
        let change = if sky > 0 { -f32::from(sky) / 15.0 * 0.001 } else { (1.0 - f32::from(block)) / delay };
        self.heard.gloom = (self.heard.gloom + change).max(0.0);
        if self.heard.gloom >= 1.0 {
            self.heard.gloom = 0.0;
            let name = mood.get("sound").and_then(Nbt::str).unwrap_or("ambient.cave").to_owned();
            let away = way.normalize_or_zero() * (way.length() + number("offset", 2.0));
            self.noise(&name, eyes + away.as_dvec3(), "ambient", 1.0, 1.0);
        }
    }

    fn tick_rain_noise(&mut self, eyes: DVec3) {
        let falling = self.weather.columns.iter().filter(|c| !c.snow).count() as u32;
        if falling == 0 || self.weather.rain < 0.2 || self.particles.below(4) != 0 {
            return;
        }
        let wet: Vec<_> = self.weather.columns.iter().filter(|c| !c.snow).copied().collect();
        let c = wet[self.particles.below(falling) as usize];
        let at = DVec3::new(f64::from(c.x) + 0.5, f64::from(c.low), f64::from(c.z) + 0.5);
        if at.y > eyes.y + 1.0 && self.map.light(eyes.floor().as_ivec3().to_array())[0] < 15 {
            self.noise("weather.rain.above", at, "weather", 0.1, 0.5);
        } else {
            self.noise("weather.rain", at, "weather", 0.2, 1.0);
        }
    }

    /// Eating and drinking.
    fn tick_use(&mut self) {
        if !self.using || self.used < 6 || !self.used.is_multiple_of(4) {
            return;
        }
        let Some(item) = self.held().cloned() else { return };
        let consumable = self.facts.component(&item, "consumable");
        if !consumable.is_object() {
            return;
        }
        let drinks = consumable["animation"] == "drink";
        let sound = consumable["sound"].as_str().or(consumable["sound"]["sound_id"].as_str());
        let sound = sound.unwrap_or(if drinks { "entity.generic.drink" } else { "entity.generic.eat" }).to_owned();
        let crumbs = !drinks && consumable["has_consume_particles"] != false;
        let pitch = if drinks { 0.9 + self.particles.random() * 0.1 } else { 1.0 + self.particles.around() * 0.2 };
        let at = self.player.body.position;
        let volume = 0.5 + 0.5 * self.particles.below(2) as f32;
        self.noise(&sound, at, "player", volume, pitch);
        if crumbs {
            let (eyes, look) = (self.eyes(1.0), self.look());
            for _ in 0..5 {
                let side = Vec3::new(
                    self.particles.around() * 0.15,
                    -0.3 + self.particles.around() * 0.1,
                    self.particles.around() * 0.15,
                );
                let velocity = look * 0.1 + Vec3::Y * 0.05;
                let details = Nbt::List(vec![Nbt::Int(item.id.into())]);
                self.particle("item", eyes + (look * 0.6 + side).as_dvec3(), velocity, &details);
            }
        }
    }

    fn music(&self) -> Option<(String, [u32; 2])> {
        let music = self.surroundings("minecraft:audio/background_music");
        let under_water = self.player.body.eyes_in_water.then(|| music?.get("underwater")).flatten();
        let creative = (self.player.creative() && self.player.flying).then(|| music?.get("creative")).flatten();
        let one = under_water.or(creative).or_else(|| music?.get("default"))?;
        let ticks = |key: &str| one.get(key).and_then(Nbt::int).unwrap_or(12000).clamp(0, 1 << 24) as u32;
        Some((one.get("sound")?.str()?.to_owned(), [ticks("min_delay"), ticks("max_delay")]))
    }

    /// The sound of a server's numbered event.
    pub(crate) fn level_sound(&mut self, kind: i32, at: DVec3, data: i32) {
        let vary = 1.0 + (self.particles.random() - self.particles.random()) * 0.2;
        let (name, source, volume, pitch) = match kind {
            1000 => ("block.dispenser.dispense", "block", 1.0, 1.0),
            1001 => ("block.dispenser.fail", "block", 1.0, 1.2),
            1002 => ("block.dispenser.launch", "block", 1.0, 1.2),
            1004 => ("entity.firework_rocket.shoot", "neutral", 1.0, 1.2),
            1009 if data == 0 => ("block.fire.extinguish", "block", 0.5, 2.6 * vary),
            1009 => ("entity.generic.extinguish_fire", "block", 0.7, 1.6 * vary),
            1010 => {
                let song = self.registry("jukebox_song").get(data as usize).and_then(|(_, s)| s.get("sound_event"));
                let name = song.and_then(|s| s.str().or_else(|| s.get("sound_id")?.str())).map(str::to_owned);
                if let Some(name) = name {
                    self.noise(&name, at, "record", 4.0, 1.0);
                }
                return;
            }
            1011 => return self.orders.push(Order::Stop { name: None, source: Some(2) }),
            1015 => ("entity.ghast.warn", "hostile", 10.0, vary),
            1016 => ("entity.ghast.shoot", "hostile", 10.0, vary),
            1017 => ("entity.ender_dragon.shoot", "hostile", 10.0, vary),
            1018 => ("entity.blaze.shoot", "hostile", 2.0, vary),
            1019 => ("entity.zombie.attack_wooden_door", "hostile", 2.0, vary),
            1020 => ("entity.zombie.attack_iron_door", "hostile", 2.0, vary),
            1021 => ("entity.zombie.break_wooden_door", "hostile", 2.0, vary),
            1022 => ("entity.wither.break_block", "hostile", 2.0, vary),
            1024 => ("entity.wither.shoot", "hostile", 2.0, vary),
            1025 => ("entity.bat.takeoff", "neutral", 0.05, vary),
            1026 => ("entity.zombie.infect", "hostile", 2.0, vary),
            1027 => ("entity.zombie_villager.converted", "hostile", 2.0, vary),
            1029 => ("block.anvil.destroy", "block", 1.0, 0.9 + vary * 0.1),
            1030 => ("block.anvil.use", "block", 1.0, 0.9 + vary * 0.1),
            1031 => ("block.anvil.land", "block", 0.3, 0.9 + vary * 0.1),
            1033 => ("block.chorus_flower.grow", "block", 1.0, 1.0),
            1034 => ("block.chorus_flower.death", "block", 1.0, 1.0),
            1035 => ("block.brewing_stand.brew", "block", 1.0, 1.0),
            1039 => ("entity.phantom.bite", "hostile", 0.3, 0.9 + vary * 0.1),
            1040 => ("entity.zombie.converted_to_drowned", "hostile", 2.0, vary),
            1041 => ("entity.husk.converted_to_zombie", "hostile", 2.0, vary),
            1042 => ("block.grindstone.use", "block", 1.0, 0.9 + vary * 0.1),
            1043 => ("item.book.page_turn", "block", 1.0, 0.9 + vary * 0.1),
            1044 => ("block.smithing_table.use", "block", 1.0, 0.9 + vary * 0.1),
            1045 => ("block.pointed_dripstone.land", "block", 2.0, 0.9 + vary * 0.1),
            1046 => ("block.pointed_dripstone.drip_lava_into_cauldron", "block", 2.0, 0.9 + vary * 0.1),
            1047 => ("block.pointed_dripstone.drip_water_into_cauldron", "block", 2.0, 0.9 + vary * 0.1),
            1048 => ("entity.skeleton.converted_to_stray", "hostile", 2.0, vary),
            1049 => ("block.crafter.craft", "block", 1.0, 1.0),
            1050 => ("block.crafter.fail", "block", 1.0, 1.0),
            1051 => ("entity.wind_charge.throw", "block", 0.5, 0.4 / (0.8 + self.particles.random() * 0.4)),
            1500 if data > 0 => ("block.composter.fill_success", "block", 1.0, 1.0),
            1500 => ("block.composter.fill", "block", 1.0, 1.0),
            1501 => ("block.lava.extinguish", "block", 0.5, 2.6 * vary),
            1502 => ("block.redstone_torch.burnout", "block", 0.5, 2.6 * vary),
            1503 => ("block.end_portal_frame.fill", "block", 1.0, 1.0),
            1505 => ("item.bone_meal.use", "block", 1.0, 1.0),
            2001 => {
                self.block_noise(data as u16, at.floor().as_ivec3().to_array(), Touch::Break);
                return;
            }
            2002 | 2007 => ("entity.splash_potion.break", "neutral", 1.0, 0.9 + vary * 0.1),
            2006 if data == 1 => ("entity.dragon_fireball.explode", "hostile", 1.0, 0.9 + vary * 0.1),
            3000 => ("block.end_gateway.spawn", "block", 10.0, 0.7 * vary),
            3001 => ("entity.ender_dragon.growl", "hostile", 64.0, 0.8 + self.particles.random() * 0.3),
            3003 => ("item.honeycomb.wax_on", "block", 1.0, 1.0),
            3006 => ("block.sculk.charge", "block", 0.4, 0.8 + self.particles.random() * 0.4),
            3007 => ("block.sculk_shrieker.shriek", "block", 2.0, 0.6 + self.particles.random() * 0.4),
            3008 => {
                let gravel = self.look.table.block(data as u16).name.contains("gravel");
                (
                    if gravel { "item.brush.brushing.gravel.complete" } else { "item.brush.brushing.sand.complete" },
                    "player",
                    1.0,
                    1.0,
                )
            }
            3012 => ("block.trial_spawner.spawn_mob", "block", 1.0, vary),
            3013 => ("block.trial_spawner.detect_player", "block", 1.0, vary),
            3014 => ("block.trial_spawner.eject_item", "block", 1.0, vary),
            3015 => ("block.vault.activate", "block", 1.0, vary),
            3016 => ("block.vault.deactivate", "block", 1.0, vary),
            3017 => ("block.trial_spawner.eject_item", "block", 1.0, vary),
            3018 => ("block.cobweb.place", "block", 1.0, vary),
            3019 => ("block.trial_spawner.detect_player", "block", 1.0, vary),
            3020 => ("block.trial_spawner.ominous_activate", "block", if data == 0 { 0.3 } else { 1.0 }, vary),
            3021 => ("block.trial_spawner.spawn_item", "block", 1.0, vary),
            _ => {
                // These are heard everywhere, from their side.
                let name = match kind {
                    1023 => "entity.wither.spawn",
                    1028 => "entity.ender_dragon.death",
                    1038 => "block.end_portal.spawn",
                    1032 => {
                        let pitch = 0.8 + self.particles.random() * 0.4;
                        return self.sound("block.portal.travel", Place::Here, "ambient", 0.25, pitch);
                    }
                    _ => return,
                };
                let eyes = self.eyes(1.0);
                let near = eyes + (at - eyes).normalize_or_zero() * 2.0;
                return self.noise(name, near, "hostile", 1.0, 1.0);
            }
        };
        self.noise(name, at, source, volume, pitch);
    }
}

#[cfg(test)]
mod tests {
    use super::old_noise;

    #[test]
    fn old_sets_are_one_text() {
        let set = "1.0 1.5 block.a.break block.a.step block.a.place block.a.hit block.a.fall";
        assert_eq!(old_noise(set, "place_sound"), Some((1.0, 1.5, "block.a.place".to_owned())));
        assert_eq!(old_noise("1.0 1.5", "hit_sound"), None);
    }
}
