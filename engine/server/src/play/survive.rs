//! Playing for survival: health and hunger, tools, what lies on the ground, and windows.

use std::collections::HashMap;

use frost_net::{Bad, Item, Nbt, Reader, Writer};
use frost_physics::{Surfaces, sweep};
use frost_world::{Fluid, flags};
use glam::DVec3;
use serde_json::Value;

use super::{Player, World, chunk_of, middle, now, place};
use crate::bag::{self, HOTBAR, Kind, OFF_HAND, SLOTS, Window};
use crate::craft::Recipes;
use crate::facts::Facts;
use crate::grow::chance;
use crate::land::random::Random;
use crate::land::rules::Rules;
use crate::loot::Case;
use crate::save;

/// Ticks until something on the ground is gone.
const AGE: i32 = 6000;
/// How far things on the ground are shown, squared.
pub const SEEN: f64 = 96.0 * 96.0;

/// What only survival needs of Minecraft's files.
pub struct Ways {
    pub recipes: Recipes,
    pub surfaces: Surfaces,
    /// How many ticks each kind of fuel burns.
    pub burning: HashMap<String, i32>,
    pub random: Random,
}

impl Ways {
    pub fn new(rules: &Rules, facts: &Facts) -> Result<Self, String> {
        let surfaces = Surfaces::new(&facts.table);
        let kind = "context_int_provider/cooking";
        let names = rules.list(kind).into_iter().filter(|n| n.starts_with("time_"));
        // The whole time. Faster fires need half of it, which is known to those who bake.
        let time = |n: String| Ok((format!("minecraft:cooking/{n}"), rules.read(kind, &n)?["left"].as_i64().unwrap_or(0) as i32));
        let burning = names.map(time).collect::<Result<_, String>>()?;
        Ok(Self { burning, recipes: Recipes::new(rules, facts)?, surfaces, random: Random::new(now()) })
    }
}

/// How much is seen of a harm: whether armour helps against it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Harm {
    Blow,
    Fire,
    /// Falling, drowning, hunger: armour does not help.
    Inner,
    /// Beyond the bottom of the world.
    End,
}

/// The state of the player's body.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub health: f32,
    pub food: i32,
    pub saturation: f32,
    /// How tired the player is. Four cost a part of the food.
    pub tired: f32,
    /// Ticks until hunger or a full stomach does something.
    pace: i32,
    /// Ticks under water that are left.
    air: i32,
    /// Ticks on fire that are left.
    pub burning: i32,
    /// How far the player has fallen.
    pub fallen: f64,
    guard: Guard,
    /// Experience: the level, and points since then.
    pub level: i32,
    pub earned: i32,
}

/// Soon after a blow only a harder one harms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guard {
    safe: i32,
    last: f32,
}

impl Guard {
    pub fn tick(&mut self) {
        self.safe = (self.safe - 1).max(0);
    }

    /// The part of a blow that counts.
    pub fn lands(&mut self, much: f32) -> f32 {
        let more = if self.safe > 10 { much - self.last } else { much };
        if more <= 0.0 {
            return 0.0;
        }
        if self.safe <= 10 {
            self.safe = 20;
        }
        self.last = much;
        more
    }
}

/// What armour, by its protection and toughness, lets through.
pub fn protected(harm: Harm, much: f32, [armor, tough]: [f32; 2]) -> f32 {
    match harm {
        Harm::Blow | Harm::Fire => much * (1.0 - (armor / 5.0).max(armor - 4.0 * much / (tough + 8.0)).min(20.0) / 25.0),
        Harm::Inner | Harm::End => much,
    }
}

impl Default for Body {
    fn default() -> Self {
        Self {
            health: 20.0,
            food: 20,
            saturation: 5.0,
            tired: 0.0,
            pace: 0,
            air: 300,
            burning: 0,
            fallen: 0.0,
            guard: Guard::default(),
            level: 0,
            earned: 0,
        }
    }
}

/// What is around the body.
#[derive(Clone, Copy, Debug, Default)]
pub struct Around {
    pub eyes_in_water: bool,
    pub wet: bool,
    pub in_lava: bool,
    pub in_fire: bool,
    /// Cactus and berries, hot ground, a wall around the head.
    pub stings: bool,
    hot_ground: bool,
    pub stuck: bool,
    below: bool,
}

