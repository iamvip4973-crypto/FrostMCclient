//! Where and when creatures appear.

use frost_world::Fluid;
use glam::DVec3;

use super::creatures::Mind;
use super::path::Ground;
use super::{World, chunk_of};
use crate::grow::{chance, upto};
use crate::land::random::Random;

/// How many of each category are around a player at most, in 17 by 17 chunks.
const MOST: [(&str, usize); 6] = [
    ("monster", 70),
    ("creature", 10),
    ("ambient", 15),
    ("water_creature", 5),
    ("underground_water_creature", 5),
    ("water_ambient", 20),
];

/// Whether slimes live deep under a chunk: one of ten, by the formula that Minecraft's wiki gives, with Java's random numbers.
fn has_slimes(seed: i64, [x, z]: [i32; 2]) -> bool {
    let mixed = i64::from(x.wrapping_mul(x).wrapping_mul(0x4C_1906))
        .wrapping_add(x.wrapping_mul(0x005A_C0DB).into())
        .wrapping_add(i64::from(z.wrapping_mul(z)).wrapping_mul(0x43_07A7))
        .wrapping_add(z.wrapping_mul(0x5_F24F).into());
    let first = (seed.wrapping_add(mixed) ^ 0x3AD8_025F) ^ 0x5_DEEC_E66D;
    let next = (first & ((1 << 48) - 1)).wrapping_mul(0x5_DEEC_E66D).wrapping_add(11) & ((1 << 48) - 1);
    (next >> 17) as i32 % 10 == 0
}

impl World {
    /// The first free block above everything in a column.
    pub(super) fn top(&self, x: i32, z: i32) -> Option<i32> {
        let chunk = self.map.chunk([x >> 4, z >> 4])?;
        let index = |y: usize| frost_world::Blocks::index((x & 15) as usize, y, (z & 15) as usize);
        let (i, section) = chunk.sections.iter().enumerate().rev().find(|(_, s)| (0..16).any(|y| s.blocks.get(index(y)) != 0))?;
        let y = (0..16).rev().find(|y| section.blocks.get(index(*y)) != 0)?;
        Some((self.map.min_section + i as i32) * 16 + y as i32 + 1)
    }

    /// Whether a kind may appear at a place.
    fn suits(&self, species: usize, pos: [i32; 3], random: &mut Random) -> bool {
        let own = &self.kinds.species[species];
        let [x, y, z] = pos;
        let table = &self.facts.table;
        let Some(state) = self.map.block(pos) else { return false };
        let water = table.state(state).fluid == Fluid::Water;
        let [lamps, sky] = self.lights(pos);
        let dark = lamps == 0 && sky <= upto(random, 31) && sky - self.dusk() <= upto(random, 7);
        if own.mind == Mind::Swims || own.name == "drowned" {
            let above = self.map.block([x, y + 1, z]).is_some_and(|s| table.state(s).fluid == Fluid::Water);
            let fits = match own.name.as_str() {
                "glow_squid" => y <= 30 && lamps + sky == 0,
                "drowned" => dark && upto(random, 39) == 0 && y < 58,
                _ => (50..=62).contains(&y),
            };
            return water && above && fits;
        }
        let height = own.height().ceil().max(1.0) as i32;
        let ground = Ground { map: &self.map, table, height, opens: false };
        if water || table.state(state).fluid != Fluid::None || ground.floor(pos) != Some(y.into()) {
            return false;
        }
        let half = own.width() / 2.0;
        let [cx, cy, cz] = super::middle(pos);
        let area = [cx - half, cy + 0.01, cz - half, cx + half, cy + own.height(), cz + half];
        let space = frost_physics::World { map: &self.map, table, surfaces: &self.ways.surfaces, on_lava: false, moving: &[] };
        if !frost_physics::boxes(&space, area).is_empty() {
            return false;
        }
        let under = &table.block(self.map.block([x, y - 1, z]).unwrap_or(0)).name;
        match own.mind {
            Mind::Timid | Mind::Defends if own.category == "creature" => {
                let name = own.name.as_str();
                let plural = if name == "wolf" { "wolves".to_owned() } else { format!("{name}s") };
                let plural = if name == "fox" { "foxes".to_owned() } else { plural };
                let tag = format!("{plural}_spawnable_on");
                let tag = if self.facts.tag("block", &tag).is_empty() { "animals_spawnable_on" } else { &tag };
                lamps.max(sky) > 8 && self.facts.tagged("block", tag, under)
            }
            Mind::Flies => y < 63 && lamps.max(sky - self.dusk()) <= upto(random, 3),
            Mind::Hops => {
                let biome = self.facts.name("worldgen/biome", self.biome(pos) as u16).unwrap_or("");
                let swamp = biome.contains("swamp") && (51..70).contains(&y) && lamps.max(sky - self.dusk()) <= upto(random, 7);
                swamp || y < 40 && has_slimes(self.works.seed(), [x >> 4, z >> 4]) && upto(random, 9) == 0
            }
            _ => dark && (own.name != "husk" || sky > 0),
        }
    }

