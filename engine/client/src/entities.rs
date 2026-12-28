//! Mobs, players, dropped items and everything else that moves.

use std::collections::HashMap;

use frost_net::{Attribute, Change, Data, Item, Nbt, V26_2, V26_4, before};
use frost_physics::{World, sweep};
use glam::{DVec3, Mat4, Quat, Vec3};

use crate::facts::{Facts, Shape};

#[derive(Clone, Debug)]
pub struct Entity {
    pub id: i32,
    pub uuid: [u8; 16],
    /// Name in the `entity_type` registry.
    pub kind: String,
    /// What came with it: the block of falling sand, the side of a painting, who threw it.
    pub extra: i32,
    /// Width, height and height of the eyes for the usual size.
    pub size: [f64; 3],
    /// How many times larger than usual it is. The size counts it already.
    pub scale: f64,
    /// Where riders sit, and how far the own feet are below that when it sits itself.
    seats: Vec<[f64; 3]>,
    pub sits: f64,
    /// Where the server has it.
    server: DVec3,
    pub position: DVec3,
    pub before: DVec3,
    pub velocity: DVec3,
    pub on_ground: bool,
    /// Ticks left to reach the server's place and look.
    steps: u32,
    goal: [f32; 3],
    pub yaw: [f32; 2],
    pub pitch: [f32; 2],
    pub head: [f32; 2],
    /// Living things turn their body after their feet and head. The last tick and this one.
    pub body: [f32; 2],
    pub age: u32,
    /// How far the legs have gone and how much they swing.
    pub walked: [f32; 2],
    pub stride: [f32; 2],
    /// Ticks since the arm started to swing, and which one.
    pub swing: Option<(u32, bool)>,
    /// Ticks for which it stays red.
    pub hurt: u32,
    pub dying: u32,
    /// Ticks since it began to use what it holds.
    pub used: u32,
    /// Ticks since a jump, a bite or something else that the server announced.
    pub event: [u32; 2],
    /// Statuses that the server has announced, and the age at that time.
    told: Vec<(u8, u32)>,
    /// What it does and did before, see `poses`, and for how many ticks.
    pub stance: [&'static str; 2],
    pub stance_age: u32,
    /// The server lets nothing move.
    pub still: bool,
    /// Stands or swims in water.
    pub wet: bool,
    /// How near a creeper is to exploding, in the last tick and this one.
    pub swell: [u32; 2],
    /// How far a guardian has drawn in its spikes.
    pub spikes: [f32; 2],
    /// Ticks for which a guardian has aimed at something.
    pub aimed: u32,
    pub data: Vec<Option<Data>>,
    pub equipment: [Option<Item>; 8],
    pub riders: Vec<i32>,
    pub vehicle: Option<i32>,
    pub led_by: Option<i32>,
    pub attributes: HashMap<u16, Attribute>,
    /// The player steers it, so its place comes from here.
    pub mine: bool,
    /// Ticks since the rider made it run, and how long that lasts.
    pub boost: Option<(u32, u32)>,
    /// How far the oars of a boat have moved.
    pub rowed: [[f32; 2]; 2],
    /// Ticks with open wings.
    pub glides: u32,
    /// The form a display had before it began to change, the tick when that starts, and how many it takes.
    morph: Option<(Form, u32, u32)>,
}

/// Place, size and two turns of a display entity.
pub type Form = (Vec3, Vec3, [Quat; 2]);

/// Things that fly or fall by themselves between two messages: gravity, drag, and whether air is all they go through.
fn flight(kind: &str) -> Option<(f64, f64, bool)> {
    Some(match kind {
        "item" => (0.04, 0.98, true),
        "tnt" | "falling_block" => (0.04, 0.98, true),
        "experience_orb" => (0.03, 0.98, true),
        "arrow" | "spectral_arrow" | "trident" => (0.05, 0.99, true),
        "snowball" | "egg" | "ender_pearl" => (0.03, 0.99, false),
        "splash_potion" | "lingering_potion" => (0.05, 0.99, false),
        "experience_bottle" => (0.07, 0.99, false),
        "llama_spit" => (0.06, 0.99, false),
        "fireball" | "small_fireball" | "dragon_fireball" | "wither_skull" | "wind_charge" | "breeze_wind_charge" => {
            (0.0, 1.0, false)
        }
        "firework_rocket" | "shulker_bullet" => (0.0, 1.0, false),
        "fishing_bobber" => (0.03, 0.92, true),
        _ => return None,
    })
}

/// The shorter way from one direction to another, in degrees.
pub fn turn(from: f32, to: f32) -> f32 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

pub fn between([from, to]: [f32; 2], partial: f32) -> f32 {
    from + turn(from, to) * partial
}

impl Entity {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        facts: &Facts,
        id: i32,
        uuid: [u8; 16],
        kind: u16,
        position: [f64; 3],
        velocity: [f64; 3],
        look: [f32; 2],
        head: f32,
        extra: i32,
    ) -> Self {
        let kind = facts.name("entity_type", kind).to_owned();
        let position = position.into();
        let Shape(width, height, eyes, seats, [_, sits, _]) = facts.shape(&kind);
        Self {
            size: [width, height, eyes],
            scale: 1.0,
            seats,
            sits,
            id,
            uuid,
            kind,
            extra,
            server: position,
            position,
            before: position,
            velocity: velocity.into(),
            on_ground: false,
            steps: 0,
            goal: [look[0], look[1], head],
            yaw: [look[0]; 2],
            pitch: [look[1]; 2],
            head: [head; 2],
            body: [head; 2],
            age: 0,
            walked: [0.0; 2],
            stride: [0.0; 2],
            swing: None,
            hurt: 0,
            dying: 0,
            used: 0,
            event: [1000; 2],
            told: Vec::new(),
            stance: [""; 2],
            stance_age: 100,
            wet: false,
            still: false,
            swell: [0; 2],
            spikes: [0.0; 2],
            aimed: 0,
            data: Vec::new(),
            equipment: Default::default(),
            riders: Vec::new(),
            vehicle: None,
            led_by: None,
            attributes: HashMap::new(),
            mine: false,
            boost: None,
            rowed: [[0.0; 2]; 2],
            glides: 0,
            morph: None,
        }
    }

