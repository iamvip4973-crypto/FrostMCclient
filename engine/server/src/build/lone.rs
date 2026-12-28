//! Buildings that are one plan, or a few that are not joined: ships, ruins under water, igloos, portals and treasure.
//! Which plans there are is said by Minecraft's files. How deep they lie and how decayed they are is our own.

use std::sync::{Arc, PoisonError};

use frost_net::Nbt;
use serde_json::{Value, json};

use super::join::Ground;
use super::plan::{Change, Plan, turned_size};
use super::{Bend, Builder, Building, Kind, Layer, Part, Piece};
use crate::facts::short;
use crate::grow::{SEA, chance, pick, upto};
use crate::land::random::Random;

pub enum Lone {
    Ship { beached: bool },
    Ruin { warm: bool, large: f32, cluster: f32 },
    Igloo,
    Portal(Vec<Portal>),
    Treasure,
    Mineshaft { mesa: bool },
    Pyramid,
    Temple,
    Hut,
}

pub struct Portal {
    place: String,
    /// How likely the air around it is dug out, and how much of it is mossy.
    air: f32,
    moss: f32,
    weight: u32,
}

impl Lone {
    /// `None` if it is of another kind.
    pub fn read(form: &Value) -> Option<Self> {
        let number = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
        Some(match short(form["type"].as_str()?) {
            "shipwreck" => Self::Ship { beached: form["is_beached"] == true },
            "ocean_ruin" => Self::Ruin {
                warm: form["biome_temp"] == "warm",
                large: number(&form["large_probability"]),
                cluster: number(&form["cluster_probability"]),
            },
            "igloo" => Self::Igloo,
            "buried_treasure" => Self::Treasure,
            "mineshaft" => Self::Mineshaft { mesa: form["mineshaft_type"] == "mesa" },
            "desert_pyramid" => Self::Pyramid,
            "jungle_temple" => Self::Temple,
            "swamp_hut" => Self::Hut,
            // shortcut: vines, leaves and what is different in cold places are left out until somebody misses them.
            "ruined_portal" => Self::Portal(
                form["setups"]
                    .as_array()?
                    .iter()
                    .map(|s| Portal {
                        place: s["placement"].as_str().unwrap_or("").to_owned(),
                        air: number(&s["air_pocket_probability"]),
                        moss: number(&s["mossiness"]),
                        weight: (number(&s["weight"]) * 100.0) as u32,
                    })
                    .collect(),
            ),
            _ => return None,
        })
    }
}

pub fn text(key: &str, value: &str) -> (String, Nbt) {
    (key.into(), Nbt::String(format!("minecraft:{value}")))
}

/// What a chest with something from a loot table is noted with.
pub fn loot(table: &str) -> Nbt {
    Nbt::Compound(vec![text("LootTable", &format!("chests/{table}"))])
}

impl Plan {
    /// One block.
    fn single(state: u16, nbt: Option<Nbt>) -> Self {
        Self { size: [1; 3], palettes: vec![vec![state]], blocks: vec![([0; 3], 0, nbt.map(Box::new))], ..Self::default() }
    }

    /// Puts another plan into this one.
    fn add(&mut self, other: Self, to: [i32; 3]) {
        if self.palettes.is_empty() {
            self.palettes.push(Vec::new());
        }
        let first = self.palettes[0].len() as u16;
        self.palettes[0].extend(&other.palettes[0]);
        self.size = std::array::from_fn(|i| self.size[i].max(other.size[i] + to[i]));
        let moved = |pos: [i32; 3]| std::array::from_fn(|i| pos[i] + to[i]);
        self.blocks.extend(other.blocks.into_iter().map(|(pos, number, nbt)| (moved(pos), number + first, nbt)));
        let lives = other.lives.into_iter().map(|(pos, live)| (std::array::from_fn(|i| pos[i] + f64::from(to[i])), live));
        self.lives.extend(lives);
    }
}

/// Height of the ground below a piece: the lowest, and the mean.
fn level(ground: &mut Ground, [x, _, z]: [i32; 3], [wide, _, long]: [i32; 3]) -> [i32; 2] {
    let (east, south) = (x + wide - 1, z + long - 1);
    let all = [[x, z], [east, z], [x + wide / 2, z + long / 2], [x, south], [east, south]].map(|p| ground.floor(p));
    [all.iter().copied().min().unwrap_or(0), all.iter().sum::<i32>() / 5]
}