impl Body {
    /// One tick. Returns what harms, with how much.
    fn tick(&mut self, difficulty: u8, around: Around) -> Vec<(Harm, f32)> {
        let mut harm = Vec::new();
        self.guard.tick();
        self.pace += 1;
        if self.tired >= 4.0 {
            self.tired -= 4.0;
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - 1.0).max(0.0);
            } else if difficulty > 0 {
                self.food = (self.food - 1).max(0);
            }
        }
        if difficulty == 0 {
            if self.pace % 20 == 0 {
                self.heal(1.0);
            }
            if self.pace % 10 == 0 {
                self.food = (self.food + 1).min(20);
            }
        } else if self.food >= 20 && self.saturation > 0.0 && self.health < 20.0 {
            if self.pace >= 10 {
                let spent = self.saturation.min(6.0);
                self.heal(spent / 6.0);
                self.tired += spent;
                self.pace = 0;
            }
        } else if self.food >= 18 && self.health < 20.0 {
            if self.pace >= 80 {
                self.heal(1.0);
                self.tired += 6.0;
                self.pace = 0;
            }
        } else if self.food == 0 {
            if self.pace >= 80 {
                let least = [20.0, 10.0, 1.0, 0.0][usize::from(difficulty.min(3))];
                if self.health > least {
                    harm.push((Harm::Inner, 1.0));
                }
                self.pace = 0;
            }
        } else {
            self.pace = 0;
        }
        self.air = if around.eyes_in_water { self.air - 1 } else { (self.air + 4).min(300) };
        if self.air <= -20 {
            self.air = 0;
            harm.push((Harm::Inner, 2.0));
        }
        if around.in_lava {
            self.burning = 300;
            self.fallen *= 0.5;
            harm.push((Harm::Fire, 4.0));
        } else if around.in_fire {
            self.burning = self.burning.max(160);
            harm.push((Harm::Fire, 1.0));
        }
        if around.wet {
            (self.burning, self.fallen) = (0, 0.0);
        }
        if self.burning > 0 {
            if self.burning % 20 == 0 && !around.in_lava {
                harm.push((Harm::Inner, 1.0));
            }
            self.burning -= 1;
        }
        if around.stings || around.hot_ground {
            harm.push((Harm::Blow, 1.0));
        }
        if around.stuck {
            harm.push((Harm::Inner, 1.0));
        }
        if around.below {
            harm.push((Harm::End, 4.0));
        }
        harm
    }

    fn heal(&mut self, by: f32) {
        self.health = (self.health + by).min(20.0);
    }

    /// Returns how much came through. `armor` is protection and toughness.
    fn hurt(&mut self, harm: Harm, much: f32, armor: [f32; 2]) -> f32 {
        if self.health <= 0.0 {
            return 0.0;
        }
        let through = protected(harm, self.guard.lands(much), armor);
        if through <= 0.0 {
            return 0.0;
        }
        self.health = (self.health - through).max(0.0);
        if harm == Harm::Blow {
            self.tired += 0.1;
        }
        through
    }

    pub fn eat(&mut self, food: i32, saturation: f32) {
        self.food = (self.food + food).min(20);
        self.saturation = (self.saturation + saturation).min(self.food as f32);
    }

    pub fn save(&self) -> Nbt {
        let float = |v: f32| Nbt::Float(v.into());
        save::compound([
            ("health", float(self.health)),
            ("food", Nbt::Int(self.food.into())),
            ("saturation", float(self.saturation)),
            ("tired", float(self.tired)),
            ("air", Nbt::Int(self.air.into())),
            ("burning", Nbt::Int(self.burning.into())),
            ("fallen", Nbt::Float(self.fallen)),
            ("level", Nbt::Int(self.level.into())),
            ("earned", Nbt::Int(self.earned.into())),
        ])
    }

    pub fn read(nbt: &Nbt) -> Self {
        let usual = Self::default();
        let float = |key: &str, usual: f32| nbt.get(key).and_then(Nbt::float).map_or(usual, |v| v as f32);
        let int = |key: &str, usual: i32| nbt.get(key).and_then(Nbt::int).map_or(usual, |v| v as i32);
        let [level, earned] = Self::read_level(nbt);
        Self {
            level,
            earned,
            health: float("health", usual.health).clamp(0.0, 20.0),
            food: int("food", usual.food).clamp(0, 20),
            saturation: float("saturation", usual.saturation).clamp(0.0, 20.0),
            tired: float("tired", 0.0).clamp(0.0, 40.0),
            air: int("air", usual.air).clamp(-20, 300),
            burning: int("burning", 0).clamp(0, 300),
            fallen: float("fallen", 0.0).max(0.0).into(),
            ..usual
        }
    }
}

/// Something that lies on the ground.
pub struct Lying {
    pub id: i32,
    /// Points of an orb of experience, 0 for an item.
    pub worth: i32,
    pub item: Item,
    pub position: DVec3,
    pub velocity: DVec3,
    pub age: i32,
    /// Ticks until it can be picked up.
    pub delay: i32,
    /// Whether the player knows of it.
    pub shown: bool,
    pub still: bool,
}

impl Lying {
    pub(super) fn bounds(&self) -> [f64; 6] {
        let p = self.position;
        [p.x - 0.125, p.y, p.z - 0.125, p.x + 0.125, p.y + 0.25, p.z + 0.125]
    }

    pub(super) fn data(&self) -> Writer {
        let packet = Writer::packet(102).var(self.id).u8(8);
        if self.worth > 0 {
            return packet.var(1).var(self.worth).u8(255);
        }
        let packet = packet.var(7);
        Item::show(Some(&self.item), packet).u8(255)
    }

    pub fn save(&self, facts: &Facts) -> Nbt {
        let floats = |v: DVec3| Nbt::List(v.to_array().map(Nbt::Float).to_vec());
        save::compound([
            ("item", save::item(&self.item, 0, facts)),
            ("Pos", floats(self.position)),
            ("Motion", floats(self.velocity)),
            ("Age", Nbt::Int(self.age.into())),
            ("worth", Nbt::Int(self.worth.into())),
        ])
    }

    pub fn read(nbt: &Nbt, facts: &Facts) -> Option<Self> {
        let floats = |key: &str| {
            let all: Vec<f64> = nbt.get(key)?.list().iter().filter_map(Nbt::float).filter(|v| v.is_finite()).collect();
            <[f64; 3]>::try_from(all).ok().map(DVec3::from)
        };
        let worth = nbt.get("worth").and_then(Nbt::int).unwrap_or(0) as i32;
        let orb = Item { count: 1, ..Item::default() };
        Some(Self {
            id: 0,
            worth,
            item: if worth > 0 { orb } else { save::read_item(nbt.get("item")?, facts)?.1 },
            position: floats("Pos")?,
            velocity: floats("Motion")?,
            age: nbt.get("Age")?.int()? as i32,
            delay: 0,
            shown: false,
            still: false,
        })
    }
}