    /// Where the newest version of Minecraft has what this one has at `index`. The rest of Frost asks for that.
    fn newest_index(&self, index: u8) -> u8 {
        match self.kind.as_str() {
            "slime" | "magma_cube" if before(V26_2) && index == 16 => 18,
            "zombie_villager" if before(V26_4) && index >= 19 => index + 1,
            _ => index,
        }
    }

    pub fn value(&self, index: usize) -> Option<&Nbt> {
        match self.data.get(index)?.as_ref()? {
            Data::Value(value) => Some(value),
            Data::Item(_) => None,
        }
    }

    pub fn number(&self, index: usize) -> i64 {
        self.value(index).and_then(Nbt::int).unwrap_or(0)
    }

    pub fn item(&self, index: usize) -> Option<&Item> {
        match self.data.get(index)?.as_ref()? {
            Data::Item(item) => item.as_ref(),
            Data::Value(_) => None,
        }
    }

    pub fn is_display(&self) -> bool {
        self.kind.ends_with("_display")
    }

    /// Ticks to reach a new place.
    fn glide(&self) -> u32 {
        if self.is_display() { self.number(10).clamp(1, 59) as u32 } else { 3 }
    }

    fn form(&self, partial: f32) -> Form {
        let vector = |i, default| self.floats::<3>(i).map_or(default, Vec3::from_array);
        let turn = |i| self.floats::<4>(i).map_or(Quat::IDENTITY, |q| Quat::from_array(q).normalize());
        let goal = (vector(11, Vec3::ZERO), vector(12, Vec3::ONE), [turn(13), turn(14)]);
        let Some((from, start, ticks)) = self.morph else { return goal };
        let way = ((self.age as f32 - start as f32 + partial) / ticks as f32).clamp(0.0, 1.0);
        let turns = [from.2[0].slerp(goal.2[0], way), from.2[1].slerp(goal.2[1], way)];
        (from.0.lerp(goal.0, way), from.1.lerp(goal.1, way), turns)
    }

