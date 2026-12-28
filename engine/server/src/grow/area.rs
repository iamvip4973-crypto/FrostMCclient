//! A chunk with those around it, and what has been put there.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use frost_world::{Blocks, Chunk};

use super::Grower;
use super::read::Top;
use crate::build::Extra;

/// A chunk as the land was made, with the highest block of each column.
pub struct Raw {
    pub chunk: Chunk,
    pub tops: Vec<i16>,
    pub extra: Extra,
}

impl Raw {
    pub fn new(chunk: Chunk) -> Self {
        let top = |i: usize| {
            let filled = |y: &usize| chunk.sections[y / 16].blocks.get((y % 16) << 8 | i) != 0;
            // Whole empty sections are common.
            let from = chunk.sections.iter().rposition(|s| !matches!(s.blocks, Blocks::One(0))).map_or(0, |s| s * 16 + 16);
            (0..from).rev().find(filled).map_or(-1, |y| y as i16)
        };
        let tops = (0..256).map(top).collect();
        Self { chunk, tops, extra: Extra::default() }
    }
}

/// Quick, and good enough for numbers of places.
#[derive(Default)]
pub struct Mix(u64);

impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u32((*b).into()));
    }

    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0 ^ u64::from(v)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(26);
    }
}

type Quick<V> = HashMap<u32, V, BuildHasherDefault<Mix>>;

const WIDE: i32 = 48;

pub struct Area {
    /// The corner of the first chunk, and the bottom of the world.
    corner: [i32; 3],
    high: i32,
    lands: [Arc<Raw>; 9],
    /// What was put, by place, and the places in the order of the first time.
    put: Quick<u16>,
    order: Vec<u32>,
    /// Sections with something in `put`.
    touched: Vec<bool>,
    raised: Quick<i32>,
    /// The number of what is growing, to know in which biomes it does.
    pub growing: usize,
}

impl Area {
    /// `lands` by z, then x, with the chunk `pos` in the middle.
    pub fn new(lands: [Arc<Raw>; 9], [x, z]: [i32; 2], bottom: i32) -> Self {
        let count = lands[0].chunk.sections.len();
        Self {
            corner: [(x - 1) * 16, bottom, (z - 1) * 16],
            high: count as i32 * 16,
            lands,
            put: Quick::default(),
            order: Vec::new(),
            touched: vec![false; count * 9],
            raised: Quick::default(),
            growing: 0,
        }
    }

    fn place(&self, pos: [i32; 3]) -> Option<[usize; 3]> {
        let [x, y, z]: [i32; 3] = std::array::from_fn(|i| pos[i] - self.corner[i]);
        ((0..WIDE).contains(&x) && (0..WIDE).contains(&z) && (0..self.high).contains(&y))
            .then_some([x as usize, y as usize, z as usize])
    }

    fn number([x, y, z]: [usize; 3]) -> u32 {
        ((y * 48 + z) * 48 + x) as u32
    }

    /// `None` outside.
    pub fn at(&self, pos: [i32; 3]) -> Option<u16> {
        let place @ [x, y, z] = self.place(pos)?;
        let chunk = z / 16 * 3 + x / 16;
        if self.touched[chunk * self.lands[0].chunk.sections.len() + y / 16]
            && let Some(state) = self.put.get(&Self::number(place))
        {
            return Some(*state);
        }
        Some(self.lands[chunk].chunk.sections[y / 16].blocks.get(Blocks::index(x % 16, y % 16, z % 16)))
    }

    pub fn biome(&self, pos: [i32; 3]) -> Option<u16> {
        let [x, y, z] = self.place(pos)?;
        Some(self.lands[z / 16 * 3 + x / 16].chunk.sections[y / 16].biomes.get(Blocks::index(x % 16, y % 16, z % 16)))
    }

    pub fn set(&mut self, pos: [i32; 3], state: u16) -> bool {
        let Some(place @ [x, y, z]) = self.place(pos) else { return false };
        let number = Self::number(place);
        if self.put.insert(number, state).is_none() {
            self.order.push(number);
        }
        self.touched[(z / 16 * 3 + x / 16) * self.lands[0].chunk.sections.len() + y / 16] = true;
        if state != 0 {
            let top = self.raised.entry((z * 48 + x) as u32).or_insert(i32::MIN);
            *top = (*top).max(pos[1]);
        }
        true
    }

    /// The height of the first free block.
    pub fn top(&self, g: &Grower, top: Top, [x, z]: [i32; 2]) -> i32 {
        let Some([px, _, pz]) = self.place([x, self.corner[1], z]) else { return self.corner[1] };
        let own = i32::from(self.lands[pz / 16 * 3 + px / 16].tops[pz % 16 * 16 + px % 16]) + self.corner[1];
        let highest = own.max(self.raised.get(&((pz * 48 + px) as u32)).copied().unwrap_or(i32::MIN));
        let counts = |y: &i32| self.at([x, *y, z]).is_some_and(|s| g.counts(top, s));
        (self.corner[1]..=highest).rev().find(counts).map_or(self.corner[1], |y| y + 1)
    }

    /// What was put into each of the nine chunks, as places inside of it.
    pub fn finish(self) -> [Vec<(u32, u16)>; 9] {
        let mut all: [Vec<(u32, u16)>; 9] = Default::default();
        for number in self.order {
            let (x, z, y) = (number % 48, number / 48 % 48, number / (48 * 48));
            all[(z / 16 * 3 + x / 16) as usize].push((y << 8 | (z % 16) << 4 | (x % 16), self.put[&number]));
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use frost_world::Section;

    use super::*;

    #[test]
    fn what_is_put_over_a_border_belongs_to_the_chunk_there() {
        let chunk = Chunk { sections: (0..2).map(|_| Arc::new(Section::default())).collect(), ..Chunk::default() };
        let land = Arc::new(Raw::new(chunk));
        // The middle chunk is [3, -2], so it goes from 48 and -32.
        let mut area = Area::new(std::array::from_fn(|_| Arc::clone(&land)), [3, -2], -16);
        assert!(area.set([47, -15, -32], 5) && area.set([47, -15, -32], 6) && area.set([48, 0, -17], 7));
        assert!(!area.set([31, 0, -32], 5) && !area.set([48, 16, -32], 5));
        assert_eq!([area.at([47, -15, -32]), area.at([48, 1, -17]), area.at([80, 0, 0])], [Some(6), Some(0), None]);
        let all = area.finish();
        assert_eq!((&all[3], &all[4]), (&vec![(1 << 8 | 15, 6)], &vec![(16 << 8 | 15 << 4, 7)]));
        assert_eq!(all.iter().map(Vec::len).sum::<usize>(), 2);
    }
}
