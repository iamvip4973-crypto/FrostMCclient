//! What changes by itself with the time: crops, trees, reeds and grass grow, leaves without a tree fall, snow melts.
//! Also what a player does for it: hoes, shovels, axes, bone meal and picking berries.
//! Chances and conditions are those that are publicly known about the game.

use frost_net::Writer;
use frost_world::{BlockTable, Blocks, Fluid};

use super::{AIR, World, chunk_of};
use crate::facts::Facts;
use crate::grow::{chance, upto};
use crate::place::{NAMES, UP, beside};

/// Chunks around the player in which things grow.
pub(super) const REACH: i32 = 8;

/// How a block changes with the time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Grows {
    Not,
    Crop,
    Stem,
    Farmland,
    Sapling,
    /// Sugar cane and cactus: three high, one more after sixteen times.
    Reed,
    Bamboo,
    BambooShoot,
    /// Gets longer at its end, up or down.
    Tip(usize),
    /// Grass and mycelium.
    Grass,
    Leaves,
    /// One step in so many times, and whether it needs light.
    Slow(u32, bool),
    /// Snow and ice next to lamps.
    Melts,
}

pub struct Growth {
    /// By number of a state.
    kinds: Vec<Grows>,
    /// How many blocks of each section have their turn in a tick.
    pub speed: u32,
}

impl Growth {
    pub fn new(facts: &Facts) -> Self {
        let table = &facts.table;
        let kind = |state: u16| {
            let name = table.block(state).name.as_str();
            match name {
                "wheat" | "carrots" | "potatoes" | "beetroots" | "torchflower_crop" => Grows::Crop,
                "pumpkin_stem" | "melon_stem" => Grows::Stem,
                "farmland" => Grows::Farmland,
                "sugar_cane" | "cactus" => Grows::Reed,
                "bamboo" => Grows::Bamboo,
                "bamboo_sapling" => Grows::BambooShoot,
                "kelp" | "twisting_vines" => Grows::Tip(UP),
                "cave_vines" | "weeping_vines" => Grows::Tip(0),
                "grass_block" | "mycelium" => Grows::Grass,
                "cocoa" => Grows::Slow(5, false),
                "nether_wart" => Grows::Slow(10, false),
                "sweet_berry_bush" => Grows::Slow(5, true),
                "snow" | "ice" => Grows::Melts,
                "azalea" | "flowering_azalea" => Grows::Not,
                _ if facts.tagged("block", "saplings", name) => Grows::Sapling,
                _ if table.property(state, "distance") == Some("7") && table.property(state, "persistent") == Some("false") => {
                    Grows::Leaves
                }
                _ => Grows::Not,
            }
        };
        Self { kinds: (0..table.states.len() as u16).map(kind).collect(), speed: 3 }
    }
}

/// The next step of something with an age. The same state if it is the last.
fn older(table: &BlockTable, state: u16) -> u16 {
    let age: u32 = table.property(state, "age").and_then(|a| a.parse().ok()).unwrap_or(0);
    table.with(state, "age", &(age + 1).to_string())
}

/// One in so many times something grows on ground that is worth this much.
fn patience(worth: f32) -> u32 {
    (25.0 / worth) as u32 + 1
}

/// The tree that a sapling becomes. `four`: there are four of them in a square.
fn tree_of(sapling: &str, four: bool, luck: f32) -> Option<&'static str> {
    Some(match (sapling, four) {
        ("oak_sapling", _) if luck < 0.1 => "fancy_oak",
        ("oak_sapling", _) => "oak",
        ("birch_sapling", _) => "birch",
        ("spruce_sapling", true) if luck < 0.5 => "mega_pine",
        ("spruce_sapling", true) => "mega_spruce",
        ("spruce_sapling", _) => "spruce",
        ("jungle_sapling", true) => "mega_jungle_tree",
        ("jungle_sapling", _) => "jungle_tree_no_vine",
        ("acacia_sapling", _) => "acacia",
        ("cherry_sapling", _) => "cherry",
        ("dark_oak_sapling", true) => "dark_oak",
        ("pale_oak_sapling", true) => "pale_oak_bonemeal",
        ("mangrove_propagule", _) if luck < 0.15 => "mangrove",
        ("mangrove_propagule", _) => "tall_mangrove",
        // shortcut: which of the three colours it gets is not known to us, so it is left to luck.
        ("poplar_sapling", _) if luck < 0.33 => "yellow_poplar",
        ("poplar_sapling", _) if luck < 0.67 => "orange_poplar",
        ("poplar_sapling", _) => "red_poplar",
        ("azalea" | "flowering_azalea", _) => "azalea_tree",
        ("brown_mushroom", _) => "huge_brown_mushroom",
        ("red_mushroom", _) => "huge_red_mushroom",
        _ => return None,
    })
}