impl Builder {
    fn plan(&self, name: &str) -> Result<Plan, String> {
        let rules = self.rules.lock().unwrap_or_else(PoisonError::into_inner);
        Plan::load(&rules, &self.facts, name)
    }

    /// A plan whose notes for Minecraft's code are followed: what is in chests, and who lives there.
    fn furnished(&self, name: &str, loot: &str) -> Result<Plan, String> {
        let table = &self.facts.table;
        let mut plan = self.plan(name)?;
        let note = |b: &([i32; 3], u16, Option<Box<Nbt>>)| Some((b.0, b.2.as_ref()?.get("metadata")?.str()?.to_owned()));
        let notes: Vec<_> = plan.blocks.iter().filter_map(note).collect();
        let chest = table.read_state("chest").ok_or("no chests")?;
        for (at, note) in notes {
            if note == "drowned" {
                let live = Nbt::Compound(vec![text("id", "drowned"), ("PersistenceRequired".into(), Nbt::Int(1))]);
                plan.lives.push(([f64::from(at[0]) + 0.5, f64::from(at[1]), f64::from(at[2]) + 0.5], live));
                continue;
            }
            let Some(kind) = note.strip_suffix("chest") else { continue };
            // On ships it is `supply_chest` and so on.
            let filled = Some(Box::new(self::loot(&format!("{loot}{}", kind.trim_end_matches('_')))));
            let below = [at[0], at[1] - 1, at[2]];
            let number = plan.palettes[0].len() as u16;
            let is_chest = |b: u16| table.block(plan.palettes[0][usize::from(b)]).name == "chest";
            if let Some(i) = plan.blocks.iter().position(|b| b.0 == below && is_chest(b.1)) {
                plan.blocks[i].2 = filled;
            } else if let Some(block) = plan.blocks.iter_mut().find(|b| b.0 == at) {
                (block.1, block.2) = (number, filled);
                plan.palettes.iter_mut().for_each(|p| p.push(chest));
            }
        }
        Ok(plan)
    }

    fn change(&self, form: &Value) -> Result<Change, String> {
        Change::read(&self.facts, form)
    }

