//! Animals and monsters: what they are, what they want, and how they move.

use std::collections::HashMap;
use std::path::Path;

use frost_net::{Item, Nbt, Writer};
use frost_physics::{Abilities, Input, World as Space, look, sweep};
use frost_world::Fluid;
use glam::DVec3;
use serde_json::Value;

use super::path::Ground;
use super::survive::{Around, Guard, Harm, protected};
use super::village::Trader;
use super::{World, chunk_of};
use crate::facts::{Facts, short};
use crate::grow::{chance, pick, upto};
use crate::land::random::Random;
use crate::land::rules::Rules;
use crate::loot::{Case, DYES, Victim};
use crate::save;

/// Further away from the player than this nothing moves.
const AWAKE: f64 = 128.0;
/// Ticks until a young one is grown up.
const YOUTH: i32 = 24000;
/// Ticks that a body lies there.
const DYING: i32 = 20;

/// How a kind behaves.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mind {
    /// Runs away.
    Timid,
    /// Hits back.
    Defends,
    Hunts,
    Shoots,
    Explodes,
    Hops,
    Swims,
    Flies,
}

pub struct Species {
    pub name: String,
    /// Of the entity type.
    number: i32,
    pub category: String,
    pub mind: Mind,
    health: f32,
    speed: f64,
    damage: f32,
    armor: f32,
    /// How far it notices the player.
    sight: f64,
    holds: f64,
    step: f64,
    size: [f64; 2],
    eyes: f64,
    /// Dead ones burn in the sun.
    burns: bool,
    breathes_water: bool,
    lands_softly: bool,
    /// Its looks, with the tag of biomes in which it has them.
    looks: Vec<(i32, Option<String>)>,
}

/// One line of the list of what appears in a biome.
#[derive(Clone, Copy)]
pub struct Entry {
    pub species: usize,
    pub weight: u32,
    pub count: [i32; 2],
}

pub struct Kinds {
    pub species: Vec<Species>,
    /// By number of the biome: what appears there of each category, and how likely animals are in new land.
    pub biomes: Vec<(HashMap<String, Vec<Entry>>, f32)>,
    /// How well a block stands an explosion, by number of the block.
    pub resistance: Vec<f32>,
}

fn mind(name: &str, category: &str) -> Option<Mind> {
    Some(match name {
        // shortcut: these need ways of their own, so they do not appear yet: potions, tridents, riders and digging in the ground.
        "witch" | "zombie_horse" | "warden" | "camel_husk" | "phantom" | "strider" => return None,
        "creeper" => Mind::Explodes,
        "slime" | "magma_cube" => Mind::Hops,
        "skeleton" | "stray" | "bogged" | "parched" => Mind::Shoots,
        "wolf" | "polar_bear" | "enderman" => Mind::Defends,
        "villager" => Mind::Timid,
        "iron_golem" => Mind::Defends,
        "pillager" => Mind::Shoots,
        "bat" | "allay" => Mind::Flies,
        "zombie" | "husk" | "zombie_villager" | "drowned" | "frostbite" | "spider" | "cave_spider" | "silverfish"
        | "endermite" => Mind::Hunts,
        "axolotl" => Mind::Swims,
        _ if category.contains("water") => Mind::Swims,
        _ if category == "creature" => Mind::Timid,
        _ => return None,
    })
}

impl Species {
    pub fn width(&self) -> f64 {
        self.size[0]
    }

    pub fn height(&self) -> f64 {
        self.size[1]
    }

    /// How many blocks away the player hears of it, no matter how high or deep, by the wiki's table of entity types.
    fn shown_within(&self) -> f64 {
        match self.category.as_str() {
            "water_ambient" => 64.0,
            "ambient" => 80.0,
            "monster" | "water_creature" => 128.0,
            _ => 160.0,
        }
    }
}

impl Kinds {
    pub fn new(rules: &Rules, facts: &Facts, data: &Path) -> Result<Self, String> {
        let read = |name: &str| {
            let text = std::fs::read_to_string(data.join(name)).map_err(|e| format!("{name}: {e}"))?;
            serde_json::from_str::<Value>(&text).map_err(|e| format!("{name}: {e}"))
        };
        let (life, shapes) = (read("life.json")?, read("entities.json")?);
        let mut species = Vec::new();
        for (name, own) in life["creatures"].as_object().into_iter().flatten() {
            let category = own["category"].as_str().unwrap_or("");
            let (Some(mind), Some(number)) = (mind(name, category), facts.number("entity_type", name)) else { continue };
            let value = |key: &str| own[key].as_f64().unwrap_or(0.0);
            let tagged = |tag: &str| facts.tagged("entity_type", tag, name);
            let shape = |i: usize| shapes[name][i].as_f64().unwrap_or(1.0);
            let kind = format!("{name}_variant");
            let mut looks = Vec::new();
            for (i, look) in rules.list(&kind).iter().enumerate() {
                let look = rules.read(&kind, look)?;
                for wish in look["spawn_conditions"].as_array().into_iter().flatten() {
                    let biomes = wish["condition"]["biomes"].as_str().map(|b| short(b.trim_start_matches('#')).to_owned());
                    looks.push((wish["priority"].as_i64().unwrap_or(0), i as i32, biomes));
                }
            }
            looks.sort_by_key(|l| std::cmp::Reverse(l.0));
            species.push(Species {
                mind,
                number,
                health: value("max_health") as f32,
                speed: value("movement_speed"),
                damage: value("attack_damage") as f32,
                armor: value("armor") as f32,
                sight: value("follow_range"),
                holds: value("knockback_resistance"),
                step: value("step_height"),
                size: [shape(0), shape(1)],
                eyes: shape(2),
                burns: tagged("burn_in_daylight"),
                breathes_water: tagged("can_breathe_under_water") || mind == Mind::Swims,
                lands_softly: tagged("fall_damage_immune") || matches!(mind, Mind::Hops | Mind::Flies | Mind::Swims),
                looks: looks.into_iter().map(|l| (l.1, l.2)).collect(),
                category: category.to_owned(),
                name: name.clone(),
            });
        }
        let mut biomes = Vec::new();
        for biome in rules.list("worldgen/biome") {
            let own = rules.read("worldgen/biome", &biome)?;
            let own = &own["attributes"];
            let mut lists: HashMap<String, Vec<Entry>> = HashMap::new();
            let all = &own["minecraft:gameplay/natural_mob_spawns"]["argument"]["spawns_by_category"];
            for (category, all) in all.as_object().into_iter().flatten() {
                let entry = |e: &Value| {
                    let name = short(e["type"].as_str()?);
                    let count = &e["count"];
                    let end = |key: &str| count.as_i64().or_else(|| count[key].as_i64()).unwrap_or(1) as i32;
                    Some(Entry {
                        species: species.iter().position(|s| s.name == name)?,
                        weight: e["weight"].as_u64()? as u32,
                        count: [end("min_inclusive"), end("max_inclusive")],
                    })
                };
                lists.insert(category.clone(), all.as_array().into_iter().flatten().filter_map(entry).collect());
            }
            let much = own["minecraft:gameplay/creature_world_gen_spawn_probability"].as_f64().unwrap_or(0.1);
            biomes.push((lists, much as f32));
        }
        let resistance = facts.table.blocks.iter().map(|b| life["resistance"][&b.name].as_f64().unwrap_or(0.0) as f32).collect();
        Ok(Self { species, biomes, resistance })
    }
}

