//! Larger things that are neither trees nor single plants.

use std::collections::HashSet;
use std::sync::Arc;

use frost_world::Fluid;
use serde_json::Value;

use super::Grower;
use super::area::Area;
use super::feature::{Patch, Placed, put};
use super::read::{Files, Num, Set, Source, Test, Top, chance, moved, number, upto};
use crate::land::random::Random;
use crate::place::{NAMES, UP, beside};

pub fn disc(radius: i32) -> Vec<[i32; 2]> {
    let all = (-radius..=radius).flat_map(|x| (-radius..=radius).map(move |z| [x, z]));
    all.filter(|[x, z]| x * x + z * z <= radius * radius).collect()
}

fn distance(a: [i32; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (f64::from(a[i]) - b[i]).powi(2)).sum::<f64>().sqrt()
}

fn cube(low: [i32; 3], high: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (low[1]..=high[1]).flat_map(move |y| (low[2]..=high[2]).flat_map(move |z| (low[0]..=high[0]).map(move |x| [x, y, z])))
}

pub fn mushroom(
    g: &Grower,
    area: &mut Area,
    pos: [i32; 3],
    random: &mut Random,
    (red, radius): (bool, i32),
    [cap, stem]: [&Source; 2],
    on: &Test,
) -> bool {
    let table = &g.facts.table;
    let height = (4 + upto(random, 2)) * if random.below(12) == 0 { 2 } else { 1 };
    let is_free = |area: &Area, p| area.at(p).is_some_and(|s| s == 0 || g.is(&g.leaves, s) || g.is(&g.free, s));
    let mut tops: Vec<[i32; 3]> = Vec::new();
    if red {
        tops.extend(disc(1).into_iter().chain([[1, 1], [1, -1], [-1, 1], [-1, -1]]).map(|[x, z]| [x, height, z]));
        for y in height - 3..height {
            let rim = |v: i32| v.abs() == 2;
            tops.extend((0..25).map(|i| [i % 5 - 2, y, i / 5 - 2]).filter(|p| rim(p[0]) != rim(p[2])));
        }
    } else {
        let wide = 2 * radius + 1;
        let all = (0..wide * wide).map(|i| [i % wide - radius, height, i / wide - radius]);
        tops.extend(all.filter(|p| !(p[0].abs() == radius && p[2].abs() == radius)));
    }
    if !on.holds(g, area, beside(pos, 0))
        || !(0..=height).all(|y| is_free(area, moved(pos, [0, y, 0])))
        || !tops.iter().all(|p| is_free(area, moved(pos, *p)))
    {
        return false;
    }
    let all: HashSet<[i32; 3]> = tops.iter().copied().collect();
    for by in &tops {
        let Some(mut state) = cap.get(g, area, moved(pos, *by), random) else { return false };
        for (side, name) in NAMES.iter().enumerate() {
            // Skin outside, flesh on the sides that nobody sees from outside.
            let next = beside(*by, side);
            let inner = side == 0 || all.contains(&next) || (next[1] < height && next[0].abs() < 2 && next[2].abs() < 2 && red);
            state = table.with(state, name, if inner { "false" } else { "true" });
        }
        area.set(moved(pos, *by), state);
    }
    for y in 0..height {
        let at = moved(pos, [0, y, 0]);
        if let Some(state) = stem.get(g, area, at, random) {
            area.set(at, state);
        }
    }
    true
}

