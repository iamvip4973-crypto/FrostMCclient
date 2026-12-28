//! Redstone: what gives power, how it travels, and what it does to blocks. From what Minecraft's wiki and playing teach about it.
//!
//! Everything near a changed block is asked again. That is more than Minecraft asks, so what works only because Minecraft
//! forgets to look (block update detectors) does not work here.

use std::collections::{HashMap, HashSet};

use frost_world::flags;

use crate::facts::Facts;
use crate::nature::Edit;
use crate::place::{NAMES, UP, beside, turned};
use crate::play::Store;

type Pos = [i32; 3];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    None,
    Wire,
    Torch,
    Repeater,
    Comparator,
    Observer,
    Lamp,
    /// Doors, trapdoors and gates.
    Opens,
    Bulb,
    Button,
    Plate,
    Piston,
    /// Breaks without its piston.
    Head,
    Note,
    Tnt,
    Hopper,
    /// Droppers and dispensers.
    Thrower,
}

/// What a part does when something near it has changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Done,
    /// Something after so many ticks.
    After(i64),
    /// More than a change of its own state.
    Act,
}

/// What a block gives to each side of it.
#[derive(Clone, Copy, Default)]
struct Out {
    weak: [u8; 6],
    /// Goes through a solid block there.
    strong: [u8; 6],
}

pub struct Circuit {
    /// By number of a block.
    parts: Vec<Part>,
    /// By state.
    outs: Vec<Out>,
}