pub struct Creature {
    pub id: i32,
    uuid: [u8; 16],
    pub species: usize,
    pub body: frost_physics::Body,
    /// Of the body and of the head, and how far up it looks.
    pub yaw: f32,
    head: f32,
    pitch: f32,
    pub health: f32,
    guard: Guard,
    air: i32,
    pub burning: i32,
    fallen: f64,
    /// Below zero for a young one, above it for one that has just had one.
    pub age: i32,
    love: i32,
    /// How long it has been next to another one in love.
    near: i32,
    /// The number of its looks, wool with its colour and whether it is shorn, or the size of a slime. For villagers the land
    /// that they come from, and 8 times their work.
    pub look: i32,
    /// Ticks in which its end is the player's doing.
    pub blamed: i32,
    panic: i32,
    /// Ticks until it forgets the player.
    pub angry: i32,
    /// Places to go to, the next one last.
    pub way: Vec<[i32; 3]>,
    /// Where to swim or fly to.
    goal: DVec3,
    pace: f64,
    /// Ticks until it thinks about its way again.
    rest: i32,
    /// Ticks without getting further.
    held_up: i32,
    reload: i32,
    pub fuse: i32,
    /// What it looks at, and for how long.
    pub gaze: (DVec3, i32),
    /// Ticks until a hen lays an egg.
    lays: i32,
    /// Does not vanish when nobody is near.
    kept: bool,
    /// Only villagers have this.
    pub trader: Option<Box<Trader>>,
    pub dying: i32,
    pub shown: bool,
    /// Place, turn and data as the player knows them.
    told: ([f64; 3], [f32; 3], [i32; 9]),
}

/// What creatures know of each other.
struct Near {
    id: i32,
    species: usize,
    place: DVec3,
    width: f64,
    young: bool,
    loves: bool,
}

/// What a creature does to others.
pub(super) enum Deed {
    Bites(usize, f32),
    Shoots(usize),
    Explodes(usize),
    /// Together with the one that has this number.
    Breeds(usize, i32),
    Lays(usize),
    Grazes([i32; 3], bool),
    Says(usize, &'static str),
    /// A villager looks for work, or for a bed.
    Seeks(usize, bool),
    Works(usize),
    /// Opens a door, or closes it.
    Opens([i32; 3], bool),
}

/// The colour of a sheep that nobody has dyed.
// shortcut: Minecraft has more dark ones in cold land and more brown ones in warm land.
fn wool(random: &mut Random) -> i32 {
    match upto(random, 999) {
        0..50 => 15,
        50..100 => 7,
        100..150 => 8,
        150..180 => 12,
        180..182 => 6,
        _ => 0,
    }
}

fn turned(from: f32, to: f32, most: f32) -> f32 {
    let by = (to - from + 180.0).rem_euclid(360.0) - 180.0;
    from + by.clamp(-most, most)
}

fn yaw_to(way: DVec3) -> f32 {
    (-way.x).atan2(way.z).to_degrees() as f32
}

fn angle(degrees: f32) -> u8 {
    (degrees / 360.0 * 256.0).floor() as i32 as u8
}

impl Creature {
    pub fn young(&self) -> bool {
        self.age < 0
    }

    /// The size and the height of the eyes that it has now.
    pub fn shape(&self, species: &Species) -> ([f64; 2], f64) {
        let much = match species.mind {
            Mind::Hops => f64::from(self.look),
            _ if self.young() => 0.5,
            _ => 1.0,
        };
        (species.size.map(|s| s * much), species.eyes * much)
    }

    pub fn eyes(&self, species: &Species) -> DVec3 {
        self.body.position + DVec3::Y * self.shape(species).1
    }

    pub fn alive(&self) -> bool {
        self.dying == 0
    }

    /// What the player can see of it, apart from its place.
    fn state(&self, species: &Species) -> [i32; 9] {
        let fights = self.angry > 0 && !matches!(species.mind, Mind::Timid);
        [
            i32::from(self.burning > 0),
            self.health.ceil() as i32,
            i32::from(fights) * 4,
            self.young().into(),
            self.look,
            if self.fuse > 0 { 1 } else { -1 },
            i32::from(fights && species.name == "enderman"),
            self.trader.as_ref().map_or(0, |t| t.level as i32 + 1),
            self.trader.as_ref().is_some_and(|t| t.asleep).into(),
        ]
    }

    /// Tells what [`Creature::state`] has.
    fn data(&self, species: &Species) -> Writer {
        let [burns, _, fights, young, look, fuse, screams, level, asleep] = self.state(species);
        let packet = Writer::packet(102).var(self.id).u8(0).var(0).u8(burns as u8);
        let packet = packet.u8(9).var(3).f32(self.health).u8(15).var(0).u8(fights as u8);
        let packet = match species.name.as_str() {
            "creeper" => packet.u8(16).var(1).var(fuse),
            "slime" | "magma_cube" => packet.u8(18).var(1).var(look),
            "enderman" => packet.u8(17).var(8).bool(screams == 1),
            "sheep" => packet.u8(16).var(8).bool(young == 1).u8(18).var(0).u8(look as u8),
            "cow" => packet.u8(16).var(8).bool(young == 1).u8(18).var(23).var(look),
            "chicken" => packet.u8(16).var(8).bool(young == 1).u8(18).var(30).var(look),
            "pig" => packet.u8(16).var(8).bool(young == 1).u8(19).var(28).var(look),
            "wolf" => packet.u8(16).var(8).bool(young == 1).u8(23).var(25).var(look),
            "cat" => packet.u8(16).var(8).bool(young == 1).u8(20).var(21).var(look),
            "villager" => {
                let packet = packet.u8(16).var(8).bool(young == 1).u8(19).var(18).var(look & 7).var(look >> 3).var(level);
                // Lying or standing, and the bed.
                let bed = self.trader.as_ref().and_then(|t| t.bed());
                let packet = packet.u8(6).var(20).var(asleep * 2).u8(14).var(11).bool(bed.is_some());
                bed.into_iter().fold(packet, Writer::block_pos)
            }
            "frog" => packet.u8(16).var(8).bool(young == 1).u8(18).var(27).var(look),
            _ if species.category == "creature" || species.name.contains("zombie") || species.name == "husk" => {
                packet.u8(16).var(8).bool(young == 1)
            }
            _ => packet,
        };
        packet.u8(255)
    }

