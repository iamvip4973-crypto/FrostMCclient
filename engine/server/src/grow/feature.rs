//! The things that grow, except for trees and the larger shapes.

use std::sync::Arc;

use frost_world::Fluid;
use serde_json::Value;

use super::Grower;
use super::area::Area;
use super::read::{Files, Num, Set, Source, Test, Way, chance, kind, moved, number, pick, upto};
use super::shapes;
use super::tree::{Fallen, Tree};
use crate::land::random::Random;
use crate::place::{NAMES, UP, beside};

pub struct Placed {
    pub ways: Vec<Way>,
    pub feature: Feature,
}

type Things = Vec<Arc<Placed>>;

pub struct Patch {
    pub radius: Num,
    pub depth: Num,
    pub ground: Source,
    pub replaces: Set,
    pub below: bool,
    pub range: i32,
    pub deeper: f32,
    pub edge: f32,
    pub plants: f32,
    pub plant: Arc<Placed>,
    pub wet: bool,
}

pub enum Feature {
    Nothing,
    /// A room with a cage of monsters.
    Dungeon,
    /// What Frost does not know. Nothing that comes after it in a row grows then.
    Unknown,
    Sculk {
        count: i32,
    },
    Ore {
        size: i32,
        hidden: f32,
        targets: Vec<(Test, u16)>,
    },
    Disk {
        radius: Num,
        half: i32,
        source: Source,
        target: Test,
    },
    Block {
        source: Source,
    },
    Column {
        layers: Vec<(Num, Source)>,
        side: usize,
        allowed: Test,
        tip_first: bool,
    },
    /// Each with its chance, else the last.
    First(Vec<(f32, Arc<Placed>)>, Arc<Placed>),
    Among(Vec<(Arc<Placed>, u32)>),
    /// Until one does not grow.
    Sequence(Things),
    Together(Things),
    Tree(Box<Tree>),
    Fallen(Box<Fallen>),
    Mushroom {
        red: bool,
        radius: i32,
        cap: Source,
        stem: Source,
        on: Test,
    },
    Spring {
        state: u16,
        valid: Set,
        rocks: usize,
        holes: usize,
        below: bool,
    },
    Lake {
        fluid: Source,
        barrier: Source,
        fits: Test,
        walls: Test,
    },
    Bamboo {
        podzol: f32,
    },
    Vines,
    Lichen {
        block: u16,
        on: Set,
        range: i32,
        walls: bool,
        ceiling: bool,
        ground: bool,
    },
    Frost,
    Patch(Box<Patch>),
    Blob {
        on: Test,
        state: Source,
    },
    IceSpike {
        on: Test,
        replaces: Test,
        state: u16,
    },
    Coral {
        claw: bool,
        block: Arc<Placed>,
    },
    Magma {
        range: i32,
        radius: i32,
        chance: f32,
    },
    Stone {
        base: u16,
        point: u16,
        replaces: Set,
    },
    Stones {
        base: u16,
        point: u16,
        replaces: Set,
        radius: Num,
        height: Num,
        density: Num,
        thick: Num,
        wet: Num,
        range: i32,
    },
    Geode(Box<shapes::Geode>),
    Roots {
        tree: Arc<Placed>,
        space: i32,
        most: i32,
        root: Source,
        replaces: Set,
        hanging: Source,
    },
}

