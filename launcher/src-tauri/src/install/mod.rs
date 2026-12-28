//! Installing Minecraft, Fabric, Java and Frost into an instance, and checking the result.
//!
//! Big files that never change (the game, libraries, assets, Java) are stored once in a
//! `library` folder next to `instances` and shared. Everything that belongs to one setup
//! (mods, worlds, unpacked native libraries) stays in the instance.
//!
//! An installation is described by a [`Recipe`]: exact versions and hashes. With it and the
//! version files on disk, the full list of files can be rebuilt at any time, so checking
//! needs no network and repairing downloads only what is wrong.

pub mod engine;
pub mod fabric;
pub mod frost;
pub mod hash;
pub mod job;
pub mod mojang;
mod natives;
pub mod net;
pub mod paths;
#[cfg(test)]
pub mod test_server;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::catalog::Loader;
use crate::db::now_millis;
use crate::error::{AppError, IoContext, Result};
use crate::java;
use engine::{Fetch, Phase, Progress, Scan};
use hash::Hash;
use mojang::{NativeArchive, Platform, Version};
use net::Http;
use paths::Root;

/// The folder next to `instances` with everything that is shared.
const LIBRARY: &str = "library";
pub const NATIVES: &str = "natives";
/// Left free on the drive, for the instance itself and for Windows.
const SPARE: u64 = 200 * 1024 * 1024;

/// What an instance should contain.
#[derive(Debug, Clone)]
pub struct Wish {
    pub minecraft: String,
    pub loader: Loader,
    /// None: the best one for this Minecraft version.
    pub loader_version: Option<String>,
    pub frost: bool,
    pub java_path: Option<String>,
    pub default_java: Option<String>,
}

/// A file Frost placed in an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// Inside the instance.
    pub path: String,
    pub hash: Hash,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Java {
    /// Already on this PC.
    Found { path: String, version: String },
    /// Downloaded by Frost into the library.
    Provided {
        folder: String,
        version: String,
        manifest_url: String,
        manifest_hash: Hash,
    },
}

/// Everything needed to rebuild the list of files of one installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipe {
    pub minecraft: String,
    pub version_url: String,
    pub version_hash: Hash,
    pub loader: Loader,
    pub loader_version: Option<String>,
    /// Maven names and files that the loader adds.
    pub loader_files: Vec<(String, Fetch)>,
    /// None for vanilla, and for instances from before the launcher could start games.
    #[serde(default)]
    pub entrypoint: Option<fabric::Entrypoint>,
    pub java_major: u32,
    /// None: no suitable Java was found and Frost may not download this one.
    pub java: Option<Java>,
    pub frost_version: Option<String>,
    /// The mods Frost placed, not the user's own.
    pub mods: Vec<Placed>,
    pub natives: Vec<Placed>,
    pub installed_at: i64,
}

impl Recipe {
    /// Frost Native, if it plays this instance.
    pub fn native(&self) -> Option<&Placed> {
        self.mods
            .iter()
            .find(|placed| placed.path == frost::NATIVE_PATH)
    }

    /// The libraries of this Minecraft version without those the loader brings itself.
    pub fn libraries(
        &self,
        version: &Version,
        platform: Platform,
    ) -> Result<(Vec<Fetch>, Vec<NativeArchive>)> {
        let replaced: HashSet<String> = self
            .loader_files
            .iter()
            .map(|(name, _)| mojang::library_key(name))
            .collect();
        mojang::libraries(version, platform, &replaced)
    }
}

/// What a check found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Problems {
    pub missing: usize,
    pub damaged: usize,
    /// The Java this installation uses is gone or no longer fits.
    pub java: bool,
}

impl Problems {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn describe(&self) -> String {
        let count = |number: usize, what: &str| match number {
            0 => None,
            1 => Some(format!("1 file is {what}")),
            _ => Some(format!("{number} files are {what}")),
        };
        let java = self
            .java
            .then(|| "the Java for this instance is gone".to_owned());
        let parts: Vec<_> = [
            count(self.missing, "missing"),
            count(self.damaged, "damaged"),
            java,
        ]
        .into_iter()
        .flatten()
        .collect();
        let text = parts.join(", ");
        let mut letters = text.chars();
        letters.next().map_or(String::new(), |first| {
            format!("{}{}.", first.to_uppercase(), letters.as_str())
        })
    }
}