    pub(super) fn alone(
        &self,
        kind: &Kind,
        lone: &Lone,
        pos: [i32; 2],
        ground: &mut Ground,
        random: &mut Random,
    ) -> Result<Option<Building>, String> {
        // Room on all sides, so that not everything begins in the corner of a chunk.
        let [x, z] = pos.map(|v| v * 16 + 8);
        if !kind.biomes[usize::from(ground.biome([x, SEA, z]))] {
            return Ok(None);
        }
        let turns = random.below(4) as u8;
        let piece = |layers: Vec<Layer>, turns: u8, corner: [i32; 3]| {
            let size = layers[0].plan.size;
            Piece { part: Arc::new(Part::Layers(layers)), turns, size, corner, follows: false, floor: None }
        };
        let layer =
            |plan: Plan, airless: bool, changes: Vec<Change>| Layer { plan: Arc::new(plan), airless, changes: Arc::new(changes) };
        let mut pieces = Vec::new();
        match lone {
            Lone::Ship { beached } => {
                let ways: &[&str] =
                    if *beached { &["rightsideup", "sideways"] } else { &["rightsideup", "sideways", "upsidedown"] };
                let way = random.below(ways.len() as u32 * 3 + 1) as usize;
                let part = ["full", "fronthalf", "backhalf"][way % 3];
                let mut name = ways.get(way / 3).map_or("with_mast".to_owned(), |w| format!("{w}_{part}"));
                if random.below(2) == 0 {
                    name += "_degraded";
                }
                let plan = self.furnished(&format!("shipwreck/{name}"), "shipwreck_")?;
                let mut corner = [x, 0, z];
                let [lowest, mean] = level(ground, corner, turned_size(plan.size, turns));
                corner[1] = if *beached { lowest - upto(random, 2) - 1 } else { mean - 1 };
                pieces.push(piece(vec![layer(plan, true, Vec::new())], turns, corner));
            }
            Lone::Ruin { warm, large, cluster } => {
                let large = chance(random, *large);
                let mut places = vec![([x, z], large)];
                if large && chance(random, *cluster) {
                    for _ in 0..4 + upto(random, 4) {
                        // Around the large one, which is 16 blocks wide.
                        let mut aside = [upto(random, 39) - 14, upto(random, 39) - 14];
                        let i = random.below(2) as usize;
                        aside[i] = if random.below(2) == 0 { -8 - upto(random, 6) } else { 17 + upto(random, 7) };
                        places.push(([x + aside[0], z + aside[1]], false));
                    }
                }
                for ([x, z], large) in places {
                    let loot = if large { "underwater_ruin_big" } else { "underwater_ruin_small" };
                    let big = if large { "big_" } else { "" };
                    // The numbers of the files.
                    let number = match (large, warm) {
                        (true, true) => 4 + random.below(4),
                        (true, false) => [1, 2, 3, 8][random.below(4) as usize],
                        _ => 1 + random.below(8),
                    };
                    let grades: &[(&str, f32)] =
                        if *warm { &[("warm", 0.9)] } else { &[("brick", 0.8), ("cracked", 0.6), ("mossy", 0.5)] };
                    let mut layers = Vec::new();
                    for (grade, stays) in grades {
                        let mut plan = self.furnished(&format!("underwater_ruin/{big}{grade}_{number}"), loot)?;
                        if !layers.is_empty() {
                            plan.lives.clear();
                            plan.blocks.retain(|b| b.2.is_none());
                        }
                        layers.push(layer(
                            plan,
                            true,
                            vec![self.change(&json!({"processor_type": "block_rot", "integrity": stays}))?],
                        ));
                    }
                    let turns = random.below(4) as u8;
                    let mut corner = [x, 0, z];
                    corner[1] = level(ground, corner, turned_size(layers[0].plan.size, turns))[1] - 1;
                    pieces.push(piece(layers, turns, corner));
                }
            }
            Lone::Igloo => {
                let mut all = Plan::default();
                let top = self.plan("igloo/top")?;
                let mut deep = 0;
                if random.below(2) == 0 {
                    // The ladders of the three plans stand above each other.
                    let steps = 4 + upto(random, 7);
                    deep = 6 + 3 * steps;
                    all.add(self.furnished("igloo/bottom", "igloo_chest")?, [0; 3]);
                    for i in 0..steps {
                        all.add(self.plan("igloo/middle")?, [2, 6 + 3 * i, 6]);
                    }
                }
                all.add(top, [0, deep, if deep > 0 { 2 } else { 0 }]);
                if deep == 0 {
                    self.close_trapdoor(&mut all);
                }
                let mut corner = [x, 0, z];
                corner[1] = level(ground, corner, turned_size(all.size, turns))[1] - 1 - deep;
                pieces.push(piece(vec![layer(all, false, Vec::new())], turns, corner));
            }
            Lone::Portal(setups) => {
                let Some(setup) = pick(random, setups, |s| s.weight) else { return Ok(None) };
                let name = if chance(random, 0.05) {
                    format!("giant_portal_{}", 1 + random.below(3))
                } else {
                    format!("portal_{}", 1 + random.below(10))
                };
                let plan = self.plan(&format!("ruined_portal/{name}"))?;
                let wide = turned_size(plan.size, turns);
                let mut corner = [x, 0, z];
                let [lowest, _] = level(ground, corner, wide);
                let under = lowest - wide[1];
                let between =
                    |low: i32, random: &mut Random| if under > low { low + upto(random, under - low) } else { lowest - 1 };
                corner[1] = match setup.place.as_str() {
                    "underground" => between(self.heights[0] + 16, random),
                    "in_mountain" => between(70, random),
                    "partly_buried" => lowest - 3 - upto(random, 4),
                    _ => lowest - 1,
                };
                let wet = lowest < SEA;
                let rule = |block: &str, part: f32, to: &str| {
                    let own = json!({"predicate_type": "random_block_match", "block": block, "probability": part});
                    json!({"input_predicate": own, "output_state": to})
                };
                let rules = [
                    rule("gold_block", 0.3, "air"),
                    rule("lava", if wet { 1.0 } else { 0.2 }, "magma_block"),
                    rule("netherrack", 0.07, "magma_block"),
                    rule("obsidian", 0.15, "crying_obsidian"),
                    rule("stone_bricks", setup.moss, "mossy_stone_bricks"),
                    rule("stone_bricks", 0.3, "cracked_stone_bricks"),
                ];
                let changes = vec![self.change(&json!({"processor_type": "rule", "rules": rules}))?];
                let airless = !chance(random, setup.air);
                pieces.extend(
                    self.scorched(corner, wide, ground, random)
                        .map(|(plan, at)| piece(vec![layer(plan, true, Vec::new())], 0, at)),
                );
                pieces.push(piece(vec![layer(plan, airless, changes)], turns, corner));
            }
            Lone::Mineshaft { mesa } => {
                let ground = ground.floor([x, z]);
                let low = self.heights[0] + 20;
                // In badlands they come out of the hills.
                let y = if *mesa { ground - upto(random, 25) } else { low + upto(random, ground.min(50) - 15 - low) };
                pieces = self.shafts(*mesa, [x, y, z], random)?;
            }
            Lone::Pyramid | Lone::Temple | Lone::Hut => {
                let (plan, floor, changes) = match lone {
                    Lone::Temple => self.temple()?,
                    Lone::Hut => {
                        let (plan, floor) = self.hut();
                        (plan, floor, Vec::new())
                    }
                    _ => {
                        let (plan, floor) = self.pyramid();
                        (plan, floor, Vec::new())
                    }
                };
                let mut corner = [x, 0, z];
                let [_, mean] = level(ground, corner, turned_size(plan.size, turns));
                // Huts stand in the water, but not under it.
                corner[1] = if matches!(lone, Lone::Hut) { mean.max(SEA) + 1 } else { mean - 1 } - floor;
                pieces.push(piece(vec![layer(plan, false, changes)], turns, corner));
            }
            Lone::Treasure => {
                let chest = self.facts.table.read_state("chest").ok_or("no chests")?;
                let plan = Plan::single(chest, Some(loot("buried_treasure")));
                let y = ground.floor([x, z]) - 2 - upto(random, 3);
                pieces.push(piece(vec![layer(plan, false, Vec::new())], turns, [x, y, z]));
            }
        }
        if pieces.is_empty() {
            return Ok(None);
        }
        Ok(Some(Building::of(pieces, Bend::None)))
    }

