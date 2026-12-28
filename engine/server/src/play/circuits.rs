//! Circuits in the world: their time, their sounds, and who stands on plates.

use frost_world::BlockTable;

use super::{SPECTATOR, World, middle};
use crate::circuit::Part;
use crate::nature::Edit;

impl World {
    pub(super) fn edit(&mut self) -> Edit<'_> {
        Edit { map: &mut self.map, facts: &self.facts, nature: &self.nature, boxes: &self.boxes, done: Vec::new() }
    }

    /// The time of a part of a circuit has come.
    pub(super) fn turn(&mut self, pos: [i32; 3]) {
        let Some(old) = self.map.block(pos) else { return };
        let mut edit = self.edit();
        match edit.part(old) {
            Part::Plate => return self.weigh(pos),
            Part::Thrower => return self.dispense(pos),
            _ => {}
        }
        let turn = edit.turn(pos);
        let mut done = edit.done;
        if let Some(level) = turn.level {
            self.boxes.entry(pos).or_default().level = level;
            if done.is_empty() {
                done.push((pos, old));
            }
        }
        self.settle(done);
        if let Some(ticks) = turn.again {
            self.wait(pos, false, ticks);
        }
        if self.name_at(pos).ends_with("_button") {
            self.snap(pos);
        }
    }

    /// Something in a block has changed that does not show in its state.
    pub(super) fn stir(&mut self, pos: [i32; 3]) {
        self.changed.insert([pos[0] >> 4, pos[2] >> 4]);
        let state = self.map.block(pos).unwrap_or(0);
        self.settle(vec![(pos, state)]);
    }

    /// Plates that somebody has just stepped on.
    pub(super) fn press(&mut self) {
        let mut found: Vec<[i32; 3]> = self.on_plates().into_iter().map(|(pos, _)| pos).collect();
        found.dedup();
        found.retain(|p| self.map.block(*p).is_some_and(|s| pressed(&self.facts.table, s) == 0));
        for pos in found {
            self.weigh(pos);
        }
    }

    /// Everything that stands on a plate, and whether it lives.
    fn on_plates(&self) -> Vec<([i32; 3], bool)> {
        let player = self.player.as_ref().filter(|p| self.mode != SPECTATOR && p.body.health > 0.0).map(|p| (p.position, true));
        let creatures = self.creatures.iter().filter(|c| c.alive()).map(|c| (c.body.position.to_array(), true));
        let items = self.lying.iter().map(|l| (l.position.to_array(), false));
        let all = player.into_iter().chain(creatures).chain(items);
        let all = all.map(|(p, lives)| ([p[0], p[1] + 0.01, p[2]].map(|v| v.floor() as i32), lives));
        let parts = &self.nature.circuit;
        all.filter(|(p, _)| self.map.block(*p).is_some_and(|s| parts.part(self.facts.table.state(s).block) == Part::Plate))
            .collect()
    }

    /// Presses a plate or lets it go.
    fn weigh(&mut self, pos: [i32; 3]) {
        let Some(old) = self.map.block(pos) else { return };
        let on = self.on_plates();
        let count = |all: bool| on.iter().filter(|(p, lives)| *p == pos && (all || *lives)).count();
        let table = &self.facts.table;
        let name = table.block(old).name.clone();
        let much = match name.as_str() {
            "light_weighted_pressure_plate" => count(true).min(15),
            "heavy_weighted_pressure_plate" => count(true).div_ceil(10).min(15),
            "stone_pressure_plate" | "polished_blackstone_pressure_plate" => count(false).min(1),
            _ => count(true).min(1),
        };
        let weighted = table.property(old, "power").is_some();
        let new = if weighted {
            table.with(old, "power", &much.to_string())
        } else {
            table.with(old, "powered", if much > 0 { "true" } else { "false" })
        };
        let before = pressed(table, old);
        if new != old {
            self.change(&[(pos, new)]);
        }
        if much > 0 {
            self.wait(pos, false, if weighted { 10 } else { 20 });
        }
        if (before > 0) != (much > 0) {
            self.snap(pos);
        }
    }

    /// The sound of a switch that has just moved.
    pub(super) fn snap(&mut self, pos: [i32; 3]) {
        let Some(state) = self.map.block(pos) else { return };
        let table = &self.facts.table;
        let name = table.block(state).name.as_str();
        let on = pressed(table, state) > 0;
        let of = |kinds: &str| {
            let stone = name.contains("stone");
            let material = if stone {
                "stone"
            } else if name.contains("weighted") {
                "metal"
            } else {
                "wooden"
            };
            format!("block.{material}_{kinds}.click_{}", if on { "on" } else { "off" })
        };
        let sound = match name {
            "note_block" => return self.play(pos),
            "lever" => "block.lever.click".to_owned(),
            "comparator" => "block.comparator.click".to_owned(),
            _ if name.ends_with("_button") => of("button"),
            _ if name.ends_with("_pressure_plate") => of("pressure_plate"),
            _ => return,
        };
        self.noise(&sound, middle(pos), 0.3);
    }

    /// A door, trapdoor or gate that a circuit has moved.
    pub(super) fn creak(&mut self, pos: [i32; 3]) {
        let Some(state) = self.map.block(pos) else { return };
        let table = &self.facts.table;
        let name = table.block(state).name.as_str();
        // The upper half of a door is silent.
        if name.ends_with("_door") && table.property(state, "half") == Some("upper") {
            return;
        }
        let kind = ["trapdoor", "fence_gate"].into_iter().find(|k| name.ends_with(k)).unwrap_or("door");
        let material = match name {
            _ if kind == "fence_gate" => "",
            _ if name.starts_with("iron") => "iron_",
            _ if name.contains("copper") => "copper_",
            _ => "wooden_",
        };
        let what = if table.property(state, "open") == Some("true") { "open" } else { "close" };
        self.noise(&format!("block.{material}{kind}.{what}"), middle(pos), 1.0);
    }
}

/// How strongly a switch is pressed.
fn pressed(table: &BlockTable, state: u16) -> u8 {
    let power = table.property(state, "power").and_then(|p| p.parse().ok()).unwrap_or(0);
    if table.property(state, "powered") == Some("true") { 15 } else { power }
}