fn out(facts: &Facts, state: u16) -> Out {
    let table = &facts.table;
    let name = table.block(state).name.as_str();
    let value = |key: &str| table.property(state, key);
    let on = |key: &str| value(key) == Some("true");
    let facing = || value("facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(0);
    let number = |key: &str| value(key).and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut out = Out::default();
    let ends = |end: &str| name.ends_with(end);
    match name {
        "redstone_wire" => {
            for side in [0, 2, 3, 4, 5] {
                if side == 0 || value(NAMES[side]) != Some("none") {
                    out.weak[side] = number("power");
                }
            }
            out.strong = out.weak;
        }
        "redstone_torch" | "redstone_wall_torch" if on("lit") => {
            out.weak = [15; 6];
            out.weak[if name == "redstone_torch" { 0 } else { facing() ^ 1 }] = 0;
            out.strong[UP] = 15;
        }
        "redstone_block" => out.weak = [15; 6],
        // Of a comparator only the side counts, its strength is kept elsewhere.
        "repeater" | "comparator" | "observer" if on("powered") => {
            out.weak[facing() ^ 1] = 15;
            out.strong = out.weak;
        }
        "lever" if on("powered") => {
            out.weak = [15; 6];
            out.strong[held_by(value("face"), facing())] = 15;
        }
        "daylight_detector" | "target" | "sculk_sensor" | "calibrated_sculk_sensor" => out.weak = [number("power"); 6],
        "detector_rail" | "lectern" if on("powered") => {
            out.weak = [15; 6];
            out.strong[0] = 15;
        }
        _ if ends("_button") && on("powered") => {
            out.weak = [15; 6];
            out.strong[held_by(value("face"), facing())] = 15;
        }
        _ if ends("_pressure_plate") => {
            let power = if on("powered") { 15 } else { number("power") };
            out.weak = [power; 6];
            out.strong[0] = power;
        }
        _ => {}
    }
    out
}

/// The side at which a lever or a button is held.
fn held_by(face: Option<&str>, facing: usize) -> usize {
    match face {
        Some("floor") => 0,
        Some("ceiling") => UP,
        _ => facing ^ 1,
    }
}

impl Circuit {
    pub fn new(facts: &Facts) -> Self {
        let part = |block: &frost_world::Block| match block.name.as_str() {
            "redstone_wire" => Part::Wire,
            "redstone_torch" | "redstone_wall_torch" => Part::Torch,
            "repeater" => Part::Repeater,
            "comparator" => Part::Comparator,
            "observer" => Part::Observer,
            "redstone_lamp" => Part::Lamp,
            "piston" | "sticky_piston" => Part::Piston,
            "piston_head" => Part::Head,
            "note_block" => Part::Note,
            "tnt" => Part::Tnt,
            "hopper" => Part::Hopper,
            "dispenser" | "dropper" => Part::Thrower,
            name if name.ends_with("copper_bulb") => Part::Bulb,
            name if name.ends_with("_button") => Part::Button,
            name if name.ends_with("_pressure_plate") => Part::Plate,
            name if ["doors", "trapdoors", "fence_gates"].iter().any(|t| facts.tagged("block", t, name)) => Part::Opens,
            _ => Part::None,
        };
        Self {
            parts: facts.table.blocks.iter().map(part).collect(),
            outs: (0..facts.table.states.len() as u16).map(|s| out(facts, s)).collect(),
        }
    }
}

impl Circuit {
    pub fn part(&self, block: u16) -> Part {
        self.parts[usize::from(block)]
    }
}

/// What a part does when its time has come.
#[derive(Default)]
pub struct Turn {
    /// Ticks until it is asked again.
    pub again: Option<i64>,
    /// The new strength of a comparator.
    pub level: Option<u8>,
}

impl Edit<'_> {
    pub fn part(&self, state: u16) -> Part {
        self.nature.circuit.part(self.facts.table.state(state).block)
    }

    fn part_at(&self, pos: Pos) -> Part {
        self.map.block(pos).map_or(Part::None, |s| self.part(s))
    }

    fn conducts(&self, state: u16) -> bool {
        self.facts.table.state(state).is(flags::CONDUCTOR)
    }

    fn conducts_at(&self, pos: Pos) -> bool {
        self.map.block(pos).is_some_and(|s| self.conducts(s))
    }

    fn value(&self, pos: Pos, key: &str) -> Option<&str> {
        self.facts.table.property(self.map.block(pos)?, key)
    }

    fn is_on(&self, pos: Pos, key: &str) -> bool {
        self.value(pos, key) == Some("true")
    }

    fn facing(&self, pos: Pos) -> usize {
        self.value(pos, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(2)
    }

    fn switch(&mut self, pos: Pos, key: &str, on: bool) {
        if let Some(state) = self.map.block(pos) {
            self.set(pos, self.facts.table.with(state, key, if on { "true" } else { "false" }));
        }
    }

    /// Whether a change from one state to another can matter to a circuit near it.
    pub fn stirs(&self, old: u16, new: u16) -> bool {
        self.part(old) != Part::None || self.part(new) != Part::None || self.conducts(old) != self.conducts(new) || {
            let out = |s: u16| self.nature.circuit.outs[usize::from(s)];
            out(old).weak != out(new).weak
        }
    }

    fn out(&self, pos: Pos) -> Out {
        let Some(state) = self.map.block(pos) else { return Out::default() };
        let mut out = self.nature.circuit.outs[usize::from(state)];
        if self.part(state) == Part::Comparator {
            let level = self.level_of(pos);
            out.weak = out.weak.map(|v| v.min(level));
            out.strong = out.weak;
        }
        out
    }

    fn level_of(&self, comparator: Pos) -> u8 {
        self.boxes.get(&comparator).map_or(0, |b| b.level)
    }

    /// The power that comes to a block from one side, also through a solid block there.
    fn from(&self, pos: Pos, side: usize, wires: bool) -> u8 {
        let there = beside(pos, side);
        let counts = |p: Pos| wires || self.part_at(p) != Part::Wire;
        let mut power = if counts(there) { self.out(there).weak[side ^ 1] } else { 0 };
        if self.conducts_at(there) {
            for (s, p) in (0..6).map(|s| (s, beside(there, s))).filter(|(_, p)| counts(*p)) {
                power = power.max(self.out(p).strong[s ^ 1]);
            }
        }
        power
    }

    pub fn power(&self, pos: Pos, wires: bool) -> u8 {
        (0..6).map(|side| self.from(pos, side, wires)).max().unwrap_or(0)
    }

    // ---- Dust

    /// The dust from which that at `pos` takes power.
    fn sources(&self, pos: Pos) -> Vec<Pos> {
        let covered = self.conducts_at(beside(pos, UP));
        let is = |p: &Pos| self.part_at(*p) == Part::Wire;
        let near = (2..6).flat_map(|side| {
            let there = beside(pos, side);
            let solid = self.conducts_at(there);
            let slope = if solid { (!covered).then(|| beside(there, UP)) } else { Some(beside(there, 0)) };
            [Some(there), slope]
        });
        near.flatten().filter(is).collect()
    }

    /// Works out the power of all dust that is connected to this one.
    fn spread_power(&mut self, pos: Pos, known: &mut HashSet<Pos>) {
        let mut takers: HashMap<Pos, Vec<Pos>> = HashMap::new();
        let mut net = vec![pos];
        known.insert(pos);
        let mut next = 0;
        while let Some(&at) = net.get(next) {
            next += 1;
            for source in self.sources(at) {
                takers.entry(source).or_default().push(at);
            }
            let around = (2..6).flat_map(|side| {
                let there = beside(at, side);
                [there, beside(there, UP), beside(there, 0)]
            });
            for other in around.filter(|p| self.part_at(*p) == Part::Wire) {
                if known.insert(other) {
                    net.push(other);
                }
            }
        }
        let mut levels: HashMap<Pos, u8> = net.iter().map(|p| (*p, self.power(*p, false))).collect();
        for level in (2..=15).rev() {
            let mut open: Vec<Pos> = net.iter().copied().filter(|p| levels[p] == level).collect();
            open.retain(|p| takers.contains_key(p));
            for taker in open.iter().flat_map(|p| &takers[p]) {
                if let Some(own) = levels.get_mut(taker) {
                    *own = (*own).max(level - 1);
                }
            }
        }
        for pos in net {
            if let Some(state) = self.map.block(pos) {
                self.set(pos, self.facts.table.with(state, "power", &levels[&pos].to_string()));
            }
        }
    }

    /// Whether dust points to a block at this side of it.
    fn joins(&self, there: Pos, side: usize) -> bool {
        let Some(state) = self.map.block(there) else { return false };
        match self.part(state) {
            Part::Wire | Part::Torch | Part::Comparator | Part::Button | Part::Plate => true,
            Part::Repeater => self.facing(there) / 2 == side / 2,
            Part::Observer => self.facing(there) == side,
            _ => {
                let name = self.facts.table.block(state).name.as_str();
                let gives =
                    ["lever", "redstone_block", "daylight_detector", "target", "detector_rail", "lectern", "trapped_chest"];
                gives.contains(&name) || name.ends_with("sculk_sensor")
            }
        }
    }

    /// The sides to which dust points.
    fn shape(&mut self, pos: Pos) {
        let Some(state) = self.map.block(pos) else { return };
        let table = &self.facts.table;
        let covered = self.conducts_at(beside(pos, UP));
        let arm = |side: usize| {
            let there = beside(pos, side);
            let state = self.map.block(there).unwrap_or(0);
            if !covered && table.is_full(state, UP) && self.part_at(beside(there, UP)) == Part::Wire {
                return if table.is_full(state, side ^ 1) { "up" } else { "side" };
            }
            let below = !self.conducts(state) && self.part_at(beside(there, 0)) == Part::Wire;
            if self.joins(there, side) || below { "side" } else { "none" }
        };
        let mut arms = [2, 3, 4, 5].map(arm);
        let was_dot = (2..6).all(|side| table.property(state, NAMES[side]) == Some("none"));
        let [along, across] = [arms[..2] == ["none"; 2], arms[2..] == ["none"; 2]];
        if !(was_dot && along && across) {
            // One arm makes a line, none a cross.
            for (i, arm) in arms.iter_mut().enumerate() {
                if *arm == "none" && if i < 2 { across } else { along } {
                    *arm = "side";
                }
            }
        }
        let new = (2..6).fold(state, |s, side| table.with(s, NAMES[side], arms[side - 2]));
        self.set(pos, new);
    }

    // ---- Repeaters and comparators

    /// What comes in at the back.
    fn input(&self, pos: Pos) -> u8 {
        let back = self.facing(pos);
        let there = beside(pos, back);
        let wire = if self.part_at(there) == Part::Wire { self.wire_level(there) } else { 0 };
        self.from(pos, back, true).max(wire)
    }

    fn wire_level(&self, pos: Pos) -> u8 {
        self.value(pos, "power").and_then(|p| p.parse().ok()).unwrap_or(0)
    }

    fn is_locked(&self, pos: Pos) -> bool {
        let right = turned(self.facing(pos));
        [right, right ^ 1].iter().any(|side| {
            let there = beside(pos, *side);
            matches!(self.part_at(there), Part::Repeater | Part::Comparator) && self.out(there).weak[side ^ 1] > 0
        })
    }

    /// How full something is, for a comparator.
    // shortcut: each half of a double chest counts by itself, and the pages of lecterns and records are not read.
    fn content(&self, pos: Pos) -> Option<u8> {
        let state = self.map.block(pos)?;
        let number = |key: &str| self.value(pos, key).and_then(|v| v.parse::<u8>().ok()).unwrap_or(0);
        Some(match self.facts.table.block(state).name.as_str() {
            "comparator" => return None,
            "composter" | "water_cauldron" | "powder_snow_cauldron" => number("level"),
            "lava_cauldron" => 3,
            "cauldron" => 0,
            "cake" => (7 - number("bites").min(7)) * 2,
            "beehive" | "bee_nest" => number("honey_level"),
            "end_portal_frame" => u8::from(self.is_on(pos, "eye")) * 15,
            name if name.ends_with("copper_bulb") => u8::from(self.is_on(pos, "lit")) * 15,
            _ => {
                crate::play::slots(self.facts.table.block(state).name.as_str())?;
                let Some(Store { items, .. }) = self.boxes.get(&pos) else { return Some(0) };
                let part = |i: &frost_net::Item| i.count as f32 / self.facts.stack(i.id) as f32;
                let full: f32 = items.iter().flatten().map(part).sum();
                if full > 0.0 { (1.0 + full / items.len() as f32 * 14.0) as u8 } else { 0 }
            }
        })
    }

    fn compare(&self, pos: Pos) -> u8 {
        let back = self.facing(pos);
        let there = beside(pos, back);
        let mut input = self.input(pos);
        let behind = || self.content(beside(there, back)).filter(|_| input < 15 && self.conducts_at(there));
        input = self.content(there).or_else(behind).unwrap_or(input);
        let right = turned(back);
        let aside = |side: usize| {
            let there = beside(pos, side);
            match self.part_at(there) {
                Part::Wire => self.wire_level(there),
                Part::Repeater | Part::Comparator | Part::Observer => self.out(there).weak[side ^ 1],
                _ => self.map.block(there).map_or(0, |s| 15 * u8::from(self.facts.table.block(s).name == "redstone_block")),
            }
        };
        let side = aside(right).max(aside(right ^ 1));
        if self.value(pos, "mode") == Some("subtract") {
            input.saturating_sub(side)
        } else if input >= side {
            input
        } else {
            0
        }
    }

    /// What is due in the same tick happens from the lowest number to the highest.
    pub fn urgency(&self, pos: Pos) -> i8 {
        let part = self.part_at(pos);
        if !matches!(part, Part::Repeater | Part::Comparator) {
            return 0;
        }
        let to = self.facing(pos) ^ 1;
        let next = beside(pos, to);
        let into = matches!(self.part_at(next), Part::Repeater | Part::Comparator) && self.facing(next) != to;
        match (into, part) {
            (true, Part::Repeater) => -3,
            (false, Part::Repeater) if self.is_on(pos, "powered") => -2,
            (_, Part::Comparator) if !into => 0,
            _ => -1,
        }
    }

    fn delay(&self, pos: Pos) -> i64 {
        self.value(pos, "delay").and_then(|d| d.parse::<i64>().ok()).unwrap_or(1) * 2
    }

    // ---- What happens

    /// Something changed near a part of a circuit. Some do something at once, others later.
    /// `known` has the dust that need not be asked again.
    pub fn respond(&mut self, pos: Pos, known: &mut HashSet<Pos>) -> Answer {
        let powered = |this: &Self, pos: Pos| this.power(pos, true) > 0;
        match self.part_at(pos) {
            Part::Wire => {
                self.shape(pos);
                if !known.contains(&pos) {
                    self.spread_power(pos, known);
                }
            }
            Part::Torch if self.is_on(pos, "lit") == self.torch_is_off(pos) => return Answer::After(2),
            Part::Repeater => {
                let locked = self.is_locked(pos);
                self.switch(pos, "locked", locked);
                if !locked && self.is_on(pos, "powered") != (self.input(pos) > 0) {
                    return Answer::After(self.delay(pos));
                }
            }
            Part::Comparator => {
                let level = self.compare(pos);
                if level != self.level_of(pos) || (level > 0) != self.is_on(pos, "powered") {
                    return Answer::After(2);
                }
            }
            Part::Lamp => match (powered(self, pos), self.is_on(pos, "lit")) {
                (true, false) => self.switch(pos, "lit", true),
                (false, true) => return Answer::After(4),
                _ => {}
            },
            Part::Bulb => {
                let on = powered(self, pos);
                if on != self.is_on(pos, "powered") {
                    self.switch(pos, "powered", on);
                    if on {
                        self.switch(pos, "lit", !self.is_on(pos, "lit"));
                    }
                }
            }
            Part::Opens => {
                // Both halves of a door open together.
                let other = match self.value(pos, "half") {
                    Some("lower") => Some(beside(pos, UP)),
                    Some("upper") => Some(beside(pos, 0)),
                    _ => None,
                };
                let on = powered(self, pos) || other.is_some_and(|p| powered(self, p));
                if on != self.is_on(pos, "powered") {
                    self.switch(pos, "powered", on);
                    self.switch(pos, "open", on);
                }
            }
            // It looks at its power by itself.
            Part::Piston => return Answer::Act,
            Part::Head => {
                let side = self.facing(pos);
                let base = beside(pos, side ^ 1);
                if self.part_at(base) != Part::Piston || !self.is_on(base, "extended") || self.facing(base) != side {
                    self.set(pos, 0);
                }
            }
            Part::Tnt if powered(self, pos) => return Answer::Act,
            Part::Note => {
                let on = powered(self, pos);
                if on != self.is_on(pos, "powered") {
                    self.switch(pos, "powered", on);
                    if on {
                        return Answer::Act;
                    }
                }
            }
            Part::Hopper => {
                let on = powered(self, pos);
                self.switch(pos, "enabled", !on);
            }
            Part::Thrower => {
                let on = powered(self, pos) || powered(self, beside(pos, UP));
                if on != self.is_on(pos, "triggered") {
                    self.switch(pos, "triggered", on);
                    if on {
                        return Answer::After(4);
                    }
                }
            }
            _ => {}
        }
        Answer::Done
    }

    /// Whether a piston has power. What powers the place above it counts as well, as in Minecraft.
    pub fn drives(&self, pos: Pos, front: usize) -> bool {
        let above = beside(pos, UP);
        (0..6).any(|side| side != front && self.from(pos, side, true) > 0) || (1..6).any(|side| self.from(above, side, true) > 0)
    }

    // shortcut: a torch that is switched too often does not burn out. Count its changes once somebody needs that.
    fn torch_is_off(&self, pos: Pos) -> bool {
        let wall = self.value(pos, "facing").is_some();
        self.from(pos, if wall { self.facing(pos) ^ 1 } else { 0 }, true) > 0
    }

    /// The time of a part has come.
    pub fn turn(&mut self, pos: Pos) -> Turn {
        let mut turn = Turn::default();
        match self.part_at(pos) {
            Part::Torch => {
                let off = self.torch_is_off(pos);
                self.switch(pos, "lit", !off);
            }
            Part::Repeater if !self.is_locked(pos) => {
                let on = self.input(pos) > 0;
                // A short pulse becomes as long as the repeater takes.
                if self.is_on(pos, "powered") {
                    self.switch(pos, "powered", on);
                } else {
                    self.switch(pos, "powered", true);
                    turn.again = (!on).then(|| self.delay(pos));
                }
            }
            Part::Comparator => {
                let level = self.compare(pos);
                turn.level = Some(level);
                self.switch(pos, "powered", level > 0);
            }
            Part::Observer => {
                let on = !self.is_on(pos, "powered");
                self.switch(pos, "powered", on);
                turn.again = on.then_some(2);
            }
            Part::Lamp if self.power(pos, true) == 0 => self.switch(pos, "lit", false),
            Part::Button => self.switch(pos, "powered", false),
            _ => {}
        }
        turn
    }

    /// The parts that may have to do something after a block has changed: the ones near it, and observers that look at it.
    pub fn touched(&self, pos: Pos) -> impl Iterator<Item = Pos> + '_ {
        let far = |d: &Pos| (1..=2).contains(&d.iter().map(|v| v.abs()).sum::<i32>());
        let all = (-2..=2).flat_map(|y| (-2..=2).flat_map(move |z| (-2..=2).map(move |x| [x, y, z]))).filter(far).chain([[0; 3]]);
        let all = all.map(move |d| [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]]);
        all.filter(|p| !matches!(self.part_at(*p), Part::None | Part::Observer | Part::Button | Part::Plate))
    }

    pub fn watchers(&self, pos: Pos) -> impl Iterator<Item = Pos> + '_ {
        let sees = |(side, p): &(usize, Pos)| self.part_at(*p) == Part::Observer && self.facing(*p) == side ^ 1;
        (0..6).map(move |side| (side, beside(pos, side))).filter(sees).map(|(_, p)| p).filter(|p| !self.is_on(*p, "powered"))
    }
}