impl Feature {
    pub fn read(f: &Files, form: &Value) -> Result<Self, String> {
        let int = |key: &str, other: i64| form[key].as_i64().unwrap_or(other) as i32;
        let part = |key: &str| number(form, key) as f32;
        let test = |key: &str| f.test(&form[key]);
        let yes = |key: &str| form[key] == true;
        let speleothem = |key: &str| f.state(&form[key]);
        Ok(match kind(form) {
            "no_op" => Self::Nothing,
            "sculk_patch" => Self::Sculk { count: int("charge_count", 1) * int("amount_per_charge", 1) / 4 },
            "ore" => {
                let target = |t: &Value| Ok((f.test(&t["target"])?, f.state(&t["state"])?));
                let targets = form["targets"].as_array().into_iter().flatten().map(target).collect::<Result<_, String>>()?;
                Self::Ore { size: int("size", 1), hidden: part("discard_chance_on_air_exposure"), targets }
            }
            "disk" => Self::Disk {
                radius: f.num(&form["radius"])?,
                half: int("half_height", 1),
                source: f.source(&form["state_provider"])?,
                target: test("target")?,
            },
            "simple_block" => Self::Block { source: f.source(&form["to_place"])? },
            "block_column" => {
                let layer = |l: &Value| Ok((f.num(&l["height"])?, f.source(&l["provider"])?));
                Self::Column {
                    layers: form["layers"].as_array().into_iter().flatten().map(layer).collect::<Result<_, String>>()?,
                    side: NAMES.iter().position(|n| form["direction"] == *n).unwrap_or(UP),
                    allowed: test("allowed_placement")?,
                    tip_first: yes("prioritize_tip"),
                }
            }
            "random_selector" => {
                let one = |v: &Value| Ok((number(v, "chance") as f32, f.placed(&v["feature"])?));
                let all = form["features"].as_array().into_iter().flatten().map(one).collect::<Result<_, String>>()?;
                Self::First(all, f.placed(&form["default"])?)
            }
            "simple_random_selector" => Self::Among(f.many(&form["features"])?.into_iter().map(|t| (t, 1)).collect()),
            "weighted_random_selector" => {
                let one = |v: &Value| Ok((f.placed(&v["data"])?, v["weight"].as_u64().unwrap_or(1) as u32));
                Self::Among(form["features"].as_array().into_iter().flatten().map(one).collect::<Result<_, String>>()?)
            }
            "random_boolean_selector" => {
                Self::Among(vec![(f.placed(&form["feature_true"])?, 1), (f.placed(&form["feature_false"])?, 1)])
            }
            "sequence" => Self::Sequence(f.many(&form["features"])?),
            "overlay" => Self::Together(f.many(&form["features"])?),
            "tree" => Self::Tree(Box::new(Tree::read(f, form)?)),
            "fallen_tree" => Self::Fallen(Box::new(Fallen::read(f, form)?)),
            name @ ("huge_red_mushroom" | "huge_brown_mushroom") => Self::Mushroom {
                red: name == "huge_red_mushroom",
                radius: int("foliage_radius", 2),
                cap: f.source(&form["cap_provider"])?,
                stem: f.source(&form["stem_provider"])?,
                on: test("can_place_on")?,
            },
            "spring_feature" => {
                let name = form["state"]["id"].as_str().or(form["state"].as_str()).unwrap_or("water");
                Self::Spring {
                    state: f.state(&Value::String(name.replace("flowing_", "")))?,
                    valid: f.set(&form["valid_blocks"]),
                    rocks: int("rock_count", 4) as usize,
                    holes: int("hole_count", 1) as usize,
                    below: form["requires_block_below"] != false,
                }
            }
            "lake" => Self::Lake {
                fluid: f.source(&form["fluid"])?,
                barrier: f.source(&form["barrier"])?,
                fits: test("can_replace_with_air_or_fluid")?,
                walls: test("can_replace_with_barrier")?,
            },
            "bamboo" => Self::Bamboo { podzol: part("probability") },
            "vines" => Self::Vines,
            "multiface_growth" => Self::Lichen {
                block: f.state(&form["block"])?,
                on: f.set(&form["can_be_placed_on"]),
                range: int("search_range", 10),
                walls: yes("can_place_on_wall"),
                ceiling: yes("can_place_on_ceiling"),
                ground: yes("can_place_on_floor"),
            },
            "freeze_top_layer" => Self::Frost,
            name @ ("vegetation_patch" | "waterlogged_vegetation_patch") => Self::Patch(Box::new(Patch {
                radius: f.num(&form["xz_radius"])?,
                depth: f.num(&form["depth"])?,
                ground: f.source(&form["ground_state"])?,
                replaces: f.set(&form["replaceable"]),
                below: form["surface"] != "ceiling",
                range: int("vertical_range", 5),
                deeper: part("extra_bottom_block_chance"),
                edge: part("extra_edge_column_chance"),
                plants: part("vegetation_chance"),
                plant: f.placed(&form["vegetation_feature"])?,
                wet: name.starts_with("water"),
            })),
            "block_blob" => Self::Blob { on: test("can_place_on")?, state: f.source(&form["state"])? },
            "spike" => {
                Self::IceSpike { on: test("can_place_on")?, replaces: test("can_replace")?, state: f.state(&form["state"])? }
            }
            name @ ("coral_tree" | "coral_claw") => {
                Self::Coral { claw: name.ends_with("claw"), block: f.placed(&form["feature"])? }
            }
            "underwater_magma" => Self::Magma {
                range: int("floor_search_range", 5),
                radius: int("placement_radius_around_floor", 1),
                chance: part("placement_probability_per_valid_position"),
            },
            "speleothem" => Self::Stone {
                base: speleothem("base_block")?,
                point: speleothem("pointed_block")?,
                replaces: f.set(&form["replaceable_blocks"]),
            },
            "speleothem_cluster" => Self::Stones {
                base: speleothem("base_block")?,
                point: speleothem("pointed_block")?,
                replaces: f.set(&form["replaceable_blocks"]),
                radius: f.num(&form["radius"])?,
                height: f.num(&form["height"])?,
                density: f.num(&form["density"])?,
                thick: f.num(&form["speleothem_block_layer_thickness"])?,
                wet: f.num(&form["wetness"])?,
                range: int("floor_to_ceiling_search_range", 12),
            },
            "monster_room" => Self::Dungeon,
            "geode" => Self::Geode(Box::new(shapes::Geode::read(f, form)?)),
            "root_system" => Self::Roots {
                tree: f.placed(&form["feature"])?,
                space: int("required_vertical_space_for_tree", 3),
                most: int("root_column_max_height", 100),
                root: f.source(&form["root_state_provider"])?,
                replaces: f.set(&form["root_replaceable"]),
                hanging: f.source(&form["hanging_root_state_provider"])?,
            },
            other => {
                f.unknown.borrow_mut().insert(other.to_owned());
                Self::Unknown
            }
        })
    }

