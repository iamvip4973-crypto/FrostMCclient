//! Blocks that hold something: chests, barrels and furnaces.

use frost_net::{Item, Nbt, Writer};
use frost_world::flags;
use glam::DVec3;

use super::World;
use crate::bag::{self, Kind};
use crate::facts::{Facts, short};
use crate::grow::chance;
use crate::place::{NAMES, beside, turned};
use crate::save::{self, compound};

/// The fire of a furnace. All numbers are ticks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fire {
    left: i32,
    whole: i32,
    done: i32,
    needs: i32,
    /// Experience that lies with what is baked.
    pub earned: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    pub items: Vec<Option<Item>>,
    pub fire: Option<Fire>,
    /// What a cage makes, and the ticks until it does.
    pub cage: Option<(String, i32)>,
    /// The strength of a comparator.
    pub level: u8,
    /// Ticks until a hopper moves something again.
    pub rest: Option<i32>,
}

/// How many slots a block has, if it is one of these. `true` for a furnace.
pub fn slots(name: &str) -> Option<(usize, bool)> {
    match name {
        "ender_chest" => None,
        "barrel" => Some((27, false)),
        "hopper" => Some((5, false)),
        "dispenser" | "dropper" => Some((9, false)),
        "furnace" | "blast_furnace" | "smoker" => Some((3, true)),
        _ => (name.ends_with("chest") || name.ends_with("shulker_box")).then_some((27, false)),
    }
}

fn inside(kind: &str) -> Nbt {
    compound([("entity", compound([("id", Nbt::String(format!("minecraft:{kind}")))]))])
}

impl Store {
    pub fn new(name: &str) -> Option<Self> {
        let (size, burns) = slots(name)?;
        Some(Self {
            items: vec![None; size],
            fire: burns.then(Fire::default),
            rest: (name == "hopper").then_some(0),
            ..Self::default()
        })
    }

    pub fn cage(kind: &str) -> Self {
        Self { cage: Some((kind.to_owned(), 20)), ..Self::default() }
    }

    /// The monster inside, for the player to see.
    pub fn show(&self, pos: [i32; 3], facts: &Facts) -> Option<Writer> {
        let (kind, _) = self.cage.as_ref()?;
        let id = facts.number("block_entity_type", "mob_spawner")?;
        Some(Writer::packet(7).block_pos(pos).var(id).nbt(&compound([("SpawnData", inside(kind))])))
    }

    pub fn save(&self, pos: [i32; 3], name: &str, facts: &Facts) -> Nbt {
        if let Some((kind, left)) = &self.cage {
            return compound([
                ("id", Nbt::String("minecraft:mob_spawner".into())),
                ("x", Nbt::Int(pos[0].into())),
                ("y", Nbt::Int(pos[1].into())),
                ("z", Nbt::Int(pos[2].into())),
                ("Delay", Nbt::Int((*left).into())),
                ("SpawnData", inside(kind)),
            ]);
        }
        if name == "comparator" {
            return compound([
                ("id", Nbt::String("minecraft:comparator".into())),
                ("x", Nbt::Int(pos[0].into())),
                ("y", Nbt::Int(pos[1].into())),
                ("z", Nbt::Int(pos[2].into())),
                ("OutputSignal", Nbt::Int(self.level.into())),
            ]);
        }
        let items = self.items.iter().enumerate();
        let items = items.filter_map(|(slot, item)| Some(save::item(item.as_ref()?, slot, facts))).collect();
        let kind = if name.ends_with("shulker_box") {
            "shulker_box"
        } else if name.ends_with("chest") && name != "trapped_chest" {
            "chest"
        } else {
            name
        };
        let fire = self.fire.clone().unwrap_or_default();
        compound([
            ("id", Nbt::String(format!("minecraft:{kind}"))),
            ("x", Nbt::Int(pos[0].into())),
            ("y", Nbt::Int(pos[1].into())),
            ("z", Nbt::Int(pos[2].into())),
            ("Items", Nbt::List(items)),
            ("lit_time_remaining", Nbt::Int(fire.left.into())),
            ("lit_total_time", Nbt::Int(fire.whole.into())),
            ("cooking_time_spent", Nbt::Int(fire.done.into())),
            ("cooking_total_time", Nbt::Int(fire.needs.into())),
            ("frost_earned", Nbt::Float(fire.earned.into())),
            ("TransferCooldown", Nbt::Int(self.rest.unwrap_or(0).into())),
        ])
    }