/// How fast an item breaks a block, and whether it is the right one for its drops.
fn tool(facts: &Facts, item: Option<&Item>, block: &str) -> (f64, bool) {
    let tool = item.map_or(&Value::Null, |i| facts.component(i.id, "tool"));
    let names = |v: &Value| v.as_str().is_some_and(|word| facts.names("block", word, block));
    let rules = tool["rules"].as_array().into_iter().flatten();
    let rules = rules.filter(|r| names(&r["blocks"]) || r["blocks"].as_array().is_some_and(|l| l.iter().any(names)));
    let rules: Vec<_> = rules.collect();
    let speed = rules.iter().find_map(|r| r["speed"].as_f64()).or_else(|| tool["default_mining_speed"].as_f64());
    let correct = rules.iter().find_map(|r| r["correct_for_drops"].as_bool());
    (speed.unwrap_or(1.0), correct.unwrap_or(false))
}

fn held_level(facts: &Facts, item: Option<&Item>, name: &str) -> i32 {
    item.map_or(0, |i| facts.enchantment(i, name))
}

impl World {
    pub(super) fn survives(&self) -> bool {
        matches!(self.mode, 0 | 2)
    }

    // ---- Things on the ground

    pub(super) fn throw(&mut self, item: Item, position: [f64; 3], velocity: [f64; 3], delay: i32) {
        self.last_id = self.last_id.wrapping_add(1).max(2);
        let (position, velocity) = (position.into(), velocity.into());
        self.lying.push(Lying {
            id: self.last_id,
            worth: 0,
            item,
            position,
            velocity,
            age: 0,
            delay,
            shown: false,
            still: false,
        });
    }

    /// Something drops out of a block.
    pub(super) fn spill(&mut self, item: Item, pos: [i32; 3]) {
        let mut near = |low: f64, size: f64| low + self.ways.random.double() * size;
        let [x, y, z] = middle(pos);
        let position = [x + near(-0.25, 0.5), y + near(0.125, 0.5), z + near(-0.25, 0.5)];
        let velocity = [near(-0.1, 0.2), 0.2, near(-0.1, 0.2)];
        self.throw(item, position, velocity, 10);
    }

    /// The player throws something forwards.
    fn toss(&mut self, item: Item) {
        let Some(player) = &self.player else { return };
        let way = frost_physics::look(player.yaw, player.pitch) * 0.3 + DVec3::Y * 0.1;
        let [x, y, z] = player.position;
        self.throw(item, [x, y + player.eyes() - 0.3, z], way.to_array(), 40);
    }

    pub(super) fn lie(&mut self) {
        let world = frost_physics::World {
            map: &self.map,
            table: &self.facts.table,
            surfaces: &self.ways.surfaces,
            on_lava: false,
            moving: &[],
        };
        let table = &self.facts.table;
        // Orbs fly to a player who is near.
        let pulls = self.player.as_ref().filter(|p| p.body.health > 0.0 && self.mode != super::SPECTATOR);
        let pulls = pulls.map(|p| DVec3::from(p.position) + DVec3::Y * 0.8);
        let mut gone = Vec::new();
        let mut packets = Vec::new();
        for thing in &mut self.lying {
            let at = thing.position.floor().as_ivec3().to_array();
            let Some(state) = self.map.block(at) else { continue };
            thing.age += 1;
            thing.delay -= 1;
            let fluid = table.state(state).fluid;
            let burns = fluid == Fluid::Lava || table.block(state).name.ends_with("fire");
            let proof = !self.facts.component(thing.item.id, "damage_resistant").is_null();
            if thing.age >= AGE || thing.position.y < f64::from(self.map.min_section * 16 - 64) || (burns && !proof) {
                thing.item.count = 0;
                continue;
            }
            if let Some(way) = pulls.filter(|_| thing.worth > 0).map(|p| p - thing.position).filter(|w| w.length() < 8.0) {
                thing.velocity += way.normalize_or_zero() * (1.0 - way.length() / 8.0).powi(2) * 0.1;
                thing.still = false;
            }
            // What lies looks only now and then whether it still has ground under it.
            if thing.still && (thing.age + thing.id) % 8 != 0 {
                continue;
            }
            let deep = fluid != Fluid::None && world.fluid_height(at, fluid) + f64::from(at[1]) > thing.position.y + 0.1;
            if deep {
                thing.velocity *= DVec3::new(0.99, 1.0, 0.99);
                thing.velocity.y += if thing.velocity.y < 0.06 { 0.0005 } else { 0.0 };
            } else {
                thing.velocity.y -= 0.04;
            }
            let step = sweep(&world, thing.bounds(), thing.velocity);
            let landed = step.y != thing.velocity.y && thing.velocity.y < 0.0;
            for axis in 0..3 {
                if step[axis] != thing.velocity[axis] {
                    thing.velocity[axis] = 0.0;
                }
            }
            thing.position += step;
            thing.velocity *= if landed { DVec3::new(0.588, 0.98, 0.588) } else { DVec3::splat(0.98) };
            let was = std::mem::replace(&mut thing.still, landed && step.length_squared() < 1e-6);
            // The client works out the same by itself, except in water.
            if thing.shown && ((thing.still && !was) || (thing.age % if deep { 4 } else { 20 } == 0 && !thing.still)) {
                let packet = Writer::packet(36).var(thing.id).var(0).vec3(thing.position.into());
                packets.push(packet.f32(0.0).f32(0.0).f32(0.0).bool(landed));
                packets.push(Writer::packet(104).var(thing.id).packed_vec3(thing.velocity.into()));
            }
        }
        self.lying.retain(|t| {
            if t.item.count <= 0 && t.shown {
                gone.push(t.id);
            }
            t.item.count > 0
        });
        if self.time % 20 == 0 {
            gone.extend(self.join_lying());
        }
        if let Some(player) = &self.player {
            packets.iter().for_each(|p| player.send(p));
            if !gone.is_empty() {
                player.send(&gone.iter().fold(Writer::packet(79).var(gone.len() as i32), |p, id| p.var(*id)));
            }
        }
        self.gather();
        self.show_lying();
    }

