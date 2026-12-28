//! Hoppers, droppers, dispensers, note blocks and TNT.

use frost_net::{Item, Writer};
use frost_physics::sweep;
use frost_world::Fluid;
use glam::DVec3;

use super::boxes::{Store, slots};
use super::{World, chunk_of, middle};
use crate::circuit::Part;
use crate::place::{NAMES, UP, beside};

type Pos = [i32; 3];

/// Ticks that a hopper rests after it has moved something.
const REST: i32 = 8;

/// TNT that burns.
// shortcut: it is gone when the world is left while it burns.
pub struct Primed {
    id: i32,
    position: DVec3,
    velocity: DVec3,
    left: i32,
}

impl Primed {
    fn bounds(&self) -> frost_world::Aabb {
        let p = self.position;
        [p.x - 0.49, p.y, p.z - 0.49, p.x + 0.49, p.y + 0.98, p.z + 0.49]
    }

    pub fn throw(&mut self, by: DVec3) {
        self.velocity += by;
    }

    pub fn area(&self) -> frost_world::Aabb {
        self.bounds()
    }
}

/// The voice that a note block has on a block.
fn voice(on: &str, tagged: impl Fn(&str) -> bool) -> &'static str {
    match on {
        "gold_block" => "bell",
        "clay" => "flute",
        "packed_ice" => "chime",
        "bone_block" => "xylophone",
        "iron_block" => "iron_xylophone",
        "soul_sand" => "cow_bell",
        "pumpkin" => "didgeridoo",
        "emerald_block" => "bit",
        "hay_block" => "banjo",
        "glowstone" => "pling",
        "sea_lantern" | "beacon" => "hat",
        _ if on.contains("glass") => "hat",
        _ if tagged("wool") => "guitar",
        _ if on == "gravel" || on.ends_with("concrete_powder") || tagged("sand") => "snare",
        _ if tagged("mineable/axe") => "bass",
        _ if tagged("mineable/pickaxe") => "basedrum",
        _ => "harp",
    }
}

impl World {
    /// Parts of circuits that do more than change their own state.
    pub(super) fn act(&mut self, pos: Pos) {
        let Some(state) = self.map.block(pos) else { return };
        match self.edit().part(state) {
            Part::Piston => self.drive(pos),
            Part::Note => self.play(pos),
            Part::Tnt => self.prime(pos, 80),
            _ => {}
        }
    }

    /// The sound of a note block, if there is room above it.
    pub(super) fn play(&mut self, pos: Pos) {
        if self.map.block(beside(pos, UP)) != Some(0) {
            return;
        }
        let Some(state) = self.map.block(pos) else { return };
        let table = &self.facts.table;
        let below = self.name_at(beside(pos, 0));
        let voice = voice(below, |tag| self.facts.tagged("block", tag, below));
        let note: f32 = table.property(state, "note").and_then(|n| n.parse().ok()).unwrap_or(0.0);
        if let Some(player) = &self.player {
            player.send(&Writer::packet(8).block_pos(pos).u8(0).u8(0).var(table.state(state).block.into()));
        }
        self.tone(&format!("block.note_block.{voice}"), middle(pos), 3.0, 2, ((note - 12.0) / 12.0).exp2());
    }

    // ---- Hoppers

    pub(super) fn feed_through(&mut self) {
        let ready = |(pos, store): (&Pos, &mut Store)| {
            let rest = store.rest.as_mut()?;
            *rest = (*rest - 1).max(0);
            (*rest == 0).then_some(*pos)
        };
        let mut ready: Vec<Pos> = self.boxes.iter_mut().filter_map(ready).collect();
        ready.sort_unstable();
        for pos in ready {
            let table = &self.facts.table;
            let state = self.map.block(pos).unwrap_or(0);
            if table.property(state, "enabled") != Some("true") {
                continue;
            }
            let to = table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(0);
            // First out, then in, both in the same tick.
            let out = self.hand_over(pos, beside(pos, to), to ^ 1);
            let above = beside(pos, UP);
            let taken = if slots(self.name_at(above)).is_some() { self.hand_over(above, pos, UP) } else { self.scoop(pos) };
            if (out || taken)
                && let Some(store) = self.boxes.get_mut(&pos)
            {
                store.rest = Some(REST);
            }
        }
    }

    /// One item from one box into another one, which it enters at `side`.
    fn hand_over(&mut self, from: Pos, to: Pos, side: usize) -> bool {
        if slots(self.name_at(to)).is_none() {
            return false;
        }
        for place in self.halves(from) {
            let Some(store) = self.boxes.get(&place) else { continue };
            // Out of a furnace comes only what is done, and empty buckets.
            let is_bucket = |i: &Item| self.facts.name("item", i.id) == Some("bucket");
            let may = |slot: usize, item: &Item| store.fire.is_none() || slot == 2 || slot == 1 && is_bucket(item);
            let all = store.items.iter().enumerate().filter_map(|(slot, i)| Some((slot, i.as_ref()?)));
            let all: Vec<_> = all.filter(|(slot, i)| may(*slot, i)).map(|(slot, i)| (slot, i.clone())).collect();
            for (slot, item) in all {
                if self.put_in(to, side, &Item { count: 1, ..item }) == 1 {
                    if let Some(store) = self.boxes.get_mut(&place) {
                        crate::bag::take(&mut store.items[slot], 1);
                    }
                    self.stocked(place);
                    return true;
                }
            }
        }
        false
    }

