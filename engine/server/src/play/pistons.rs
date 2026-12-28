//! Pistons. The player's client moves the picture by itself, it only hears that a piston acts and how it ended.

use std::collections::{BTreeSet, HashMap};

use frost_net::Writer;
use frost_world::{gives_way, train};
use glam::DVec3;

use super::{World, middle};
use crate::circuit::Part;
use crate::place::{NAMES, beside};

type Pos = [i32; 3];

/// Ticks from the start to the end of a move.
const TIME: i64 = 3;

/// Blocks on their way.
pub struct Push {
    piston: Pos,
    extends: bool,
    due: i64,
    /// What will be where.
    after: Vec<(Pos, u16)>,
}

impl World {
    /// Moves a piston if its power says so.
    pub(super) fn drive(&mut self, pos: Pos) {
        let Some(state) = self.map.block(pos) else { return };
        let table = &self.facts.table;
        let Some(extended) = table.property(state, "extended").map(|e| e == "true") else { return };
        let side = table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(0);
        if self.edit().drives(pos, side) == extended {
            return;
        }
        let running = self.pushes.iter().position(|p| p.piston == pos);
        if !extended {
            return self.extend(pos, state, side);
        }
        match running {
            Some(i) if !self.pushes[i].extends => {}
            // Too short a pulse: a sticky piston leaves behind what it has pushed.
            Some(i) => {
                // What arrives wakes this piston again, which must not pull then.
                self.pushes.push(Push { piston: pos, extends: false, due: i64::MAX, after: Vec::new() });
                self.arrive(i);
                self.pushes.retain(|p| p.piston != pos || p.due != i64::MAX);
                self.retract(pos, state, side, false);
            }
            None => self.retract(pos, state, side, true),
        }
    }

    fn extend(&mut self, pos: Pos, state: u16, side: usize) {
        let front = beside(pos, side);
        let Some(there) = self.map.block(front) else { return };
        let table = &self.facts.table;
        let blocks = if gives_way(table, there) {
            Some(BTreeSet::new())
        } else {
            train(&self.map, table, front, beside([0; 3], side), pos)
        };
        let Some(blocks) = blocks else { return };
        let base = table.with(state, "extended", "true");
        let kind = if table.block(state).name == "sticky_piston" { "sticky" } else { "normal" };
        let head = format!("piston_head[facing={},short=false,type={kind}]", NAMES[side]);
        let end = (front, table.read_state(&head).unwrap_or(0));
        self.show_push(pos, 0, side);
        self.start(pos, base, true, &blocks, side, end);
        self.tone("block.piston.extend", middle(pos), 0.5, 4, 0.7);
    }

    fn retract(&mut self, pos: Pos, state: u16, side: usize, pulls: bool) {
        let table = &self.facts.table;
        let front = beside(pos, side);
        let Some(head) = self.map.block(front) else { return };
        let is_head = table.block(head).name == "piston_head";
        let back = table.with(state, "extended", "false");
        if !is_head {
            // Something took the head away.
            return self.change(&[(pos, back)]);
        }
        let pulls = pulls && table.block(state).name == "sticky_piston";
        let pulled = beside(front, side);
        // Without the head there is room.
        self.map.set_block(front, 0);
        let there = self.map.block(pulled).unwrap_or(0);
        let holds = pulls && !gives_way(table, there) && !table.state(there).is(frost_world::flags::PUSH_ONLY);
        let blocks = holds.then(|| train(&self.map, table, pulled, beside([0; 3], side ^ 1), pos)).flatten();
        self.map.set_block(front, head);
        self.show_push(pos, if pulls { 1 } else { 2 }, side);
        self.start(pos, state, false, &blocks.unwrap_or_default(), side, (pos, back));
        self.tone("block.piston.contract", middle(pos), 0.5, 4, 0.65);
    }

    fn show_push(&self, pos: Pos, action: u8, side: usize) {
        let block = self.map.block(pos).map_or(0, |s| self.facts.table.state(s).block);
        if let Some(player) = &self.player {
            player.send(&Writer::packet(8).block_pos(pos).u8(action).u8(side as u8).var(block.into()));
        }
    }

    /// `end` is what the piston itself leaves when it is done.
    fn start(&mut self, piston: Pos, base: u16, extends: bool, blocks: &BTreeSet<Pos>, side: usize, end: (Pos, u16)) {
        let way = if extends { side } else { side ^ 1 };
        let table = &self.facts.table;
        let holder = table.read_state("moving_piston").unwrap_or(0);
        let mut now: HashMap<Pos, u16> = blocks.iter().map(|p| (*p, 0)).collect();
        if !extends {
            now.insert(beside(piston, side), 0);
        }
        let mut after = Vec::new();
        let goals: Vec<Pos> = blocks.iter().map(|p| beside(*p, way)).collect();
        for (from, to) in blocks.iter().zip(&goals) {
            now.insert(*to, holder);
            after.push((*to, self.map.block(*from).unwrap_or(0)));
        }
        if extends {
            now.insert(end.0, holder);
        }
        now.insert(piston, base);
        after.push(end);
        // Flowers and the like in the way break.
        let broken = now.iter().filter(|(p, s)| **s == holder && !blocks.contains(*p));
        let broken: Vec<_> = broken.map(|(p, _)| (*p, self.map.block(*p).unwrap_or(0))).collect();
        let broken: Vec<_> = broken.into_iter().filter(|b| b.1 != 0 && table.block(b.1).name != "piston_head").collect();
        self.shed(&broken);
        self.pushes.push(Push { piston, extends, due: self.time + TIME, after });
        let mut now: Vec<_> = now.into_iter().collect();
        now.sort_unstable();
        self.change(&now);
        let head = extends.then_some(end.0);
        self.shove(&goals.into_iter().chain(head).collect::<Vec<_>>(), way);
    }

    /// Takes creatures and things along. The player's client does that for the player.
    fn shove(&mut self, goals: &[Pos], way: usize) {
        let step = DVec3::from(beside([0; 3], way).map(f64::from));
        let meets = |area: &frost_world::Aabb| {
            let cell = |p: &Pos| (0..3).all(|i| area[i] < f64::from(p[i]) + 1.0 && area[i + 3] > f64::from(p[i]));
            goals.iter().any(cell)
        };
        let world = frost_physics::World {
            map: &self.map,
            table: &self.facts.table,
            surfaces: &self.ways.surfaces,
            on_lava: false,
            moving: &[],
        };
        for creature in &mut self.creatures {
            let area = creature.body.bounds();
            if meets(&area) {
                creature.body.position += frost_physics::sweep(&world, area, step);
            }
        }
        for thing in &mut self.lying {
            if meets(&thing.bounds()) {
                thing.position += frost_physics::sweep(&world, thing.bounds(), step);
                thing.still = false;
            }
        }
    }

    /// Ends what is due, or everything.
    pub(super) fn finish_pushes(&mut self, all: bool) {
        while let Some(i) = self.pushes.iter().position(|p| all || p.due <= self.time) {
            self.arrive(i);
        }
    }

    fn arrive(&mut self, which: usize) {
        let push = self.pushes.remove(which);
        // Something else may have come there since.
        let mut after = push.after;
        after.retain(|(pos, _)| match self.name_at(*pos) {
            "moving_piston" => true,
            name => *pos == push.piston && name.ends_with("piston"),
        });
        self.change(&after);
        for (pos, state) in after {
            if self.edit().part(state) == Part::Observer {
                self.wait(pos, false, 2);
            }
        }
    }
}
