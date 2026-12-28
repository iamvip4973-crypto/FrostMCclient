//! What goes on by itself once a block has changed: water and lava flow, sand falls, and what has lost its support goes.

use std::collections::HashMap;

use frost_world::{ChunkMap, Fluid, flags};

use crate::circuit::Circuit;
use crate::facts::Facts;
use crate::place::{NAMES, Rules, UP, beside};
use crate::play::Store;

/// What holds a block. Names are those of tags.
#[derive(Clone, Copy, PartialEq)]
enum Stand {
    Free,
    /// A post under its middle is enough.
    Post,
    /// All of the top of the block below, or its bottom if it hangs.
    Floor,
    Ceiling,
    /// Something, no matter what.
    Some,
    /// Something that can be bumped into.
    Solid,
    /// The side of the block behind it, away from where it faces.
    Wall,
    SolidWall,
    /// `face` says where it is.
    Turned,
    Snow,
    Door,
    /// A block of this tag, or more of the same.
    On(&'static str),
    Cactus,
}

/// The things that grow only on some blocks, with the tag of these.
const GROWING: [(&str, &str); 32] = [
    ("dead_bush", "supports_dry_vegetation"),
    ("short_dry_grass", "supports_dry_vegetation"),
    ("tall_dry_grass", "supports_dry_vegetation"),
    ("red_shrub", "supports_dry_vegetation"),
    ("short_grass", "supports_vegetation"),
    ("tall_grass", "supports_vegetation"),
    ("fern", "supports_vegetation"),
    ("large_fern", "supports_vegetation"),
    ("bush", "supports_vegetation"),
    ("firefly_bush", "supports_vegetation"),
    ("sweet_berry_bush", "supports_vegetation"),
    ("pink_petals", "supports_vegetation"),
    ("wildflowers", "supports_vegetation"),
    ("sunflower", "supports_vegetation"),
    ("lilac", "supports_vegetation"),
    ("rose_bush", "supports_vegetation"),
    ("peony", "supports_vegetation"),
    ("wheat", "supports_crops"),
    ("carrots", "supports_crops"),
    ("potatoes", "supports_crops"),
    ("beetroots", "supports_crops"),
    ("torchflower_crop", "supports_crops"),
    ("pumpkin_stem", "supports_pumpkin_stem"),
    ("melon_stem", "supports_melon_stem"),
    ("sugar_cane", "supports_sugar_cane"),
    ("lily_pad", "supports_lily_pad"),
    ("nether_wart", "supports_nether_wart"),
    ("crimson_fungus", "supports_crimson_fungus"),
    ("warped_fungus", "supports_warped_fungus"),
    ("crimson_roots", "supports_crimson_roots"),
    ("warped_roots", "supports_warped_roots"),
    ("nether_sprouts", "supports_nether_sprouts"),
];

fn stand(facts: &Facts, name: &str) -> Stand {
    let ends = |all: &[&str]| all.iter().any(|end| name.ends_with(end));
    let is = |tag: &str| facts.tagged("block", tag, name);
    if let Some((_, tag)) = GROWING.iter().find(|g| g.0 == name) {
        return Stand::On(tag);
    }
    match name {
        "cactus" => Stand::Cactus,
        "snow" => Stand::Snow,
        "ladder" | "tripwire_hook" => Stand::Wall,
        "lever" => Stand::Turned,
        "redstone_wire" | "repeater" | "comparator" | "brown_mushroom" | "red_mushroom" | "seagrass" | "leaf_litter" => {
            Stand::Floor
        }
        "hanging_roots" | "spore_blossom" => Stand::Ceiling,
        "cake" => Stand::Solid,
        "moss_carpet" => Stand::Some,
        // They hang from other blocks, and the ways in which they do are their own.
        _ if ends(&["wall_hanging_sign", "_hanging_sign"]) => Stand::Free,
        _ if ends(&["wall_torch", "shelf_mushroom", "amethyst_cluster", "amethyst_bud", "coral_wall_fan"]) => Stand::Wall,
        _ if ends(&["_wall_sign", "_wall_banner"]) => Stand::SolidWall,
        _ if ends(&["_sign", "_banner"]) => Stand::Solid,
        _ if ends(&["torch", "lantern", "candle"]) && !name.starts_with("jack") && !name.starts_with("sea") => Stand::Post,
        _ if ends(&["_button"]) => Stand::Turned,
        _ if ends(&["_pressure_plate"]) => Stand::Post,
        _ if ends(&["_carpet"]) => Stand::Some,
        _ if is("doors") => Stand::Door,
        _ if is("rails") => Stand::Floor,
        _ if is("saplings") && name != "mangrove_propagule" => Stand::On("supports_vegetation"),
        _ if is("small_flowers") && name != "wither_rose" => Stand::On("supports_vegetation"),
        _ => Stand::Free,
    }
}

const WASHED: u8 = 1;
const FALLS: u8 = 2;
const POWDER: u8 = 4;

/// Facts that are asked for so often that looking for names each time would take too long. By number of a block.
pub struct Nature {
    kinds: Vec<u8>,
    stands: Vec<Stand>,
    /// States by `level`.
    water: [u16; 16],
    lava: [u16; 16],
    pub obsidian: u16,
    cobblestone: u16,
    stone: u16,
    basalt: u16,
    /// How far each state is from a log: 0 for logs, up to 7 for leaves and everything else.
    away: Vec<u8>,
    /// The same leaves, 0 to 7 blocks away.
    leaves: HashMap<u16, [u16; 8]>,
    pub circuit: Circuit,
}

/// Blocks as they are changed, with what was there before.
pub struct Edit<'a> {
    pub map: &'a mut ChunkMap,
    pub facts: &'a Facts,
    pub nature: &'a Nature,
    /// What is in chests and the like, for comparators.
    pub boxes: &'a HashMap<[i32; 3], Store>,
    pub done: Vec<([i32; 3], u16)>,
}