pub fn lake(
    g: &Grower,
    area: &mut Area,
    pos: [i32; 3],
    random: &mut Random,
    [fluid, barrier]: [&Source; 2],
    [fits, walls]: [&Test; 2],
) -> bool {
    let middle = moved(pos, [0, -4, 0]);
    let mut inside = HashSet::new();
    for _ in 0..4 + random.below(4) {
        let mut near = |most: f64| (random.double() - 0.5) * most;
        let center = [near(6.0), near(2.5), near(6.0)];
        let size = [2.5 + near(3.0), 1.8 + near(1.2), 2.5 + near(3.0)];
        inside.extend(
            cube([-7, -3, -7], [7, 3, 7])
                .filter(|p| (0..3).map(|i| ((f64::from(p[i]) - center[i]) / size[i]).powi(2)).sum::<f64>() < 1.0),
        );
    }
    let table = &g.facts.table;
    let mut rim = HashSet::new();
    for by in &inside {
        rim.extend((0..6).map(|side| beside(*by, side)).filter(|p| !inside.contains(p)));
    }
    // It must not run out, nor open below other water.
    let closed = rim.iter().all(|by| {
        area.at(moved(middle, *by))
            .is_some_and(|s| if by[1] >= 0 { table.state(s).fluid == Fluid::None } else { !table.collision(s).is_empty() })
    });
    if !closed {
        return false;
    }
    let mut order: Vec<_> = inside.into_iter().collect();
    order.sort_unstable();
    for by in order {
        let at = moved(middle, by);
        if fits.holds(g, area, at) {
            let state = if by[1] < 0 { fluid.get(g, area, at, random) } else { Some(0) };
            if let Some(state) = state {
                area.set(at, state);
            }
        }
    }
    let mut order: Vec<_> = rim.into_iter().collect();
    order.sort_unstable();
    for by in order {
        let at = moved(middle, by);
        let solid = area.at(at).is_some_and(|s| !table.collision(s).is_empty());
        if solid
            && (by[1] < 0 || chance(random, 0.5))
            && walls.holds(g, area, at)
            && let Some(state) = barrier.get(g, area, at, random)
        {
            area.set(at, state);
        }
    }
    true
}

pub fn bamboo(g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random, podzol: f32) -> bool {
    let table = &g.facts.table;
    let state = |text: &str| table.read_state(text).unwrap_or(0);
    if area.at(pos) != Some(0) || !area.at(beside(pos, 0)).is_some_and(|s| g.is(&g.bamboo_ground, s)) {
        return false;
    }
    let height = 5 + upto(random, 11);
    if chance(random, podzol) {
        let earth = state("podzol");
        for [x, z] in disc(1 + upto(random, 3)) {
            let at = [pos[0] + x, area.top(g, Top::Any, [pos[0] + x, pos[2] + z]) - 1, pos[2] + z];
            if area.at(at).is_some_and(|s| g.is(&g.podzol_ground, s)) {
                area.set(at, earth);
            }
        }
    }
    let room = (0..height).take_while(|y| area.at(moved(pos, [0, *y, 0])) == Some(0)).count() as i32;
    for y in 0..room {
        let leaves = match room - y {
            _ if room < 4 => "none",
            1 | 2 => "large",
            3 => "small",
            _ => "none",
        };
        let stage = i32::from(y == room - 1);
        area.set(moved(pos, [0, y, 0]), state(&format!("bamboo[age=1,leaves={leaves},stage={stage}]")));
    }
    true
}

/// Snow on the ground and ice on the water of a whole chunk.
pub fn freeze(g: &Grower, area: &mut Area, corner: [i32; 3]) -> bool {
    let table = &g.facts.table;
    let state = |name: &str| table.read_state(name).unwrap_or(0);
    let (ice, snow) = (state("ice"), state("snow"));
    for i in 0..256 {
        let [x, z] = [corner[0] + (i & 15), corner[2] + (i >> 4)];
        let at = [x, area.top(g, Top::Motion, [x, z]), z];
        if !area.biome(at).is_some_and(|b| g.is_cold(b, at[1])) {
            continue;
        }
        let below = beside(at, 0);
        let there = area.at(below).unwrap_or(0);
        if there == g.water {
            area.set(below, ice);
        } else if area.at(at) == Some(0) && g.stands(area, at, snow) {
            area.set(at, snow);
            if table.property(there, "snowy") == Some("false") {
                area.set(below, table.with(there, "snowy", "true"));
            }
        }
    }
    true
}

