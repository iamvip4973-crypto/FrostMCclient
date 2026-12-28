//! Compares the shapes of trees with those that Minecraft has put on a flat world, 16 of each kind in a row, 24 blocks apart:
//! `grow_shapes <client.jar> <facts folder> <folder with region files> <file with names>`.
//! For each height it says how many blocks there are in the mean, and how far they reach.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use frost_net::Nbt;
use frost_server::facts::Facts;
use frost_server::land::rules::Rules;
use frost_server::play::Works;
use frost_server::region::Region;

const GROUND: i32 = -60;

/// By height and kind (wood or the rest): how many, and the largest distance.
#[derive(Default)]
struct Shape(BTreeMap<(i32, bool), (f32, i32)>, f32);

impl Shape {
    fn add(&mut self, [x, y, z]: [i32; 3], name: &str) {
        if name == "air" || y < 0 || name == "short_grass" {
            return;
        }
        let wood = name.ends_with("log") || name.ends_with("stem") || name.ends_with("roots");
        let one = self.0.entry((y, wood)).or_default();
        *one = (one.0 + 1.0, one.1.max(x.abs()).max(z.abs()));
    }

    fn text(&self, height: i32) -> String {
        let part =
            |wood| self.0.get(&(height, wood)).map_or(String::new(), |(n, far)| format!("{:.1}/{far}", n / self.1.max(1.0)));
        format!("{:>8} {:>8}", part(true), part(false))
    }
}

fn block(chunk: &Nbt, [x, y, z]: [i32; 3]) -> Option<String> {
    let section = chunk.get("sections")?.list().iter().find(|s| s.get("Y").and_then(Nbt::int) == Some((y >> 4).into()))?;
    let part = section.get("block_states")?;
    let palette = part.get("palette")?.list();
    let bits = (usize::BITS - (palette.len() - 1).leading_zeros()).max(4) as usize;
    let i = ((y & 15) << 8 | (z & 15) << 4 | (x & 15)) as usize;
    let index = match part.get("data") {
        Some(Nbt::Longs(data)) => (data[i / (64 / bits)] as u64 >> (i % (64 / bits) * bits)) as usize & ((1 << bits) - 1),
        _ => 0,
    };
    let s = &palette[index];
    let name = s.str().or_else(|| s.get("")?.str()).or_else(|| s.get("id")?.str())?;
    Some(name.trim_start_matches("minecraft:").split('[').next()?.to_owned())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rules = Rules::open(Path::new(&args[0])).unwrap();
    let data = Path::new(&args[1]);
    let climate = serde_json::from_str(&std::fs::read_to_string(data.join("climate.json")).unwrap()).unwrap();
    let facts = Arc::new(Facts::new(&rules, data).unwrap());
    let works = Works::new(&rules, Arc::clone(&facts), &climate, 1, "none".into()).unwrap();
    let mut known: BTreeMap<[i32; 2], Option<Nbt>> = BTreeMap::new();
    for (row, name) in std::fs::read_to_string(&args[3]).unwrap().lines().enumerate() {
        let mut shapes = [Shape::default(), Shape::default()];
        for i in 0..64 {
            let blocks = works.grower.sample(&rules, name, i).unwrap();
            shapes[0].1 += f32::from(u8::from(!blocks.is_empty()));
            blocks.iter().for_each(|(p, s)| shapes[0].add(*p, &facts.table.block(*s).name));
        }
        for i in 0..16 {
            let mut any = false;
            let foot = [i * 24 + 12, GROUND, row as i32 * 24 + 12];
            for k in 0..24 * 24 * 48 {
                let by = [k % 24 - 12, k / 576, k / 24 % 24 - 12];
                let at: [i32; 3] = std::array::from_fn(|i| foot[i] + by[i]);
                let pos = [at[0] >> 4, at[2] >> 4];
                let chunk = known.entry(pos).or_insert_with(|| Region::open(Path::new(&args[2]), pos)?.chunk(pos).unwrap());
                let name = chunk.as_ref().and_then(|c| block(c, at)).unwrap_or("air".into());
                any |= name != "air";
                shapes[1].add(by, &name);
            }
            shapes[1].1 += f32::from(u8::from(any));
        }
        let [ours, theirs] = &shapes;
        println!("{name}: {} of 64 and {} of 16 grew. Height, Frost's wood and leaves, Minecraft's", ours.1, theirs.1);
        let top = shapes.iter().filter_map(|s| s.0.keys().map(|k| k.0).max()).max().unwrap_or(0);
        for y in (0..=top).rev() {
            println!("{y:4} {}  | {}", ours.text(y), theirs.text(y));
        }
    }
}
