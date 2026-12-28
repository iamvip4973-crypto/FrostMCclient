//! Alloy Resolver: what a set of mods needs, and why it would not work.
//!
//! [`read`] takes the facts out of a jar of any loader, [`resolve`] compares them with each other and with the
//! place where they should run. Nothing in a jar is run or trusted.

mod evidence;
mod mixins;
mod read;
mod version;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub use evidence::{Status, status, status_of_project};
pub use mixins::{Change, Kind};
pub use read::{read, read_file};
pub use version::{fits_fabric, fits_maven};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    Fabric,
    Quilt,
    NeoForge,
    Forge,
}

impl Loader {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fabric => "Fabric",
            Self::Quilt => "Quilt",
            Self::NeoForge => "NeoForge",
            Self::Forge => "Forge",
        }
    }

    /// The word for it in the marketplaces.
    pub fn word(self) -> &'static str {
        match self {
            Self::Fabric => "fabric",
            Self::Quilt => "quilt",
            Self::NeoForge => "neoforge",
            Self::Forge => "forge",
        }
    }

    /// Quilt also runs mods for Fabric.
    fn runs(self, other: Self) -> bool {
        self == other || (self, other) == (Self::Quilt, Self::Fabric)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Both,
    Client,
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bond {
    Required,
    /// Must not be there. The loader refuses to start.
    Breaks,
    /// Starts, but its author advises against it.
    Discouraged,
}

/// What a mod says about another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub id: String,
    pub bond: Bond,
    /// One of them has to fit. Empty: any version.
    pub ranges: Vec<String>,
    /// Written the way of Forge and NeoForge.
    pub maven: bool,
}

impl Need {
    /// None if the versions cannot be compared.
    fn fits(&self, version: &str) -> Option<bool> {
        let mut answer = Some(self.ranges.is_empty());
        for range in &self.ranges {
            match if self.maven { fits_maven(version, range) } else { fits_fabric(version, range) } {
                Some(true) => return Some(true),
                None => answer = None,
                Some(false) => {}
            }
        }
        answer
    }

    fn wanted(&self) -> String {
        if self.ranges.is_empty() { String::new() } else { format!(" {}", self.ranges.join(" or ")) }
    }
}

/// The facts of one jar.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModFile {
    pub file: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub about: String,
    /// Every loader that the jar has a description for.
    pub loaders: Vec<Loader>,
    pub side: Side,
    /// It says that it does something in the client.
    pub client_start: bool,
    /// Files with changes to the classes of Minecraft.
    pub mixins: Vec<String>,
    /// What these change.
    #[serde(skip)]
    pub changes: Vec<Change>,
    #[serde(skip)]
    pub needs: Vec<Need>,
    /// Other names, and the mods that come inside of this jar, with their versions.
    #[serde(skip)]
    pub brings: Vec<(String, String)>,
    /// Its blocks and items, as `mod:name`.
    #[serde(skip)]
    pub things: Vec<String>,
}

/// Which part of Frost Alloy a mod needs in Frost Native.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    /// The server of the player's own worlds. No second client is needed.
    Worlds,
    /// Alloy Legacy: Minecraft's client next to Frost.
    Client,
    WorldsAndClient,
    /// It changes how Minecraft draws, which Minecraft does not do here.
    NotNeeded,
}

impl ModFile {
    pub fn runs_on(&self, loader: Loader) -> bool {
        self.loaders.iter().any(|l| loader.runs(*l))
    }

    pub fn backend(&self) -> Backend {
        match (evidence::is_for_drawing(&self.id), self.side) {
            (true, Side::Client) => Backend::NotNeeded,
            (false, Side::Client) => Backend::Client,
            (false, Side::Both) if self.client_start => Backend::WorldsAndClient,
            _ => Backend::Worlds,
        }
    }
}