    fn save(&self, species: &Species, facts: &Facts) -> Nbt {
        let floats = |v: DVec3| Nbt::List(v.to_array().map(Nbt::Float).to_vec());
        let id = self.uuid.as_chunks::<4>().0.iter().map(|b| i32::from_be_bytes(*b)).collect();
        let mut all = vec![
            ("id", Nbt::String(format!("minecraft:{}", species.name))),
            ("UUID", Nbt::Ints(id)),
            ("Pos", floats(self.body.position)),
            ("Motion", floats(self.body.velocity)),
            ("Rotation", Nbt::List(vec![Nbt::Float(self.yaw.into()), Nbt::Float(self.pitch.into())])),
            ("Health", Nbt::Float(self.health.into())),
            ("Age", Nbt::Int(self.age.into())),
            ("Air", Nbt::Int(self.air.into())),
            ("Fire", Nbt::Int(self.burning.into())),
            ("InLove", Nbt::Int(self.love.into())),
            ("EggLayTime", Nbt::Int(self.lays.into())),
            ("PersistenceRequired", Nbt::Int(self.kept.into())),
            ("frost_look", Nbt::Int(self.look.into())),
        ];
        all.extend(self.trader.iter().flat_map(|t| t.save(facts)));
        save::compound(all)
    }
}

/// Whether nothing solid is between two places.
pub(super) fn is_clear(world: &World, from: DVec3, to: DVec3) -> bool {
    let steps = (from.distance(to) * 4.0).ceil().max(1.0);
    (0..=steps as i32).all(|i| !is_solid(world, from.lerp(to, f64::from(i) / steps)))
}

pub(super) fn is_solid(world: &World, at: DVec3) -> bool {
    let pos = at.floor();
    let inside = (at - pos).to_array();
    let state = world.map.block(pos.as_ivec3().to_array()).unwrap_or(0);
    let boxes = world.facts.table.collision(state);
    boxes.iter().any(|b| (0..3).all(|k| (b[k]..=b[k + 3]).contains(&inside[k])))
}

impl World {
    /// The number of the biome at a place.
    pub(super) fn biome(&self, [x, y, z]: [i32; 3]) -> usize {
        let index = frost_world::Blocks::index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize);
        self.map.section([x >> 4, y >> 4, z >> 4]).map_or(0, |s| s.biomes.get(index).into())
    }

    /// How much darker than at noon the light of the sky is, 0 to 11, by the hour or the weather.
    pub(super) fn dusk(&self) -> i32 {
        let turn = (self.clock.rem_euclid(24000) as f64 / 24000.0 - 0.25).rem_euclid(1.0);
        // The sun is a little faster at noon than in the evening.
        let turn = turn + (0.5 - (turn * std::f64::consts::PI).cos() / 2.0 - turn) / 3.0;
        let light = ((turn * std::f64::consts::TAU).cos() * 2.0 + 0.5).clamp(0.0, 1.0);
        (((1.0 - light) * 11.0) as i32).max(self.weather.darkness())
    }

    /// The light of lamps, and that of the sky without regard to the time.
    pub(super) fn lights(&self, pos: [i32; 3]) -> [i32; 2] {
        let [sky, lamps] = self.map.light(pos);
        [lamps.into(), sky.into()]
    }

    /// A new creature. It is not in the world yet.
    pub(super) fn creature(&mut self, species: usize, place: DVec3, random: &mut Random) -> Creature {
        self.last_id = self.last_id.wrapping_add(1).max(2);
        let own = &self.kinds.species[species];
        let mut uuid = [0; 16];
        uuid[..8].copy_from_slice(&random.long().to_be_bytes());
        uuid[8..].copy_from_slice(&random.long().to_be_bytes());
        let biome = self.biome(place.floor().as_ivec3().to_array());
        let biome = self.facts.name("worldgen/biome", biome as u16).unwrap_or("");
        let fits = |l: &&(i32, Option<String>)| l.1.as_ref().is_none_or(|t| self.facts.tagged("worldgen/biome", t, biome));
        let look = match own.mind {
            Mind::Hops => 1 << upto(random, 2),
            _ if own.name == "sheep" => wool(random),
            _ if own.name == "cat" => upto(random, own.looks.len().max(1) as i32 - 1),
            _ => own.looks.iter().find(fits).map_or(0, |l| l.0),
        };
        // One of twenty is young, for good if it is dead.
        let young = matches!(own.mind, Mind::Timid | Mind::Hunts) && !own.name.contains("spider") && chance(random, 0.05);
        let yaw = random.float() * 360.0;
        let mut creature = Creature {
            id: self.last_id,
            uuid,
            species,
            body: frost_physics::Body::at(place),
            yaw,
            head: yaw,
            pitch: 0.0,
            health: if own.mind == Mind::Hops { (look * look) as f32 } else { own.health },
            guard: Guard::default(),
            air: 300,
            burning: 0,
            fallen: 0.0,
            age: if young { -YOUTH } else { 0 },
            love: 0,
            near: 0,
            look,
            blamed: 0,
            panic: 0,
            angry: 0,
            way: Vec::new(),
            goal: place,
            pace: 1.0,
            rest: 0,
            held_up: 0,
            reload: 0,
            fuse: 0,
            gaze: (DVec3::ZERO, 0),
            lays: 6000 + upto(random, 5999),
            kept: own.category == "creature",
            trader: (own.name == "villager").then(Box::default),
            dying: 0,
            shown: false,
            told: ([0.0; 3], [0.0; 3], [0; 9]),
        };
        creature.body.size = Some(creature.shape(own).0);
        creature
    }

    fn read_creature(&mut self, nbt: &Nbt, random: &mut Random) -> Option<Creature> {
        let name = short(nbt.get("id")?.str()?);
        let species = self.kinds.species.iter().position(|s| s.name == name)?;
        let floats = |key: &str| {
            let all: Vec<f64> = nbt.get(key)?.list().iter().filter_map(Nbt::float).filter(|v| v.is_finite()).collect();
            <[f64; 3]>::try_from(all).ok().map(DVec3::from)
        };
        let int = |key: &str| nbt.get(key).and_then(Nbt::int).unwrap_or(0) as i32;
        let mut creature = self.creature(species, floats("Pos")?, random);
        creature.body.velocity = floats("Motion").unwrap_or_default().clamp_length_max(2.0);
        if let Some(health) = nbt.get("Health").and_then(Nbt::float) {
            creature.health = health as f32;
        }
        // As it stands in the plans of villages.
        let work = |key: &str, kind: &str| self.facts.number(kind, nbt.get("VillagerData")?.get(key)?.str()?);
        let work = work("type", "villager_type").zip(work("profession", "villager_profession"));
        creature.look = work
            .map_or(int("frost_look"), |(land, work)| work * 8 + land)
            .clamp(0, 127)
            .max(i32::from(self.kinds.species[species].mind == Mind::Hops));
        (creature.age, creature.love, creature.burning) = (int("Age"), int("InLove"), int("Fire"));
        (creature.kept, creature.lays) = (int("PersistenceRequired") != 0 || creature.trader.is_some(), int("EggLayTime").max(1));
        if creature.trader.is_some() {
            creature.trader = Some(Box::new(Trader::read(nbt, &self.facts)));
        }
        creature.air = int("Air").clamp(0, 300);
        (creature.health > 0.0).then_some(creature)
    }

    /// What lives in a chunk that has just come: as it was saved, or for the first time.
    pub(super) fn wake(&mut self, pos: [i32; 2], saved: Option<Vec<Nbt>>, built: &[Nbt]) {
        let mut random = std::mem::replace(&mut self.ways.random, Random::new(0));
        match self.leaving.remove(&pos).or_else(|| self.parting.remove(&pos)).or(saved) {
            Some(all) => {
                self.homes.insert(pos);
                for one in &all {
                    let one = self.read_creature(one, &mut random);
                    self.creatures.extend(one);
                }
            }
            None => {
                self.populate(pos);
                for one in built {
                    let one = self.read_creature(one, &mut random);
                    self.homes.extend(one.as_ref().map(|_| pos));
                    self.creatures.extend(one);
                }
            }
        }
        self.ways.random = random;
    }