    /// Things of a kind that lie close together become one. Returns which are no longer there.
    fn join_lying(&mut self) -> Vec<i32> {
        let mut gone = Vec::new();
        for i in 1..self.lying.len() {
            let (before, rest) = self.lying.split_at_mut(i);
            let one = &mut rest[0];
            let limit = self.facts.stack(one.item.id);
            let near = |t: &&mut Lying| {
                t.worth == 0
                    && one.worth == 0
                    && (t.position - one.position).abs().cmplt(DVec3::new(0.75, 0.25, 0.75)).all()
                    && t.item.count > 0
                    && t.item.count + one.item.count <= limit
                    && t.item.stacks_with(&one.item)
            };
            if let Some(other) = before.iter_mut().find(near) {
                other.item.count += std::mem::take(&mut one.item.count);
                (other.age, other.delay) = (other.age.min(one.age), other.delay.max(one.delay));
                if let Some(player) = self.player.as_ref().filter(|_| other.shown) {
                    player.send(&other.data());
                }
                if one.shown {
                    gone.push(one.id);
                }
            }
        }
        self.lying.retain(|t| t.item.count > 0);
        gone
    }

    /// The player picks up what is near.
    fn gather(&mut self) {
        let mode = self.mode;
        let Some(player) = self.player.as_mut().filter(|p| mode != super::SPECTATOR && p.body.health > 0.0) else { return };
        let p = DVec3::from(player.position);
        let mut picked = false;
        for thing in self.lying.iter_mut().filter(|t| t.delay <= 0 && t.shown) {
            let away = thing.position - p;
            if away.x.abs() > 1.425 || away.z.abs() > 1.425 || !(-0.75..2.3).contains(&away.y) {
                continue;
            }
            if thing.worth > 0 {
                player.body.earn(thing.worth);
                player.send(&Writer::packet(128).var(thing.id).var(1).var(1));
                player.send(&Writer::packet(79).var(1).var(thing.id));
                player.send(&player.body.show_level());
                thing.item.count = 0;
                picked = true;
                continue;
            }
            let before = thing.item.count;
            bag::give(&self.facts, &mut player.items, player.slot, &mut thing.item);
            if thing.item.count < before {
                picked = true;
                player.send(&Writer::packet(128).var(thing.id).var(1).var(before - thing.item.count));
                if thing.item.count == 0 {
                    player.send(&Writer::packet(79).var(1).var(thing.id));
                } else {
                    player.send(&thing.data());
                }
            }
        }
        if picked {
            self.lying.retain(|t| t.item.count > 0);
            self.show_window();
        }
    }

    fn show_lying(&mut self) {
        let Some(player) = &self.player else { return };
        let [item, orb] = ["item", "experience_orb"].map(|n| self.facts.number("entity_type", n).unwrap_or(0));
        let eyes = DVec3::from(player.position);
        for thing in &mut self.lying {
            let near = thing.position.distance_squared(eyes) < SEEN && player.sent.contains(&chunk_of(thing.position.into()));
            if near && !thing.shown {
                let mut own = [1; 16];
                own[..4].copy_from_slice(&thing.id.to_be_bytes());
                let packet = Writer::packet(1)
                    .var(thing.id)
                    .raw(&own)
                    .var(if thing.worth > 0 { orb } else { item })
                    .vec3(thing.position.into());
                player.send(&packet.packed_vec3(thing.velocity.into()).raw(&[0; 3]).var(0));
                player.send(&thing.data());
            } else if !near && thing.shown {
                player.send(&Writer::packet(79).var(1).var(thing.id));
            }
            thing.shown = near;
        }
    }

    /// After joining or a new life the player knows of nothing.
    pub(super) fn forget_lying(&mut self) {
        self.forget_creatures();
        self.arrows.iter_mut().for_each(|a| a.shown = false);
        self.lying.iter_mut().for_each(|t| t.shown = false);
    }

    // ---- The body

    /// What happens to the player in a tick.
    pub(super) fn breathe(&mut self) {
        let survives = self.survives();
        let Some(player) = self.player.as_ref().filter(|p| p.body.health > 0.0) else { return };
        let mut around = self.around(player.position, 0.3, 1.8, player.eyes());
        around.hot_ground &= !player.sneaking;
        let difficulty = self.difficulty;
        let Some(player) = &mut self.player else { return };
        if !survives {
            // The bottom of the world is the end for everybody.
            let (health, level, earned) = (player.body.health, player.body.level, player.body.earned);
            player.body = Body { health, level, earned, ..Body::default() };
            if around.below && self.mode == super::CREATIVE {
                self.hurt(Harm::End, 4.0);
            }
            return;
        }
        let harms = player.body.tick(difficulty, around);
        for (harm, much) in harms {
            self.hurt(harm, much);
        }
        self.chew();
        self.show_body();
    }