/// The shared library that belongs to an instance folder. It is derived from that folder,
/// so an instance keeps working when the folder for new instances changes.
pub fn library_of(instance: &Path) -> Result<PathBuf> {
    instance
        .parent()
        .and_then(Path::parent)
        .map(|data| data.join(LIBRARY))
        .ok_or_else(|| AppError::Unsafe("The instance folder has no parent folder.".to_owned()))
}

/// Where Frost keeps the Java runtimes it downloads.
pub fn runtimes_in(data_dir: &Path) -> PathBuf {
    data_dir.join(LIBRARY).join("runtimes")
}

/// The files of an installation, rebuilt from its recipe.
struct Plan {
    files: Vec<Fetch>,
    archives: Vec<NativeArchive>,
}

/// One installation in progress.
pub struct Installer<'a> {
    http: &'a Http,
    /// Lists that change over time.
    cache: &'a Path,
    library: Arc<Root>,
    instance: Root,
    platform: Platform,
    progress: &'a Arc<Progress>,
    stop: &'a CancellationToken,
}

impl<'a> Installer<'a> {
    /// `instance` must have passed `folders::verify`.
    pub fn open(
        http: &'a Http,
        cache: &'a Path,
        instance: &Path,
        progress: &'a Arc<Progress>,
        stop: &'a CancellationToken,
    ) -> Result<Self> {
        Ok(Self {
            http,
            cache,
            library: Arc::new(Root::open(&library_of(instance)?)?),
            instance: Root::open(instance)?,
            platform: Platform::current(),
            progress,
            stop,
        })
    }

    /// Installs or repairs. `previous` is what Frost installed here before: its mods are
    /// replaced, and with `keep` its exact versions are used again.
    pub async fn install(
        &self,
        wish: &Wish,
        previous: Option<&Recipe>,
        keep: bool,
    ) -> Result<Recipe> {
        self.progress.begin(Phase::Preparing, 0, 0);
        let prepared = async {
            let mut recipe = match previous {
                Some(previous) if keep => previous.clone(),
                _ => self.resolve(wish).await?,
            };
            let version = self.version(&recipe).await?;
            self.choose_java(&mut recipe, &version, wish).await?;
            let api = self.choose_mods(&mut recipe, wish)?;
            let plan = self.plan(&recipe, &version).await?;
            Ok::<_, AppError>((recipe, api, plan))
        };
        let (mut recipe, api, mut plan) = tokio::select! {
            biased;
            () = self.stop.cancelled() => return Err(AppError::Cancelled),
            prepared = prepared => prepared?,
        };
        plan.files.extend(api.iter().map(|(_, file)| file.clone()));

        let Scan {
            mut missing,
            damaged,
        } = engine::scan(&self.library, &plan.files, self.progress, self.stop)?;
        log::info!(
            "{} files, {} missing, {} damaged",
            plan.files.len(),
            missing.len(),
            damaged.len()
        );
        missing.extend(damaged);
        self.check_space(&missing)?;
        engine::download(self.http, &self.library, missing, self.progress, self.stop).await?;

        self.progress.begin(Phase::Finishing, 0, 0);
        if let Some(Java::Provided { folder, .. }) = &recipe.java {
            net::write(
                &self
                    .library
                    .prepare(&format!("{folder}/{}", java::COMPLETE))?,
                recipe.minecraft.as_bytes(),
            )?;
        }
        recipe.natives.clear();
        for archive in &plan.archives {
            let file = self.library.join(&archive.path)?;
            let written = natives::extract(&file, &archive.exclude, &self.instance, NATIVES)?;
            let placed = written
                .into_iter()
                .map(|(path, hash)| Placed { path, hash });
            recipe.natives.extend(placed);
        }
        self.place_mods(&recipe, &api)?;
        if let Some(previous) = previous {
            self.remove_old(previous, &recipe);
        }
        recipe.installed_at = now_millis();
        Ok(recipe)
    }