    /// Puts as much as fits into a box and says how much that was.
    fn put_in(&mut self, pos: Pos, side: usize, item: &Item) -> i32 {
        let limit = self.facts.stack(item.id);
        let is_box = self.facts.name("item", item.id).is_some_and(|n| n.ends_with("shulker_box"));
        let fuel = self.facts.component(item.id, "cooking_fuel")["burn_time"].as_str();
        let burns = fuel.is_some_and(|t| self.ways.burning.contains_key(t));
        let mut left = item.count;
        for place in self.halves(pos) {
            let name = self.name_at(place).to_owned();
            if is_box && name.ends_with("shulker_box") {
                continue;
            }
            let Some(new) = Store::new(&name) else { continue };
            let store = self.boxes.entry(place).or_insert(new);
            let slots = match store.fire {
                None => 0..store.items.len(),
                Some(_) if side == UP => 0..1,
                Some(_) if burns => 1..2,
                Some(_) => 0..0,
            };
            let was_empty = store.items.iter().all(Option::is_none);
            let before = left;
            for slot in &mut store.items[slots] {
                let there = slot.as_ref().map_or(0, |i| i.count);
                if slot.as_ref().is_some_and(|i| !i.stacks_with(item)) {
                    continue;
                }
                let more = (limit - there).clamp(0, left);
                if more > 0 {
                    *slot = Some(Item { count: there + more, ..item.clone() });
                    left -= more;
                }
            }
            if left < before {
                // A hopper does not hand on what it has got in the same moment.
                if was_empty && store.rest.is_some() {
                    store.rest = Some(REST);
                }
                self.stocked(place);
            }
        }
        item.count - left
    }

    /// Takes in what lies on a hopper.
    fn scoop(&mut self, pos: Pos) -> bool {
        let above = self.map.block(beside(pos, UP)).unwrap_or(0);
        if self.facts.table.is_full(above, 0) {
            return false;
        }
        let low = pos.map(f64::from);
        let lies = |t: &super::survive::Lying| {
            let b = t.bounds();
            t.worth == 0
                && t.item.count > 0
                && [0, 2].iter().all(|&i| b[i] < low[i] + 1.0 && b[i + 3] > low[i])
                && b[1] < low[1] + 2.0
                && b[4] > low[1] + 0.68
        };
        for i in 0..self.lying.len() {
            if lies(&self.lying[i]) {
                let item = self.lying[i].item.clone();
                let took = self.put_in(pos, UP, &item);
                if took > 0 {
                    // What has none left is taken away with the next look at what lies around.
                    self.lying[i].item.count -= took;
                    let thing = &self.lying[i];
                    if let Some(player) = self.player.as_ref().filter(|_| thing.shown && thing.item.count > 0) {
                        player.send(&thing.data());
                    }
                    return true;
                }
            }
        }
        false
    }

    /// What is in a box has changed, and not by the hand of the player.
    fn stocked(&mut self, pos: Pos) {
        self.stir(pos);
        if self.player.as_ref().and_then(|p| p.open.as_ref()).is_some_and(|o| o.3.contains(&pos)) {
            self.load_window();
            self.show_window();
        }
    }

    // ---- Droppers and dispensers

