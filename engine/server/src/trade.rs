//! What villagers buy and sell, by the lists in the player's own Minecraft.

use std::collections::HashMap;

use frost_net::{Item, Nbt, Writer};
use serde_json::Value;

use crate::facts::{Facts, members, short};
use crate::grow::upto;
use crate::land::random::Random;
use crate::land::rules::Rules;
use crate::loot::{Case, Loot, all, number};
use crate::save::{self, compound};

/// Experience at which a villager reaches the next level.
pub const LEVELS: [i32; 5] = [0, 10, 70, 150, 250];

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub wants: Item,
    pub also: Option<Item>,
    pub gives: Item,
    pub uses: i32,
    pub most: i32,
    /// Experience for the villager.
    pub worth: i32,
    /// How much the price follows what is asked for.
    factor: f32,
    demand: i32,
}

impl Offer {
    /// How many of the first item it costs now.
    pub fn price(&self, facts: &Facts) -> i32 {
        let more = (self.wants.count as f32 * self.demand as f32 * self.factor).floor().max(0.0) as i32;
        (self.wants.count + more).clamp(1, facts.stack(self.wants.id))
    }

    /// What it takes of two slots, if that is enough.
    pub fn takes(&self, facts: &Facts, slots: [Option<&Item>; 2]) -> Option<[i32; 2]> {
        let much = [self.price(facts), self.also.as_ref().map_or(0, |i| i.count)];
        let enough = |slot: Option<&Item>, id: u16, count: i32| slot.is_some_and(|i| i.id == id && i.count >= count);
        let also = self.also.as_ref().is_none_or(|a| enough(slots[1], a.id, a.count));
        (also && enough(slots[0], self.wants.id, much[0])).then_some(much)
    }

    /// Fills it up again. What was wanted often costs more afterwards.
    pub fn refill(&mut self) {
        self.demand += self.uses - (self.most - self.uses);
        self.uses = 0;
    }

    pub fn show(&self, packet: Writer) -> Writer {
        let cost = |packet: Writer, item: &Item| packet.var(item.id.into()).var(item.count).var(0);
        let packet = Item::show(Some(&self.gives), cost(packet, &self.wants)).bool(self.also.is_some());
        let packet = self.also.iter().fold(packet, cost).bool(self.uses >= self.most);
        let numbers = [self.uses, self.most, self.worth, 0].into_iter();
        let packet = numbers.fold(packet, |p, v| p.raw(&v.to_be_bytes()));
        packet.f32(self.factor).raw(&self.demand.to_be_bytes())
    }

    pub fn save(&self, facts: &Facts) -> Nbt {
        let mut all = vec![
            ("buy", save::item(&self.wants, 0, facts)),
            ("sell", save::item(&self.gives, 0, facts)),
            ("uses", Nbt::Int(self.uses.into())),
            ("maxUses", Nbt::Int(self.most.into())),
            ("rewardExp", Nbt::Int(1)),
            ("xp", Nbt::Int(self.worth.into())),
            ("priceMultiplier", Nbt::Float(self.factor.into())),
            ("demand", Nbt::Int(self.demand.into())),
        ];
        all.extend(self.also.as_ref().map(|i| ("buyB", save::item(i, 0, facts))));
        compound(all)
    }

    pub fn read(nbt: &Nbt, facts: &Facts) -> Option<Self> {
        let item = |key: &str| Some(save::read_item(nbt.get(key)?, facts)?.1);
        let int = |key: &str| Some(nbt.get(key)?.int()?.clamp(-1_000_000, 1_000_000) as i32);
        Some(Self {
            wants: item("buy")?,
            also: item("buyB"),
            gives: item("sell")?,
            uses: int("uses")?,
            most: int("maxUses")?,
            worth: int("xp")?,
            factor: nbt.get("priceMultiplier")?.float()? as f32,
            demand: int("demand")?,
        })
    }
}

pub struct Trades {
    /// By work and level, like `farmer/level_1`: how many are offered, and what there is to choose from.
    sets: HashMap<String, (Value, Vec<Value>)>,
}

