//! Fabric's official metadata: which loader versions exist for a Minecraft version, and
//! which files a loader version consists of.

use std::path::Path;

use reqwest::Url;
use serde::{Deserialize, Serialize};

use super::engine::Fetch;
use super::hash::Hash;
use super::mojang::parse;
use super::net::Http;
use super::paths;
use crate::error::{AppError, Result};

/// The Fabric API version Frost is built and tested with (gradle.properties, ADR-0003).
const API_VERSION: &str = "0.141.7+1.21.11";
/// From maven.fabricmc.net, 2026-12-12. Pinned, because this file is part of what makes a
/// Frost installation "verified".
const API_SHA256: &str = "63bcf20cf433fd6eade427be0303827b0b84c2bc48669a40037276c5e339c6be";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderVersion {
    pub version: String,
    pub stable: bool,
}

#[derive(Deserialize)]
struct Entry {
    loader: EntryLoader,
}

#[derive(Deserialize)]
struct EntryLoader {
    version: String,
    stable: bool,
}

#[derive(Deserialize)]
struct GameVersion {
    version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    libraries: Vec<ProfileLibrary>,
    main_class: Option<String>,
    #[serde(default)]
    arguments: ProfileArguments,
}

#[derive(Default, Deserialize)]
struct ProfileArguments {
    #[serde(default)]
    jvm: Vec<String>,
    #[serde(default)]
    game: Vec<String>,
}

/// How a mod loader starts: instead of and in addition to what the version file says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entrypoint {
    pub main_class: String,
    pub jvm: Vec<String>,
    pub game: Vec<String>,
}

