//! What blocks and creatures drop, by the tables in the player's own Minecraft.

use std::collections::HashMap;

use frost_net::{Item, Writer};
use serde_json::Value;

use crate::enchant::{self, Enchantments};
use crate::facts::{Facts, short};
use crate::grow::{chance, pick, upto};
use crate::land::random::Random;
use crate::land::rules::Rules;

pub struct Loot {
    /// As text, because all of them together are large and few are needed.
    tables: HashMap<String, Box<str>>,
    /// Conditions with a name.
    named: HashMap<String, Value>,
    enchantments: Enchantments,
}

/// A creature that has died.
pub struct Victim<'a> {
    pub young: bool,
    pub burns: bool,
    /// For sheep the wool: its colour, and 16 more if it is shorn. For slimes the size.
    pub look: i32,
    /// What an item becomes in a furnace.
    pub cooked: &'a dyn Fn(&Item) -> Option<u16>,
}

/// What happens to a block or a creature.
pub struct Case<'a> {
    pub facts: &'a Facts,
    pub tool: Option<&'a Item>,
    pub pos: [i32; 3],
    pub state: u16,
    pub at: &'a dyn Fn([i32; 3]) -> Option<u16>,
    /// Whether a player does it.
    pub player: bool,
    pub victim: Option<Victim<'a>>,
}

/// One value or a list of them.
pub(crate) fn all(value: &Value) -> &[Value] {
    match value {
        Value::Null => &[],
        Value::Array(all) => all,
        one => std::slice::from_ref(one),
    }
}

fn kind(value: &Value) -> &str {
    short(value["type"].as_str().unwrap_or(""))
}

pub(crate) fn number(value: &Value, random: &mut Random) -> f64 {
    match kind(value) {
        "uniform" => {
            let [low, high] = [&value["min"], &value["max"]].map(|v| number(v, random) as i32);
            f64::from(low + upto(random, high - low))
        }
        "binomial" => {
            let (n, p) = (number(&value["n"], random) as i32, number(&value["p"], random) as f32);
            (0..n).filter(|_| chance(random, p)).count() as f64
        }
        "add" => all(&value["inputs"]).iter().map(|v| number(v, random)).sum(),
        "constant" => value["value"].as_f64().unwrap_or(0.0),
        _ => value.as_f64().unwrap_or(0.0),
    }
}

/// The colours in the order of their numbers.
pub const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// What they look like on leather.
const COLORS: [u32; 16] = [
    0xf9fffe, 0xf9801d, 0xc74ebd, 0x3ab3da, 0xfed83d, 0x80c71f, 0xf38baa, 0x474f52, 0x9d9d97, 0x169c9c, 0x8932b8, 0x3c44aa,
    0x835432, 0x5e7c16, 0xb02e26, 0x1d1d21,
];

/// The colour of several dyes together: their average, as bright as they are on average.
fn mixed(dyes: &[[u8; 4]]) -> [u8; 4] {
    let count = dyes.len().max(1) as f32;
    let mean = [1, 2, 3].map(|i| dyes.iter().map(|d| f32::from(d[i])).sum::<f32>() / count);
    let bright = dyes.iter().map(|d| f32::from(d[1].max(d[2]).max(d[3]))).sum::<f32>() / count;
    let most = mean.iter().fold(1.0, |a: f32, b| a.max(*b));
    let [r, g, b] = mean.map(|v| (v * bright / most) as u8);
    [0, r, g, b]
}

