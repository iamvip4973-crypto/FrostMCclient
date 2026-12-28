//! Joins plans to one building, joint to joint, as the wiki's page about jigsaw blocks describes it.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError};

use serde_json::Value;

use super::plan::{Change, Joint, Plan, turned_place, turned_side, turned_size};
use super::{Bend, Builder, Building, Cuboid, Kind, Layer, Part, Piece, cuboid, holds, meets};
use crate::facts::short;
use crate::grow::{Files, SEA, pick, upto};
use crate::land::density::Memory;
use crate::land::maker::Maker;
use crate::land::random::Random;
use crate::place::beside;

/// How something that is joined begins and how far it goes.
pub struct Form {
    pool: String,
    /// How many plans lead from the first one to the last at most.
    size: u32,
    /// The height at which it begins, or how far from the ground.
    height: Value,
    on_ground: bool,
    reach: i32,
    /// Leaves more room above low pieces.
    roomy: bool,
    /// The joint of the first plan that is where all begins.
    first: Option<String>,
    /// Pools that mean another one each time.
    others: Vec<Value>,
    /// How far it stays away from the bottom and the top of the world.
    edge: i32,
}

/// One thing that can be joined.
pub struct Choice {
    part: Option<Arc<Part>>,
    size: [i32; 3],
    joints: Vec<Joint>,
    follows: bool,
    weight: u32,
}

pub struct Pool {
    choices: Vec<Choice>,
    fallback: String,
}

/// A piece that may get neighbours.
struct Open {
    piece: usize,
    depth: u32,
    joints: Vec<Joint>,
    order: i64,
}

/// Where pieces must not be in each other's way.
struct Room {
    /// Of a piece, with what is left free above it.
    own: Cuboid,
    /// The piece that it is in.
    within: Option<usize>,
}

impl Form {
    pub fn read(form: &Value) -> Result<Self, String> {
        let number = |v: &Value| v.as_i64().unwrap_or(0) as i32;
        let reach = &form["max_distance_from_center"];
        Ok(Self {
            pool: short(form["start_pool"].as_str().ok_or("a building without a beginning")?).to_owned(),
            size: form["size"].as_u64().unwrap_or(1) as u32,
            height: form["start_height"].clone(),
            on_ground: form["project_start_to_heightmap"].is_string(),
            reach: reach.as_i64().or(reach["horizontal"].as_i64()).unwrap_or(80) as i32,
            roomy: form["use_expansion_hack"] == true,
            first: form["start_jigsaw_name"].as_str().map(|n| short(n).to_owned()),
            others: form["pool_aliases"].as_array().cloned().unwrap_or_default(),
            edge: number(&form["dimension_padding"]).max(number(&form["dimension_padding"]["bottom"])),
        })
    }
}

fn shuffled<T>(mut all: Vec<T>, random: &mut Random) -> Vec<T> {
    for i in (1..all.len()).rev() {
        all.swap(i, random.below(i as u32 + 1) as usize);
    }
    all
}

/// Those of a piece after it was turned, in the order in which they are done.
fn joints(all: &[Joint], size: [i32; 3], turns: u8, random: &mut Random) -> Vec<Joint> {
    let turn = |j: &Joint| Joint {
        pos: turned_place(j.pos, size, turns),
        front: turned_side(j.front, turns),
        top: turned_side(j.top, turns),
        ..j.clone()
    };
    let mut all = shuffled(all.iter().map(turn).collect(), random);
    all.sort_by_key(|j| std::cmp::Reverse(j.order[0]));
    all
}

/// Which pools mean another one this time.
fn others(all: &[Value], random: &mut Random, to: &mut HashMap<String, String>) {
    let weight = |v: &&Value| v["weight"].as_u64().unwrap_or(1) as u32;
    let text = |v: &Value| short(v.as_str().unwrap_or("")).to_owned();
    for one in all {
        let among = |key: &str| one[key].as_array().into_iter().flatten().collect::<Vec<_>>();
        match short(one["type"].as_str().unwrap_or("")) {
            "random_group" => {
                if let Some(group) = pick(random, &among("groups"), weight) {
                    others(group["data"].as_array().map_or(&[][..], Vec::as_slice), random, to);
                }
            }
            "random" => {
                if let Some(target) = pick(random, &among("targets"), weight) {
                    to.insert(text(&one["alias"]), text(&target["data"]));
                }
            }
            _ => {
                to.insert(text(&one["alias"]), text(&one["target"]));
            }
        }
    }
}