    /// Whether it did grow.
    pub fn grow(&self, g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random) -> bool {
        let table = &g.facts.table;
        let is_air = |area: &Area, pos| area.at(pos) == Some(0);
        match self {
            Self::Nothing => true,
            Self::Unknown => false,
            Self::Dungeon => shapes::dungeon(g, area, pos, random),
            Self::Sculk { count } => shapes::sculk(g, area, pos, random, *count),
            Self::Ore { size, hidden, targets } => ore(g, area, pos, random, *size, *hidden, targets),
            Self::Disk { radius, half, source, target } => {
                let radius = radius.int(random);
                let mut any = false;
                for [x, z] in shapes::disc(radius) {
                    for y in (-half..=*half).rev() {
                        let at = moved(pos, [x, y, z]);
                        if target.holds(g, area, at)
                            && let Some(state) = source.get(g, area, at, random)
                        {
                            any |= area.set(at, state);
                        }
                    }
                }
                any
            }
            Self::Block { source } => {
                let Some(state) = source.get(g, area, pos, random) else { return false };
                put(g, area, pos, state)
            }
            Self::Column { layers, side, allowed, tip_first } => {
                let mut long: Vec<i32> = layers.iter().map(|l| l.0.int(random)).collect();
                let whole: i32 = long.iter().sum();
                let mut at = pos;
                let mut room = 0;
                while room < whole && allowed.holds(g, area, at) {
                    (room, at) = (room + 1, beside(at, *side));
                }
                let mut less = whole - room;
                for i in 0..long.len() {
                    // What is most important is made shorter last.
                    let i = if *tip_first { i } else { long.len() - 1 - i };
                    let cut = less.min(long[i]);
                    (long[i], less) = (long[i] - cut, less - cut);
                }
                let mut at = pos;
                for ((_, source), long) in layers.iter().zip(long) {
                    for _ in 0..long {
                        if let Some(state) = source.get(g, area, at, random) {
                            area.set(at, state);
                        }
                        at = beside(at, *side);
                    }
                }
                room > 0
            }
            Self::First(all, last) => {
                let one = all.iter().find(|t| chance(random, t.0)).map_or(last, |t| &t.1);
                one.grow(g, area, pos, random)
            }
            Self::Among(all) => pick(random, all, |t| t.1).is_some_and(|t| t.0.grow(g, area, pos, random)),
            Self::Sequence(all) => all.iter().all(|t| t.grow(g, area, pos, random)),
            Self::Together(all) => all.iter().fold(false, |any, t| t.grow(g, area, pos, random) | any),
            Self::Tree(tree) => tree.grow(g, area, pos, random),
            Self::Fallen(tree) => tree.grow(g, area, pos, random),
            Self::Mushroom { red, radius, cap, stem, on } => {
                shapes::mushroom(g, area, pos, random, (*red, *radius), [cap, stem], on)
            }
            Self::Spring { state, valid, rocks, holes, below } => {
                let rock = |pos| area.at(pos).is_some_and(|s| g.is(valid, s));
                if !rock(beside(pos, UP)) || (*below && !rock(beside(pos, 0))) || !(rock(pos) || is_air(area, pos)) {
                    return false;
                }
                let sides = [0, 2, 3, 4, 5].map(|side| beside(pos, side));
                let found = |test: &dyn Fn([i32; 3]) -> bool| sides.iter().filter(|p| test(**p)).count();
                found(&rock) == *rocks && found(&|p| is_air(area, p)) == *holes && area.set(pos, *state)
            }
            Self::Lake { fluid, barrier, fits, walls } => shapes::lake(g, area, pos, random, [fluid, barrier], [fits, walls]),
            Self::Bamboo { podzol } => shapes::bamboo(g, area, pos, random, *podzol),
            Self::Vines => {
                if !is_air(area, pos) {
                    return false;
                }
                let vine = table.read_state("vine").unwrap_or(0);
                let holds = |side: usize| area.at(beside(pos, side)).is_some_and(|s| table.is_full(s, side ^ 1));
                let Some(side) = (1..6).find(|side| holds(*side)) else { return false };
                area.set(pos, table.with(vine, NAMES[side], "true"))
            }
            Self::Lichen { block, on, range, walls, ceiling, ground } => {
                let open = |area: &Area, at| area.at(at).is_some_and(|s| s == 0 || s == g.water);
                if !open(area, pos) {
                    return false;
                }
                let mut sides: Vec<usize> = (0..6).filter(|s| [*ground, *ceiling, *walls][(*s).min(2)]).collect();
                (1..sides.len()).rev().for_each(|i| sides.swap(i, random.below(i as u32 + 1) as usize));
                for side in sides {
                    let mut at = pos;
                    for _ in 0..*range {
                        let next = beside(at, side);
                        if area.at(next).is_some_and(|s| g.is(on, s)) {
                            let state = table.with(*block, NAMES[side], "true");
                            let wet = area.at(at) == Some(g.water);
                            return area.set(at, table.with(state, "waterlogged", if wet { "true" } else { "false" }));
                        }
                        if !open(area, next) {
                            break;
                        }
                        at = next;
                    }
                }
                false
            }
            Self::Frost => shapes::freeze(g, area, pos),
            Self::Patch(patch) => shapes::patch(g, area, pos, random, patch),
            Self::Blob { on, state } => shapes::blob(g, area, pos, random, on, state),
            Self::IceSpike { on, replaces, state } => shapes::ice_spike(g, area, pos, random, [on, replaces], *state),
            Self::Coral { claw, block } => shapes::coral(g, area, pos, random, *claw, block),
            Self::Magma { range, radius, chance: part } => {
                let water = |area: &Area, pos| area.at(pos).is_some_and(|s| table.state(s).fluid == Fluid::Water);
                let mut floor = pos;
                if !water(area, pos) {
                    return false;
                }
                for _ in 0..*range {
                    floor = beside(floor, 0);
                    if !water(area, floor) {
                        break;
                    }
                }
                let magma = table.read_state("magma_block").unwrap_or(0);
                let mut any = false;
                for i in 0..(2 * radius + 1).pow(3) {
                    let wide = 2 * radius + 1;
                    let at = moved(floor, [i % wide - radius, i / wide % wide - radius, i / wide / wide - radius]);
                    let solid = |area: &Area, at| area.at(at).is_some_and(|s| table.is_full(s, 0) && table.is_full(s, 2));
                    let closed = solid(area, at) && [0, 2, 3, 4, 5].iter().all(|s| solid(area, beside(at, *s)));
                    if closed && water(area, beside(at, UP)) && chance(random, *part) {
                        any |= area.set(at, magma);
                    }
                }
                any
            }
            Self::Stone { base, point, replaces } => {
                let long = 1 + i32::from(chance(random, 0.2));
                let holds = |side: usize| area.at(beside(pos, side)).is_some_and(|s| s == *base || g.is(replaces, s));
                let (ground, roof) = (holds(0), holds(UP));
                let side = if ground && (!roof || chance(random, 0.5)) { UP } else { 0 };
                (ground || roof) && shapes::point(g, area, pos, side, long, *point) && area.set(beside(pos, side ^ 1), *base)
            }
            Self::Stones { base, point, replaces, radius, height, density, thick, wet, range } => {
                let nums = [height, thick];
                let part = [density.float(random) as f32, wet.float(random) as f32];
                let wide = [radius.int(random), radius.int(random)];
                shapes::stones(g, area, pos, random, [*base, *point], replaces, nums, part, wide, *range)
            }
            Self::Geode(geode) => geode.grow(g, area, pos, random),
            Self::Roots { tree, space, most, root, replaces, hanging } => {
                // Up to the first free place under the sky or in a cave above.
                let mut top = pos;
                let mut left = *most;
                while !(0..*space).all(|i| is_air(area, moved(top, [0, i, 0]))) || is_air(area, beside(top, 0)) {
                    (top, left) = (beside(top, UP), left - 1);
                    if left == 0 {
                        return false;
                    }
                }
                if !tree.grow(g, area, top, random) {
                    return false;
                }
                for y in pos[1]..top[1] {
                    for _ in 0..8 {
                        let at = [pos[0] + upto(random, 4) - 2, y, pos[2] + upto(random, 4) - 2];
                        let middle = [pos[0], y, pos[2]];
                        for at in [middle, at] {
                            if area.at(at).is_some_and(|s| g.is(replaces, s))
                                && let Some(state) = root.get(g, area, at, random)
                            {
                                area.set(at, state);
                            }
                        }
                    }
                }
                for _ in 0..20 {
                    let at = moved(pos, [upto(random, 6) - 3, upto(random, 2) - 1, upto(random, 6) - 3]);
                    if is_air(area, at)
                        && let Some(state) = hanging.get(g, area, at, random)
                        && g.stands(area, at, state)
                    {
                        area.set(at, state);
                    }
                }
                true
            }
        }
    }
}

