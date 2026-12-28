//! Frost Physics: how the player moves, 20 times a second.
//!
//! Written from the numbers that the Minecraft Wiki and the parkour community publish: 0.42 blocks per tick for a jump,
//! 0.08 of gravity with 2 % drag, 0.91 times the slipperiness of the floor, and so on. The tests check the speeds and
//! heights that players measure in the game.

mod collide;
mod ride;

pub use collide::{boxes, sweep};
pub use ride::{Boat, Glider, Oars, look};

use frost_world::{Aabb, BlockTable, ChunkMap, Fluid, flags};
use glam::{DVec2, DVec3, Vec3Swizzles};

pub const WIDTH: f64 = 0.6;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Pose {
    #[default]
    Standing,
    Sneaking,
    /// Swimming, or crawling through a gap one block high.
    Swimming,
}

impl Pose {
    pub fn height(self) -> f64 {
        match self {
            Self::Standing => 1.8,
            Self::Sneaking => 1.5,
            Self::Swimming => 0.6,
        }
    }

    pub fn eyes(self) -> f64 {
        match self {
            Self::Standing => 1.62,
            Self::Sneaking => 1.27,
            Self::Swimming => 0.4,
        }
    }
}

/// What the player wants to do in a tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    /// 1 forward, -1 back.
    pub forward: f64,
    /// 1 left, -1 right.
    pub left: f64,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
    pub yaw: f32,
    pub pitch: f32,
}

/// What the player is able to do.
#[derive(Clone, Copy, Debug)]
pub struct Abilities {
    /// Blocks per tick, without sprinting. The server can change it.
    pub walk_speed: f64,
    pub fly_speed: f64,
    pub flying: bool,
    /// Moves through blocks.
    pub spectator: bool,
    /// Upward speed of a jump.
    pub jump: f64,
    pub gravity: f64,
    pub step_height: f64,
    /// Rises at this speed instead of falling.
    pub levitation: Option<f64>,
    /// Added each tick in the air, where the feet have no hold.
    pub air_speed: f64,
    /// Part of the speed that is left when sneaking.
    pub sneak_speed: f64,
    /// How little water slows down, 0 to 1. Depth Strider gives this.
    pub wade: f64,
    /// How little slow ground slows down, 0 to 1. Soul Speed gives this.
    pub stride: f64,
    /// Swims with a dolphin.
    pub dolphin: bool,
}

impl Default for Abilities {
    fn default() -> Self {
        Self {
            walk_speed: 0.1,
            fly_speed: 0.05,
            flying: false,
            spectator: false,
            jump: 0.42,
            gravity: 0.08,
            step_height: 0.6,
            levitation: None,
            air_speed: 0.02,
            sneak_speed: 0.3,
            wade: 0.0,
            stride: 0.0,
            dolphin: false,
        }
    }
}

/// Special blocks, by index of the block.
#[derive(Clone, Debug, Default)]
pub struct Surfaces {
    climbable: Vec<bool>,
    /// Slows down everything inside: factors for sideways and for up and down.
    sticky: Vec<Option<(f64, f64)>>,
}

impl Surfaces {
    pub fn new(table: &BlockTable) -> Self {
        // shortcut: the server can change what is climbable with a tag. Read it when tags are read.
        let climbable = |name: &str| {
            matches!(name, "ladder" | "scaffolding")
                || name.ends_with("vine")
                || name.ends_with("vines")
                || name.ends_with("vines_plant")
        };
        let sticky = |name: &str| match name {
            "cobweb" => Some((0.25, 0.05)),
            "sweet_berry_bush" => Some((0.8, 0.75)),
            "powder_snow" => Some((0.9, 1.5)),
            _ => None,
        };
        Self {
            climbable: table.blocks.iter().map(|b| climbable(&b.name)).collect(),
            sticky: table.blocks.iter().map(|b| sticky(&b.name)).collect(),
        }
    }

    /// Whether nobody falls through a block at full speed.
    pub fn catches(&self, block: u16) -> bool {
        let block = usize::from(block);
        self.climbable[block] || self.sticky[block].is_some()
    }
}

pub struct World<'a> {
    pub map: &'a ChunkMap,
    pub table: &'a BlockTable,
    pub surfaces: &'a Surfaces,
    /// Lava carries whoever moves, as it does striders.
    pub on_lava: bool,
    /// Solid things on their way between two blocks.
    pub moving: &'a [Aabb],
}