impl Default for Entrypoint {
    /// What every Fabric Loader since 0.12 uses. Instances that were installed before the
    /// launcher could start games have nothing else on record.
    fn default() -> Self {
        Self {
            main_class: "net.fabricmc.loader.impl.launch.knot.KnotClient".to_owned(),
            jvm: Vec::new(),
            game: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
struct ProfileLibrary {
    name: String,
    url: String,
    sha256: Option<String>,
    size: Option<u64>,
}

/// Builds an address, escaping the spaces that some snapshot names have.
fn address(base: &str, segments: &[&str]) -> Result<String> {
    let mut url =
        Url::parse(base).map_err(|_| AppError::Install("Unknown Fabric address.".to_owned()))?;
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty().extend(segments);
    }
    Ok(url.into())
}

/// The Minecraft versions Fabric supports. The flag says whether the list is up to date.
pub async fn games(http: &Http, cache: &Path) -> Result<(Vec<String>, bool)> {
    let url = address(&http.endpoints.fabric_meta, &["v2", "versions", "game"])?;
    let read = |bytes: &[u8]| serde_json::from_slice::<Vec<GameVersion>>(bytes).ok();
    let (games, fresh) = http
        .cached(&url, &cache.join("fabric-games.json"), read)
        .await?;
    Ok((games.into_iter().map(|game| game.version).collect(), fresh))
}

/// The loader versions for one Minecraft version, newest first.
pub async fn loaders(http: &Http, cache: &Path, minecraft: &str) -> Result<Vec<LoaderVersion>> {
    let url = address(
        &http.endpoints.fabric_meta,
        &["v2", "versions", "loader", minecraft],
    )?;
    let file = paths::relative(&format!("fabric-{minecraft}.json"))?;
    let read = |bytes: &[u8]| serde_json::from_slice::<Vec<Entry>>(bytes).ok();
    let (entries, _) = http.cached(&url, &cache.join(file), read).await?;
    Ok(entries
        .into_iter()
        .map(|entry| LoaderVersion {
            version: entry.loader.version,
            stable: entry.loader.stable,
        })
        .collect())
}

/// The version to install. A chosen one must exist. Otherwise the newest stable one, and
/// with Frost only one of the `verified` ones.
pub fn choose(
    available: &[LoaderVersion],
    wanted: Option<&str>,
    verified: Option<&[&str]>,
    minecraft: &str,
) -> Result<String> {
    let usable = |loader: &&LoaderVersion| {
        verified.is_none_or(|list| list.contains(&loader.version.as_str()))
    };
    let mut usable = available.iter().filter(usable);
    let found = match wanted {
        Some(wanted) => usable.find(|loader| loader.version == wanted),
        None => {
            let usable: Vec<_> = usable.collect();
            let stable = usable.iter().find(|loader| loader.stable);
            stable.or(usable.first()).copied()
        }
    };
    found.map(|loader| loader.version.clone()).ok_or_else(|| {
        let frost = if verified.is_some() {
            " together with Frost modules"
        } else {
            ""
        };
        AppError::Install(match wanted {
            Some(wanted) => {
                format!("Fabric Loader {wanted} can't be used with Minecraft {minecraft}{frost}.")
            }
            None => format!("Fabric has no loader for Minecraft {minecraft}{frost}."),
        })
    })
}

/// "net.fabricmc:fabric-loader:0.20.1" is
/// "net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar".
fn maven_path(name: &str) -> Result<String> {
    let parts: Vec<_> = name.split(':').collect();
    let (group, artifact, version, classifier) = match parts[..] {
        [group, artifact, version] => (group, artifact, version, String::new()),
        [group, artifact, version, classifier] => {
            (group, artifact, version, format!("-{classifier}"))
        }
        _ => {
            return Err(AppError::Install(format!("Unknown library name {name}.")));
        }
    };
    let group = group.replace('.', "/");
    let path = format!("{group}/{artifact}/{version}/{artifact}-{version}{classifier}.jar");
    paths::relative(&path)?;
    Ok(path)
}

/// How a loader version starts, and its libraries: the Maven name and the file.
pub async fn profile(
    http: &Http,
    minecraft: &str,
    loader: &str,
) -> Result<(Entrypoint, Vec<(String, Fetch)>)> {
    let url = address(
        &http.endpoints.fabric_meta,
        &[
            "v2", "versions", "loader", minecraft, loader, "profile", "json",
        ],
    )?;
    let profile: Profile = parse(http.text(&url).await?.as_bytes(), "Fabric profile")?;
    let mut files = Vec::new();
    for library in profile.libraries {
        let path = maven_path(&library.name)?;
        let url = address(&library.url, &path.split('/').collect::<Vec<_>>())?;
        // The loader itself and the mappings have no hash in the profile. Fabric's Maven
        // server publishes it next to the file.
        let hash = match library.sha256 {
            Some(hash) => hash,
            None => http.text(&format!("{url}.sha256")).await?,
        };
        let file = Fetch {
            url,
            path: format!("libraries/{path}"),
            hash: Hash::sha256(&hash)?,
            size: library.size,
        };
        files.push((library.name, file));
    }
    if files.is_empty() {
        return Err(AppError::Install(
            "Fabric sent an empty list of files.".to_owned(),
        ));
    }
    let entrypoint = match profile.main_class {
        Some(main_class) => Entrypoint {
            main_class,
            jvm: profile.arguments.jvm,
            game: profile.arguments.game,
        },
        None => Entrypoint::default(),
    };
    Ok((entrypoint, files))
}

/// Fabric API, which Frost needs.
pub fn api(maven: &str) -> Result<Fetch> {
    let path = maven_path(&format!("net.fabricmc.fabric-api:fabric-api:{API_VERSION}"))?;
    Ok(Fetch {
        url: address(maven, &path.split('/').collect::<Vec<_>>())?,
        path: format!("libraries/{path}"),
        // The tests serve a stand-in, because the real file is not part of this repository.
        hash: if cfg!(test) {
            Hash::of(b"fabric api")
        } else {
            Hash::sha256(API_SHA256)?
        },
        size: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<LoaderVersion> {
        [("0.21.0", false), ("0.20.1", true), ("0.19.0", true)]
            .map(|(version, stable)| LoaderVersion {
                version: version.into(),
                stable,
            })
            .to_vec()
    }

    #[test]
    fn picks_a_compatible_loader() {
        let choose = |wanted, verified| choose(&list(), wanted, verified, "1.21.11").ok();
        assert_eq!(choose(None, None).as_deref(), Some("0.20.1"));
        assert_eq!(choose(Some("0.21.0"), None).as_deref(), Some("0.21.0"));
        assert_eq!(choose(Some("9.9"), None), None);
        // With Frost, newer is not better: only what was tested.
        let verified = Some(&["0.19.0"][..]);
        assert_eq!(choose(None, verified).as_deref(), Some("0.19.0"));
        assert_eq!(choose(Some("0.20.1"), verified), None);
        assert_eq!(choose(None, Some(&["1.0"][..])), None);
    }

    #[test]
    fn maven_names_become_safe_paths() {
        assert_eq!(
            maven_path("net.fabricmc:sponge-mixin:0.17.5+mixin.0.8.7").unwrap(),
            "net/fabricmc/sponge-mixin/0.17.5+mixin.0.8.7/sponge-mixin-0.17.5+mixin.0.8.7.jar"
        );
        for name in ["a:b", "..:b:1", "a:../../x:1", "a:b:c:d:e", "a:b:1:C:\\x"] {
            assert!(maven_path(name).is_err(), "{name}");
        }
    }

    #[test]
    fn addresses_escape_what_comes_from_lists() {
        let url = address(
            "https://meta.fabricmc.net",
            &["loader", "1.14 Pre-Release 1"],
        )
        .unwrap();
        assert_eq!(
            url,
            "https://meta.fabricmc.net/loader/1.14%20Pre-Release%201"
        );
        let url = address("https://meta.fabricmc.net", &["a?b#c"]).unwrap();
        assert_eq!(url, "https://meta.fabricmc.net/a%3Fb%23c");
    }
}