/// One block, with the upper half of a tall plant.
pub fn put(g: &Grower, area: &mut Area, pos: [i32; 3], state: u16) -> bool {
    let table = &g.facts.table;
    let old = area.at(pos);
    if !g.stands_alone(area, pos, state) {
        return false;
    }
    let wet = |state: u16, old: Option<u16>| {
        let water = old.is_some_and(|s| table.state(s).fluid == Fluid::Water);
        table.with(state, "waterlogged", if water { "true" } else { "false" })
    };
    if table.property(state, "half") == Some("lower") {
        let up = beside(pos, UP);
        let above = area.at(up);
        if !(above == Some(0) || above == old && above == Some(g.water)) {
            return false;
        }
        area.set(up, wet(table.with(state, "half", "upper"), above));
    }
    area.set(pos, wet(state, old))
}

impl Grower {
    /// As [`Grower::stands`], but the other half of a plant does not have to be there yet.
    pub fn stands_alone(&self, area: &Area, pos: [i32; 3], state: u16) -> bool {
        let up = beside(pos, UP);
        let upper = self.facts.table.with(state, "half", "upper");
        let at = |p: [i32; 3]| if p == up && upper != state { Some(upper) } else { area.at(p) };
        self.nature.stands(&self.facts, &at, pos, state)
    }
}

