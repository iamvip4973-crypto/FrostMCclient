//! The player on a boat, a mount or in a minecart, and gliding with an elytra.
//!
//! Whoever sits in front steers, and then the vehicle moves here and the server is told. Otherwise the server moves it.

use frost_net::{Item, Nbt, send};
use frost_physics::{Abilities, Boat, Body, Glider, Input, Oars, World};
use glam::DVec3;

use crate::entities::{Entity, seat, turn};
use crate::game::{Controls, Game};

use crate::keys::{self, Act};

#[derive(Debug, Default)]
pub struct Ride {
    body: Body,
    boat: Boat,
    yaw: f32,
    /// Ticks for which the jump key has been held.
    charge: u32,
    /// Ticks until the next dash.
    pub cooldown: u32,
    /// The oars were moved, so there is no hand left for anything else.
    pub rowing: bool,
}

/// Strength of a jump after so many ticks. Holding on for too long makes it weaker again.
fn strength(ticks: u32) -> f32 {
    if ticks < 10 { ticks as f32 * 0.1 } else { 0.8 + 0.2 / (ticks - 9) as f32 }
}

pub fn is_boat(kind: &str) -> bool {
    kind.ends_with("_boat") || kind.ends_with("_raft")
}

fn jumps(kind: &str) -> bool {
    matches!(kind, "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse") || dashes(kind)
}

fn dashes(kind: &str) -> bool {
    matches!(kind, "camel" | "camel_husk") || swims(kind)
}

fn swims(kind: &str) -> bool {
    matches!(kind, "nautilus" | "zombie_nautilus")
}

impl Game {
    pub fn vehicle(&self) -> Option<&Entity> {
        self.crowd.all.get(&self.me.vehicle?)
    }

    fn steers(&self, vehicle: &Entity) -> bool {
        if vehicle.riders.first() != Some(&self.player.entity_id) {
            return false;
        }
        let kind = vehicle.kind.as_str();
        let holds = |name: &str| {
            let has = |i: Option<&Item>| i.is_some_and(|i| self.facts.item(i.id).name == name);
            has(self.held()) || has(self.inventory.own.slots[crate::inventory::OFF_HAND].as_ref())
        };
        let [.., harness, saddle] = &vehicle.equipment;
        match kind {
            "pig" => saddle.is_some() && holds("carrot_on_a_stick"),
            "strider" => saddle.is_some() && holds("warped_fungus_on_a_stick"),
            // It waits while somebody stands on it.
            "happy_ghast" => harness.is_some() && vehicle.number(19) == 0,
            _ => is_boat(kind) || jumps(kind) && saddle.is_some(),
        }
    }

    /// How far the jump bar is filled, if the player rides something that jumps.
    pub fn jump_bar(&self) -> Option<f32> {
        self.vehicle().filter(|v| jumps(&v.kind) && self.steers(v)).map(|_| strength(self.ride.charge))
    }

    /// Somebody got on or off.
    pub(crate) fn seat_riders(&mut self, vehicle: i32, riders: Vec<i32>) {
        let sits = riders.contains(&self.player.entity_id);
        self.crowd.riders(vehicle, riders);
        if sits && self.me.vehicle != Some(vehicle) {
            self.me.vehicle = Some(vehicle);
            self.ride = Ride::default();
            self.player.body.gliding = false;
            let key = keys::name(self.settings.keys.of(Act::Sneak));
            let text = self.words.say("mount.onboard").replace("%1$s", &key);
            self.titles.bar = (crate::text::plain(text), self.ticks);
        } else if !sits && self.me.vehicle == Some(vehicle) {
            self.get_off();
        }
    }

    pub(crate) fn get_off(&mut self) {
        let left = self.me.vehicle.take();
        if let Some(vehicle) = left.and_then(|id| self.crowd.all.get_mut(&id)) {
            vehicle.mine = false;
        }
        self.ride = Ride::default();
        self.player.body.velocity = DVec3::ZERO;
    }

