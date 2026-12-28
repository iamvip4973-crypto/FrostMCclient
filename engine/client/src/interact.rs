//! Digging and placing blocks.

use std::collections::HashMap;

use frost_net::{Item, send};
use frost_world::{Aabb, BlockTable, ChunkMap, Fluid, State, flags};
use glam::{DVec3, IVec3, Vec3};
use serde_json::Value;

use crate::entities::Entity;
use crate::facts::{Facts, local};
use crate::game::Game;
use crate::sounds::Touch;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub block: [i32; 3],
    /// Down, up, north, south, west, east.
    pub face: u8,
    pub point: DVec3,
    pub inside: bool,
}

/// The first block outline on the way.
pub fn aim(map: &ChunkMap, table: &BlockTable, from: DVec3, look: Vec3, reach: f64) -> Option<Target> {
    let look = look.as_dvec3();
    let mut cell = from.floor().as_ivec3();
    let step = look.signum().as_ivec3();
    let per_block = look.abs().recip();
    let mut next = DVec3::select(look.cmpgt(DVec3::ZERO), from.ceil() - from, from - from.floor()) * per_block;
    // Exactly on a border the way to the next one is a whole block.
    next = DVec3::select(next.cmpgt(DVec3::ZERO), next, per_block);
    loop {
        let origin = cell.as_dvec3();
        let hit = table.outline(map.block(cell.to_array())?).iter().filter_map(|&[x1, y1, z1, x2, y2, z2]| {
            let (low, high) = (origin + DVec3::new(x1, y1, z1), origin + DVec3::new(x2, y2, z2));
            enter(low, high, from, look)
        });
        if let Some((distance, axis, inside)) = hit.min_by(|a, b| a.0.total_cmp(&b.0)) {
            if distance > reach {
                return None;
            }
            let positive = look[axis] > 0.0;
            let face = [[5, 4], [1, 0], [3, 2]][axis][usize::from(positive)];
            return Some(Target { block: cell.to_array(), face, point: from + look * distance, inside });
        }
        let axis = next.min_position();
        if next[axis] > reach {
            return None;
        }
        cell[axis] += step[axis];
        next[axis] += per_block[axis];
    }
}

/// The edges of what the boxes are together.
pub fn edges(boxes: &[Aabb]) -> Vec<[Vec3; 2]> {
    let cuts: [Vec<f64>; 3] = std::array::from_fn(|axis| {
        let mut cuts: Vec<f64> = boxes.iter().flat_map(|b| [b[axis], b[axis + 3]]).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        cuts
    });
    // Is there something between these cuts and the next ones?
    let full = |at: [usize; 3]| {
        (0..3).all(|i| (1..cuts[i].len()).contains(&at[i]))
            && boxes.iter().any(|b| (0..3).all(|i| b[i] < cuts[i][at[i]] && b[i + 3] >= cuts[i][at[i]]))
    };
    let mut edges = Vec::new();
    for axis in 0..3 {
        let [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
        for (i, j) in (0..cuts[u].len()).flat_map(|i| (0..cuts[v].len()).map(move |j| (i, j))) {
            let point = |along: usize| {
                let mut point = Vec3::ZERO;
                (point[axis], point[u], point[v]) = (cuts[axis][along] as f32, cuts[u][i] as f32, cuts[v][j] as f32);
                point
            };
            let mut start = None;
            for along in 1..=cuts[axis].len() {
                let [a, b, c, d] = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(du, dv)| {
                    let mut at = [along; 3];
                    (at[u], at[v]) = (i + du, j + dv);
                    full(at)
                });
                // Within a side, or within the whole, both halves are alike one way or the other.
                let edge = !((a == b && c == d) || (a == c && b == d));
                match (edge, start) {
                    (true, None) => start = Some(along - 1),
                    (false, Some(from)) => {
                        edges.push([point(from), point(along - 1)]);
                        start = None;
                    }
                    _ => {}
                }
            }
        }
    }
    edges
}

fn can_be_hit(e: &Entity) -> bool {
    let kind = e.kind.as_str();
    let thing = matches!(
        kind,
        "item_frame"
            | "glow_item_frame"
            | "painting"
            | "end_crystal"
            | "interaction"
            | "fireball"
            | "shulker_bullet"
            | "leash_knot"
            | "tnt"
            | "falling_block"
            | "armor_stand"
    );
    e.dying == 0 && (thing || e.is_living() || ["minecart", "_boat", "_raft"].iter().any(|k| kind.ends_with(k)))
}

