//! Trees. The files say which logs and leaves, how high and how wide. How a crown or a branch looks is our own.

use std::collections::{HashSet, VecDeque};

use frost_world::Fluid;
use serde_json::Value;

use super::Grower;
use super::area::Area;
use super::feature::put;
use super::read::{Files, Num, Set, Source, chance, kind, moved, number, upto};
use super::shapes::disc;
use crate::land::random::Random;
use crate::place::{NAMES, UP, beside};

pub enum Decor {
    /// Block, how many tries, how far, how high.
    Around(Source, i32, i32, i32),
    Cocoa(f32),
    LeafVines(f32),
    TrunkVines,
    /// Block, sides, chance, how far apart, and how much room.
    Leaves(Source, Vec<usize>, f32, i32, i32),
    Logs(Source, Vec<usize>, f32),
    Ground(Source),
    Nest(f32),
    Moss {
        ground: f32,
        leaves: f32,
        trunk: f32,
    },
    Heart(f32),
    Shelves(f32),
}

#[derive(Clone, Copy, PartialEq)]
enum Trunk {
    Straight,
    Fancy,
    Giant,
    GiantJungle,
    DarkOak,
    Forking,
    Bending,
    Branching,
    Cherry,
    Poplar,
}

#[derive(Clone, Copy, PartialEq)]
enum Crown {
    Blob,
    Spruce,
    Pine,
    Acacia,
    Bush,
    Fancy,
    Jungle,
    MegaPine,
    DarkOak,
    Spread,
    Cherry,
    Poplar,
}

struct Roots {
    root: Source,
    muddy: Source,
    muddy_in: Set,
    through: Set,
    above: Source,
    above_chance: f32,
    lift: Num,
}

pub struct Tree {
    trunk: Trunk,
    height: [i32; 3],
    /// How many branches and how long they are, for the kinds that have them.
    branches: Num,
    long: Num,
    crown: Crown,
    radius: Num,
    offset: Num,
    crown_height: Num,
    tries: i32,
    holes: f32,
    log: Source,
    leaf: Source,
    below: Source,
    decor: Vec<Decor>,
    roots: Option<Roots>,
}

pub struct Fallen {
    log: Source,
    long: Num,
    stump: Vec<Decor>,
    lying: Vec<Decor>,
}

/// What a trunk consists of, before it is put anywhere.
#[derive(Default)]
struct Plan {
    /// With the axis: 0 to 2.
    logs: Vec<([i32; 3], usize)>,
    /// Where leaves are around, how much wider than usual, and whether the trunk is two blocks thick.
    crowns: Vec<([i32; 3], i32, bool)>,
}

fn decor(f: &Files, form: &Value) -> Result<Option<Decor>, String> {
    let part = |key: &str| number(form, key) as f32;
    let int = |key: &str| form[key].as_i64().unwrap_or(1) as i32;
    let sides = || {
        let named = |d: &Value| NAMES.iter().position(|n| d == n);
        form["directions"].as_array().into_iter().flatten().filter_map(named).collect()
    };
    let source = |key: &str| f.source(&form[key]);
    Ok(Some(match kind(form) {
        "place_on_ground" => Decor::Around(source("block_state_provider")?, int("tries"), int("radius"), int("height")),
        "cocoa" => Decor::Cocoa(part("probability")),
        "leave_vine" => Decor::LeafVines(part("probability")),
        "trunk_vine" => Decor::TrunkVines,
        "attached_to_leaves" => {
            let (apart, room) = (int("exclusion_radius_xz"), int("required_empty_blocks"));
            Decor::Leaves(source("block_provider")?, sides(), part("probability"), apart, room)
        }
        "attached_to_logs" => Decor::Logs(source("block_provider")?, sides(), part("probability")),
        "alter_ground" => Decor::Ground(source("provider")?),
        "beehive" => Decor::Nest(part("probability")),
        "pale_moss" => Decor::Moss {
            ground: part("ground_probability"),
            leaves: part("leaves_probability"),
            trunk: part("trunk_probability"),
        },
        "creaking_heart" => Decor::Heart(part("probability")),
        "shelf_mushroom" => Decor::Shelves(part("probability")),
        other => {
            f.unknown.borrow_mut().insert(other.to_owned());
            return Ok(None);
        }
    }))
}

