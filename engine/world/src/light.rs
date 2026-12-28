//! Light after a block has changed. The server only sends the light of whole chunks, so the client keeps it right itself.
//!
//! Light goes from block to block and loses at least one level at each step; sky light falls straight down without a
//! loss. A change first takes back all light that may have come through the block, then spreads what is left around it.

use std::collections::{HashMap, HashSet, VecDeque};

use std::sync::Arc;

use crate::{BlockTable, Blocks, Chunk, ChunkMap, Light, flags};

const SIDES: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
const DOWN: usize = 0;
const SKY: usize = 0;

/// Whether light goes on in another way when one state takes the place of the other. Most often it does not.
pub fn differs(table: &BlockTable, old: u16, new: u16) -> bool {
    let of = |state: u16| {
        let s = table.state(state);
        (s.light, s.dampening, s.is(flags::SHAPE_BLOCKS_LIGHT))
    };
    of(old) != of(new) || of(new).2
}

/// Call after the blocks have been set. Adds every section that shows the change to `sections`.
pub fn update(map: &mut ChunkMap, table: &BlockTable, places: &[[i32; 3]], sections: &mut HashSet<[i32; 3]>) {
    for kind in 0..2 {
        Spread { map, table, kind, before: HashMap::new(), rising: VecDeque::new() }.run(places, sections);
    }
}

/// The light of a chunk that nothing shines into from outside. [`join`] adds that.
pub fn fill(chunk: &mut Chunk, table: &BlockTable, has_sky: bool) {
    let tall = chunk.sections.len() * 16;
    let mut states = Vec::with_capacity(tall * 256);
    chunk.sections.iter().for_each(|s| states.extend((0..4096).map(|i| s.blocks.get(i))));
    let shaped = |state: u16| table.state(state).is(flags::SHAPE_BLOCKS_LIGHT);
    let closed = |from: u16, to: u16, side: usize| (shaped(from) || shaped(to)) && table.blocks_light(from, to, side);
    let spread = |levels: &mut [u8], mut rising: VecDeque<u32>, sky: bool| {
        while let Some(place) = rising.pop_front() {
            let (i, level) = (place as usize, levels[place as usize]);
            for (side, [x, y, z]) in SIDES.iter().enumerate() {
                let to = [(i & 15) as i32 + x, (i >> 8) as i32 + y, (i >> 4 & 15) as i32 + z];
                if to[0] & 15 != to[0] || to[2] & 15 != to[2] || to[1] < 0 || to[1] >= tall as i32 {
                    continue;
                }
                let next = Blocks::index(to[0] as usize, to[1] as usize, to[2] as usize);
                let damp = table.state(states[next]).dampening;
                let straight = sky && side == DOWN && level == 15 && damp == 0;
                let new = if straight { 15 } else { level.saturating_sub(damp.max(1)) };
                if new > levels[next] && !closed(states[i], states[next], side) {
                    levels[next] = new;
                    rising.push_back(next as u32);
                }
            }
        }
    };
    let mut sky = vec![0; states.len()];
    if has_sky {
        // The lowest place of each column that the sky reaches without a loss.
        let mut open = [tall; 256];
        for (i, open) in open.iter_mut().enumerate() {
            let mut above = crate::AIR;
            for y in (0..tall).rev() {
                let state = states[y << 8 | i];
                if table.state(state).dampening > 0 || (y + 1 < tall && closed(above, state, DOWN)) {
                    break;
                }
                (above, *open) = (state, y);
                sky[y << 8 | i] = 15;
            }
        }
        let mut rising = VecDeque::new();
        for i in 0..256_usize {
            let (x, z) = (i & 15, i >> 4);
            let beside = [(x > 0, i.wrapping_sub(1)), (x < 15, i + 1), (z > 0, i.wrapping_sub(16)), (z < 15, i + 16)];
            let highest = beside.iter().filter(|b| b.0).map(|b| open[b.1]).max().unwrap_or(0);
            // Light also goes on below the lowest place, and to the sides where others are covered.
            rising.extend((open[i]..highest.max(open[i] + 1).min(tall)).map(|y| (y << 8 | i) as u32));
            if open[i] == tall {
                let top = (tall - 1) << 8 | i;
                sky[top] = 15 - table.state(states[top]).dampening.min(15);
                rising.push_back(top as u32);
            }
        }
        spread(&mut sky, rising, true);
    }
    let mut lamps: Vec<u8> = states.iter().map(|s| table.state(*s).light).collect();
    let shining = lamps.iter().enumerate().filter(|l| *l.1 > 0).map(|l| l.0 as u32).collect();
    spread(&mut lamps, shining, false);
    for (i, section) in chunk.sections.iter_mut().enumerate() {
        let section = Arc::make_mut(section);
        section.sky = Light::of(&sky[i * 4096..][..4096]);
        section.block_light = Light::of(&lamps[i * 4096..][..4096]);
    }
    chunk.sky_above = if has_sky { Light::Full } else { Light::Dark };
}