    /// `name` is the block that stands there.
    pub fn read(nbt: &Nbt, name: &str, facts: &Facts) -> Option<Self> {
        if name == "spawner" {
            return Some(Self::cage(short(nbt.get("SpawnData")?.get("entity")?.get("id")?.str()?)));
        }
        if name == "comparator" {
            return Some(Self { level: nbt.get("OutputSignal")?.int()?.clamp(0, 15) as u8, ..Self::default() });
        }
        let mut store = Self::new(name)?;
        for (slot, item) in nbt.get("Items")?.list().iter().filter_map(|i| save::read_item(i, facts)) {
            if let Some(place) = store.items.get_mut(slot) {
                *place = Some(item);
            }
        }
        let int = |key: &str| nbt.get(key).and_then(Nbt::int).unwrap_or(0).clamp(0, 100_000) as i32;
        if let Some(rest) = &mut store.rest {
            *rest = int("TransferCooldown");
        }
        if let Some(fire) = &mut store.fire {
            *fire = Fire {
                left: int("lit_time_remaining"),
                whole: int("lit_total_time"),
                done: int("cooking_time_spent"),
                needs: int("cooking_total_time"),
                earned: nbt.get("frost_earned").and_then(Nbt::float).unwrap_or(0.0) as f32,
            };
        }
        Some(store)
    }
}

impl World {
    /// Whoever takes something out of a furnace gets the experience of all that it has made.
    pub(super) fn pay_out(&mut self) {
        let Some(player) = &self.player else { return };
        let (at, place) = (player.position, player.open.as_ref().and_then(|o| o.3.first().copied()));
        let Some(fire) = place.and_then(|p| self.boxes.get_mut(&p)?.fire.as_mut()) else { return };
        let worth = std::mem::take(&mut fire.earned);
        let more = chance(&mut self.ways.random, worth.fract());
        self.reward(worth as i32 + i32::from(more), DVec3::from(at) + DVec3::Y * 0.5);
    }

    pub(super) fn name_at(&self, pos: [i32; 3]) -> &str {
        self.map.block(pos).map_or("", |s| &self.facts.table.block(s).name)
    }

    /// The blocks of a chest in the order of their slots.
    pub(super) fn halves(&self, pos: [i32; 3]) -> Vec<[i32; 3]> {
        let table = &self.facts.table;
        let state = self.map.block(pos).unwrap_or(0);
        let to = table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(2);
        let right = || turned(to);
        let all = match table.property(state, "type") {
            Some("right") => vec![pos, beside(pos, right() ^ 1)],
            Some("left") => vec![beside(pos, right()), pos],
            _ => vec![pos],
        };
        if all.iter().all(|p| self.name_at(*p) == self.name_at(pos)) { all } else { vec![pos] }
    }

    /// Opens the block if it is one that opens.
    pub(super) fn open_box(&mut self, pos: [i32; 3]) -> bool {
        let table = &self.facts.table;
        let name = self.name_at(pos).to_owned();
        if name == "crafting_table" {
            self.open_window(Kind::Table, "crafting", "container.crafting", vec![pos]);
            return true;
        }
        let Some((size, burns)) = slots(&name) else { return false };
        let places = self.halves(pos);
        let heavy = |p: &[i32; 3]| self.map.block(beside(*p, 1)).is_some_and(|s| table.state(s).is(flags::CONDUCTOR));
        if name.ends_with("chest") && places.iter().any(heavy) {
            return true;
        }
        let double = places.len() > 1;
        let (kind, menu, title) = if burns {
            (Kind::Fire, name.as_str(), format!("container.{name}"))
        } else if name.ends_with("shulker_box") {
            (Kind::Chest(size), "shulker_box", "container.shulkerBox".to_owned())
        } else if name == "hopper" {
            (Kind::Chest(size), "hopper", "container.hopper".to_owned())
        } else if size == 9 {
            (Kind::Chest(size), "generic_3x3", format!("container.{name}"))
        } else if name == "barrel" {
            (Kind::Chest(size), "generic_9x3", "container.barrel".to_owned())
        } else if double {
            (Kind::Chest(size * 2), "generic_9x6", "container.chestDouble".to_owned())
        } else {
            (Kind::Chest(size), "generic_9x3", "container.chest".to_owned())
        };
        self.open_window(kind, menu, &title, places.clone());
        self.show_lid(&places, true);
        if burns {
            self.show_fire(pos);
        }
        true
    }

