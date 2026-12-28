//! Buildings for which there is no plan in Minecraft's files, so Frost draws its own: mineshafts, desert pyramids, jungle
//! temples and huts in swamps. They look like the known ones and hold the same loot, but are not the same block by block.

use std::collections::HashMap;
use std::sync::Arc;

use frost_net::Nbt;
use frost_world::Fluid;
use serde_json::json;

use super::lone::{loot, text};
use super::plan::{Change, Plan, turned_place};
use super::{Builder, Cuboid, Layer, Part, Piece, cuboid, meets};
use crate::facts::Facts;
use crate::grow::{chance, upto};
use crate::land::random::Random;

/// A plan while it is drawn. What is drawn later takes the place of what was there.
struct Sketch<'a> {
    facts: &'a Facts,
    states: Vec<u16>,
    blocks: HashMap<[i32; 3], (u16, Option<Nbt>)>,
}

impl<'a> Sketch<'a> {
    fn new(facts: &'a Facts) -> Self {
        Self { facts, states: Vec::new(), blocks: HashMap::new() }
    }

    fn number(&mut self, block: &str) -> u16 {
        let state = self.facts.table.read_state(block).unwrap_or(0);
        let known = self.states.iter().position(|s| *s == state);
        known.unwrap_or_else(|| {
            self.states.push(state);
            self.states.len() - 1
        }) as u16
    }

    fn set(&mut self, at: [i32; 3], block: &str) {
        let number = self.number(block);
        self.blocks.insert(at, (number, None));
    }

    /// From one corner to another, both with it.
    fn fill(&mut self, from: [i32; 3], to: [i32; 3], block: &str) {
        let number = self.number(block);
        for y in from[1]..=to[1] {
            for z in from[2]..=to[2] {
                self.blocks.extend((from[0]..=to[0]).map(|x| ([x, y, z], (number, None))));
            }
        }
    }

    fn chest(&mut self, at: [i32; 3], facing: &str, table: &str) {
        let number = self.number(&format!("chest[facing={facing}]"));
        self.blocks.insert(at, (number, Some(loot(table))));
    }

    fn spawner(&mut self, at: [i32; 3], kind: &str) {
        let number = self.number("spawner");
        let entity = Nbt::Compound(vec![("entity".into(), Nbt::Compound(vec![text("id", kind)]))]);
        self.blocks.insert(at, (number, Some(Nbt::Compound(vec![("SpawnData".into(), entity)]))));
    }

    /// Always the same order, so that each chunk rolls the same numbers.
    fn plan(self, size: [i32; 3]) -> Plan {
        let mut blocks: Vec<_> = self.blocks.into_iter().map(|(at, (n, nbt))| (at, n, nbt.map(Box::new))).collect();
        blocks.sort_unstable_by_key(|b| b.0);
        Plan { size, palettes: vec![self.states], blocks, ..Plan::default() }
    }
}

/// A way out of a piece of a mineshaft: a place just outside at the height of the feet, and the turns towards there. Every
/// piece is entered in the north and goes on to the south before it is turned.
type Way = ([i32; 3], u8);

/// Size, where one comes in, what is there, what is laid below where there is no ground, and the ways out.
type Drawn<'a> = ([i32; 3], [i32; 3], Sketch<'a>, Sketch<'a>, Vec<Way>);

/// Turns towards the west and the east.
const LEFT: u8 = 1;
const RIGHT: u8 = 3;