/// Lets light go between a chunk and its four neighbours, as far as they are there.
pub fn join(map: &mut ChunkMap, table: &BlockTable, [x, z]: [i32; 2]) {
    for kind in 0..2 {
        let mut rising = VecDeque::new();
        for [dx, _, dz] in &SIDES[2..] {
            let (here, there) = ([x, z], [x + dx, z + dz]);
            let (Some(a), Some(b)) = (map.chunk(here), map.chunk(there)) else { continue };
            for (i, (a, b)) in a.sections.iter().zip(&b.sections).enumerate() {
                let [a, b] = [a, b].map(|s| if kind == SKY { &s.sky } else { &s.block_light });
                if a == b && !matches!(a, Light::Values(_)) {
                    continue;
                }
                for k in 0..256 {
                    let (along, y) = (k & 15, k >> 4);
                    let at = |d: i32| {
                        if d > 0 {
                            15
                        } else if d < 0 {
                            0
                        } else {
                            along
                        }
                    };
                    let (from, to) = ([at(*dx), at(*dz)], [at(-dx), at(-dz)]);
                    let level = |light: &Light, p: [i32; 2]| light.get(Blocks::index(p[0] as usize, y as usize, p[1] as usize));
                    let (one, other) = (level(a, from), level(b, to));
                    let y = (map.min_section + i as i32) * 16 + y;
                    if one > other + 1 {
                        rising.push_back([here[0] * 16 + from[0], y, here[1] * 16 + from[1]]);
                    } else if other > one + 1 {
                        rising.push_back([there[0] * 16 + to[0], y, there[1] * 16 + to[1]]);
                    }
                }
            }
        }
        Spread { map, table, kind, before: HashMap::new(), rising }.rise();
    }
}

struct Spread<'a> {
    map: &'a mut ChunkMap,
    table: &'a BlockTable,
    /// Sky or block light.
    kind: usize,
    /// The light of every place that was touched. Most of what is taken back comes again from another side.
    before: HashMap<[i32; 3], u8>,
    /// Places whose neighbours may become brighter.
    rising: VecDeque<[i32; 3]>,
}

fn beside(pos: [i32; 3], side: usize) -> [i32; 3] {
    std::array::from_fn(|i| pos[i] + SIDES[side][i])
}