    /// Compares an installation with its recipe. Changes nothing except version files,
    /// which are needed for the comparison itself.
    pub async fn check(&self, recipe: &Recipe) -> Result<Problems> {
        self.progress.begin(Phase::Preparing, 0, 0);
        let plan = async {
            let version = self.version(recipe).await?;
            self.plan(recipe, &version).await
        };
        let plan = tokio::select! {
            biased;
            () = self.stop.cancelled() => return Err(AppError::Cancelled),
            plan = plan => plan,
        };
        let plan = match plan {
            Ok(plan) => plan,
            // A version file is gone and can't be loaded again right now.
            Err(AppError::Network(_)) => {
                return Ok(Problems {
                    missing: 1,
                    ..Problems::default()
                });
            }
            Err(error) => return Err(error),
        };
        let shared = engine::scan(&self.library, &plan.files, self.progress, self.stop)?;
        let placed: Vec<Fetch> = recipe
            .mods
            .iter()
            .chain(&recipe.natives)
            .map(|placed| Fetch {
                url: String::new(),
                path: placed.path.clone(),
                hash: placed.hash.clone(),
                size: None,
            })
            .collect();
        let own = engine::scan(&self.instance, &placed, self.progress, self.stop)?;
        let java = match &recipe.java {
            Some(Java::Found { path, .. }) => !java::inspect(Path::new(path))
                .is_ok_and(|java| java.fit(recipe.java_major).is_ok()),
            _ => false,
        };
        Ok(Problems {
            missing: shared.missing.len() + own.missing.len(),
            damaged: shared.damaged.len() + own.damaged.len(),
            java,
        })
    }

    /// Turns "Fabric on 1.21.11" into exact versions and hashes.
    async fn resolve(&self, wish: &Wish) -> Result<Recipe> {
        let entry = manifest(self.http, self.cache)
            .await?
            .0
            .versions
            .into_iter()
            .find(|version| version.id == wish.minecraft)
            .ok_or_else(|| {
                AppError::Install(format!(
                    "Mojang doesn't offer Minecraft {} for download.",
                    wish.minecraft
                ))
            })?;
        let (loader_version, entrypoint, loader_files) = match wish.loader {
            Loader::Vanilla => (None, None, Vec::new()),
            Loader::Fabric => {
                let available = fabric::loaders(self.http, self.cache, &wish.minecraft).await?;
                let verified = wish.frost.then_some(&frost::VERIFIED_LOADERS[..]);
                let wanted = wish.loader_version.as_deref();
                let loader = fabric::choose(&available, wanted, verified, &wish.minecraft)?;
                let (entrypoint, files) =
                    fabric::profile(self.http, &wish.minecraft, &loader).await?;
                (Some(loader), Some(entrypoint), files)
            }
            other => {
                return Err(AppError::Unavailable(format!(
                    "Frost can't install {} yet. Choose Fabric or vanilla.",
                    other.label()
                )));
            }
        };
        Ok(Recipe {
            minecraft: entry.id,
            version_url: entry.url,
            version_hash: Hash::sha1(&entry.sha1)?,
            loader: wish.loader,
            loader_version,
            loader_files,
            entrypoint,
            java_major: 0,
            java: None,
            frost_version: None,
            mods: Vec::new(),
            natives: Vec::new(),
            installed_at: 0,
        })
    }

    async fn version(&self, recipe: &Recipe) -> Result<Version> {
        let id = &recipe.minecraft;
        let file = self.library.prepare(&format!("versions/{id}/{id}.json"))?;
        let bytes = self
            .http
            .verified(&recipe.version_url, &recipe.version_hash, &file)
            .await?;
        mojang::parse(&bytes, "version file")
    }

    /// Takes the instance's own Java, then the default one, then any on this PC that is
    /// exactly right, and otherwise the one Mojang offers for this Minecraft version.
    async fn choose_java(&self, recipe: &mut Recipe, version: &Version, wish: &Wish) -> Result<()> {
        let (component, major) = match &version.java_version {
            Some(java) => (java.component.as_str(), java.major_version),
            None => ("jre-legacy", 8),
        };
        recipe.java_major = major;
        let found = |java: java::JavaRuntime| {
            Some(Java::Found {
                version: java.version.unwrap_or_default(),
                path: java.path,
            })
        };
        if let Some(path) = &wish.java_path {
            let chosen = java::inspect(Path::new(path)).and_then(|java| {
                java.fit(major)?;
                Ok(java)
            });
            recipe.java = found(chosen.map_err(|message| {
                AppError::Install(format!(
                    "{message} Choose another Java for this instance, or use the default."
                ))
            })?);
            return Ok(());
        }
        // A repair keeps the runtime it has. Its files are checked like all others.
        if matches!(recipe.java, Some(Java::Provided { .. })) {
            return Ok(());
        }
        let exact = |java: &java::JavaRuntime| java.fit(major) == Ok(java::Fit::Exact);
        let default = wish
            .default_java
            .as_ref()
            .and_then(|path| java::inspect(Path::new(path)).ok())
            .filter(exact);
        let runtimes = self.library.path().join("runtimes");
        let on_this_pc = default.or_else(|| {
            let mut all = java::discover(&runtimes).into_iter();
            // Frost's own are listed in the recipe as such, so their files get checked.
            all.find(|java| exact(java) && !java.managed)
        });
        if let Some(java) = on_this_pc {
            recipe.java = found(java);
            return Ok(());
        }
        let read = |bytes: &[u8]| mojang::runtime(bytes, component, self.platform).ok();
        let list = self.cache.join("java-runtimes.json");
        let url = &self.http.endpoints.runtimes;
        let (runtime, _) = self.http.cached(url, &list, read).await?;
        recipe.java = runtime.map(|runtime| Java::Provided {
            folder: runtime.folder,
            version: runtime.version,
            manifest_url: runtime.manifest_url,
            manifest_hash: runtime.manifest_hash,
        });
        if recipe.java.is_none() {
            log::warn!("no Java {major} on this PC and none that Frost may download");
        }
        Ok(())
    }

