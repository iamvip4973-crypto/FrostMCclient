//! What a click in a window does with the items in it.

use std::ops::Range;

use frost_net::Item;

use crate::craft::{self, Recipes};
use crate::facts::Facts;
use crate::trade::Offer;

/// Slots of the window that is always there: what is made, the small grid, armour, bag, hotbar and the other hand.
pub const SLOTS: usize = 46;
pub const HOTBAR: usize = 36;
pub const OFF_HAND: usize = 45;
const BAG: usize = 9;
const ARMOR: [&str; 4] = ["head", "chest", "legs", "feet"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Own,
    /// A crafting table.
    Table,
    /// Chests and barrels with so many slots.
    Chest(usize),
    /// Two slots to fill, for what is baked and the fuel, and one to take from.
    Fire,
    /// Two slots for what a villager wants, and one with what they give.
    Trade,
}

impl Kind {
    /// How many slots come before those of the player.
    pub fn own(self) -> usize {
        match self {
            Self::Own => BAG,
            Self::Table => 10,
            Self::Chest(size) => size,
            Self::Fire | Self::Trade => 3,
        }
    }

    /// The places of a grid, and how wide it is. What it makes is in slot 0.
    fn grid(self) -> Option<(Range<usize>, usize)> {
        match self {
            Self::Own => Some((1..5, 2)),
            Self::Table => Some((1..10, 3)),
            _ => None,
        }
    }
}

/// Knows what fits where.
pub struct Rules<'a> {
    pub facts: &'a Facts,
    pub recipes: &'a Recipes,
    /// Those of a villager, and the one that the player has chosen.
    pub offers: (&'a [Offer], usize),
}

/// A drag with the mouse: how it began and the slots so far.
#[derive(Debug, Default)]
pub struct Drag {
    button: u8,
    slots: Vec<usize>,
}

/// The slots of a window. After its own ones come the 36 of the player and, not visible except in [`Kind::Own`], the other hand.
pub struct Window<'a> {
    pub kind: Kind,
    pub slots: Vec<Option<Item>>,
    pub carried: Option<Item>,
    pub rules: Rules<'a>,
    pub creative: bool,
    /// What falls out.
    pub thrown: Vec<Item>,
    /// The offers that were taken, once for each time.
    pub deals: Vec<usize>,
}

/// Takes up to `count` from a slot.
pub fn take(slot: &mut Option<Item>, count: i32) -> Option<Item> {
    let item = slot.as_mut()?;
    let count = count.min(item.count);
    let taken = Item { count, ..item.clone() };
    item.count -= count;
    if item.count <= 0 {
        *slot = None;
    }
    Some(taken).filter(|t| t.count > 0)
}

/// Adds to a stack or an empty slot as much as fits. The rest stays in `item`.
fn put(slot: &mut Option<Item>, item: &mut Item, limit: i32) {
    let now = match slot {
        Some(there) if !there.stacks_with(item) => return,
        Some(there) => there.count,
        None => 0,
    };
    let more = (limit - now).clamp(0, item.count);
    if more > 0 {
        *slot = Some(Item { count: now + more, ..item.clone() });
        item.count -= more;
    }
}

/// Puts an item into the bag of a player: to others of its kind, then into the first free slot. What does not fit stays.
pub fn give(facts: &Facts, slots: &mut [Option<Item>], held: usize, item: &mut Item) {
    let limit = facts.stack(item.id);
    let places = [HOTBAR + held, OFF_HAND].into_iter().chain(HOTBAR..OFF_HAND).chain(BAG..HOTBAR);
    for slot in places.filter(|_| limit > 1) {
        if slots[slot].is_some() {
            put(&mut slots[slot], item, limit);
        }
    }
    for slot in (HOTBAR..OFF_HAND).chain(BAG..HOTBAR) {
        if slots[slot].is_none() {
            put(&mut slots[slot], item, limit);
        }
    }
}