    /// Those in chunks that go away wait to be saved.
    pub(super) fn sleep(&mut self, chunks: &std::collections::HashSet<[i32; 2]>) {
        let mut gone = Vec::new();
        let species = &self.kinds.species;
        self.creatures.retain(|c| {
            let chunk = chunk_of(c.body.position.into());
            if !chunks.contains(&chunk) {
                return true;
            }
            if c.shown {
                gone.push(c.id);
            }
            if c.alive() {
                self.leaving.entry(chunk).or_default().push(c.save(&species[c.species], &self.facts));
            }
            false
        });
        // Where some were and none is left, that has to be written too.
        for chunk in self.homes.iter().filter(|h| chunks.contains(*h)) {
            self.leaving.entry(*chunk).or_default();
        }
        self.homes.retain(|h| !chunks.contains(h));
        self.forget(&gone);
    }

    /// The creatures of every chunk whose list may have changed.
    pub(super) fn housed(&self) -> HashMap<[i32; 2], Vec<Nbt>> {
        let mut all = self.leaving.clone();
        for home in &self.homes {
            all.entry(*home).or_default();
        }
        for c in self.creatures.iter().filter(|c| c.alive()) {
            let home = all.entry(chunk_of(c.body.position.into())).or_default();
            home.push(c.save(&self.kinds.species[c.species], &self.facts));
        }
        all
    }

    /// The player no longer sees these.
    pub(super) fn forget(&self, gone: &[i32]) {
        if let Some(player) = self.player.as_ref().filter(|_| !gone.is_empty()) {
            player.send(&gone.iter().fold(Writer::packet(79).var(gone.len() as i32), |p, id| p.var(*id)));
        }
    }

    pub(super) fn forget_creatures(&mut self) {
        self.creatures.iter_mut().for_each(|c| c.shown = false);
    }

    /// One tick of everything that lives, except for the player.
    pub(super) fn roam(&mut self) {
        let mut all = std::mem::take(&mut self.creatures);
        let mut random = std::mem::replace(&mut self.ways.random, Random::new(0));
        let near = |c: &Creature| Near {
            id: c.id,
            species: c.species,
            place: c.body.position,
            width: c.shape(&self.kinds.species[c.species]).0[0],
            young: c.young(),
            loves: c.love > 0,
        };
        let crowd: Vec<Near> = all.iter().filter(|c| c.alive()).map(near).collect();
        let (mut deeds, mut harms, mut gone) = (Vec::new(), Vec::new(), Vec::new());
        for (i, creature) in all.iter_mut().enumerate() {
            let species = &self.kinds.species[creature.species];
            let away = self.player.as_ref().map_or(f64::MAX, |p| DVec3::from(p.position).distance(creature.body.position));
            let peace = self.difficulty == 0 && species.category == "monster";
            let lost = !creature.kept && (away > AWAKE || away > 32.0 && upto(&mut random, 799) == 0);
            let below = creature.body.position.y < f64::from(self.map.min_section * 16 - 64);
            if !creature.alive() {
                creature.dying += 1;
            }
            if creature.dying > DYING || peace || below || (lost && self.player.is_some()) {
                creature.health = 0.0;
                gone.push(creature.id);
                continue;
            }
            let here = creature.body.position.floor().as_ivec3().to_array();
            if away > AWAKE || self.map.block(here).is_none() {
                continue;
            }
            let input =
                if creature.alive() { self.think(i, creature, &crowd, &mut random, &mut deeds) } else { Input::default() };
            self.go(creature, &input, &crowd);
            if creature.alive() {
                self.suffer(creature, &mut random).into_iter().for_each(|(harm, much)| harms.push((i, harm, much)));
            }
        }
        (self.creatures, self.ways.random) = (all, random);
        for (i, harm, much) in harms {
            self.strike(i, harm, much, None);
        }
        for deed in deeds {
            self.carry_out(deed);
        }
        let shown: Vec<i32> = self.creatures.iter().filter(|c| c.shown && gone.contains(&c.id)).map(|c| c.id).collect();
        if let Some(player) = &self.player {
            let dead = self.creatures.iter().filter(|c| c.shown && c.dying > DYING);
            dead.for_each(|c| player.send(&Writer::packet(35).raw(&c.id.to_be_bytes()).u8(60)));
        }
        self.forget(&shown);
        self.creatures.retain(|c| !gone.contains(&c.id));
        self.show_creatures();
    }

    /// Whether a creature may want to harm the player.
    fn is_prey(&self) -> bool {
        self.survives() && self.difficulty > 0 && self.player.as_ref().is_some_and(|p| p.body.health > 0.0)
    }

