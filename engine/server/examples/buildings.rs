//! Finds buildings of each kind and says what they are made of: `buildings <client.jar> <data> <seed> [reach in chunks] [set]`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use frost_server::facts::Facts;
use frost_server::land::rules::Rules;
use frost_server::play::Works;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rules = Rules::open(Path::new(&args[0])).unwrap();
    let data = Path::new(&args[1]);
    let facts = Arc::new(Facts::new(&rules, data).unwrap());
    let climate = serde_json::from_str(&std::fs::read_to_string(data.join("climate.json")).unwrap()).unwrap();
    let begin = Instant::now();
    let works = Works::new(&rules, Arc::clone(&facts), &climate, args[2].parse().unwrap(), "none".into()).unwrap();
    println!("everything read after {:?}", begin.elapsed());
    let reach = args.get(3).map_or(100, |r| r.parse().unwrap());
    // Another one, which makes the chunks in another order.
    let again = Works::new(&rules, Arc::clone(&facts), &climate, args[2].parse().unwrap(), "none".into()).unwrap();
    let (mut memory, mut fresh) = (works.memory(), again.memory());
    let mut failed = Vec::new();
    for name in works.builder.names().map(str::to_owned).collect::<Vec<_>>() {
        if args.get(4).is_some_and(|n| *n != name) {
            continue;
        }
        let begin = Instant::now();
        let mut all = works.find(&name, [0, 0], reach, &mut memory);
        println!("== {name}: {} within {reach} chunks, {:?}", all.len(), begin.elapsed());
        all.sort_by_key(|b| b[0][0].abs() + b[0][2].abs());
        all.iter().skip(1).take(5).for_each(|b| println!("   also {:?} to {:?}", b[0], b[1]));
        let Some([low, high]) = all.first() else {
            failed.push(name);
            continue;
        };
        println!("   {low:?} to {high:?}");
        let begin = Instant::now();
        let (mut blocks, mut chests, mut things, mut lives, mut count) = (BTreeMap::<&str, u32>::new(), 0, 0, BTreeMap::new(), 0);
        for (x, z) in (low[0] >> 4..=high[0] >> 4).flat_map(|x| (low[2] >> 4..=high[2] >> 4).map(move |z| (x, z))) {
            let ((chunk, _, boxes), own) = works.grown([x, z], &mut memory);
            if count % 16 == 0 {
                let ((other, _, there), _) = again.grown([x, z], &mut fresh);
                assert!(
                    chunk
                        .sections
                        .iter()
                        .zip(&other.sections)
                        .all(|(a, b)| (0..4096).all(|i| a.blocks.get(i) == b.blocks.get(i)))
                        && boxes == there
                );
            }
            count += 1;
            boxes.iter().take(if chests < 3 { 1 } else { 0 }).for_each(|b| println!("   a chest at {:?}", b.0));
            boxes
                .iter()
                .filter_map(|b| Some((b.0, b.1.cage.as_ref()?)))
                .for_each(|c| println!("   a cage at {:?}: {}", c.0, c.1.0));
            chests += boxes.iter().filter(|b| b.1.cage.is_none()).count();
            things += boxes.iter().flat_map(|b| &b.1.items).flatten().count();
            for one in &own {
                *lives.entry(one.get("id").and_then(|i| i.str()).unwrap_or("?").to_owned()).or_insert(0) += 1;
            }
            for section in &chunk.sections {
                (0..4096).for_each(|i| *blocks.entry(&facts.table.block(section.blocks.get(i)).name).or_insert(0) += 1);
            }
        }
        println!("   {count} chunks in {:?}, {chests} chests with {things} stacks, {lives:?}", begin.elapsed());
        let own = [
            "planks", "stairs", "path", "bricks", "bed", "door", "tiles", "wool", "copper", "lantern", "hay", "fence", "spawner",
        ];
        let mut own: Vec<_> = blocks.iter().filter(|b| own.iter().any(|o| b.0.contains(o))).collect();
        own.sort_by_key(|b| std::cmp::Reverse(*b.1));
        println!("   {:?}", own.iter().take(14).collect::<Vec<_>>());
    }
    println!("none found: {failed:?}");
}