    /// How a display entity is moved, turned and stretched from its place.
    pub fn transform(&self, partial: f32) -> Mat4 {
        let (place, size, [first, last]) = self.form(partial);
        Mat4::from_translation(place) * Mat4::from_quat(first) * Mat4::from_scale(size) * Mat4::from_quat(last)
    }

    /// The numbers of a list, such as the angles of an armour stand.
    pub fn floats<const N: usize>(&self, index: usize) -> Option<[f32; N]> {
        let list: Vec<f32> = self.value(index)?.list().iter().map(|v| v.float().unwrap_or(0.0) as f32).collect();
        list.try_into().ok()
    }

    /// The place of a block.
    pub fn block(&self, index: usize) -> Option<[i32; 3]> {
        let list: Vec<i32> = self.value(index)?.list().iter().filter_map(|v| v.int().map(|v| v as i32)).collect();
        list.try_into().ok()
    }

    /// The plain text of its name tag.
    pub fn name(&self) -> Option<&str> {
        let name = self.value(2)?;
        name.str().or_else(|| name.get("text")?.str())
    }

    /// Remembers an announcement. Those that this returns `true` for need nothing else.
    fn tell(&mut self, status: u8) -> bool {
        self.told.retain(|t| t.0 != status);
        self.told.push((status, self.age));
        !matches!(status, 1 | 3 | 4)
    }

    /// Ticks since the server announced it last.
    pub fn since(&self, status: u8) -> Option<u32> {
        self.told.iter().find(|t| t.0 == status).map(|t| self.age - t.1)
    }

    /// Whether an iron golem holds a poppy.
    pub fn flower(&self) -> bool {
        self.since(11).is_some_and(|t| t < 400 && self.since(34).is_none_or(|put| put > t))
    }

    pub fn flag(&self, bit: u8) -> bool {
        self.number(0) >> bit & 1 != 0
    }

    pub fn set_flag(&mut self, bit: u8) {
        let flags = self.number(0) | 1 << bit;
        if let Some(first) = self.data.first_mut() {
            *first = Some(Data::Value(Nbt::Int(flags)));
        }
    }

    pub fn sneaking(&self) -> bool {
        self.number(6) == 5
    }

    pub fn is_living(&self) -> bool {
        // Only living things have a health.
        !self.is_display() && matches!(self.value(9), Some(Nbt::Float(_))) || !self.is_display() && self.value(14).is_some()
    }

    pub fn is_baby(&self) -> bool {
        match self.kind.as_str() {
            "piglin" => self.number(17) != 0,
            "zombie" | "husk" | "drowned" | "frostbite" | "zombie_villager" | "zombified_piglin" | "zoglin" => {
                self.number(16) != 0
            }
            "armor_stand" => self.number(15) & 1 != 0,
            kind if AGEABLE.contains(&kind) => self.number(16) != 0,
            _ => false,
        }
    }

    /// The space it takes in its present state.
    pub fn resize(&mut self, scale: f64) {
        self.size = self.size.map(|s| s * scale / self.scale);
        self.scale = scale;
    }

    /// The space in which its picture is, with wings, tails and what lies between two ticks.
    pub fn reach(&self) -> [DVec3; 2] {
        let [x1, y1, z1, x2, y2, z2] = self.bounds();
        let (low, high) = (DVec3::new(x1, y1, z1), DVec3::new(x2, y2, z2));
        let more = (high - low).max_element() * 0.75 + 1.0;
        [low.min(low - self.position + self.before) - more, high.max(high - self.position + self.before) + more]
    }

    /// Whether it may show something far from where it is, such as a rope or a beam, or has any size that a server gives it.
    pub fn reaches_far(&self) -> bool {
        let far = ["guardian", "end_crystal", "dragon", "_display", "bobber", "lightning"];
        self.led_by.is_some() || far.iter().any(|part| self.kind.contains(part))
    }

    pub fn bounds(&self) -> [f64; 6] {
        let [mut width, mut height, _] = self.size;
        let scale = match self.kind.as_str() {
            "slime" | "magma_cube" | "sulfur_cube" => self.number(18).clamp(1, 127) as f64,
            _ if self.is_baby() => 0.5,
            _ => 1.0,
        };
        if self.kind == "player" {
            height = match self.number(6) {
                5 => 1.5,
                1 | 3 | 4 => 0.6,
                _ => 1.8,
            } * self.scale;
        }
        (width, height) = (width * scale, height * scale);
        let p = self.position;
        [p.x - width / 2.0, p.y, p.z - width / 2.0, p.x + width / 2.0, p.y + height, p.z + width / 2.0]
    }