impl Trades {
    pub fn new(rules: &Rules) -> Result<Self, String> {
        let mut sets = HashMap::new();
        for name in rules.list("trade_set") {
            let set = rules.read("trade_set", &name)?;
            let trades = set["trades"].as_str().and_then(|t| t.strip_prefix('#')).ok_or(format!("{name}: no list of trades"))?;
            let trades = members(rules, "villager_trade", short(trades), 0)?;
            let trades = trades.iter().map(|t| rules.read("villager_trade", t)).collect::<Result<_, _>>()?;
            sets.insert(name, (set["amount"].clone(), trades));
        }
        Ok(Self { sets })
    }

    /// New offers for a villager who has just reached a level. `land` is where the villager comes from.
    pub fn offers(&self, set: &str, land: &str, loot: &Loot, case: &Case, random: &mut Random) -> Vec<Offer> {
        let Some((amount, trades)) = self.sets.get(set) else { return Vec::new() };
        let amount = number(amount, random) as usize;
        let mut left: Vec<&Value> = trades.iter().filter(|t| fits(&t["merchant_predicate"], land)).collect();
        let mut chosen = Vec::new();
        while chosen.len() < amount && !left.is_empty() {
            let trade = left.swap_remove(upto(random, left.len() as i32 - 1) as usize);
            chosen.extend(offer(trade, loot, case, random));
        }
        chosen
    }
}

fn fits(form: &Value, land: &str) -> bool {
    form.is_null() || {
        let lands = all(&form["predicate"]["minecraft:predicates"]["minecraft:villager/variant"]);
        lands.iter().filter_map(Value::as_str).any(|l| short(l) == land)
    }
}

/// `None` if there is nothing to sell, as with maps to places.
// shortcut: maps are not drawn yet, so nobody sells them.
fn offer(trade: &Value, loot: &Loot, case: &Case, random: &mut Random) -> Option<Offer> {
    let facts = case.facts;
    let item = |form: &Value| facts.item(form["id"].as_str()?, form["count"].as_i64().unwrap_or(1) as i32);
    let mut gives = item(&trade["gives"])?;
    let mut more = loot.change(&trade["given_item_modifier"], case, random, &mut gives);
    let held = |e: &Value| {
        e.as_str().is_some_and(|word| facts.enchantments(&gives).any(|(own, _)| facts.names("enchantment", word, own)))
    };
    if all(&trade["double_trade_price_enchantments"]).iter().any(held) {
        more *= 2;
    }
    let mut wants = item(&trade["wants"])?;
    wants.count = (wants.count + more).clamp(1, facts.stack(wants.id));
    let also = if trade["additional_wants"].is_null() { None } else { Some(item(&trade["additional_wants"])?) };
    let int = |key: &str, usual| trade[key].as_i64().unwrap_or(usual) as i32;
    (gives.count > 0).then(|| Offer {
        wants,
        also,
        gives,
        uses: 0,
        most: int("max_uses", 4),
        worth: int("xp", 1),
        factor: trade["reputation_discount"].as_f64().unwrap_or(0.0) as f32,
        demand: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_wanted_often_costs_more() {
        let facts = Facts::only(frost_world::BlockTable::default(), &[]);
        let item = |id, count| Item { id, count, ..Item::default() };
        let (wants, gives) = (item(1, 10), item(3, 1));
        let mut offer = Offer { wants, also: Some(item(2, 1)), gives, uses: 4, most: 4, worth: 1, factor: 0.05, demand: 0 };
        assert_eq!(offer.takes(&facts, [Some(&item(1, 12)), Some(&item(2, 5))]), Some([10, 1]));
        assert_eq!(offer.takes(&facts, [Some(&item(1, 12)), None]), None);
        assert_eq!(offer.takes(&facts, [Some(&item(1, 9)), Some(&item(2, 1))]), None);
        offer.refill();
        assert_eq!((offer.uses, offer.price(&facts)), (0, 12));
        // Nobody wants it any more.
        offer.refill();
        assert_eq!(offer.price(&facts), 10);
    }
}