impl World {
    /// One tick for everything that grows near the player.
    pub(super) fn grow(&mut self) {
        let Some(player) = &self.player else { return };
        let [cx, cz] = chunk_of(player.position);
        let reach = i32::from(self.distance).min(REACH);
        let mut due = Vec::new();
        for (x, z) in (-reach..=reach).flat_map(|x| (-reach..=reach).map(move |z| (cx + x, cz + z))) {
            let Some(chunk) = self.map.chunk([x, z]) else { continue };
            for (section, y) in chunk.sections.iter().zip(self.map.min_section..) {
                let kind = |state: u16| self.growth.kinds[usize::from(state)];
                if matches!(section.blocks, Blocks::One(state) if kind(state) == Grows::Not) {
                    continue;
                }
                for _ in 0..self.growth.speed {
                    let i = self.ways.random.below(4096) as usize;
                    if kind(section.blocks.get(i)) != Grows::Not {
                        let [dx, dz, dy] = [i & 15, i >> 4 & 15, i >> 8].map(|v| v as i32);
                        due.push([x * 16 + dx, y * 16 + dy, z * 16 + dz]);
                    }
                }
            }
        }
        for pos in due {
            self.grow_at(pos);
        }
        self.graze();
    }

    fn state(&self, pos: [i32; 3]) -> u16 {
        self.map.block(pos).unwrap_or(AIR)
    }

    fn block_name(&self, pos: [i32; 3]) -> &str {
        &self.facts.table.block(self.state(pos)).name
    }

    fn is_block(&self, pos: [i32; 3], tag: &str) -> bool {
        self.facts.tagged("block", tag, self.block_name(pos))
    }

    fn read(&self, state: &str) -> u16 {
        self.facts.table.read_state(state).unwrap_or(AIR)
    }

    /// The brighter one of lamps and the sky, which counts at night as well.
    fn light_at(&self, pos: [i32; 3]) -> u8 {
        self.map.light(pos).into_iter().max().unwrap_or(0)
    }

    fn luck(&mut self, one_in: u32) -> bool {
        self.ways.random.below(one_in) == 0
    }

    fn grow_at(&mut self, pos: [i32; 3]) {
        let state = self.state(pos);
        let above = beside(pos, UP);
        let kind = self.growth.kinds[usize::from(state)];
        match kind {
            Grows::Not => {}
            Grows::Crop | Grows::Stem if self.light_at(pos) >= 9 => {
                // These two miss a third of their turns.
                let slow = matches!(self.block_name(pos), "beetroots" | "torchflower_crop");
                let wait = patience(self.worth(pos));
                if !(slow && self.luck(3)) && self.luck(wait) {
                    self.ripen(pos, 1);
                }
            }
            Grows::Sapling if self.light_at(above) >= 9 && self.luck(7) => self.sprout(pos),
            Grows::Crop | Grows::Stem | Grows::Sapling => {}
            Grows::Farmland => self.dry(pos, state),
            Grows::Reed => {
                let name = self.block_name(pos);
                let lower = (1..3).take_while(|i| self.block_name([pos[0], pos[1] - i, pos[2]]) == name).count();
                if self.map.block(above) != Some(AIR) || lower == 2 {
                    return;
                }
                let next = older(&self.facts.table, state);
                if next != state {
                    self.change(&[(pos, next)]);
                } else {
                    let young = self.facts.table.with(state, "age", "0");
                    self.change(&[(pos, young), (above, young)]);
                }
            }
            Grows::Bamboo | Grows::BambooShoot if self.light_at(above) >= 9 && self.luck(3) => {
                self.lengthen(pos);
            }
            Grows::Bamboo | Grows::BambooShoot => {}
            Grows::Tip(side) => {
                let one_in = if self.block_name(pos) == "kelp" { 7 } else { 10 };
                if self.luck(one_in) {
                    self.reach_out(pos, side);
                }
            }
            Grows::Grass => self.spread(pos, state),
            Grows::Leaves => {
                self.shed(&[(pos, state)]);
                self.change(&[(pos, AIR)]);
            }
            Grows::Slow(one_in, needs_light) => {
                if (!needs_light || self.light_at(above) >= 9) && self.luck(one_in) {
                    self.ripen(pos, 1);
                }
            }
            Grows::Melts => {
                if self.map.light(pos)[1] > 11 {
                    let left = if self.block_name(pos) == "ice" { self.nature.source(Fluid::Water) } else { AIR };
                    self.change(&[(pos, left)]);
                }
            }
        }
    }