    pub fn place(&self, partial: f32) -> DVec3 {
        self.before.lerp(self.position, partial.into())
    }

    fn go(&mut self, to: DVec3) {
        self.server = to;
        if self.mine {
            return;
        }
        self.steps = self.glide();
        if to.distance_squared(self.position) > 64.0 * 64.0 {
            (self.position, self.before, self.steps) = (to, to, 0);
        }
    }

    pub fn change(&mut self, change: Change) {
        match change {
            Change::Moved { by, look, on_ground } => {
                self.on_ground = on_ground;
                self.go(self.server + DVec3::from(by));
                if let Some([yaw, pitch]) = look {
                    (self.goal[0], self.goal[1]) = (yaw, pitch);
                }
            }
            Change::Placed { position, look: [yaw, pitch], head, on_ground } => {
                self.on_ground = on_ground;
                self.go(position.into());
                self.goal = [yaw, pitch, head];
            }
            Change::Teleported { to, on_ground } => {
                let old = (self.server.to_array(), self.velocity.to_array());
                let (position, velocity, yaw, pitch) = to.apply(old.0, old.1, self.goal[0], self.goal[1]);
                self.on_ground = on_ground;
                self.velocity = velocity.into();
                self.go(position.into());
                (self.goal[0], self.goal[1]) = (yaw, pitch);
            }
            Change::Looks { look: [yaw, pitch], on_ground } => {
                self.on_ground = on_ground;
                self.steps = self.steps.max(self.glide());
                (self.goal[0], self.goal[1]) = (yaw, pitch);
            }
            Change::Head(head) => {
                self.steps = self.steps.max(3);
                self.goal[2] = head;
            }
            Change::Velocity(velocity) => self.velocity = velocity.into(),
            Change::Pushed(push) => self.velocity += DVec3::from(push),
            Change::Data(values) => {
                let form = self.form(0.0);
                let begins = self.is_display() && values.iter().any(|v| v.0 == 8);
                for (index, value) in values {
                    let index = usize::from(self.newest_index(index));
                    if index == 18 && matches!(self.kind.as_str(), "pig" | "strider") {
                        let length = if let Data::Value(value) = &value { value.int().unwrap_or(0) } else { 0 };
                        self.boost = u32::try_from(length).ok().filter(|l| *l > 0).map(|l| (0, l));
                    }
                    self.data.resize_with(self.data.len().max(index + 1), || None);
                    self.data[index] = Some(value);
                }
                if begins {
                    let start = i64::from(self.age).saturating_add(self.number(8)).clamp(0, u32::MAX.into()) as u32;
                    let ticks = self.number(9).clamp(0, 1 << 20) as u32;
                    self.morph = (ticks > 0 && self.age > 0).then_some((form, start, ticks));
                }
            }
            Change::Equipment(items) => {
                for (slot, item) in items {
                    if let Some(place) = self.equipment.get_mut(usize::from(slot)) {
                        *place = item;
                    }
                }
            }
            Change::Swing { off_hand } => self.swing = Some((0, off_hand)),
            Change::Hurt { .. } => self.hurt = 10,
            Change::Status(status) if self.tell(status) => {}
            Change::Status(3) => self.dying = self.dying.max(1),
            // An iron golem hits, a rabbit jumps.
            Change::Status(1 | 4) => self.event[0] = 0,
            Change::Status(_) => {}
            Change::Attributes(values) => self.attributes.extend(values.into_iter().map(|a| (a.id, a))),
            // Known to the whole crowd.
            Change::Riders(_) => {}
            Change::Led(by) => self.led_by = by,
        }
    }

    /// One tick of the player's own body, whose place is known here first.
    pub fn follow(&mut self, position: DVec3, [yaw, pitch]: [f32; 2], on_ground: bool, world: &World) {
        (self.server, self.steps, self.goal, self.on_ground) = (position, 1, [yaw, pitch, yaw], on_ground);
        self.tick(world);
    }