impl World<'_> {
    fn state(&self, pos: [i32; 3]) -> &frost_world::State {
        self.table.state(self.map.block(pos).unwrap_or(0))
    }

    /// Height of the fluid's surface within its block.
    pub fn fluid_height(&self, [x, y, z]: [i32; 3], kind: Fluid) -> f64 {
        let state = self.state([x, y, z]);
        if state.fluid != kind {
            0.0
        } else if self.state([x, y + 1, z]).fluid == kind {
            1.0
        } else {
            f64::from(state.fluid_amount) / 9.0
        }
    }

    /// The direction a fluid runs in.
    fn flow(&self, [x, y, z]: [i32; 3], kind: Fluid) -> DVec3 {
        let own = self.fluid_height([x, y, z], kind);
        let mut flow = DVec3::ZERO;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let side = [x + dx, y, z + dz];
            let state = self.state(side);
            let drop = if state.fluid == kind {
                own - self.fluid_height(side, kind)
            } else if state.is(flags::SOLID) {
                0.0
            } else {
                // Over an edge.
                let below = self.fluid_height([x + dx, y - 1, z + dz], kind);
                if below > 0.0 { own - (below - 8.0 / 9.0) } else { 0.0 }
            };
            flow += DVec3::new(f64::from(dx), 0.0, f64::from(dz)) * drop;
        }
        flow.normalize_or_zero()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Body {
    /// In the middle of the feet.
    pub position: DVec3,
    /// Blocks per tick.
    pub velocity: DVec3,
    pub on_ground: bool,
    /// Walked against something.
    pub against_wall: bool,
    pub sprinting: bool,
    pub pose: Pose,
    pub in_water: bool,
    pub in_lava: bool,
    pub eyes_in_water: bool,
    /// Width and height of something else than a player.
    pub size: Option<[f64; 2]>,
    /// How much larger than usual a player is, 0 for not at all.
    pub grown: f64,
    /// The wings of an elytra are open.
    pub gliding: bool,
    /// A firework rocket pulls.
    pub rocket: bool,
    /// Ticks until holding the jump key jumps again.
    jump_delay: u32,
    stuck: Option<(f64, f64)>,
}

fn bounds(position: DVec3, width: f64, height: f64) -> Aabb {
    let half = width / 2.0;
    [position.x - half, position.y, position.z - half, position.x + half, position.y + height, position.z + half]
}

fn shrink(area: Aabb, by: f64) -> Aabb {
    std::array::from_fn(|i| if i < 3 { area[i] + by } else { area[i] - by })
}

/// The blocks that an area touches.
fn cells(area: Aabb) -> impl Iterator<Item = [i32; 3]> {
    let [x1, y1, z1, x2, y2, z2] = area.map(|v| v.floor() as i32);
    (y1..=y2).flat_map(move |y| (z1..=z2).flat_map(move |z| (x1..=x2).map(move |x| [x, y, z])))
}

impl Body {
    pub fn at(position: DVec3) -> Self {
        Self { position, ..Self::default() }
    }

    pub fn bounds(&self) -> Aabb {
        match self.size {
            Some([width, height]) => bounds(self.position, width, height),
            None => self.standing_as(self.pose),
        }
    }

    fn standing_as(&self, pose: Pose) -> Aabb {
        let scale = 1.0 + self.grown;
        bounds(self.position, WIDTH * scale, pose.height() * scale)
    }

    /// Height of the eyes above the feet.
    pub fn eyes(&self) -> f64 {
        self.pose.eyes() * (1.0 + self.grown)
    }

    fn fits(&self, world: &World, pose: Pose) -> bool {
        boxes(world, shrink(self.standing_as(pose), 1e-7)).is_empty()
    }

