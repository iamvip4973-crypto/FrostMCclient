//! What can be made of what, by the recipes in the player's own Minecraft.

use std::collections::HashMap;
use std::rc::Rc;

use frost_net::Item;
use serde_json::Value;

use crate::facts::{Facts, short};
use crate::land::rules::Rules;

/// The items that fit in one place, by number.
type Choice = Rc<[u16]>;

struct Shaped {
    width: usize,
    cells: Vec<Option<Choice>>,
    result: Item,
}

/// What a fire makes of an item.
#[derive(Clone, Debug, PartialEq)]
pub struct Baked {
    pub result: Item,
    pub ticks: i32,
    pub experience: f32,
}

pub struct Recipes {
    shaped: Vec<Shaped>,
    shapeless: Vec<(Vec<Choice>, Item)>,
    /// The first keeps what is special about it and becomes the last.
    changed: Vec<([Choice; 2], u16)>,
    /// By the kind of fire.
    baked: HashMap<String, Vec<(Choice, Baked)>>,
}

impl Recipes {
    pub fn new(rules: &Rules, facts: &Facts) -> Result<Self, String> {
        let mut all = Self { shaped: Vec::new(), shapeless: Vec::new(), changed: Vec::new(), baked: HashMap::new() };
        let mut known = HashMap::new();
        for name in rules.list("recipe") {
            let form = rules.read("recipe", &name)?;
            let mut choice = |value: &Value| Rc::clone(known.entry(value.to_string()).or_insert_with(|| choice(facts, value)));
            let result = &form["result"];
            // shortcut: 17 recipes whose result is special by itself, for suspicious stew, are left out.
            let made = result["id"].as_str().filter(|_| result["components"].is_null());
            let Some(made) = made.and_then(|n| facts.item(n, result["count"].as_i64().unwrap_or(1) as i32)) else { continue };
            match short(form["type"].as_str().unwrap_or("")) {
                "crafting_shaped" => {
                    let rows: Vec<&str> = form["pattern"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    let mut cell = |c: char| (c != ' ').then(|| choice(&form["key"][c.to_string()]));
                    let cells = rows.iter().flat_map(|r| r.chars()).map(&mut cell).collect();
                    all.shaped.push(Shaped { width: rows.first().map_or(1, |r| r.len().max(1)), cells, result: made });
                }
                "crafting_shapeless" => {
                    all.shapeless.push((form["ingredients"].as_array().into_iter().flatten().map(choice).collect(), made));
                }
                "crafting_transmute" if form["add_material_count_to_result"].is_null() => {
                    all.changed.push(([choice(&form["input"]), choice(&form["material"])], made.id));
                }
                kind @ ("smelting" | "smoking" | "blasting" | "campfire_cooking") => {
                    let ticks = form["cookingtime"].as_i64().unwrap_or(200) as i32;
                    let experience = form["experience"].as_f64().unwrap_or(0.0) as f32;
                    let baked = Baked { result: made, ticks, experience };
                    all.baked.entry(kind.to_owned()).or_default().push((choice(&form["ingredient"]), baked));
                }
                _ => {}
            }
        }
        Ok(all)
    }

    pub fn bake(&self, fire: &str, item: &Item) -> Option<&Baked> {
        self.baked.get(fire)?.iter().find(|b| b.0.contains(&item.id)).map(|b| &b.1)
    }

    /// What a grid of items makes.
    pub fn make(&self, facts: &Facts, grid: &[Option<Item>], width: usize) -> Option<Item> {
        let items: Vec<&Item> = grid.iter().flatten().collect();
        let used = (0..grid.len()).filter(|i| grid[*i].is_some()).map(|i| [i % width, i / width]);
        let [low, high] = used.fold([[usize::MAX; 2], [0; 2]], |[low, high], at| {
            [std::array::from_fn(|i| low[i].min(at[i])), std::array::from_fn(|i| high[i].max(at[i]))]
        });
        if items.is_empty() {
            return None;
        }
        let size = [high[0] + 1 - low[0], high[1] + 1 - low[1]];
        let shaped = self.shaped.iter().find(|recipe| {
            recipe.width == size[0]
                && recipe.cells.len() == size[0] * size[1]
                && [false, true].into_iter().any(|turned| {
                    recipe.cells.iter().enumerate().all(|(i, cell)| {
                        let [x, y] = [i % size[0], i / size[0]];
                        let x = if turned { size[0] - 1 - x } else { x };
                        match (cell, &grid[(low[1] + y) * width + low[0] + x]) {
                            (Some(cell), Some(item)) => cell.contains(&item.id),
                            (cell, item) => cell.is_none() && item.is_none(),
                        }
                    })
                })
        });
        if let Some(recipe) = shaped {
            return Some(recipe.result.clone());
        }
        if let Some((_, result)) = self.shapeless.iter().find(|r| r.0.len() == items.len() && all_fit(&r.0, &mut items.clone())) {
            return Some(result.clone());
        }
        let [one, other] = items[..] else { return None };
        for [input, material] in [[one, other], [other, one]] {
            let fits = |r: &&([Choice; 2], u16)| r.0[0].contains(&input.id) && r.0[1].contains(&material.id) && r.1 != input.id;
            if let Some((_, id)) = self.changed.iter().find(fits) {
                return Some(Item { id: *id, count: 1, ..input.clone() });
            }
        }
        // Two worn ones of a kind become a better one.
        let most = facts.wear(one.id)?;
        (one.id == other.id && one.count == 1 && other.count == 1).then(|| {
            let left = 2 * most - one.damage() - other.damage() + most / 20;
            let mut item = Item { id: one.id, count: 1, ..Item::default() };
            item.set_damage((most - left).max(0));
            item
        })
    }
}

fn choice(facts: &Facts, value: &Value) -> Choice {
    let names: Vec<&str> = match value {
        Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
        one => one.as_str().into_iter().collect(),
    };
    let all = names.into_iter().flat_map(|name| match name.strip_prefix('#') {
        Some(tag) => facts.tag("item", short(tag)).iter().map(String::as_str).collect(),
        None => vec![short(name)],
    });
    all.filter_map(|n| u16::try_from(facts.number("item", n)?).ok()).collect()
}

/// Whether each item can have a place of its own.
fn all_fit(places: &[Choice], items: &mut Vec<&Item>) -> bool {
    let Some((first, rest)) = places.split_first() else { return items.is_empty() };
    (0..items.len()).any(|i| {
        let item = items.remove(i);
        let fits = first.contains(&item.id) && all_fit(rest, items);
        items.insert(i, item);
        fits
    })
}

/// What stays in the grid of an item that was used up.
pub fn rest(facts: &Facts, item: &Item) -> Option<Item> {
    match facts.name("item", item.id)? {
        "water_bucket" | "lava_bucket" | "milk_bucket" => facts.item("bucket", 1),
        "honey_bottle" | "dragon_breath" => facts.item("glass_bottle", 1),
        _ => None,
    }
}