    /// The lid moves and is heard.
    pub(super) fn show_lid(&mut self, places: &[[i32; 3]], open: bool) {
        let Some(&pos) = places.first() else { return };
        let name = self.name_at(pos).to_owned();
        if name == "barrel" {
            let state = self.map.block(pos).unwrap_or(0);
            let new = self.facts.table.with(state, "open", if open { "true" } else { "false" });
            self.change(&[(pos, new)]);
        }
        let sound = match name.as_str() {
            "barrel" => "barrel",
            name if name.ends_with("shulker_box") => "shulker_box",
            name if name.ends_with("chest") => "chest",
            _ => return,
        };
        self.noise(&format!("block.{sound}.{}", if open { "open" } else { "close" }), super::middle(pos), 0.5);
        let Some(player) = self.player.as_ref().filter(|_| name != "barrel") else { return };
        for pos in places {
            let block = self.map.block(*pos).map_or(0, |s| self.facts.table.state(s).block);
            player.send(&Writer::packet(8).block_pos(*pos).u8(1).u8(open.into()).var(block.into()));
        }
    }

    /// What the open window shows of its blocks is what is in them.
    pub(super) fn load_window(&mut self) {
        let Some((_, kind, own, places)) = self.player.as_mut().and_then(|p| p.open.as_mut()) else { return };
        if matches!(kind, Kind::Chest(_) | Kind::Fire) {
            let size = kind.own() / places.len();
            let boxes = &self.boxes;
            let part = |p: &[i32; 3]| boxes.get(p).map_or_else(|| vec![None; size], |b| b.items.clone());
            *own = places.iter().flat_map(part).collect();
            own.resize(kind.own(), None);
        }
    }

    /// The other way around, after a click.
    pub(super) fn store_window(&mut self) {
        let Some((_, kind, own, places)) = self.player.as_ref().and_then(|p| p.open.as_ref()) else { return };
        if !matches!(kind, Kind::Chest(_) | Kind::Fire) {
            return;
        }
        let parts: Vec<_> =
            places.iter().copied().zip(own.chunks(kind.own() / places.len()).map(<[Option<Item>]>::to_vec)).collect();
        for (pos, items) in parts {
            let Some(mut new) = Store::new(self.name_at(pos)) else { continue };
            if let Some(old) = self.boxes.get(&pos) {
                new.fire.clone_from(&old.fire);
                new.rest = old.rest;
            }
            new.items = items;
            self.boxes.insert(pos, new);
            self.stir(pos);
        }
    }

    /// The block is gone, and what was in it falls out.
    pub(super) fn empty_box(&mut self, pos: [i32; 3]) {
        if self.player.as_ref().and_then(|p| p.open.as_ref()).is_some_and(|o| o.3.contains(&pos)) {
            self.end_window();
        }
        // shortcut: shulker boxes lose what is in them as well. An item that carries others is needed to keep it.
        for item in self.boxes.remove(&pos).into_iter().flat_map(|b| b.items).flatten() {
            self.spill(item, pos);
        }
    }