    /// Moves on by one tick.
    pub fn tick(&mut self, world: &World, input: &Input, abilities: &Abilities) {
        self.touch_fluids(world);
        if self.size.is_none() {
            self.choose_pose(world, input, abilities);
        }
        self.choose_sprint(input, abilities);
        // Too slow to matter. Without this the player would slide forever by tiny amounts.
        self.velocity = DVec3::select(self.velocity.abs().cmplt(DVec3::splat(0.003)), DVec3::ZERO, self.velocity);

        let mut wish = DVec2::new(input.left, input.forward);
        if wish.length_squared() > 1.0 {
            wish = wish.normalize();
        }
        wish *= 0.98;
        self.gliding &= !self.on_ground && !abilities.flying && !self.in_water && abilities.levitation.is_none();
        if self.pose == Pose::Sneaking || (self.pose == Pose::Swimming && !self.in_water) {
            wish *= abilities.sneak_speed;
        }
        self.jump_delay = self.jump_delay.saturating_sub(1);
        if !input.jump {
            self.jump_delay = 0;
        }

        if abilities.flying {
            self.fly(world, input, abilities, wish);
        } else if self.gliding {
            self.glide(world, input, abilities);
        } else if self.in_water || self.in_lava {
            self.swim(world, input, abilities, wish);
        } else {
            self.walk(world, input, abilities, wish);
        }
    }

    fn touch_fluids(&mut self, world: &World) {
        let area = shrink(self.bounds(), 0.001);
        for (kind, push) in [(Fluid::Water, 0.014), (Fluid::Lava, 0.0023)] {
            let mut flow = DVec3::ZERO;
            let mut touches = false;
            for pos in cells(area) {
                if f64::from(pos[1]) + world.fluid_height(pos, kind) > area[1] {
                    touches |= world.state(pos).fluid == kind;
                    flow += world.flow(pos, kind);
                }
            }
            if touches {
                self.velocity += flow.normalize_or_zero() * push;
            }
            touches &= kind != Fluid::Lava || !world.on_lava;
            *(if kind == Fluid::Water { &mut self.in_water } else { &mut self.in_lava }) = touches;
        }
        let eyes = self.position + DVec3::Y * self.eyes();
        let cell = eyes.floor().as_ivec3().to_array();
        self.eyes_in_water = f64::from(cell[1]) + world.fluid_height(cell, Fluid::Water) > eyes.y;
    }

    fn choose_pose(&mut self, world: &World, input: &Input, abilities: &Abilities) {
        let swims = self.in_water && self.sprinting && !abilities.flying && (self.eyes_in_water || self.pose == Pose::Swimming);
        let wanted = if swims || self.gliding {
            Pose::Swimming
        } else if input.sneak && !abilities.flying {
            Pose::Sneaking
        } else {
            Pose::Standing
        };
        self.pose = [wanted, Pose::Sneaking, Pose::Swimming]
            .into_iter()
            .filter(|p| p.height() <= wanted.height())
            .find(|&p| abilities.spectator || self.fits(world, p))
            .unwrap_or(self.pose);
    }

    fn choose_sprint(&mut self, input: &Input, abilities: &Abilities) {
        let can = input.forward > 0.5 && (self.pose != Pose::Sneaking || abilities.flying) && !self.against_wall;
        // Mounts have their own ways to run.
        self.sprinting = self.size.is_none() && can && (input.sprint || self.sprinting);
    }

    fn accelerate(&mut self, wish: DVec2, speed: f64, yaw: f32) {
        let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
        self.velocity.x += (wish.x * cos - wish.y * sin) * speed;
        self.velocity.z += (wish.y * cos + wish.x * sin) * speed;
    }

    fn walk(&mut self, world: &World, input: &Input, abilities: &Abilities, wish: DVec2) {
        let feet = self.position.floor().as_ivec3().to_array();
        let below = (self.position - DVec3::Y * 0.500_001).floor().as_ivec3().to_array();
        let floor = world.table.block(world.map.block(below).unwrap_or(0));
        let speed = abilities.walk_speed * if self.sprinting { 1.3 } else { 1.0 };

        if input.jump && self.on_ground && self.jump_delay == 0 {
            self.jump(world, input, abilities);
        }
        let slip = if self.on_ground { f64::from(floor.friction) } else { 1.0 };
        let drag = slip * 0.91;
        if self.on_ground {
            self.accelerate(wish, speed * (0.6 / slip).powi(3), input.yaw);
        } else {
            self.accelerate(wish, abilities.air_speed * if self.sprinting { 1.3 } else { 1.0 }, input.yaw);
        }
        let climbs = world.surfaces.climbable[usize::from(world.state(feet).block)];
        if climbs {
            let v = self.velocity;
            self.velocity = DVec3::new(v.x.clamp(-0.15, 0.15), v.y.max(-0.15), v.z.clamp(-0.15, 0.15));
            if input.sneak && self.velocity.y < 0.0 {
                self.velocity.y = 0.0;
            }
        }
        self.advance(world, input, abilities);
        if climbs && (self.against_wall || input.jump) {
            self.velocity.y = 0.2;
        }
        let v = self.velocity.y;
        self.velocity.y = abilities.levitation.map_or(v - abilities.gravity, |rise| v + (rise - v) * 0.2) * 0.98;
        self.velocity.x *= drag;
        self.velocity.z *= drag;
    }