pub fn patch(g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random, patch: &Patch) -> bool {
    // Where the ground is, seen from the free space.
    let (to, away) = if patch.below { (0, UP) } else { (UP, 0) };
    let size = [patch.radius.int(random) + 1, patch.radius.int(random) + 1];
    let is_air = |area: &Area, p| area.at(p) == Some(0);
    let mut found = Vec::new();
    for x in -size[0]..=size[0] {
        for z in -size[1]..=size[1] {
            let ends = u8::from(x.abs() == size[0]) + u8::from(z.abs() == size[1]);
            if ends == 2 || (ends == 1 && !chance(random, patch.edge)) {
                continue;
            }
            let mut at = moved(pos, [x, 0, z]);
            for _ in 0..patch.range {
                if is_air(area, at) {
                    at = beside(at, to);
                }
            }
            for _ in 0..patch.range {
                if !is_air(area, at) {
                    at = beside(at, away);
                }
            }
            let mut ground = beside(at, to);
            if !is_air(area, at) || !area.at(ground).is_some_and(|s| g.facts.table.is_full(s, away)) {
                continue;
            }
            let first = ground;
            for _ in 0..patch.depth.int(random) + i32::from(chance(random, patch.deeper)) {
                if !area.at(ground).is_some_and(|s| g.is(&patch.replaces, s)) {
                    break;
                }
                if let Some(state) = patch.ground.get(g, area, ground, random) {
                    area.set(ground, state);
                }
                ground = beside(ground, to);
            }
            if ground != first {
                found.push(first);
            }
        }
    }
    if patch.wet {
        // Only where it cannot run out.
        let closed =
            |p: &[i32; 3]| [0, 2, 3, 4, 5].iter().all(|s| area.at(beside(*p, *s)).is_some_and(|s| g.facts.table.is_full(s, 2)));
        found.retain(closed);
        found.iter().for_each(|p| {
            area.set(*p, g.water);
        });
    }
    for ground in &found {
        if chance(random, patch.plants) {
            let at = if patch.wet { *ground } else { beside(*ground, away) };
            patch.plant.grow(g, area, at, random);
        }
    }
    !found.is_empty()
}

/// A few balls of rock on the ground.
pub fn blob(g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random, on: &Test, state: &Source) -> bool {
    let mut at = pos;
    while !on.holds(g, area, beside(at, 0)) {
        at = beside(at, 0);
        if at[1] <= g.heights[0] + 3 || area.at(at) != Some(0) {
            return false;
        }
    }
    for _ in 0..3 {
        let size: [i32; 3] = std::array::from_fn(|_| upto(random, 1));
        let radius = f64::from(size.iter().sum::<i32>()) / 3.0 + 0.5;
        for p in cube(at.map(|v| v - 1), at.map(|v| v + 1)) {
            if distance(p, at.map(f64::from)) <= radius
                && let Some(state) = state.get(g, area, p, random)
            {
                area.set(p, state);
            }
        }
        at = moved(at, [upto(random, 2) - 1, -upto(random, 1), upto(random, 2) - 1]);
    }
    true
}

pub fn ice_spike(
    g: &Grower,
    area: &mut Area,
    pos: [i32; 3],
    random: &mut Random,
    [on, replaces]: [&Test; 2],
    state: u16,
) -> bool {
    let mut at = pos;
    while area.at(at) == Some(0) && at[1] > g.heights[0] + 2 {
        at = beside(at, 0);
    }
    if !on.holds(g, area, at) {
        return false;
    }
    at[1] += upto(random, 3);
    let mut height = 7 + upto(random, 3);
    let mut wide = f64::from(height / 4 + upto(random, 1));
    if wide > 1.0 && random.below(60) == 0 {
        height += 10 + upto(random, 29);
        wide += 0.5;
    }
    let fits = |area: &Area, p| area.at(p) == Some(0) || replaces.holds(g, area, p) || on.holds(g, area, p);
    for y in 0..height {
        let radius = (1.0 - f64::from(y) / f64::from(height)) * wide;
        for [x, z] in disc(radius.ceil() as i32) {
            let rim = f64::from(x * x + z * z).sqrt() > radius - 0.4;
            for y in if y == 0 { [0, 0] } else { [y, -y] } {
                let p = moved(at, [x, y, z]);
                if f64::from(x * x + z * z) <= (radius + 0.25).powi(2)
                    && !(rim && radius > 1.0 && chance(random, 0.25))
                    && fits(area, p)
                {
                    area.set(p, state);
                }
            }
        }
    }
    true
}