fn decors(f: &Files, form: &Value) -> Result<Vec<Decor>, String> {
    form.as_array().into_iter().flatten().filter_map(|d| decor(f, d).transpose()).collect()
}

impl Tree {
    pub fn read(f: &Files, form: &Value) -> Result<Self, String> {
        let (trunk, crown) = (&form["trunk_placer"], &form["foliage_placer"]);
        let num = |form: &Value, keys: &[&str], usual: f64| {
            let found = keys.iter().map(|k| &form[*k]).find(|v| !v.is_null());
            found.map_or(Ok(Num::Is(usual)), |v| f.num(v))
        };
        let roots = &form["root_placer"];
        let roots = if roots.is_null() {
            None
        } else {
            let (own, above) = (&roots["mangrove_root_placement"], &roots["above_root_placement"]);
            Some(Roots {
                root: f.source(&roots["root_provider"])?,
                muddy: f.source(&own["muddy_roots_provider"])?,
                muddy_in: f.set(&own["muddy_roots_in"]),
                through: f.set(&own["can_grow_through"]),
                above: f.source(&above["above_root_provider"])?,
                above_chance: number(above, "above_root_placement_chance") as f32,
                lift: f.num(&roots["trunk_offset_y"])?,
            })
        };
        Ok(Self {
            trunk: match kind(trunk).trim_end_matches("_trunk_placer") {
                "straight" => Trunk::Straight,
                "fancy" => Trunk::Fancy,
                "giant" => Trunk::Giant,
                "mega_jungle" => Trunk::GiantJungle,
                "dark_oak" => Trunk::DarkOak,
                "forking" => Trunk::Forking,
                "bending" => Trunk::Bending,
                "upwards_branching" => Trunk::Branching,
                "cherry" => Trunk::Cherry,
                "poplar" => Trunk::Poplar,
                other => return Err(format!("the unknown trunk {other}")),
            },
            height: ["base_height", "height_rand_a", "height_rand_b"].map(|k| number(trunk, k) as i32),
            branches: num(trunk, &["branch_count", "branch_amount", "extra_branch_steps", "bend_length"], 1.0)?,
            long: num(trunk, &["branch_horizontal_length", "extra_branch_length"], 1.0)?,
            crown: match kind(crown).trim_end_matches("_foliage_placer") {
                "blob" => Crown::Blob,
                "spruce" => Crown::Spruce,
                "pine" => Crown::Pine,
                "acacia" => Crown::Acacia,
                "bush" => Crown::Bush,
                "fancy" => Crown::Fancy,
                "jungle" => Crown::Jungle,
                "mega_pine" => Crown::MegaPine,
                "dark_oak" => Crown::DarkOak,
                "random_spread" => Crown::Spread,
                "cherry" => Crown::Cherry,
                "poplar" => Crown::Poplar,
                other => return Err(format!("the unknown crown {other}")),
            },
            radius: f.num(&crown["radius"])?,
            offset: f.num(&crown["offset"])?,
            crown_height: num(crown, &["height", "crown_height", "foliage_height", "trunk_height"], 0.0)?,
            tries: number(crown, "leaf_placement_attempts") as i32,
            holes: number(crown, "side_hole_chance") as f32,
            log: f.source(&form["trunk_provider"])?,
            leaf: f.source(&form["foliage_provider"])?,
            below: f.source(&form["below_trunk_provider"])?,
            decor: decors(f, &form["decorators"])?,
            roots,
        })
    }

