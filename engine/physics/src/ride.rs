//! Boats, saddled mobs and gliding with an elytra.
//!
//! The numbers are those of the Minecraft Wiki and of players who measured the game: a boat pushes with 0.04 blocks per
//! tick each tick and loses a tenth of its speed on water, a mount runs 43.17 times its speed attribute, and so on.

use frost_world::Fluid;
use glam::{DVec2, DVec3};

use crate::{Abilities, Body, Input, World, cells};

/// What the player steers a boat with.
#[derive(Clone, Copy, Debug, Default)]
pub struct Oars {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
}

/// How a boat turns, in degrees per tick. The rest is in its [`Body`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Boat {
    pub spin: f64,
    afloat: bool,
}

/// How a mount moves through the air or the water by itself, instead of walking.
#[derive(Clone, Copy, Debug)]
pub struct Glider {
    /// Added each tick.
    pub push: f64,
    /// What is left of the speed after a tick.
    pub drag: f64,
}

/// The direction somebody looks in.
pub fn look(yaw: f32, pitch: f32) -> DVec3 {
    let ((sy, cy), (sp, cp)) = (f64::from(yaw).to_radians().sin_cos(), f64::from(pitch).to_radians().sin_cos());
    DVec3::new(-sy * cp, -sp, cy * cp)
}

impl Body {
    /// One tick of a boat. `yaw` is where its bow points.
    pub fn row(&mut self, world: &World, boat: &mut Boat, oars: Oars, yaw: &mut f32) {
        let area = self.bounds();
        // The highest water that the boat is in, and whether that covers it.
        let (mut surface, mut covered, mut runs) = (f64::NEG_INFINITY, false, false);
        for pos in cells(area) {
            let top = f64::from(pos[1]) + world.fluid_height(pos, Fluid::Water);
            if world.state(pos).fluid == Fluid::Water && top > area[1] {
                surface = surface.max(top);
                covered |= top > area[4] && f64::from(pos[1]) < area[4];
                runs |= world.state(pos).fluid_amount < 8;
                self.velocity += world.flow(pos, Fluid::Water) * 0.0014;
            }
        }
        let wet = surface > area[1];
        let mut drag = 0.9;
        let mut lift = 0.0;
        if covered {
            // Shortly under the surface it comes up again. Deeper it sinks.
            (drag, lift) = if runs { (0.9, 0.04) } else { (0.45, 0.01) };
        } else if wet {
            if !boat.afloat && !self.on_ground && self.velocity.y < -0.1 {
                // A fall ends on the water, not below it.
                self.position.y = surface - (area[4] - area[1]) + 0.101;
                self.velocity.y = 0.0;
            } else {
                lift = (surface - area[1]) / (area[4] - area[1]) * 0.0615;
            }
        } else if self.on_ground {
            let below = [area[0], area[1] - 0.001, area[2], area[3], area[1], area[5]];
            let floors = cells(below).filter(|c| f64::from(c[1]) < area[1]);
            let floors = floors.filter(|c| !world.table.collision(world.map.block(*c).unwrap_or(0)).is_empty());
            let slips: Vec<f64> = floors.map(|c| world.table.block(world.map.block(c).unwrap_or(0)).friction.into()).collect();
            if !slips.is_empty() {
                drag = slips.iter().sum::<f64>() / slips.len() as f64;
            }
        }
        boat.afloat = wet;
        self.in_water = wet;
        self.velocity = DVec3::new(self.velocity.x * drag, self.velocity.y - 0.04 + lift, self.velocity.z * drag);
        if lift > 0.0 {
            self.velocity.y *= 0.75;
        }
        boat.spin = boat.spin * drag + f64::from(i8::from(oars.right) - i8::from(oars.left));
        *yaw += boat.spin as f32;
        let turns = oars.left != oars.right && !oars.forward && !oars.back;
        let push = [(oars.forward, 0.04), (oars.back, -0.005), (turns, 0.005)];
        let push = push.iter().filter(|p| p.0).map(|p| p.1).sum();
        self.accelerate(DVec2::Y, push, *yaw);
        self.advance(world, &Input::default(), &Abilities { step_height: 0.0, ..Abilities::default() });
    }

    /// One tick of something that is ridden through the air or water, towards where the rider looks.
    pub fn soar(&mut self, world: &World, glider: Glider, input: &Input) {
        self.touch_fluids(world);
        let ahead = look(input.yaw, input.pitch) * input.forward.max(input.forward * 0.5);
        let aside = look(input.yaw - 90.0, 0.0) * input.left;
        let up = DVec3::Y * if input.jump { 0.485 } else { 0.0 };
        self.velocity += (ahead + aside + up) * glider.push;
        self.advance(world, &Input::default(), &Abilities { flying: true, ..Abilities::default() });
        self.velocity *= glider.drag;
    }

    /// One tick with open wings. A burning rocket pulls to where the player looks.
    pub(crate) fn glide(&mut self, world: &World, input: &Input, abilities: &Abilities) {
        let look = look(input.yaw, input.pitch);
        if self.rocket {
            self.velocity += look * 0.1 + (look * 1.5 - self.velocity) * 0.5;
        }
        let ahead = DVec3::new(look.x, 0.0, look.z);
        let level = ahead.length();
        let speed = self.velocity.x.hypot(self.velocity.z);
        let lift = level * level;
        let ahead = ahead.normalize_or_zero();
        self.velocity.y += abilities.gravity * (0.75 * lift - 1.0);
        if self.velocity.y < 0.0 && level > 0.0 {
            // Falling turns into speed.
            let gain = -0.1 * self.velocity.y * lift;
            self.velocity += ahead * gain + DVec3::Y * gain;
        }
        if look.y > 0.0 && level > 0.0 {
            // Speed turns into height.
            let loss = speed * look.y * 0.04;
            self.velocity += DVec3::Y * loss * 3.2 - ahead * loss;
        }
        if level > 0.0 {
            self.velocity.x += (ahead.x * speed - self.velocity.x) * 0.1;
            self.velocity.z += (ahead.z * speed - self.velocity.z) * 0.1;
        }
        self.velocity *= DVec3::new(0.99, 0.98, 0.99);
        self.advance(world, input, abilities);
    }
}