    // shortcut: shears, eggs of creatures, boats, armour, potions and fireworks are thrown like everything else.
    pub(super) fn dispense(&mut self, pos: Pos) {
        let Some(state) = self.map.block(pos) else { return };
        let table = &self.facts.table;
        let side = table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(0);
        let drops = self.name_at(pos) == "dropper";
        let full = |s: &Store| s.items.iter().enumerate().filter(|i| i.1.is_some()).map(|i| i.0).collect::<Vec<_>>();
        let full = self.boxes.get(&pos).map(full).unwrap_or_default();
        if full.is_empty() {
            return self.tone("block.dispenser.fail", middle(pos), 1.0, 4, 1.2);
        }
        let slot = full[self.ways.random.below(full.len() as u32) as usize];
        let Some(item) = self.boxes.get(&pos).and_then(|b| b.items[slot].clone()) else { return };
        let one = Item { count: 1, ..item };
        let front = beside(pos, side);
        if drops && slots(self.name_at(front)).is_some() {
            if self.put_in(front, side ^ 1, &one) == 1 {
                self.use_up(pos, slot);
            }
            return;
        }
        let name = self.facts.name("item", one.id).unwrap_or("").to_owned();
        let way = DVec3::from(beside([0; 3], side).map(f64::from));
        let mouth = DVec3::from(middle(pos)) + DVec3::Y * 0.5 + way * 0.7;
        let there = self.map.block(front).unwrap_or(0);
        let fluid = self.facts.table.state(there).fluid;
        let done = match name.as_str() {
            _ if drops => None,
            "arrow" | "spectral_arrow" | "tipped_arrow" => {
                self.launch(mouth, way + DVec3::Y * 0.1);
                self.tone("block.dispenser.launch", middle(pos), 1.0, 4, 1.2);
                self.use_up(pos, slot);
                return;
            }
            "tnt" => {
                self.kindle(front, 80);
                Some(None)
            }
            "flint_and_steel" => {
                // shortcut: it does not wear out, and lights nothing else as long as there is no fire.
                if self.name_at(front) == "tnt" {
                    return self.prime(front, 80);
                }
                return self.tone("block.dispenser.fail", middle(pos), 1.0, 4, 1.2);
            }
            "bone_meal" => self.fertilize(front).then_some(None),
            "water_bucket" | "lava_bucket" if self.facts.table.state(there).is(frost_world::flags::REPLACEABLE) => {
                let fluid = if name == "water_bucket" { Fluid::Water } else { Fluid::Lava };
                self.change(&[(front, self.nature.source(fluid))]);
                Some(self.facts.item("bucket", 1))
            }
            "bucket" if fluid != Fluid::None && there == self.nature.source(fluid) => {
                self.change(&[(front, 0)]);
                Some(self.facts.item(if fluid == Fluid::Water { "water_bucket" } else { "lava_bucket" }, 1))
            }
            _ => None,
        };
        self.use_up(pos, slot);
        match done {
            Some(Some(rest)) => {
                if self.put_in(pos, UP, &rest) == 0 {
                    self.spit(rest, mouth, way);
                }
            }
            Some(None) => {}
            None => self.spit(one, mouth, way),
        }
        self.tone("block.dispenser.dispense", middle(pos), 1.0, 4, 1.0);
    }

    fn use_up(&mut self, pos: Pos, slot: usize) {
        if let Some(store) = self.boxes.get_mut(&pos) {
            crate::bag::take(&mut store.items[slot], 1);
        }
        self.stocked(pos);
    }

    fn spit(&mut self, item: Item, mouth: DVec3, way: DVec3) {
        let random = &mut self.ways.random;
        let speed = 0.2 + random.double() * 0.1;
        let mut off = || (random.double() - random.double()) * 0.1;
        let velocity = way * speed + DVec3::new(off(), 0.2 + off(), off());
        self.throw(item, (mouth - DVec3::Y * 0.15).into(), velocity.into(), 10);
    }

    // ---- TNT

    /// Lights TNT that stands somewhere.
    pub(super) fn prime(&mut self, pos: Pos, ticks: i32) {
        if self.name_at(pos) == "tnt" {
            self.change(&[(pos, 0)]);
            self.kindle(pos, ticks);
        }
    }

    pub(super) fn kindle(&mut self, pos: Pos, ticks: i32) {
        self.last_id = self.last_id.wrapping_add(1).max(2);
        let angle = self.ways.random.double() * std::f64::consts::TAU;
        let [x, y, z] = middle(pos);
        let one = Primed {
            id: self.last_id,
            position: DVec3::new(x, y, z),
            velocity: DVec3::new(-angle.sin() * 0.02, 0.2, -angle.cos() * 0.02),
            left: ticks,
        };
        if let (Some(player), Some(kind)) = (&self.player, self.facts.number("entity_type", "tnt")) {
            let mut own = [3; 16];
            own[..4].copy_from_slice(&one.id.to_be_bytes());
            let packet = Writer::packet(1).var(one.id).raw(&own).var(kind).vec3(one.position.into());
            player.send(&packet.packed_vec3(one.velocity.into()).raw(&[0; 3]).var(0));
            player.send(&Writer::packet(102).var(one.id).u8(8).var(1).var(ticks).u8(255));
        }
        self.primed.push(one);
        self.tone("entity.tnt.primed", middle(pos), 1.0, 4, 1.0);
    }

    pub(super) fn burn_down(&mut self) {
        let world = frost_physics::World {
            map: &self.map,
            table: &self.facts.table,
            surfaces: &self.ways.surfaces,
            on_lava: false,
            moving: &[],
        };
        let mut due = Vec::new();
        self.primed.retain_mut(|one| {
            one.velocity.y -= 0.04;
            let step = sweep(&world, one.bounds(), one.velocity);
            let landed = step.y != one.velocity.y && one.velocity.y < 0.0;
            one.position += step;
            for axis in 0..3 {
                if step[axis] != one.velocity[axis] {
                    one.velocity[axis] = 0.0;
                }
            }
            one.velocity *= if landed { DVec3::new(0.686, 0.98, 0.686) } else { DVec3::splat(0.98) };
            one.left -= 1;
            if one.left <= 0 {
                due.push((one.id, one.position));
            }
            one.left > 0
        });
        for (id, at) in due {
            if let Some(player) = &self.player {
                player.send(&Writer::packet(79).var(1).var(id));
            }
            if self.map.chunk(chunk_of(at.into())).is_some() {
                self.explode(at + DVec3::Y * 0.06, 4.0, true);
            }
        }
    }
}
