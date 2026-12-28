//! Blocks that a piston moves. The server only says that a piston acts and sends the outcome three ticks later.

use std::collections::BTreeSet;

use frost_physics::{Body, World, sweep};
use frost_world::{Aabb, BlockTable, flags, gives_way, train};
use glam::{DVec3, IVec3, Mat4, Vec3};

use crate::art::Paint;
use crate::bodies::Stage;
use crate::game::Game;

/// Down, up, north, south, west, east, as the server numbers them.
const SIDES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
/// Ticks for a block to its new place.
const TIME: u32 = 2;

#[derive(Debug)]
pub struct Moving {
    piston: IVec3,
    from: IVec3,
    toward: IVec3,
    /// What is drawn on the way.
    state: u16,
    /// The block that this becomes at last, and where.
    end: (IVec3, u16),
    age: u32,
    light: [u8; 2],
}

impl Moving {
    /// How far it is on its way.
    fn way(&self, partial: f32) -> f64 {
        f64::from(((self.age as f32 - 1.0 + partial) / TIME as f32).clamp(0.0, 1.0))
    }

    /// What is solid of it, `way` blocks from its old place.
    fn solids(&self, table: &BlockTable, way: f64) -> impl Iterator<Item = Aabb> {
        let at = self.from.as_dvec3() + self.toward.as_dvec3() * way;
        table.collision(self.state).iter().map(move |b| std::array::from_fn(|i| b[i] + at[i % 3]))
    }
}

impl Game {
    /// `action`: 0 extends, 1 pulls back, 2 pulls back and leaves the block behind.
    pub(crate) fn piston(&mut self, pos: [i32; 3], action: u8, side: u8) {
        let piston = IVec3::from(pos);
        let look = self.look.clone();
        let table = &look.table;
        let Some(toward) = SIDES.get(usize::from(side)).copied() else { return };
        let Some(state) = self.map.block(pos).filter(|&s| table.property(s, "extended").is_some()) else { return };
        // Whatever this piston has moved so far is there now.
        self.arrive(|m| m.piston == piston);
        let sticky = table.block(state).name == "sticky_piston";
        let kind = if sticky { "sticky" } else { "normal" };
        let facing = table.property(state, "facing").unwrap_or_default().to_owned();
        let head = table.find("piston_head").unwrap_or_default();
        let head = table.with(table.with(table.with(head, "facing", &facing), "type", kind), "short", "false");
        let front = piston + toward;
        let (blocks, by) = if action == 0 {
            let state = self.map.block(front.to_array()).unwrap_or(0);
            let train = || train(&self.map, table, front.to_array(), toward.to_array(), pos);
            let blocks = if gives_way(table, state) { Some(BTreeSet::new()) } else { train() };
            // The server knows better, and tells the outcome.
            let Some(blocks) = blocks else { return };
            (blocks, toward)
        } else {
            self.set_block(front.to_array(), 0);
            let pulled = front + toward;
            let state = self.map.block(pulled.to_array()).unwrap_or(0);
            let facts = table.state(state);
            let pulls = sticky && action == 1 && !facts.is(flags::AIR | flags::POPS | flags::PUSH_ONLY);
            let blocks = pulls.then(|| train(&self.map, table, pulled.to_array(), (-toward).to_array(), pos)).flatten();
            (blocks.unwrap_or_default(), -toward)
        };
        let blocks: Vec<_> = blocks.into_iter().map(|p| (p, self.map.block(p).unwrap_or(0))).collect();
        for (pos, _) in &blocks {
            self.set_block(*pos, 0);
        }
        // Holds the place, without a picture and without anything solid.
        let holder = table.find("moving_piston").unwrap_or_default();
        for (pos, state) in blocks {
            let from = IVec3::from(pos);
            self.set_block((from + by).to_array(), holder);
            let light = self.light_near(from + by);
            self.moving.push(Moving { piston, from, toward: by, state, end: (from + by, state), age: 0, light });
        }
        let base = table.with(state, "extended", "true");
        self.set_block(pos, base);
        let (from, end) = if action == 0 {
            self.set_block(front.to_array(), holder);
            (piston, (front, head))
        } else {
            (front, (piston, table.with(state, "extended", "false")))
        };
        let light = self.light_near(front);
        self.moving.push(Moving { piston, from, toward: by, state: head, end, age: 0, light });
    }

    /// Where a block has just been it is still dark, so what is around counts as well.
    fn light_near(&self, pos: IVec3) -> [u8; 2] {
        let all = SIDES.into_iter().chain([IVec3::ZERO]).map(|side| self.map.light((pos + side).to_array()));
        all.fold([0; 2], |a, b| [a[0].max(b[0]), a[1].max(b[1])])
    }