/// The heights of the land, each worked out once.
pub struct Ground<'a> {
    maker: &'a Maker,
    memory: &'a mut Memory,
    known: HashMap<[i32; 2], i32>,
    chunk: Option<[i32; 2]>,
}

impl<'a> Ground<'a> {
    pub fn new(maker: &'a Maker, memory: &'a mut Memory) -> Self {
        Self { maker, memory, known: HashMap::new(), chunk: None }
    }

    fn turn_to(&mut self, [x, z]: [i32; 2]) {
        let chunk = [x >> 4, z >> 4];
        if self.chunk != Some(chunk) {
            self.maker.turn_to(chunk, self.memory);
            self.chunk = Some(chunk);
        }
    }

    /// The first height above the ground, which may be in water.
    pub fn floor(&mut self, place: [i32; 2]) -> i32 {
        if let Some(known) = self.known.get(&place) {
            return *known;
        }
        self.turn_to(place);
        let floor = self.maker.floor(place, self.memory);
        self.known.insert(place, floor);
        floor
    }

    /// The first height above the ground and the water.
    fn at(&mut self, place: [i32; 2]) -> i32 {
        self.floor(place).max(SEA)
    }

    pub fn biome(&mut self, at: [i32; 3]) -> u16 {
        self.turn_to([at[0], at[2]]);
        self.maker.biome(at, self.memory)
    }
}

impl Builder {
    /// A pool by its name, without what cannot be read.
    fn pool(&self, name: &str) -> Arc<Pool> {
        let mut pools = self.pools.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = pools.get(name) {
            return Arc::clone(known);
        }
        let pool = self.read_pool(name).unwrap_or_else(|e| {
            eprintln!("The pool {name} cannot be used: {e}");
            Pool { choices: Vec::new(), fallback: "empty".into() }
        });
        let pool = Arc::new(pool);
        pools.insert(name.to_owned(), Arc::clone(&pool));
        pool
    }

    fn read_pool(&self, name: &str) -> Result<Pool, String> {
        let rules = self.rules.lock().unwrap_or_else(PoisonError::into_inner);
        let form = rules.read("worldgen/template_pool", name)?;
        let files = Files {
            rules: &rules,
            facts: &self.facts,
            heights: self.heights,
            unknown: Default::default(),
            known: Default::default(),
        };
        let mut choices = Vec::new();
        for one in form["elements"].as_array().into_iter().flatten() {
            // One of Minecraft's own pools names a plan that does not exist.
            match self.choice(&files, &one["element"], one["weight"].as_u64().unwrap_or(1) as u32) {
                Ok(choice) => choices.push(choice),
                Err(e) => eprintln!("The pool {name} is used without a part: {e}"),
            }
        }
        Ok(Pool { choices, fallback: short(form["fallback"].as_str().unwrap_or("empty")).to_owned() })
    }

    fn choice(&self, files: &Files, form: &Value, weight: u32) -> Result<Choice, String> {
        let follows = form["projection"] == "terrain_matching";
        let mut layers = Vec::new();
        match short(form["element_type"].as_str().unwrap_or("")) {
            "empty_pool_element" => {}
            "feature_pool_element" => {
                // It stands on what it is joined to.
                let joint = Joint {
                    pos: [0; 3],
                    front: 0,
                    top: 3,
                    loose: true,
                    name: "bottom".into(),
                    target: "empty".into(),
                    pool: "empty".into(),
                    order: [0; 2],
                };
                let part = Some(Arc::new(Part::Grows(files.placed(&form["feature"])?)));
                return Ok(Choice { part, size: [1; 3], joints: vec![joint], follows, weight });
            }
            "list_pool_element" => {
                for one in form["elements"].as_array().into_iter().flatten() {
                    layers.push(self.layer(files, one)?);
                }
            }
            _ => layers.push(self.layer(files, form)?),
        }
        let (size, joints) = layers.first().map(|l| (l.plan.size, l.plan.joints.clone())).unwrap_or_default();
        let part = (!layers.is_empty()).then(|| Arc::new(Part::Layers(layers)));
        Ok(Choice { part, size, joints, follows, weight })
    }

