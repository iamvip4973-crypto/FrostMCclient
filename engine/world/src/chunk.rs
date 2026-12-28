//! Chunk columns. Sections are shared with the mesh workers and copied only when a shared one changes.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

pub const AIR: u16 = 0;
const VOLUME: usize = 4096;

/// The 4,096 blocks of a section, y then z then x.
#[derive(Clone, Debug)]
pub enum Blocks {
    One(u16),
    /// Up to 256 different states: 4 KB and a palette.
    Few {
        palette: Vec<u16>,
        indices: Box<[u8; VOLUME]>,
    },
    Many(Box<[u16; VOLUME]>),
}

impl Blocks {
    pub fn index(x: usize, y: usize, z: usize) -> usize {
        y << 8 | z << 4 | x
    }

    pub fn get(&self, index: usize) -> u16 {
        match self {
            Self::One(state) => *state,
            Self::Few { palette, indices } => palette[usize::from(indices[index])],
            Self::Many(states) => states[index],
        }
    }

    pub fn set(&mut self, index: usize, state: u16) {
        if let Self::One(old) = *self {
            if old == state {
                return;
            }
            *self = Self::Few { palette: vec![old], indices: Box::new([0; VOLUME]) };
        }
        if let Self::Few { palette, indices } = self {
            let slot = palette.iter().position(|&s| s == state).unwrap_or_else(|| {
                palette.push(state);
                palette.len() - 1
            });
            if let Ok(slot) = u8::try_from(slot) {
                indices[index] = slot;
                return;
            }
            let mut states = Box::new([0; VOLUME]);
            for (out, &slot) in states.iter_mut().zip(indices.iter()) {
                *out = palette[usize::from(slot)];
            }
            *self = Self::Many(states);
        }
        if let Self::Many(states) = self {
            states[index] = state;
        }
    }
}

/// 4 bits for each block of a section.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Light {
    #[default]
    Dark,
    /// Full sky light.
    Full,
    Values(Arc<[u8; VOLUME / 2]>),
}

impl Light {
    /// From 4,096 levels.
    pub fn of(levels: &[u8]) -> Self {
        if levels.iter().all(|l| *l == levels[0]) && matches!(levels[0], 0 | 15) {
            return if levels[0] == 0 { Self::Dark } else { Self::Full };
        }
        Self::Values(Arc::new(std::array::from_fn(|i| levels[i * 2] | levels[i * 2 + 1] << 4)))
    }

    fn set(&mut self, index: usize, level: u8) {
        if self.get(index) == level {
            return;
        }
        if let Self::Dark | Self::Full = self {
            *self = Self::Values(Arc::new([self.get(0) * 0x11; VOLUME / 2]));
        }
        if let Self::Values(values) = self {
            let (pair, shift) = (&mut Arc::make_mut(values)[index >> 1], (index & 1) * 4);
            *pair = *pair & !(15 << shift) | level << shift;
        }
    }

