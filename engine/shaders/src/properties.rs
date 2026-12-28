//! Files with one `key = value` in each line.

use std::collections::BTreeMap;

use crate::preprocess::{Macros, resolve};

#[derive(Clone, Debug, Default)]
pub struct Properties(pub BTreeMap<String, String>);

impl Properties {
    /// Conditions are decided with these names. The text cannot add any.
    pub fn read(text: &str, macros: &Macros) -> Self {
        let text = resolve(text, &mut macros.clone());
        let lines = text.lines().map(str::trim).filter(|l| !l.starts_with(['#', '!']));
        Self(lines.filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned())).collect())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// All that start with `before`, without it.
    pub fn below<'a>(&'a self, before: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.0.range(before.to_owned()..).map_while(move |(k, v)| Some((k.strip_prefix(before)?, v.as_str())))
    }
}

/// `minecraft:oak_door:facing=north,south:half=lower`: a block, an item or a creature.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    /// With its namespace.
    pub name: String,
    /// Any of these values will do.
    pub properties: Vec<(String, Vec<String>)>,
}

impl Named {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(':').peekable();
        let first = parts.next().filter(|p| !p.is_empty() && !p.starts_with('%') && !p.contains('='))?;
        let name = match parts.next_if(|p| !p.contains('=')) {
            Some(name) => format!("{first}:{name}"),
            None => format!("minecraft:{first}"),
        };
        let property = |p: &str| {
            let (key, values) = p.split_once('=')?;
            Some((key.to_owned(), values.split(',').map(str::to_owned).collect()))
        };
        Some(Self { name, properties: parts.map(property).collect::<Option<_>>()? })
    }

    pub fn fits<'a>(&self, name: &str, value: impl Fn(&str) -> Option<&'a str>) -> bool {
        self.name == name && self.properties.iter().all(|(key, any)| value(key).is_some_and(|v| any.iter().any(|a| a == v)))
    }
}

/// `block.31 = grass fern` and so on: which number the pack gives to what. `kind` is `block.`, `item.` or `entity.`.
pub fn numbered(properties: &Properties, kind: &str) -> Vec<(i32, Named)> {
    let mut out: Vec<(i32, Named)> = Vec::new();
    for (number, names) in properties.below(kind) {
        let Ok(number) = number.parse() else { continue };
        out.extend(names.split_whitespace().filter_map(Named::parse).map(|n| (number, n)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_get_the_numbers_of_the_pack() {
        let text = "# a list\nblock.31 = grass \\\n  minecraft:fern\n#if MC_VERSION >= 11300\nblock.7=oak_door:facing=north,south:half=lower\n\
            #else\nblock.8=no\n#endif\nblock.x=no\nblocks=no\nblock.9=%tag :no";
        let properties = Properties::read(text, &Macros::from([("MC_VERSION".into(), "260401".into())]));
        let all = numbered(&properties, "block.");
        assert_eq!(
            all.iter().map(|(n, b)| (*n, b.name.as_str())).collect::<Vec<_>>(),
            [(31, "minecraft:grass"), (31, "minecraft:fern"), (7, "minecraft:oak_door"),]
        );
        let door = |facing: &'static str| {
            all[2].1.fits("minecraft:oak_door", |key| match key {
                "facing" => Some(facing),
                "half" => Some("lower"),
                _ => None,
            })
        };
        assert!(door("south") && !door("east") && !all[2].1.fits("minecraft:oak_door", |_| None));
    }
}