    pub fn grow(&self, g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random) -> bool {
        let [base, a, b] = self.height;
        let height = base + upto(random, a) + upto(random, b);
        let lift = self.roots.as_ref().map_or(0, |r| r.lift.int(random));
        let foot = moved(pos, [0, lift, 0]);
        let mut plan = Plan::default();
        self.plan(&mut plan, foot, height, random);
        let thick = matches!(self.trunk, Trunk::Giant | Trunk::GiantJungle | Trunk::DarkOak);
        let is_free = |area: &Area, pos| area.at(pos).is_some_and(|s| g.is(&g.free, s) || g.is(&g.leaves, s));
        // Room for the trunk, and some around its upper part.
        let wide = 1 + i32::from(thick);
        for y in 0..=height {
            let more = i32::from(y > 1 && self.crown != Crown::Bush);
            for i in 0..(wide + 2 * more).pow(2) {
                let side = wide + 2 * more;
                if !is_free(area, moved(foot, [i % side - more, y, i / side - more])) {
                    return false;
                }
            }
        }
        let feet: Vec<[i32; 3]> = (0..wide * wide).map(|i| moved(pos, [i % wide, -1, i / wide])).collect();
        if let Some(roots) = &self.roots {
            if !roots.grow(g, area, pos, lift, random) {
                return false;
            }
        } else {
            // Thick trees do not stand on edges.
            if feet.iter().any(|p| is_free(area, *p)) {
                return false;
            }
            for at in &feet {
                if let Some(state) = self.below.get(g, area, *at, random) {
                    area.set(*at, state);
                }
            }
        }
        let mut logs = Vec::new();
        for (at, axis) in plan.logs {
            if is_free(area, at)
                && let Some(state) = self.log.get(g, area, at, random)
            {
                area.set(at, g.axes.get(&state).map_or(state, |a| a[axis]));
                logs.push(at);
            }
        }
        let own: HashSet<[i32; 3]> = logs.iter().copied().collect();
        let mut leaves = Vec::new();
        for crown in plan.crowns {
            for at in self.leaves(crown, height, random) {
                let there = area.at(at);
                if !own.contains(&at)
                    && there.is_some_and(|s| g.is(&g.free, s))
                    && let Some(state) = self.leaf.get(g, area, at, random)
                {
                    let wet = there.is_some_and(|s| g.facts.table.state(s).fluid == Fluid::Water);
                    area.set(at, if wet { g.facts.table.with(state, "waterlogged", "true") } else { state });
                    leaves.push(at);
                }
            }
        }
        hold(g, area, &logs, &mut leaves);
        for decor in &self.decor {
            decor.put(g, area, random, &logs, &leaves, &feet);
        }
        true
    }