    /// Decides what to do and returns how to move for it.
    fn think(&self, i: usize, c: &mut Creature, crowd: &[Near], random: &mut Random, deeds: &mut Vec<Deed>) -> Input {
        let species = &self.kinds.species[c.species];
        let place = c.body.position;
        for left in [&mut c.panic, &mut c.angry, &mut c.love, &mut c.blamed, &mut c.reload, &mut c.rest, &mut c.gaze.1] {
            *left = (*left - 1).max(0);
        }
        // A dead one never grows up.
        if species.category == "creature" || c.trader.is_some() {
            c.age += if c.age < 0 { 1 } else { -i32::from(c.age > 0) };
        }
        if upto(random, 999) < 3 && c.reload == 0 {
            deeds.push(Deed::Says(i, "ambient"));
        }
        if species.name == "chicken" && !c.young() {
            c.lays -= 1;
            if c.lays <= 0 {
                c.lays = 6000 + upto(random, 5999);
                deeds.push(Deed::Lays(i));
            }
        }
        if matches!(species.mind, Mind::Swims | Mind::Flies) {
            if c.rest == 0 || place.distance_squared(c.goal) < 1.0 || c.body.against_wall {
                let mut near = |size: f64| (random.double() - 0.5) * size;
                let to = place + DVec3::new(near(16.0), near(8.0), near(16.0));
                let fluid = self.fluid(to);
                if fluid == if species.mind == Mind::Swims { Fluid::Water } else { Fluid::None } && is_clear(self, place, to) {
                    (c.goal, c.rest) = (to, 60 + upto(random, 60));
                }
            }
            return Input::default();
        }
        let player = self.player.as_ref();
        let target = player.map(|p| (DVec3::from(p.position), DVec3::from(p.position) + DVec3::Y * p.eyes(), p));
        if let Some((feet, eyes, player)) = target.filter(|_| self.is_prey()) {
            let away = feet.distance(place);
            let sight = species.sight * if player.sneaking { 0.8 } else { 1.0 };
            let wild = match species.mind {
                Mind::Hunts | Mind::Shoots | Mind::Explodes | Mind::Hops => {
                    let [lamps, sky] = self.lights(place.floor().as_ivec3().to_array());
                    !species.name.contains("spider") || lamps.max(sky - self.dusk()) < 12
                }
                // An enderman wants not to be looked at.
                _ if species.name == "enderman" => {
                    let to = c.eyes(species) - eyes;
                    let straight = look(player.yaw, player.pitch).dot(to.normalize_or_zero()) > 1.0 - 0.025 / to.length();
                    straight && player.items[5].as_ref().is_none_or(|i| self.facts.name("item", i.id) != Some("carved_pumpkin"))
                }
                _ => false,
            };
            let sees = (away < sight || c.angry > 0 && away < 64.0) && is_clear(self, c.eyes(species), eyes);
            if sees && (wild || c.angry > 0) {
                let long = if matches!(species.mind, Mind::Defends) { 400 } else { 60 };
                c.angry = c.angry.max(long);
            }
            if c.angry > 0 {
                return self.fight(i, c, (feet, eyes, sees), random, deeds);
            }
        } else {
            c.angry = 0;
        }
        c.fuse = (c.fuse - 1).max(0);
        if species.mind == Mind::Hops {
            if c.body.on_ground && c.rest == 0 {
                (c.rest, c.goal) = (40 + upto(random, 60), place + look(random.float() * 360.0, 0.0));
                return self.hop(c);
            }
            return Input { yaw: c.yaw, ..Input::default() };
        }
        if c.panic > 0 {
            if c.way.is_empty() {
                self.stroll(c, 5, random);
                c.pace = match species.name.as_str() {
                    "cow" | "mooshroom" => 2.0,
                    "rabbit" => 2.2,
                    "chicken" => 1.4,
                    _ => 1.25,
                };
            }
            return self.follow(c);
        }
        if let Some(input) = self.dwell(i, c, random, deeds) {
            return input;
        }
        // Those that are in love look for each other.
        let others = || crowd.iter().filter(|o| o.species == c.species && o.id != c.id);
        let nearest = |a: &&Near, b: &&Near| a.place.distance_squared(place).total_cmp(&b.place.distance_squared(place));
        if c.love > 0 {
            if let Some(other) = others().filter(|o| o.loves && o.place.distance(place) < 8.0).min_by(nearest) {
                (c.gaze, c.near) = ((other.place, 10), c.near + 1);
                if c.near >= 60 && other.place.distance(place) < 3.0 && c.id < other.id {
                    c.near = 0;
                    deeds.push(Deed::Breeds(i, other.id));
                }
                let to = other.place;
                return self.approach(c, to, 1.0, 1.0);
            }
            c.near = 0;
        }
        let wanted = |id: u16| self.likes(species, id);
        if let Some((feet, eyes, player)) = target
            && feet.distance(place) < 10.0
            && [player.slot + crate::bag::HOTBAR, crate::bag::OFF_HAND]
                .iter()
                .any(|s| player.items[*s].as_ref().is_some_and(|i| wanted(i.id)))
        {
            c.gaze = (eyes, 10);
            return self.approach(c, feet, 2.5, 1.2);
        }
        if c.young()
            && let Some(parent) = others().filter(|o| !o.young && o.place.distance(place) < 16.0).min_by(nearest)
            && parent.place.distance(place) > 3.0
        {
            let to = parent.place;
            return self.approach(c, to, 3.0, 1.1);
        }
        if species.name == "sheep" && c.way.is_empty() && upto(random, if c.young() { 49 } else { 999 }) == 0 {
            let here = place.floor().as_ivec3().to_array();
            let under = [here[0], here[1] - 1, here[2]];
            let is = |pos, name: &str| self.map.block(pos).is_some_and(|s| self.facts.table.block(s).name == name);
            if is(here, "short_grass") || is(under, "grass_block") {
                deeds.push(Deed::Says(i, "eat"));
                deeds.push(Deed::Grazes(if is(here, "short_grass") { here } else { under }, is(here, "short_grass")));
                c.look &= 15;
                c.rest = 40;
                c.age += if c.young() { 1200.min(-c.age) } else { 0 };
            }
        }
        if c.way.is_empty() && c.rest == 0 && upto(random, 119) == 0 {
            self.stroll(c, 10, random);
            c.pace = if ["villager", "iron_golem"].contains(&species.name.as_str()) { 0.6 } else { 1.0 };
        }
        if c.gaze.1 == 0 && upto(random, 49) == 0 {
            let near = target.filter(|t| t.1.distance(place) < 8.0).map(|t| t.1);
            let around = c.eyes(species) + look(random.float() * 360.0, 0.0) * 4.0;
            c.gaze = (near.unwrap_or(around), 40 + upto(random, 40));
        }
        self.follow(c)
    }

    /// Whether a kind follows this item and breeds with it.
    pub(super) fn likes(&self, species: &Species, item: u16) -> bool {
        species.category == "creature"
            && self.facts.name("item", item).is_some_and(|n| self.facts.tagged("item", &format!("{}_food", species.name), n))
    }

    fn fight(
        &self,
        i: usize,
        c: &mut Creature,
        (feet, eyes, sees): (DVec3, DVec3, bool),
        random: &mut Random,
        deeds: &mut Vec<Deed>,
    ) -> Input {
        let species = &self.kinds.species[c.species];
        let place = c.body.position;
        let away = feet.distance(place);
        c.gaze = (eyes, 10);
        let [width, height] = c.shape(species).0;
        let apart = (feet - place).abs();
        // How far arms reach beyond the body.
        let reach = width / 2.0 + 0.3 + if species.mind == Mind::Hops { 0.1 } else { 0.83 };
        let touches = apart.x < reach && apart.z < reach && feet.y < place.y + height && place.y < feet.y + 1.8;
        match species.mind {
            Mind::Explodes => {
                c.fuse = if sees && away < if c.fuse > 0 { 7.0 } else { 3.0 } { c.fuse + 1 } else { (c.fuse - 1).max(0) };
                if c.fuse == 1 {
                    deeds.push(Deed::Says(i, "primed"));
                }
                if c.fuse >= 30 {
                    deeds.push(Deed::Explodes(i));
                }
                if c.fuse > 0 {
                    c.way.clear();
                    return self.follow(c);
                }
            }
            Mind::Shoots if sees && away < 15.0 => {
                if c.reload == 0 {
                    c.reload = if self.difficulty == 3 { 40 } else { 60 };
                    deeds.push(Deed::Shoots(i));
                }
                c.way.clear();
                // It keeps away.
                let back = if away < 4.0 { -species.speed } else { 0.0 };
                c.yaw = turned(c.yaw, yaw_to(eyes - place), 30.0);
                let sideways = species.speed * 0.5 * if (self.ticks / 60 + c.id as u64).is_multiple_of(2) { 1.0 } else { -1.0 };
                let jump = c.body.in_water || c.body.against_wall;
                c.pace = 1.0;
                return Input { forward: back, left: sideways, yaw: c.yaw, jump, ..Input::default() };
            }
            Mind::Hops => {
                if touches && c.reload == 0 && c.look > 1 {
                    c.reload = 10;
                    deeds.push(Deed::Bites(i, c.look as f32));
                }
                if c.body.on_ground && c.rest == 0 {
                    (c.rest, c.goal) = ((10 + upto(random, 20)) / 3 + 10, feet);
                    return self.hop(c);
                }
                return Input { yaw: c.yaw, jump: c.body.in_water, ..Input::default() };
            }
            _ if touches && sees && c.reload == 0 => {
                c.reload = 20;
                deeds.push(Deed::Bites(i, species.damage));
            }
            _ => {}
        }
        if species.name == "enderman" && (c.body.in_water || away > 16.0 && upto(random, 59) == 0) {
            self.blink(c, random);
        }
        let pace = if c.young() { 1.5 } else { 1.0 } * if species.name == "enderman" { 1.5 } else { 1.0 };
        if away < 2.0 && sees {
            // Straight on.
            c.way = vec![feet.floor().as_ivec3().to_array()];
            c.pace = pace;
            c.rest = 0;
            return self.follow(c);
        }
        self.approach(c, feet, 0.0, pace)
    }