impl Builder {
    /// Where the first room of a mineshaft is, and all that comes after it.
    pub(super) fn shafts(&self, mesa: bool, from: [i32; 3], random: &mut Random) -> Result<Vec<Piece>, String> {
        /// So far from the first room at most, and so many pieces.
        const FAR: i32 = 80;
        const MOST: usize = 130;
        let table = &self.facts.table;
        let wet: Vec<bool> = table.blocks.iter().map(|b| table.state(b.usual).fluid != Fluid::None).collect();
        let solid: Vec<bool> = table.blocks.iter().map(|b| b.name != "air").collect();
        let dry = Arc::new(vec![Change::Spare(wet)]);
        let floor = Arc::new(vec![Change::Spare(solid)]);
        let mut pieces: Vec<Piece> = Vec::new();
        let mut taken: Vec<Cuboid> = Vec::new();
        // Place, turns and how many pieces lead there.
        let mut open = vec![(from, random.below(4) as u8, 0)];
        while !open.is_empty() && pieces.len() < MOST {
            let (at, turns, depth) = open.remove(0);
            let (size, door, sketch, under, ways) = match (depth, random.below(10)) {
                (0, _) => self.room(random),
                (_, 0) => self.stairs(),
                (_, 1 | 2) => self.crossing(mesa),
                _ => self.corridor(mesa, random),
            };
            let shift = turned_place(door, size, turns);
            let corner: [i32; 3] = std::array::from_fn(|i| at[i] - shift[i]);
            let wide = super::plan::turned_size(size, turns);
            let own = cuboid(corner, wide);
            let far = (0..3).step_by(2).any(|i| own[0][i] < from[i] - FAR || own[1][i] > from[i] + FAR);
            if far || own[0][1] < self.heights[0] + 6 || taken.iter().any(|t| meets(t, &own)) {
                continue;
            }
            taken.push(own);
            let layer = |sketch: Sketch, airless, changes: &Arc<Vec<Change>>| Layer {
                plan: Arc::new(sketch.plan(size)),
                airless,
                changes: Arc::clone(changes),
            };
            let layers = vec![layer(under, true, &floor), layer(sketch, false, &dry)];
            pieces.push(Piece { part: Arc::new(Part::Layers(layers)), turns, size, corner, follows: false, floor: None });
            if depth < 8 {
                let to = |(to, more): Way| {
                    let to = turned_place(to, size, turns);
                    (std::array::from_fn(|i| corner[i] + to[i]), (turns + more) % 4, depth + 1)
                };
                open.extend(ways.into_iter().map(to));
            }
        }
        Ok(pieces)
    }