    /// The server puts the vehicle somewhere else than we did.
    pub(crate) fn correct_vehicle(&mut self, position: [f64; 3], [yaw, pitch]: [f32; 2]) {
        let Some(vehicle) = self.me.vehicle.and_then(|id| self.crowd.all.get_mut(&id)) else { return };
        if vehicle.mine {
            self.ride.body.position = position.into();
            self.ride.yaw = yaw;
            vehicle.drive(position.into(), yaw, pitch, vehicle.on_ground);
            let on_ground = vehicle.on_ground;
            self.send(&send::vehicle(position, [yaw, pitch], on_ground));
        }
    }

    /// One tick on a vehicle.
    pub(crate) fn ride(&mut self, id: i32, controls: &Controls) {
        let Some(vehicle) = self.crowd.all.get(&id) else { return self.get_off() };
        let steers = self.steers(vehicle);
        if steers && !vehicle.mine {
            let [x1, y1, _, x2, y2, _] = vehicle.bounds();
            self.ride.body = Body::at(vehicle.position);
            self.ride.body.size = Some([x2 - x1, y2 - y1]);
            self.ride.yaw = vehicle.yaw[1];
        }
        let boat = is_boat(&vehicle.kind);
        self.ride.cooldown = self.ride.cooldown.saturating_sub(1);
        self.ride.rowing = false;
        if steers {
            let before = self.ride.body.position;
            let ahead = before + self.ride.body.velocity;
            if self.map.chunk([ahead.x, ahead.z].map(|v| v.floor() as i32 >> 4)).is_some() {
                let half = self.ride.body.size.map_or(0.3, |s| s[0] / 2.0);
                if boat {
                    self.row(controls)
                } else {
                    self.steer(id, controls)
                }
                let body = &mut self.ride.body;
                let [x, z] = self.border.hold(before, &mut body.position, half);
                body.velocity *= DVec3::new(f64::from(u8::from(!x)), 1.0, f64::from(u8::from(!z)));
            }
        }
        let (position, yaw, on_ground) = (self.ride.body.position, self.ride.yaw, self.ride.body.on_ground);
        let pitch = if boat { 0.0 } else { self.player.pitch * 0.5 };
        let place = self.crowd.all.get_mut(&id).map(|vehicle| {
            vehicle.mine = steers;
            if steers {
                vehicle.drive(position, yaw, pitch, on_ground);
            }
            let place = vehicle.riders.iter().position(|r| *r == self.player.entity_id).unwrap_or(0);
            vehicle.position + seat(vehicle, self.me.sits, place)
        });
        if steers {
            self.crowd.seat_all(id);
        }
        let body = &mut self.player.body;
        body.position = place.unwrap_or(body.position);
        (body.velocity, body.pose, body.on_ground) = (DVec3::ZERO, frost_physics::Pose::Standing, on_ground && steers);
        self.player.eye_height += (body.eyes() - self.player.eye_height) * 0.5;
        self.tell(controls);
        if steers {
            self.send(&send::vehicle(position.to_array(), [yaw, pitch], on_ground));
        }
        if boat && steers {
            let (left, right) = (controls.left > 0.0, controls.left < 0.0);
            let forward = controls.forward > 0.0;
            self.send(&send::oars(right && !left || forward, left && !right || forward));
        }
    }

