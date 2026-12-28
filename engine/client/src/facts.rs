//! What `prepare/FrostPrepare.java` wrote down about the player's Minecraft: names behind the ids, and items.

use std::collections::HashMap;
use std::path::Path;

use frost_net::{Item, Nbt};
use serde_json::Value;

/// Width, height, height of the eyes, where riders sit, and which point of its own it sits with.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Shape(pub f64, pub f64, pub f64, pub Vec<[f64; 3]>, pub [f64; 3]);

#[derive(Debug, Default)]
pub struct Facts {
    /// By registry, the names in the order of the ids.
    registries: HashMap<String, Vec<String>>,
    pub items: Vec<ItemKind>,
    shapes: HashMap<String, Shape>,
    /// The pages of the creative inventory.
    pub tabs: Vec<Tab>,
    /// Of each number on a map.
    pub map_colors: Vec<[u8; 4]>,
    /// What effects change, what potions hold, and the colours of fireworks that have names.
    pub effects: Value,
}

#[derive(Debug, Default)]
pub struct Tab {
    /// Key in the language file.
    pub title: String,
    pub icon: u16,
    pub top: bool,
    pub column: usize,
    /// Counted from the right. These are there on every page.
    pub right: bool,
    /// Mods add pages with more tabs.
    pub page: usize,
    /// `category`, `search`, `hotbar` or `inventory`.
    pub kind: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Default)]
pub struct ItemKind {
    pub name: String,
    /// The block it places.
    pub block: Option<String>,
    /// The usual components, as in data packs.
    pub components: Value,
}