    /// Frost and the mods it needs. Returns the ones that have to be downloaded.
    fn choose_mods(&self, recipe: &mut Recipe, wish: &Wish) -> Result<Vec<(Placed, Fetch)>> {
        recipe.mods.clear();
        recipe.frost_version = None;
        if !wish.frost {
            return Ok(Vec::new());
        }
        let loader = recipe.loader_version.as_deref();
        let tested = loader.is_some_and(|version| frost::VERIFIED_LOADERS.contains(&version));
        let native = frost::NATIVE_VERSIONS.contains(&recipe.minecraft.as_str());
        let verified = match recipe.loader {
            Loader::Fabric => tested && (native || recipe.minecraft == frost::MINECRAFT),
            Loader::Vanilla => native,
            _ => false,
        };
        if !verified {
            return Err(AppError::Install(format!(
                "Frost modules only work with Minecraft {} and Fabric Loader {}, and Frost Native \
                 with Minecraft {}. Turn Frost off for this instance, or change its versions.",
                frost::MINECRAFT,
                frost::VERIFIED_LOADERS.join(" or "),
                frost::NATIVE_VERSIONS.join(", ")
            )));
        }
        let payload = self.payload(&recipe.minecraft)?.ok_or_else(|| {
            AppError::Install(format!(
                "This launcher was built without {}. Turn Frost off for this instance to install \
                 it.",
                if native {
                    "Frost Native"
                } else {
                    "the Frost mod"
                }
            ))
        })?;
        recipe.frost_version = Some(payload.version);
        let frost = Placed {
            path: payload.path,
            hash: payload.hash,
        };
        if native {
            recipe.mods = vec![frost];
            return Ok(Vec::new());
        }
        let api = fabric::api(&self.http.endpoints.fabric_maven)?;
        let name = api.path.rsplit('/').next().unwrap_or_default();
        let placed = Placed {
            path: format!("mods/{name}"),
            hash: api.hash.clone(),
        };
        recipe.mods = vec![placed.clone(), frost];
        Ok(vec![(placed, api)])
    }

    #[cfg(not(test))]
    fn payload(&self, minecraft: &str) -> Result<Option<frost::Payload>> {
        frost::payload(minecraft)
    }

    /// Tests must give the same result with and without a staged mod.
    #[cfg(test)]
    fn payload(&self, minecraft: &str) -> Result<Option<frost::Payload>> {
        let native = frost::NATIVE_VERSIONS.contains(&minecraft);
        Ok(Some(frost::Payload {
            version: "0.0.0-test".to_owned(),
            path: if native {
                frost::NATIVE_PATH.to_owned()
            } else {
                "mods/frost-client-0.0.0-test.jar".to_owned()
            },
            bytes: b"frost mod",
            hash: Hash::of(b"frost mod"),
        }))
    }