    /// Goes where the player steers it.
    pub fn drive(&mut self, position: DVec3, yaw: f32, pitch: f32, on_ground: bool) {
        (self.position, self.on_ground, self.steps) = (position, on_ground, 0);
        (self.yaw[1], self.pitch[1], self.goal) = (yaw, pitch, [yaw, pitch, yaw]);
        self.head[1] = yaw;
        self.stroll();
        self.body[1] = yaw;
    }

    /// A tick in which nothing happens to it.
    fn rest(&mut self) {
        self.before = self.position;
        [self.yaw[0], self.pitch[0], self.head[0], self.body[0]] = [self.yaw[1], self.pitch[1], self.head[1], self.body[1]];
        (self.walked[0], self.stride[0]) = (self.walked[1], self.stride[1]);
    }

    fn tick(&mut self, world: &World) {
        self.age += 1;
        self.before = self.position;
        [self.yaw[0], self.pitch[0], self.head[0], self.body[0]] = [self.yaw[1], self.pitch[1], self.head[1], self.body[1]];
        let flies = flight(&self.kind).filter(|_| self.steps == 0 && self.vehicle.is_none() && !self.mine);
        if self.steps > 0 {
            let part = 1.0 / self.steps as f32;
            self.position += (self.server - self.position) * f64::from(part);
            self.yaw[1] += turn(self.yaw[1], self.goal[0]) * part;
            self.pitch[1] += (self.goal[1] - self.pitch[1]) * part;
            self.head[1] += turn(self.head[1], self.goal[2]) * part;
            self.steps -= 1;
        } else if let Some((gravity, drag, collides)) = flies {
            self.fly(world, gravity, drag, collides);
        }
        if !self.mine {
            self.stroll();
        }
        for (rowed, moves) in self.rowed.iter_mut().zip([11, 12]) {
            let moves = matches!(self.data.get(moves), Some(Some(Data::Value(v))) if v.int() == Some(1));
            *rowed = [rowed[1], if moves { rowed[1] + std::f32::consts::PI / 8.0 } else { 0.0 }];
        }
        self.boost = self.boost.map(|(t, length)| (t + 1, length)).filter(|b| b.0 <= b.1);
        self.glides = if self.flag(7) { self.glides + 1 } else { 0 };
        self.swing = self.swing.map(|(t, hand)| (t + 1, hand)).filter(|s| s.0 < 6);
        self.hurt = self.hurt.saturating_sub(1);
        if self.dying > 0 || self.is_living() && matches!(self.value(9), Some(Nbt::Float(h)) if *h <= 0.0) {
            self.dying += 1;
        }
        self.used = if self.is_living() && self.number(8) & 1 != 0 { self.used + 1 } else { 0 };
        self.event = self.event.map(|e| e.saturating_add(1));
        let stance = crate::poses::stance(self);
        self.stance_age += 1;
        if stance != self.stance[0] {
            // What is met sitting has sat for long. Only wardens come into being out of the ground.
            let long = self.age <= 2 && stance != "emerges";
            (self.stance, self.stance_age) = ([stance, self.stance[0]], if long { 100 } else { 0 });
        }
        match self.kind.as_str() {
            "frog" | "axolotl" => {
                self.wet = world.fluid_height(self.position.floor().as_ivec3().to_array(), frost_world::Fluid::Water) > 0.0
            }
            "creeper" => {
                let lit = self.number(16) > 0 || self.number(18) != 0;
                self.swell = [self.swell[1], if lit { (self.swell[1] + 1).min(30) } else { self.swell[1].saturating_sub(1) }];
            }
            "guardian" | "elder_guardian" => {
                let goal = f32::from(u8::from(self.number(16) != 0));
                self.spikes = [self.spikes[1], self.spikes[1] + (goal - self.spikes[1]) * 0.15];
                self.aimed = if self.number(17) != 0 { self.aimed + 1 } else { 0 };
            }
            _ => {}
        }
    }

