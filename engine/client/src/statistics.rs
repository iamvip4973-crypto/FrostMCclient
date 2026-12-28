//! What the server has counted for the player.

use std::collections::{BTreeMap, HashMap};

use crate::game::Game;

pub const GROUPS: [&str; 3] = ["General", "Items", "Creatures"];
/// Names and values for each of [`GROUPS`].
pub type Rows = [Vec<(String, String)>; 3];

#[derive(Debug, Default)]
pub struct Counts {
    /// By kind and thing, as the protocol numbers them.
    all: HashMap<[i32; 2], i32>,
    /// Something is new.
    pub changed: bool,
}

impl Counts {
    /// The server sends all of them at first, and later only those that have changed.
    pub fn add(&mut self, new: Vec<[i32; 3]>) {
        self.all.extend(new.into_iter().map(|[kind, thing, count]| ([kind, thing], count)));
        self.changed = true;
    }
}

impl Game {
    pub fn count_up(&self) -> Rows {
        let mut rows = Rows::default();
        // Items by total, with what happened to them.
        let mut items: BTreeMap<String, Vec<(&str, i32)>> = BTreeMap::new();
        for (&[kind, thing], &count) in &self.counts.all {
            let kind = self.facts.name("stat_type", kind as u16);
            let name = |registry: &str| {
                let name = self.facts.name(registry, thing as u16);
                (self.words.say(&format!("{}.minecraft.{name}", registry.trim_end_matches("_type"))), name)
            };
            let what = match kind {
                "custom" => {
                    let id = self.facts.name("custom_stat", thing as u16);
                    rows[0].push((self.words.say(&format!("stat.minecraft.{id}")), shown(id, count)));
                    continue;
                }
                "killed" => {
                    rows[2].push((name("entity_type").0, format!("killed {count}")));
                    continue;
                }
                "killed_by" => {
                    rows[2].push((name("entity_type").0, format!("killed you {count}")));
                    continue;
                }
                "mined" => "mined",
                "crafted" => "crafted",
                "used" => "used",
                "broken" => "worn out",
                "picked_up" => "picked up",
                "dropped" => "dropped",
                _ => continue,
            };
            let (own, id) = name(if kind == "mined" { "block" } else { "item" });
            // Items of blocks have the block's name.
            let own = self.words.translated(&format!("block.minecraft.{id}")).map_or(own, str::to_owned);
            items.entry(own).or_default().push((what, count));
        }
        rows[0].sort();
        rows[2].sort();
        let mut items: Vec<_> = items.into_iter().collect();
        items.sort_by_key(|(_, all)| std::cmp::Reverse(all.iter().map(|a| i64::from(a.1)).sum::<i64>()));
        rows[1] = items
            .into_iter()
            .map(|(name, mut all)| {
                all.sort_unstable();
                (name, all.iter().map(|(what, count)| format!("{what} {count}")).collect::<Vec<_>>().join(", "))
            })
            .collect();
        rows
    }
}

/// Some are counted in ticks, centimetres or tenths of a heart's half.
fn shown(id: &str, count: i32) -> String {
    let count = f64::from(count);
    if id.ends_with("_one_cm") {
        let meters = count / 100.0;
        if meters >= 1000.0 { format!("{:.2} km", meters / 1000.0) } else { format!("{meters:.1} m") }
    } else if id.ends_with("_time") || id.starts_with("time_since") {
        let minutes = count / 1200.0;
        if minutes >= 60.0 { format!("{:.1} h", minutes / 60.0) } else { format!("{minutes:.1} min") }
    } else if id.starts_with("damage_") {
        format!("{:.1}", count / 10.0)
    } else {
        count.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::shown;

    #[test]
    fn units_are_those_of_people() {
        let is = |id, count, text: &str| assert_eq!(shown(id, count), text);
        is("walk_one_cm", 123_456, "1.23 km");
        is("sneak_time", 1800, "1.5 min");
        is("play_time", 72_000 * 3, "3.0 h");
        is("damage_dealt", 55, "5.5");
        is("jump", 7, "7");
    }
}