/// Where the mods should run.
#[derive(Clone, Debug)]
pub struct Place {
    pub minecraft: String,
    pub loader: Loader,
    /// If it is known.
    pub loader_version: Option<String>,
    /// Frost Native instead of Minecraft with a loader.
    pub native: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// It will not start like this.
    Stop,
    /// It may start, but something can go wrong.
    Warning,
    Note,
}

/// Something that the player should know, and what can be done.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    pub level: Level,
    /// The jar that it is about.
    pub file: String,
    pub what: String,
    pub help: String,
    /// The id of a mod that is missing, so that it can be looked for.
    pub missing: Option<String>,
}

const LOADER_IDS: [&str; 6] = ["fabricloader", "fabric-loader", "quilt_loader", "neoforge", "forge", "fml"];

/// Everything that is wrong with these mods in this place, the worst first.
pub fn resolve(mods: &[ModFile], place: &Place) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut owners: HashMap<&str, Vec<(&ModFile, &str)>> = HashMap::new();
    let mut things: HashMap<&str, &ModFile> = HashMap::new();
    let mut taken: HashMap<&str, Vec<(&ModFile, &Change)>> = HashMap::new();
    let runs = |m: &ModFile| m.runs_on(place.loader);
    for m in mods.iter().filter(|m| runs(m)) {
        owners.entry(&m.id).or_default().push((m, &m.version));
        for (id, version) in &m.brings {
            owners.entry(id).or_default().push((m, version));
        }
    }
    for m in mods {
        let mut say = |level, what: String, help: String, missing: Option<&str>| {
            findings.push(Finding { level, file: m.file.clone(), what, help, missing: missing.map(str::to_owned) });
        };
        let name = &m.name;
        if !runs(m) {
            let made_for: Vec<_> = m.loaders.iter().map(|l| l.label()).collect();
            let here = if place.native { "Frost Native" } else { place.loader.label() };
            let what = format!("{name} is made for {}, which {here} does not run.", made_for.join(" and "));
            let help = format!("Look for a version for {}, or remove it.", place.loader.label());
            say(Level::Stop, what, help, None);
            continue;
        }
        let twins: Vec<_> = owners[m.id.as_str()].iter().filter(|(o, _)| o.id == m.id && o.file != m.file).collect();
        if let Some((other, _)) = twins.first() {
            let what = format!("{name} is there twice: {} and {}.", m.file, other.file);
            say(Level::Stop, what, "Keep the newer file and remove the other.".to_owned(), None);
        }
        for need in &m.needs {
            let (label, found) = if need.id == "minecraft" {
                ("Minecraft".to_owned(), vec![place.minecraft.as_str()])
            } else if LOADER_IDS.contains(&need.id.as_str()) {
                (format!("{} Loader", place.loader.label()), place.loader_version.as_deref().into_iter().collect())
            } else if ["java", "mixinextras"].contains(&need.id.as_str()) {
                // Java comes with the instance, and the other one with every loader.
                continue;
            } else {
                let owners = owners.get(need.id.as_str()).map(Vec::as_slice).unwrap_or_default();
                let label = owners.iter().find(|(o, _)| o.id == need.id).map_or(&need.id, |(o, _)| &o.name);
                let others = owners.iter().filter(|(o, _)| o.file != m.file || need.bond == Bond::Required);
                (label.clone(), others.map(|(_, version)| *version).collect())
            };
            let of_place = need.id == "minecraft" || LOADER_IDS.contains(&need.id.as_str());
            let wanted = need.wanted();
            let fitting = found.iter().any(|version| need.fits(version) != Some(false));
            match (need.bond, found.first()) {
                (Bond::Required, None) if of_place => {}
                (Bond::Required, None) => say(
                    Level::Stop,
                    format!("{name} needs {label}{wanted}, which is not there."),
                    format!("Install {label}."),
                    Some(&need.id),
                ),
                (Bond::Required, Some(version)) if !fitting => say(
                    Level::Stop,
                    format!("{name} {} needs {label}{wanted}, but {version} is there.", m.version),
                    if of_place {
                        format!("Look for a version of {name} for {label} {version}.")
                    } else {
                        format!("Change the version of {label}.")
                    },
                    None,
                ),
                (Bond::Breaks, Some(version)) if fitting => say(
                    Level::Stop,
                    format!("{name} does not work together with {label} {version}."),
                    format!("Remove one of them, or look for another version of {label}."),
                    None,
                ),
                (Bond::Discouraged, Some(version)) if fitting => say(
                    Level::Warning,
                    format!("The author of {name} advises against {label} {version}."),
                    "Remove one of them if something goes wrong.".to_owned(),
                    None,
                ),
                _ => {}
            }
        }
        for thing in &m.things {
            if let Some(other) = things.insert(thing, m)
                && other.id != m.id
            {
                let what = format!("{name} and {} both bring {thing}.", other.name);
                say(Level::Warning, what, "Only one of the two can be used. Remove one of these mods.".to_owned(), None);
                break;
            }
        }
        let mut clash = None;
        for change in m.changes.iter().filter(|c| matches!(c.kind, Kind::Redirect | Kind::Overwrite)) {
            let others = taken.entry(&change.class).or_default();
            clash = clash.or(others.iter().find(|(o, c)| o.id != m.id && c.clashes(change)).map(|(o, _)| (*o, change)));
            others.push((m, change));
        }
        if let Some((other, change)) = clash {
            let class = change.class.rsplit('.').next().unwrap_or_default();
            let method = change.method.split('(').next().unwrap_or_default();
            let what = format!("{name} and {} both replace the same part of Minecraft ({class}, {method}).", other.name);
            // Whole methods are replaced quietly, and authors often know about each other. Two redirects of one call can stop the start.
            let level = if change.kind == Kind::Redirect { Level::Warning } else { Level::Note };
            say(level, what, "Only one of the two gets its way. Remove one if something goes wrong.".to_owned(), None);
        }
        let drawing = m.changes.iter().filter(|c| c.is_drawing()).count();
        if place.native && m.side != Side::Server && drawing > 0 && m.backend() != Backend::NotNeeded {
            let all = m.changes.len();
            let what = format!("{drawing} of the {all} changes that {name} makes are to how Minecraft draws the world.");
            say(Level::Note, what, "These do nothing here: Frost Native draws the world itself.".to_owned(), None);
        }
        if place.native && m.backend() == Backend::NotNeeded {
            let what = format!("{name} changes how Minecraft draws the world. Frost Native draws it itself.");
            say(Level::Note, what, "It stays off here. You do not need it.".to_owned(), None);
        }
    }
    findings.sort_by_key(|f| f.level as u8);
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_mod(id: &str, version: &str, needs: &[(&str, Bond, &str)]) -> ModFile {
        let need = |(id, bond, range): &(&str, Bond, &str)| Need {
            id: (*id).to_owned(),
            bond: *bond,
            ranges: vec![(*range).to_owned()],
            maven: false,
        };
        ModFile {
            file: format!("{id}-{version}.jar"),
            id: id.to_owned(),
            name: id.to_uppercase(),
            version: version.to_owned(),
            about: String::new(),
            loaders: vec![Loader::Fabric],
            side: Side::Both,
            client_start: false,
            mixins: Vec::new(),
            changes: Vec::new(),
            needs: needs.iter().map(need).collect(),
            brings: Vec::new(),
            things: Vec::new(),
        }
    }

    fn place(loader: Loader) -> Place {
        Place { minecraft: "26.4.1".to_owned(), loader, loader_version: Some("0.20.1".to_owned()), native: true }
    }

    fn short(mods: &[ModFile], loader: Loader) -> Vec<(Level, String)> {
        resolve(mods, &place(loader)).into_iter().map(|f| (f.level, f.what)).collect()
    }

    #[test]
    fn a_set_that_fits_has_no_findings() {
        let mut api = a_mod("fabric-api", "0.170.1+26.4.1", &[("minecraft", Bond::Required, ">=26.4-")]);
        api.brings = vec![("fabric".to_owned(), "0.170.1".to_owned()), ("fabric-events".to_owned(), "2.1".to_owned())];
        let needs = [
            ("fabric", Bond::Required, "*"),
            ("fabric-events", Bond::Required, ">=2"),
            ("java", Bond::Required, ">=25"),
            ("mixinextras", Bond::Required, ">=0.5"),
            ("fabricloader", Bond::Required, ">=0.19"),
            ("optifine", Bond::Breaks, "*"),
        ];
        assert_eq!(short(&[api, a_mod("map", "1.0", &needs)], Loader::Fabric), []);
    }

    #[test]
    fn says_what_is_missing_wrong_or_twice() {
        let old = a_mod("old", "1.0", &[("minecraft", Bond::Required, "1.21.x"), ("lib", Bond::Required, ">=2")]);
        let enemy = a_mod("enemy", "1.0", &[("old", Bond::Breaks, "*"), ("lib", Bond::Discouraged, "*")]);
        let found = resolve(&[old.clone(), enemy, a_mod("lib", "1.5", &[])], &place(Loader::Fabric));
        let whats: Vec<_> = found.iter().map(|f| (f.level, f.what.as_str())).collect();
        assert_eq!(
            whats,
            [
                (Level::Stop, "OLD 1.0 needs Minecraft 1.21.x, but 26.4.1 is there."),
                (Level::Stop, "OLD 1.0 needs LIB >=2, but 1.5 is there."),
                (Level::Stop, "ENEMY does not work together with OLD 1.0."),
                (Level::Warning, "The author of ENEMY advises against LIB 1.5."),
            ]
        );
        let alone = resolve(&[a_mod("map", "1", &[("lib", Bond::Required, "*")])], &place(Loader::Fabric));
        assert_eq!(alone[0].missing.as_deref(), Some("lib"));
        let twice = short(&[a_mod("map", "1", &[]), a_mod("map", "2", &[])], Loader::Fabric);
        assert_eq!(twice.len(), 2, "{twice:?}");
    }

    #[test]
    fn loaders_things_and_renderers() {
        let mut forge = a_mod("engines", "1", &[]);
        forge.loaders = vec![Loader::NeoForge];
        assert_eq!(short(&[forge], Loader::Fabric)[0].1, "ENGINES is made for NeoForge, which Frost Native does not run.");
        assert_eq!(short(&[a_mod("any", "1", &[])], Loader::Quilt), []);
        let (mut one, mut two) = (a_mod("one", "1", &[]), a_mod("two", "1", &[]));
        one.things = vec!["ores:tin".to_owned()];
        two.things.clone_from(&one.things);
        assert_eq!(short(&[one, two], Loader::Fabric), [(Level::Warning, "TWO and ONE both bring ores:tin.".to_owned())]);
        let (mut one, mut two) = (a_mod("one", "1", &[]), a_mod("two", "1", &[]));
        let change = |class: &str| Change {
            kind: Kind::Overwrite,
            class: class.to_owned(),
            method: "tick()V".to_owned(),
            at: String::new(),
        };
        one.changes = vec![change("net.minecraft.world.entity.Entity")];
        two.changes = vec![one.changes[0].clone(), change("net.minecraft.client.renderer.LevelRenderer")];
        let found = short(&[one, two], Loader::Fabric);
        assert_eq!(found[0].1, "TWO and ONE both replace the same part of Minecraft (Entity, tick).");
        assert_eq!(found[1].1, "1 of the 2 changes that TWO makes are to how Minecraft draws the world.");
        let mut sodium = a_mod("sodium", "1", &[]);
        sodium.side = Side::Client;
        assert_eq!(sodium.backend(), Backend::NotNeeded);
        assert_eq!(short(&[sodium], Loader::Fabric)[0].0, Level::Note);
    }
}