    /// The floor of an igloo without anything below it.
    fn close_trapdoor(&self, plan: &mut Plan) {
        let table = &self.facts.table;
        let snow = table.read_state("snow_block").unwrap_or(0);
        for state in plan.palettes.iter_mut().flatten().filter(|s| table.block(**s).name == "oak_trapdoor") {
            *state = snow;
        }
    }

    /// Netherrack in the ground around a portal, less of it further away. Nothing if the portal is deep below.
    fn scorched(&self, corner: [i32; 3], wide: [i32; 3], ground: &mut Ground, random: &mut Random) -> Option<(Plan, [i32; 3])> {
        const FAR: i32 = 6;
        let table = &self.facts.table;
        let size = [wide[0] + 2 * FAR, 2 * FAR + 1, wide[2] + 2 * FAR];
        let from = corner.map(|v| v - FAR);
        let aside = |v: i32, i: usize| (FAR - v).max(v - FAR - wide[i] + 1).max(0) as f32;
        let mut cells: Vec<[i32; 2]> = (0..size[2]).flat_map(|z| (0..size[0]).map(move |x| [x, z])).collect();
        cells.retain(|[x, z]| chance(random, 1.0 - aside(*x, 0).hypot(aside(*z, 2)) / FAR as f32));
        // Chunk after chunk, because going to another one takes long.
        cells.sort_by_key(|[x, z]| [(x + from[0]) >> 4, (z + from[2]) >> 4]);
        let palettes = vec![vec![table.read_state("netherrack")?, table.read_state("magma_block")?]];
        let mut blocks = Vec::new();
        for [x, z] in cells {
            let y = ground.floor([x + from[0], z + from[2]]) - 1 - from[1];
            if (0..size[1]).contains(&y) {
                blocks.push(([x, y, z], u16::from(chance(random, 0.07)), None));
            }
        }
        (!blocks.is_empty()).then(|| (Plan { size, palettes, blocks, ..Plan::default() }, from))
    }
}