    /// An enderman is somewhere else at once.
    pub(super) fn blink(&self, c: &mut Creature, random: &mut Random) {
        for _ in 0..16 {
            let mut near = |size: i32| upto(random, size * 2) - size;
            let to = c.body.position.floor().as_ivec3() + glam::IVec3::new(near(32), near(16), near(32));
            let ground = self.ground(c);
            if let Some(to) = ground.settle(to.to_array(), 16)
                && self.fluid(DVec3::from(super::middle(to))) == Fluid::None
                && let Some(floor) = ground.floor(to)
            {
                let [x, _, z] = super::middle(to);
                c.body.position = DVec3::new(x, floor, z);
                (c.body.velocity, c.fallen) = (DVec3::ZERO, 0.0);
                c.way.clear();
                return;
            }
        }
    }

    pub(super) fn fluid(&self, at: DVec3) -> Fluid {
        let state = self.map.block(at.floor().as_ivec3().to_array()).unwrap_or(0);
        self.facts.table.state(state).fluid
    }

    fn ground(&self, c: &Creature) -> Ground<'_> {
        let height = c.shape(&self.kinds.species[c.species]).0[1].ceil().max(1.0) as i32;
        Ground { map: &self.map, table: &self.facts.table, height, opens: c.trader.is_some() }
    }

    /// Goes towards something until it is as near as `enough`.
    pub(super) fn approach(&self, c: &mut Creature, to: DVec3, enough: f64, pace: f64) -> Input {
        if to.distance(c.body.position) <= enough {
            c.way.clear();
        } else if c.rest == 0 {
            let [from, to] = [c.body.position + DVec3::Y * 0.1, to].map(|p| p.floor().as_ivec3().to_array());
            let ground = self.ground(c);
            let to = ground.settle(to, 4).unwrap_or(to);
            c.way = ground.way(from, to);
            // Whoever cannot get there thinks about it for longer.
            let lost = if c.way.last() == Some(&to) { 0 } else { 30 };
            c.way.reverse();
            // Not all of them in the same tick.
            (c.rest, c.pace) = (10 + c.id % 8 + (to[0] - from[0]).abs() / 4 + lost, pace);
        }
        self.follow(c)
    }

    /// Goes anywhere near.
    fn stroll(&self, c: &mut Creature, far: i32, random: &mut Random) {
        let ground = self.ground(c);
        let from = (c.body.position + DVec3::Y * 0.1).floor().as_ivec3().to_array();
        let mut near = |size: i32| upto(random, size * 2) - size;
        let to = [from[0] + near(far), from[1] + near(3) + 3, from[2] + near(far)];
        if let Some(to) = ground.settle(to, 7).filter(|t| self.fluid(DVec3::from(super::middle(*t))) == Fluid::None) {
            c.way = ground.way(from, to);
            c.way.reverse();
        }
    }

    /// Walks on along the way.
    pub(super) fn follow(&self, c: &mut Creature) -> Input {
        let species = &self.kinds.species[c.species];
        let place = c.body.position;
        let mut input = Input { jump: c.body.in_water || c.body.in_lava, ..Input::default() };
        // Drowned ones do not swim up.
        input.jump &= !species.name.contains("drowned") || c.body.against_wall;
        if let Some(next) = c.way.last() {
            let to = DVec3::from(super::middle(*next)) - place;
            let flat = DVec3::new(to.x, 0.0, to.z);
            if flat.length() < 0.35 && to.y < 1.0 {
                c.way.pop();
                c.held_up = 0;
            }
            input.forward = species.speed * c.pace;
            c.yaw = turned(c.yaw, yaw_to(flat), 60.0);
            input.jump |= c.body.on_ground && to.y > species.step && (flat.length() < 1.3 || c.body.against_wall);
            c.held_up += 1;
            if c.held_up > 60 {
                (c.held_up, c.rest) = (0, 0);
                c.way.clear();
            }
        }
        input.yaw = c.yaw;
        if c.gaze.1 > 0 {
            let to = c.gaze.0 - c.eyes(species);
            c.head = turned(c.head, yaw_to(to), 10.0);
            c.pitch = turned(c.pitch, (-to.y).atan2(to.x.hypot(to.z)).to_degrees() as f32, 10.0);
            if c.way.is_empty() {
                c.yaw = turned(c.yaw, c.head, 4.0);
            }
        } else {
            c.head = turned(c.head, c.yaw, 10.0);
            c.pitch = turned(c.pitch, 0.0, 5.0);
        }
        c.head = c.yaw + (turned(c.yaw, c.head, 75.0) - c.yaw);
        input
    }

    /// A slime jumps towards its goal.
    fn hop(&self, c: &mut Creature) -> Input {
        c.yaw = yaw_to(c.goal - c.body.position);
        c.head = c.yaw;
        let push = look(c.yaw, 0.0) * (0.15 + 0.05 * f64::from(c.look));
        c.body.velocity += push;
        Input { jump: true, yaw: c.yaw, ..Input::default() }
    }

    /// Moves a creature by one tick.
    fn go(&self, c: &mut Creature, input: &Input, crowd: &[Near]) {
        let species = &self.kinds.species[c.species];
        let space =
            Space { map: &self.map, table: &self.facts.table, surfaces: &self.ways.surfaces, on_lava: false, moving: &[] };
        let shape = c.shape(species).0;
        c.body.size = Some(shape);
        let before = c.body.position;
        // Bodies push each other away.
        for other in crowd.iter().filter(|o| o.id != c.id) {
            let by = c.body.position - other.place;
            let far = by.x.abs().max(by.z.abs());
            if far < (shape[0] + other.width) / 2.0 && by.y.abs() < shape[1] && far > 0.01 {
                c.body.velocity += DVec3::new(by.x, 0.0, by.z).normalize_or_zero() * 0.03;
            }
        }
        let water = self.fluid(c.body.position + DVec3::Y * shape[1] / 2.0) == Fluid::Water;
        if species.mind == Mind::Flies || species.mind == Mind::Swims && water {
            let speed = if species.mind == Mind::Flies { 0.2 } else { (species.speed * 0.12).clamp(0.05, 0.15) };
            let to = c.goal - c.body.position;
            let wish = if c.alive() { to.normalize_or_zero() * speed.min(to.length()) } else { DVec3::ZERO };
            c.body.velocity = c.body.velocity.lerp(wish, 0.1);
            let step = sweep(&space, c.body.bounds(), c.body.velocity);
            c.body.against_wall = step.distance_squared(c.body.velocity) > 1e-9;
            c.body.position += step;
            if step.length_squared() > 1e-5 {
                c.yaw = turned(c.yaw, yaw_to(step), 15.0);
                c.pitch = turned(c.pitch, (-step.y).atan2(step.x.hypot(step.z)).to_degrees() as f32, 10.0);
                c.head = c.yaw;
            }
            c.fallen = 0.0;
            return;
        }
        if species.mind == Mind::Swims && c.body.on_ground {
            // On land it only flops about.
            c.body.velocity += DVec3::new(f64::from(c.id % 3 - 1) * 0.05, 0.35, f64::from(c.id / 3 % 3 - 1) * 0.05);
        }
        let abilities = Abilities { walk_speed: species.speed * c.pace, step_height: species.step, ..Abilities::default() };
        c.body.tick(&space, input, &abilities);
        if species.name.contains("spider") && c.body.against_wall && !c.way.is_empty() {
            c.body.velocity.y = 0.2;
        }
        // Hens and parrots flutter down.
        if matches!(species.name.as_str(), "chicken" | "parrot") && c.body.velocity.y < 0.0 {
            c.body.velocity.y *= 0.6;
        }
        let fell = before.y - c.body.position.y;
        c.fallen = if c.body.in_water { 0.0 } else { c.fallen + fell.max(0.0) };
    }

    /// What the place does to a creature.
    fn suffer(&self, c: &mut Creature, random: &mut Random) -> Vec<(Harm, f32)> {
        let species = &self.kinds.species[c.species];
        let ([width, height], eyes) = c.shape(species);
        let place = c.body.position;
        let around: Around = self.around(place.into(), width / 2.0, height, eyes);
        let mut harms = Vec::new();
        c.guard.tick();
        if c.body.on_ground {
            let much = (std::mem::take(&mut c.fallen) - 3.0).ceil() as f32;
            if much > 0.0 && !species.lands_softly {
                harms.push((Harm::Inner, much));
            }
        }
        if species.burns && !around.wet && c.burning < 20 && self.dusk() < 4 {
            let head = (place + DVec3::Y * eyes).floor().as_ivec3().to_array();
            if self.map.light(head)[0] == 15 && upto(random, 19) == 0 {
                c.burning = 160;
            }
        }
        if around.in_lava {
            c.burning = 300;
            harms.push((Harm::Fire, 4.0));
        } else if around.in_fire {
            c.burning = c.burning.max(160);
            harms.push((Harm::Fire, 1.0));
        }
        if around.wet {
            c.burning = 0;
        }
        if c.burning > 0 {
            if c.burning % 20 == 0 && !around.in_lava {
                harms.push((Harm::Inner, 1.0));
            }
            c.burning -= 1;
        }
        if species.name == "enderman" && around.wet {
            harms.push((Harm::Inner, 1.0));
            self.blink(c, random);
        }
        c.air = if around.eyes_in_water && !species.breathes_water { c.air - 1 } else { 300 };
        if c.air <= -20 {
            c.air = 0;
            harms.push((Harm::Inner, 2.0));
        }
        if around.stings {
            harms.push((Harm::Blow, 1.0));
        }
        if around.stuck {
            harms.push((Harm::Inner, 1.0));
        }
        harms
    }

    /// Something harms a creature. `by` is where a blow of the player came from, with how far it throws. `true` if it was hurt.
    pub(super) fn strike(&mut self, i: usize, harm: Harm, much: f32, by: Option<(DVec3, f64)>) -> bool {
        let Some(c) = self.creatures.get_mut(i).filter(|c| c.alive()) else { return false };
        let species = &self.kinds.species[c.species];
        let more = c.guard.lands(much);
        if more <= 0.0 {
            return false;
        }
        c.health -= protected(harm, more, [species.armor, 0.0]);
        let mut yaw = 0.0;
        if let Some(trader) = &mut c.trader {
            trader.asleep = false;
        }
        if species.mind == Mind::Timid {
            c.panic = 100;
            c.way.clear();
            c.love = 0;
        }
        if let Some((from, push)) = by {
            let way = c.body.position - from;
            yaw = yaw_to(way);
            (c.blamed, c.angry) = (100, if species.mind == Mind::Timid { 0 } else { 400 });
            let push = push * (1.0 - species.holds);
            let v = c.body.velocity;
            let to = DVec3::new(way.x, 0.0, way.z).normalize_or_zero() * push;
            let up = if c.body.on_ground { (v.y / 2.0 + push).min(0.4) } else { v.y };
            c.body.velocity = DVec3::new(v.x / 2.0 + to.x, up, v.z / 2.0 + to.z);
        }
        let dead = c.health <= 0.0;
        if dead {
            (c.dying, c.health) = (1, 0.0);
        }
        let (id, shown, name, at) = (c.id, c.shown, species.name.clone(), c.body.position);
        if let Some(player) = self.player.as_ref().filter(|_| shown) {
            player.send(&Writer::packet(44).var(id).f32(yaw));
            if dead {
                player.send(&Writer::packet(35).raw(&id.to_be_bytes()).u8(3));
            }
        }
        self.cry(&name, if dead { "death" } else { "hurt" }, at);
        if dead {
            self.leave(i);
        } else if name == "enderman" && chance(&mut self.ways.random, 0.5) {
            let mut c = self.creatures.swap_remove(i);
            let mut random = std::mem::replace(&mut self.ways.random, Random::new(0));
            self.blink(&mut c, &mut random);
            self.ways.random = random;
            // Everything keeps its place in the list.
            let last = self.creatures.len();
            self.creatures.push(c);
            self.creatures.swap(i, last);
        }
        true
    }

    fn cry(&mut self, name: &str, what: &str, at: DVec3) {
        // Husks and others have all of their own, slimes speak only when they are hurt.
        self.noise_as(&format!("entity.{name}.{what}"), at.into(), 1.0, 6);
    }

    /// What is left of a creature that has just died.
    fn leave(&mut self, i: usize) {
        let c = &self.creatures[i];
        let species = &self.kinds.species[c.species];
        let (at, killed) = (c.body.position, c.blamed > 0);
        let tool = self.player.as_ref().filter(|_| killed).and_then(|p| p.items[crate::bag::HOTBAR + p.slot].as_ref());
        let cooked = |item: &Item| self.ways.recipes.bake("smelting", item).map(|b| b.result.id);
        let victim = Victim { young: c.young(), burns: c.burning > 0, look: c.look, cooked: &cooked };
        let case = Case { facts: &self.facts, tool, pos: [0; 3], state: 0, at: &|_| None, player: killed, victim: Some(victim) };
        let table = format!("entities/{}", species.name);
        let grown = !c.young() || species.category != "creature";
        let mut random = std::mem::replace(&mut self.ways.random, Random::new(0));
        let items = if grown { self.works.loot.roll(&table, &case, &mut random) } else { Vec::new() };
        let worth = match species.mind {
            _ if !killed || !grown => 0,
            Mind::Hops => c.look,
            _ if species.category == "monster" => 5 * if c.young() { 5 } else { 2 } / 2,
            _ => 1 + upto(&mut random, 2),
        };
        let (kind, look) = (c.species, c.look);
        if species.mind == Mind::Hops && look > 1 {
            for _ in 0..2 + upto(&mut random, 2) {
                let mut near = |size: f64| (random.double() - 0.5) * size;
                let place = at + DVec3::new(near(0.5), 0.3, near(0.5));
                let mut part = self.creature(kind, place, &mut random);
                (part.look, part.health) = (look / 2, (look * look / 4) as f32);
                self.creatures.push(part);
            }
        }
        self.ways.random = random;
        for item in items {
            self.scatter(item, at + DVec3::Y * 0.3);
        }
        self.reward(worth, at);
    }

    fn carry_out(&mut self, deed: Deed) {
        let Some(player) = &self.player else { return };
        let tell = |i: usize, packet: &Writer| {
            if self.creatures.get(i).is_some_and(|c| c.shown) {
                player.send(packet);
            }
        };
        match deed {
            Deed::Says(i, what) => {
                let Some(c) = self.creatures.get(i) else { return };
                if what == "eat" {
                    return tell(i, &Writer::packet(35).raw(&c.id.to_be_bytes()).u8(10));
                }
                let (name, at) = (self.kinds.species[c.species].name.clone(), c.body.position);
                self.cry(&name, what, at);
            }
            Deed::Bites(i, much) => {
                let Some(c) = self.creatures.get(i) else { return };
                tell(i, &Writer::packet(124).var(c.id).u8(0));
                let at = c.body.position;
                self.bite(much, at, 0.4);
            }
            Deed::Shoots(i) => self.shoot(i),
            Deed::Seeks(i, bed) => self.seek(i, bed),
            Deed::Works(i) => self.work(i),
            Deed::Opens(door, open) => self.move_door(door, open),
            Deed::Explodes(i) => {
                let c = &mut self.creatures[i];
                let at = c.body.position;
                (c.health, c.dying) = (0.0, DYING);
                self.explode(at, 3.0, false);
            }
            Deed::Lays(i) => {
                let c = &self.creatures[i];
                let (at, look) = (c.body.position, c.look as u16);
                let egg = match self.facts.name("chicken_variant", look) {
                    Some("cold") => "blue_egg",
                    Some("warm") => "brown_egg",
                    _ => "egg",
                };
                if let Some(egg) = self.facts.item(egg, 1) {
                    self.scatter(egg, at);
                    self.noise_as("entity.chicken.egg", at.into(), 1.0, 6);
                }
            }
            Deed::Grazes(pos, plant) => {
                let to = if plant { Some(0) } else { self.facts.table.read_state("dirt") };
                if let Some(to) = to {
                    self.change(&[(pos, to)]);
                }
            }
            Deed::Breeds(i, other) => {
                let Some(other) = self.creatures.iter().position(|c| c.id == other) else { return };
                for parent in [i, other] {
                    let parent = &mut self.creatures[parent];
                    (parent.age, parent.love) = (6000, 0);
                }
                let (at, kind) = (self.creatures[i].body.position, self.creatures[i].species);
                let looks = [self.creatures[i].look, self.creatures[other].look & 15];
                let mut random = std::mem::replace(&mut self.ways.random, Random::new(0));
                let mut child = self.creature(kind, at, &mut random);
                (child.age, child.look) = (-YOUTH, looks[upto(&mut random, 1) as usize] & 15);
                let worth = 1 + upto(&mut random, 6);
                self.ways.random = random;
                self.creatures.push(child);
                self.reward(worth, at);
            }
        }
    }

    /// The player clicks on a creature with something in the hand.
    pub(super) fn feed(&mut self, id: i32, off_hand: bool) {
        let slot = self.held_slot(off_hand);
        let Some(i) = self.creatures.iter().position(|c| c.id == id && c.alive()) else { return };
        let Some(player) = &self.player else { return };
        let c = &mut self.creatures[i];
        let species = &self.kinds.species[c.species];
        if DVec3::from(player.position).distance(c.body.position) > 6.0 {
            return;
        }
        if c.trader.is_some() {
            if !off_hand {
                self.greet(i);
            }
            return;
        }
        let Some(item) = &player.items[slot] else { return };
        let name = self.facts.name("item", item.id).unwrap_or("");
        let at = c.body.position;
        if species.name == "sheep"
            && let Some(color) = name.strip_suffix("_dye").and_then(|n| DYES.iter().position(|d| *d == n))
        {
            if c.look & 15 != color as i32 {
                c.look = c.look & 16 | color as i32;
                self.spend(slot, None);
            }
        } else if species.name == "sheep" && name == "shears" && c.look & 16 == 0 && !c.young() {
            c.look |= 16;
            let wool = self.facts.item(&format!("{}_wool", DYES[(c.look & 15) as usize]), 1);
            for _ in 0..=upto(&mut self.ways.random, 2) {
                if let Some(wool) = wool.clone() {
                    self.scatter(wool, at + DVec3::Y);
                }
            }
            self.wear(slot, 1);
            self.noise_as("entity.sheep.shear", at.into(), 1.0, 6);
        } else if matches!(species.name.as_str(), "cow" | "goat" | "mooshroom") && name == "bucket" && !c.young() {
            let milk = self.facts.item("milk_bucket", 1);
            self.spend(slot, milk);
            self.noise_as("entity.cow.milk", at.into(), 1.0, 6);
        } else if self.facts.tagged("item", &format!("{}_food", species.name), name) && species.category == "creature" {
            if c.young() {
                // A tenth of the time that is left.
                c.age -= c.age / 10;
            } else if c.age == 0 && c.love == 0 {
                c.love = 600;
                if let Some(player) = self.player.as_ref().filter(|_| c.shown) {
                    player.send(&Writer::packet(35).raw(&c.id.to_be_bytes()).u8(18));
                }
            } else {
                return;
            }
            self.spend(slot, None);
        }
    }

    fn show_creatures(&mut self) {
        let Some(player) = &self.player else { return };
        let own = DVec3::from(player.position);
        for c in &mut self.creatures {
            let species = &self.kinds.species[c.species];
            let place = c.body.position;
            let away = (place - own).with_y(0.0).length();
            let near = away < species.shown_within() && player.sent.contains(&chunk_of(place.into()));
            let now = (place.to_array(), [c.yaw, c.pitch, c.head], c.state(species));
            if near && !c.shown {
                let packet = Writer::packet(1).var(c.id).raw(&c.uuid).var(species.number).vec3(now.0).packed_vec3([0.0; 3]);
                player.send(&packet.u8(angle(c.pitch)).u8(angle(c.yaw)).u8(angle(c.head)).var(0));
                player.send(&c.data(species));
                if species.mind == Mind::Shoots {
                    let bow = self.facts.item(if species.name == "pillager" { "crossbow" } else { "bow" }, 1);
                    player.send(&Item::show(bow.as_ref(), Writer::packet(105).var(c.id).u8(0)));
                }
                c.told = now;
            } else if !near && c.shown {
                player.send(&Writer::packet(79).var(1).var(c.id));
            } else if near {
                if c.told.2 != now.2 {
                    player.send(&c.data(species));
                    c.told.2 = now.2;
                }
                let moved = DVec3::from(c.told.0).distance_squared(place) > 1e-6;
                let turned = c.told.1.iter().zip(now.1).any(|(a, b)| (a - b).abs() > 1.4);
                if (moved || turned) && (self.ticks + c.id as u64).is_multiple_of(3) {
                    let packet = Writer::packet(36).var(c.id).var(0).vec3(now.0).f32(c.yaw).f32(c.pitch).f32(c.head);
                    player.send(&packet.bool(c.body.on_ground));
                    (c.told.0, c.told.1) = (now.0, now.1);
                }
            }
            c.shown = near;
        }
    }

    /// Whether a box meets a creature.
    pub(super) fn meets_creature(&self, area: &frost_world::Aabb) -> bool {
        let meets = |c: &Creature| {
            let own = c.body.bounds();
            (0..3).all(|i| own[i] < area[i + 3] - 1e-6 && own[i + 3] > area[i] + 1e-6)
        };
        self.creatures.iter().any(|c| c.alive() && meets(c))
    }

    /// For the command.
    pub(super) fn summon(&mut self, name: &str, count: i32) -> bool {
        let Some(species) = self.kinds.species.iter().position(|s| s.name == name) else { return false };
        let Some(player) = &self.player else { return false };
        let at = DVec3::from(player.position) + look(player.yaw, 0.0) * 3.0;
        let mut random = std::mem::replace(&mut self.ways.random, Random::new(0));
        for _ in 0..count {
            let mut one = self.creature(species, at, &mut random);
            (one.kept, one.age) = (true, 0);
            self.creatures.push(one);
        }
        self.ways.random = random;
        true
    }

    pub(super) fn choose<'a>(&self, all: &'a [Entry], random: &mut Random) -> Option<&'a Entry> {
        pick(random, all, |e| e.weight)
    }
}