/// Where a ray enters a box: distance, axis, and whether it starts inside.
pub fn enter(low: DVec3, high: DVec3, from: DVec3, look: DVec3) -> Option<(f64, usize, bool)> {
    let (mut near, mut far, mut axis) = (f64::NEG_INFINITY, f64::INFINITY, 0);
    for i in 0..3 {
        if look[i] == 0.0 {
            if !(low[i]..=high[i]).contains(&from[i]) {
                return None;
            }
            continue;
        }
        let (a, b) = ((low[i] - from[i]) / look[i], (high[i] - from[i]) / look[i]);
        if a.min(b) > near {
            (near, axis) = (a.min(b), i);
        }
        far = far.min(a.max(b));
    }
    (far >= near.max(0.0)).then_some((near.max(0.0), axis, near < 0.0))
}

/// Blocks that we changed before the server knew.
#[derive(Debug, Default)]
pub struct Guesses {
    sequence: i32,
    /// Number of the change and what the server has there as far as we know.
    open: HashMap<[i32; 3], (i32, u16)>,
}

impl Guesses {
    pub fn next(&mut self) -> i32 {
        self.sequence += 1;
        self.sequence
    }

    pub fn guess(&mut self, pos: [i32; 3], sequence: i32, before: u16) {
        self.open.entry(pos).or_insert((sequence, before)).0 = sequence;
    }

    /// The server tells of a block. `true` if our guess still stands.
    pub fn hears(&mut self, pos: [i32; 3], state: u16) -> bool {
        self.open.get_mut(&pos).map(|open| open.1 = state).is_some()
    }

    /// Everything the server has decided on, as it is now.
    pub fn settle(&mut self, sequence: i32) -> Vec<([i32; 3], u16)> {
        let mut settled = Vec::new();
        self.open.retain(|&pos, &mut (number, state)| {
            if number <= sequence {
                settled.push((pos, state));
            }
            number > sequence
        });
        settled
    }
}

#[derive(Debug, Default)]
pub struct Digging {
    pub block: Option<[i32; 3]>,
    /// 0 to 1.
    pub progress: f32,
    ticks: u32,
    /// Where the player tried to place a block, which one, and when.
    placed: Option<([[i32; 3]; 2], String, u64)>,
    /// Ticks until the next block can be started.
    pause: u32,
    /// Ticks until a held use key acts again.
    use_pause: u32,
    slot: usize,
}

/// Speed and whether the item gives the block's drops. `tagged` tells if a block is in a tag.
fn tool(facts: &Facts, item: Option<&Item>, block: &str, tagged: impl Fn(&str) -> bool) -> (f64, bool) {
    // shortcut: a tool component that a server put on an item is not used, only the usual one of its kind.
    let Some(tool) = item.map(|i| facts.component(i, "tool")).filter(|t| t.is_object()) else { return (1.0, false) };
    let names = |v: &Value| v.as_str().is_some_and(|id| id.strip_prefix('#').map_or(local(id) == block, &tagged));
    let rules = tool["rules"].as_array().into_iter().flatten();
    let rules = rules.filter(|r| names(&r["blocks"]) || r["blocks"].as_array().is_some_and(|l| l.iter().any(names)));
    let rules: Vec<_> = rules.collect();
    let speed = rules.iter().find_map(|r| r["speed"].as_f64()).or_else(|| tool["default_mining_speed"].as_f64());
    let correct = rules.iter().find_map(|r| r["correct_for_drops"].as_bool());
    (speed.unwrap_or(1.0), correct.unwrap_or(false))
}

impl Game {
    /// How much of a block one tick breaks.
    fn dig_speed(&self, state: &State) -> f32 {
        if state.hardness < 0.0 {
            return 0.0;
        }
        let block = &self.look.table.blocks[usize::from(state.block)].name;
        let tagged = |tag: &str| self.tagged("block", tag, state.block.into());
        let (mut speed, correct) = tool(&self.facts, self.held(), block, tagged);
        if speed > 1.0 {
            speed += self.attribute("mining_efficiency", 0.0);
        }
        speed *= 1.0 + 0.2 * f64::from(self.effect("haste").max(self.effect("conduit_power")));
        speed *= 0.3_f64.powi(self.effect("mining_fatigue").min(4));
        speed *= self.attribute("block_break_speed", 1.0);
        if self.player.body.eyes_in_water {
            speed *= self.attribute("submerged_mining_speed", 0.2);
        }
        if !self.player.body.on_ground {
            speed /= 5.0;
        }
        let drops = correct || !state.is(flags::NEEDS_TOOL);
        (speed / f64::from(state.hardness) / if drops { 30.0 } else { 100.0 }) as f32
    }

    /// Takes the block away before the server says so.
    fn break_block(&mut self, pos: [i32; 3], sequence: i32) {
        let Some(before) = self.map.block(pos) else { return };
        let table = &self.look.table;
        // Water stays where a block stood in it.
        let after = if table.state(before).fluid == Fluid::Water { table.find("water").unwrap_or(0) } else { 0 };
        self.guesses.guess(pos, sequence, before);
        self.set_block(pos, after);
        self.shatter(pos, before);
        self.block_noise(before, pos, Touch::Break);
    }

