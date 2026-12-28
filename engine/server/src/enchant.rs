//! Which enchantments an item gets by chance, as Minecraft's wiki describes it.

use frost_net::{Item, Writer};
use serde_json::Value;

use crate::facts::{Facts, short};
use crate::grow::{pick, upto};
use crate::land::random::Random;
use crate::land::rules::Rules;
use crate::loot::all;

pub struct Enchantments(Vec<(String, Value)>);

/// Whether `name` is one of those that `words` mean: names, tags or a list of names.
fn among(facts: &Facts, kind: &str, words: &Value, name: &str) -> bool {
    all(words).iter().filter_map(Value::as_str).any(|w| facts.names(kind, w, name))
}

/// Writes them onto the item. A book becomes an enchanted one.
pub fn put(facts: &Facts, item: &mut Item, chosen: &[(&str, i32)]) {
    let is_book = facts.name("item", item.id) == Some("book");
    if is_book && let Some(other) = facts.item("enchanted_book", item.count) {
        *item = other;
    }
    let stores = facts.name("item", item.id) == Some("enchanted_book");
    let known = chosen.iter().filter_map(|(name, level)| Some((facts.number("enchantment", name)?, *level)));
    let known: Vec<_> = known.collect();
    let bytes = known.iter().fold(Writer(Vec::new()).var(known.len() as i32), |w, (id, level)| w.var(*id).var(*level));
    item.set(if stores { "stored_enchantments" } else { "enchantments" }, bytes.0);
}

impl Enchantments {
    pub fn new(rules: &Rules) -> Result<Self, String> {
        let read = |name: String| Ok((name.clone(), rules.read("enchantment", &name)?));
        rules.list("enchantment").into_iter().map(read).collect::<Result<_, String>>().map(Self)
    }

    fn open<'a>(&'a self, facts: &Facts, options: &Value) -> Vec<&'a (String, Value)> {
        self.0.iter().filter(|e| options.is_null() || among(facts, "enchantment", options, &e.0)).collect()
    }

    /// One at any level. Returns what it adds to the price in a trade.
    pub fn any(&self, facts: &Facts, options: &Value, fitting: bool, item: &mut Item, random: &mut Random) -> i32 {
        let name = facts.name("item", item.id).unwrap_or("").to_owned();
        let mut open = self.open(facts, options);
        open.retain(|e| !fitting || name.ends_with("book") || among(facts, "item", &e.1["supported_items"], &name));
        if open.is_empty() {
            return 0;
        }
        let (name, form) = open[upto(random, open.len() as i32 - 1) as usize];
        let level = 1 + upto(random, form["max_level"].as_i64().unwrap_or(1) as i32 - 1);
        put(facts, item, &[(name, level)]);
        2 + upto(random, 4 + 10 * level) + 3 * level
    }

    /// As a table with so many levels would do it.
    pub fn table(&self, facts: &Facts, options: &Value, levels: i32, item: &mut Item, random: &mut Random) {
        let Some(ease) = facts.component(item.id, "enchantable")["value"].as_i64().map(|e| e as i32) else { return };
        let own = facts.name("item", item.id).unwrap_or("").to_owned();
        let level = levels + 1 + upto(random, ease / 4) + upto(random, ease / 4);
        let swing = 1.0 + (random.float() + random.float() - 1.0) * 0.15;
        let mut level = ((level as f32 * swing).round() as i32).max(1);
        let suits = |form: &Value| {
            let items = if form["primary_items"].is_null() { &form["supported_items"] } else { &form["primary_items"] };
            own == "book" || among(facts, "item", items, &own)
        };
        // Each with the highest level that is possible, and how likely it is.
        let mut open: Vec<(&str, i32, &Value)> = self
            .open(facts, options)
            .into_iter()
            .filter(|e| suits(&e.1))
            .filter_map(|(name, form)| {
                let cost = |key: &str, at: i32| {
                    let part = |part: &str| form[key][part].as_i64().unwrap_or(0) as i32;
                    part("base") + part("per_level_above_first") * (at - 1)
                };
                let most = form["max_level"].as_i64().unwrap_or(1) as i32;
                let fits = |at: &i32| (cost("min_cost", *at)..=cost("max_cost", *at)).contains(&level);
                (1..=most).rev().find(fits).map(|at| (name.as_str(), at, form))
            })
            .collect();
        let mut chosen: Vec<(&str, i32)> = Vec::new();
        while let Some(&(name, at, form)) = pick(random, &open, |e| e.2["weight"].as_u64().unwrap_or(1) as u32) {
            chosen.push((name, at));
            let apart = |a: &Value, b: &str| among(facts, "enchantment", &a["exclusive_set"], b);
            open.retain(|e| e.0 != name && !apart(form, e.0) && !apart(e.2, name));
            if upto(random, 49) > level {
                break;
            }
            level /= 2;
        }
        if !chosen.is_empty() {
            put(facts, item, &chosen);
        }
    }
}

/// The potion with this name.
pub fn brew(facts: &Facts, item: &mut Item, name: &str) {
    if let Some(id) = facts.number("potion", short(name)) {
        // Neither a colour nor effects nor a name of its own.
        item.set("potion_contents", Writer(Vec::new()).bool(true).var(id).bool(false).var(0).bool(false).0);
    }
}