pub fn coral(g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random, claw: bool, block: &Arc<Placed>) -> bool {
    if !block.grow(g, area, pos, random) {
        return false;
    }
    let mut at = pos;
    if !claw {
        for _ in 0..upto(random, 2) + 1 {
            at = beside(at, UP);
            if !block.grow(g, area, at, random) {
                return true;
            }
        }
    }
    let first = random.below(4) as usize;
    for i in 0..2 + upto(random, 1) as usize {
        let side = 2 + (first + i) % 4;
        let mut arm = beside(at, side);
        for step in 0..2 + upto(random, 4) {
            if !block.grow(g, area, arm, random) {
                break;
            }
            // Arms of trees go up more than those of claws.
            let up = if claw { step > 0 && chance(random, 0.5) } else { step > 0 && !chance(random, 0.25) };
            arm = beside(arm, if up { UP } else { side });
        }
    }
    true
}

/// A pointed stone of some length. `side` is where it points.
pub fn point(g: &Grower, area: &mut Area, pos: [i32; 3], side: usize, long: i32, state: u16) -> bool {
    let table = &g.facts.table;
    let state = table.with(state, "vertical_direction", NAMES[side]);
    let open = |area: &Area, p| area.at(p).is_some_and(|s| s == 0 || s == g.water);
    let mut at = pos;
    let mut places = Vec::new();
    while (places.len() as i32) < long && open(area, at) {
        places.push(at);
        at = beside(at, side);
    }
    let count = places.len();
    for (i, at) in places.into_iter().enumerate() {
        let part = match count - 1 - i {
            0 => "tip",
            1 => "frustum",
            _ if i == 0 => "base",
            _ => "middle",
        };
        let wet = area.at(at) == Some(g.water);
        let state = table.with(state, "thickness", part);
        area.set(at, if wet { table.with(state, "waterlogged", "true") } else { state });
    }
    count > 0
}

#[expect(clippy::too_many_arguments, reason = "all of them are what one description says")]
pub fn stones(
    g: &Grower,
    area: &mut Area,
    pos: [i32; 3],
    random: &mut Random,
    [base, stone]: [u16; 2],
    replaces: &Set,
    [height, thick]: [&Num; 2],
    [density, wet]: [f32; 2],
    size: [i32; 2],
    range: i32,
) -> bool {
    let open = |area: &Area, p| area.at(p).is_some_and(|s| s == 0 || s == g.water);
    let rock = |area: &Area, p| area.at(p).is_some_and(|s| s == base || g.is(replaces, s));
    if !open(area, pos) {
        return false;
    }
    for x in -size[0]..=size[0] {
        for z in -size[1]..=size[1] {
            let out = (f64::from(x) / f64::from(size[0] + 1)).hypot(f64::from(z) / f64::from(size[1] + 1));
            let middle = moved(pos, [x, 0, z]);
            if out > 1.0 || !open(area, middle) {
                continue;
            }
            let end = |area: &Area, side: usize| {
                let mut at = middle;
                (0..range).find_map(|_| {
                    at = beside(at, side);
                    (!open(area, at)).then_some(at)
                })
            };
            let ends = [end(area, 0), end(area, UP)];
            let room = ends[0].zip(ends[1]).map_or(range, |(low, high)| high[1] - low[1] - 1);
            // Now and then a small pool on the floor.
            if let Some(low) = ends[0].filter(|_| chance(random, wet * 0.2)) {
                let closed = |s: &usize| area.at(beside(low, *s)).is_some_and(|s| g.facts.table.is_full(s, 2));
                if rock(area, low) && [0, 2, 3, 4, 5].iter().all(closed) {
                    area.set(low, g.water);
                    continue;
                }
            }
            for (side, at) in ends.into_iter().enumerate().filter_map(|(side, at)| Some((side, at?))) {
                if !rock(area, at) {
                    continue;
                }
                let mut deep = at;
                for _ in 0..thick.int(random) {
                    if rock(area, deep) {
                        area.set(deep, base);
                    }
                    deep = beside(deep, side);
                }
                if chance(random, density * (1.2 - out as f32)) {
                    let long = (f64::from(height.int(random)) * (1.0 - out)).ceil() as i32;
                    point(g, area, beside(at, side ^ 1), side ^ 1, long.min((room - 1) / 2), stone);
                }
            }
        }
    }
    true
}