impl Spread<'_> {
    fn level(&self, pos: [i32; 3]) -> u8 {
        self.map.light(pos)[self.kind]
    }

    fn set(&mut self, pos: [i32; 3], level: u8) {
        let old = self.level(pos);
        self.before.entry(pos).or_insert(old);
        self.map.set_light(pos, self.kind == SKY, level);
    }

    /// The light that a place gives itself.
    fn source(&self, pos: [i32; 3], state: u16) -> u8 {
        let top = (self.map.min_section + self.map.section_count as i32) * 16 - 1;
        if self.kind != SKY {
            self.table.state(state).light
        } else if pos[1] == top && self.map.has_sky {
            15 - self.table.state(state).dampening.min(15)
        } else {
            0
        }
    }

    /// What arrives beside a place of this level, if the light can go there.
    fn passes(&self, from: u16, to: u16, side: usize, level: u8) -> u8 {
        let target = self.table.state(to);
        let straight = self.kind == SKY && side == DOWN && level == 15 && target.dampening == 0;
        let left = if straight { 15 } else { level.saturating_sub(target.dampening.max(1)) };
        let shaped = |state: u16| self.table.state(state).is(flags::SHAPE_BLOCKS_LIGHT);
        if left > 0 && (shaped(from) || shaped(to)) && self.table.blocks_light(from, to, side) { 0 } else { left }
    }

    fn run(mut self, places: &[[i32; 3]], sections: &mut HashSet<[i32; 3]>) {
        let mut falling = VecDeque::new();
        for &pos in places {
            let Some(state) = self.map.block(pos) else { continue };
            let (level, own) = (self.level(pos), self.source(pos, state));
            falling.push_back((pos, level));
            if level != own {
                self.set(pos, own);
            }
            self.rising.push_back(pos);
        }
        while let Some((pos, level)) = falling.pop_front() {
            for side in 0..6 {
                let next = beside(pos, side);
                let Some(state) = self.map.block(next) else { continue };
                let present = self.level(next);
                if present == 0 {
                    continue;
                }
                let from_here = present < level || (self.kind == SKY && side == DOWN && level == 15 && present == 15);
                if from_here {
                    let own = self.source(next, state);
                    self.set(next, own);
                    falling.push_back((next, present));
                    if own > 0 {
                        self.rising.push_back(next);
                    }
                } else {
                    self.rising.push_back(next);
                }
            }
        }
        self.rise();
        for (&pos, _) in self.before.iter().filter(|&(&pos, &old)| self.level(pos) != old) {
            // At the edge of a section others show it too.
            sections.extend((0..8).map(|corner| std::array::from_fn::<_, 3, _>(|i| (pos[i] + (corner >> i & 1) * 2 - 1) >> 4)));
        }
    }

    fn rise(&mut self) {
        while let Some(pos) = self.rising.pop_front() {
            let (level, Some(state)) = (self.level(pos), self.map.block(pos)) else { continue };
            for side in 0..6 {
                let next = beside(pos, side);
                let Some(there) = self.map.block(next) else { continue };
                let new = self.passes(state, there, side, level);
                if new > self.level(next) {
                    self.set(next, new);
                    self.rising.push_back(next);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Air, stone, a torch, glass that takes 2 levels, a lower slab.
    fn table() -> BlockTable {
        let rows = [(1, 0, 0, 0), (6, 0, 15, 1), (0, 14, 0, 0), (0, 0, 2, 0), (10, 0, 0, 2)];
        let states = rows
            .iter()
            .map(|(flags, light, damp, shape)| format!(r#"[0,"",{flags},{light},{damp},0,0,{shape},0,1,1,"MODEL","",0,[]]"#));
        let states = states.collect::<Vec<_>>().join(",");
        BlockTable::parse(&format!(
            r#"{{"blocks":[["air",0.6,1,1,0,false,""]],"shapes":[[],[0,0,0,1,1,1],[0,0,0,1,0.5,1]],"states":[{states}]}}"#
        ))
        .unwrap()
    }

    /// Lets light in from everywhere again and again until nothing changes. Slow and simple.
    fn expected(map: &ChunkMap, table: &BlockTable) -> Vec<[u8; 2]> {
        let mut map = map.copy();
        for pos in places() {
            map.set_light(pos, true, 0);
            map.set_light(pos, false, 0);
        }
        loop {
            let mut changed = false;
            for (kind, pos) in (0..2).flat_map(|k| places().map(move |p| (k, p))) {
                let spread = Spread { map: &mut map, table, kind, before: HashMap::new(), rising: VecDeque::new() };
                let state = spread.map.block(pos).unwrap();
                let mut level = spread.source(pos, state);
                for side in 0..6 {
                    let from = beside(pos, side ^ 1);
                    if let Some(other) = spread.map.block(from).filter(|_| (0..32).contains(&from[1])) {
                        level = level.max(spread.passes(other, state, side, spread.level(from)));
                    }
                }
                if level != spread.level(pos) {
                    changed = true;
                    map.set_light(pos, kind == SKY, level);
                }
            }
            if !changed {
                return places().map(|p| map.light(p)).collect();
            }
        }
    }

    fn places() -> impl Iterator<Item = [i32; 3]> {
        (0..32).rev().flat_map(|y| (0..256).map(move |i| [i % 16, y, i / 16]))
    }

    #[test]
    fn a_whole_chunk_and_its_neighbour_are_lit_as_block_by_block() {
        let table = table();
        let mut random = 11_u32;
        let mut next = |n: u32| {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (random >> 16) % n
        };
        let mut chunk = || {
            let mut chunk = Chunk { sections: vec![Arc::default(); 2], sky_above: Light::Dark };
            for i in 0..8192 {
                let y = i >> 8;
                // A roof with holes and with things below it, also up to the top.
                let state = if y == 25 && next(9) > 0 {
                    1
                } else if y < 25 && next(3) == 0 {
                    next(5) as u16
                } else {
                    0
                };
                Arc::make_mut(&mut chunk.sections[i >> 12]).blocks.set(i & 4095, if y == 31 && next(3) == 0 { 3 } else { state });
            }
            chunk
        };
        let mut map = ChunkMap::new(0, 2);
        for pos in [[0, 0], [1, 0]] {
            let mut chunk = chunk();
            fill(&mut chunk, &table, true);
            map.insert(pos, chunk);
            join(&mut map, &table, pos);
        }
        // Whatever starts anew must find nothing to change.
        let places = || (0..16384).map(|i| [i >> 4 & 31, i >> 9, i & 15]);
        for (kind, pos) in (0..2).flat_map(|k| places().map(move |p| (k, p))) {
            let spread = Spread { map: &mut map, table: &table, kind, before: HashMap::new(), rising: VecDeque::new() };
            let state = spread.map.block(pos).unwrap();
            let mut level = spread.source(pos, state);
            for side in 0..6 {
                let from = beside(pos, side ^ 1);
                if let Some(other) = spread.map.block(from).filter(|_| (0..32).contains(&from[1])) {
                    level = level.max(spread.passes(other, state, side, spread.level(from)));
                }
            }
            assert_eq!(spread.level(pos), level, "{kind} {pos:?} {state}");
        }
    }

    #[test]
    fn small_updates_give_the_same_light_as_starting_over() {
        let table = table();
        let mut map = ChunkMap::new(0, 2);
        map.has_sky = true;
        map.insert([0, 0], Chunk { sections: vec![Arc::default(); 2], sky_above: Light::Full });
        for pos in places() {
            map.set_light(pos, true, 15);
        }
        let mut random = 7_u32;
        let mut next = |n: u32| {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (random >> 16) % n
        };
        let set = |map: &mut ChunkMap, pos, state| {
            let old = map.set_block(pos, state).unwrap();
            if differs(&table, old, state) { vec![pos] } else { Vec::new() }
        };
        // A roof, so that there are dark places, and then many changes.
        for i in 0..256 {
            let changed = set(&mut map, [i % 16, 20, i / 16], 1);
            update(&mut map, &table, &changed, &mut HashSet::new());
        }
        for round in 0..12 {
            // One after the other, and in the later rounds several at once.
            let mut changed = Vec::new();
            for i in 0..60 {
                let pos = [next(16), 12 + next(12), next(16)].map(|v| v as i32);
                changed.extend(set(&mut map, pos, next(5) as u16));
                if round < 3 || i % 20 == 19 {
                    let (before, mut told) = (map.copy(), HashSet::new());
                    update(&mut map, &table, &std::mem::take(&mut changed), &mut told);
                    let new: Vec<_> = places().filter(|&p| map.light(p) != before.light(p)).collect();
                    assert!(new.iter().all(|p| told.contains(&p.map(|v| v >> 4))));
                    assert_eq!(told.is_empty(), new.is_empty(), "nothing is drawn again without need");
                }
            }
            let wrong = places().zip(expected(&map, &table)).find(|&(p, light)| map.light(p) != light);
            assert_eq!(wrong, None, "round {round}, found {:?}", wrong.map(|w| map.light(w.0)));
        }
    }
}