    /// What a body with this half of its width, height and height of eyes is in.
    pub(super) fn around(&self, [x, y, z]: [f64; 3], half: f64, height: f64, eyes: f64) -> Around {
        let table = &self.facts.table;
        let at = |x: f64, y: f64, z: f64| self.map.block([x, y, z].map(|v| v.floor() as i32)).unwrap_or(0);
        let fluid = |s: u16| table.state(s).fluid;
        let name = |s: u16| table.block(s).name.as_str();
        let eyes = at(x, y + eyes, z);
        // Every block that the body touches.
        let reach = |v: f64, by: f64| (v - by).floor() as i32..=(v + by).floor() as i32;
        let blocks = reach(x, half + 0.001).flat_map(|bx| {
            (y.floor() as i32..=(y + height - 0.01).floor() as i32)
                .flat_map(move |by| reach(z, half + 0.001).map(move |bz| [bx, by, bz]))
        });
        let blocks: Vec<u16> = blocks.filter_map(|p| self.map.block(p)).filter(|s| *s != 0).collect();
        let any = |test: &dyn Fn(u16) -> bool| blocks.iter().any(|s| test(*s));
        Around {
            eyes_in_water: fluid(eyes) == Fluid::Water && name(eyes) != "bubble_column",
            wet: any(&|s| fluid(s) == Fluid::Water) || self.rains_on([x, y + height, z].map(|v| v.floor() as i32)),
            in_lava: any(&|s| fluid(s) == Fluid::Lava),
            in_fire: any(&|s| {
                matches!(name(s), "fire" | "soul_fire")
                    || name(s).ends_with("campfire") && table.property(s, "lit") == Some("true")
            }),
            stings: any(&|s| name(s) == "cactus" || name(s) == "sweet_berry_bush" && table.property(s, "age") != Some("0")),
            hot_ground: name(at(x, y - 0.1, z)) == "magma_block",
            stuck: table.state(eyes).is(flags::OCCLUDES) && table.is_full(eyes, 0) && table.is_full(eyes, 1),
            below: y < f64::from(self.map.min_section * 16 - 64),
        }
    }

    pub(super) fn hurt(&mut self, harm: Harm, much: f32) {
        let armor = self.armor();
        let Some(player) = &mut self.player else { return };
        let through = player.body.hurt(harm, much, armor);
        if through <= 0.0 {
            return;
        }
        player.send(&Writer::packet(44).var(1).f32(0.0));
        if harm == Harm::Blow || harm == Harm::Fire {
            let worn = (much / 4.0).max(1.0) as i32;
            for slot in 5..9 {
                self.wear(slot, worn);
            }
        }
        if self.player.as_ref().is_some_and(|p| p.body.health <= 0.0) {
            self.die();
        }
    }

    /// Protection and toughness of what the player wears.
    fn armor(&self) -> [f32; 2] {
        let Some(player) = &self.player else { return [0.0; 2] };
        let all = player.items[5..9].iter().flatten();
        let changes = all.flat_map(|i| self.facts.component(i.id, "attribute_modifiers").as_array().into_iter().flatten());
        changes.fold([0.0; 2], |[armor, tough], change| {
            let much = change["amount"].as_f64().unwrap_or(0.0) as f32;
            match change["type"].as_str() {
                Some("minecraft:armor") => [armor + much, tough],
                Some("minecraft:armor_toughness") => [armor, tough + much],
                _ => [armor, tough],
            }
        })
    }

    /// An item is used up a little. It may break.
    pub(super) fn wear(&mut self, slot: usize, by: i32) {
        let creative = self.mode == super::CREATIVE;
        let Some(player) = self.player.as_mut().filter(|_| !creative) else { return };
        let Some(item) = &mut player.items[slot] else { return };
        let Some(most) = self.facts.wear(item.id) else { return };
        let holds = self.facts.enchantment(item, "unbreaking");
        let by = (0..by).filter(|_| holds == 0 || chance(&mut self.ways.random, 1.0 / (holds + 1) as f32)).count() as i32;
        if by == 0 {
            return;
        }
        item.set_damage(item.damage() + by);
        if item.damage() >= most {
            player.items[slot] = None;
            // The status with which it bursts in the hand or on the body.
            let status = match slot {
                5..9 => 49 + (slot - 5) as u8,
                OFF_HAND => 48,
                _ => 47,
            };
            player.send(&Writer::packet(35).raw(&1_i32.to_be_bytes()).u8(status));
        }
        self.show_window();
    }

    fn die(&mut self) {
        self.close_window();
        let Some(player) = &mut self.player else { return };
        let items: Vec<Item> = player.items.iter_mut().filter_map(Option::take).collect();
        player.using = None;
        let place = player.position;
        // Most of what a long life has taught is lost.
        let worth = (player.body.level * 7).min(100);
        let text = format!("{} died", player.name);
        player.send(&Writer::packet(70).var(1).nbt(&Nbt::String(text.clone())));
        player.say(&text);
        for item in items {
            let mut near = |size: f64| (self.ways.random.double() - 0.5) * size;
            let velocity = [near(0.4), 0.2, near(0.4)];
            self.throw(item, [place[0], place[1] + 1.3, place[2]], velocity, 40);
        }
        self.reward(worth, DVec3::from(place) + DVec3::Y);
        self.show_window();
        self.show_body();
    }

    pub(super) fn respawn(&mut self) {
        let Some(player) = self.player.as_mut().filter(|p| p.body.health <= 0.0) else { return };
        player.body = Body::default();
        player.shown_body = None;
        if self.hardcore {
            self.mode = super::SPECTATOR;
            player.flying = true;
        }
        let kind = self.facts.number("dimension_type", "overworld").unwrap_or(0);
        let packet = Writer::packet(85).var(kind).string("minecraft:overworld").u8(self.mode).var(0);
        // Nothing of the old life is kept.
        player.send(&packet.bool(false).bool(false).bool(false).var(0).var(63).u8(0));
        player.sent.clear();
        player.unanswered = 0;
        player.send(&player.body.show_level());
        player.place(middle(self.spawn));
        player.show_abilities(self.mode);
        player.send(&Writer::packet(40).u8(13).f32(0.0));
        self.forget_lying();
        self.show_window();
        self.show_time();
        self.moved();
        self.ask_for_chunks();
    }