impl Nature {
    pub fn new(facts: &Facts) -> Self {
        let table = &facts.table;
        let kind = |block: &frost_world::Block| {
            let name = block.name.as_str();
            let is = |tag: &str| facts.tagged("block", tag, name);
            let powder = is("concrete_powders") || name.ends_with("_concrete_powder");
            let falls = powder || is("sand") || is("anvil") || ["gravel", "suspicious_gravel", "dragon_egg"].contains(&name);
            let washed = is("washed_away_by_fluids") && !is("blocks_fluid_flow");
            (u8::from(washed) * WASHED) | (u8::from(falls) * FALLS) | (u8::from(powder) * POWDER)
        };
        let levels = |name: &str| std::array::from_fn(|i| table.read_state(&format!("{name}[level={i}]")).unwrap_or(0));
        let state = |name: &str| table.read_state(name).unwrap_or(0);
        let tagged = |state: u16, tag: &str| facts.tagged("block", tag, &table.block(state).name);
        let distance = |s: u16| table.property(s, "distance").and_then(|d| d.parse().ok());
        let states = 0..table.states.len() as u16;
        let same = |s: u16| std::array::from_fn(|i| table.with(s, "distance", &i.to_string()));
        let leaves: HashMap<_, _> = states.clone().filter(|s| tagged(*s, "leaves")).map(|s| (s, same(s))).collect();
        let away = |s: u16| {
            if tagged(s, "prevents_nearby_leaf_decay") { 0 } else { distance(s).filter(|_| leaves.contains_key(&s)).unwrap_or(7) }
        };
        Self {
            away: states.map(away).collect(),
            leaves,
            circuit: Circuit::new(facts),
            kinds: table.blocks.iter().map(kind).collect(),
            stands: table.blocks.iter().map(|b| stand(facts, &b.name)).collect(),
            water: levels("water"),
            lava: levels("lava"),
            obsidian: state("obsidian"),
            cobblestone: state("cobblestone"),
            stone: state("stone"),
            basalt: state("basalt"),
        }
    }

    /// The source of a fluid.
    pub fn source(&self, fluid: Fluid) -> u16 {
        if fluid == Fluid::Lava { self.lava[0] } else { self.water[0] }
    }