    fn plan(&self, plan: &mut Plan, foot: [i32; 3], height: i32, random: &mut Random) {
        let up = |y: i32| moved(foot, [0, y, 0]);
        let trunk = |plan: &mut Plan, top: i32| (0..top).for_each(|y| plan.logs.push((up(y), 1)));
        let thick = |plan: &mut Plan, top: i32, by: [i32; 3]| {
            plan.logs.extend((0..top * 4).map(|i| (moved(moved(foot, by), [i & 1, i / 4, i >> 1 & 1]), 1)));
        };
        let side = 2 + random.below(4) as usize;
        let axis = |side: usize| if side < 4 { 2 } else { 0 };
        match self.trunk {
            Trunk::Straight => {
                trunk(plan, height);
                plan.crowns.push((up(height), 0, false));
            }
            Trunk::Fancy => {
                // The last few blocks are leaves only.
                let top = height + 1;
                trunk(plan, top - 3);
                plan.crowns.push((up(top - 3), 0, false));
                let middle = f64::from(top) / 2.0;
                for y in (top * 3 / 10).max(3)..top - 4 {
                    // Branches fill a ball around the upper part of the trunk.
                    let from = f64::from(y) - middle;
                    let most = (middle * middle - from * from).max(0.0).sqrt() * 0.5;
                    let (reach, angle) = (most * (0.4 + 0.7 * random.double()), random.double() * std::f64::consts::TAU);
                    let end = [(angle.cos() * reach).round() as i32, y, (angle.sin() * reach).round() as i32];
                    let start = y - (reach * 0.4).round() as i32;
                    if start < top / 5 {
                        continue;
                    }
                    line(plan, up(start), moved(foot, end));
                    plan.crowns.push((moved(foot, [end[0], y, end[2]]), 0, false));
                }
            }
            Trunk::Giant => {
                thick(plan, height, [0; 3]);
                plan.crowns.push((up(height), 0, true));
            }
            Trunk::GiantJungle => {
                thick(plan, height, [0; 3]);
                plan.crowns.push((up(height), 0, true));
                let mut y = height - 2 - upto(random, 3);
                while y > height / 2 {
                    let angle = random.double() * std::f64::consts::TAU;
                    let along = |i: f64| {
                        [(0.5 + angle.cos() * i).round() as i32, y - 3 + (i / 2.0) as i32, (0.5 + angle.sin() * i).round() as i32]
                    };
                    let axis = if angle.cos().abs() > angle.sin().abs() { 0 } else { 2 };
                    plan.logs.extend((0..5).map(|i| (moved(foot, along(f64::from(i))), axis)));
                    plan.crowns.push((moved(foot, along(4.0)), 0, false));
                    y -= 2 + upto(random, 3);
                }
            }
            Trunk::DarkOak => {
                // It leans to one side near the top.
                let lean = height - 1 - upto(random, 3);
                thick(plan, lean, [0; 3]);
                let by = beside([0, 0, 0], side);
                plan.logs.extend((lean * 4..height * 4).map(|i| (moved(moved(foot, by), [i & 1, i / 4, i >> 1 & 1]), 1)));
                plan.crowns.push((moved(up(height), by), 0, true));
                for i in 0..16 {
                    let (x, z) = (i % 4 - 1, i / 4 - 1);
                    if (x == -1 || x == 2 || z == -1 || z == 2) && random.below(3) == 0 {
                        let long = 2 + upto(random, 2);
                        plan.logs.extend((height - long - 1..height - 1).map(|y| (moved(foot, [x, y, z]), 1)));
                        plan.crowns.push((moved(foot, [x, height, z]), -1, false));
                    }
                }
            }
            Trunk::Forking => {
                let branch = |plan: &mut Plan, side: usize, from: i32, long: i32, wider: i32, random: &mut Random| {
                    let mut at = up(from);
                    let steps = 1 + upto(random, 2);
                    for i in from..height {
                        // The bend is right after the start, then it goes straight up.
                        if i - from < steps && (from > 0 || long == 0) {
                            at = beside(at, side);
                        }
                        plan.logs.push(([at[0], foot[1] + i, at[2]], 1));
                    }
                    plan.crowns.push(([at[0], foot[1] + height, at[2]], wider, false));
                };
                let bend = height - 2 - upto(random, 2);
                trunk(plan, bend);
                branch(plan, side, bend, 0, 0, random);
                if chance(random, 0.75) {
                    let other = if side == 2 + (side ^ 1) { side } else { side ^ 1 };
                    let from = bend - 1 - upto(random, 1);
                    let to = height - 1 - upto(random, 1);
                    let mut at = up(from.max(1));
                    for y in from.max(1)..to {
                        if y < from.max(1) + 2 {
                            at = beside(at, other);
                        }
                        plan.logs.push(([at[0], foot[1] + y, at[2]], 1));
                    }
                    plan.crowns.push(([at[0], foot[1] + to, at[2]], 0, false));
                }
            }
            Trunk::Bending => {
                trunk(plan, height);
                let mut at = up(height - 1);
                plan.crowns.push((beside(at, UP), 0, false));
                for _ in 0..=self.branches.int(random) {
                    at = beside(at, side);
                    plan.logs.push((at, axis(side)));
                    plan.crowns.push((beside(at, UP), 0, false));
                }
            }
            Trunk::Branching => {
                trunk(plan, height);
                plan.crowns.push((up(height), 0, false));
                for y in 1..height - 1 {
                    if chance(random, 0.5) {
                        let side = 2 + random.below(4) as usize;
                        let mut at = up(y);
                        for _ in 0..self.long.int(random) + self.branches.int(random) {
                            at = beside(beside(at, side), UP);
                            plan.logs.push((at, 1));
                            plan.crowns.push((beside(at, UP), 0, false));
                        }
                    }
                }
            }
            Trunk::Cherry => {
                let count = self.branches.int(random);
                // With one or two branches the trunk ends where they begin.
                trunk(plan, if count >= 3 { height } else { height - 2 });
                if count >= 3 {
                    plan.crowns.push((up(height), 0, false));
                }
                for (i, side) in [side, side ^ 1].into_iter().enumerate().take(if count == 1 { 1 } else { 2 }) {
                    let start = height - 3 - i as i32 + i32::from(count == 1);
                    let long = self.long.int(random).max(1);
                    let mut at = up(start);
                    for _ in 0..long {
                        at = beside(at, side);
                        plan.logs.push((at, axis(side)));
                    }
                    while at[1] < foot[1] + height - 1 - i as i32 {
                        at = beside(at, UP);
                        plan.logs.push((at, 1));
                    }
                    plan.crowns.push((beside(at, UP), 0, false));
                }
            }
            Trunk::Poplar => {
                trunk(plan, height);
                plan.crowns.push((up(height), 0, false));
                let count = self.branches.int(random);
                for i in 0..count as usize {
                    let side = 2 + (side + i) % 4;
                    let at = beside(up((height - 5 - i as i32 % 2).max(2)), side);
                    plan.logs.push((at, axis(side)));
                }
            }
        }
    }