    pub(super) fn show_body(&mut self) {
        let Some(player) = &mut self.player else { return };
        let body = &player.body;
        let now = (body.health, body.food, body.saturation, body.air, body.burning > 0);
        if player.shown_body == Some(now) {
            return;
        }
        let before = player.shown_body.replace(now);
        if before.is_none_or(|b| (b.0, b.1, b.2) != (now.0, now.1, now.2)) {
            player.send(&Writer::packet(107).f32(now.0).var(now.1).f32(now.2));
        }
        if before.is_none_or(|b| (b.3, b.4) != (now.3, now.4)) {
            player.send(&Writer::packet(102).var(1).u8(0).var(0).u8(now.4.into()).u8(1).var(1).var(now.3).u8(255));
        }
    }

    /// The player has moved: falling, and what running costs.
    pub(super) fn strain(&mut self, before: [f64; 3], on_ground: bool) {
        let survives = self.survives();
        let Some(player) = self.player.as_mut().filter(|p| survives && p.body.health > 0.0 && !p.flying) else { return };
        let [dx, dy, dz] = std::array::from_fn(|i| player.position[i] - before[i]);
        player.velocity = DVec3::new(dx, dy, dz).clamp_length_max(1.0);
        let far = dx.hypot(dz) as f32;
        if player.sprinting && on_ground {
            player.body.tired += 0.1 * far;
        }
        if player.on_ground && !on_ground && dy > 0.0 {
            player.body.tired += if player.sprinting { 0.2 } else { 0.05 };
        }
        player.on_ground = on_ground;
        let feet = player.position.map(|v| v.floor() as i32);
        let table = &self.facts.table;
        let state = self.map.block(feet).unwrap_or(0);
        if table.state(state).fluid == Fluid::Water {
            player.body.tired += 0.01 * (far + dy.abs() as f32);
            player.body.fallen = 0.0;
        } else if self.ways.surfaces.catches(table.state(state).block) {
            player.body.fallen = 0.0;
        } else if dy < 0.0 {
            player.body.fallen -= dy;
        }
        if on_ground {
            let fallen = std::mem::take(&mut player.body.fallen);
            let below = [feet[0], (player.position[1] - 0.2).floor() as i32, feet[2]];
            let ground = self.map.block(below).unwrap_or(0);
            let soft = match table.block(ground).name.as_str() {
                "slime_block" | "powder_snow" => 0.0,
                "hay_block" | "honey_block" => 0.2,
                name if name.ends_with("_bed") => 0.5,
                _ => 1.0,
            };
            let much = ((fallen - 3.0) * soft).ceil();
            self.trample(below, fallen);
            if much > 0.0 {
                self.hurt(Harm::Inner, much as f32);
            }
        }
    }

    // ---- Tools and food

    /// How much of a block one tick breaks, and whether it drops something.
    fn dig_speed(&self, player: &Player, state: u16) -> (f64, bool) {
        let (kind, held) = (self.facts.table.state(state), player.items[HOTBAR + player.slot].as_ref());
        let (mut speed, correct) = tool(&self.facts, held, &self.facts.table.block(state).name);
        let drops = correct || !kind.is(flags::NEEDS_TOOL);
        if kind.hardness < 0.0 {
            return (0.0, drops);
        }
        let level = held.map_or(0, |h| self.facts.enchantment(h, "efficiency"));
        if speed > 1.0 && level > 0 {
            speed += f64::from(level * level + 1);
        }
        (speed / f64::from(kind.hardness) / if drops { 30.0 } else { 100.0 }, drops)
    }

    /// The player digs: begins (0), gives up (2) or says that a block is through (3).
    pub(super) fn dig(&mut self, action: i32, pos: [i32; 3]) {
        let state = self.map.block(pos).unwrap_or(0);
        let Some(player) = &self.player else { return };
        if state == 0 || !self.reaches(pos) || self.mode != 0 || player.body.health <= 0.0 {
            return self.show_blocks(&[(pos, state)]);
        }
        let (speed, drops) = self.dig_speed(player, state);
        let time = self.ticks;
        let begun = player.digging.filter(|d| d.0 == pos).map(|d| time.saturating_sub(d.1) + 1);
        let through = match action {
            0 => speed >= 1.0,
            // Ticks here and there are not quite the same, and in the air it is only slower.
            3 => begun.is_some_and(|ticks| speed * ticks as f64 >= 0.7),
            _ => false,
        };
        if let Some(player) = &mut self.player {
            player.digging = (action == 0 && !through).then_some((pos, time));
            if through {
                player.body.tired += 0.005;
            }
        }
        if !through {
            if action == 3 {
                self.show_blocks(&[(pos, state)]);
            }
            return;
        }
        let changes = place::Rules { map: &self.map, facts: &self.facts }.take(pos);
        let spills = if drops { self.drops(&changes, true) } else { Vec::new() };
        let slot = self.player.as_ref().map_or(0, |p| HOTBAR + p.slot);
        let is_tool = |i: &Item| !self.facts.component(i.id, "tool").is_null();
        let hard = self.facts.table.state(state).hardness > 0.0;
        let careful = held_level(&self.facts, self.player.as_ref().and_then(|p| p.items[slot].as_ref()), "silk_touch") > 0;
        if hard && self.player.as_ref().and_then(|p| p.items[slot].as_ref()).is_some_and(is_tool) {
            self.wear(slot, 1);
        }
        self.change(&changes);
        if drops && !careful {
            let name = self.facts.table.block(state).name.clone();
            self.learn(&name, pos);
        }
        for (item, pos) in spills {
            self.spill(item, pos);
        }
    }

