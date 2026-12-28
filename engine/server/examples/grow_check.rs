//! Counts what grows, next to a world that Minecraft has made, and how long it takes:
//! `grow_check <client.jar> <facts folder> <folder with region files> <seed> [most chunks]`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use frost_net::Nbt;
use frost_server::facts::Facts;
use frost_server::land::rules::Rules;
use frost_server::play::Works;
use frost_server::region::Region;

type Counts = BTreeMap<String, [u32; 2]>;

/// Caves are compared by how much is open at each height.
fn is_open(name: &str) -> bool {
    ["air", "cave_air", "water", "lava"].contains(&name)
}

fn theirs(chunk: &Nbt, counts: &mut Counts) {
    for section in chunk.get("sections").unwrap().list() {
        let Some(part) = section.get("block_states") else { continue };
        let name = |s: &Nbt| s.str().or_else(|| s.get("")?.str()).or_else(|| s.get("id")?.str()).unwrap_or("").to_owned();
        let names: Vec<String> = part.get("palette").unwrap().list().iter().map(name).collect();
        let bits = (usize::BITS - (names.len() - 1).leading_zeros()).max(4) as usize;
        let Some(Nbt::Longs(data)) = part.get("data") else { continue };
        for i in 0..4096 {
            let each = 64 / bits;
            let name = &names[(data[i / each] as u64 >> (i % each * bits)) as usize & ((1 << bits) - 1)];
            let name = name.trim_start_matches("minecraft:").split('[').next().unwrap_or("");
            counts.entry(name.to_owned()).or_default()[1] += 1;
            if is_open(name) {
                let y = section.get("Y").and_then(Nbt::int).unwrap();
                counts.entry(format!("open from {:4}", y * 16)).or_default()[1] += 1;
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rules = Rules::open(Path::new(&args[0])).unwrap();
    let data = Path::new(&args[1]);
    let climate = serde_json::from_str(&std::fs::read_to_string(data.join("climate.json")).unwrap()).unwrap();
    let facts = Arc::new(Facts::new(&rules, data).unwrap());
    let start = Instant::now();
    let works = Works::new(&rules, Arc::clone(&facts), &climate, args[3].parse().unwrap(), "none".into()).unwrap();
    println!("ready after {:?}, unknown: {:?}", start.elapsed(), works.grower.unknown);
    let most: usize = args.get(4).map_or(usize::MAX, |m| m.parse().unwrap());
    let mut chunks = Vec::new();
    let mut counts = Counts::new();
    for region in std::fs::read_dir(&args[2]).unwrap() {
        let name = region.unwrap().file_name().into_string().unwrap();
        let at: Vec<i32> = name.split('.').filter_map(|p| p.parse().ok()).collect();
        let Some(file) = Region::open(Path::new(&args[2]), [at[0] * 32, at[1] * 32]) else { continue };
        for pos in (0..1024).map(|i| [at[0] * 32 + i % 32, at[1] * 32 + i / 32]) {
            let Some(chunk) = file.chunk(pos).unwrap() else { continue };
            if chunk.get("status").and_then(Nbt::str) == Some("minecraft:full") && chunks.len() < most {
                theirs(&chunk, &mut counts);
                chunks.push(pos);
            }
        }
    }
    let mut memory = works.memory();
    let start = Instant::now();
    let mut flows = 0;
    for pos in &chunks {
        let ((chunk, begins, _), _) = works.grown(*pos, &mut memory);
        flows += begins.len();
        for (number, section) in chunk.sections.iter().enumerate() {
            for i in 0..4096 {
                let name = &facts.table.block(section.blocks.get(i)).name;
                if is_open(name) {
                    counts.entry(format!("open from {:4}", number as i32 * 16 - 64)).or_default()[0] += 1;
                }
                match counts.get_mut(name) {
                    Some(count) => count[0] += 1,
                    None => drop(counts.insert(name.clone(), [1, 0])),
                }
            }
        }
    }
    let time = start.elapsed();
    // From another side, as when a player comes from there, it must be the same.
    let again = Works::new(&rules, Arc::clone(&facts), &climate, args[3].parse().unwrap(), "none".into()).unwrap();
    let blocks = |chunk: &frost_world::Chunk| -> Vec<u16> {
        chunk.sections.iter().flat_map(|s| (0..4096).map(|i| s.blocks.get(i))).collect()
    };
    for pos in chunks.iter().rev().take(50) {
        assert!(blocks(&works.grown(*pos, &mut memory).0.0) == blocks(&again.grown(*pos, &mut memory).0.0), "{pos:?} differs");
    }
    println!("{} chunks, {:?} each, {flows} blocks begin to flow", chunks.len(), time / chunks.len().max(1) as u32);
    println!("{:>9} {:>9}", "Frost", "Minecraft");
    for (name, [ours, theirs]) in counts {
        println!("{ours:9} {theirs:9} {name}");
    }
}
