//! What the player can set in a pack, in the order and with the words that the pack wants.

use crate::pack::{Choice, ShaderPack};
use crate::properties::Properties;

/// One place on a page of settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// Picks one of the pack's own sets of choices.
    Profiles,
    /// Another page.
    Screen(String),
    Choice(String),
}

/// A text of a pack without Minecraft's marks for colours.
fn bare(text: &str) -> String {
    let mut parts = text.split('§');
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |all, part| all + part.get(part.chars().next().map_or(0, char::len_utf8)..).unwrap_or_default())
}

impl ShaderPack {
    /// The words of the pack for its settings, in English where the language has none.
    pub fn words(&self, language: &str) -> Properties {
        let mut words = Properties::default();
        for code in ["en_us", language] {
            let name = self.names().find(|n| n.to_lowercase() == format!("lang/{code}.lang")).map(str::to_owned);
            words.0.extend(name.into_iter().flat_map(|n| self.properties(&n).0).map(|(k, v)| (k, bare(&v))));
        }
        words
    }

    /// A page of settings. The first one has no name.
    pub fn screen(&self, name: &str) -> Vec<Entry> {
        let properties = self.properties("shaders.properties");
        let key = if name.is_empty() { "screen".to_owned() } else { format!("screen.{name}") };
        let Some(text) = properties.get(&key) else {
            let all = if name.is_empty() { self.choices.keys().cloned().map(Entry::Choice).collect() } else { Vec::new() };
            return all;
        };
        let mut entries: Vec<Entry> = Vec::new();
        for word in text.split_whitespace() {
            let screen = word.strip_prefix('[').and_then(|w| w.strip_suffix(']'));
            match (word, screen) {
                ("<profile>", _) => entries.push(Entry::Profiles),
                (_, Some(screen)) => entries.push(Entry::Screen(screen.to_owned())),
                // What no other place mentions.
                ("*", _) => {
                    let shown: Vec<&str> = properties.below("screen").flat_map(|(_, v)| v.split_whitespace()).collect();
                    let rest = self.choices.keys().filter(|n| !shown.contains(&n.as_str()));
                    entries.extend(rest.cloned().map(Entry::Choice));
                }
                // Also leaves out `<empty>`, because Frost has one row for each.
                _ if self.choices.contains_key(word) => entries.push(Entry::Choice(word.to_owned())),
                _ => {}
            }
        }
        entries
    }

    /// Names of the pack's own sets, as they stand in its file.
    pub fn profiles(&self) -> Vec<String> {
        let text = self.text("shaders.properties").unwrap_or_default();
        let properties = self.properties("shaders.properties");
        let mut names: Vec<String> = properties.below("profile.").map(|(name, _)| name.to_owned()).collect();
        let place = |name: &String| {
            let line = |l: &str| l.trim().strip_prefix("profile.").and_then(|l| l.split('=').next()).map(str::trim) == Some(name);
            text.lines().position(line)
        };
        names.sort_by_key(place);
        names
    }

    fn profile(&self, name: &str, out: &mut Vec<(String, String)>, depth: usize) {
        let properties = self.properties("shaders.properties");
        for word in properties.get(&format!("profile.{name}")).unwrap_or_default().split_whitespace() {
            if let Some(other) = word.strip_prefix("profile.") {
                if depth < 16 {
                    self.profile(other, out, depth + 1);
                }
                continue;
            }
            let (name, value) = match (word.split_once(['=', ':']), word.strip_prefix('!')) {
                (Some(both), _) => both,
                // shortcut: `!program.composite` does not turn a program off, until a pack turns out to need it.
                (_, Some(name)) => (name, "false"),
                _ => (word, "true"),
            };
            if self.choices.get(name).is_some_and(|c| c.values.iter().any(|v| v == value) || c.usual == value) {
                out.retain(|o| o.0 != name);
                out.push((name.to_owned(), value.to_owned()));
            }
        }
    }

    /// The set that everything is as it wants. The largest one, because a small set may be a part of others.
    pub fn current_profile(&self) -> Option<String> {
        let size = |name: &String| {
            let mut wanted = Vec::new();
            self.profile(name, &mut wanted, 0);
            wanted.iter().all(|(name, value)| self.value(name) == Some(value)).then_some(wanted.len())
        };
        let fitting = self.profiles().into_iter().filter_map(|name| Some((size(&name)?, name)));
        fitting.filter(|f| f.0 > 0).max_by_key(|f| f.0).map(|f| f.1)
    }

    /// Takes the set some places further in the list, around its end.
    pub fn turn_profile(&mut self, by: isize) {
        let names = self.profiles();
        let now = self.current_profile().and_then(|now| names.iter().position(|n| *n == now));
        let next = now.map_or(0, |i| (i as isize + by).rem_euclid(names.len() as isize) as usize);
        if let Some(name) = names.get(next) {
            self.take_profile(name);
        }
    }

    pub fn take_profile(&mut self, name: &str) {
        let mut wanted = Vec::new();
        self.profile(name, &mut wanted, 0);
        for (name, value) in wanted {
            self.set_choice(&name, &value);
        }
    }

    fn set_choice(&mut self, name: &str, value: &str) {
        self.chosen.remove(name);
        if self.choices.get(name).is_some_and(|c| c.usual != value) {
            self.chosen.insert(name.to_owned(), value.to_owned());
        }
    }

    /// Takes a value some places further in the list, around its end.
    pub fn turn(&mut self, name: &str, by: isize) {
        let Some(Choice { values, .. }) = self.choices.get(name) else { return };
        let now = values.iter().position(|v| Some(v.as_str()) == self.value(name));
        let next = now.map_or(0, |i| (i as isize + by).rem_euclid(values.len() as isize) as usize);
        let value = values[next].clone();
        self.set_choice(name, &value);
    }

    /// What the player chose, for [`ShaderPack::choose`].
    pub fn written(&self) -> String {
        self.chosen.iter().map(|(name, value)| format!("{name}={value}\n")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Macros;
    use std::path::Path;

    #[test]
    fn our_own_pack_can_be_set() {
        let macros = Macros::from([("MC_VERSION".to_owned(), "260401".to_owned())]);
        let mut pack = ShaderPack::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("test-pack"), macros).unwrap();
        let choice = |n: &str| Entry::Choice(n.into());
        assert_eq!(pack.screen(""), [Entry::Profiles, choice("LOOK"), Entry::Screen("SHADOWS".into())]);
        assert_eq!(pack.screen("SHADOWS"), [choice("SHADOW_LIGHT"), choice("shadowDistance"), choice("shadowMapResolution")]);
        assert_eq!(pack.words("de_de").get("value.LOOK.1"), Some("Warm"));
        assert_eq!(pack.profiles(), ["LOW", "HIGH"]);
        pack.take_profile("LOW");
        assert_eq!(pack.current_profile().as_deref(), Some("LOW"));
        pack.turn_profile(1);
        assert_eq!(pack.current_profile().as_deref(), Some("HIGH"));
        pack.turn_profile(1);
        assert_eq!(pack.written(), "LOOK=0\nshadowDistance=64.0\n");
        pack.turn("shadowDistance", -1);
        pack.turn("LOOK", 1);
        assert_eq!(pack.written(), "shadowDistance=128.0\n");
        assert!(pack.program("deferred.fsh").unwrap().contains("shadowDistance = 128.0;"));
        assert_eq!(bare("§aGreen§r and §lbold§"), "Green and bold");
    }
}