    fn room(&self, random: &mut Random) -> Drawn<'_> {
        let size = [7 + upto(random, 5), 5 + upto(random, 2), 7 + upto(random, 5)];
        let [w, h, l] = size;
        let mut sketch = Sketch::new(&self.facts);
        sketch.fill([0, 1, 0], [w - 1, h - 2, l - 1], "air");
        sketch.fill([1, h - 1, 1], [w - 2, h - 1, l - 2], "air");
        sketch.fill([0, 0, 0], [w - 1, 0, l - 1], "dirt");
        let mut aside = |long: i32| 1 + upto(random, long - 3);
        let ways = vec![([aside(w), 1, l], 0), ([aside(w), 1, -1], 2), ([w, 1, aside(l)], RIGHT), ([-1, 1, aside(l)], LEFT)];
        (size, [w / 2, 1, l / 2], sketch, Sketch::new(&self.facts), ways)
    }

    fn stairs(&self) -> Drawn<'_> {
        let mut sketch = Sketch::new(&self.facts);
        for z in 0..7 {
            let feet = 1 + (5 - z).max(0);
            sketch.fill([0, feet, z], [2, feet + 2, z], "air");
        }
        ([3, 9, 7], [1, 6, 0], sketch, Sketch::new(&self.facts), vec![([1, 1, 7], 0)])
    }

    fn crossing(&self, mesa: bool) -> Drawn<'_> {
        let planks = if mesa { "dark_oak_planks" } else { "oak_planks" };
        let (mut sketch, mut under) = (Sketch::new(&self.facts), Sketch::new(&self.facts));
        sketch.fill([0, 1, 0], [4, 3, 4], "air");
        for [x, z] in [[0, 0], [4, 0], [0, 4], [4, 4]] {
            sketch.fill([x, 1, z], [x, 3, z], planks);
        }
        under.fill([0, 0, 0], [4, 0, 4], planks);
        ([5, 4, 5], [2, 1, 0], sketch, under, vec![([2, 1, 5], 0), ([5, 1, 2], RIGHT), ([-1, 1, 2], LEFT)])
    }

    fn corridor(&self, mesa: bool, random: &mut Random) -> Drawn<'_> {
        let wood = if mesa { "dark_oak" } else { "oak" };
        let (planks, fence) = (format!("{wood}_planks"), format!("{wood}_fence"));
        let (mut sketch, mut under) = (Sketch::new(&self.facts), Sketch::new(&self.facts));
        let parts = 2 + upto(random, 2);
        let long = parts * 5;
        let rails = random.below(3) == 0;
        let spiders = !rails && random.below(23) == 0;
        sketch.fill([0, 1, 0], [2, 3, long - 1], "air");
        under.fill([0, 0, 0], [2, 0, long - 1], &planks);
        let mut ways = Vec::new();
        for part in 0..parts {
            let z = part * 5 + 2;
            // How dense the webs are.
            let web = if spiders { 0.6 } else { 0.05 };
            for (x, y, z) in (z - 2..z + 3).flat_map(|z| [(0, 3, z), (2, 3, z), (0, 2, z), (2, 2, z)]) {
                if chance(random, if y == 3 { web } else { web / 3.0 }) {
                    sketch.set([x, y, z], "cobweb");
                }
            }
            for x in [0, 2] {
                sketch.fill([x, 1, z], [x, 2, z], &fence);
                sketch.set([x, 3, z], &planks);
            }
            if random.below(4) > 0 {
                sketch.set([1, 3, z], &planks);
                for (side, facing) in [(-1, "north"), (1, "south")] {
                    if random.below(20) == 0 {
                        sketch.set([1, 3, z + side], &format!("wall_torch[facing={facing}]"));
                    }
                }
            }
            // shortcut: a chest instead of a minecart with one, until this server has minecarts.
            if random.below(25) == 0 {
                let (x, facing) = if random.below(2) == 0 { (0, "east") } else { (2, "west") };
                sketch.chest([x, 1, z + 1], facing, "abandoned_mineshaft");
            }
            if part > 0 && random.below(5) == 0 {
                ways.push(if random.below(2) == 0 { ([3, 1, z], RIGHT) } else { ([-1, 1, z], LEFT) });
            }
        }
        for z in (0..long).filter(|_| rails) {
            if chance(random, 0.7) {
                sketch.set([1, 1, z], "rail[shape=north_south]");
            }
        }
        if spiders {
            sketch.spawner([1, 1, long / 2], "cave_spider");
        }
        // It goes on straight, to one side or to both.
        match random.below(4) {
            0 | 1 => ways.push(([1, 1, long], 0)),
            2 => ways.push(([3, 1, long - 2], RIGHT)),
            _ => ways.extend([([3, 1, long - 2], RIGHT), ([-1, 1, long - 2], LEFT)]),
        }
        ([3, 4, long], [1, 1, 0], sketch, under, ways)
    }

    /// Its plan, and which of its layers is the ground.
    pub(super) fn pyramid(&self) -> (Plan, i32) {
        /// The floor of the hall, with the hidden chamber far below.
        const FLOOR: i32 = 15;
        let mut s = Sketch::new(&self.facts);
        // What stands on uneven sand needs a base.
        s.fill([0, FLOOR - 5, 0], [20, FLOOR, 20], "sandstone");
        for i in 0..10 {
            let (y, end) = (FLOOR + 1 + i, 20 - i);
            s.fill([i, y, i], [end, y, end], "sandstone");
            if i < 9 {
                s.fill([i + 1, y, i + 1], [end - 1, y, end - 1], "air");
            }
        }
        // Two towers beside the door in the north.
        for x in [0, 16] {
            s.fill([x, FLOOR + 1, 0], [x + 4, FLOOR + 9, 4], "sandstone");
            s.fill([x + 1, FLOOR + 1, 1], [x + 3, FLOOR + 8, 3], "air");
            s.fill([x + 1, FLOOR + 10, 1], [x + 3, FLOOR + 10, 3], "sandstone");
            s.set([x + 2, FLOOR + 10, 0], "sandstone_stairs[facing=south]");
            s.set([x + 2, FLOOR + 10, 4], "sandstone_stairs[facing=north]");
            s.set([x, FLOOR + 10, 2], "sandstone_stairs[facing=east]");
            s.set([x + 4, FLOOR + 10, 2], "sandstone_stairs[facing=west]");
            for y in [4, 6, 8] {
                s.set([x + 2, FLOOR + y, 0], if y == 6 { "cut_sandstone" } else { "orange_terracotta" });
            }
            let door = if x == 0 { 4 } else { 16 };
            s.fill([door, FLOOR + 1, 2], [door, FLOOR + 2, 2], "air");
        }
        s.fill([5, FLOOR + 1, 0], [15, FLOOR + 5, 3], "air");
        s.fill([8, FLOOR + 1, 0], [12, FLOOR + 5, 0], "cut_sandstone");
        s.fill([9, FLOOR + 1, 0], [11, FLOOR + 3, 3], "air");
        s.set([10, FLOOR + 5, 0], "chiseled_sandstone");
        for [x, z] in [[6, 6], [14, 6], [6, 14], [14, 14]] {
            s.fill([x, FLOOR + 1, z], [x, FLOOR + 4, z], "cut_sandstone");
        }
        // The sign on the floor. Digging in its middle leads down.
        for i in 1..=3 {
            for [x, z] in [[10 - i, 10], [10 + i, 10], [10, 10 - i], [10, 10 + i]] {
                s.set([x, FLOOR, z], "orange_terracotta");
            }
        }
        for [x, z] in [[9, 9], [11, 9], [9, 11], [11, 11]] {
            s.set([x, FLOOR, z], "orange_terracotta");
        }
        s.set([10, FLOOR, 10], "blue_terracotta");
        s.fill([7, 0, 7], [13, FLOOR - 1, 13], "sandstone");
        s.fill([9, 2, 9], [11, FLOOR - 1, 11], "air");
        s.fill([9, 0, 9], [11, 0, 11], "tnt");
        s.fill([9, 1, 9], [11, 1, 11], "cut_sandstone");
        for (chest, facing) in [([8, 2, 10], "east"), ([12, 2, 10], "west"), ([10, 2, 8], "south"), ([10, 2, 12], "north")] {
            s.set([chest[0], 3, chest[2]], "air");
            s.set([chest[0], 4, chest[2]], "chiseled_sandstone");
            s.chest(chest, facing, "desert_pyramid");
        }
        s.set([10, 2, 10], "stone_pressure_plate");
        (s.plan([21, FLOOR + 11, 21]), FLOOR)
    }

    pub(super) fn temple(&self) -> Result<(Plan, i32, Vec<Change>), String> {
        /// Its floor, above the cellar.
        const FLOOR: i32 = 5;
        // shortcut: without its traps and the riddle with the levers, until there is redstone.
        let mut s = Sketch::new(&self.facts);
        s.fill([0, 0, 0], [11, FLOOR + 5, 14], "cobblestone");
        s.fill([1, 1, 1], [10, FLOOR - 1, 13], "air");
        s.fill([1, FLOOR + 1, 1], [10, FLOOR + 4, 13], "air");
        s.fill([2, FLOOR + 6, 2], [9, FLOOR + 8, 12], "cobblestone");
        s.fill([3, FLOOR + 6, 3], [8, FLOOR + 7, 11], "air");
        s.fill([5, FLOOR + 1, 0], [6, FLOOR + 3, 0], "air");
        for x in [2, 4, 7, 9] {
            s.set([x, FLOOR + 3, 0], "air");
            s.set([x, FLOOR + 3, 14], "air");
        }
        for z in [3, 7, 11] {
            for x in [0, 11] {
                s.set([x, FLOOR + 3, z], "air");
            }
        }
        // Up to the roof at one side, down at the other.
        for i in 0..5 {
            s.fill([1, FLOOR + 1, 12 - i], [2, FLOOR + 1 + i, 12 - i], "cobblestone");
            s.fill([1, FLOOR + 1 + i, 12 - i], [2, FLOOR + 1 + i, 12 - i], "cobblestone_stairs[facing=north]");
            s.fill([1, FLOOR + 5, 12 - i], [2, FLOOR + 5, 12 - i], "air");
            s.fill([9, FLOOR - i, 12 - i], [10, FLOOR, 12 - i], "air");
            s.fill([9, FLOOR - i, 12 - i], [10, FLOOR - i, 12 - i], "cobblestone_stairs[facing=south]");
        }
        s.fill([3, FLOOR + 5, 7], [3, FLOOR + 5, 8], "air");
        s.fill([1, 1, 5], [7, FLOOR - 1, 5], "cobblestone");
        s.fill([7, 1, 5], [7, FLOOR - 1, 10], "cobblestone");
        s.chest([1, 1, 2], "east", "jungle_temple");
        s.chest([2, 1, 12], "north", "jungle_temple");
        let mossy = json!({"predicate_type": "random_block_match", "block": "cobblestone", "probability": 0.6});
        let rules = json!([{"input_predicate": mossy, "output_state": "mossy_cobblestone"}]);
        let change = Change::read(&self.facts, &json!({"processor_type": "rule", "rules": rules}))?;
        Ok((s.plan([12, FLOOR + 9, 15]), FLOOR, vec![change]))
    }

    pub(super) fn hut(&self) -> (Plan, i32) {
        /// Its feet reach into the water.
        const FLOOR: i32 = 6;
        let mut s = Sketch::new(&self.facts);
        for [x, z] in [[1, 2], [5, 2], [1, 7], [5, 7]] {
            s.fill([x, 0, z], [x, FLOOR + 3, z], "oak_log");
        }
        s.fill([1, FLOOR, 1], [5, FLOOR, 7], "spruce_planks");
        s.fill([1, FLOOR + 1, 2], [5, FLOOR + 3, 7], "spruce_planks");
        s.fill([2, FLOOR + 1, 3], [4, FLOOR + 3, 6], "air");
        for [x, z] in [[1, 2], [5, 2], [1, 7], [5, 7]] {
            s.fill([x, FLOOR + 1, z], [x, FLOOR + 3, z], "oak_log");
        }
        s.fill([0, FLOOR + 4, 1], [6, FLOOR + 4, 8], "spruce_planks");
        s.fill([0, FLOOR + 4, 0], [6, FLOOR + 4, 0], "spruce_stairs[facing=south]");
        s.fill([0, FLOOR + 4, 8], [6, FLOOR + 4, 8], "spruce_stairs[facing=north]");
        s.fill([3, FLOOR + 1, 2], [3, FLOOR + 2, 2], "air");
        for at in [[1, FLOOR + 2, 5], [5, FLOOR + 2, 5]] {
            s.set(at, "air");
        }
        s.set([1, FLOOR + 1, 1], "oak_fence");
        s.set([5, FLOOR + 1, 1], "oak_fence");
        s.set([2, FLOOR + 1, 6], "crafting_table");
        s.set([4, FLOOR + 1, 6], "cauldron");
        s.set([1, FLOOR + 2, 5], "potted_red_mushroom");
        let mut plan = s.plan([7, FLOOR + 5, 9]);
        let cat = Nbt::Compound(vec![text("id", "cat"), ("PersistenceRequired".into(), Nbt::Int(1))]);
        plan.lives.push(([3.5, f64::from(FLOOR + 1), 4.5], cat));
        (plan, FLOOR)
    }
}