pub struct Geode {
    keeps: Set,
    invalid: Set,
    most: i32,
    /// Hollow, inner, budding, middle, outer.
    blocks: [Source; 5],
    buds: Vec<u16>,
    wall: Num,
    budding: f32,
    crack: f32,
}

impl Geode {
    pub fn read(f: &Files, form: &Value) -> Result<Self, String> {
        let blocks = &form["blocks"];
        let source = |key: &str| f.source(&blocks[key]);
        let buds = blocks["inner_placements"].as_array().into_iter().flatten().map(|b| f.state(b));
        Ok(Self {
            keeps: f.set(&blocks["cannot_replace"]),
            invalid: f.set(&blocks["invalid_blocks"]),
            most: number(form, "invalid_blocks_threshold") as i32,
            blocks: [
                source("filling_provider")?,
                source("inner_layer_provider")?,
                source("alternate_inner_layer_provider")?,
                source("middle_layer_provider")?,
                source("outer_layer_provider")?,
            ],
            buds: buds.collect::<Result<_, _>>()?,
            wall: f.num(&form["outer_wall_distance"])?,
            budding: number(form, "use_alternate_layer0_chance") as f32,
            crack: number(&form["crack"], "generate_crack_chance") as f32,
        })
    }

    pub fn grow(&self, g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random) -> bool {
        // Two or three balls that run into each other.
        let balls: Vec<([f64; 3], f64)> = (0..2 + random.below(2))
            .map(|_| {
                let radius = f64::from(self.wall.int(random)) + 1.0;
                (pos.map(|v| f64::from(v) + (random.double() - 0.5) * 3.0), radius)
            })
            .collect();
        let out = |p: [i32; 3]| {
            let rough = g.noise.at(p.map(|v| f64::from(v) * 0.4)) * 0.4;
            balls.iter().map(|(middle, radius)| distance(p, *middle) - radius).fold(f64::MAX, f64::min) + rough
        };
        let mut bad = 0;
        for side in 0..6 {
            let mut at = pos;
            (0..4).for_each(|_| at = beside(at, side));
            bad += i32::from(area.at(at).is_none_or(|s| g.is(&self.invalid, s)));
        }
        if bad > self.most {
            return false;
        }
        let angle = random.double() * std::f64::consts::TAU;
        let way = [angle.cos() * 0.9, (random.double() - 0.5) * 0.8, angle.sin() * 0.9];
        let crack = chance(random, self.crack);
        // Whether a place lies in the opening on one side.
        let opened = |p: [i32; 3]| {
            let from: [f64; 3] = std::array::from_fn(|i| f64::from(p[i] - pos[i]));
            let along: f64 = (0..3).map(|i| from[i] * way[i]).sum();
            let aside = (from.iter().map(|v| v * v).sum::<f64>() - along * along).max(0.0).sqrt();
            crack && along > 0.0 && aside < 1.7
        };
        let mut budding = Vec::new();
        for p in cube(pos.map(|v| v - 10), pos.map(|v| v + 10)) {
            let out = out(p);
            if out > 0.0 || area.at(p).is_none_or(|s| g.is(&self.keeps, s)) {
                continue;
            }
            let kind = match -out {
                _ if opened(p) => 0,
                deep if deep < 1.0 => 4,
                deep if deep < 2.0 => 3,
                deep if deep < 3.0 => 1 + usize::from(chance(random, self.budding)),
                _ => 0,
            };
            if let Some(state) = self.blocks[kind].get(g, area, p, random) {
                area.set(p, state);
            }
            if kind == 2 {
                budding.push(p);
            }
        }
        for at in budding {
            for (side, name) in NAMES.iter().enumerate() {
                let next = beside(at, side);
                if area.at(next) == Some(0) && chance(random, 0.35) {
                    let bud = self.buds[random.below(self.buds.len() as u32) as usize];
                    put(g, area, next, g.facts.table.with(bud, "facing", name));
                }
            }
        }
        true
    }
}

