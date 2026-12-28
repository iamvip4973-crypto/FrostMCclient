//! Compares the land with a world that Minecraft has made:
//! `land_check <client.jar> <climate.json> <folder with region files> <seed> [most chunks]`.
//! It only looks at chunks in which Minecraft had not yet planted anything.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use frost_net::Nbt;
use frost_server::land::maker::{Given, Maker};
use frost_server::land::rules::Rules;
use frost_server::region::Region;

/// The names in a part of a section, each `count` times.
fn names<'a>(part: &'a Nbt, count: usize, least: usize) -> Option<Vec<&'a str>> {
    let name = |s: &'a Nbt| s.str().or_else(|| s.get("")?.str()).or_else(|| s.get("id")?.str());
    let names: Vec<&str> = part.get("palette")?.list().iter().filter_map(name).collect();
    let Some(Nbt::Longs(data)) = part.get("data") else { return Some(vec![names[0]; count]) };
    let bits = (usize::BITS - (names.len() - 1).leading_zeros()).max(least as u32) as usize;
    let each = 64 / bits;
    Some((0..count).map(|i| names[(data[i / each] as u64 >> (i % each * bits)) as usize & ((1 << bits) - 1)]).collect())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rules = Rules::open(Path::new(&args[0])).unwrap();
    let climate = serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap()).unwrap();
    let maker = Maker::new(&rules, &climate, args[3].parse().unwrap()).unwrap();
    let most: usize = args.get(4).map_or(usize::MAX, |m| m.parse().unwrap());
    let mut memory = maker.memory();
    let mut wrong = BTreeMap::<(String, String), (u32, [i32; 3])>::new();
    let (mut chunks, mut exact, mut blocks_seen, mut biomes_seen, mut time) = (0, 0, 0u32, 0u32, Duration::ZERO);
    for region in std::fs::read_dir(&args[2]).unwrap() {
        let name = region.unwrap().file_name().into_string().unwrap();
        let at: Vec<i32> = name.split('.').filter_map(|p| p.parse().ok()).collect();
        let Some(file) = Region::open(Path::new(&args[2]), [at[0] * 32, at[1] * 32]) else { continue };
        for pos in (0..1024).map(|i| [at[0] * 32 + i % 32, at[1] * 32 + i / 32]) {
            let Some(chunk) = file.chunk(pos).unwrap() else { continue };
            if chunk.get("status").and_then(Nbt::str) != Some("minecraft:terrain") || chunks >= most {
                continue;
            }
            chunks += 1;
            let start = Instant::now();
            let land = maker.land(pos, &Given::default(), &mut memory);
            time += start.elapsed();
            let before: u32 = wrong.values().map(|w| w.0).sum();
            for section in chunk.get("sections").unwrap().list() {
                let bottom = section.get("Y").and_then(Nbt::int).unwrap() as i32 * 16;
                if bottom < maker.heights[0] || bottom >= maker.heights[1] {
                    continue;
                }
                let up = (bottom - maker.heights[0]) as usize;
                let mut check = |ours: &str, theirs: &str, place: [i32; 3]| {
                    let short =
                        |n: &str| n.strip_prefix("minecraft:").unwrap_or(n).split('[').next().unwrap_or_default().to_owned();
                    if short(ours) != short(theirs) {
                        wrong.entry((short(ours), short(theirs))).or_insert((0, place)).0 += 1;
                    }
                };
                for (i, theirs) in names(section.get("block_states").unwrap(), 4096, 4).unwrap().into_iter().enumerate() {
                    let ours = &maker.materials.blocks[usize::from(land.blocks[up * 256 + i])];
                    let i = i as i32;
                    check(ours, theirs, [pos[0] * 16 + (i & 15), bottom + (i >> 8), pos[1] * 16 + (i >> 4 & 15)]);
                    blocks_seen += 1;
                }
                for (i, theirs) in names(section.get("biomes").unwrap(), 4096, 1).unwrap().into_iter().enumerate() {
                    let ours = format!("biome {}", maker.climates.names[usize::from(land.biomes[up * 256 + i])]);
                    let theirs = format!("biome {}", theirs.trim_start_matches("minecraft:"));
                    check(&ours, &theirs, [pos[0], bottom, pos[1]]);
                    biomes_seen += 1;
                }
            }
            exact += u32::from(before == wrong.values().map(|w| w.0).sum::<u32>());
        }
    }
    let mut wrong: Vec<_> = wrong.into_iter().collect();
    wrong.sort_by_key(|w| std::cmp::Reverse(w.1.0));
    let different: u32 = wrong.iter().map(|w| w.1.0).sum();
    println!("{chunks} chunks, {exact} exact, {blocks_seen} blocks and {biomes_seen} biomes, {different} different");
    println!("{:?} for each chunk", time / chunks.max(1) as u32);
    for ((ours, theirs), (count, place)) in wrong {
        println!("{count:7} {ours} instead of {theirs}, first at {place:?}");
    }
}