    /// Lists every shared file of an installation.
    async fn plan(&self, recipe: &Recipe, version: &Version) -> Result<Plan> {
        let id = &recipe.minecraft;
        let client = &version.downloads.client;
        let mut files = vec![client.fetch(format!("versions/{id}/{id}.jar"))?];
        let (libraries, archives) = recipe.libraries(version, self.platform)?;
        files.extend(libraries);
        files.extend(recipe.loader_files.iter().map(|(_, file)| file.clone()));
        if let Some(logging) = version.logging.as_ref().and_then(|all| all.client.as_ref()) {
            let path = format!("assets/log_configs/{}", logging.file.id);
            files.push(logging.file.file.fetch(path)?);
        }
        let index = &version.asset_index;
        let file = index
            .file
            .fetch(format!("assets/indexes/{}.json", index.id))?;
        let path = self.library.prepare(&file.path)?;
        let bytes = self.http.verified(&file.url, &file.hash, &path).await?;
        files.extend(mojang::assets(&bytes, &self.http.endpoints.assets)?);
        if let Some(Java::Provided {
            folder,
            manifest_url,
            manifest_hash,
            ..
        }) = &recipe.java
        {
            let path = self.library.prepare(&format!("{folder}.json"))?;
            let bytes = self
                .http
                .verified(manifest_url, manifest_hash, &path)
                .await?;
            files.extend(mojang::runtime_files(&bytes, folder)?);
        }
        Ok(Plan {
            files: without_duplicates(files)?,
            archives,
        })
    }

    fn check_space(&self, files: &[Fetch]) -> Result<()> {
        let needed: u64 = files.iter().filter_map(|file| file.size).sum();
        match crate::hardware::free_space(self.library.path()) {
            Some(free) if needed > 0 && free < needed + SPARE => {
                let mb = |bytes: u64| bytes.div_ceil(1024 * 1024);
                Err(AppError::Install(format!(
                    "There isn't enough free space on this drive. The installation needs {} MB \
                     and {} MB are free.",
                    mb(needed + SPARE),
                    mb(free)
                )))
            }
            _ => Ok(()),
        }
    }

    /// Writes the mods that are missing or were changed. Correct ones stay untouched.
    fn place_mods(&self, recipe: &Recipe, downloaded: &[(Placed, Fetch)]) -> Result<()> {
        for placed in &recipe.mods {
            let target = self.instance.prepare(&placed.path)?;
            if placed.hash.matches_file(&target).unwrap_or(false) {
                continue;
            }
            let bytes = match downloaded.iter().find(|(other, _)| other == placed) {
                Some((_, file)) => {
                    let file = self.library.join(&file.path)?;
                    fs::read(&file).context(format!("Could not read {}", file.display()))?
                }
                None => self
                    .payload(&recipe.minecraft)?
                    .map(|payload| payload.bytes.to_vec())
                    .unwrap_or_default(),
            };
            if !placed.hash.matches(&bytes) {
                return Err(AppError::Install(format!(
                    "{} was damaged while it was installed.",
                    placed.path
                )));
            }
            net::write(&target, &bytes)?;
        }
        Ok(())
    }

    /// Removes files Frost placed earlier that are no longer part of the installation. A
    /// file the user changed is no longer Frost's, so it stays.
    fn remove_old(&self, old: &Recipe, new: &Recipe) {
        let keep: HashSet<&str> = new
            .mods
            .iter()
            .chain(&new.natives)
            .map(|placed| placed.path.as_str())
            .collect();
        for placed in old.mods.iter().chain(&old.natives) {
            if keep.contains(placed.path.as_str()) {
                continue;
            }
            if let Ok(file) = self.instance.join(&placed.path)
                && placed.hash.matches_file(&file).unwrap_or(false)
                && let Err(error) = fs::remove_file(&file)
            {
                log::warn!("could not remove {}: {error}", file.display());
            }
        }
    }
}

/// Mojang's list of versions. The flag says whether it is up to date.
pub async fn manifest(http: &Http, cache: &Path) -> Result<(mojang::Manifest, bool)> {
    let read = |bytes: &[u8]| {
        serde_json::from_slice(bytes)
            .ok()
            .filter(|list: &mojang::Manifest| !list.versions.is_empty())
    };
    let file = cache.join("minecraft-versions.json");
    http.cached(&http.endpoints.versions, &file, read).await
}

/// Two entries for one path are fine if they agree, and a broken list if they don't.
fn without_duplicates(files: Vec<Fetch>) -> Result<Vec<Fetch>> {
    let mut seen: HashMap<String, Hash> = HashMap::new();
    let mut out = Vec::with_capacity(files.len());
    for file in files {
        // Windows treats "A.jar" and "a.jar" as the same file.
        match seen.insert(file.path.to_lowercase(), file.hash.clone()) {
            None => out.push(file),
            Some(hash) if hash == file.hash => {}
            Some(_) => {
                return Err(AppError::Install(
                    "A download list names the same file twice with different contents.".to_owned(),
                ));
            }
        }
    }
    Ok(out)
}