    /// What blocks give that are about to be gone.
    fn drops(&mut self, blocks: &[([i32; 3], u16)], by_player: bool) -> Vec<(Item, [i32; 3])> {
        let olds: Vec<_> = blocks.iter().map(|b| (b.0, self.map.block(b.0).unwrap_or(0))).collect();
        self.drops_of(&olds, by_player)
    }

    pub(super) fn drops_of(&mut self, blocks: &[([i32; 3], u16)], by_player: bool) -> Vec<(Item, [i32; 3])> {
        let tool = self.player.as_ref().filter(|_| by_player).and_then(|p| p.items[HOTBAR + p.slot].as_ref());
        let mut found = Vec::new();
        for &(pos, state) in blocks.iter().filter(|b| b.1 != 0) {
            let at = |p: [i32; 3]| blocks.iter().find(|b| b.0 == p).map(|b| b.1).or_else(|| self.map.block(p));
            let case = Case { facts: &self.facts, tool, pos, state, at: &at, player: by_player, victim: None };
            found.extend(self.works.loot.block(&case, &mut self.ways.random).into_iter().map(|i| (i, pos)));
        }
        found
    }

    /// The player begins to eat or drink, or puts on what is in the hand.
    pub(super) fn begin_use(&mut self, off_hand: bool) {
        let slot = self.held_slot(off_hand);
        let Some(player) = self.player.as_mut().filter(|p| p.body.health > 0.0) else { return };
        let Some(item) = &player.items[slot] else { return };
        let is_bow = self.facts.name("item", item.id) == Some("bow");
        if player.using.is_some_and(|u| u.0 == slot && u.1 == item.id) {
            return;
        }
        player.since = self.ticks;
        if is_bow || !self.facts.component(item.id, "blocks_attacks").is_null() {
            player.using = Some((slot, item.id, u64::MAX));
            return;
        }
        let eaten = self.facts.component(item.id, "consumable");
        if eaten.is_object() {
            let food = self.facts.component(item.id, "food");
            if food.is_null() || player.body.food < 20 || food["can_always_eat"] == true || self.mode == super::CREATIVE {
                let ticks = (eaten["consume_seconds"].as_f64().unwrap_or(1.6) * 20.0) as u64;
                player.using = Some((slot, item.id, self.ticks + ticks));
            }
            return;
        }
        let equipped = self.facts.component(item.id, "equippable")["slot"].as_str();
        let Some(place) = ["head", "chest", "legs", "feet"].iter().position(|a| equipped == Some(*a)) else { return };
        player.items.swap(slot, 5 + place);
        self.show_window();
    }

    fn chew(&mut self) {
        let Some(player) = &mut self.player else { return };
        let Some((slot, id, end)) = player.using else { return };
        if player.items[slot].as_ref().is_none_or(|i| i.id != id) || (slot != OFF_HAND && slot != HOTBAR + player.slot) {
            player.using = None;
            return;
        }
        if self.ticks < end {
            return;
        }
        player.using = None;
        let food = self.facts.component(id, "food");
        let part = |key: &str| food[key].as_f64().unwrap_or(0.0);
        // shortcut: effects of food and potions do nothing yet. They come with the rest of the effects.
        player.body.eat(part("nutrition") as i32, part("saturation") as f32);
        player.send(&Writer::packet(35).raw(&1_i32.to_be_bytes()).u8(9));
        let left = self.facts.component(id, "use_remainder")["id"].as_str().and_then(|n| self.facts.item(n, 1));
        self.spend(slot, left);
    }

    pub(super) fn held_slot(&self, off_hand: bool) -> usize {
        if off_hand { OFF_HAND } else { HOTBAR + self.player.as_ref().map_or(0, |p| p.slot) }
    }

    /// One item of a slot is used up and something else may be left of it.
    pub(super) fn spend(&mut self, slot: usize, left: Option<Item>) {
        let creative = self.mode == super::CREATIVE;
        let Some(player) = self.player.as_mut().filter(|_| !creative) else { return };
        if let Some(item) = &mut player.items[slot] {
            item.count -= 1;
            if item.count <= 0 {
                player.items[slot] = None;
            }
        }
        if let Some(mut left) = left {
            if player.items[slot].is_none() {
                player.items[slot] = Some(left);
            } else {
                bag::give(&self.facts, &mut player.items, player.slot, &mut left);
                if left.count > 0 {
                    self.toss(left);
                }
            }
        }
        self.show_window();
    }

    pub(super) fn drop_held(&mut self, all: bool) {
        let slot = self.held_slot(false);
        let Some(item) = self.player.as_mut().and_then(|p| p.items[slot].as_mut()) else { return };
        let count = if all { item.count } else { 1 };
        let thrown = Item { count, ..item.clone() };
        item.count -= count;
        if item.count <= 0
            && let Some(player) = &mut self.player
        {
            player.items[slot] = None;
        }
        self.toss(thrown);
        self.show_window();
    }

    // ---- Windows

    pub(super) fn open_window(&mut self, kind: Kind, menu: &str, title: &str, places: Vec<[i32; 3]>) {
        self.close_window();
        let (Some(player), Some(menu)) = (&mut self.player, self.facts.number("menu", menu)) else { return };
        player.windows = player.windows % 100 + 1;
        player.open = Some((player.windows, kind, vec![None; kind.own()], places));
        let title = Nbt::Compound(vec![("translate".to_owned(), Nbt::String(title.to_owned()))]);
        player.send(&Writer::packet(61).var(player.windows).var(menu).nbt(&title));
        self.load_window();
        self.show_window();
    }