    /// Windows of blocks that are too far away or gone close by themselves.
    pub(super) fn check_window(&mut self) {
        let Some((_, kind, _, places)) = self.player.as_ref().and_then(|p| p.open.as_ref()) else { return };
        if *kind == Kind::Trade {
            if !self.is_with_trader() {
                self.end_window();
            }
            return;
        }
        let is_there = match kind {
            Kind::Table => self.name_at(places[0]) == "crafting_table",
            _ => slots(self.name_at(places[0])).is_some(),
        };
        if !is_there || !self.reaches(places[0]) {
            self.end_window();
        }
    }

    /// Closes the window at the player's side too.
    pub(super) fn end_window(&mut self) {
        let Some(player) = &self.player else { return };
        if let Some((id, ..)) = &player.open {
            player.send(&Writer::packet(18).var(*id));
        }
        self.close_window();
        self.show_window();
    }

    fn show_fire(&self, pos: [i32; 3]) {
        let Some(player) = &self.player else { return };
        let Some((id, Kind::Fire, _, places)) = &player.open else { return };
        if places[0] != pos {
            return;
        }
        let fire = self.boxes.get(&pos).and_then(|b| b.fire.clone()).unwrap_or_default();
        for (key, value) in [fire.left, fire.whole, fire.done, fire.needs].into_iter().enumerate() {
            player.send(&Writer::packet(20).var(*id).i16(key as i16).i16(value.min(32767) as i16));
        }
    }

    /// One tick of every furnace.
    pub(super) fn bake(&mut self) {
        let burning: Vec<_> = self.boxes.iter().filter(|b| b.1.fire.is_some()).map(|b| *b.0).collect();
        for pos in burning {
            let Some(state) = self.map.block(pos) else { continue };
            let name = self.facts.table.block(state).name.as_str();
            let (way, fast) = match name {
                "blast_furnace" => ("blasting", 2),
                "smoker" => ("smoking", 2),
                _ => ("smelting", 1),
            };
            let Some(Store { items, fire: Some(fire), .. }) = self.boxes.get_mut(&pos) else { continue };
            let before = (fire.clone(), items.clone());
            fire.left = (fire.left - 1).max(0);
            let baked = items[0].as_ref().and_then(|i| self.ways.recipes.bake(way, i)).filter(|b| {
                let limit = self.facts.stack(b.result.id);
                items[2].as_ref().is_none_or(|i| i.stacks_with(&b.result) && i.count + b.result.count <= limit)
            });
            if let Some(baked) = baked {
                if fire.left == 0
                    && let Some(fuel) = &mut items[1]
                {
                    let time = self.facts.component(fuel.id, "cooking_fuel")["burn_time"].as_str();
                    fire.left = time.and_then(|t| self.ways.burning.get(t)).map_or(0, |t| t / fast);
                    fire.whole = fire.left;
                    if fire.left > 0 {
                        let rest = self.facts.component(fuel.id, "use_remainder")["id"].as_str();
                        let rest = rest.and_then(|n| self.facts.item(n, 1));
                        fuel.count -= 1;
                        if fuel.count <= 0 {
                            items[1] = rest;
                        }
                    }
                }
                if fire.left > 0 {
                    fire.needs = baked.ticks / fast;
                    fire.done += 1;
                    if fire.done >= fire.needs {
                        fire.done = 0;
                        fire.earned += baked.experience;
                        let mut made = baked.result.clone();
                        made.count += items[2].as_ref().map_or(0, |i| i.count);
                        items[2] = Some(made);
                        bag::take(&mut items[0], 1);
                    }
                } else {
                    fire.done = (fire.done - 2).max(0);
                }
            } else {
                fire.done = 0;
            }
            if before == (fire.clone(), items.clone()) {
                continue;
            }
            let (lit, moved) = (fire.left > 0, before.1 != *items);
            self.changed.insert([pos[0] >> 4, pos[2] >> 4]);
            let new = self.facts.table.with(state, "lit", if lit { "true" } else { "false" });
            if new != state {
                self.change(&[(pos, new)]);
            }
            if self.player.as_ref().and_then(|p| p.open.as_ref()).is_some_and(|o| o.3[0] == pos) {
                if moved {
                    self.load_window();
                    self.show_window();
                }
                self.show_fire(pos);
            }
        }
    }
}
