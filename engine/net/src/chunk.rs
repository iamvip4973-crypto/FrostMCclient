//! Chunk columns and light as the server sends them.

use std::sync::Arc;

use frost_world::{Blocks, Chunk, Light, Section};

use crate::buf::{Reader, Result, Writer};
use crate::version::{V26_3, V26_4, before, block_bits};

fn unpack(r: &mut Reader, bits: u32, out: &mut [u16]) -> Result<()> {
    let per_long = (64 / bits) as usize;
    let mask = (1u64 << bits) - 1;
    for chunk in out.chunks_mut(per_long) {
        let mut long = r.u64()?;
        for value in chunk {
            *value = (long & mask) as u16;
            long >>= bits;
        }
    }
    Ok(())
}

fn id(r: &mut Reader) -> Result<u16> {
    u16::try_from(r.var()?).map_err(|_| "id out of range".into())
}

/// Blocks and biomes have the same form. A palette of blocks uses at least 4 bits, one of biomes fewer.
fn container(r: &mut Reader, min_bits: u32, direct_bits: u32) -> Result<Blocks> {
    let bits = u32::from(r.u8()?);
    if bits == 0 {
        return Ok(Blocks::One(id(r)?));
    }
    let palette = if bits <= 8 { r.list(id)? } else { Vec::new() };
    let mut values = Box::new([0; 4096]);
    unpack(r, if bits <= 8 { bits.max(min_bits) } else { direct_bits }, &mut values[..])?;
    if bits > 8 {
        return Ok(Blocks::Many(values));
    }
    if values.iter().any(|&v| usize::from(v) >= palette.len()) {
        return Err("index outside the palette".into());
    }
    let mut indices = Box::new([0; 4096]);
    for (out, &value) in indices.iter_mut().zip(values.iter()) {
        *out = value as u8;
    }
    Ok(Blocks::Few { palette, indices })
}

/// Biomes before 26.4: one for each cube of 4 blocks, and a palette of at most 8.
// shortcut: the borders of biomes are steps of 4 blocks, where Minecraft roughens them with the seed. If somebody notices.
fn coarse(r: &mut Reader, direct_bits: u32) -> Result<Blocks> {
    let bits = u32::from(r.u8()?);
    if bits == 0 {
        return Ok(Blocks::One(id(r)?));
    }
    let palette = if bits <= 3 { r.list(id)? } else { Vec::new() };
    let mut cubes = [0; 64];
    unpack(r, if bits <= 3 { bits } else { direct_bits }, &mut cubes)?;
    if bits > 3 {
        palette_of(&cubes)
    } else if cubes.iter().all(|&v| usize::from(v) < palette.len()) {
        Ok(spread(palette, &cubes))
    } else {
        Err("index outside the palette".into())
    }
}

fn palette_of(cubes: &[u16; 64]) -> Result<Blocks> {
    let mut palette = Vec::new();
    let places = cubes.map(|id| {
        palette.iter().position(|p| *p == id).unwrap_or_else(|| {
            palette.push(id);
            palette.len() - 1
        }) as u16
    });
    Ok(spread(palette, &places))
}

fn spread(palette: Vec<u16>, cubes: &[u16; 64]) -> Blocks {
    let cube = |i: usize| (i >> 10) << 4 | (i >> 6 & 3) << 2 | (i >> 2 & 3);
    let indices = Box::new(std::array::from_fn(|i| cubes[cube(i)] as u8));
    Blocks::Few { palette, indices }
}

fn biome_container(r: &mut Reader, direct_bits: u32) -> Result<Blocks> {
    if before(V26_4) { coarse(r, direct_bits) } else { container(r, 1, direct_bits) }
}

/// How many bits a number below `count` needs, at least one.
fn bits_for(count: usize) -> u32 {
    (usize::BITS - count.saturating_sub(1).leading_zeros()).max(1)
}