    fn is_source(&self, facts: &Facts, state: u16) -> bool {
        let flowing = |all: &[u16; 16]| all[1..].contains(&state);
        facts.table.state(state).fluid != Fluid::None && !flowing(&self.water) && !flowing(&self.lava)
    }

    /// A block of nothing but water or lava that others can come from.
    pub fn is_spring(&self, state: u16) -> bool {
        state != 0 && (state == self.water[0] || state == self.lava[0])
    }

    /// Whether a block can be in this place, by what is around it.
    pub fn stands(&self, facts: &Facts, at: &dyn Fn([i32; 3]) -> Option<u16>, pos: [i32; 3], state: u16) -> bool {
        let table = &facts.table;
        let fluid = |s: u16| table.state(s).fluid;
        // What is not loaded holds everything.
        let holds = |side: usize, enough: &dyn Fn(u16) -> bool| at(beside(pos, side)).is_none_or(enough);
        let full = |side: usize| holds(side, &|s| table.is_full(s, side ^ 1));
        let solid = |s: u16| !table.collision(s).is_empty();
        let post = |side: usize| {
            holds(side, &|s| {
                let touches = |b: &frost_world::Aabb| if side == 0 { b[4] >= 1.0 } else { b[1] <= 0.0 };
                table
                    .collision(s)
                    .iter()
                    .any(|b| touches(b) && b[0] <= 0.4375 && b[2] <= 0.4375 && b[3] >= 0.5625 && b[5] >= 0.5625)
            })
        };
        let behind = || {
            let facing = table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f));
            facing.map_or(0, |f| f ^ 1)
        };
        let named = |s: u16| table.block(s).name.as_str();
        let own = named(state);
        // The upper half of a plant or a door stands on the lower one.
        let lower = |s: u16| named(s) == own && table.property(s, "half") == Some("lower");
        match (self.stands[usize::from(table.state(state).block)], table.property(state, "half")) {
            (Stand::Free, _) => true,
            (Stand::Door | Stand::On(_), Some("upper")) => holds(0, &lower),
            (Stand::Door, _) => full(0) && holds(UP, &|s| named(s) == own),
            (Stand::On(tag), half) => {
                let odd = |s: u16| match own {
                    "sugar_cane" => named(s) == own,
                    "lily_pad" => fluid(s) == Fluid::Water && self.is_source(facts, s),
                    _ => false,
                };
                let fits = |s: u16| facts.tagged("block", tag, named(s)) || odd(s);
                holds(0, &fits) && (half.is_none() || holds(UP, &|s| named(s) == own))
            }
            (Stand::Post, _) if table.property(state, "hanging") == Some("true") => post(UP),
            (Stand::Post, _) => post(0),
            (Stand::Floor, _) => full(0),
            (Stand::Ceiling, _) => full(UP),
            (Stand::Some, _) => holds(0, &|s| named(s) != "air"),
            (Stand::Solid, _) => holds(0, &solid),
            (Stand::Wall, _) => full(behind()),
            (Stand::SolidWall, _) => holds(behind(), &solid),
            (Stand::Turned, _) => match table.property(state, "face") {
                Some("floor") => full(0),
                Some("ceiling") => full(UP),
                _ => full(behind()),
            },
            (Stand::Snow, _) => holds(0, &|s| {
                let tagged = |tag| facts.tagged("block", tag, named(s));
                !tagged("cannot_support_snow_layer")
                    && (tagged("support_override_snow_layer") || table.is_full(s, UP) || table.property(s, "layers") == Some("8"))
            }),
            (Stand::Cactus, _) => {
                holds(0, &|s| named(s) == own || facts.tagged("block", "supports_cactus", named(s)))
                    && (2..6).all(|side| holds(side, &|s| !solid(s) && fluid(s) != Fluid::Lava))
            }
        }
    }
}

/// How many ticks a fluid needs for each block.
pub fn pace(fluid: Fluid) -> i64 {
    if fluid == Fluid::Lava { 30 } else { 5 }
}