    fn jump(&mut self, world: &World, input: &Input, abilities: &Abilities) {
        let at = |pos: DVec3| world.table.block(world.map.block(pos.floor().as_ivec3().to_array()).unwrap_or(0)).jump_factor;
        let inside = at(self.position);
        let factor = if inside == 1.0 { at(self.position - DVec3::Y * 0.500_001) } else { inside };
        self.velocity.y = self.velocity.y.max(abilities.jump * f64::from(factor));
        if self.sprinting {
            let (sin, cos) = f64::from(input.yaw).to_radians().sin_cos();
            self.velocity += DVec3::new(-sin * 0.2, 0.0, cos * 0.2);
        }
        self.jump_delay = 10;
    }

    fn swim(&mut self, world: &World, input: &Input, abilities: &Abilities, wish: DVec2) {
        let start = self.position.y;
        let kind = if self.in_water { Fluid::Water } else { Fluid::Lava };
        let feet = self.position.floor().as_ivec3().to_array();
        let depth = f64::from(feet[1]) + world.fluid_height(feet, kind) - self.position.y;
        if input.jump {
            if self.on_ground && depth <= 0.4 && self.jump_delay == 0 {
                self.jump(world, input, abilities);
            } else {
                self.velocity.y += 0.04;
            }
        }
        if input.sneak && self.in_water {
            self.velocity.y -= 0.04;
        }
        if self.pose == Pose::Swimming {
            let look = -f64::from(input.pitch).to_radians().sin();
            let above = (self.position + DVec3::Y * 0.9).floor().as_ivec3().to_array();
            if look <= 0.0 || input.jump || world.state(above).fluid == Fluid::Water {
                self.velocity.y += (look - self.velocity.y) * if look < -0.2 { 0.085 } else { 0.06 };
            }
        }
        let falling = self.velocity.y <= 0.0;
        let wade = if self.in_lava && !self.in_water { 0.0 } else { abilities.wade * if self.on_ground { 1.0 } else { 0.5 } };
        self.accelerate(wish, 0.02 + (abilities.walk_speed - 0.02) * wade, input.yaw);
        self.advance(world, input, abilities);
        if self.in_water {
            let drag = if self.sprinting { 0.9 } else { 0.8 };
            let drag = if abilities.dolphin { 0.96 } else { drag + (0.546 - drag) * wade };
            self.velocity *= DVec3::new(drag, 0.8, drag);
        } else if depth <= 0.4 {
            self.velocity *= DVec3::new(0.5, 0.8, 0.5);
        } else {
            self.velocity *= 0.5;
        }
        if !self.sprinting || self.in_lava {
            let sink = if self.in_lava { abilities.gravity / 4.0 } else { abilities.gravity / 16.0 };
            let slow =
                self.in_water && falling && (self.velocity.y - 0.005).abs() >= 0.003 && (self.velocity.y - sink).abs() < 0.003;
            self.velocity.y = if slow { -0.003 } else { self.velocity.y - sink };
        }
        // Climbs out onto a bank that is not too high.
        if self.against_wall {
            let rise = DVec3::new(self.velocity.x, self.velocity.y + 0.6 - self.position.y + start, self.velocity.z);
            let area = collide::shifted(shrink(self.bounds(), 1e-7), rise);
            if boxes(world, area).is_empty() && !cells(area).any(|c| world.state(c).fluid != Fluid::None) {
                self.velocity.y = 0.3;
            }
        }
    }

    fn fly(&mut self, world: &World, input: &Input, abilities: &Abilities, wish: DVec2) {
        let lift = f64::from(u8::from(input.jump)) - f64::from(u8::from(input.sneak));
        self.velocity.y += lift * abilities.fly_speed * 3.0;
        self.accelerate(wish, abilities.fly_speed * if self.sprinting { 2.0 } else { 1.0 }, input.yaw);
        self.advance(world, input, abilities);
        self.velocity *= DVec3::new(0.91, 0.6, 0.91);
    }