impl Case<'_> {
    fn level(&self, enchantment: &Value) -> i32 {
        self.tool.map_or(0, |tool| self.facts.enchantment(tool, enchantment.as_str().unwrap_or("")))
    }

    fn is_block(&self, form: &Value, state: u16) -> bool {
        let table = &self.facts.table;
        let name = &table.block(state).name;
        let mut names = all(&form["blocks"]).iter().filter_map(Value::as_str);
        let holds = |(key, wanted): (&String, &Value)| {
            let Some(own) = table.property(state, key) else { return false };
            let limit = |end: &str| wanted[end].as_str().and_then(|v| v.parse::<i32>().ok());
            match wanted.as_str() {
                Some(wanted) => own == wanted,
                None => own
                    .parse()
                    .is_ok_and(|own: i32| limit("min").is_none_or(|l| own >= l) && limit("max").is_none_or(|l| own <= l)),
            }
        };
        (form["blocks"].is_null() || names.any(|n| self.facts.names("block", n, name)))
            && form["state"].as_object().into_iter().flatten().all(holds)
    }

    /// Whether the creature is as a condition wants it.
    fn is_victim(&self, victim: &Victim, form: &Value) -> bool {
        form.as_object().into_iter().flatten().all(|(key, wish)| match key.as_str() {
            "minecraft:flags" => wish.as_object().into_iter().flatten().all(|(flag, wish)| match flag.as_str() {
                "is_on_fire" => *wish == victim.burns,
                "is_baby" => *wish == victim.young,
                _ => false,
            }),
            "minecraft:components" => wish.as_object().into_iter().flatten().all(|(key, wish)| {
                key == "minecraft:sheep/color" && wish.as_str() == DYES.get((victim.look & 15) as usize).copied()
            }),
            "minecraft:type_specific/sheep" => wish["sheared"] == (victim.look & 16 != 0),
            "minecraft:type_specific/cube_mob" => wish["size"] == victim.look,
            _ => false,
        })
    }

    fn is_tool(&self, form: &Value) -> bool {
        let Some(tool) = self.tool else { return false };
        let name = self.facts.name("item", tool.id).unwrap_or("");
        let mut names = all(&form["items"]).iter().filter_map(Value::as_str);
        let least = |e: &Value| self.level(&e["enchantments"]) >= e["levels"]["min"].as_i64().unwrap_or(1) as i32;
        (form["items"].is_null() || names.any(|n| self.facts.names("item", n, name)))
            && all(&form["predicates"]["minecraft:enchantments"]).iter().all(least)
    }
}

impl Loot {
    pub fn new(rules: &Rules) -> Result<Self, String> {
        let mut tables = HashMap::new();
        for kind in ["blocks", "entities", "chests"] {
            for name in rules.list(&format!("loot_table/{kind}")) {
                let table = rules.read(&format!("loot_table/{kind}"), &name)?.to_string().into();
                tables.insert(format!("{kind}/{name}"), table);
            }
        }
        let read = |name: &String| Ok((name.clone(), rules.read("predicate", name)?));
        let named = rules.list("predicate").iter().map(read).collect::<Result<_, String>>()?;
        Ok(Self { tables, named, enchantments: Enchantments::new(rules)? })
    }

    /// The drops of a block.
    pub fn block(&self, case: &Case, random: &mut Random) -> Vec<Item> {
        self.roll(&format!("blocks/{}", case.facts.table.block(case.state).name), case, random)
    }

    /// What a table gives, for example `entities/cow`.
    pub fn roll(&self, table: &str, case: &Case, random: &mut Random) -> Vec<Item> {
        let Some(table) = self.tables.get(table) else { return Vec::new() };
        let table: Value = serde_json::from_str(table).unwrap_or_default();
        let mut items = Vec::new();
        for pool in all(&table["pools"]).iter().filter(|p| self.holds(&p["condition"], case, &mut Random::new(0))) {
            for _ in 0..number(&pool["rolls"], random) as i32 {
                let mut entries = Vec::new();
                for entry in all(&pool["entries"]) {
                    self.open(entry, case, random, &mut entries);
                }
                let Some(entry) = pick(random, &entries, |e| e["weight"].as_u64().unwrap_or(1) as u32) else { continue };
                if let Some(other) = entry["value"].as_str() {
                    // Those of Minecraft never lead back to themselves.
                    items.extend(self.roll(short(other), case, random));
                    continue;
                }
                let Some(mut item) = entry["name"].as_str().and_then(|n| case.facts.item(n, 1)) else { continue };
                for change in [&entry["modifier"], &pool["modifier"], &table["modifier"]].into_iter().flat_map(all) {
                    self.change(change, case, random, &mut item);
                }
                items.push(item);
            }
        }
        items.retain(|i| i.count > 0);
        items
    }