    pub fn get(&self, index: usize) -> u8 {
        match self {
            Self::Dark => 0,
            Self::Full => 15,
            Self::Values(values) => values[index >> 1] >> ((index & 1) * 4) & 15,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Section {
    pub blocks: Blocks,
    /// Network ids of the biomes.
    pub biomes: Blocks,
    pub sky: Light,
    pub block_light: Light,
}

impl Default for Section {
    fn default() -> Self {
        Self { blocks: Blocks::One(AIR), biomes: Blocks::One(0), sky: Light::Dark, block_light: Light::Dark }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Chunk {
    /// From the bottom of the world up.
    pub sections: Vec<Arc<Section>>,
    /// The light in the section above the world, which is what its top blocks see.
    pub sky_above: Light,
}

/// Looking up a block begins with its chunk, thousands of times in a frame, and the usual hash is made against attackers.
#[derive(Default)]
struct Places(u64);

impl Hasher for Places {
    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(4) {
            let part = part.iter().rev().fold(0, |all, b| all << 8 | u64::from(*b));
            self.0 = (self.0.rotate_left(5) ^ part).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }

    fn write_usize(&mut self, _: usize) {}

    fn finish(&self) -> u64 {
        // The table takes its lowest and its highest bits.
        self.0 ^ self.0 >> 32
    }
}

#[derive(Debug, Default)]
pub struct ChunkMap {
    chunks: HashMap<[i32; 2], Chunk, BuildHasherDefault<Places>>,
    /// Lowest section, -4 in the overworld.
    pub min_section: i32,
    pub section_count: usize,
    /// The nether and the end are dark above.
    pub has_sky: bool,
}

impl ChunkMap {
    #[cfg(test)]
    pub(crate) fn copy(&self) -> Self {
        Self { chunks: self.chunks.clone(), ..*self }
    }

    pub fn new(min_section: i32, section_count: usize) -> Self {
        Self { chunks: HashMap::default(), min_section, section_count, has_sky: true }
    }

    pub fn insert(&mut self, pos: [i32; 2], chunk: Chunk) {
        self.chunks.insert(pos, chunk);
    }

    pub fn remove(&mut self, pos: [i32; 2]) -> bool {
        self.chunks.remove(&pos).is_some()
    }

    pub fn chunk(&self, pos: [i32; 2]) -> Option<&Chunk> {
        self.chunks.get(&pos)
    }

    pub fn chunk_mut(&mut self, pos: [i32; 2]) -> Option<&mut Chunk> {
        self.chunks.get_mut(&pos)
    }

    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    pub fn positions(&self) -> impl Iterator<Item = [i32; 2]> + '_ {
        self.chunks.keys().copied()
    }

    pub fn section(&self, [x, y, z]: [i32; 3]) -> Option<&Arc<Section>> {
        let index = usize::try_from(y - self.min_section).ok()?;
        self.chunks.get(&[x, z])?.sections.get(index)
    }

    fn split([x, y, z]: [i32; 3]) -> ([i32; 3], usize) {
        ([x >> 4, y >> 4, z >> 4], Blocks::index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize))
    }

    /// `None` where no chunk is loaded. Above and below the world is air.
    pub fn block(&self, pos: [i32; 3]) -> Option<u16> {
        let (section, index) = Self::split(pos);
        if self.section(section).is_none() {
            return self.chunks.contains_key(&[section[0], section[2]]).then_some(AIR);
        }
        self.section(section).map(|s| s.blocks.get(index))
    }

    /// Returns the old state, or `None` if nothing is loaded there.
    pub fn set_block(&mut self, pos: [i32; 3], state: u16) -> Option<u16> {
        let ([x, y, z], index) = Self::split(pos);
        let section = usize::try_from(y - self.min_section).ok()?;
        let section = Arc::make_mut(self.chunks.get_mut(&[x, z])?.sections.get_mut(section)?);
        let old = section.blocks.get(index);
        section.blocks.set(index, state);
        Some(old)
    }

    /// Sky or block light, 0 to 15. Nothing happens where nothing is loaded.
    pub fn set_light(&mut self, pos: [i32; 3], sky: bool, level: u8) {
        let ([x, y, z], index) = Self::split(pos);
        let section = usize::try_from(y - self.min_section).ok();
        let section = section.and_then(|y| self.chunks.get_mut(&[x, z])?.sections.get_mut(y));
        if let Some(section) = section.map(Arc::make_mut) {
            (if sky { &mut section.sky } else { &mut section.block_light }).set(index, level);
        }
    }

    /// Sky and block light, 0 to 15.
    pub fn light(&self, pos: [i32; 3]) -> [u8; 2] {
        let (section, index) = Self::split(pos);
        match self.section(section) {
            Some(s) => [s.sky.get(index), s.block_light.get(index)],
            None if section[1] < self.min_section => [0, 0],
            None => [if self.has_sky { 15 } else { 0 }, 0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_grow_from_one_state_to_many() {
        let mut blocks = Blocks::One(7);
        for i in 0..VOLUME {
            blocks.set(i, (i % 700) as u16);
        }
        assert!(matches!(blocks, Blocks::Many(_)));
        assert!((0..VOLUME).all(|i| blocks.get(i) == (i % 700) as u16));
    }

    #[test]
    fn a_shared_section_is_copied_on_change() {
        let mut map = ChunkMap::new(-4, 24);
        map.insert([-1, 0], Chunk { sections: vec![Arc::default(); 24], sky_above: Light::Full });
        let before = Arc::clone(map.section([-1, -4, 0]).unwrap());
        assert_eq!(map.set_block([-1, -64, 3], 5), Some(AIR));
        assert_eq!(map.block([-1, -64, 3]), Some(5));
        assert_eq!(before.blocks.get(Blocks::index(15, 0, 3)), AIR);
        assert_eq!(map.block([-1, 400, 3]), Some(AIR));
        assert_eq!(map.block([16, 0, 0]), None);
        assert_eq!(map.set_block([16, 0, 0], 1), None);
    }
}