pub fn local(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

pub fn read(file: &Path) -> Result<String, String> {
    std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

impl Facts {
    pub fn load(folder: &Path) -> Result<Self, String> {
        let json =
            |name: &str| read(&folder.join(name)).and_then(|t| serde_json::from_str(&t).map_err(|e| format!("{name}: {e}")));
        let registries: Value = json("registries.json")?;
        let registries = registries.as_object().into_iter().flatten().map(|(name, entries)| {
            let entries = entries.as_array().into_iter().flatten().map(|e| e.as_str().unwrap_or_default().to_owned());
            (name.clone(), entries.collect::<Vec<_>>())
        });
        let mut facts = Self {
            registries: registries.collect(),
            items: Vec::new(),
            shapes: HashMap::new(),
            tabs: Vec::new(),
            map_colors: Vec::new(),
            effects: json("effects.json")?,
        };
        let colors = json("maps.json")?;
        let color = |c: &Value| {
            let [a, r, g, b] = (c.as_i64().unwrap_or(0) as i32).to_be_bytes();
            [r, g, b, a]
        };
        facts.map_colors = colors["colors"].as_array().into_iter().flatten().map(color).collect();
        facts.shapes = serde_json::from_value(json("entities.json")?).map_err(|e| format!("entities.json: {e}"))?;
        let mut items: Value = json("items.json")?;
        facts.items = facts
            .names("item")
            .iter()
            .map(|name| {
                let row = &mut items[name];
                ItemKind {
                    name: name.clone(),
                    block: row["block"].as_str().map(str::to_owned),
                    components: row["components"].take(),
                }
            })
            .collect();
        // Those of mods come after Minecraft's own.
        let components = facts.names("data_component_type").iter().map(String::as_str).take_while(|c| !c.contains(':'));
        if !components.eq(frost_net::components().iter().map(|c| c.0)) {
            return Err(format!("{} is from another version of Minecraft than {}", folder.display(), frost_net::version().name));
        }
        let tabs = json("tabs.json")?;
        let mut tabs: Vec<_> = tabs.as_object().into_iter().flatten().collect();
        // Minecraft's own come first.
        tabs.sort_by_key(|(name, _)| name.contains(':'));
        facts.tabs = tabs.into_iter().map(|(_, t)| facts.tab(t)).collect();
        // Fabric puts tabs of mods into the free places, and then onto the next pages.
        let places: Vec<_> = facts.tabs.iter().map(|t| (t.top, t.right, t.column)).collect();
        for (i, tab) in facts.tabs.iter_mut().enumerate() {
            tab.page = places[..i].iter().filter(|p| **p == places[i]).count();
        }
        if facts.tabs.is_empty() {
            return Err("tabs.json is empty".into());
        }
        Ok(facts)
    }

    fn tab(&self, json: &Value) -> Tab {
        let word = |key: &str| json[key].as_str().unwrap_or_default();
        let id = |name: &str| self.id("item", name).unwrap_or(0) as u16;
        let item = |text: &str| match text.strip_prefix('#') {
            // As it would come from a server.
            Some(hex) => {
                let digits: Vec<u8> = hex.bytes().filter_map(|c| char::from(c).to_digit(16)).map(|d| d as u8).collect();
                let bytes: Vec<u8> = digits.as_chunks::<2>().0.iter().map(|[a, b]| a << 4 | b).collect();
                Item::read(&mut frost_net::Reader { data: &bytes }).ok().flatten()
            }
            None => Some(Item { id: id(text), count: 1, ..Item::default() }),
        };
        Tab {
            title: word("title").to_owned(),
            icon: id(word("icon")),
            top: json["top"] == true,
            column: json["column"].as_u64().unwrap_or(0) as usize,
            right: json["right"] == true,
            page: 0,
            kind: word("kind").to_owned(),
            items: json["items"].as_array().into_iter().flatten().filter_map(|i| item(i.as_str()?)).collect(),
        }
    }

    pub fn names(&self, registry: &str) -> &[String] {
        self.registries.get(registry).map_or(&[], Vec::as_slice)
    }

    pub fn name(&self, registry: &str, id: impl TryInto<usize>) -> &str {
        id.try_into().ok().and_then(|id: usize| self.names(registry).get(id)).map_or("", String::as_str)
    }

    pub fn shape(&self, kind: &str) -> Shape {
        self.shapes.get(kind).cloned().unwrap_or_else(|| Shape(0.6, 1.8, 1.62, Vec::new(), [0.0; 3]))
    }

    pub fn id(&self, registry: &str, name: &str) -> Option<usize> {
        self.names(registry).iter().position(|n| n == local(name))
    }

    /// What a server has under a number that is something else here, or nothing: the first 5 names, and how many there are.
    pub fn strangers<'a>(&self, numbers: &'a frost_net::Numbers) -> (Vec<&'a str>, usize) {
        let known = numbers.iter().filter_map(|(registry, entries)| Some((self.registries.get(local(registry))?, entries)));
        let mut strange = known.flat_map(|(names, entries)| {
            let same =
                |id: i32, name: &str| usize::try_from(id).ok().and_then(|i| names.get(i)).is_some_and(|n| n == local(name));
            entries.iter().filter(move |(id, name)| !same(*id, name)).map(|(_, name)| name.as_str())
        });
        let first: Vec<_> = strange.by_ref().take(5).collect();
        let count = first.len() + strange.count();
        (first, count)
    }

    pub fn item(&self, id: u16) -> &ItemKind {
        self.items.get(usize::from(id)).unwrap_or(&self.items[0])
    }

    /// A component of the usual item of this kind.
    pub fn component(&self, item: &Item, name: &str) -> &Value {
        &self.item(item.id).components[format!("minecraft:{name}")]
    }

    /// How much of a bundle is taken, 0 to 1.
    pub fn fullness(&self, item: &Item) -> f32 {
        let parts = item.component("bundle_contents").map_or(&[][..], Nbt::list).iter().filter_map(Item::of);
        // shortcut: a bundle within counts as a sixteenth, whatever it holds.
        parts
            .map(|i| i.count as f32 / if i.component("bundle_contents").is_some() { 16.0 } else { self.max_stack(&i) as f32 })
            .sum()
    }

    pub fn max_stack(&self, item: &Item) -> i32 {
        let own = item.component("max_stack_size").and_then(frost_net::Nbt::int);
        own.or_else(|| self.component(item, "max_stack_size").as_i64()).unwrap_or(1) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strangers_are_found() {
        let mut facts = Facts::default();
        facts.registries.insert("item".into(), vec!["air".into(), "m:x".into()]);
        let numbers = |list: &[(i32, &str)]| {
            let entries: Vec<_> = list.iter().map(|(i, n)| (*i, (*n).to_owned())).collect();
            vec![("minecraft:item".to_owned(), entries.clone()), ("other:unknown".to_owned(), entries)]
        };
        assert_eq!(facts.strangers(&numbers(&[(0, "minecraft:air"), (1, "m:x")])), (Vec::new(), 0));
        // Another place, one too many and a number that cannot be.
        let wrong = numbers(&[(0, "m:x"), (2, "m:y"), (-1, "minecraft:air")]);
        assert_eq!(facts.strangers(&wrong), (vec!["m:x", "m:y", "minecraft:air"], 3));
    }
}