    /// Adds the entries that can be chosen. `false` if there is none.
    fn open<'a>(&self, entry: &'a Value, case: &Case, random: &mut Random, found: &mut Vec<&'a Value>) -> bool {
        if !self.holds(&entry["condition"], case, random) {
            return false;
        }
        let children = all(&entry["children"]);
        match kind(entry) {
            "alternatives" => children.iter().any(|c| self.open(c, case, random, found)),
            "sequence" => children.iter().all(|c| self.open(c, case, random, found)),
            "group" => children.iter().fold(false, |any, c| self.open(c, case, random, found) | any),
            // shortcut: what a decorated pot is made of is not known yet, so it drops nothing when it breaks into pieces.
            _ => {
                found.push(entry);
                true
            }
        }
    }

    fn holds(&self, form: &Value, case: &Case, random: &mut Random) -> bool {
        if let Some(name) = form.as_str() {
            return self.named.get(short(name)).is_some_and(|form| self.holds(form, case, random));
        }
        if form.is_null() || form.is_array() {
            return all(form).iter().all(|f| self.holds(f, case, random));
        }
        match kind(form) {
            "any_of" => all(&form["terms"]).iter().any(|f| self.holds(f, case, random)),
            "all_of" => all(&form["terms"]).iter().all(|f| self.holds(f, case, random)),
            "inverted" => !self.holds(&form["term"], case, random),
            "survives_explosion" => true,
            "random_chance" => {
                let much = number(&form["chance"], random) as f32;
                chance(random, much)
            }
            "table_bonus" => {
                let chances = all(&form["chances"]);
                let level = (case.level(&form["enchantment"]).max(0) as usize).min(chances.len().saturating_sub(1));
                chance(random, chances.get(level).and_then(Value::as_f64).unwrap_or(0.0) as f32)
            }
            "match_tool" => case.is_tool(&form["predicate"]),
            "match_block" => case.is_block(form, case.state),
            "location_check" => {
                let to = |i: usize, key: &str| case.pos[i] + form[key].as_i64().unwrap_or(0) as i32;
                let state = (case.at)([to(0, "offsetX"), to(1, "offsetY"), to(2, "offsetZ")]);
                state.is_some_and(|s| case.is_block(&form["predicate"]["block"], s))
            }
            "entity_properties" => match &case.victim {
                Some(victim) => form["entity"] == "this" && case.is_victim(victim, &form["predicate"]),
                None => case.player,
            },
            "killed_by_player" => case.player,
            "random_chance_with_enchanted_bonus" => {
                let level = case.level(&form["enchantment"]);
                let (more, usual) = (&form["enchanted_chance"], form["unenchanted_chance"].as_f64().unwrap_or(0.0));
                let part = |key: &str| more[key].as_f64().unwrap_or(0.0);
                let much = part("base") + part("per_level_above_first") * f64::from(level - 1);
                chance(random, if level > 0 { much } else { usual } as f32)
            }
            _ => false,
        }
    }

    /// Changes an item as a list of steps says. Returns what that adds to its price in a trade.
    pub fn change(&self, steps: &Value, case: &Case, random: &mut Random, item: &mut Item) -> i32 {
        let mut price = 0;
        for step in all(steps) {
            if self.holds(&step["condition"], case, random) {
                price += self.apply(step, case, random, item);
            }
        }
        price
    }

    // shortcut: names, bees and other things that a block keeps are lost. Copy them once blocks keep something.
    fn apply(&self, change: &Value, case: &Case, random: &mut Random, item: &mut Item) -> i32 {
        let facts = case.facts;
        let id = |v: &Value| v["id"].as_str().or(v["type"].as_str()).map(|n| short(n).to_owned());
        match kind(change) {
            "set_count" => {
                let count = number(&change["count"], random) as i32;
                item.count = if change["add"] == true { item.count + count } else { count };
            }
            "enchanted_count_increase" => {
                let level = f64::from(case.level(&change["enchantment"]));
                item.count += (number(&change["count"], random) * level).round() as i32;
            }
            "furnace_smelt" => {
                if let Some(id) = case.victim.as_ref().and_then(|v| (v.cooked)(item)) {
                    item.id = id;
                }
            }
            "limit_count" => {
                let limit = &change["limit"];
                let [low, high] = [("min", i32::MIN), ("max", i32::MAX)]
                    .map(|(end, usual)| if limit[end].is_null() { usual } else { number(&limit[end], random) as i32 });
                item.count = item.count.max(low).min(high);
            }
            "apply_bonus" => {
                let level = case.level(&change["enchantment"]);
                let more = |key: &str| change["parameters"][key].as_f64().unwrap_or(0.0);
                item.count = match short(change["formula"].as_str().unwrap_or("")) {
                    "ore_drops" if level > 0 => item.count * upto(random, level + 1).max(1),
                    "uniform_bonus_count" => item.count + upto(random, more("bonusMultiplier") as i32 * level),
                    "binomial_with_bonus_count" => {
                        let tries = level + more("extra") as i32;
                        item.count + (0..tries).filter(|_| chance(random, more("probability") as f32)).count() as i32
                    }
                    _ => item.count,
                };
            }
            "enchant_randomly" => {
                let fitting = change["only_compatible"] != false;
                return self.enchantments.any(facts, &change["options"], fitting, item, random);
            }
            "enchant_with_levels" => {
                let levels = number(&change["levels"], random) as i32;
                self.enchantments.table(facts, &change["options"], levels, item, random);
                return levels;
            }
            "set_enchantments" => {
                let all = change["enchantments"].as_object().into_iter().flatten();
                let all: Vec<_> = all.map(|(name, level)| (short(name), number(level, random) as i32)).collect();
                enchant::put(facts, item, &all);
            }
            "set_potion" => enchant::brew(facts, item, change["id"].as_str().unwrap_or("")),
            "set_random_potion" => {
                let potions = facts.tag("potion", short(change["options"].as_str().unwrap_or("").trim_start_matches('#')));
                if !potions.is_empty() {
                    enchant::brew(facts, item, &potions[upto(random, potions.len() as i32 - 1) as usize]);
                }
            }
            "set_stew_effect" => {
                let effects = all(&change["effects"]);
                let one = effects.get(upto(random, effects.len() as i32 - 1) as usize);
                if let Some((one, number_of)) = one.and_then(|e| Some((e, facts.number("mob_effect", &id(e)?)?))) {
                    let ticks = number(&one["duration"], random) as i32 * 20;
                    item.set("suspicious_stew_effects", Writer(Vec::new()).var(1).var(number_of).var(ticks).0);
                }
            }
            "set_random_dyes" => {
                let count = number(&change["number_of_dyes"], random) as i32;
                let dyes: Vec<[u8; 4]> = (0..count).map(|_| COLORS[upto(random, 15) as usize].to_be_bytes()).collect();
                item.set("dyed_color", mixed(&dyes).to_vec());
            }
            "set_damage" => {
                let form = &change["damage"];
                let end = |key: &str| form[key].as_f64().or(form.as_f64()).unwrap_or(1.0);
                let left = end("min") + (end("max") - end("min")) * f64::from(random.float());
                let most = f64::from(facts.wear(item.id).unwrap_or(0));
                item.set_damage(((1.0 - left) * most) as i32);
            }
            "filtered" => {
                let wanted = &change["item_filter"]["predicates"];
                let has = |key: &String| item.component(short(key)).is_some();
                if !wanted.as_object().into_iter().flatten().all(|(key, _)| has(key)) && kind(&change["on_fail"]) == "discard" {
                    item.count = 0;
                }
            }
            _ => {}
        }
        0
    }
}