    /// Gives back what lies in a grid or at the mouse.
    pub(super) fn close_window(&mut self) {
        if let Some(villager) = self.partner() {
            self.part(villager);
        }
        let Some(player) = &mut self.player else { return };
        let mut left: Vec<Item> = player.carried.take().into_iter().collect();
        left.extend(player.items[1..5].iter_mut().filter_map(Option::take));
        player.items[0] = None;
        match player.open.take() {
            Some((_, Kind::Table, items, _)) => left.extend(items.into_iter().skip(1).flatten()),
            Some((_, Kind::Trade, items, _)) => left.extend(items.into_iter().take(2).flatten()),
            Some((.., places)) => self.show_lid(&places, false),
            None => {}
        }
        for mut item in left {
            if let Some(player) = &mut self.player {
                bag::give(&self.facts, &mut player.items, player.slot, &mut item);
            }
            if item.count > 0 {
                self.toss(item);
            }
        }
    }

    /// Tells the player everything in the open window.
    pub(super) fn show_window(&mut self) {
        let Some(player) = &mut self.player else { return };
        player.state = (player.state + 1) & 0x7FFF;
        player.show_items();
    }

    pub(super) fn click_window(&mut self, r: &mut Reader) -> Result<(), Bad> {
        let (id, _state, slot, button, kind) = (r.var()?, r.var()?, r.i16()?, r.u8()?, r.var()?);
        let Some(player) = self.player.as_mut().filter(|p| p.body.health > 0.0) else { return Ok(()) };
        let open = player.open.as_ref().map_or((0, Kind::Own), |o| (o.0, o.1));
        if id != open.0 || self.mode == super::SPECTATOR {
            self.show_window();
            return Ok(());
        }
        self.in_window(|window, drag| window.click(slot, button, kind, drag));
        Ok(())
    }

    /// Does something with the items of the open window.
    pub(super) fn in_window(&mut self, act: impl FnOnce(&mut Window, &mut bag::Drag)) {
        let Some(player) = &mut self.player else { return };
        let kind = player.open.as_ref().map_or(Kind::Own, |o| o.1);
        let own = kind.own();
        let offers = Self::offers(&self.creatures, player);
        let slots = match &mut player.open {
            None => std::mem::take(&mut player.items),
            Some((_, _, items, _)) => std::mem::take(items).into_iter().chain(player.items.drain(9..)).collect(),
        };
        let rules = bag::Rules { facts: &self.facts, recipes: &self.ways.recipes, offers };
        let creative = self.mode == super::CREATIVE;
        let carried = player.carried.take();
        let mut window = Window { kind, slots, carried, rules, creative, thrown: Vec::new(), deals: Vec::new() };
        let ready = window.slots.get(2).and_then(|s| s.as_ref()).map_or(0, |i| i.count);
        act(&mut window, &mut player.drag);
        let (thrown, mut slots, deals) = (window.thrown, window.slots, window.deals);
        let taken = kind == Kind::Fire && slots[2].as_ref().map_or(0, |i| i.count) < ready;
        player.carried = window.carried;
        match &mut player.open {
            None => player.items = slots,
            Some((_, _, items, _)) => {
                player.items.extend(slots.drain(own..));
                *items = slots;
            }
        }
        debug_assert_eq!(player.items.len(), SLOTS);
        self.store_window();
        if taken {
            self.pay_out();
        }
        for item in thrown {
            self.toss(item);
        }
        self.show_window();
        self.traded(&deals);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_stomach_heals_and_an_empty_one_hurts() {
        let mut body = Body { health: 10.0, ..Body::default() };
        (0..10).for_each(|_| drop(body.tick(2, Around::default())));
        assert!(body.health > 10.8 && body.tired >= 1.0, "{body:?}");
        let mut body = Body { health: 5.0, food: 0, saturation: 0.0, ..Body::default() };
        let harm: Vec<_> = (0..160).flat_map(|_| body.tick(2, Around::default())).collect();
        assert_eq!(harm, [(Harm::Inner, 1.0); 2]);
        assert_eq!(Body { health: 1.0, ..body.clone() }.tick(2, Around::default()), []);
        // In a peaceful world nobody is hungry.
        (0..200).for_each(|_| drop(body.tick(0, Around::default())));
        assert_eq!((body.food, body.health), (20, 15.0));
    }

    #[test]
    fn work_costs_food_and_air_ends() {
        let mut body = Body { tired: 24.0, ..Body::default() };
        (0..6).for_each(|_| drop(body.tick(2, Around::default())));
        assert_eq!((body.saturation, body.food), (0.0, 19));
        let under = Around { eyes_in_water: true, wet: true, ..Around::default() };
        let first = (1..).find(|_| !body.tick(2, under).is_empty());
        assert_eq!(first, Some(320));
        assert_eq!((1..).find(|_| !body.tick(2, under).is_empty()), Some(20));
    }

    #[test]
    fn a_second_blow_counts_only_if_it_is_harder() {
        let mut body = Body::default();
        assert_eq!(body.hurt(Harm::Blow, 4.0, [0.0; 2]), 4.0);
        assert_eq!(body.hurt(Harm::Blow, 3.0, [0.0; 2]), 0.0);
        assert_eq!(body.hurt(Harm::Blow, 6.0, [0.0; 2]), 2.0);
        assert_eq!(body.health, 14.0);
        // Diamond armour against a blow of ten, as Minecraft's wiki works it out: 20 points and toughness 8.
        let through = Body::default().hurt(Harm::Blow, 10.0, [20.0, 8.0]);
        assert!((through - 3.0).abs() < 0.01, "{through}");
        assert_eq!(Body::default().hurt(Harm::Inner, 10.0, [20.0, 8.0]), 10.0);
    }
}