    pub(crate) fn stop_digging(&mut self) {
        if let Some(block) = self.digging.block.take() {
            self.send(&send::dig(send::Dig::Abort, block, 0, 0));
        }
        self.digging.progress = 0.0;
    }

    /// The attack key is down. `pressed` in this tick.
    pub(crate) fn dig(&mut self, held: bool, pressed: bool) {
        self.digging.pause = self.digging.pause.saturating_sub(1);
        let target = self.target.filter(|_| held);
        let Some(target) = target else {
            self.stop_digging();
            if pressed {
                self.swing();
            }
            return;
        };
        let state = self.map.block(target.block).unwrap_or(0);
        if self.digging.block != Some(target.block) || self.digging.slot != self.player.slot {
            self.stop_digging();
            if self.digging.pause > 0 && !pressed {
                return;
            }
            self.digging.slot = self.player.slot;
            self.swing();
            let sequence = self.guesses.next();
            self.send(&send::dig(send::Dig::Start, target.block, target.face, sequence));
            let creative = self.player.creative();
            if creative || self.dig_speed(self.look.table.state(state)) >= 1.0 {
                self.break_block(target.block, sequence);
                self.digging.pause = if creative { 5 } else { 0 };
                return;
            }
            self.digging.block = Some(target.block);
            self.digging.ticks = 0;
        }
        self.swing();
        self.chip(target.block, usize::from(target.face), state);
        if self.digging.ticks.is_multiple_of(4) {
            self.block_noise(state, target.block, Touch::Hit);
        }
        self.digging.ticks += 1;
        self.digging.progress += self.dig_speed(self.look.table.state(state));
        if self.digging.progress >= 1.0 {
            let sequence = self.guesses.next();
            self.send(&send::dig(send::Dig::Finish, target.block, target.face, sequence));
            self.break_block(target.block, sequence);
            self.digging.block = None;
            self.digging.progress = 0.0;
            self.digging.pause = 5;
        }
    }

    /// The use key is down. `pressed` in this tick.
    pub(crate) fn use_key(&mut self, held: bool, pressed: bool) {
        self.digging.use_pause = self.digging.use_pause.saturating_sub(1);
        if !held {
            if std::mem::take(&mut self.using) {
                self.riptide();
                self.send(&send::stop_using());
            }
            return;
        }
        if !pressed && (self.digging.use_pause > 0 || self.using) {
            return;
        }
        self.digging.use_pause = 4;
        if self.use_on_entity() {
            return;
        }
        let (yaw, pitch) = (self.player.yaw, self.player.pitch);
        let item = self.held().cloned();
        let kind = item.as_ref().map(|i| self.facts.item(i.id));
        let places = kind.is_some_and(|k| k.block.is_some());
        let lasts = item.as_ref().is_some_and(|i| {
            ["consumable", "blocks_attacks", "charged_projectiles", "kinetic_weapon"]
                .iter()
                .any(|c| self.facts.component(i, c).is_object())
                || matches!(
                    self.facts.item(i.id).name.as_str(),
                    "bow" | "crossbow" | "trident" | "spyglass" | "goat_horn" | "brush"
                )
        });
        if let Some(target) = self.target {
            let cursor = (target.point - IVec3::from(target.block).as_dvec3()).as_vec3().to_array();
            if let Some(block) = kind.and_then(|k| k.block.clone()) {
                let side =
                    [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X][usize::from(target.face).min(5)];
                let next = (IVec3::from(target.block) + side).to_array();
                self.digging.placed = Some(([target.block, next], local(&block).to_owned(), self.ticks));
            }
            let sequence = self.guesses.next();
            self.send(&send::use_item_on(target.block, target.face, cursor, target.inside, sequence));
            let block = self.look.table.block(self.map.block(target.block).unwrap_or(0));
            if (block.interactive && self.player.body.pose != frost_physics::Pose::Sneaking) || places {
                self.swing();
                return;
            }
        }
        // shortcut: whether the block or the item takes the click is guessed from the item. The server decides in the end.
        if self.write_book() {
            return;
        }
        if item.is_some() {
            let sequence = self.guesses.next();
            self.send(&send::use_item(sequence, yaw, pitch));
            self.using = lasts;
        }
    }