#[cfg(test)]
mod tests {
    use frost_world::{BlockTable, Chunk, ChunkMap};

    use super::*;
    use crate::nature::Nature;

    /// Air, stone, a block of redstone, dust with its strength, a repeater to the east that is off or on.
    fn world(rows: &[(Pos, u16)]) -> (Facts, ChunkMap) {
        let names = ["air", "stone", "redstone_block", "redstone_wire", "repeater"];
        let first = [0, 1, 2, 3, 19];
        let blocks: Vec<_> = names.iter().zip(first).map(|(n, f)| serde_json::json!([n, 0.6, 1, 1, 0, false, "", f])).collect();
        let state = |block: usize, text: String, flags: u16, shape: u8| {
            serde_json::json!([block, text, flags, 0, 0, shape, shape, 0, 0, 1, 1, "MODEL", "", 0, []])
        };
        let mut states = vec![
            state(0, String::new(), flags::AIR, 0),
            state(1, String::new(), flags::CONDUCTOR, 1),
            state(2, String::new(), 0, 1),
        ];
        states.extend((0..16).map(|p| state(3, format!("east=side,north=none,power={p},south=none,west=side"), 0, 0)));
        states.extend(["false", "true"].map(|on| state(4, format!("delay=1,facing=west,locked=false,powered={on}"), 0, 0)));
        let table = serde_json::json!({ "blocks": blocks, "states": states, "shapes": [[], [0, 0, 0, 1, 1, 1]] });
        let facts = Facts::only(BlockTable::parse(&table.to_string()).unwrap(), &[]);
        let mut map = ChunkMap::new(0, 1);
        map.insert([0, 0], Chunk { sections: vec![Default::default()], ..Chunk::default() });
        map.insert([1, 0], Chunk { sections: vec![Default::default()], ..Chunk::default() });
        for (pos, state) in rows {
            map.set_block(*pos, *state);
        }
        (facts, map)
    }

