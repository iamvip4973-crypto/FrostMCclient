//! Which Minecraft versions and loaders can be chosen.
//!
//! Minecraft versions and Fabric support come from the official lists, which are kept on
//! disk for when there is no network. The bundled list (`npm run catalog`) is only used
//! until the official ones were loaded once, and for the loaders Frost can't install yet.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, Result};
use crate::install::net::Http;
use crate::install::{fabric, frost, manifest};

/// The only Minecraft version the Frost in-game modules are built for.
pub const FROST_MINECRAFT_VERSION: &str = frost::MINECRAFT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    Vanilla,
    Fabric,
    Forge,
    NeoForge,
    Quilt,
}

impl Loader {
    pub const ALL: [Self; 5] = [
        Self::Vanilla,
        Self::Fabric,
        Self::Forge,
        Self::NeoForge,
        Self::Quilt,
    ];

    /// The value stored in the database and sent to the frontend.
    pub fn id(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Fabric => "fabric",
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
            Self::Quilt => "quilt",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla",
            Self::Fabric => "Fabric",
            Self::Forge => "Forge",
            Self::NeoForge => "NeoForge",
            Self::Quilt => "Quilt",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|loader| loader.id() == id)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Release,
    Snapshot,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The list that came with the launcher.
    #[default]
    Bundled,
    /// An official list from an earlier start, because the server can't be reached.
    Saved,
    /// The official list as it is now.
    Live,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinecraftVersion {
    pub id: String,
    pub released: String,
    #[serde(default)]
    pub kind: Kind,
    /// Loaders, besides vanilla, that have published a build for this version.
    pub loaders: Vec<Loader>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    /// The date of the bundled list.
    pub generated: String,
    #[serde(default)]
    pub source: Source,
    pub versions: Vec<MinecraftVersion>,
    #[serde(default = "frost_version")]
    pub frost_version: String,
    /// The Minecraft versions that Frost Native plays. What a stored list says about it may be from an older launcher.
    #[serde(skip_deserializing, default = "native_versions")]
    pub native_versions: Vec<String>,
    /// Fabric Loader versions Frost was tested with.
    #[serde(default = "frost_loaders")]
    pub frost_loaders: Vec<String>,
}

fn frost_version() -> String {
    FROST_MINECRAFT_VERSION.to_owned()
}

fn native_versions() -> Vec<String> {
    frost::NATIVE_VERSIONS.map(str::to_owned).to_vec()
}

fn frost_loaders() -> Vec<String> {
    frost::VERIFIED_LOADERS.map(str::to_owned).to_vec()
}

fn bundled() -> Catalog {
    serde_json::from_str(include_str!("../catalog/minecraft.json"))
        .expect("the bundled catalog is checked by a test")
}

fn current() -> &'static RwLock<Arc<Catalog>> {
    static CATALOG: OnceLock<RwLock<Arc<Catalog>>> = OnceLock::new();
    CATALOG.get_or_init(|| RwLock::new(Arc::new(bundled())))
}

pub fn catalog() -> Arc<Catalog> {
    let catalog = current().read().unwrap_or_else(PoisonError::into_inner);
    catalog.clone()
}

/// Asks Mojang and Fabric for the current lists and uses them from now on. Without network
/// this falls back to the lists of an earlier start, or changes nothing.
pub async fn refresh(http: &Http, cache: &Path) -> Arc<Catalog> {
    match load(http, cache).await {
        Ok(new) => {
            let new = Arc::new(new);
            *current().write().unwrap_or_else(PoisonError::into_inner) = new.clone();
            new
        }
        Err(error) => {
            log::warn!("the version list was not updated: {error}");
            catalog()
        }
    }
}

async fn load(http: &Http, cache: &Path) -> Result<Catalog> {
    let mut catalog = bundled();
    let (list, fresh) = manifest(http, cache).await?;
    let fabric = fabric::games(http, cache).await;
    let mut known: HashMap<String, Vec<Loader>> = catalog
        .versions
        .into_iter()
        .map(|version| (version.id, version.loaders))
        .collect();
    let (fabric, fabric_fresh) = match fabric {
        Ok((games, fresh)) => (Some(games.into_iter().collect::<HashSet<_>>()), fresh),
        Err(_) => (None, false),
    };
    catalog.versions = list
        .versions
        .into_iter()
        .filter_map(|version| {
            let kind = match version.kind.as_str() {
                "release" => Kind::Release,
                "snapshot" => Kind::Snapshot,
                // Alpha and beta versions from before 2011.
                _ => return None,
            };
            let mut loaders = known.remove(&version.id).unwrap_or_default();
            if let Some(games) = &fabric {
                loaders.retain(|loader| *loader != Loader::Fabric);
                if games.contains(&version.id) {
                    loaders.insert(0, Loader::Fabric);
                }
            }
            Some(MinecraftVersion {
                released: version.release_time.chars().take(10).collect(),
                id: version.id,
                kind,
                loaders,
            })
        })
        .collect();
    catalog.source = if fresh && fabric_fresh {
        Source::Live
    } else {
        Source::Saved
    };
    Ok(catalog)
}

