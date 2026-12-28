//! Loads every block model and prints numbers: `bake <client.jar> <blocks.json> [state id ...]`.

use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start = Instant::now();
    let table = frost_world::BlockTable::parse(&std::fs::read_to_string(&args[1]).expect("blocks.json")).expect("blocks.json");
    println!("{} states in {:?}", table.states.len(), start.elapsed());
    let mut pack = frost_assets::Pack::open(args[0].as_ref(), &[]).expect("jar");
    let (models, sprites) = frost_assets::Models::load(&mut pack, &table);
    println!("{} layers, {} animations in {:?}", sprites.layers.len(), sprites.animations.len(), start.elapsed());
    let mut missing: Vec<_> = (0..table.states.len() as u16)
        .filter(|&s| table.state(s).has_model && models.quads(s, 0).next().is_none())
        .map(|s| table.block(s).name.as_str())
        .collect();
    missing.dedup();
    println!("without surfaces: {}", missing.join(" "));
    let broken =
        (0..table.states.len() as u16).filter(|&s| models.quads(s, 0).any(|q| q.layer == 0)).map(|s| &table.block(s).name);
    println!("without texture: {:?}", broken.collect::<std::collections::BTreeSet<_>>());
    for state in args[2..].iter().map(|s| s.parse().expect("state id")) {
        println!("{} {}", table.block(state).name, table.properties[usize::from(state)]);
        models.quads(state, 0).for_each(|q| println!("  {q:?}"));
    }
}