    /// The places of leaves around the end of a trunk. `end` is the first block above it.
    fn leaves(&self, (end, wider, thick): ([i32; 3], i32, bool), height: i32, random: &mut Random) -> Vec<[i32; 3]> {
        let (radius, offset, tall) = (self.radius.int(random) + wider, self.offset.int(random), self.crown_height.int(random));
        let mut all = Vec::new();
        // One layer: radius, height, whether it is round or a square, and the chance of corners.
        let mut layer = |y: i32, radius: i32, corners: f32, random: &mut Random| {
            if radius < 0 {
                return;
            }
            let more = i32::from(thick);
            for x in -radius..=radius + more {
                for z in -radius..=radius + more {
                    let out = [x, z].map(|v| if v > 0 { v - more } else { v }.abs());
                    let corner = out == [radius; 2] && radius > 0;
                    let round = radius < 3 || out[0] * out[0] + out[1] * out[1] <= radius * radius + 1;
                    if round && !(corner && !chance(random, corners)) {
                        all.push(moved(end, [x, y, z]));
                    }
                }
            }
        };
        match self.crown {
            Crown::Blob => {
                for i in 0..=tall {
                    layer(offset - i, radius - 1 + i / 2, if i == 0 { 0.0 } else { 0.5 }, random);
                }
            }
            Crown::Fancy => {
                for i in 0..=tall {
                    let ends = i == 0 || i == tall;
                    layer(i - 1, radius - i32::from(ends), 0.0, random);
                }
            }
            Crown::Bush => {
                for i in 0..=tall {
                    layer(offset - i, radius - tall + i, 0.5, random);
                }
            }
            Crown::Spruce => {
                // Cones on top of each other, each a little wider.
                let (mut wide, mut most) = (upto(random, 1), 1);
                layer(offset.min(1), 0, 1.0, random);
                for y in (-(height - tall.max(1))..offset.min(1)).rev() {
                    layer(y, wide, 0.0, random);
                    wide += 1;
                    if wide > most {
                        wide = 1;
                        most = (most + 1).min(radius);
                    }
                }
            }
            Crown::Pine => {
                let radius = radius + 1 + upto(random, 1);
                for i in 0..=tall {
                    let wide = if i == tall { radius - 1 } else { i.min(radius) };
                    layer(offset - 1 - i, wide.max(0), 0.0, random);
                }
            }
            Crown::Acacia => {
                layer(offset, radius - 1 - wider, 1.0, random);
                layer(offset - 1, radius + 1 - wider, 0.0, random);
            }
            Crown::Jungle => {
                for i in 0..=tall {
                    layer(offset - i, if thick { radius + i + 1 } else { radius + i - 1 }, 0.0, random);
                }
            }
            Crown::MegaPine => {
                for i in 0..=tall {
                    // Steps make it look like many cones.
                    let wide = radius + (i as f32 / tall.max(1) as f32 * 3.5) as i32;
                    layer(offset + 1 - i, wide + i32::from(i > 0 && i % 2 == 0 && wide < 3), 0.0, random);
                }
            }
            Crown::DarkOak => {
                let wide = radius + if thick { 2 } else { 3 } + wider;
                layer(offset - 2, wide, 0.0, random);
                layer(offset - 1, wide + 1, 0.0, random);
                layer(offset, wide - i32::from(!thick), 0.0, random);
            }
            Crown::Spread => {
                for _ in 0..self.tries {
                    let mut out = || upto(random, radius - 1) - upto(random, radius - 1);
                    let (x, z) = (out(), out());
                    all.push(moved(end, [x, upto(random, tall) - upto(random, tall) - 1, z]));
                }
            }
            Crown::Cherry => {
                for (i, less) in [3, 2, 1, 0, 1].into_iter().enumerate().take(tall.max(1) as usize) {
                    layer(offset + 2 - i as i32, radius - less, 0.0, random);
                }
                // Some hang down from the rim.
                for [x, z] in disc(radius).into_iter().filter(|[x, z]| x * x + z * z > (radius - 2).pow(2)) {
                    if chance(random, 0.17) {
                        let long = 1 + i32::from(chance(random, 0.33));
                        (1..=long).for_each(|y| all.push(moved(end, [x, offset - tall + 3 - y, z])));
                    }
                }
            }
            Crown::Poplar => {
                // An egg, a little wider than high.
                let count = tall + 3;
                for i in 0..=count {
                    let part = f64::from(i + 1) / f64::from(count + 2);
                    let wide = (f64::from(radius) * 0.7 * (part * std::f64::consts::PI).sin()).round() as i32;
                    layer(offset + 1 - i, wide, 0.5, random);
                }
                all.retain(|_| !chance(random, self.holes));
            }
        }
        all
    }
}

