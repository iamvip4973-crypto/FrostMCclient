//! What stays when a world is closed, in the form in which Minecraft 26.4.1 saves its own.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use frost_net::{Item, Nbt};
use frost_world::{BlockTable, Blocks, Chunk, Section};

use crate::facts::{Facts, short};
use crate::region;

pub const DATA_VERSION: i64 = 5141;

fn text(value: &str) -> Nbt {
    Nbt::String(value.to_owned())
}

pub fn compound<'a>(entries: impl IntoIterator<Item = (&'a str, Nbt)>) -> Nbt {
    Nbt::Compound(entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
}

/// Numbers in as few bits as the largest needs, but at least `least`, none of them divided between two longs.
fn pack(values: impl Iterator<Item = usize>, count: usize, least: u32) -> Vec<i64> {
    let bits = (usize::BITS - (count - 1).leading_zeros()).max(least);
    let values: Vec<usize> = values.collect();
    let long = |part: &[usize]| part.iter().rev().fold(0_u64, |all, v| all << bits | *v as u64) as i64;
    values.chunks(64 / bits as usize).map(long).collect()
}

fn container(blocks: &Blocks, least: u32, name: impl Fn(u16) -> Nbt) -> Nbt {
    let (mut palette, mut slots) = (Vec::new(), HashMap::new());
    let slot = |i| {
        let value = blocks.get(i);
        *slots.entry(value).or_insert_with(|| {
            palette.push(name(value));
            palette.len() - 1
        })
    };
    let places: Vec<usize> = (0..4096).map(slot).collect();
    let data = if palette.len() > 1 { Nbt::Longs(pack(places.into_iter(), palette.len(), least)) } else { Nbt::End };
    compound([("palette", Nbt::List(palette)), ("data", data)])
}

fn contents(part: Option<&Nbt>, least: u32, number: impl Fn(&Nbt) -> Result<u16, String>) -> Result<Blocks, String> {
    let part = part.ok_or("a section without blocks or biomes")?;
    let palette = part.get("palette").map_or(&[][..], Nbt::list).iter().map(number).collect::<Result<Vec<_>, _>>()?;
    let first = *palette.first().ok_or("a section without a palette")?;
    let mut blocks = Blocks::One(first);
    if let Some(Nbt::Longs(data)) = part.get("data") {
        let bits = (usize::BITS - (palette.len() - 1).leading_zeros()).max(least) as usize;
        for i in 0..4096 {
            let long = *data.get(i / (64 / bits)).ok_or("a section that is cut off")? as u64;
            let slot = long >> (i % (64 / bits) * bits) & ((1 << bits) - 1);
            blocks.set(i, *palette.get(slot as usize).ok_or("a block outside of the palette")?);
        }
    }
    Ok(blocks)
}

/// The usual state only by its name, others with all of their properties.
fn block(table: &BlockTable, state: u16) -> Nbt {
    let kind = table.block(state);
    let name = text(&format!("minecraft:{}", kind.name));
    if kind.usual == state {
        return name;
    }
    let pairs = table.properties[usize::from(state)].split(',').filter_map(|p| p.split_once('='));
    let properties = pairs.map(|(key, value)| (key.to_owned(), text(value))).collect();
    compound([("id", name), ("properties", Nbt::Compound(properties))])
}

pub fn state(table: &BlockTable, block: &Nbt) -> Result<u16, String> {
    // Where a list has both forms, the short one is within a compound without a name.
    let block = block.get("").unwrap_or(block);
    let name = block.str().or_else(|| block.get("id")?.str()).ok_or("a block without a name")?;
    let mut properties = Vec::new();
    if let Some(Nbt::Compound(all)) = block.get("properties") {
        properties.extend(all.iter().filter_map(|(key, value)| Some(format!("{key}={}", value.str()?))));
    }
    table.read_state(&format!("{name}[{}]", properties.join(","))).ok_or_else(|| format!("the unknown block {name}"))
}

/// Something that a block will do after some ticks.
#[derive(Debug, PartialEq)]
pub struct Tick {
    pub pos: [i32; 3],
    pub left: i64,
    pub fluid: bool,
    /// Of the block or the fluid.
    pub name: String,
}

/// Without its light, which is worked out again.
pub fn chunk([x, z]: [i32; 2], chunk: &Chunk, ticks: &[Tick], boxes: Vec<Nbt>, bottom: i32, facts: &Facts, time: i64) -> Nbt {
    let waiting = |fluid: bool| {
        let these = ticks.iter().filter(|t| t.fluid == fluid);
        let one = |t: &Tick| {
            let [x, y, z] = t.pos.map(|v| Nbt::Int(v.into()));
            compound([
                ("i", Nbt::String(t.name.clone())),
                ("x", x),
                ("y", y),
                ("z", z),
                ("t", Nbt::Int(t.left)),
                ("p", Nbt::Int(0)),
            ])
        };
        Nbt::List(these.map(one).collect())
    };
    let biome = |id: u16| text(&format!("minecraft:{}", facts.name("worldgen/biome", id).unwrap_or("plains")));
    let section = |(i, section): (usize, &Arc<Section>)| {
        compound([
            ("Y", Nbt::Int(i64::from(bottom) + i as i64)),
            ("block_states", container(&section.blocks, 4, |state| block(&facts.table, state))),
            ("biomes", container(&section.biomes, 1, biome)),
        ])
    };
    compound([
        ("DataVersion", Nbt::Int(DATA_VERSION)),
        ("xPos", Nbt::Int(x.into())),
        ("yPos", Nbt::Int(bottom.into())),
        ("zPos", Nbt::Int(z.into())),
        ("status", text("minecraft:full")),
        ("LastUpdate", Nbt::Int(time)),
        ("InhabitedTime", Nbt::Int(0)),
        ("isLightOn", Nbt::Int(0)),
        ("sections", Nbt::List(chunk.sections.iter().enumerate().map(section).collect())),
        ("block_entities", Nbt::List(boxes)),
        ("block_ticks", waiting(false)),
        ("fluid_ticks", waiting(true)),
        ("structures", compound([("References", compound([])), ("starts", compound([]))])),
    ])
}

pub fn read_chunk(nbt: &Nbt, bottom: i32, count: usize, facts: &Facts) -> Result<Chunk, String> {
    let mut chunk = Chunk { sections: vec![Arc::default(); count], ..Chunk::default() };
    for section in nbt.get("sections").ok_or("a chunk without sections")?.list() {
        let y = section.get("Y").and_then(Nbt::int).ok_or("a section without a height")? - i64::from(bottom);
        let Some(place) = usize::try_from(y).ok().and_then(|y| chunk.sections.get_mut(y)) else { continue };
        let biome = |name: &Nbt| {
            let id = name.str().and_then(|n| facts.number("worldgen/biome", n));
            id.map(|id| id as u16).ok_or_else(|| format!("the unknown biome {name:?}"))
        };
        *place = Arc::new(Section {
            blocks: contents(section.get("block_states"), 4, |b| state(&facts.table, b))?,
            biomes: contents(section.get("biomes"), 1, biome)?,
            ..Section::default()
        });
    }
    Ok(chunk)
}

pub fn read_ticks(nbt: &Nbt) -> Vec<Tick> {
    let read = |fluid: bool, tick: &Nbt| {
        let int = |key: &str| tick.get(key)?.int();
        let pos = [int("x")?, int("y")?, int("z")?].map(|v| v as i32);
        Some(Tick { pos, left: int("t")?.clamp(0, 1200), fluid, name: tick.get("i")?.str()?.to_owned() })
    };
    let all = [("block_ticks", false), ("fluid_ticks", true)];
    all.iter().flat_map(|(key, fluid)| nbt.get(key).map_or(&[][..], Nbt::list).iter().filter_map(|t| read(*fluid, t))).collect()
}

pub fn item(item: &Item, slot: usize, facts: &Facts) -> Nbt {
    // Under a name of our own, because these are the bytes of packets, not what Minecraft would write.
    let parts = item.parts().map(|(name, bytes)| (name.to_owned(), Nbt::Bytes(bytes.to_vec()))).collect();
    compound([
        ("Slot", Nbt::Int(slot as i64)),
        ("id", text(&format!("minecraft:{}", facts.name("item", item.id).unwrap_or("air")))),
        ("count", Nbt::Int(item.count.into())),
        ("frost_parts", Nbt::Compound(parts)),
        ("frost_lacks", Nbt::List(item.lacks().map(text).collect())),
    ])
}

pub fn read_item(nbt: &Nbt, facts: &Facts) -> Option<(usize, Item)> {
    let id = u16::try_from(facts.number("item", nbt.get("id")?.str()?)?).ok()?;
    let count = i32::try_from(nbt.get("count")?.int()?).ok()?.clamp(1, 99);
    let parts: Vec<(&str, Vec<u8>)> = match nbt.get("frost_parts") {
        Some(Nbt::Compound(parts)) => parts
            .iter()
            .filter_map(|(name, bytes)| if let Nbt::Bytes(b) = bytes { Some((name.as_str(), b.clone())) } else { None })
            .collect(),
        _ => Vec::new(),
    };
    let lacks: Vec<String> = nbt.get("frost_lacks")?.list().iter().filter_map(|l| l.str().map(str::to_owned)).collect();
    Some((usize::try_from(nbt.get("Slot")?.int()?).ok()?, Item::from_parts(id, count, &parts, &lacks)?))
}

/// One of the files with `gzip` around them. `Ok(None)` if there is none.
pub fn read(path: &Path) -> Result<Option<Nbt>, String> {
    let file = match std::fs::File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        other => other.map_err(|e| format!("{}: {e}", path.display()))?,
    };
    let mut bytes = Vec::new();
    GzDecoder::new(file).take(64 << 20).read_to_end(&mut bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Nbt::read_file(&bytes).map(Some).map_err(|e| format!("{}: {}", path.display(), e.0))
}

pub fn write(path: &Path, nbt: &Nbt) -> Result<(), String> {
    let mut bytes = Vec::new();
    nbt.write_file(&mut bytes);
    let mut packed = GzEncoder::new(Vec::new(), Compression::default());
    let packed = packed.write_all(&bytes).and_then(|()| packed.finish());
    packed.and_then(|packed| region::replace(path, &packed)).map_err(|e| format!("{}: {e}", path.display()))
}

/// What Minecraft notes about how the lands are made, so that it would go on with the same ones.
pub fn lands(seed: i64, buildings: bool) -> Nbt {
    let land = |kind: &str, generator: Nbt| compound([("type", text(kind)), ("generator", generator)]);
    let noise = |settings: &str, source: Nbt| {
        compound([("type", text("minecraft:noise")), ("settings", text(settings)), ("biome_source", source)])
    };
    let many = |preset: &str| compound([("type", text("minecraft:multi_noise")), ("preset", text(preset))]);
    let dimensions = [("overworld", many("minecraft:overworld")), ("nether", many("minecraft:nether"))];
    let [overworld, nether] = dimensions.map(|(name, source)| noise(&format!("minecraft:{name}"), source));
    let end = noise("minecraft:end", compound([("type", text("minecraft:the_end"))]));
    let data = compound([
        ("seed", Nbt::Int(seed)),
        ("generate_structures", Nbt::Int(buildings.into())),
        ("bonus_chest", Nbt::Int(0)),
        (
            "dimensions",
            compound([
                ("minecraft:overworld", land("minecraft:overworld", overworld)),
                ("minecraft:the_nether", land("minecraft:the_nether", nether)),
                ("minecraft:the_end", land("minecraft:the_end", end)),
            ]),
        ),
    ]);
    compound([("DataVersion", Nbt::Int(DATA_VERSION)), ("data", data)])
}

pub fn number(name: &str, of: &Nbt) -> Option<i64> {
    of.get(short(name)).or_else(|| of.get(name)).and_then(Nbt::int)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_saved_and_read_again() {
        let mut blocks = Blocks::One(7);
        (0..4096).for_each(|i| blocks.set(i, (i / 3 % 37) as u16));
        let saved = container(&blocks, 4, |v| Nbt::Int(v.into()));
        // Six bits for each of 37, ten of them in a long.
        assert!(matches!(saved.get("data"), Some(Nbt::Longs(l)) if l.len() == 410));
        let read = contents(Some(&saved), 4, |n| Ok(n.int().unwrap() as u16)).unwrap();
        assert!((0..4096).all(|i| read.get(i) == blocks.get(i)));
        let one = container(&Blocks::One(5), 1, |v| Nbt::Int(v.into()));
        assert!(matches!(contents(Some(&one), 1, |n| Ok(n.int().unwrap() as u16)), Ok(Blocks::One(5))));
        assert!(contents(None, 4, |_| Ok(0)).is_err());
        let tick = Tick { pos: [-5, 70, 3], left: 4, fluid: true, name: "minecraft:water".into() };
        let nbt = Nbt::Compound(vec![(
            "fluid_ticks".into(),
            Nbt::List(vec![compound([
                ("i", text(&tick.name)),
                ("x", Nbt::Int(-5)),
                ("y", Nbt::Int(70)),
                ("z", Nbt::Int(3)),
                ("t", Nbt::Int(4)),
            ])]),
        )]);
        assert_eq!(read_ticks(&nbt), [tick]);
    }
}