    /// Animals for a chunk that nobody has seen before. The same ones each time until they are saved.
    pub(super) fn populate(&mut self, pos: [i32; 2]) {
        let mixed = i64::from(pos[0]).wrapping_mul(341_873_128_712) ^ i64::from(pos[1]).wrapping_mul(132_897_987_541);
        let mut random = Random::new(self.works.seed() ^ mixed);
        let corner = pos.map(|v| v * 16);
        let Some(y) = self.top(corner[0] + 8, corner[1] + 8) else { return };
        let biome = self.biome([corner[0] + 8, y, corner[1] + 8]);
        let Some((lists, much)) = self.kinds.biomes.get(biome) else { return };
        let (much, list) = (*much, lists.get("creature").cloned().unwrap_or_default());
        while chance(&mut random, much) {
            let Some(entry) = self.choose(&list, &mut random).copied() else { return };
            let count = entry.count[0] + upto(&mut random, entry.count[1] - entry.count[0]);
            let mut place = [upto(&mut random, 15), upto(&mut random, 15)];
            for _ in 0..count {
                for _ in 0..4 {
                    let [x, z] = [corner[0] + place[0], corner[1] + place[1]];
                    // Grass and flowers do not matter, treetops do: animals begin on the ground.
                    let at =
                        self.top(x, z).and_then(|y| (y - 1..=y).find(|y| self.suits(entry.species, [x, *y, z], &mut random)));
                    place = place.map(|v| (v + upto(&mut random, 10) - 5).clamp(0, 15));
                    if let Some(y) = at {
                        let one = self.creature(entry.species, DVec3::from(super::middle([x, y, z])), &mut random);
                        self.creatures.push(one);
                        self.homes.insert(pos);
                        break;
                    }
                }
            }
        }
    }

    /// New ones out of sight of the player, as long as there are not too many.
    pub(super) fn appear(&mut self) {
        let Some(player) = &self.player else { return };
        let own = DVec3::from(player.position);
        let center = chunk_of(player.position);
        let near = |p: &[i32; 2]| (p[0] - center[0]).abs().max((p[1] - center[1]).abs()) <= 8;
        let chunks: Vec<[i32; 2]> = self.map.positions().filter(near).collect();
        let mut random = std::mem::replace(&mut self.ways.random, Random::new(0));
        for (category, most) in MOST {
            // Animals live long, so they come rarely.
            if category == "monster" && self.difficulty == 0 || category == "creature" && self.time % 400 != 0 {
                continue;
            }
            let there = |s: &&super::Creature| self.kinds.species[s.species].category == category;
            let mut free = (most * chunks.len() / 289).saturating_sub(self.creatures.iter().filter(there).count());
            for chunk in &chunks {
                if free == 0 {
                    break;
                }
                let [x, z] = chunk.map(|v| v * 16 + upto(&mut random, 15));
                let bottom = self.map.min_section * 16;
                let Some(top) = self.top(x, z) else { continue };
                let y = bottom + upto(&mut random, top - bottom);
                free = free.saturating_sub(self.group(category, [x, y, z], own, free, &mut random));
            }
        }
        self.ways.random = random;
    }

    /// Cages near the player make up to four monsters every 10 to 40 seconds, as long as there are not six of them already.
    pub(super) fn open_cages(&mut self) {
        let Some(player) = self.player.as_ref().filter(|_| self.mode != super::SPECTATOR && self.difficulty > 0) else { return };
        let own = DVec3::from(player.position);
        let mut due = Vec::new();
        for (pos, cage) in self.boxes.iter_mut().filter_map(|(p, b)| Some((*p, b.cage.as_mut()?))) {
            if DVec3::from(super::middle(pos)).distance(own) < 16.0 {
                cage.1 -= 1;
                if cage.1 <= 0 {
                    due.push((pos, cage.0.clone()));
                }
            }
        }
        let mut random = std::mem::replace(&mut self.ways.random, Random::new(0));
        for (pos, kind) in due {
            let Some(species) = self.kinds.species.iter().position(|s| s.name == kind) else { continue };
            let middle = DVec3::from(super::middle(pos));
            let near = |c: &&super::Creature| c.species == species && (c.body.position - middle).abs().max_element() < 4.5;
            let mut any = self.creatures.iter().filter(near).count() >= 6;
            for _ in 0..if any { 0 } else { 4 } {
                let at =
                    [pos[0] + upto(&mut random, 8) - 4, pos[1] + upto(&mut random, 2) - 1, pos[2] + upto(&mut random, 8) - 4];
                if self.suits(species, at, &mut random) {
                    let one = self.creature(species, DVec3::from(super::middle(at)), &mut random);
                    self.creatures.push(one);
                    any = true;
                }
            }
            // Without room for a single one it tries again at once.
            if any && let Some(cage) = self.boxes.get_mut(&pos).and_then(|b| b.cage.as_mut()) {
                cage.1 = 200 + upto(&mut random, 600);
            }
        }
        self.ways.random = random;
    }

    /// A few of one kind. Returns how many there are.
    fn group(&mut self, category: &str, [x, y, z]: [i32; 3], own: DVec3, most: usize, random: &mut Random) -> usize {
        let state = self.map.block([x, y, z]).unwrap_or(0);
        if self.facts.table.is_full(state, 1) {
            return 0;
        }
        let mut count = 0;
        for _ in 0..3 {
            let mut place = [x, z];
            let mut chosen = None;
            for _ in 0..1 + upto(random, 3) {
                place = place.map(|v| v + upto(random, 5) - upto(random, 5));
                let pos = [place[0], y, place[1]];
                let at = DVec3::from(super::middle(pos));
                let far = at.distance(own);
                if !(24.0..128.0).contains(&far) || self.map.block(pos).is_none() {
                    continue;
                }
                let entry = chosen.or_else(|| {
                    let list = self.kinds.biomes.get(self.biome(pos))?.0.get(category)?;
                    self.choose(list, random).copied()
                });
                chosen = entry;
                let Some(entry) = entry else { break };
                if self.suits(entry.species, pos, random) {
                    let one = self.creature(entry.species, at, random);
                    self.creatures.push(one);
                    count += 1;
                    if count >= most.min(4) {
                        return count;
                    }
                }
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slimes_live_under_a_tenth_of_the_chunks() {
        let count = (0..10_000).filter(|i| has_slimes(1234, [i % 100 - 50, i / 100 - 50])).count();
        assert!((800..1200).contains(&count), "{count}");
    }
}