    /// Legs and body follow what it has moved in this tick.
    fn stroll(&mut self) {
        let moved = self.position - self.before;
        let distance = moved.x.hypot(moved.z) as f32;
        self.stride[0] = self.stride[1];
        self.walked[0] = self.walked[1];
        let target = if self.vehicle.is_some() { 0.0 } else { (distance * 4.0).min(1.0) };
        self.stride[1] += (target - self.stride[1]) * 0.4;
        self.walked[1] += self.stride[1];
        // The body follows the way it goes. Standing still, it follows the head when that is too far aside.
        let wanted = if distance > 0.05 {
            let way = (-moved.x).atan2(moved.z).to_degrees() as f32;
            // Going backwards does not turn the body around.
            if turn(self.head[1], way).abs() > 95.0 { way + 180.0 } else { way }
        } else {
            self.body[1]
        };
        self.body[1] += turn(self.body[1], wanted) * 0.3;
        let ahead = turn(self.body[1], self.head[1]);
        self.body[1] += ahead - ahead.clamp(-50.0, 50.0);
    }

    fn fly(&mut self, world: &World, gravity: f64, drag: f64, collides: bool) {
        let floats = self.number(5) != 0;
        let stuck = self.kind.ends_with("arrow") && self.number(10) != 0 || self.kind == "trident" && self.number(10) != 0;
        if stuck {
            return;
        }
        if !floats {
            self.velocity.y -= gravity;
        }
        let step = if collides { sweep(world, self.bounds(), self.velocity) } else { self.velocity };
        self.on_ground = collides && step.y != self.velocity.y && self.velocity.y < 0.0;
        for axis in 0..3 {
            if step[axis] != self.velocity[axis] {
                self.velocity[axis] = 0.0;
            }
        }
        self.position += step;
        self.server = self.position;
        self.velocity *= drag;
        if self.on_ground {
            self.velocity.x *= 0.6;
            self.velocity.z *= 0.6;
        }
        if self.kind.ends_with("arrow") && step.length_squared() > 1e-6 {
            self.yaw[1] = step.x.atan2(step.z).to_degrees() as f32;
            self.pitch[1] = step.y.atan2(step.x.hypot(step.z)).to_degrees() as f32;
            self.goal = [self.yaw[1], self.pitch[1], self.head[1]];
        }
    }
}

const AGEABLE: [&str; 40] = [
    "armadillo",
    "axolotl",
    "bee",
    "camel",
    "camel_husk",
    "cat",
    "chicken",
    "cow",
    "dolphin",
    "donkey",
    "fox",
    "frog",
    "glow_squid",
    "goat",
    "happy_ghast",
    "hoglin",
    "horse",
    "llama",
    "mooshroom",
    "mule",
    "nautilus",
    "ocelot",
    "panda",
    "parrot",
    "pig",
    "polar_bear",
    "rabbit",
    "sheep",
    "skeleton_horse",
    "sniffer",
    "squid",
    "strider",
    "trader_llama",
    "turtle",
    "villager",
    "wandering_trader",
    "wolf",
    "zombie_horse",
    "zombie_nautilus",
    "sulfur_cube",
];

#[derive(Debug, Default)]
pub struct Crowd {
    pub all: HashMap<i32, Entity>,
}

/// From the place of a vehicle to the feet of a rider, who sits `sits` below its seat.
pub fn seat(vehicle: &Entity, sits: f64, place: usize) -> DVec3 {
    let kind = vehicle.kind.as_str();
    let alone = vehicle.riders.len() < 2;
    let own = vehicle.seats.get(place).or(vehicle.seats.last()).copied().unwrap_or([0.0, vehicle.size[1], 0.0]);
    let [x, y, z] = match kind {
        kind if crate::ride::is_boat(kind) => {
            let height = if kind.ends_with("_raft") { 0.5 } else { 0.1875 };
            let bow = match (alone, place) {
                (true, _) if kind.contains("_chest_") => 0.15,
                (true, _) => 0.0,
                (_, 0) => 0.2,
                _ => -0.6,
            };
            [0.0, height, bow]
        }
        "camel" | "camel_husk" => {
            // Sitting it is lower.
            let height = vehicle.size[1] - if vehicle.number(20) < 0 { 1.81 } else { 0.38 };
            [0.0, height, if place == 0 { 0.5 } else { -0.7 }]
        }
        _ => own,
    };
    let small = if vehicle.is_baby() { 0.5 } else { 1.0 };
    let (sin, cos) = f64::from(vehicle.yaw[1]).to_radians().sin_cos();
    DVec3::new(x * cos - z * sin, y, z * cos + x * sin) * small - DVec3::Y * sits
}