    /// The nearest thing on the way that can be hit, if no block is before it. Its id and the place that was hit.
    pub(crate) fn aim_at_entity(&self, eyes: DVec3, look: Vec3) -> Option<(i32, DVec3)> {
        let reach = self.attribute("entity_interaction_range", 3.0);
        let reach = self.target.map_or(reach, |t| reach.min(t.point.distance(eyes)));
        let look = look.as_dvec3();
        let hits = self.crowd.all.values().filter(|e| can_be_hit(e) && e.vehicle != Some(self.player.entity_id));
        let hits = hits.filter_map(|e| {
            let [x1, y1, z1, x2, y2, z2] = e.bounds();
            enter(DVec3::new(x1, y1, z1), DVec3::new(x2, y2, z2), eyes, look).map(|h| (h.0, e.id))
        });
        let (distance, id) = hits.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|h| h.0 <= reach)?;
        Some((id, eyes + look * distance))
    }

    pub(crate) fn attack(&mut self) {
        let Some((id, _)) = self.target_entity else { return };
        if self.player.spectator() {
            return self.send(&send::watch(id));
        }
        self.send(&send::attack(id));
        self.swing();
        self.attacked_at = self.ticks;
    }

    /// Clicks on a mob or thing. `true` if the held item does nothing else.
    fn use_on_entity(&mut self) -> bool {
        let Some((id, at)) = self.target_entity else { return false };
        let Some(entity) = self.crowd.all.get(&id) else { return false };
        let place = (at - entity.position).to_array();
        // shortcut: these take any click. Whether others take the held item is only known to the server.
        let takes = matches!(
            entity.kind.as_str(),
            "villager" | "wandering_trader" | "armor_stand" | "item_frame" | "glow_item_frame" | "leash_knot"
        ) || ["horse", "donkey", "mule", "llama", "camel", "nautilus", "minecart", "boat", "raft"]
            .iter()
            .any(|k| entity.kind.contains(k))
            // With a saddle or harness they are for riding.
            || matches!(entity.kind.as_str(), "pig" | "strider" | "happy_ghast") && entity.equipment[6..].iter().any(Option::is_some);
        let sneaking = self.player.body.pose == frost_physics::Pose::Sneaking;
        self.send(&send::interact(id, place, sneaking));
        if takes {
            self.swing();
        }
        takes
    }

    pub fn pick_block(&mut self, data: bool) {
        if let Some((id, _)) = self.target_entity {
            self.send(&send::pick_entity(id, data));
        } else if let Some(target) = self.target {
            self.send(&send::pick_block(target.block, data));
        }
    }

    /// The server tells the sound of a block only to the players who did not place it.
    pub(crate) fn hear_placed(&mut self, pos: [i32; 3], state: u16) {
        let Some((places, block, at)) = &self.digging.placed else { return };
        if self.ticks > at + 20 {
            self.digging.placed = None;
        } else if places.contains(&pos) && self.look.table.block(state).name == *block {
            self.digging.placed = None;
            self.block_noise(state, pos, Touch::Place);
        }
    }

    pub(crate) fn swing(&mut self) {
        self.send(&send::punch());
        self.me.swing = self.me.swing.or(Some((0, false)));
        if self.player.swing.is_none_or(|t| t >= 3) {
            self.player.swing = Some(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_stand_until_the_server_has_decided() {
        let mut guesses = Guesses::default();
        let first = guesses.next();
        guesses.guess([0; 3], first, 7);
        let second = guesses.next();
        guesses.guess([1; 3], second, 8);
        assert!(guesses.hears([1; 3], 9), "our block stays visible");
        assert!(!guesses.hears([2; 3], 9));
        assert_eq!(guesses.settle(first), [([0; 3], 7)]);
        assert_eq!(guesses.settle(second), [([1; 3], 9)]);
    }

    #[test]
    fn boxes_that_touch_have_no_edge_between_them() {
        let cube = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        assert_eq!(edges(&[cube]).len(), 12);
        assert_eq!(edges(&[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0], [0.0, 0.5, 0.0, 1.0, 1.0, 1.0]]).len(), 12, "two slabs are a cube");
        // Stairs: a side of six corners twice, and what joins them.
        assert_eq!(edges(&[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0], [0.0, 0.5, 0.0, 0.5, 1.0, 1.0]]).len(), 18);
        assert!(edges(&[]).is_empty());
    }

    #[test]
    fn rays_enter_boxes_through_the_right_side() {
        let (low, high) = (DVec3::ZERO, DVec3::ONE);
        let hit = enter(low, high, DVec3::new(0.5, 3.0, 0.5), DVec3::NEG_Y);
        assert_eq!(hit, Some((2.0, 1, false)));
        assert_eq!(enter(low, high, DVec3::new(0.5, 3.0, 0.5), DVec3::Y), None);
        assert_eq!(enter(low, high, DVec3::new(0.5, 0.5, 0.5), DVec3::Y).map(|h| h.2), Some(true));
        assert_eq!(enter(low, high, DVec3::new(1.5, 3.0, 0.5), DVec3::NEG_Y), None);
    }
}
