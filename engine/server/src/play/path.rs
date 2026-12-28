//! Ways for creatures on foot.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use frost_world::{BlockTable, ChunkMap, Fluid};

/// Places looked at until the best way so far has to do.
const MOST: usize = 400;

pub struct Ground<'a> {
    pub map: &'a ChunkMap,
    pub table: &'a BlockTable,
    /// Blocks that a creature is high, at least one.
    pub height: i32,
    /// Whether it opens doors.
    pub opens: bool,
}

/// Doors that open by hand.
pub fn is_door(name: &str) -> bool {
    name.ends_with("_door") && name != "iron_door"
}

impl Ground<'_> {
    fn state(&self, pos: [i32; 3]) -> u16 {
        self.map.block(pos).unwrap_or(0)
    }

    /// The top of what is solid in a block, 0 for nothing.
    fn top(&self, pos: [i32; 3]) -> f64 {
        let state = self.state(pos);
        if self.opens && is_door(&self.table.block(state).name) {
            return 0.0;
        }
        self.table.collision(state).iter().map(|b| b[4]).fold(0.0, f64::max)
    }

    fn hurts(&self, pos: [i32; 3]) -> bool {
        let state = self.state(pos);
        let name = self.table.block(state).name.as_str();
        self.table.state(state).fluid == Fluid::Lava
            || matches!(
                name,
                "fire" | "soul_fire" | "cactus" | "sweet_berry_bush" | "magma_block" | "powder_snow" | "wither_rose"
            )
            || name.ends_with("campfire")
    }

    /// The height at which a creature stands with its feet in a block, if it can.
    pub fn floor(&self, [x, y, z]: [i32; 3]) -> Option<f64> {
        self.map.block([x, y, z])?;
        let own = self.top([x, y, z]);
        if own > 0.5 || (1..self.height).any(|h| self.top([x, y + h, z]) > 0.0) || self.hurts([x, y, z]) {
            return None;
        }
        let under = [x, y - 1, z];
        if self.hurts(under) {
            return None;
        }
        if own > 0.0 {
            return Some(f64::from(y) + own);
        }
        let below = self.top(under);
        let swims = [[x, y, z], under].iter().any(|p| self.table.state(self.state(*p)).fluid == Fluid::Water);
        // Fences are higher than their block, so nobody walks on them.
        ((0.5..=1.0).contains(&below) || swims).then_some(f64::from(y) - 1.0 + if swims { 1.0 } else { below })
    }

    /// The first place at or below one where a creature can stand.
    pub fn settle(&self, [x, y, z]: [i32; 3], deep: i32) -> Option<[i32; 3]> {
        (0..=deep).map(|d| [x, y - d, z]).find(|p| self.floor(*p).is_some())
    }

    fn next(&self, from: [i32; 3], out: &mut Vec<([i32; 3], u32)>) {
        let Some(level) = self.floor(from) else { return };
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let side = [from[0] + dx, from[1], from[2] + dz];
            let up = [side[0], side[1] + 1, side[2]];
            let to = if self.floor(side).is_some() {
                Some(side)
            } else if self.top([from[0], from[1] + self.height, from[2]]) == 0.0
                && self.floor(up).is_some_and(|f| f - level < 1.2)
            {
                Some(up)
            } else if (0..self.height).all(|h| self.top([side[0], side[1] + h, side[2]]) == 0.0) && !self.hurts(side) {
                self.settle([side[0], side[1] - 1, side[2]], 2)
            } else {
                None
            };
            if let Some(to) = to {
                let wet = self.table.state(self.state(to)).fluid == Fluid::Water;
                out.push((to, 1 + to[1].abs_diff(from[1]) + if wet { 6 } else { 0 }));
            }
        }
    }

    /// The way to a place or as near to it as possible, without the first step, on which the creature is already.
    pub fn way(&self, from: [i32; 3], to: [i32; 3]) -> Vec<[i32; 3]> {
        let far = |p: [i32; 3]| p.iter().zip(to).map(|(a, b)| a.abs_diff(b)).sum::<u32>();
        let Some(from) = self.settle(from, 1).or_else(|| self.settle([from[0], from[1] + 1, from[2]], 0)) else {
            return Vec::new();
        };
        let mut known = HashMap::from([(from, (0, from))]);
        let mut open = BinaryHeap::from([(Reverse(far(from)), from)]);
        let mut best = (far(from), from);
        let mut near = Vec::new();
        while let Some((_, at)) = open.pop() {
            if at == to || known.len() > MOST {
                break;
            }
            near.clear();
            self.next(at, &mut near);
            let cost = known[&at].0;
            for &(next, more) in &near {
                let cost = cost + more;
                if known.get(&next).is_some_and(|k| k.0 <= cost) {
                    continue;
                }
                known.insert(next, (cost, at));
                open.push((Reverse(cost + far(next)), next));
                best = best.min((far(next), next));
            }
        }
        let mut way = Vec::new();
        let mut at = best.1;
        while at != from {
            way.push(at);
            at = known[&at].1;
        }
        way.reverse();
        way
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_around_a_wall_and_up_a_step() {
        let (facts, mut map) = crate::nature::tests::world();
        let (table, stone) = (&facts.table, 1);
        // A wall with a gap at its end, and behind it ground that is one higher.
        for z in 0..15 {
            for y in 1..4 {
                map.set_block([8, y, z], stone);
            }
        }
        for z in 0..16 {
            map.set_block([12, 1, z], stone);
        }
        let ground = Ground { map: &map, table, height: 2, opens: false };
        let way = ground.way([4, 1, 2], [12, 2, 2]);
        assert_eq!(way.last(), Some(&[12, 2, 2]));
        assert!(way.contains(&[8, 1, 15]), "{way:?}");
        // Behind bars it goes as near as it can.
        map.set_block([8, 1, 15], stone);
        map.set_block([8, 2, 15], stone);
        let way = Ground { map: &map, table, height: 2, opens: false }.way([4, 1, 2], [12, 2, 2]);
        assert_eq!(way.last(), Some(&[7, 1, 2]));
    }
}