    /// How good the ground around a crop is: wet farmland counts most, and rows are better than fields.
    fn worth(&self, pos: [i32; 3]) -> f32 {
        let table = &self.facts.table;
        let name = self.block_name(pos);
        let mut worth = 1.0;
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            let ground = self.state([pos[0] + x, pos[1] - 1, pos[2] + z]);
            if table.block(ground).name == "farmland" {
                let own = if table.property(ground, "moisture") == Some("0") { 1.0 } else { 3.0 };
                worth += if (x, z) == (0, 0) { own } else { own / 4.0 };
            }
        }
        let same = |x: i32, z: i32| self.block_name([pos[0] + x, pos[1], pos[2] + z]) == name;
        let both = (same(-1, 0) || same(1, 0)) && (same(0, -1) || same(0, 1));
        if both || same(-1, -1) || same(1, -1) || same(-1, 1) || same(1, 1) { worth / 2.0 } else { worth }
    }

    /// So many steps further. A stem that is done makes its fruit.
    fn ripen(&mut self, pos: [i32; 3], steps: i32) {
        let state = self.state(pos);
        let table = &self.facts.table;
        let grown = (0..steps).fold(state, |s, _| older(table, s));
        if grown != state {
            return self.change(&[(pos, grown)]);
        }
        let name = self.block_name(pos).to_owned();
        if name == "torchflower_crop" {
            return self.change(&[(pos, self.read("torchflower"))]);
        }
        let Some(fruit) = name.strip_suffix("_stem") else { return };
        let side = 2 + self.ways.random.below(4) as usize;
        let to = beside(pos, side);
        if self.map.block(to) == Some(AIR) && self.is_block(beside(to, 0), &format!("supports_{fruit}_stem_fruit")) {
            let bent = self.read(&format!("attached_{fruit}_stem[facing={}]", NAMES[side]));
            // The fruit first, because the bent stem looks for it.
            self.change(&[(to, self.read(fruit)), (pos, bent)]);
        }
    }

    fn dry(&mut self, pos: [i32; 3], state: u16) {
        let above = beside(pos, UP);
        let table = &self.facts.table;
        let covered = table.is_full(self.state(above), 0);
        let near = (-4..=4).flat_map(|x| (-4..=4).flat_map(move |z| [0, 1].map(|y| [x, y, z])));
        let wet = near.into_iter().any(|by| {
            let there = self.state(std::array::from_fn(|i| pos[i] + by[i]));
            table.state(there).fluid == Fluid::Water
        }) || self.rains_on(above);
        let moisture: i32 = table.property(state, "moisture").and_then(|m| m.parse().ok()).unwrap_or(0);
        let new = if covered {
            self.read("dirt")
        } else if wet {
            table.with(state, "moisture", "7")
        } else if moisture > 0 {
            table.with(state, "moisture", &(moisture - 1).to_string())
        } else if self.is_block(above, "maintains_farmland") {
            state
        } else {
            self.read("dirt")
        };
        if new != state {
            self.change(&[(pos, new)]);
        }
    }

    /// The first time a sapling gets ready, the second time it becomes a tree.
    fn sprout(&mut self, pos: [i32; 3]) {
        let state = self.state(pos);
        if self.facts.table.property(state, "stage") == Some("0") {
            let ready = self.facts.table.with(state, "stage", "1");
            return self.change(&[(pos, ready)]);
        }
        self.tree(pos);
    }

    fn tree(&mut self, pos: [i32; 3]) -> bool {
        let name = self.block_name(pos).to_owned();
        let square = |[x, y, z]: [i32; 3]| [[x, y, z], [x + 1, y, z], [x, y, z + 1], [x + 1, y, z + 1]];
        let corners = [[0, 0], [-1, 0], [0, -1], [-1, -1]].map(|[x, z]| [pos[0] + x, pos[1], pos[2] + z]);
        let four = corners.into_iter().find(|c| square(*c).iter().all(|p| self.block_name(*p) == name));
        let luck = self.ways.random.float();
        // Without a tree of its own for four they grow one by one.
        let four = four.filter(|_| tree_of(&name, true, luck) != tree_of(&name, false, luck));
        let Some(tree) = tree_of(&name, four.is_some(), luck) else { return false };
        let from = four.unwrap_or(pos);
        let gone = four.map_or(vec![pos], |c| square(c).to_vec());
        let middle = [from[0] >> 4, from[2] >> 4];
        let mut around = Vec::new();
        for i in 0..9 {
            let Some(chunk) = self.map.chunk([middle[0] + i % 3 - 1, middle[1] + i / 3 - 1]) else { return false };
            around.push(chunk.clone());
        }
        let works = std::sync::Arc::clone(&self.works);
        let Some(mut all) = works.grower.plant(tree, around, from, &gone, &mut self.ways.random) else { return false };
        // What is left of the saplings, where no wood came.
        let bare = gone.iter().filter(|p| !all.iter().any(|a| a.0 == **p)).map(|p| (*p, AIR)).collect::<Vec<_>>();
        all.extend(bare);
        self.change(&all);
        true
    }

    /// Bamboo gets one longer.
    fn lengthen(&mut self, pos: [i32; 3]) -> bool {
        let is = |this: &Self, p: [i32; 3]| this.block_name(p) == "bamboo";
        let mut top = pos;
        while is(self, beside(top, UP)) {
            top = beside(top, UP);
        }
        let to = beside(top, UP);
        let table = &self.facts.table;
        if self.map.block(to) != Some(AIR) || table.property(self.state(top), "stage") == Some("1") {
            return false;
        }
        let height = (1..16).take_while(|i| is(self, [to[0], to[1] - i, to[2]])).count() as i32 + 1;
        // Most stop between twelve and sixteen.
        let ends = height >= 16 || height >= 12 && chance(&mut self.ways.random, 0.25);
        let table = &self.facts.table;
        let piece = |state: u16, leaves: &str| table.with(state, "leaves", leaves);
        let own = if is(self, top) { self.state(top) } else { self.read("bamboo") };
        let thick = if height >= 5 { table.with(own, "age", "1") } else { own };
        let end = table.with(thick, "stage", if ends { "1" } else { "0" });
        let crown = match height {
            ..3 => ["small", "none", "none"],
            3..5 => ["small", "small", "none"],
            _ => ["large", "large", "small"],
        };
        let mut all = vec![(to, piece(end, crown[0]))];
        for (i, leaves) in (1..).zip(crown[1..].iter().chain(["none"].iter())) {
            let place = [to[0], to[1] - i, to[2]];
            if is(self, place) || place == top {
                all.push((place, piece(thick, leaves)));
            }
        }
        self.change(&all);
        true
    }

    /// Kelp and vines get one longer; what was the end becomes a part of the middle.
    fn reach_out(&mut self, pos: [i32; 3], side: usize) -> bool {
        let table = &self.facts.table;
        let (state, to) = (self.state(pos), beside(pos, side));
        let name = self.block_name(pos).to_owned();
        let there = self.state(to);
        let free = if name == "kelp" { there == self.nature.source(Fluid::Water) } else { there == AIR };
        let end = older(table, state);
        if !free || self.map.block(to).is_none() || end == state {
            return false;
        }
        let middle = self.read(&format!("{name}_plant"));
        let berries = table.property(state, "berries").unwrap_or("false");
        let middle = table.with(middle, "berries", berries);
        let fruit = chance(&mut self.ways.random, 0.11);
        let end = self.facts.table.with(end, "berries", if fruit { "true" } else { "false" });
        self.change(&[(to, end), (pos, middle)]);
        true
    }

    /// Whether grass can live under what is there.
    fn breathes(&self, above: [i32; 3]) -> bool {
        let state = self.facts.table.state(self.state(above));
        state.dampening < 15 && state.fluid_amount < 8
    }

    fn spread(&mut self, pos: [i32; 3], state: u16) {
        let above = beside(pos, UP);
        if !self.breathes(above) {
            return self.change(&[(pos, self.read("dirt"))]);
        }
        if self.light_at(above) < 9 {
            return;
        }
        let dirt = self.read("dirt");
        for _ in 0..4 {
            let by = [3, 5, 3].map(|n| self.ways.random.below(n) as i32);
            let to = [pos[0] + by[0] - 1, pos[1] + by[1] - 3, pos[2] + by[2] - 1];
            let over = beside(to, UP);
            if self.map.block(to) == Some(dirt) && self.breathes(over) {
                let snowy = if self.is_block(over, "snow") { "true" } else { "false" };
                self.change(&[(to, self.facts.table.with(state, "snowy", snowy))]);
            }
        }
    }

    /// Shorn sheep and lambs eat grass now and then.
    fn graze(&mut self) {
        for i in 0..self.creatures.len() {
            let c = &self.creatures[i];
            if self.kinds.species[c.species].name != "sheep" || !c.alive() || c.look & 16 == 0 && !c.young() {
                continue;
            }
            let (young, place) = (c.young(), c.body.position.floor().as_ivec3().to_array());
            if !self.luck(if young { 50 } else { 1000 }) {
                continue;
            }
            let ground = beside(place, 0);
            if self.is_block(place, "edible_for_sheep") {
                self.change(&[(place, AIR)]);
            } else if self.block_name(ground) == "grass_block" {
                self.change(&[(ground, self.read("dirt"))]);
            } else {
                continue;
            }
            let c = &mut self.creatures[i];
            c.look &= !16;
            if young {
                c.age = (c.age + 1200).min(0);
            }
            if let Some(player) = self.player.as_ref().filter(|_| c.shown) {
                player.send(&Writer::packet(35).raw(&c.id.to_be_bytes()).u8(10));
            }
        }
    }

    // ---- What the player does

    /// Who falls on a field destroys it.
    pub(super) fn trample(&mut self, pos: [i32; 3], fallen: f64) {
        if self.block_name(pos) == "farmland" && chance(&mut self.ways.random, (fallen - 0.5) as f32) {
            self.change(&[(pos, self.read("dirt"))]);
        }
    }

    /// Takes berries from a bush or a vine.
    pub(super) fn harvest(&mut self, pos: [i32; 3], off_hand: bool) -> bool {
        let slot = self.held_slot(off_hand);
        let held = self.player.as_ref().and_then(|p| p.items[slot].as_ref());
        let feeds = held.and_then(|i| self.facts.name("item", i.id)) == Some("bone_meal");
        let table = &self.facts.table;
        let state = self.state(pos);
        let (berry, count, left) = match (self.block_name(pos), table.property(state, "age")) {
            ("sweet_berry_bush", Some("2")) if !feeds => ("sweet_berries", 1, table.with(state, "age", "1")),
            ("sweet_berry_bush", Some("3")) => ("sweet_berries", 2, table.with(state, "age", "1")),
            ("cave_vines" | "cave_vines_plant", _) if table.property(state, "berries") == Some("true") => {
                ("glow_berries", 0, table.with(state, "berries", "false"))
            }
            _ => return false,
        };
        let count = if count == 0 { 1 } else { count + upto(&mut self.ways.random, 1) };
        if let Some(item) = self.facts.item(berry, count) {
            self.spill(item, pos);
        }
        self.noise("block.sweet_berry_bush.pick_berries", super::middle(pos), 1.0);
        self.change(&[(pos, left)]);
        true
    }

    /// What a hoe, a shovel, an axe or bone meal does to a block.
    pub(super) fn work_on(&mut self, pos: [i32; 3], face: usize, off_hand: bool) -> bool {
        let slot = self.held_slot(off_hand);
        let held = self.player.as_ref().and_then(|p| p.items[slot].as_ref());
        let Some(tool) = held.and_then(|i| self.facts.name("item", i.id)).map(str::to_owned) else { return false };
        let (state, name) = (self.state(pos), self.block_name(pos).to_owned());
        let open = face != 0 && self.state(beside(pos, UP)) == AIR;
        let (new, sound) = if tool == "bone_meal" {
            if !self.fertilize(pos) {
                return false;
            }
            if let Some(player) = &self.player {
                player
                    .send(&Writer::packet(48).raw(&1505_i32.to_be_bytes()).block_pos(pos).raw(&15_i32.to_be_bytes()).bool(false));
            }
            self.spend(slot, None);
            return true;
        } else if tool == "flint_and_steel" && name == "tnt" {
            self.prime(pos, 80);
            self.wear(slot, 1);
            self.noise("item.flintandsteel.use", super::middle(pos), 1.0);
            return true;
        } else if tool.ends_with("_hoe") && name == "rooted_dirt" {
            if let Some(roots) = self.facts.item("hanging_roots", 1) {
                self.spill(roots, beside(pos, face));
            }
            (self.read("dirt"), "item.hoe.till")
        } else if tool.ends_with("_hoe") && open && self.is_block(pos, "turns_into_farmland") {
            (self.read("farmland"), "item.hoe.till")
        } else if tool.ends_with("_hoe") && open && name == "coarse_dirt" {
            (self.read("dirt"), "item.hoe.till")
        } else if tool.ends_with("_shovel") && open && self.is_block(pos, "turns_into_dirt_path") {
            (self.read("dirt_path"), "item.shovel.flatten")
        } else if tool.ends_with("_axe")
            && let Some(bare) = self.facts.table.read_state(&format!("stripped_{name}"))
        {
            let axis = self.facts.table.property(state, "axis").unwrap_or("y");
            (self.facts.table.with(bare, "axis", axis), "item.axe.strip")
        } else {
            return false;
        };
        self.change(&[(pos, new)]);
        self.wear(slot, 1);
        self.noise(sound, super::middle(pos), 1.0);
        true
    }

    /// Bone meal. `false` if there is nothing that it could do.
    pub(super) fn fertilize(&mut self, pos: [i32; 3]) -> bool {
        let (state, name) = (self.state(pos), self.block_name(pos).to_owned());
        let above = beside(pos, UP);
        let table = &self.facts.table;
        let ready = older(table, state) == state;
        match self.growth.kinds[usize::from(state)] {
            Grows::Crop | Grows::Stem if name == "torchflower_crop" => self.ripen(pos, 1),
            Grows::Crop | Grows::Stem if ready => return false,
            Grows::Crop if name == "beetroots" => {
                if !self.luck(4) {
                    self.ripen(pos, 1);
                }
            }
            Grows::Crop | Grows::Stem => {
                let steps = 2 + upto(&mut self.ways.random, 3);
                self.ripen(pos, steps);
            }
            Grows::Slow(..) if name == "nether_wart" || ready => return false,
            Grows::Slow(..) => self.ripen(pos, 1),
            Grows::Sapling => {
                if chance(&mut self.ways.random, 0.45) {
                    self.sprout(pos);
                }
            }
            Grows::Bamboo | Grows::BambooShoot => return self.lengthen(pos),
            Grows::Tip(side) if name != "cave_vines" => return self.reach_out(pos, side),
            Grows::Tip(_) if table.property(state, "berries") == Some("false") => {
                self.change(&[(pos, table.with(state, "berries", "true"))]);
            }
            Grows::Grass if name == "grass_block" && self.state(above) == AIR => self.meadow(above),
            _ => match name.as_str() {
                "azalea" | "flowering_azalea" => {
                    if chance(&mut self.ways.random, 0.45) {
                        self.tree(pos);
                    }
                }
                "brown_mushroom" | "red_mushroom" => {
                    if chance(&mut self.ways.random, 0.4) {
                        self.tree(pos);
                    }
                }
                "short_grass" | "fern" if self.state(above) == AIR => {
                    let tall = self.read(if name == "fern" { "large_fern" } else { "tall_grass" });
                    let half = |half: &str| self.facts.table.with(tall, "half", half);
                    self.change(&[(pos, half("lower")), (above, half("upper"))]);
                }
                "sunflower" | "lilac" | "rose_bush" | "peony" => {
                    if let Some(item) = self.facts.item(&name, 1) {
                        self.spill(item, pos);
                    }
                }
                _ => return false,
            },
        }
        true
    }

    /// Grass and flowers around a place.
    fn meadow(&mut self, from: [i32; 3]) {
        let grass = self.read("short_grass");
        // shortcut: everywhere the same two flowers, until the flowers of a biome are read from its data.
        let flowers = [self.read("dandelion"), self.read("poppy")];
        let mut all: Vec<([i32; 3], u16)> = Vec::new();
        for i in 0..128 {
            let mut pos = from;
            for _ in 0..i / 16 {
                pos[0] += upto(&mut self.ways.random, 2) - 1;
                pos[1] += (upto(&mut self.ways.random, 2) - 1) * upto(&mut self.ways.random, 2) / 2;
                pos[2] += upto(&mut self.ways.random, 2) - 1;
            }
            let state = if self.luck(8) { flowers[self.ways.random.below(2) as usize] } else { grass };
            let free = self.map.block(pos) == Some(AIR) && !all.iter().any(|a| a.0 == pos);
            if free && self.block_name(beside(pos, 0)) == "grass_block" && self.luck(3) {
                all.push((pos, state));
            }
        }
        self.change(&all);
    }

    /// The command that sets a block.
    pub(super) fn set_block(&mut self, pos: [i32; 3], state: &str) -> bool {
        let Some(state) = self.facts.table.read_state(state).filter(|_| self.map.block(pos).is_some()) else { return false };
        self.change(&[(pos, state)]);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nature::Edit;

    #[test]
    fn four_saplings_make_a_large_tree_and_good_ground_helps() {
        assert_eq!(tree_of("dark_oak_sapling", false, 0.5), None);
        assert_eq!(tree_of("dark_oak_sapling", true, 0.5), Some("dark_oak"));
        assert_eq!(tree_of("oak_sapling", false, 0.05), Some("fancy_oak"));
        // A field with water, rows with water, one plant on dry ground.
        assert_eq!([5.0, 10.0, 2.0].map(patience), [6, 3, 13]);
    }

    #[test]
    fn leaves_count_their_way_to_the_log() {
        let (facts, mut map) = crate::nature::tests::world();
        let nature = crate::nature::Nature::new(&facts);
        let table = &facts.table;
        let (log, leaves) = (table.read_state("oak_log").unwrap(), table.read_state("oak_leaves").unwrap());
        map.set_block([2, 5, 2], log);
        (3..14).for_each(|x| assert!(map.set_block([x, 5, 2], leaves).is_some()));
        let mut edit =
            Edit { map: &mut map, facts: &facts, nature: &nature, boxes: &std::collections::HashMap::new(), done: Vec::new() };
        for _ in 0..7 {
            (3..14).for_each(|x| edit.count_distance([x, 5, 2]));
        }
        let distance =
            |map: &frost_world::ChunkMap, x| table.property(map.block([x, 5, 2]).unwrap(), "distance").unwrap().to_owned();
        assert_eq!([3, 8, 9, 13].map(|x| distance(edit.map, x)), ["1", "6", "7", "7"]);
        edit.set([2, 5, 2], 0);
        for _ in 0..7 {
            (3..14).for_each(|x| edit.count_distance([x, 5, 2]));
        }
        assert_eq!(distance(edit.map, 3), "7");
    }
}
