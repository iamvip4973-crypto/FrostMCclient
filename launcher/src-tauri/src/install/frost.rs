//! What ships inside the launcher: the Frost mod, and Frost Native, which plays Minecraft
//! without Minecraft's own client.
//!
//! `npm run frost:stage` copies the jar from the Gradle build, `npm run native:stage` the
//! program from `engine/`, and `build.rs` compiles them in together with their SHA-256. A
//! launcher built without them still works, and says that it doesn't have them.

use serde::Deserialize;

use std::path::Path;

use super::hash::Hash;
use super::paths::Root;
use super::{Recipe, net};
use crate::error::{AppError, Result};

/// The only Minecraft version the Frost in-game modules are built for.
pub const MINECRAFT: &str = "1.21.11";
/// The Minecraft version that Frost Native plays if nobody asks for another one.
pub const NATIVE_MINECRAFT: &str = "26.4.1";
/// Every version that Frost Native plays, the newest first.
pub const NATIVE_VERSIONS: [&str; 7] = [
    NATIVE_MINECRAFT,
    "26.4",
    "26.3",
    "26.2",
    "26.1.2",
    "26.1.1",
    "26.1",
];
/// Where Frost Native is in an instance.
pub const NATIVE_PATH: &str = "frost-native.exe";
/// Fabric Loader versions Frost was tested with (docs/PROGRESS.md). Add one only after
/// running the in-game tests with it.
pub const VERIFIED_LOADERS: [&str; 1] = ["0.20.1"];

static JAR: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/frost-client.jar"));
static DESCRIPTION: &str = include_str!(concat!(env!("OUT_DIR"), "/frost-client.json"));
static NATIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/frost-native.exe"));
static NATIVE_DESCRIPTION: &str = include_str!(concat!(env!("OUT_DIR"), "/frost-native.json"));

#[derive(Debug, Clone, Deserialize)]
struct Description {
    version: String,
    minecraft: String,
    sha256: String,
}

/// A Frost build that is ready to be placed in an instance.
#[derive(Debug, Clone)]
pub struct Payload {
    pub version: String,
    /// Where it goes in an instance.
    pub path: String,
    pub bytes: &'static [u8],
    pub hash: Hash,
}

/// What an instance with this Minecraft version gets. None when this launcher was built
/// without it.
pub fn payload(minecraft: &str) -> Result<Option<Payload>> {
    let native = NATIVE_VERSIONS.contains(&minecraft);
    let (bytes, description, made_for) = if native {
        (NATIVE, NATIVE_DESCRIPTION, NATIVE_MINECRAFT)
    } else {
        (JAR, DESCRIPTION, MINECRAFT)
    };
    if bytes.is_empty() {
        return Ok(None);
    }
    let broken = || AppError::Install("The copy of Frost in this launcher is damaged.".to_owned());
    let description: Description = serde_json::from_str(description).map_err(|_| broken())?;
    let hash = Hash::sha256(&description.sha256)?;
    if !hash.matches(bytes) || description.minecraft != made_for {
        return Err(broken());
    }
    let version = description.version;
    let path = if native {
        NATIVE_PATH.to_owned()
    } else {
        format!("mods/frost-client-{version}.jar")
    };
    Ok(Some(Payload {
        version,
        path,
        bytes,
        hash,
    }))
}

/// Puts the Frost Native of this launcher in the place of an older one, so that a new launcher
/// is enough to get a new Frost. A file that somebody changed stays, and is reported as damaged.
/// `directory` must have passed `folders::verify`.
pub fn renew(directory: &Path, recipe: &Recipe, ours: Option<Payload>) -> Result<Option<Recipe>> {
    let (Some(native), Some(ours)) = (recipe.native(), ours) else {
        return Ok(None);
    };
    if native.hash == ours.hash {
        return Ok(None);
    }
    let program = Root::open(directory)?.join(&native.path)?;
    // It can already be there, if the launcher was closed before it noted that.
    if !ours.hash.matches_file(&program).unwrap_or(false) {
        if !native.hash.matches_file(&program).unwrap_or(false) {
            return Ok(None);
        }
        net::write(&program, ours.bytes)?;
    }
    let mut recipe = recipe.clone();
    recipe.frost_version = Some(ours.version);
    for placed in recipe.mods.iter_mut().filter(|m| m.path == ours.path) {
        placed.hash = ours.hash.clone();
    }
    Ok(Some(recipe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_mod_is_intact_if_there_is_one() {
        assert!(payload(NATIVE_MINECRAFT).is_ok());
        if let Some(payload) = payload(MINECRAFT).unwrap() {
            assert!(payload.hash.matches(payload.bytes));
            assert!(super::super::paths::relative(&payload.path).is_ok());
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(payload.bytes)).unwrap();
            assert!(zip.by_name("fabric.mod.json").is_ok());
            // The mod unpacks its native core itself, so it only has to be inside.
            assert!(
                zip.by_name("natives/windows-x86_64/frost_native.dll")
                    .is_ok()
            );
        }
    }
}
