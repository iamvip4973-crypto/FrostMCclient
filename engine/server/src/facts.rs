//! What a server tells a player before the game begins, and names and numbers of things, from the player's own Minecraft.

use std::collections::HashMap;
use std::path::Path;

use frost_net::{Item, Nbt, Writer};
use frost_world::BlockTable;
use serde_json::Value;

use crate::land::rules::Rules;

/// The kinds of things that data files define and whose numbers appear in packets.
const DEFINED: [&str; 31] = [
    "banner_pattern",
    "block_sound_set",
    "cat_sound_variant",
    "cat_variant",
    "chat_type",
    "chicken_sound_variant",
    "chicken_variant",
    "cow_sound_variant",
    "cow_variant",
    "damage_type",
    "decorated_pot_pattern",
    "dialog",
    "dimension_type",
    "enchantment",
    "frog_variant",
    "instrument",
    "jukebox_song",
    "painting_variant",
    "pig_sound_variant",
    "pig_variant",
    "sulfur_cube_archetype",
    "test_environment",
    "test_instance",
    "timeline",
    "trim_material",
    "trim_pattern",
    "wolf_sound_variant",
    "wolf_variant",
    "world_clock",
    "worldgen/biome",
    "zombie_nautilus_variant",
];

/// What is kept of the items.
const COMPONENTS: [&str; 14] = [
    "attribute_modifiers",
    "blocks_attacks",
    "consumable",
    "cooking_fuel",
    "damage_resistant",
    "enchantable",
    "equippable",
    "food",
    "max_damage",
    "max_stack_size",
    "repairable",
    "tool",
    "use_remainder",
    "weapon",
];

pub struct Facts {
    pub table: BlockTable,
    /// Names by number, without `minecraft:`.
    names: HashMap<String, Vec<String>>,
    /// The block that an item puts into the world.
    blocks: HashMap<u16, String>,
    /// What each item is by itself, by number: those of its components that matter here.
    items: Vec<Value>,
    /// Kind and tag, with the names of what is in it.
    tags: HashMap<(String, String), Vec<String>>,
    /// The packets that tell a player all of it.
    pub greeting: Vec<Writer>,
}

pub(crate) fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn nbt(value: &Value) -> Nbt {
    match value {
        Value::Null => Nbt::End,
        Value::Bool(v) => Nbt::Int((*v).into()),
        Value::Number(v) => v.as_i64().map_or_else(|| Nbt::Float(v.as_f64().unwrap_or(0.0)), Nbt::Int),
        Value::String(v) => Nbt::String(v.clone()),
        Value::Array(v) => Nbt::List(v.iter().map(nbt).collect()),
        Value::Object(v) => Nbt::Compound(v.iter().map(|(k, v)| (k.clone(), nbt(v))).collect()),
    }
}

impl Facts {
    /// `data` is the folder with the files of `engine/prepare`.
    pub fn new(rules: &Rules, data: &Path) -> Result<Self, String> {
        let read = |name: &str| std::fs::read_to_string(data.join(name)).map_err(|e| format!("{name}: {e}"));
        let json = |name: &str| serde_json::from_str::<Value>(&read(name)?).map_err(|e| format!("{name}: {e}"));
        let mut names: HashMap<String, Vec<String>> = HashMap::new();
        for (kind, all) in json("registries.json")?.as_object().into_iter().flatten() {
            let all = all.as_array().into_iter().flatten().filter_map(Value::as_str);
            names.insert(kind.clone(), all.map(|n| short(n).to_owned()).collect());
        }
        let mut greeting = Vec::new();
        for kind in DEFINED {
            let these = rules.list(kind);
            if these.is_empty() {
                continue;
            }
            let packet = Writer::packet(7).string(&format!("minecraft:{kind}")).var(these.len() as i32);
            greeting.push(these.iter().try_fold(packet, |packet, name| {
                let value = rules.read(kind, name)?;
                Ok::<_, String>(packet.string(&format!("minecraft:{name}")).bool(true).nbt(&nbt(&value)))
            })?);
            names.insert(kind.into(), these);
        }
        let mut tags = HashMap::new();
        for kind in names.keys() {
            for tag in rules.list(&format!("tags/{kind}")) {
                let members = members(rules, kind, &tag, 0)?;
                tags.insert((kind.clone(), tag), members);
            }
        }
        greeting.push(all_tags(&names, &tags));
        let numbers: HashMap<&str, u16> = names["item"].iter().enumerate().map(|(i, n)| (n.as_str(), i as u16)).collect();
        let mut items = json("items.json")?;
        let block =
            |(name, item): (&String, &Value)| Some((*numbers.get(short(name))?, short(item["block"].as_str()?).to_owned()));
        let blocks = items.as_object().into_iter().flatten().filter_map(block).collect();
        let own = |name: &String| {
            let Value::Object(all) = items[name]["components"].take() else { return Value::Null };
            all.into_iter().map(|(k, v)| (short(&k).to_owned(), v)).filter(|(k, _)| COMPONENTS.contains(&k.as_str())).collect()
        };
        let items = names["item"].iter().map(own).collect();
        Ok(Self { items, table: BlockTable::parse(&read("blocks.json")?)?, blocks, names, tags, greeting })
    }