/// A bent row of balls between two points.
fn ore(g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random, size: i32, hidden: f32, targets: &[(Test, u16)]) -> bool {
    let angle = random.double() * std::f64::consts::PI;
    let half = f64::from(size) / 8.0;
    let middle = pos.map(f64::from);
    let mut heights = || middle[1] + f64::from(upto(random, 2) - 1);
    let (low, high) = (heights(), heights());
    let mut any = false;
    for i in 0..size {
        let along = f64::from(i) / f64::from(size);
        let bend = (along * std::f64::consts::PI).sin();
        let radius = ((bend + 1.0) * random.double() * f64::from(size) / 16.0 + 1.0) / 2.0;
        let side = half * (1.0 - 2.0 * along);
        let at = [middle[0] + angle.sin() * side, low + (high - low) * along, middle[2] + angle.cos() * side];
        let ends = at.map(|v| ((v - radius).floor() as i32, (v + radius).floor() as i32));
        for x in ends[0].0..=ends[0].1 {
            for y in ends[1].0..=ends[1].1 {
                for z in ends[2].0..=ends[2].1 {
                    let place = [x, y, z];
                    let away: f64 = (0..3).map(|k| (f64::from(place[k]) + 0.5 - at[k]).powi(2)).sum();
                    if away >= radius * radius {
                        continue;
                    }
                    let Some((_, state)) = targets.iter().find(|t| t.0.holds(g, area, place)) else { continue };
                    let bare = |area: &Area| (0..6).any(|s| area.at(beside(place, s)) == Some(0));
                    if hidden > 0.0 && chance(random, hidden) && bare(area) {
                        continue;
                    }
                    any |= area.set(place, *state);
                }
            }
        }
    }
    any
}
