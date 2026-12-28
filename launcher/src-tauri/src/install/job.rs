//! Connects the installer with the launcher's database: what an instance should contain,
//! and which state it is in afterwards.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use super::engine::Progress;
use super::net::Http;
use super::{Installer, Recipe, Wish};
use crate::content::{self, Change};
use crate::error::{AppError, Result};
use crate::folders;
use crate::instances::{self, InstallState, Instance};
use crate::settings::{self, Settings};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Newest versions that fit the instance.
    Install,
    /// The same versions again, downloading only what is missing or damaged.
    Repair,
    /// Look, but change nothing.
    Check,
    /// Mods, shaders and resource packs. See `content.rs`.
    Content,
}

/// Saved before the work starts, so a crash or power cut leaves the truth behind.
const INTERRUPTED: &str =
    "The launcher closed before this was finished. Try again: finished files are kept.";

/// What every job needs from the launcher.
#[derive(Clone)]
pub struct Context {
    pub connection: Arc<Mutex<Connection>>,
    pub defaults: Settings,
    pub cache: PathBuf,
}

impl Context {
    pub fn connection(&self) -> MutexGuard<'_, Connection> {
        // A panic in another command leaves SQLite itself consistent.
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs one job to its end and stores the new state of the instance. Blocks.
    /// Returns a sentence about the result.
    pub fn run(
        &self,
        http: impl Fn() -> Result<Http> + Sync,
        id: &str,
        kind: Kind,
        change: Option<&Change>,
        progress: &Arc<Progress>,
        stop: &CancellationToken,
    ) -> Result<String> {
        let (mut instance, default_java) = {
            let connection = self.connection();
            let settings = settings::load(&connection, &self.defaults)?;
            (instances::get(&connection, id)?, settings.default_java_path)
        };
        let directory = PathBuf::from(&instance.directory);
        let directory = directory.as_path();
        folders::verify(directory, id)?;
        if let Some(change) = change {
            return content::run(&http, &instance, change, progress, stop);
        }
        if kind != Kind::Check
            && let Some(game) = content::begin_pack(&http, directory, progress, stop)?
        {
            let connection = self.connection();
            instances::set_game(&connection, id, &game)?;
            instance = instances::get(&connection, id)?;
        }
        // Its own runtime, so that writing thousands of files never slows the window down.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .map_err(|error| AppError::Install(format!("Could not start the download: {error}")))?;
        let note = runtime.block_on(async {
            let http = http()?;
            let installer = Installer::open(&http, &self.cache, directory, progress, stop)?;
            match kind {
                Kind::Check => self.check(&installer, &instance).await,
                _ => {
                    self.install(&installer, &instance, kind, default_java)
                        .await
                }
            }
        })?;
        if kind == Kind::Check {
            return Ok(note);
        }
        let instance = instances::get(&self.connection(), id)?;
        match content::finish_pack(&http, &instance, progress, stop) {
            Ok(pack) => Ok(pack.unwrap_or(note)),
            Err(error) => {
                let reason = format!("The modpack isn't complete: {error}");
                let (state, recipe) = (InstallState::Failed, instance.recipe.as_ref());
                instances::set_install(&self.connection(), id, state, Some(&reason), recipe)?;
                Err(error)
            }
        }
    }

    async fn install(
        &self,
        installer: &Installer<'_>,
        instance: &Instance,
        kind: Kind,
        default_java: Option<String>,
    ) -> Result<String> {
        let previous = instance.recipe.as_ref();
        let save = |state, error: Option<&str>, recipe: Option<&Recipe>| {
            instances::set_install(&self.connection(), &instance.id, state, error, recipe)
        };
        save(InstallState::Failed, Some(INTERRUPTED), previous)?;
        let wish = Wish {
            minecraft: instance.minecraft_version.clone(),
            loader: instance.loader,
            loader_version: instance.loader_version.clone(),
            frost: instance.frost_integration,
            java_path: instance.java_path.clone(),
            default_java,
        };
        let same = previous.is_some_and(|recipe| wish.matches(recipe));
        let keep = kind == Kind::Repair && same;
        match installer.install(&wish, previous, keep).await {
            Ok(recipe) => {
                save(InstallState::Installed, None, Some(&recipe))?;
                log::info!("installed {} in {}", recipe.minecraft, instance.id);
                Ok(match recipe.java {
                    Some(_) => "Installed.".to_owned(),
                    None => format!(
                        "Minecraft is installed, but it needs Java {}, which Frost can't download. \
                         Install it and choose it for this instance.",
                        recipe.java_major
                    ),
                })
            }
            // Stopping is not a failure. What was there before may now be incomplete.
            Err(AppError::Cancelled) => {
                let (state, reason) = if same {
                    let reason = "The last installation was stopped before the end.";
                    (InstallState::RepairRequired, Some(reason))
                } else {
                    (InstallState::NotInstalled, None)
                };
                save(state, reason, previous)?;
                Err(AppError::Cancelled)
            }
            Err(error) => {
                log::error!("installing {} failed: {error}", instance.id);
                save(InstallState::Failed, Some(&error.to_string()), previous)?;
                Err(error)
            }
        }
    }

    async fn check(&self, installer: &Installer<'_>, instance: &Instance) -> Result<String> {
        let Some(recipe) = &instance.recipe else {
            return Err(AppError::Install(
                "This instance isn't installed yet, so there is nothing to check.".to_owned(),
            ));
        };
        let problems = installer.check(recipe).await?;
        let (state, reason) = if problems.is_empty() {
            (InstallState::Installed, None)
        } else {
            (InstallState::RepairRequired, Some(problems.describe()))
        };
        instances::set_install(
            &self.connection(),
            &instance.id,
            state,
            reason.as_deref(),
            Some(recipe),
        )?;
        Ok(reason.unwrap_or_else(|| "All files are complete and correct.".to_owned()))
    }
}

impl Wish {
    /// Whether an earlier installation is what the instance still asks for.
    fn matches(&self, recipe: &Recipe) -> bool {
        self.minecraft == recipe.minecraft
            && self.loader == recipe.loader
            && self.frost == recipe.frost_version.is_some()
            && (self.loader_version.is_none() || self.loader_version == recipe.loader_version)
    }
}