    #[cfg(test)]
    pub(crate) fn only(table: BlockTable, tags: &[(&str, &str)]) -> Self {
        let mut all: HashMap<_, Vec<String>> = HashMap::new();
        for (tag, block) in tags {
            all.entry(("block".to_owned(), (*tag).to_owned())).or_default().push((*block).to_owned());
        }
        Self { items: Vec::new(), table, names: HashMap::new(), blocks: HashMap::new(), tags: all, greeting: Vec::new() }
    }

    pub fn number(&self, kind: &str, name: &str) -> Option<i32> {
        self.names.get(kind)?.iter().position(|n| n == short(name)).map(|i| i as i32)
    }

    pub fn name(&self, kind: &str, number: u16) -> Option<&str> {
        self.names.get(kind)?.get(usize::from(number)).map(String::as_str)
    }

    /// Whether something is in a tag, both without `minecraft:`.
    pub fn tagged(&self, kind: &str, tag: &str, name: &str) -> bool {
        self.tags.get(&(kind.to_owned(), tag.to_owned())).is_some_and(|t| t.iter().any(|n| n == name))
    }

    pub fn tag(&self, kind: &str, tag: &str) -> &[String] {
        self.tags.get(&(kind.to_owned(), tag.to_owned())).map_or(&[], Vec::as_slice)
    }

    /// Whether `word` means something: its name, or `#` and a tag that it is in.
    pub fn names(&self, kind: &str, word: &str, name: &str) -> bool {
        word.strip_prefix('#').map_or_else(|| short(word) == name, |tag| self.tagged(kind, short(tag), name))
    }

    pub fn item(&self, name: &str, count: i32) -> Option<Item> {
        Some(Item { id: u16::try_from(self.number("item", name)?).ok()?, count, ..Item::default() })
    }

    /// All names of a kind, without `minecraft:`.
    pub fn all(&self, kind: &str) -> &[String] {
        self.names.get(kind).map_or(&[], Vec::as_slice)
    }

    /// What an item is by itself. `Null` if it has nothing of that name.
    pub fn component(&self, item: u16, name: &str) -> &Value {
        self.items.get(usize::from(item)).map_or(&Value::Null, |i| &i[name])
    }

    /// How many fit on one stack.
    pub fn stack(&self, item: u16) -> i32 {
        self.component(item, "max_stack_size").as_i64().unwrap_or(64) as i32
    }

    /// How often it can be used until it breaks.
    pub fn wear(&self, item: u16) -> Option<i32> {
        self.component(item, "max_damage").as_i64().map(|d| d as i32)
    }

    /// The enchantments on an item or in a book, with their levels.
    pub fn enchantments<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = (&'a str, i32)> {
        let all = ["enchantments", "stored_enchantments"].into_iter().filter_map(|c| item.component(c)).flat_map(Nbt::list);
        all.filter_map(|e| match e.list() {
            [id, level] => Some((self.name("enchantment", u16::try_from(id.int()?).ok()?)?, level.int()? as i32)),
            _ => None,
        })
    }

    /// The level of an enchantment on an item, 0 without it.
    pub fn enchantment(&self, item: &Item, name: &str) -> i32 {
        let Some(number) = self.number("enchantment", name) else { return 0 };
        let all = item.component("enchantments").map_or(&[][..], Nbt::list);
        let level = |e: &Nbt| (e.list().first()?.int()? == i64::from(number)).then(|| e.list().get(1)?.int()).flatten();
        all.iter().find_map(level).unwrap_or(0) as i32
    }

    pub fn block_of(&self, item: u16) -> Option<&str> {
        self.blocks.get(&item).map(String::as_str)
    }

    pub fn item_for(&self, block: &str) -> Option<u16> {
        self.blocks.iter().filter(|(_, b)| *b == block).map(|(item, _)| *item).min()
    }
}

/// The names in a tag, with those of the tags that it names.
pub(crate) fn members(rules: &Rules, kind: &str, tag: &str, depth: u32) -> Result<Vec<String>, String> {
    if depth > 16 {
        return Err(format!("the tag {tag} contains itself"));
    }
    let mut all: Vec<String> = Vec::new();
    for value in rules.read(&format!("tags/{kind}"), tag)?["values"].as_array().into_iter().flatten() {
        let Some(name) = value.as_str().or(value["id"].as_str()) else { continue };
        let more = match name.strip_prefix('#') {
            Some(other) => members(rules, kind, short(other), depth + 1)?,
            None => vec![short(name).to_owned()],
        };
        more.into_iter().for_each(|name| {
            if !all.contains(&name) {
                all.push(name);
            }
        });
    }
    Ok(all)
}

fn all_tags(names: &HashMap<String, Vec<String>>, tags: &HashMap<(String, String), Vec<String>>) -> Writer {
    let mut kinds: Vec<&String> = tags.keys().map(|t| &t.0).collect();
    kinds.sort();
    kinds.dedup();
    kinds.iter().fold(Writer::packet(14).var(kinds.len() as i32), |packet, kind| {
        let numbers: HashMap<&str, i32> = names[*kind].iter().enumerate().map(|(i, n)| (n.as_str(), i as i32)).collect();
        let these: Vec<_> = tags.iter().filter(|t| t.0.0 == **kind).collect();
        let packet = packet.string(&format!("minecraft:{kind}")).var(these.len() as i32);
        these.iter().fold(packet, |packet, ((_, tag), members)| {
            let members: Vec<i32> = members.iter().filter_map(|m| numbers.get(m.as_str()).copied()).collect();
            let packet = packet.string(&format!("minecraft:{tag}")).var(members.len() as i32);
            members.into_iter().fold(packet, Writer::var)
        })
    })
}