/// Logs between two places, without the first.
fn line(plan: &mut Plan, from: [i32; 3], to: [i32; 3]) {
    let way: [i32; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let steps = way.iter().map(|v| v.abs()).max().unwrap_or(0);
    let axis = if way[1].abs() == steps {
        1
    } else if way[0].abs() == steps {
        0
    } else {
        2
    };
    for i in 1..=steps {
        let at = std::array::from_fn(|k| from[k] + (f64::from(way[k] * i) / f64::from(steps)).round() as i32);
        plan.logs.push((at, axis));
    }
}

/// Tells leaves how far they are from a log. Those that are too far fall off.
fn hold(g: &Grower, area: &mut Area, logs: &[[i32; 3]], leaves: &mut Vec<[i32; 3]>) {
    let mut left: HashSet<[i32; 3]> = leaves.iter().copied().collect();
    let mut next: VecDeque<([i32; 3], usize)> = logs.iter().map(|p| (*p, 0)).collect();
    while let Some((at, away)) = next.pop_front() {
        for at in (0..6).map(|side| beside(at, side)) {
            if away < 6 && left.remove(&at) {
                if let Some(state) = area.at(at).and_then(|s| g.distances.get(&s)) {
                    area.set(at, state[away + 1]);
                }
                next.push_back((at, away + 1));
            }
        }
    }
    for at in &left {
        area.set(*at, 0);
    }
    leaves.retain(|p| !left.contains(p));
}

impl Roots {
    /// Down and outwards on four sides. Without ground there is no tree.
    fn grow(&self, g: &Grower, area: &mut Area, pos: [i32; 3], lift: i32, random: &mut Random) -> bool {
        let passes = |area: &Area, at| area.at(at).is_some_and(|s| g.is(&g.free, s) || g.is(&self.through, s));
        let mut all = vec![moved(pos, [0, lift - 1, 0])];
        for side in 2..6 {
            let mut at = beside(moved(pos, [0, lift - 1, 0]), side);
            for i in 0.. {
                if !passes(area, at) {
                    break;
                }
                if i == 15 {
                    return false;
                }
                all.push(at);
                let out = beside(at, side);
                let away = (at[0] - pos[0]).abs().max((at[2] - pos[2]).abs());
                at = if away < 4 && chance(random, 0.35) && passes(area, out) { out } else { beside(at, 0) };
            }
        }
        for at in all {
            let there = area.at(at).unwrap_or(0);
            let source = if g.is(&self.muddy_in, there) { &self.muddy } else { &self.root };
            let Some(state) = source.get(g, area, at, random) else { continue };
            let wet = g.facts.table.state(there).fluid == Fluid::Water;
            area.set(at, if wet { g.facts.table.with(state, "waterlogged", "true") } else { state });
            if chance(random, self.above_chance)
                && area.at(beside(at, UP)) == Some(0)
                && let Some(state) = self.above.get(g, area, at, random)
            {
                area.set(beside(at, UP), state);
            }
        }
        true
    }
}

impl Fallen {
    pub fn read(f: &Files, form: &Value) -> Result<Self, String> {
        Ok(Self {
            log: f.source(&form["trunk_provider"])?,
            long: f.num(&form["log_length"])?,
            stump: decors(f, &form["stump_decorators"])?,
            lying: decors(f, &form["log_decorators"])?,
        })
    }

    pub fn grow(&self, g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random) -> bool {
        let is_free =
            |area: &Area, at| area.at(at).is_some_and(|s| g.is(&g.free, s) && g.facts.table.state(s).fluid == Fluid::None);
        let Some(log) = self.log.get(g, area, pos, random).filter(|_| is_free(area, pos)) else { return false };
        area.set(pos, log);
        self.stump.iter().for_each(|d| d.put(g, area, random, &[pos], &[], &[]));
        let side = 2 + random.below(4) as usize;
        let mut at = pos;
        (0..2 + upto(random, 1)).for_each(|_| at = beside(at, side));
        // The other end may lie a little higher or lower.
        while is_free(area, beside(at, 0)) && at[1] > pos[1] - 3 {
            at = beside(at, 0);
        }
        let mut places = Vec::new();
        for _ in 0..self.long.int(random) - 2 {
            places.push(at);
            at = beside(at, side);
        }
        let holes = places.iter().filter(|p| is_free(area, beside(**p, 0))).count();
        if holes > 2 || !places.iter().all(|p| is_free(area, *p)) {
            return true;
        }
        let axis = if side < 4 { 2 } else { 0 };
        for at in &places {
            area.set(*at, g.axes.get(&log).map_or(log, |a| a[axis]));
        }
        self.lying.iter().for_each(|d| d.put(g, area, random, &places, &[], &[]));
        true
    }
}

impl Decor {
    /// `feet` are the blocks below the trunk.
    fn put(&self, g: &Grower, area: &mut Area, random: &mut Random, logs: &[[i32; 3]], leaves: &[[i32; 3]], feet: &[[i32; 3]]) {
        let table = &g.facts.table;
        let state = |name: &str| table.read_state(name).unwrap_or(0);
        let is_air = |area: &Area, pos| area.at(pos) == Some(0);
        let on = |state: u16, side: usize| table.with(state, NAMES[side], "true");
        let foot = logs.iter().map(|p| p[1]).min().unwrap_or(0);
        let vine = |area: &mut Area, at: [i32; 3], side: usize, long: i32| {
            let state = on(state("vine"), side);
            for y in 0..long {
                let at = moved(at, [0, -y, 0]);
                if !is_air(area, at) {
                    break;
                }
                area.set(at, state);
            }
        };
        match self {
            Self::Around(source, tries, radius, height) => {
                let Some(middle) = logs.first() else { return };
                for _ in 0..*tries {
                    let mut out = |most: i32| upto(random, most) - upto(random, most);
                    let at = moved(*middle, [out(*radius), out(*height), out(*radius)]);
                    if is_air(area, at)
                        && area.at(beside(at, 0)).is_some_and(|s| table.is_full(s, UP) && !g.is(&g.leaves, s))
                        && let Some(state) = source.get(g, area, at, random)
                    {
                        put(g, area, at, state);
                    }
                }
            }
            Self::Cocoa(part) => {
                if !chance(random, *part) {
                    return;
                }
                for log in logs.iter().filter(|p| p[1] <= foot + 2) {
                    let side = 2 + random.below(4) as usize;
                    let at = beside(*log, side);
                    if chance(random, 0.25) && is_air(area, at) {
                        let age = random.below(3).to_string();
                        let cocoa = table.with(state("cocoa"), "facing", NAMES[side ^ 1]);
                        area.set(at, table.with(cocoa, "age", &age));
                    }
                }
            }
            Self::LeafVines(part) => {
                for at in leaves {
                    for side in 2..6 {
                        if chance(random, *part) {
                            vine(area, beside(*at, side), side ^ 1, 4 + upto(random, 1));
                        }
                    }
                }
            }
            Self::TrunkVines => {
                for at in logs {
                    for side in 2..6 {
                        if chance(random, 0.66) {
                            vine(area, beside(*at, side), side ^ 1, 1);
                        }
                    }
                }
            }
            Self::Leaves(source, sides, part, apart, room) => {
                let mut put: Vec<[i32; 3]> = Vec::new();
                for at in leaves {
                    let side = sides[random.below(sides.len().max(1) as u32) as usize];
                    let at = beside(*at, side);
                    let near = |p: &[i32; 3]| p[1] == at[1] && (p[0] - at[0]).abs() <= *apart && (p[2] - at[2]).abs() <= *apart;
                    let mut free = at;
                    let open = (0..*room).all(|_| {
                        let is = is_air(area, free);
                        free = beside(free, side);
                        is
                    });
                    if chance(random, *part)
                        && open
                        && !put.iter().any(near)
                        && let Some(state) = source.get(g, area, at, random)
                    {
                        area.set(at, state);
                        put.push(at);
                    }
                }
            }
            Self::Logs(source, sides, part) => {
                for log in logs {
                    let at = beside(*log, sides[random.below(sides.len().max(1) as u32) as usize]);
                    if chance(random, *part)
                        && is_air(area, at)
                        && let Some(state) = source.get(g, area, at, random)
                    {
                        area.set(at, state);
                    }
                }
            }
            Self::Ground(source) => {
                for foot in feet {
                    for _ in 0..2 {
                        let middle = moved(*foot, [upto(random, 6) - 3, 0, upto(random, 6) - 3]);
                        for [x, z] in disc(2) {
                            // The ground there may be a little higher or lower.
                            for y in (-3..=2).rev() {
                                let at = moved(middle, [x, y, z]);
                                if let Some(state) = source.get(g, area, at, random) {
                                    area.set(at, state);
                                    break;
                                }
                                if !is_air(area, at) {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Self::Nest(part) => {
                let Some(lowest) = leaves.iter().map(|p| p[1]).min().filter(|_| chance(random, *part)) else { return };
                let places = logs.iter().filter(|p| p[1] == lowest - 1).flat_map(|p| [3, 4, 5].map(|side| beside(*p, side)));
                let places: Vec<_> = places.filter(|p| is_air(area, *p) && is_air(area, beside(*p, 3))).collect();
                if !places.is_empty() {
                    let at = places[random.below(places.len() as u32) as usize];
                    area.set(at, table.with(state("bee_nest"), "facing", "south"));
                }
            }
            Self::Moss { ground, leaves: below_leaves, trunk } => {
                let (moss, end) = (state("pale_hanging_moss[tip=false]"), state("pale_hanging_moss[tip=true]"));
                for (from, part) in logs.iter().map(|p| (p, trunk)).chain(leaves.iter().map(|p| (p, below_leaves))) {
                    let mut at = beside(*from, 0);
                    if !chance(random, *part) {
                        continue;
                    }
                    while is_air(area, at) {
                        let last = !is_air(area, beside(at, 0)) || chance(random, 0.5);
                        area.set(at, if last { end } else { moss });
                        if last {
                            break;
                        }
                        at = beside(at, 0);
                    }
                }
                let Some(foot) = feet.first().filter(|_| chance(random, *ground)) else { return };
                let (block, carpet) = (state("pale_moss_block"), state("pale_moss_carpet"));
                for [x, z] in disc(3) {
                    let Some(y) = (-2..=2).rev().find(|y| area.at(moved(*foot, [x, *y, z])).is_some_and(|s| g.is(&g.dirt, s)))
                    else {
                        continue;
                    };
                    let at = moved(*foot, [x, y, z]);
                    if chance(random, 0.8) && is_air(area, beside(at, UP)) {
                        area.set(at, block);
                        if chance(random, 0.4) {
                            area.set(beside(at, UP), carpet);
                        }
                    }
                }
            }
            Self::Heart(part) => {
                let closed = |p: &&[i32; 3]| (0..6).all(|s| area.at(beside(**p, s)).is_some_and(|s| g.is(&g.logs, s)));
                if chance(random, *part)
                    && let Some(at) = logs.iter().find(closed).copied()
                {
                    let heart = table.with(state("creaking_heart"), "natural", "true");
                    area.set(at, table.with(heart, "creaking_heart_state", "dormant"));
                }
            }
            Self::Shelves(part) => {
                if !chance(random, *part) {
                    return;
                }
                for log in logs {
                    let side = 2 + random.below(4) as usize;
                    let at = beside(*log, side);
                    if chance(random, 0.25) && is_air(area, at) {
                        area.set(at, table.with(state("shelf_mushroom"), "facing", NAMES[side]));
                    }
                }
            }
        }
    }
}