/// The blocks of a column, without light.
pub fn sections(data: &[u8], count: usize, biome_count: usize) -> Result<Vec<Section>> {
    let mut r = Reader::new(data);
    let biome_bits = bits_for(biome_count);
    let sections = (0..count)
        .map(|_| {
            // How many blocks and fluids are not empty. We look at the blocks themselves.
            r.take(4)?;
            Ok(Section {
                blocks: container(&mut r, 4, block_bits())?,
                biomes: biome_container(&mut r, biome_bits)?,
                ..Section::default()
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if r.data.is_empty() { Ok(sections) } else { Err(format!("{} bytes left after the chunk", r.data.len()).into()) }
}

/// Only the blocks, one section after the other.
pub fn containers(data: &[u8], count: usize) -> Result<Vec<Blocks>> {
    let mut r = Reader::new(data);
    (0..count).map(|_| container(&mut r, 4, block_bits())).collect()
}

/// The biomes of a column, by section.
pub fn biomes(data: &[u8], count: usize, biome_count: usize) -> Result<Vec<Blocks>> {
    let mut r = Reader::new(data);
    let bits = bits_for(biome_count);
    (0..count).map(|_| biome_container(&mut r, bits)).collect()
}

fn put(packet: Writer, values: &Blocks, min_bits: u32) -> Writer {
    let pack = |packet: Writer, bits: u32, value: &dyn Fn(usize) -> u16| {
        let each = 64 / bits as usize;
        (0..4096_usize.div_ceil(each)).fold(packet, |packet, long| {
            let places = long * each..((long + 1) * each).min(4096);
            packet.i64(places.rev().fold(0_u64, |all, i| all << bits | u64::from(value(i))) as i64)
        })
    };
    match values {
        Blocks::One(value) => packet.u8(0).var((*value).into()),
        Blocks::Few { palette, indices } => {
            let bits = bits_for(palette.len()).max(min_bits);
            let packet = palette.iter().fold(packet.u8(bits as u8).var(palette.len() as i32), |p, v| p.var((*v).into()));
            pack(packet, bits, &|i| indices[i].into())
        }
        Blocks::Many(values) => pack(packet.u8(block_bits() as u8), block_bits(), &|i| values[i]),
    }
}

/// The packet that brings a whole chunk, without block entities.
// shortcut: says that no block is a fluid, which only decides about random ticks in Minecraft's own client.
pub fn show(pos: [i32; 2], chunk: &Chunk) -> Writer {
    let blocks = chunk.sections.iter().fold(Writer(Vec::with_capacity(1 << 15)), |data, section| {
        let filled = (0..4096).filter(|&i| section.blocks.get(i) != frost_world::AIR).count();
        put(put(data.i16(filled as i16).i16(0), &section.blocks, 4), &section.biomes, 1)
    });
    let packet = Writer::packet(47).raw(&pos[0].to_be_bytes()).raw(&pos[1].to_be_bytes());
    let packet = packet.var(0).bytes(&blocks.0).var(0);
    let below = std::iter::once(&Light::Dark);
    let sky: Vec<_> = below.clone().chain(chunk.sections.iter().map(|s| &s.sky)).chain([&chunk.sky_above]).collect();
    let block: Vec<_> = below.chain(chunk.sections.iter().map(|s| &s.block_light)).chain([&Light::Dark]).collect();
    let mask = |of: &[&Light], dark: bool| {
        let mut bytes = vec![0; of.len().div_ceil(8)];
        let these = of.iter().enumerate().filter(|(_, l)| (***l == Light::Dark) == dark);
        these.for_each(|(i, _)| bytes[i / 8] |= 1 << (i % 8));
        bytes
    };
    let packet = [mask(&sky, false), mask(&block, false), mask(&sky, true), mask(&block, true)]
        .iter()
        .fold(packet, |packet, mask| packet.bytes(mask));
    [sky, block].iter().fold(packet, |packet, all| {
        let lit = all.iter().filter(|l| ***l != Light::Dark);
        lit.clone().fold(packet.var(lit.count() as i32), |packet, light| match light {
            Light::Values(values) => packet.bytes(&values[..]),
            _ => packet.bytes(&[0xFF; 2048]),
        })
    })
}

/// Light by section, starting one below the world. `None` means unchanged.
#[derive(Debug, Default)]
pub struct LightUpdate {
    pub sky: Vec<Option<Light>>,
    pub block: Vec<Option<Light>>,
}

/// Which sections a list of light is for, the lowest first. In long numbers before 26.3.
fn mask(r: &mut Reader, longs: bool) -> Result<Vec<u8>> {
    if !longs {
        return Ok(r.bytes()?.to_vec());
    }
    let count = r.count()?;
    Ok(r.take(count * 8)?.chunks(8).flat_map(|long| long.iter().rev().copied()).collect())
}

pub fn light(r: &mut Reader, section_count: usize) -> Result<LightUpdate> {
    let mut mask = || mask(r, before(V26_3));
    let [sky, block, empty_sky, empty_block] = [mask()?, mask()?, mask()?, mask()?];
    let bit = |mask: &[u8], i: usize| mask.get(i / 8).is_some_and(|b| b >> (i % 8) & 1 != 0);
    let mut read = |mask: &[u8], empty: &[u8]| -> Result<Vec<Option<Light>>> {
        let arrays = r.list(Reader::bytes)?;
        let mut arrays = arrays.into_iter();
        (0..section_count + 2)
            .map(|i| {
                if bit(mask, i) {
                    let values = arrays.next().ok_or("missing light")?;
                    let values: [u8; 2048] = values.try_into().map_err(|_| "light of a wrong size")?;
                    Ok(Some(if values == [0xFF; 2048] { Light::Full } else { Light::Values(Arc::new(values)) }))
                } else {
                    Ok(bit(empty, i).then_some(Light::Dark))
                }
            })
            .collect()
    };
    Ok(LightUpdate { sky: read(&sky, &empty_sky)?, block: read(&block, &empty_block)? })
}

impl LightUpdate {
    /// Sections it says nothing about keep what they have. Returns those whose light is another one now.
    pub fn apply(self, chunk: &mut Chunk) -> Vec<usize> {
        let mut changed = Vec::new();
        let count = chunk.sections.len();
        let mut put = |old: &mut Light, new: Light, section: usize| {
            if *old != new {
                *old = new;
                changed.push(section);
            }
        };
        if let Some(Some(light)) = self.sky.get(count + 1) {
            put(&mut chunk.sky_above, light.clone(), count);
        }
        let light = self.sky.into_iter().skip(1).zip(self.block.into_iter().skip(1));
        for (i, (section, (sky, block))) in chunk.sections.iter_mut().zip(light).enumerate() {
            if sky.as_ref().is_some_and(|l| *l != section.sky) || block.as_ref().is_some_and(|l| *l != section.block_light) {
                let section = Arc::make_mut(section);
                sky.into_iter().for_each(|l| put(&mut section.sky, l, i));
                block.into_iter().for_each(|l| put(&mut section.block_light, l, i));
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buf::Writer;

    /// A section whose bottom layer is `state` and whose rest is air, with one biome.
    fn section(state: i32) -> Vec<u8> {
        let mut w = Writer(vec![0; 4]).u8(4).var(2).var(0).var(state);
        for i in 0..256 {
            w = w.i64(if i < 16 { 0x1111_1111_1111_1111 } else { 0 });
        }
        w.u8(0).var(3).0
    }

    #[test]
    fn light_that_is_the_same_changes_nothing() {
        let mut chunk = Chunk { sections: vec![Arc::default(); 3], ..Chunk::default() };
        let light = || LightUpdate {
            sky: vec![None, None, Some(Light::Full), None, Some(Light::Dark)],
            block: vec![None, Some(Light::Dark), None, None, None],
        };
        assert_eq!(light().apply(&mut chunk), [1]);
        assert!(light().apply(&mut chunk).is_empty());
    }

    #[test]
    fn older_light_masks_are_long_numbers() {
        let data = [&[1][..], &0x0007_8F80_u64.to_be_bytes()].concat();
        assert_eq!(mask(&mut Reader::new(&data), true).unwrap()[..4], [0x80, 0x8F, 0x07, 0]);
        assert_eq!(mask(&mut Reader::new(&[2, 0x80, 0x8F]), false).unwrap(), [0x80, 0x8F]);
    }

    #[test]
    fn older_biomes_fill_cubes() {
        // Two biomes: the first cube has the second one.
        let data = [&[1, 2, 5, 9][..], &1_u64.to_be_bytes()].concat();
        let biomes = coarse(&mut Reader::new(&data), 7).unwrap();
        assert_eq!([0, 3, 3 << 4, 3 << 8].map(|i| biomes.get(i)), [9; 4]);
        assert_eq!([4, 4 << 4, 4 << 8].map(|i| biomes.get(i)), [5; 3]);
        // Without a palette.
        let data = [&[4][..], &[[0x33; 8]; 4].concat()].concat();
        assert_eq!(coarse(&mut Reader::new(&data), 4).unwrap().get(4095), 3);
    }

    #[test]
    fn a_shown_chunk_is_read_as_it_was() {
        let mut chunk = Chunk { sections: vec![Arc::default(); 3], sky_above: Light::Full };
        let first = Arc::make_mut(&mut chunk.sections[0]);
        (0..4096).for_each(|i| first.blocks.set(i, (i % 900) as u16));
        first.block_light = Light::Values(Arc::new([0x31; 2048]));
        let second = Arc::make_mut(&mut chunk.sections[1]);
        (0..4096).for_each(|i| second.blocks.set(i, (i / 5 % 21 * 1700) as u16));
        (0..4096).for_each(|i| second.biomes.set(i, (i % 3) as u16));
        second.sky = Light::Full;
        let packet = show([-3, 7], &chunk).0;
        let mut r = Reader::new(&packet[9..]);
        assert_eq!(r.var(), Ok(0));
        let mut read = sections(r.bytes().unwrap(), 3, 66).unwrap();
        assert_eq!(r.var(), Ok(0));
        let light = super::light(&mut r, 3).unwrap();
        assert!(r.data.is_empty());
        let mut read = Chunk { sections: read.drain(..).map(Arc::new).collect(), sky_above: Light::Dark };
        light.apply(&mut read);
        assert_eq!(format!("{:?}", read.sky_above), format!("{:?}", chunk.sky_above));
        for (a, b) in read.sections.iter().zip(&chunk.sections) {
            assert!((0..4096).all(|i| a.blocks.get(i) == b.blocks.get(i) && a.biomes.get(i) == b.biomes.get(i)));
            assert!(a.sky == b.sky && a.block_light == b.block_light);
        }
    }

    #[test]
    fn reads_a_palette_and_refuses_what_is_outside_it() {
        let data = [section(9), section(40000)].concat();
        let sections = sections(&data, 2, 66).unwrap();
        assert_eq!(sections[1].blocks.get(Blocks::index(15, 0, 15)), 40000);
        assert_eq!(sections[1].blocks.get(Blocks::index(0, 1, 0)), 0);
        assert_eq!(sections[0].biomes.get(4095), 3);
        assert!(super::sections(&data, 1, 66).is_err());
        // Biomes without a palette, on a server that has only one.
        assert!(biomes(&[9], 1, 1).is_err());
        let mut broken = section(9);
        broken[9] = 2;
        assert!(super::sections(&broken, 1, 66).is_err());
    }
}
