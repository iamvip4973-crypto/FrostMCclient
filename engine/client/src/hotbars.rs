//! Hotbars that creative players keep for later, on any server.

use std::collections::BTreeMap;
use std::path::Path;

use frost_net::Item;
use serde::{Deserialize, Serialize};

use crate::facts::Facts;
use crate::settings;

const FILE: &str = "hotbars.json";

/// Everything goes by its name, so that it stays the same with other mods.
// shortcut: numbers within the components, as those of enchantments, are the server's. A server with its own enchantments shows others.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Kept {
    id: String,
    count: i32,
    /// Bytes in hexadecimal digits.
    components: BTreeMap<String, String>,
    removed: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Hotbars(BTreeMap<u8, Vec<Option<Kept>>>);

impl Kept {
    fn new(item: &Item, facts: &Facts) -> Self {
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect();
        Self {
            id: facts.item(item.id).name.clone(),
            count: item.count,
            components: item.parts().map(|(name, bytes)| (name.to_owned(), hex(bytes))).collect(),
            removed: item.lacks().map(str::to_owned).collect(),
        }
    }

    fn item(&self, facts: &Facts) -> Option<Item> {
        let digit = |c: u8| char::from(c).to_digit(16).map(|d| d as u8);
        let bytes = |hex: &str| {
            let pairs = hex.as_bytes().chunks(2);
            pairs.map(|p| Some(digit(p[0])? << 4 | digit(*p.get(1)?)?)).collect::<Option<Vec<u8>>>()
        };
        let parts = self.components.iter().map(|(name, hex)| Some((name.as_str(), bytes(hex)?))).collect::<Option<Vec<_>>>()?;
        let id = u16::try_from(facts.id("item", &self.id)?).ok()?;
        Item::from_parts(id, self.count.clamp(1, 99), &parts, &self.removed)
    }
}

impl Hotbars {
    pub fn load(folder: &Path) -> Self {
        settings::load(folder, FILE)
    }

    pub fn keep(&mut self, number: u8, items: &[Option<Item>], facts: &Facts, folder: &Path) -> Result<(), String> {
        self.0.insert(number, items.iter().map(|i| i.as_ref().map(|i| Kept::new(i, facts))).collect());
        settings::save(folder, FILE, self)
    }

    /// Nine places. `None` if nothing was kept there.
    pub fn get(&self, number: u8, facts: &Facts) -> Option<Vec<Option<Item>>> {
        let row = self.0.get(&number)?;
        Some((0..9).map(|i| row.get(i)?.as_ref()?.item(facts)).collect())
    }
}