impl Edit<'_> {
    fn at(&self, pos: [i32; 3]) -> Option<u16> {
        self.map.block(pos)
    }

    pub fn set(&mut self, pos: [i32; 3], state: u16) {
        if let Some(old) = self.map.set_block(pos, state).filter(|old| *old != state) {
            self.done.push((pos, old));
        }
    }

    pub fn apply(&mut self, changes: &[([i32; 3], u16)]) {
        changes.iter().for_each(|(pos, state)| self.set(*pos, *state));
    }

    fn kind(&self, state: u16) -> u8 {
        self.nature.kinds[usize::from(self.facts.table.state(state).block)]
    }

    pub fn fluid(&self, state: u16) -> Fluid {
        self.facts.table.state(state).fluid
    }

    /// 0 without this fluid, 8 for a source or a falling one.
    fn amount(&self, state: u16, fluid: Fluid) -> u8 {
        let state = self.facts.table.state(state);
        if state.fluid == fluid { state.fluid_amount } else { 0 }
    }

    fn is_source(&self, state: u16) -> bool {
        self.nature.is_source(self.facts, state)
    }

    /// Leaves know how far the next log is. With 7 they fall.
    pub fn count_distance(&mut self, pos: [i32; 3]) {
        let Some(state) = self.at(pos) else { return };
        let Some(same) = self.nature.leaves.get(&state) else { return };
        let away = |side: usize| self.at(beside(pos, side)).map_or(7, |s| self.nature.away[usize::from(s)]);
        let new = (0..6).map(away).min().unwrap_or(7) + 1;
        self.set(pos, same[usize::from(new.min(7))]);
    }

    pub fn falls(&self, state: u16) -> bool {
        self.kind(state) & FALLS != 0
    }

    /// Whether anything can happen to this block when one next to it changes.
    pub fn minds(&self, state: u16) -> bool {
        let block = usize::from(self.facts.table.state(state).block);
        self.nature.kinds[block] & FALLS != 0 || self.nature.stands[block] != Stand::Free || self.fluid(state) != Fluid::None
    }

    /// Nothing there that would hold a falling block.
    pub fn is_open(&self, pos: [i32; 3]) -> bool {
        self.at(pos).is_some_and(|s| self.facts.table.state(s).is(flags::REPLACEABLE) && self.facts.table.collision(s).is_empty())
    }

    // ---- Fluids

    /// Whether a fluid can go from one block to the one beside it, whatever is in there now.
    fn passes(&self, from: u16, to: u16, side: usize) -> bool {
        let table = &self.facts.table;
        self.kind(to) & WASHED != 0 && !table.is_full(from, side) && !table.is_full(to, side ^ 1)
    }

    /// Whether the fluid would fall from here.
    fn is_hole(&self, pos: [i32; 3], fluid: Fluid) -> bool {
        let (Some(here), Some(below)) = (self.at(pos), self.at(beside(pos, 0))) else { return false };
        !self.facts.table.is_full(here, 0) && (self.fluid(below) == fluid || self.passes(here, below, 0))
    }

    /// The level that a block without a source gets from those around it. `None` if nothing comes.
    fn level(&self, pos: [i32; 3], fluid: Fluid) -> Option<usize> {
        let here = self.at(pos)?;
        let table = &self.facts.table;
        if self.at(beside(pos, UP)).is_some_and(|above| self.amount(above, fluid) > 0 && !table.is_full(above, 0)) {
            return Some(8);
        }
        let (mut most, mut sources) = (0, 0);
        for side in 2..6 {
            let Some(there) = self.at(beside(pos, side)) else { continue };
            if table.is_full(there, side ^ 1) || table.is_full(here, side) {
                continue;
            }
            most = most.max(self.amount(there, fluid));
            sources += u8::from(self.amount(there, fluid) > 0 && self.is_source(there));
        }
        if fluid == Fluid::Water && sources >= 2 {
            let below = self.at(beside(pos, 0)).unwrap_or(0);
            if table.is_full(below, UP) || (self.amount(below, fluid) > 0 && self.is_source(below)) {
                return Some(0);
            }
        }
        let less = most.saturating_sub(if fluid == Fluid::Lava { 2 } else { 1 });
        (less > 0).then(|| usize::from(8 - less))
    }

    fn fill(&mut self, pos: [i32; 3], fluid: Fluid, level: usize) {
        let states = if fluid == Fluid::Lava { &self.nature.lava } else { &self.nature.water };
        self.set(pos, states[level]);
    }

    /// One step of the fluid in a block: it becomes more or less, and goes on to others.
    pub fn flow(&mut self, pos: [i32; 3]) {
        let Some(mut here) = self.at(pos) else { return };
        let fluid = self.fluid(here);
        if fluid == Fluid::None {
            return;
        }
        if !self.is_source(here) {
            match self.level(pos, fluid) {
                Some(level) => self.fill(pos, fluid, level),
                None => return self.set(pos, 0),
            }
            here = self.at(pos).unwrap_or(0);
        }
        let below = beside(pos, 0);
        if let Some(there) = self.at(below)
            && self.passes(here, there, 0)
            && !(self.amount(there, fluid) > 0 && self.is_source(there))
        {
            if fluid == Fluid::Lava && self.fluid(there) == Fluid::Water {
                return self.set(below, self.nature.stone);
            }
            if self.fluid(there) == Fluid::None || self.fluid(there) == fluid {
                self.fill(below, fluid, 8);
            }
            let sources = (2..6)
                .filter(|s| self.at(beside(pos, *s)).is_some_and(|there| self.amount(there, fluid) > 0 && self.is_source(there)));
            if sources.count() < 3 {
                return;
            }
        } else if !self.is_source(here) && self.is_hole(pos, fluid) {
            return;
        }
        let less = if fluid == Fluid::Lava { 2 } else { 1 };
        if self.amount(here, fluid) <= less {
            return;
        }
        let open: Vec<_> = (2..6).filter(|side| self.enters(pos, *side, fluid)).collect();
        // Only towards the nearest edge, if there is one near.
        let far = |side: &usize| self.way_to_hole(beside(pos, *side), side ^ 1, fluid, if less == 2 { 1 } else { 3 });
        let ways: Vec<_> = open.iter().map(far).collect();
        let nearest = ways.iter().copied().min().unwrap_or(u32::MAX);
        for (side, _) in open.into_iter().zip(ways).filter(|w| w.1 == nearest) {
            let to = beside(pos, side);
            let there = self.at(to).unwrap_or(0);
            if let Some(level) = self.level(to, fluid)
                && (level == 0 || level == 8 || usize::from(self.amount(there, fluid)) < 8 - level)
            {
                self.fill(to, fluid, level);
            }
        }
    }

    fn enters(&self, pos: [i32; 3], side: usize, fluid: Fluid) -> bool {
        let (Some(here), Some(there)) = (self.at(pos), self.at(beside(pos, side))) else { return false };
        let own = self.fluid(there);
        self.passes(here, there, side) && (own == Fluid::None || own == fluid && !self.is_source(there))
    }

    /// Steps to the nearest place where the fluid would fall, without going back.
    fn way_to_hole(&self, pos: [i32; 3], back: usize, fluid: Fluid, more: u32) -> u32 {
        if self.is_hole(pos, fluid) {
            return 0;
        }
        if more == 0 {
            return u32::MAX;
        }
        let ways = (2..6).filter(|side| *side != back && self.enters(pos, *side, fluid));
        ways.map(|side| self.way_to_hole(beside(pos, side), side ^ 1, fluid, more - 1).saturating_add(1))
            .min()
            .unwrap_or(u32::MAX)
    }

    // ---- Everything else

    /// What a block does at once when one next to it changed. Falling and flowing take time and are not done here.
    pub fn settle(&mut self, pos: [i32; 3]) {
        let Some(here) = self.at(pos) else { return };
        let beside_it = |this: &Self, sides: std::ops::Range<usize>, fluid: Fluid| {
            sides.into_iter().any(|s| this.at(beside(pos, s)).is_some_and(|there| this.fluid(there) == fluid))
        };
        if self.fluid(here) == Fluid::Lava && self.kind(here) & WASHED != 0 {
            let name = |pos| self.at(pos).map_or("", |s| self.facts.table.block(s).name.as_str());
            if beside_it(self, 1..6, Fluid::Water) {
                let hard = if self.is_source(here) { self.nature.obsidian } else { self.nature.cobblestone };
                self.set(pos, hard);
            } else if name(beside(pos, 0)) == "soul_soil" && (1..6).any(|s| name(beside(pos, s)) == "blue_ice") {
                self.set(pos, self.nature.basalt);
            }
        } else if self.kind(here) & POWDER != 0 && beside_it(self, 1..6, Fluid::Water) {
            self.set(pos, self.hardened(here));
        } else if !self.stands(pos, here) {
            self.apply(&Rules { map: self.map, facts: self.facts }.take(pos));
        }
    }

    /// Concrete from its powder.
    fn hardened(&self, state: u16) -> u16 {
        let table = &self.facts.table;
        table.block(state).name.strip_suffix("_powder").and_then(|n| table.read_state(n)).unwrap_or(state)
    }

    /// See [`Nature::stands`].
    pub fn stands(&self, pos: [i32; 3], state: u16) -> bool {
        self.nature.stands(self.facts, &|p| self.at(p), pos, state)
    }

    /// Where a falling block has come to rest. It is gone if something is there already.
    pub fn land(&mut self, pos: [i32; 3], state: u16) {
        if self.is_open(pos) {
            let wet = self.at(pos).is_some_and(|s| self.fluid(s) == Fluid::Water);
            let state = if wet && self.kind(state) & POWDER != 0 { self.hardened(state) } else { state };
            self.set(pos, state);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use frost_world::{BlockTable, Chunk};

    use super::*;

    const STONE: u16 = 1;
    const SAND: u16 = 2;
    const TORCH: u16 = 3;
    const WATER: u16 = 4;
    const LAVA: u16 = 20;

    /// A floor of stone at height 0, sixteen blocks long and wide.
    pub(crate) fn world() -> (Facts, ChunkMap) {
        let (mut blocks, mut states) = (Vec::new(), Vec::new());
        let names = ["air", "stone", "sand", "torch", "water", "lava", "obsidian", "cobblestone", "basalt"];
        for (i, name) in names.iter().enumerate() {
            blocks.push(serde_json::json!([name, 0.6, 1, 1, 0, false, "", states.len()]));
            let fluid = matches!(*name, "water" | "lava");
            for level in 0..if fluid { 16 } else { 1 } {
                let text = if fluid { format!("level={level}") } else { String::new() };
                let amount = if !fluid {
                    0
                } else if level == 0 || level > 7 {
                    8
                } else {
                    8 - level
                };
                let empty = fluid || matches!(*name, "air" | "torch");
                let flags = if empty && *name != "torch" { 32 } else { 0 };
                let shape = u8::from(!empty);
                let kind = if fluid { name } else { "" };
                states.push(serde_json::json!([i, text, flags, 0, 0, shape, shape, 0, 0, 1, 1, "MODEL", kind, amount, []]));
            }
        }
        let full = |block: usize, text: String| serde_json::json!([block, text, 0, 0, 0, 1, 1, 0, 0, 1, 1, "MODEL", "", 0, []]);
        blocks.push(serde_json::json!(["oak_log", 0.6, 1, 1, 0, false, "", states.len()]));
        states.push(full(9, String::new()));
        blocks.push(serde_json::json!(["oak_leaves", 0.6, 1, 1, 0, false, "", states.len()]));
        states.extend((1..8).map(|i| full(10, format!("distance={i}"))));
        let table = serde_json::json!({ "blocks": blocks, "states": states, "shapes": [[], [0, 0, 0, 1, 1, 1]] });
        let washed = ["air", "water", "lava", "torch"].map(|b| ("washed_away_by_fluids", b));
        let facts = Facts::only(
            BlockTable::parse(&table.to_string()).unwrap(),
            &[&washed[..], &[("sand", "sand"), ("leaves", "oak_leaves"), ("prevents_nearby_leaf_decay", "oak_log")]].concat(),
        );
        let mut map = ChunkMap::new(0, 1);
        map.insert([0, 0], Chunk { sections: vec![std::sync::Arc::default()], ..Chunk::default() });
        for i in 0..256 {
            map.set_block([i & 15, 0, i >> 4], STONE);
        }
        (facts, map)
    }

    /// Lets everything flow and settle until nothing changes any more.
    fn rest(facts: &Facts, map: &mut ChunkMap) {
        let nature = Nature::new(facts);
        for _ in 0..200 {
            let mut edit = Edit { map, facts, nature: &nature, boxes: &HashMap::new(), done: Vec::new() };
            for i in 0..4096 {
                let pos = [i & 15, i >> 8, i >> 4 & 15];
                edit.settle(pos);
                edit.flow(pos);
            }
            if edit.done.is_empty() {
                return;
            }
        }
        panic!("it never rests");
    }

    #[test]
    fn water_spreads_seven_blocks_and_goes_again() {
        let (facts, mut map) = world();
        map.set_block([0, 1, 0], WATER);
        map.set_block([3, 1, 0], TORCH);
        rest(&facts, &mut map);
        let levels: Vec<_> = (0..9).map(|x| map.block([x, 1, 0]).unwrap()).collect();
        assert_eq!(levels, [4, 5, 6, 7, 8, 9, 10, 11, 0]);
        // Around a corner too.
        assert_eq!(map.block([2, 1, 3]), Some(WATER + 5));
        map.set_block([0, 1, 0], 0);
        rest(&facts, &mut map);
        assert!((0..256).all(|i| map.block([i & 15, 1, i >> 4]) == Some(0)));
    }

    #[test]
    fn water_goes_to_the_nearest_edge_and_down() {
        let (facts, mut map) = world();
        for i in 0..256 {
            map.set_block([i & 15, 4, i >> 4], STONE);
        }
        map.set_block([8, 4, 5], 0);
        map.set_block([5, 5, 5], WATER);
        rest(&facts, &mut map);
        assert_eq!(map.block([6, 5, 5]), Some(WATER + 1));
        assert_eq!(map.block([4, 5, 5]), Some(0), "away from the edge");
        assert_eq!(map.block([8, 3, 5]), Some(WATER + 8));
        assert_eq!(map.block([9, 1, 5]), Some(WATER + 1), "a new beginning on the ground");
    }

    #[test]
    fn two_sources_make_a_third_and_lava_becomes_stone() {
        let (facts, mut map) = world();
        for x in [2, 4] {
            map.set_block([x, 1, 0], WATER);
        }
        rest(&facts, &mut map);
        assert_eq!(map.block([3, 1, 0]), Some(WATER));
        let (facts, mut map) = world();
        map.set_block([2, 1, 2], LAVA);
        map.set_block([3, 1, 2], WATER);
        map.set_block([12, 1, 12], LAVA + 2);
        map.set_block([12, 2, 12], WATER);
        let nature = Nature::new(&facts);
        let mut edit = Edit { map: &mut map, facts: &facts, nature: &nature, boxes: &HashMap::new(), done: Vec::new() };
        edit.settle([2, 1, 2]);
        edit.settle([12, 1, 12]);
        assert_eq!(edit.done.len(), 2);
        assert_eq!([[2, 1, 2], [12, 1, 12]].map(|p| map.block(p).unwrap()), [nature.obsidian, nature.cobblestone]);
    }

    #[test]
    fn a_torch_goes_with_the_block_under_it() {
        let (facts, mut map) = world();
        map.set_block([1, 1, 1], TORCH);
        rest(&facts, &mut map);
        assert_eq!(map.block([1, 1, 1]), Some(TORCH));
        map.set_block([1, 0, 1], 0);
        rest(&facts, &mut map);
        assert_eq!(map.block([1, 1, 1]), Some(0));
        let nature = Nature::new(&facts);
        let mut edit = Edit { map: &mut map, facts: &facts, nature: &nature, boxes: &HashMap::new(), done: Vec::new() };
        assert!(edit.falls(SAND) && edit.is_open([1, 0, 1]) && !edit.is_open([2, 0, 1]));
        edit.land([1, 0, 1], SAND);
        assert_eq!(map.block([1, 0, 1]), Some(SAND));
    }
}