/// A loader version the user typed or chose: "0.20.1", "0.17.0-beta.1".
pub fn check_loader_version(version: &str, loader: Loader, frost: bool) -> Result<()> {
    let reject = |message: String| Err(AppError::invalid("loader_version", message));
    let plain = (1..=40).contains(&version.len())
        && version.starts_with(|first: char| first.is_ascii_digit())
        && !version.contains("..")
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(&byte));
    if loader != Loader::Fabric || !plain {
        return reject("Choose a Fabric Loader version from the list.".to_owned());
    }
    if frost && !frost::VERIFIED_LOADERS.contains(&version) {
        return reject(format!(
            "Frost modules were tested with Fabric Loader {} only.",
            frost::VERIFIED_LOADERS.join(" and ")
        ));
    }
    Ok(())
}

/// Checks that the version exists and the loader has a build for it.
pub fn check(version: &str, loader: Loader) -> Result<()> {
    let catalog = catalog();
    let Some(entry) = catalog.versions.iter().find(|entry| entry.id == version) else {
        return Err(AppError::invalid(
            "minecraft_version",
            "Choose a Minecraft version from the list.",
        ));
    };
    if loader != Loader::Vanilla && !entry.loaders.contains(&loader) {
        return Err(AppError::invalid(
            "loader",
            format!("{} has no build for Minecraft {version}.", loader.label()),
        ));
    }
    Ok(())
}

/// Frost's in-game modules are a Fabric mod for exactly one Minecraft version. Frost Native
/// plays others, with or without Fabric mods.
pub fn frost_compatible(version: &str, loader: Loader) -> bool {
    match loader {
        Loader::Fabric => version == frost::MINECRAFT || frost::NATIVE_VERSIONS.contains(&version),
        Loader::Vanilla => frost::NATIVE_VERSIONS.contains(&version),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_catalog_is_valid_and_contains_the_frost_version() {
        assert!(catalog().versions.len() > 50);
        assert!(check(FROST_MINECRAFT_VERSION, Loader::Fabric).is_ok());
    }

    #[tokio::test]
    async fn the_official_lists_replace_the_bundled_one_and_are_kept() {
        use crate::install::test_server::{Reply, Server};
        let server = Server::start();
        let cache = tempfile::tempdir().unwrap();
        let http = Http::for_test(server.endpoints());
        let entry = |id: &str, kind: &str| {
            format!(
                r#"{{"id":"{id}","type":"{kind}","url":"https://x","sha1":"x","releaseTime":"2030-01-02T03:04:05+00:00"}}"#
            )
        };
        let list = [
            entry("30.1-snapshot-1", "snapshot"),
            entry("30.0", "release"),
            entry("1.8.9", "release"),
            entry("b1.7.3", "old_beta"),
        ];
        let list = format!(r#"{{"versions":[{}]}}"#, list.join(","));
        server.set("/versions.json", Reply::ok(list));
        server.set(
            "/v2/versions/game",
            Reply::ok(r#"[{"version":"30.0","stable":true}]"#),
        );
        let live = load(&http, cache.path()).await.unwrap();
        assert_eq!(live.source, Source::Live);
        let ids: Vec<_> = live
            .versions
            .iter()
            .map(|v| (v.id.as_str(), v.kind))
            .collect();
        assert_eq!(
            ids,
            [
                ("30.1-snapshot-1", Kind::Snapshot),
                ("30.0", Kind::Release),
                ("1.8.9", Kind::Release)
            ]
        );
        assert_eq!(live.versions[1].loaders, [Loader::Fabric]);
        assert_eq!(live.versions[1].released, "2030-01-02");
        assert!(live.versions[2].loaders.contains(&Loader::Forge), "kept");

        drop(server);
        let saved = load(&http, cache.path()).await.unwrap();
        assert_eq!((saved.source, saved.versions.len()), (Source::Saved, 3));
        let empty = tempfile::tempdir().unwrap();
        assert!(load(&http, empty.path()).await.is_err());
    }

    #[test]
    fn loader_versions_are_checked() {
        let ok = |text, frost| check_loader_version(text, Loader::Fabric, frost).is_ok();
        assert!(ok("0.20.1", true) && ok("0.17.0-beta.1", false));
        assert!(!ok("0.19.0", true), "not tested with Frost");
        for bad in ["", "../x", "0..1", "latest", "1/2", "0.1 "] {
            assert!(!ok(bad, false), "{bad}");
        }
        assert!(check_loader_version("0.20.1", Loader::Vanilla, false).is_err());
    }

    #[test]
    fn loader_ids_match_their_json_form() {
        for loader in Loader::ALL {
            assert_eq!(serde_json::to_value(loader).unwrap(), loader.id());
            assert_eq!(Loader::from_id(loader.id()), Some(loader));
        }
    }

    #[test]
    fn rejects_unknown_versions_and_missing_loader_builds() {
        assert!(check("1.99", Loader::Vanilla).is_err());
        assert!(check("1.8.9", Loader::Vanilla).is_ok());
        assert!(check("1.8.9", Loader::Forge).is_ok());
        assert!(check("1.8.9", Loader::Fabric).is_err());
    }

    #[test]
    fn frost_modules_need_fabric_on_the_target_version() {
        assert!(frost_compatible("1.21.11", Loader::Fabric));
        assert!(!frost_compatible("1.21.11", Loader::Quilt));
        assert!(!frost_compatible("1.21.10", Loader::Fabric));
        assert!(!frost_compatible("1.21.11", Loader::Vanilla));
        assert!(frost_compatible(frost::NATIVE_MINECRAFT, Loader::Vanilla));
        assert!(!frost_compatible(frost::NATIVE_MINECRAFT, Loader::Forge));
        assert!(frost_compatible("26.1.2", Loader::Vanilla));
        assert!(!frost_compatible("26.2-pre-4", Loader::Vanilla));
    }
}