/// Spreads from one place over rock that lies open, and shows where more could be.
pub fn sculk(g: &Grower, area: &mut Area, pos: [i32; 3], random: &mut Random, count: i32) -> bool {
    let table = &g.facts.table;
    let state = |name: &str| table.read_state(name).unwrap_or(0);
    let open = |area: &Area, p: [i32; 3]| (0..6).any(|s| area.at(beside(p, s)) == Some(0));
    let fits = |area: &Area, p| area.at(p).is_some_and(|s| g.is(&g.sculk_ground, s)) && open(area, p);
    let mut next: Vec<[i32; 3]> = (0..6).map(|s| beside(pos, s)).filter(|p| fits(area, *p)).collect();
    let mut seen: HashSet<[i32; 3]> = next.iter().copied().collect();
    let (sculk, vein) = (state("sculk"), state("sculk_vein"));
    let mut left = count;
    while left > 0 && !next.is_empty() {
        let at = next.swap_remove(random.below(next.len() as u32) as usize);
        area.set(at, sculk);
        left -= 1;
        for p in cube(at.map(|v| v - 1), at.map(|v| v + 1)) {
            if (0..3).filter(|i| p[*i] != at[*i]).count() < 3 && fits(area, p) && seen.insert(p) {
                next.push(p);
            }
        }
        if area.at(beside(at, UP)) == Some(0) && random.below(100) == 0 {
            let more = if random.below(10) == 0 { state("sculk_shrieker[can_summon=true]") } else { state("sculk_sensor") };
            area.set(beside(at, UP), more);
        }
    }
    // Veins lie on what is around it.
    for at in next {
        for side in 0..6 {
            let p = beside(at, side);
            if area.at(p) == Some(0) && chance(random, 0.5) {
                area.set(p, table.with(vein, NAMES[side ^ 1], "true"));
            }
        }
    }
    left < count
}

/// A room of cobblestone beside a cave, with a cage of monsters and up to two chests.
pub fn dungeon(g: &Grower, area: &mut Area, [cx, cy, cz]: [i32; 3], random: &mut Random) -> bool {
    /// How high it is inside.
    const HIGH: i32 = 3;
    let table = &g.facts.table;
    // From the middle to the walls.
    let [wx, wz] = [0; 2].map(|_: i32| 3 + upto(random, 1));
    let full = |area: &Area, p: [i32; 3]| area.at(p).is_some_and(|s| table.is_full(s, UP));
    let is_wall = |x: i32, z: i32| x.abs() == wx || z.abs() == wz;
    let mut doors = 0;
    for z in -wz..=wz {
        for x in -wx..=wx {
            let at = |y: i32| [cx + x, cy + y, cz + z];
            if !full(area, at(-1)) || !full(area, at(HIGH)) {
                return false;
            }
            doors += i32::from(is_wall(x, z) && area.at(at(0)) == Some(0) && area.at(at(1)) == Some(0));
        }
    }
    if !(1..=5).contains(&doors) {
        return false;
    }
    let state = |name: &str| table.read_state(name).unwrap_or(0);
    let (cobble, mossy) = (state("cobblestone"), state("mossy_cobblestone"));
    for z in -wz..=wz {
        for x in -wx..=wx {
            for y in -1..HIGH {
                let at = [cx + x, cy + y, cz + z];
                if y == -1 {
                    area.set(at, if chance(random, 0.75) { mossy } else { cobble });
                } else if !is_wall(x, z) {
                    area.set(at, 0);
                } else if full(area, at) {
                    area.set(at, cobble);
                }
            }
        }
    }
    for _ in 0..2 {
        for _ in 0..3 {
            let at = [cx + upto(random, 2 * wx - 2) - wx + 1, cy, cz + upto(random, 2 * wz - 2) - wz + 1];
            let walls: Vec<usize> = (2..6).filter(|s| full(area, beside(at, *s))).collect();
            if area.at(at) == Some(0) && walls.len() == 1 && [at[0], at[2]] != [cx, cz] {
                area.set(at, table.with(state("chest"), "facing", NAMES[walls[0] ^ 1]));
                break;
            }
        }
    }
    area.set([cx, cy, cz], state("spawner"));
    true
}