    #[test]
    fn dust_loses_one_with_each_block() {
        let rows: Vec<_> = (0..18).map(|x| ([x, 5, 5], if x == 0 { 2 } else { 3 })).collect();
        let (facts, mut map) = world(&rows);
        let nature = Nature::new(&facts);
        let boxes = HashMap::new();
        let mut edit = Edit { map: &mut map, facts: &facts, nature: &nature, boxes: &boxes, done: Vec::new() };
        edit.spread_power([9, 5, 5], &mut HashSet::new());
        let power = |edit: &Edit, x: i32| edit.wire_level([x, 5, 5]);
        assert_eq!([1, 2, 15, 16, 17].map(|x| power(&edit, x)), [15, 14, 1, 0, 0]);
        // Without its source nothing keeps itself alive.
        edit.set([0, 5, 5], 0);
        edit.spread_power([9, 5, 5], &mut HashSet::new());
        assert!((1..18).all(|x| power(&edit, x) == 0));
    }

    #[test]
    fn a_repeater_gives_through_stone_and_dust_does_not() {
        let rows = [([0, 5, 5], 2), ([1, 5, 5], 19), ([2, 5, 5], 1), ([3, 5, 5], 3), ([4, 5, 5], 1), ([5, 5, 5], 3)];
        let (facts, mut map) = world(&rows);
        let nature = Nature::new(&facts);
        let boxes = HashMap::new();
        let mut edit = Edit { map: &mut map, facts: &facts, nature: &nature, boxes: &boxes, done: Vec::new() };
        assert_eq!(edit.respond([1, 5, 5], &mut HashSet::new()), Answer::After(2));
        edit.turn([1, 5, 5]);
        edit.spread_power([3, 5, 5], &mut HashSet::new());
        edit.spread_power([5, 5, 5], &mut HashSet::new());
        assert_eq!([edit.wire_level([3, 5, 5]), edit.wire_level([5, 5, 5])], [15, 0]);
        assert!(edit.power([4, 6, 5], true) > 0, "but other things have power from dust through stone");
        assert_eq!(edit.urgency([1, 5, 5]), -2);
    }
}
