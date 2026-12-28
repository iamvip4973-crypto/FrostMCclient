//! Frost Discover: the marketplaces, and what is installed from them.
//!
//! The network is behind [`Web`], because the launcher and the client reach it in different ways. Everything else is
//! the same for both: [`modrinth`] asks and reads, [`Store`] changes a folder and can take the change back.

mod modpack;
pub mod modrinth;
pub mod names;
mod store;

use std::path::Path;

pub use modpack::{Pack, read_pack};
use serde::{Deserialize, Serialize};
pub use store::{Installed, Store, UP_TO_DATE, Update, recover};

/// Where projects come from. A further one needs a variant here and a module like [`modrinth`].
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Modrinth,
    CurseForge,
}

impl Source {
    /// Why nothing can be asked there.
    pub fn blocked(self) -> Option<&'static str> {
        match self {
            Self::Modrinth => None,
            // Their terms forbid to pass the key on, so it cannot be part of a program that others get (ADR-0045).
            Self::CurseForge => Some("CurseForge gives its lists only to programs with a key of their own. Frost has none yet."),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Mod,
    Modpack,
    Shader,
    ResourcePack,
}

impl Kind {
    /// The folder and the ending of its files. A modpack becomes an instance of its own.
    pub fn place(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Mod => Some(("mods", "jar")),
            Self::Shader => Some(("shaderpacks", "zip")),
            Self::ResourcePack => Some(("resourcepacks", "zip")),
            Self::Modpack => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    Relevance,
    Downloads,
    Updated,
    Newest,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Query {
    #[serde(default)]
    pub source: Source,
    pub kind: Kind,
    pub text: String,
    pub category: Option<String>,
    pub minecraft_version: Option<String>,
    /// Only for mods and modpacks.
    pub loader: Option<String>,
    pub sort: Sort,
    #[serde(default)]
    pub page: u32,
}

/// One line of a search.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Project {
    pub source: Source,
    pub id: String,
    pub title: String,
    pub author: String,
    pub summary: String,
    pub categories: Vec<String>,
    pub downloads: u64,
    /// As the marketplace writes it: `2026-12-18T01:22:54Z`.
    pub updated: String,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Page {
    pub projects: Vec<Project>,
    pub total: u64,
    pub page: u32,
    pub per_page: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shot {
    pub url: String,
    pub title: String,
}

/// The page of a project.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Details {
    pub id: String,
    pub title: String,
    pub summary: String,
    /// Markdown, written by strangers.
    pub body: String,
    pub license: String,
    pub gallery: Vec<Shot>,
    pub minecraft_versions: Vec<String>,
    pub loaders: Vec<String>,
    /// The page in the browser.
    pub address: String,
}

/// A file somewhere else.
#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub url: String,
    pub name: String,
    pub sha512: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Release {
    pub id: String,
    pub project: String,
    pub name: String,
    pub number: String,
    /// `release`, `beta` or `alpha`.
    pub channel: String,
    pub published: String,
    pub minecraft_versions: Vec<String>,
    pub loaders: Vec<String>,
    #[serde(skip)]
    pub file: Remote,
    /// Projects, or releases of them, that have to be there too.
    #[serde(skip)]
    pub needs: Vec<Wanted>,
    /// Projects that must not be there.
    #[serde(skip)]
    pub refuses: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wanted {
    Project(String),
    Release(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// The player stopped it.
    Stopped,
    Network(String),
    /// What was asked for makes no sense or is not allowed.
    Refused(String),
    Disk(String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Stopped => f.write_str("Stopped."),
            Self::Network(text) | Self::Refused(text) | Self::Disk(text) => f.write_str(text),
        }
    }
}

pub type Result<T> = std::result::Result<T, Problem>;

/// How the program reaches the marketplaces.
pub trait Web {
    /// The answer to a question, which is sent as JSON if there is a body.
    fn ask(&self, url: &str, body: Option<&str>) -> Result<Vec<u8>>;

    /// Downloads files into a folder that is there. A file with its right name must be complete and match its hash.
    fn fetch(&self, files: &[Remote], folder: &Path) -> Result<()>;
}

/// The SHA-512 of a file, in small letters.
pub fn sha512(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha512};
    let mut hasher = Sha512::new();
    let mut file = std::fs::File::open(path)?;
    let mut buffer = vec![0; 128 * 1024];
    loop {
        match std::io::Read::read(&mut file, &mut buffer)? {
            0 => return Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()),
            count => hasher.update(&buffer[..count]),
        }
    }
}