    fn world(&self, on_lava: bool) -> World<'_> {
        World { map: &self.map, table: &self.look.table, surfaces: &self.surfaces, on_lava, moving: &self.solids }
    }

    fn row(&mut self, controls: &Controls) {
        let oars = Oars {
            forward: controls.forward > 0.0,
            back: controls.forward < 0.0,
            left: controls.left > 0.0,
            right: controls.left < 0.0,
        };
        let mut ride = std::mem::take(&mut self.ride);
        let before = ride.yaw;
        ride.body.row(&self.world(false), &mut ride.boat, oars, &mut ride.yaw);
        ride.rowing = oars.forward || oars.back || oars.left || oars.right;
        // The view turns with the boat, and nobody can look straight behind.
        let yaw = self.player.yaw + ride.yaw - before;
        let aside = turn(ride.yaw, yaw);
        self.player.yaw = yaw + aside.clamp(-105.0, 105.0) - aside;
        self.ride = ride;
    }

    fn steer(&mut self, id: i32, controls: &Controls) {
        let Some(vehicle) = self.crowd.all.get(&id) else { return };
        let kind = vehicle.kind.as_str();
        let attribute = |name: &str, usual: f64| {
            let known = self.facts.id("attribute", name).and_then(|id| vehicle.attributes.get(&(id as u16)));
            known.map_or(usual, |a| a.value(""))
        };
        let speed = attribute("movement_speed", 0.2);
        let (dash, swim, strider) = (dashes(kind), swims(kind), kind == "strider");
        let mut input = Input { yaw: self.player.yaw, pitch: self.player.pitch, ..Input::default() };
        input.forward = if controls.forward < 0.0 { controls.forward * 0.25 } else { controls.forward };
        input.left = controls.left * 0.5;
        let mut walk_speed = speed;
        match kind {
            "pig" | "strider" => {
                (input.forward, input.left) = (1.0, 0.0);
                walk_speed *= match (kind, vehicle.number(19) != 0) {
                    ("pig", _) => 0.225,
                    // It shivers outside of the lava.
                    (_, true) => 0.35,
                    _ => 0.55,
                };
                if let Some((since, length)) = vehicle.boost {
                    let done = f64::from(since) / f64::from(length.max(1));
                    walk_speed *= 1.0 + 1.15 * (done.min(1.0) * std::f64::consts::PI).sin();
                }
            }
            "camel" | "camel_husk" => {
                // Sitting, it first has to get up.
                if vehicle.number(20) < 0 {
                    (input.forward, input.left) = (0.0, 0.0);
                } else if controls.sprint && controls.forward > 0.0 && self.ride.cooldown == 0 {
                    walk_speed += 0.1;
                }
            }
            _ => {}
        }
        let abilities = Abilities {
            walk_speed,
            air_speed: walk_speed * 0.1,
            step_height: attribute("step_height", 1.0),
            gravity: attribute("gravity", 0.08),
            ..Abilities::default()
        };
        let leap = attribute("jump_strength", 0.42);
        let ghast = (kind == "happy_ghast").then(|| attribute("flying_speed", 0.05));
        let can_jump = jumps(kind);

        let mut ride = std::mem::take(&mut self.ride);
        let mut released = None;
        if can_jump && controls.jump && ride.cooldown == 0 && (ride.charge > 0 || ride.body.on_ground || ride.body.in_water) {
            ride.charge += 1;
        } else if ride.charge > 0 {
            released = Some(strength(ride.charge));
            ride.charge = 0;
        }
        if let Some(power) = released {
            self.send(&send::player_command(self.player.entity_id, send::Deed::Leap, (power * 100.0) as i32));
            let power = f64::from(if power >= 0.9 { 1.0 } else { 0.4 + 0.4 * power / 0.9 });
            let level = frost_physics::look(input.yaw, 0.0);
            if swim {
                ride.body.velocity += frost_physics::look(input.yaw, input.pitch) * 1.2 * speed * power;
                ride.cooldown = 40;
            } else if dash {
                ride.body.velocity += level * 22.2 * speed * power + DVec3::Y * leap * power;
                ride.cooldown = 55;
            } else if ride.body.on_ground {
                ride.body.velocity.y = leap * power;
                if input.forward > 0.0 {
                    ride.body.velocity += level * 0.4 * power;
                }
            }
        }
        let world = self.world(strider);
        if let Some(speed) = ghast {
            // Level it does 3.6 blocks a second. It turns slowly.
            input.jump = controls.jump;
            ride.body.soar(&world, Glider { push: speed * 0.325, drag: 0.91 }, &input);
            ride.yaw += turn(ride.yaw, input.yaw) * 0.08;
        } else if swim && ride.body.in_water {
            ride.body.soar(&world, Glider { push: speed * 0.0325, drag: 0.9 }, &input);
            ride.yaw = input.yaw;
        } else {
            let abilities = if swim { Abilities { walk_speed: speed * 0.02, ..abilities } } else { abilities };
            ride.body.tick(&world, &input, &abilities);
            ride.yaw = input.yaw;
        }
        self.ride = ride;
    }

    /// A key opens the bags of a mount instead of the player's own.
    pub(crate) fn open_bags(&self) -> bool {
        let bags = |kind: &str| jumps(kind) || kind.contains("llama") || kind.contains("_chest_");
        let opens = self.vehicle().is_some_and(|v| bags(&v.kind));
        if opens {
            self.send(&send::player_command(self.player.entity_id, send::Deed::OpenBags, 0));
        }
        opens
    }

    /// The jump key was pressed in the air: opens the wings, if there are any.
    pub(crate) fn open_wings(&mut self) {
        let body = &self.player.body;
        let falls = !body.on_ground && !body.in_water && !body.gliding && !self.player.flying && self.me.vehicle.is_none();
        let wings = self.inventory.own.slots[6].as_ref().is_some_and(|item| {
            let most = item.component("max_damage").and_then(Nbt::int);
            let most = most.or_else(|| self.facts.component(item, "max_damage").as_i64()).unwrap_or(i64::MAX);
            let damage = item.component("damage").and_then(Nbt::int).unwrap_or(0);
            self.facts.component(item, "glider").is_object() && damage + 1 < most
        });
        if falls && wings && self.effect("levitation") == 0 {
            self.player.body.gliding = true;
            self.me.set_flag(7);
            self.send(&send::player_command(self.player.entity_id, send::Deed::Glide, 0));
        }
    }

    /// A firework rocket pulls whoever set it off while gliding.
    pub(crate) fn has_rocket(&self) -> bool {
        // Sent as one more than the id, so that 0 is nobody.
        let mine = |e: &Entity| {
            e.kind == "firework_rocket" && e.value(9).and_then(Nbt::int) == Some(i64::from(self.player.entity_id) + 1)
        };
        self.player.body.gliding && self.crowd.all.values().any(mine)
    }

    fn is_rained_on(&self) -> bool {
        let head = self.eyes(1.0).floor().as_ivec3().to_array();
        self.weather.rain > 0.2 && self.map.light(head)[0] == 15
    }

    /// A trident with Riptide takes the player along when it is let go in water or rain.
    pub(crate) fn riptide(&mut self) {
        let Some(item) = self.held().filter(|i| self.facts.item(i.id).name == "trident") else { return };
        let level = item.component("enchantments").map_or(&[][..], Nbt::list).iter().find_map(|e| {
            let [id, level] = [0, 1].map(|i| e.list().get(i).and_then(Nbt::int));
            let name = &self.registry("enchantment").get(id? as usize)?.0;
            name.ends_with("riptide").then_some(level?)
        });
        let Some(level) = level.filter(|_| self.used >= 10 && self.me.vehicle.is_none()) else { return };
        if self.player.body.in_water || self.is_rained_on() {
            let (yaw, pitch) = (self.player.yaw, self.player.pitch);
            self.player.body.velocity += frost_physics::look(yaw, pitch) * (0.75 + 0.75 * level as f64);
            if self.player.body.on_ground {
                self.player.body.position.y += 1.2;
                self.player.body.on_ground = false;
            }
            let name = format!("item.trident.riptide_{}", level.clamp(1, 3));
            self.noise(&name, self.player.body.position, "player", 1.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jump_is_strongest_after_half_a_second() {
        assert_eq!(strength(0), 0.0);
        assert!((strength(5) - 0.5).abs() < 1e-6);
        assert!((strength(10) - 1.0).abs() < 1e-6);
        assert!(strength(30) < 0.85);
    }
}