    /// Moves by the velocity, as far as nothing is in the way.
    fn advance(&mut self, world: &World, input: &Input, abilities: &Abilities) {
        if abilities.spectator {
            self.position += self.velocity;
            (self.on_ground, self.against_wall) = (false, false);
            return;
        }
        let mut wanted = self.velocity;
        if let Some((sideways, up)) = self.stuck.take() {
            wanted *= DVec3::new(sideways, up, sideways);
            self.velocity = DVec3::ZERO;
        }
        if input.sneak && self.on_ground && wanted.y <= 0.0 && !abilities.flying {
            wanted = self.stay_on_edge(world, wanted, abilities.step_height);
        }
        let area = self.bounds();
        let mut moved = sweep(world, area, wanted);
        let blocked = |moved: DVec3| (moved.x - wanted.x).abs() > 1e-7 || (moved.z - wanted.z).abs() > 1e-7;
        let lands = |moved: DVec3| wanted.y < 0.0 && (moved.y - wanted.y).abs() > 1e-7;
        if blocked(moved) && (self.on_ground || lands(moved)) {
            // Up, along and down again, if that leads further than walking against the step.
            let up = sweep(world, area, DVec3::Y * abilities.step_height);
            let along = sweep(world, collide::shifted(area, up), DVec3::new(wanted.x, 0.0, wanted.z));
            let raised = up + along;
            let down = sweep(world, collide::shifted(area, raised), DVec3::Y * (wanted.y.min(0.0) - up.y));
            let stepped = raised + down;
            if stepped.xz().length_squared() > moved.xz().length_squared() + 1e-9 {
                moved = stepped;
            }
        }
        self.position += moved;
        self.against_wall = blocked(moved);
        let hit_floor = wanted.y < 0.0 && moved.y > wanted.y + 1e-7;
        self.on_ground = hit_floor;
        if (moved.x - wanted.x).abs() > 1e-7 {
            self.velocity.x = 0.0;
        }
        if (moved.z - wanted.z).abs() > 1e-7 {
            self.velocity.z = 0.0;
        }
        let under =
            world.table.block(world.map.block((self.position - DVec3::Y * 0.2).floor().as_ivec3().to_array()).unwrap_or(0));
        if (moved.y - wanted.y).abs() > 1e-7 {
            let bounce = if hit_floor && !input.sneak { f64::from(under.bounce) } else { 0.0 };
            self.velocity.y = if self.velocity.y < 0.0 { -self.velocity.y * bounce } else { 0.0 };
        }
        let inside = world.table.block(world.map.block(self.position.floor().as_ivec3().to_array()).unwrap_or(0)).speed_factor;
        let below = (self.position - DVec3::Y * 0.500_001).floor().as_ivec3().to_array();
        let factor = if inside == 1.0 { world.table.block(world.map.block(below).unwrap_or(0)).speed_factor } else { inside };
        if !abilities.flying && !self.in_water {
            let factor = f64::from(factor) + (1.0 - f64::from(factor)) * abilities.stride;
            self.velocity.x *= factor;
            self.velocity.z *= factor;
        }
        if !abilities.flying {
            let touched = cells(shrink(self.bounds(), 1e-5));
            self.stuck = touched.filter_map(|c| world.surfaces.sticky[usize::from(world.state(c).block)]).next();
        }
    }

    /// Shortens a sneaking player's step so that there is still ground below.
    fn stay_on_edge(&self, world: &World, wanted: DVec3, step_height: f64) -> DVec3 {
        let safe = |x: f64, z: f64| {
            let area = collide::shifted(shrink(self.bounds(), 1e-7), DVec3::new(x, 0.0, z));
            !boxes(world, [area[0], area[1] - step_height, area[2], area[3], area[1], area[5]]).is_empty()
        };
        let shorten = |v: f64| if v.abs() <= 0.05 { 0.0 } else { v - 0.05 * v.signum() };
        let (mut x, mut z) = (wanted.x, wanted.z);
        while x != 0.0 && !safe(x, 0.0) {
            x = shorten(x);
        }
        while z != 0.0 && !safe(0.0, z) {
            z = shorten(z);
        }
        while x != 0.0 && z != 0.0 && !safe(x, z) {
            (x, z) = (shorten(x), shorten(z));
        }
        DVec3::new(x, wanted.y, z)
    }
}

#[cfg(test)]
mod tests;
