//! What mods change inside of Minecraft, and what of it means something in Frost Native.
//!
//! `cargo run -p frost-resolver --example mixins -- a.jar b.jar`

use std::collections::BTreeMap;
use std::path::Path;

use frost_resolver::{Loader, Place, read_file, resolve};

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let mut mods = Vec::new();
    for file in &files {
        match read_file(Path::new(file), Loader::Fabric) {
            Ok(m) => mods.push(m),
            Err(error) => eprintln!("{file}: {error}"),
        }
    }
    for m in &mods {
        let drawing = m.changes.iter().filter(|c| c.is_drawing()).count();
        println!("{} {}: {} changes, {drawing} of them to the drawing of the world", m.name, m.version, m.changes.len());
        let mut kinds: BTreeMap<String, (usize, &str)> = BTreeMap::new();
        for change in &m.changes {
            let hook = change.kind.as_hook().unwrap_or("nothing: only inside of Minecraft's own classes");
            kinds.entry(format!("{:?}", change.kind)).or_insert((0, hook)).0 += 1;
        }
        kinds.iter().for_each(|(kind, (count, hook))| println!("  {count:5} {kind:15} on a function of Frost: {hook}"));
    }
    let place = Place { minecraft: "26.4.1".to_owned(), loader: Loader::Fabric, loader_version: None, native: true };
    for finding in resolve(&mods, &place) {
        println!("{:?}: {} {}", finding.level, finding.what, finding.help);
    }
}