impl Window<'_> {
    fn hotbar(&self) -> usize {
        self.slots.len() - 10
    }

    fn limit(&self, slot: usize, item: &Item) -> i32 {
        if self.kind == Kind::Own && (5..9).contains(&slot) { 1 } else { self.rules.facts.stack(item.id) }
    }

    /// Whether something can only be taken from a slot.
    fn is_result(&self, slot: usize) -> bool {
        self.kind.grid().is_some() && slot == 0 || matches!(self.kind, Kind::Fire | Kind::Trade) && slot == 2
    }

    fn fits(&self, slot: usize, item: &Item) -> bool {
        let facts = self.rules.facts;
        match self.kind {
            _ if self.is_result(slot) => false,
            Kind::Own if (5..9).contains(&slot) => facts.component(item.id, "equippable")["slot"] == ARMOR[slot - 5],
            Kind::Fire if slot == 1 => facts.component(item.id, "cooking_fuel").is_object(),
            // Boxes do not go into boxes, but nothing here is one.
            _ => true,
        }
    }

    /// Works out again what the grid makes.
    pub fn settle(&mut self) {
        if let Some((grid, width)) = self.kind.grid() {
            self.slots[0] = self.rules.recipes.make(self.rules.facts, &self.slots[grid], width);
        } else if self.kind == Kind::Trade {
            self.slots[2] = self.deal().map(|(i, ..)| self.rules.offers.0[i].gives.clone());
        }
    }

    /// The offer that is paid for in the slots, what it takes of them, and whether they are the other way around.
    fn deal(&self) -> Option<(usize, [i32; 2], bool)> {
        let (offers, chosen) = self.rules.offers;
        let paid = [self.slots[0].as_ref(), self.slots[1].as_ref()];
        let own = |i: usize| {
            let offer = offers.get(i)?;
            let uses = offer.uses + self.deals.iter().filter(|d| **d == i).count() as i32;
            let takes = |slots, turned| offer.takes(self.rules.facts, slots).map(|much| (i, much, turned));
            (uses < offer.most).then(|| takes(paid, false).or_else(|| takes([paid[1], paid[0]], true)))?
        };
        own(chosen).or_else(|| (0..offers.len()).find_map(own))
    }

    /// Puts what the chosen offer costs into the slots for it, as much as there is.
    pub fn fill(&mut self) {
        self.send(0);
        self.send(1);
        let (offers, chosen) = self.rules.offers;
        let Some(offer) = offers.get(chosen).filter(|_| self.slots[0].is_none() && self.slots[1].is_none()) else { return };
        for (slot, wanted) in [Some(&offer.wants), offer.also.as_ref()].into_iter().enumerate() {
            let Some(id) = wanted.map(|w| w.id) else { continue };
            for from in self.kind.own()..self.slots.len() - 1 {
                if let Some(mut item) = self.slots[from].take_if(|i| i.id == id) {
                    put(&mut self.slots[slot], &mut item, self.rules.facts.stack(id));
                    self.slots[from] = Some(item).filter(|i| i.count > 0);
                }
            }
        }
        self.settle();
    }

    /// The items of a grid are used up, because something was made of them.
    fn spend(&mut self) {
        if self.kind == Kind::Trade
            && let Some((offer, [first, second], turned)) = self.deal()
        {
            take(&mut self.slots[usize::from(turned)], first);
            take(&mut self.slots[usize::from(!turned)], second);
            self.deals.push(offer);
            self.settle();
        }
        let Some((grid, _)) = self.kind.grid() else { return };
        for slot in grid {
            let Some(used) = take(&mut self.slots[slot], 1) else { continue };
            let Some(rest) = craft::rest(self.rules.facts, &used) else { continue };
            if self.slots[slot].is_none() {
                self.slots[slot] = Some(rest);
            } else {
                self.thrown.push(rest);
            }
        }
        self.settle();
    }

    /// `kind` is that of [`frost_net::send::Click`].
    pub fn click(&mut self, slot: i16, button: u8, kind: i32, drag: &mut Drag) {
        let visible = if self.kind == Kind::Own { self.slots.len() } else { self.slots.len() - 1 };
        let place = usize::try_from(slot).ok().filter(|s| *s < visible);
        if kind != 5 {
            drag.slots.clear();
        }
        match (kind, place) {
            (0, None) if slot == -999 => {
                let count = if button == 0 { i32::MAX } else { 1 };
                self.thrown.extend(take(&mut self.carried, count));
            }
            (0, Some(slot)) => self.pick(slot, button == 0),
            (1, Some(slot)) => self.send(slot),
            (2, Some(slot)) => {
                let other = match button {
                    0..9 => self.hotbar() + usize::from(button),
                    40 => self.slots.len() - 1,
                    _ => return,
                };
                self.swap(slot, other);
            }
            (3, Some(slot)) if self.creative && self.carried.is_none() => {
                self.carried = self.slots[slot].as_ref().map(|i| Item { count: self.rules.facts.stack(i.id), ..i.clone() });
            }
            (4, Some(slot)) if self.carried.is_none() => {
                let all = button == 1 || self.is_result(slot);
                if let Some(item) = take(&mut self.slots[slot], if all { i32::MAX } else { 1 }) {
                    self.thrown.push(item);
                    if self.is_result(slot) {
                        self.spend();
                    }
                }
            }
            (5, _) => self.drag(place, button, drag),
            (6, Some(_)) => self.collect(),
            _ => {}
        }
        self.settle();
    }

    fn pick(&mut self, slot: usize, all: bool) {
        let Some(mut carried) = self.carried.take() else {
            let count = self.slots[slot].as_ref().map_or(0, |i| i.count);
            let whole = all || self.is_result(slot);
            self.carried = take(&mut self.slots[slot], if whole { count } else { (count + 1) / 2 });
            if self.is_result(slot) && self.carried.is_some() {
                self.spend();
            }
            return;
        };
        if self.is_result(slot) {
            if let Some(made) = &self.slots[slot]
                && made.stacks_with(&carried)
                && made.count + carried.count <= self.rules.facts.stack(made.id)
            {
                carried.count += made.count;
                self.slots[slot] = None;
                self.spend();
            }
        } else if self.fits(slot, &carried) {
            let limit = self.limit(slot, &carried);
            if self.slots[slot].as_ref().is_some_and(|i| !i.stacks_with(&carried)) {
                if carried.count <= limit {
                    self.carried = self.slots[slot].replace(carried);
                } else {
                    self.carried = Some(carried);
                }
                return;
            }
            let mut part = Item { count: if all { carried.count } else { 1 }, ..carried.clone() };
            let given = part.count;
            put(&mut self.slots[slot], &mut part, limit);
            carried.count -= given - part.count;
        }
        self.carried = Some(carried).filter(|c| c.count > 0);
    }

    /// Where the items of a slot go with shift, in this order.
    fn goals(&self, slot: usize, item: &Item) -> Vec<usize> {
        let (own, hotbar) = (self.kind.own(), self.hotbar());
        let (bag, bar) = (own..hotbar, hotbar..hotbar + 9);
        let other: Vec<usize> = if bag.contains(&slot) { bar.clone().collect() } else { bag.clone().collect() };
        if slot < own || self.kind == Kind::Own && slot == OFF_HAND {
            // What was made or baked goes to the end first.
            let all = own..hotbar + 9;
            return if self.is_result(slot) || self.kind != Kind::Own { all.rev().collect() } else { all.collect() };
        }
        match self.kind {
            Kind::Own => {
                let equipped = self.rules.facts.component(item.id, "equippable")["slot"].as_str();
                let place = ARMOR.iter().position(|a| equipped == Some(*a)).map(|i| i + 5);
                let place = place.or((equipped == Some("offhand")).then_some(OFF_HAND));
                place.filter(|p| self.slots[*p].is_none()).into_iter().chain(other).collect()
            }
            Kind::Table => (1..10).chain(other).collect(),
            Kind::Chest(size) => (0..size).collect(),
            Kind::Trade => other,
            Kind::Fire => {
                let bakes = ["smelting", "smoking", "blasting"].iter().any(|f| self.rules.recipes.bake(f, item).is_some());
                let burns = self.fits(1, item);
                bakes.then_some(0).into_iter().chain(burns.then_some(1)).chain(other).collect()
            }
        }
    }

    /// Moves a stack to the other part of the window. What is made is made as often as it fits.
    fn send(&mut self, slot: usize) {
        for _ in 0..64 {
            let Some(mut item) = self.slots[slot].take() else { return };
            let kind = item.id;
            let goals = self.goals(slot, &item);
            if self.is_result(slot) && self.kind != Kind::Fire {
                let limit = self.rules.facts.stack(item.id);
                let room = |s: &usize| match &self.slots[*s] {
                    Some(there) if there.stacks_with(&item) => limit - there.count,
                    Some(_) => 0,
                    None => limit,
                };
                if goals.iter().map(room).sum::<i32>() < item.count {
                    self.slots[slot] = Some(item);
                    return;
                }
            }
            for empty in [false, true] {
                for goal in &goals {
                    if self.slots[*goal].is_none() == empty && self.fits(*goal, &item) {
                        let limit = self.limit(*goal, &item);
                        put(&mut self.slots[*goal], &mut item, limit);
                    }
                }
            }
            if !self.is_result(slot) || self.kind == Kind::Fire {
                self.slots[slot] = Some(item).filter(|i| i.count > 0);
                return;
            }
            self.spend();
            if self.slots[slot].as_ref().is_none_or(|i| i.id != kind) {
                return;
            }
        }
    }

    fn swap(&mut self, slot: usize, other: usize) {
        if slot == other {
            return;
        }
        let (here, there) = (self.slots[slot].clone(), self.slots[other].clone());
        if self.is_result(slot) {
            if here.is_some() && there.is_none() {
                self.slots[other] = here;
                self.slots[slot] = None;
                self.spend();
            }
        } else if there.as_ref().is_none_or(|i| self.fits(slot, i) && i.count <= self.limit(slot, i)) {
            (self.slots[slot], self.slots[other]) = (there, here);
        }
    }

    fn drag(&mut self, slot: Option<usize>, button: u8, drag: &mut Drag) {
        match button & 3 {
            0 => *drag = Drag { button: button >> 2, slots: Vec::new() },
            1 => {
                if let Some(slot) = slot.filter(|s| !drag.slots.contains(s)) {
                    drag.slots.push(slot);
                }
            }
            _ => {
                let slots = std::mem::take(&mut drag.slots);
                let Some(mut carried) = self.carried.take() else { return };
                let takes =
                    |s: &usize| self.fits(*s, &carried) && self.slots[*s].as_ref().is_none_or(|i| i.stacks_with(&carried));
                let mut slots: Vec<usize> = slots.into_iter().filter(takes).collect();
                slots.truncate(carried.count.max(0) as usize);
                let each = match drag.button {
                    0 => carried.count / slots.len().max(1) as i32,
                    2 if self.creative => self.rules.facts.stack(carried.id),
                    _ => 1,
                };
                for slot in slots {
                    let mut part = Item { count: each, ..carried.clone() };
                    let limit = self.limit(slot, &part);
                    put(&mut self.slots[slot], &mut part, limit);
                    if drag.button != 2 {
                        carried.count -= each - part.count;
                    }
                }
                self.carried = Some(carried).filter(|c| c.count > 0);
            }
        }
    }

    fn collect(&mut self) {
        let Some(mut carried) = self.carried.take() else { return };
        let limit = self.rules.facts.stack(carried.id);
        // Whole stacks only if the others were not enough.
        for whole in [false, true] {
            for slot in 0..self.slots.len() - 1 {
                let same = self.slots[slot].as_ref().filter(|i| i.stacks_with(&carried)).map(|i| i.count);
                let Some(count) = same.filter(|c| (*c >= limit) == whole && !self.is_result(slot)) else { continue };
                let taken = take(&mut self.slots[slot], count.min(limit - carried.count));
                carried.count += taken.map_or(0, |t| t.count);
            }
        }
        self.carried = Some(carried);
    }
}