impl Crowd {
    pub fn riders(&mut self, vehicle: i32, riders: Vec<i32>) {
        for rider in self.all.values_mut().filter(|e| e.vehicle == Some(vehicle)) {
            rider.vehicle = None;
        }
        for rider in &riders {
            if let Some(entity) = self.all.get_mut(rider) {
                entity.vehicle = Some(vehicle);
            }
        }
        if let Some(entity) = self.all.get_mut(&vehicle) {
            entity.riders = riders;
        }
    }

    /// `still`: only players move, and what they ride.
    pub fn tick(&mut self, world: &World, still: bool) {
        let players: Vec<i32> =
            self.all.values().filter(|e| e.kind == "player").flat_map(|e| [e.id, e.vehicle.unwrap_or(e.id)]).collect();
        for e in self.all.values_mut() {
            e.still = still && !players.contains(&e.id);
            if e.still { e.rest() } else { e.tick(world) }
        }
        self.place_riders(|_| true);
    }

    /// Everybody on a vehicle that has just moved.
    pub fn seat_all(&mut self, vehicle: i32) {
        self.place_riders(|id| id == vehicle);
    }

    fn place_riders(&mut self, on: impl Fn(i32) -> bool) {
        let seats = self.all.values().filter(|e| e.vehicle.is_some_and(&on)).filter_map(|e| {
            let vehicle = self.all.get(&e.vehicle?)?;
            let place = vehicle.riders.iter().position(|r| *r == e.id)?;
            Some((e.id, vehicle.position + seat(vehicle, e.sits, place)))
        });
        for (rider, place) in seats.collect::<Vec<_>>() {
            if let Some(rider) = self.all.get_mut(&rider) {
                (rider.position, rider.server) = (place, place);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_take_the_shorter_way() {
        assert_eq!(turn(170.0, -170.0), 20.0);
        assert_eq!(turn(-170.0, 170.0), -20.0);
        assert_eq!(between([350.0, 370.0], 0.5), 360.0);
    }

    #[test]
    fn a_display_changes_over_its_ticks() {
        let facts = Facts::default();
        let mut e = Entity::new(&facts, 1, [0; 16], 0, [0.0; 3], [0.0; 3], [0.0; 2], 0.0, 0);
        (e.kind, e.age) = ("text_display".into(), 10);
        let size = |v: i64| Data::Value(Nbt::List(vec![Nbt::Int(v); 3]));
        let number = |v| Data::Value(Nbt::Int(v));
        e.change(Change::Data(vec![(12, size(1))]));
        e.change(Change::Data(vec![(8, number(2)), (9, number(4)), (12, size(3))]));
        let mut at = |age, partial| {
            e.age = age;
            e.transform(partial).x_axis.x
        };
        assert_eq!([at(10, 0.0), at(12, 0.0), at(14, 0.0), at(14, 1.0), at(40, 0.0)], [1.0, 1.0, 2.0, 2.5, 3.0]);
    }

    #[test]
    fn mobs_reach_the_place_the_server_says_in_three_ticks() {
        let (map, table) = (frost_world::ChunkMap::new(0, 1), frost_world::BlockTable::default());
        let surfaces = frost_physics::Surfaces::new(&table);
        let world = World { map: &map, table: &table, surfaces: &surfaces, on_lava: false, moving: &[] };
        let facts = Facts::default();
        let mut cow = Entity::new(&facts, 1, [0; 16], 0, [0.0; 3], [0.0; 3], [0.0; 2], 0.0, 0);
        cow.change(Change::Moved { by: [0.3, 0.0, 0.0], look: None, on_ground: true });
        cow.change(Change::Moved { by: [0.3, 0.0, 0.0], look: Some([90.0, 0.0]), on_ground: true });
        for _ in 0..3 {
            cow.tick(&world);
        }
        assert!((cow.position.x - 0.6).abs() < 1e-9 && (cow.yaw[1] - 90.0).abs() < 1e-3, "{cow:?}");
        assert!(cow.stride[1] > 0.0, "the legs move");
    }
}