    fn layer(&self, files: &Files, form: &Value) -> Result<Layer, String> {
        let name = short(form["location"].as_str().ok_or("a piece without a plan")?);
        let plan = Plan::load(files.rules, &self.facts, name)?;
        let changes = &form["processors"];
        let read;
        let changes = match changes.as_str() {
            Some(name) => {
                read = files.rules.read("worldgen/processor_list", name)?;
                &read["processors"]
            }
            None if changes.is_array() => changes,
            None => &changes["processors"],
        };
        let changes = changes.as_array().into_iter().flatten().map(|c| Change::read(&self.facts, c));
        let airless = short(form["element_type"].as_str().unwrap_or("")) == "legacy_single_pool_element";
        Ok(Layer { plan: Arc::new(plan), airless, changes: Arc::new(changes.collect::<Result<_, _>>()?) })
    }

    /// `None` where it cannot be.
    pub(super) fn join(
        &self,
        kind: &Kind,
        form: &Form,
        pos: [i32; 2],
        ground: &mut Ground,
        random: &mut Random,
    ) -> Option<Building> {
        let mut meant = HashMap::new();
        others(&form.others, random, &mut meant);
        let mean = |name: &str| meant.get(name).cloned().unwrap_or_else(|| name.to_owned());
        let pool = self.pool(&mean(&form.pool));
        let first = pick(random, &pool.choices, |c| c.weight)?;
        let turns = random.below(4) as u8;
        let own = joints(&first.joints, first.size, turns, random);
        let wide = turned_size(first.size, turns);
        let mut corner = [pos[0] * 16, 0, pos[1] * 16];
        let height = {
            let end = |key: &str| form.height[key]["absolute"].as_i64().map(|v| v as i32);
            let fixed = form.height["absolute"].as_i64().map(|v| v as i32);
            fixed.or_else(|| Some((end("min_inclusive")?, end("max_inclusive")?)).map(|(a, b)| a + upto(random, b - a)))?
        };
        if let Some(name) = &form.first {
            let joint = own.iter().find(|j| j.name == *name)?;
            corner = std::array::from_fn(|i| corner[i] - joint.pos[i]);
        }
        let center = [corner[0] + wide[0] / 2, corner[2] + wide[2] / 2];
        // Mostly the biome is another one, so that is looked at first.
        let guess = if form.on_ground { SEA } else { height };
        let fits = |y: i32, ground: &mut Ground| kind.biomes[usize::from(ground.biome([center[0], y, center[1]]))];
        if !fits(guess, ground) {
            return None;
        }
        // The lowest layer takes the place of the ground.
        corner[1] += height + if form.on_ground { ground.at(center) - 1 } else { 0 };
        if !fits(corner[1], ground) {
            return None;
        }
        let limit: Cuboid = [
            [center[0] - form.reach, (corner[1] - form.reach).max(self.heights[0] + form.edge), center[1] - form.reach],
            [center[0] + form.reach, (corner[1] + form.reach).min(self.heights[1] - 1 - form.edge), center[1] + form.reach],
        ];
        let part = Arc::clone(first.part.as_ref()?);
        let floor = (kind.bend != Bend::None).then_some(corner[1] + 1);
        let mut rooms = vec![Room { own: cuboid(corner, wide), within: None }];
        let mut pieces = vec![Piece { part, turns, size: first.size, corner, follows: first.follows, floor }];
        let mut open = vec![Open { piece: 0, depth: 0, joints: own, order: 0 }];
        while !open.is_empty() {
            // The first of those with the highest order.
            let most = open.iter().map(|o| o.order).max();
            let next = open.iter().position(|o| Some(o.order) == most).unwrap_or(0);
            let Open { piece: from, depth, joints: own, .. } = open.remove(next);
            for joint in own.iter().filter(|j| j.pool != "empty") {
                let (corner, follows) = (pieces[from].corner, pieces[from].follows);
                let at: [i32; 3] = std::array::from_fn(|i| corner[i] + joint.pos[i]);
                let to = beside(at, joint.front);
                let inside = holds(&pieces[from].bounds(), &[to; 2]);
                let within = if inside { Some(from) } else { rooms[from].within };
                let pool = self.pool(&mean(&joint.pool));
                let last = self.pool(&mean(&pool.fallback));
                let mut left: Vec<&Choice> = if depth < form.size { pool.choices.iter().collect() } else { Vec::new() };
                let mut spare: Vec<&Choice> = last.choices.iter().collect();
                'choices: loop {
                    if left.is_empty() {
                        left = std::mem::take(&mut spare);
                    }
                    let Some(choice) = pick(random, &left, |c| c.weight).copied() else { break };
                    left.retain(|c| !std::ptr::eq(*c, choice));
                    let Some(part) = &choice.part else { break };
                    for turns in shuffled(vec![0, 1, 2, 3], random) {
                        for own in joints(&choice.joints, choice.size, turns, random) {
                            let fits =
                                own.name == joint.target && joint.front == own.front ^ 1 && (joint.loose || joint.top == own.top);
                            if !fits {
                                continue;
                            }
                            // As if all was flat, and then where the land really is.
                            let flat: [i32; 3] = std::array::from_fn(|i| to[i] - own.pos[i]);
                            let mut corner = flat;
                            let mut floor = pieces[from].floor;
                            if follows || choice.follows {
                                let height = ground.at([at[0], at[2]]);
                                floor = floor.map(|_| height);
                                corner[1] =
                                    height - 1 + if choice.follows { 0 } else { joint.pos[1] + to[1] - at[1] - own.pos[1] };
                            }
                            let wide = turned_size(choice.size, turns);
                            let mut room = cuboid(if within.is_some() { flat } else { corner }, wide);
                            if form.roomy && wide[1] <= 16 {
                                room[1][1] = room[1][1].max(room[0][1] + self.tallest(choice, &mean));
                            }
                            let around = within.map_or(limit, |w| rooms[w].own);
                            let free = |r: &Room| r.within != within || !meets(&r.own, &room);
                            let free =
                                holds(&around, &room) && rooms.iter().enumerate().all(|(i, r)| Some(i) == within || free(r));
                            if !free {
                                continue;
                            }
                            if within.is_some() {
                                floor = None;
                            }
                            rooms.push(Room { own: room, within });
                            let own = joints(&choice.joints, choice.size, turns, random);
                            if depth < form.size {
                                open.push(Open { piece: pieces.len(), depth: depth + 1, joints: own, order: joint.order[1] });
                            }
                            let part = Arc::clone(part);
                            pieces.push(Piece { part, turns, size: choice.size, corner, follows: choice.follows, floor });
                            break 'choices;
                        }
                    }
                }
            }
        }
        Some(Building::of(pieces, kind.bend))
    }

    /// How high what comes into a piece can be.
    fn tallest(&self, choice: &Choice, mean: &impl Fn(&str) -> String) -> i32 {
        let inside = |j: &&Joint| {
            let to = beside(j.pos, j.front);
            j.pool != "empty" && (0..3).all(|i| (0..choice.size[i]).contains(&to[i]))
        };
        let high = |j: &Joint| {
            let pool = self.pool(&mean(&j.pool));
            let last = self.pool(&mean(&pool.fallback));
            pool.choices.iter().chain(&last.choices).map(|c| c.size[1]).max().unwrap_or(0)
        };
        choice.joints.iter().filter(inside).map(high).max().unwrap_or(0)
    }
}