    /// Ends the way of the blocks that `which` chooses.
    fn arrive(&mut self, which: impl Fn(&Moving) -> bool) {
        self.put_down(&which);
        self.moving.retain(|m| !which(m));
    }

    fn put_down(&mut self, which: impl Fn(&Moving) -> bool) {
        let holder = self.look.table.find("moving_piston").map(|s| self.look.table.state(s).block);
        for i in 0..self.moving.len() {
            let Moving { end: (pos, state), piston, .. } = self.moving[i];
            let there = self.map.block(pos.to_array()).map(|s| self.look.table.state(s).block);
            // Something else may have come there since.
            if which(&self.moving[i]) && (there == holder || pos == piston && there.is_some()) {
                self.set_block(pos.to_array(), state);
            }
        }
    }

    /// Moves on what pistons move, and the player with it.
    pub(crate) fn tick_pistons(&mut self) {
        // The mesh of the arrived blocks is not ready in the same moment.
        self.moving.retain(|m| m.age <= TIME);
        if self.moving.is_empty() {
            self.solids.clear();
            return;
        }
        for m in &mut self.moving {
            m.age += 1;
            // Later the place is dark, because it is solid.
            if m.age <= TIME {
                m.light = self.map.light(m.end.0.to_array());
            }
        }
        let table = &self.look.table;
        let world = World { map: &self.map, table, surfaces: &self.surfaces, on_lava: false, moving: &[] };
        let p = &mut self.player;
        if self.me.vehicle.is_none() && !p.spectator() {
            push(&mut p.body, &world, &self.moving);
        }
        self.solids.clear();
        self.solids.extend(self.moving.iter().filter(|m| m.age <= TIME).flat_map(|m| m.solids(table, m.way(1.0))));
        // They stay in the list for one more tick, to be drawn until the world shows them.
        self.put_down(|m| m.age > TIME);
    }
}

/// Seen on a server: whoever is in the way ends up a hundredth of a block before it. Slime throws with one block per tick.
fn push(body: &mut Body, world: &World, moving: &[Moving]) {
    let mut by = DVec3::ZERO;
    for m in moving.iter().filter(|m| m.age <= TIME) {
        let axis = (0..3).find(|&i| m.toward[i] != 0).unwrap_or(0);
        let ahead = m.toward[axis] > 0;
        let area = body.bounds();
        let name = &world.table.block(m.state).name;
        for (before, now) in m.solids(world.table, m.way(0.0)).zip(m.solids(world.table, m.way(1.0))) {
            let swept: Aabb = std::array::from_fn(|i| if i < 3 { before[i].min(now[i]) } else { before[i].max(now[i]) });
            let beside = |i: usize| swept[i] >= area[i + 3] - 1e-7 || swept[i + 3] <= area[i] + 1e-7;
            // Honey takes along what stands on it.
            let carried = name == "honey_block" && axis != 1 && body.on_ground && (area[1] - now[4]).abs() < 1e-3;
            let step = if !(0..3).any(beside) {
                if name == "slime_block" {
                    body.velocity[axis] = f64::from(m.toward[axis]);
                }
                if ahead { now[axis + 3] - area[axis] + 0.01 } else { now[axis] - area[axis + 3] - 0.01 }
            } else if carried && !beside(0) && !beside(2) {
                f64::from(m.toward[axis]) / f64::from(TIME)
            } else {
                continue;
            };
            let step = step.clamp(-0.51, 0.51);
            if step.abs() > by[axis].abs() {
                by[axis] = step;
            }
        }
    }
    if by != DVec3::ZERO {
        body.position += sweep(world, body.bounds(), by);
    }
}

impl Stage<'_> {
    pub fn pistons(&mut self) {
        let game = self.game;
        let table = &game.look.table;
        for m in &game.moving {
            let way = m.way(self.partial);
            // A pushed-in arm would come out behind its piston.
            let arm = table.property(m.state, "short").is_some();
            let out = if m.from == m.piston { way } else { 1.0 - way };
            let state = if arm && out < 0.5 { table.with(m.state, "short", "true") } else { m.state };
            let at = m.from.as_dvec3() + m.toward.as_dvec3() * way - self.eyes;
            let mut place = Mat4::from_translation(at.as_vec3());
            if m.age > TIME {
                // Within the block of the world, which hides it as soon as it is drawn.
                place *= Mat4::from_translation(Vec3::splat(0.001)) * Mat4::from_scale(Vec3::splat(0.998));
            }
            self.art.block(state, place, Paint::new(m.light), self.scene);
        }
    }
}
