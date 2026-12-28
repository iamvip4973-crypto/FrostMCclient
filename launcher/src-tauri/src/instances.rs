//! Creating, changing and removing instances: database row and folder together.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::catalog::{self, Loader};
use crate::content::PackGame;
use crate::db::now_millis;
use crate::error::{AppError, Result};
use crate::install::{Java, Recipe};
use crate::{folders, java, launch, settings};

const MAX_NAME: usize = 48;
const MAX_JVM_ARGS: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallState {
    NotInstalled,
    /// Never stored: it comes from the task that is running.
    Installing,
    Installed,
    RepairRequired,
    Failed,
}

impl InstallState {
    fn id(self) -> &'static str {
        match self {
            // A stored "installing" would still say so after a crash.
            Self::NotInstalled | Self::Installing => "not_installed",
            Self::Installed => "installed",
            Self::RepairRequired => "repair_required",
            Self::Failed => "failed",
        }
    }

    fn from_id(id: &str) -> Self {
        match id {
            "installed" => Self::Installed,
            "repair_required" => Self::RepairRequired,
            "failed" => Self::Failed,
            _ => Self::NotInstalled,
        }
    }
}

/// The part of a recipe the interface shows.
fn summary<S: serde::Serializer>(
    recipe: &Option<Recipe>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    recipe
        .as_ref()
        .map(|recipe| {
            let (java, managed) = match &recipe.java {
                Some(Java::Found { version, .. }) => (Some(version.clone()), false),
                Some(Java::Provided { version, .. }) => (Some(version.clone()), true),
                None => (None, false),
            };
            serde_json::json!({
                "minecraft": recipe.minecraft,
                "loader_version": recipe.loader_version,
                "frost_version": recipe.frost_version,
                "java_major": recipe.java_major,
                "java": java,
                "java_managed": managed,
                "installed_at": recipe.installed_at,
            })
        })
        .serialize(serializer)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub minecraft_version: String,
    pub loader: Loader,
    /// None means "the best one".
    pub loader_version: Option<String>,
    /// None means "use the default Java from the settings".
    pub java_path: Option<String>,
    pub jvm_args: String,
    pub memory_mb: u32,
    pub frost_integration: bool,
    /// The pixel-art banner, such as "aurora:412". None: the interface derives one from the id.
    pub banner: Option<String>,
    pub directory: String,
    pub created_at: i64,
    pub modified_at: i64,
    pub last_played_at: Option<i64>,
    pub install_state: InstallState,
    /// Why it failed or has to be repaired.
    pub install_error: Option<String>,
    /// What Frost installed last. Kept when the choices change, so the next installation
    /// can remove the mods of this one.
    #[serde(rename = "installed", serialize_with = "summary")]
    pub recipe: Option<Recipe>,
}

/// What the user can choose when creating or editing an instance.
#[derive(Debug, Clone, Deserialize)]
pub struct Input {
    pub name: String,
    pub minecraft_version: String,
    pub loader: Loader,
    #[serde(default)]
    pub loader_version: Option<String>,
    pub java_path: Option<String>,
    pub jvm_args: String,
    pub memory_mb: u32,
    pub frost_integration: bool,
    pub banner: Option<String>,
}

impl Input {
    /// Whether the files of the instance are still the ones it needs.
    fn same_game(&self, instance: &Instance) -> bool {
        self.minecraft_version == instance.minecraft_version
            && self.loader == instance.loader
            && self.loader_version == instance.loader_version
            && self.frost_integration == instance.frost_integration
    }

    /// Whether a change needs the files, so it has to wait for a running installation.
    pub fn touches_files(&self, instance: &Instance) -> bool {
        !self.same_game(instance) || self.java_path != instance.java_path
    }

    /// Cleans and checks every field. `previous` is the instance being edited.
    fn validated(mut self, previous: Option<&Instance>, total_memory_mb: u32) -> Result<Self> {
        self.name = self.name.trim().to_owned();
        if self.name.is_empty() {
            return Err(AppError::invalid("name", "Give the instance a name."));
        }
        if self.name.chars().count() > MAX_NAME {
            return Err(AppError::invalid(
                "name",
                format!("Use at most {MAX_NAME} characters."),
            ));
        }
        if self.name.chars().any(char::is_control) {
            return Err(AppError::invalid(
                "name",
                "Remove line breaks and control characters.",
            ));
        }
        // A version that left the list since must not block a rename either.
        if !previous.is_some_and(|old| {
            old.minecraft_version == self.minecraft_version && old.loader == self.loader
        }) {
            catalog::check(&self.minecraft_version, self.loader)?;
        }
        if let Some(version) = &self.loader_version {
            catalog::check_loader_version(version, self.loader, self.frost_integration)?;
        }
        settings::check_memory("memory_mb", self.memory_mb, total_memory_mb)?;
        // Like the settings, an unchanged path is not checked again: Java may have been
        // uninstalled since, and that must not block a rename.
        let unchanged = previous.is_some_and(|instance| instance.java_path == self.java_path);
        if let Some(path) = &self.java_path
            && !unchanged
        {
            let reject = |message| AppError::invalid("java_path", message);
            let java = java::inspect(Path::new(path)).map_err(reject)?;
            // Which Java a version needs is known once it was installed. Otherwise the
            // installation checks it.
            let required = previous
                .and_then(|instance| instance.recipe.as_ref())
                .filter(|recipe| recipe.minecraft == self.minecraft_version)
                .map(|recipe| recipe.java_major);
            if let Some(required) = required {
                java.fit(required).map_err(reject)?;
            }
        }
        self.jvm_args = check_jvm_args(&self.jvm_args)?;
        if self.frost_integration
            && !catalog::frost_compatible(&self.minecraft_version, self.loader)
        {
            return Err(AppError::invalid(
                "frost_integration",
                format!(
                    "Frost modules only work with Fabric on Minecraft {}, and Frost Native only on {}.",
                    catalog::FROST_MINECRAFT_VERSION,
                    catalog::catalog().native_versions.join(", ")
                ),
            ));
        }
        if !self.banner.as_deref().is_none_or(is_banner) {
            return Err(AppError::invalid("banner", "Choose one of the banners."));
        }
        Ok(self)
    }
}

/// A scene name and a number: "aurora:412". Only the shape is checked. The scenes live in
/// the interface (src/lib/banner.ts), which falls back to the id for a name it does not know.
fn is_banner(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scene, seed)| {
        (1..=20).contains(&scene.len())
            && scene.bytes().all(|byte| byte.is_ascii_lowercase())
            && (1..=3).contains(&seed.len())
            && seed.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn check_jvm_args(args: &str) -> Result<String> {
    let args = args.trim();
    let reject = |message: &str| Err(AppError::invalid("jvm_args", message));
    if args.len() > MAX_JVM_ARGS {
        return reject("These arguments are too long.");
    }
    if args.chars().any(char::is_control) {
        return reject("Put all arguments on one line.");
    }
    match launch::command::user_arguments(args) {
        Ok(_) => Ok(args.to_owned()),
        Err(message) => reject(&message),
    }
}

fn from_row(row: &Row) -> rusqlite::Result<Instance> {
    let loader: String = row.get("loader")?;
    Ok(Instance {
        id: row.get("id")?,
        name: row.get("name")?,
        minecraft_version: row.get("minecraft_version")?,
        loader: Loader::from_id(&loader).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown loader {loader}").into(),
            )
        })?,
        java_path: row.get("java_path")?,
        jvm_args: row.get("jvm_args")?,
        memory_mb: row.get("memory_mb")?,
        frost_integration: row.get("frost_integration")?,
        banner: row.get("banner")?,
        directory: row.get("directory")?,
        created_at: row.get("created_at")?,
        modified_at: row.get("modified_at")?,
        last_played_at: row.get("last_played_at")?,
        loader_version: row.get("loader_version")?,
        install_state: InstallState::from_id(&row.get::<_, String>("install_state")?),
        install_error: row.get("install_error")?,
        // An unreadable recipe means installing again, which finds the files on disk.
        recipe: row
            .get::<_, Option<String>>("install_recipe")?
            .and_then(|text| serde_json::from_str(&text).ok()),
    })
}

/// Stores what an installation or a check led to.
pub fn set_install(
    connection: &Connection,
    id: &str,
    state: InstallState,
    error: Option<&str>,
    recipe: Option<&Recipe>,
) -> Result<()> {
    let recipe = recipe.map(|recipe| serde_json::to_string(recipe).expect("plain data"));
    connection.execute(
        "UPDATE instances SET install_state = ?2, install_error = ?3, install_recipe = ?4
		 WHERE id = ?1",
        params![id, state.id(), error, recipe],
    )?;
    Ok(())
}

pub fn set_played(connection: &Connection, id: &str) -> Result<()> {
    connection.execute(
        "UPDATE instances SET last_played_at = ?2 WHERE id = ?1",
        params![id, now_millis()],
    )?;
    Ok(())
}

pub fn list(connection: &Connection) -> Result<Vec<Instance>> {
    let mut statement = connection.prepare("SELECT * FROM instances ORDER BY created_at, id")?;
    let rows = statement.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(connection: &Connection, id: &str) -> Result<Instance> {
    connection
        .query_row("SELECT * FROM instances WHERE id = ?1", [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::NotFound("That instance no longer exists.".to_owned()))
}

fn name_taken(connection: &Connection, name: &str, except: Option<&str>) -> Result<bool> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM instances WHERE name = ?1 AND id IS NOT ?2",
            params![name, except],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Names are unique so it is always clear which instance is meant.
fn check_name_free(connection: &Connection, name: &str, except: Option<&str>) -> Result<()> {
    if name_taken(connection, name, except)? {
        return Err(AppError::invalid(
            "name",
            "Another instance already has this name.",
        ));
    }
    Ok(())
}

fn insert(connection: &Connection, instance: &Instance) -> Result<()> {
    connection.execute(
        "INSERT INTO instances (id, name, minecraft_version, loader, java_path, jvm_args,
			memory_mb, frost_integration, directory, created_at, modified_at, last_played_at, banner,
			loader_version)
		 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            instance.id,
            instance.name,
            instance.minecraft_version,
            instance.loader.id(),
            instance.java_path,
            instance.jvm_args,
            instance.memory_mb,
            instance.frost_integration,
            instance.directory,
            instance.created_at,
            instance.modified_at,
            instance.last_played_at,
            instance.banner,
            instance.loader_version,
        ],
    )?;
    set_install(
        connection,
        &instance.id,
        instance.install_state,
        instance.install_error.as_deref(),
        instance.recipe.as_ref(),
    )
}

/// Creates the folder and the row. The first instance becomes the active one.
pub fn create(
    connection: &Connection,
    data_dir: &Path,
    input: Input,
    total_memory_mb: u32,
) -> Result<Instance> {
    let input = input.validated(None, total_memory_mb)?;
    check_name_free(connection, &input.name, None)?;
    let id = Uuid::new_v4().to_string();
    let directory = folders::create(data_dir, &id, &input.name)?;
    let now = now_millis();
    let instance = Instance {
        id,
        name: input.name,
        minecraft_version: input.minecraft_version,
        loader: input.loader,
        java_path: input.java_path,
        jvm_args: input.jvm_args,
        memory_mb: input.memory_mb,
        frost_integration: input.frost_integration,
        banner: input.banner,
        directory: directory.to_string_lossy().into_owned(),
        created_at: now,
        modified_at: now,
        last_played_at: None,
        loader_version: input.loader_version,
        install_state: InstallState::NotInstalled,
        install_error: None,
        recipe: None,
    };
    if let Err(error) = insert(connection, &instance) {
        folders::discard(&directory);
        return Err(error);
    }
    if settings::active_instance(connection)?.is_none() {
        settings::set_active_instance(connection, Some(&instance.id))?;
    }
    log::info!("created instance {}", instance.id);
    Ok(instance)
}

/// A free name that starts with `name`, for instances that Frost names itself.
pub fn free_name(connection: &Connection, name: &str) -> Result<String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).collect();
    let name = if name.is_empty() { "Modpack" } else { &name };
    for number in 1..1000 {
        let suffix = if number == 1 {
            String::new()
        } else {
            format!(" {number}")
        };
        let base: String = name.chars().take(MAX_NAME - suffix.len()).collect();
        let candidate = format!("{}{suffix}", base.trim_end());
        if !name_taken(connection, &candidate, None)? {
            return Ok(candidate);
        }
    }
    Err(AppError::invalid("name", "Rename some instances first."))
}

/// What a modpack needs, once its file was read.
pub fn set_game(connection: &Connection, id: &str, game: &PackGame) -> Result<()> {
    catalog::check(&game.minecraft, game.loader)?;
    connection.execute(
        "UPDATE instances SET minecraft_version = ?2, loader = ?3, loader_version = ?4
		 WHERE id = ?1",
        params![id, game.minecraft, game.loader.id(), game.loader_version],
    )?;
    Ok(())
}

/// Changes the row only. The folder keeps its original name, so nothing has to move.
pub fn update(
    connection: &Connection,
    id: &str,
    input: Input,
    total_memory_mb: u32,
) -> Result<Instance> {
    let previous = get(connection, id)?;
    let input = input.validated(Some(&previous), total_memory_mb)?;
    check_name_free(connection, &input.name, Some(id))?;
    let same_game = input.same_game(&previous);
    let java_changed = input.java_path != previous.java_path;
    connection.execute(
        "UPDATE instances SET name = ?2, minecraft_version = ?3, loader = ?4, java_path = ?5,
			jvm_args = ?6, memory_mb = ?7, frost_integration = ?8, modified_at = ?9, banner = ?10,
			loader_version = ?11
		 WHERE id = ?1",
        params![
            id,
            input.name,
            input.minecraft_version,
            input.loader.id(),
            input.java_path,
            input.jvm_args,
            input.memory_mb,
            input.frost_integration,
            now_millis(),
            input.banner,
            input.loader_version,
        ],
    )?;
    let recipe = previous.recipe.as_ref();
    if !same_game {
        // The files on disk belong to the old choice.
        set_install(connection, id, InstallState::NotInstalled, None, recipe)?;
    } else if java_changed && previous.install_state == InstallState::Installed {
        let text = "Java was changed. A repair checks it and downloads one if needed.";
        let state = InstallState::RepairRequired;
        set_install(connection, id, state, Some(text), recipe)?;
    }
    get(connection, id)
}

/// A duplicate whose files are still to be copied. Copying can take long, so it happens
/// between [`prepare_duplicate`] and [`finish_duplicate`] without holding the database.
pub struct Duplicate {
    source: Instance,
    copy: Instance,
}

impl Duplicate {
    pub fn copy_files(&self) -> Result<()> {
        let (from, to) = (&self.source, &self.copy);
        let copied = folders::copy_contents(
            Path::new(&from.directory),
            &from.id,
            Path::new(&to.directory),
            &to.id,
        );
        if copied.is_err() {
            folders::discard(Path::new(&to.directory));
        }
        copied
    }
}

pub fn prepare_duplicate(connection: &Connection, data_dir: &Path, id: &str) -> Result<Duplicate> {
    let source = get(connection, id)?;
    folders::verify(Path::new(&source.directory), id)?;
    let name = free_copy_name(connection, &source.name)?;
    let new_id = Uuid::new_v4().to_string();
    let directory = folders::create(data_dir, &new_id, &name)?;
    let now = now_millis();
    let copy = Instance {
        id: new_id,
        name,
        // Its own look, so the copy is not mistaken for the original.
        banner: None,
        directory: directory.to_string_lossy().into_owned(),
        created_at: now,
        modified_at: now,
        last_played_at: None,
        // The copy may be on another drive, with another library. Installing it is quick,
        // because it finds the shared files. The recipe stays, so the copied mods are known.
        install_state: InstallState::NotInstalled,
        install_error: None,
        ..source.clone()
    };
    Ok(Duplicate { source, copy })
}

pub fn finish_duplicate(connection: &Connection, mut duplicate: Duplicate) -> Result<Instance> {
    // The name may have been taken while the files were copied.
    let directory = PathBuf::from(&duplicate.copy.directory);
    let saved = free_copy_name(connection, &duplicate.source.name).and_then(|name| {
        duplicate.copy.name = name;
        insert(connection, &duplicate.copy)
    });
    if let Err(error) = saved {
        folders::discard(&directory);
        return Err(error);
    }
    log::info!(
        "duplicated {} as {}",
        duplicate.source.id,
        duplicate.copy.id
    );
    Ok(duplicate.copy)
}

/// "Survival" becomes "Survival copy", then "Survival copy 2".
fn free_copy_name(connection: &Connection, name: &str) -> Result<String> {
    for number in 1..1000 {
        let suffix = if number == 1 {
            " copy".to_owned()
        } else {
            format!(" copy {number}")
        };
        let base: String = name.chars().take(MAX_NAME - suffix.len()).collect();
        let candidate = format!("{}{suffix}", base.trim_end());
        if !name_taken(connection, &candidate, None)? {
            return Ok(candidate);
        }
    }
    Err(AppError::invalid(
        "name",
        "Rename some of the copies first.",
    ))
}

/// Removes an instance. With `keep_files` the folder stays and is only forgotten.
pub fn delete(
    connection: &Connection,
    id: &str,
    keep_files: bool,
    remove: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let instance = get(connection, id)?;
    // Files first: if that fails, the instance is still listed and can be retried.
    if !keep_files {
        folders::delete(Path::new(&instance.directory), id, remove)?;
    }
    connection.execute("DELETE FROM instances WHERE id = ?1", [id])?;
    if settings::active_instance(connection)?.as_deref() == Some(id) {
        let next: Option<String> = connection
            .query_row(
                "SELECT id FROM instances ORDER BY modified_at DESC, id LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        settings::set_active_instance(connection, next.as_deref())?;
    }
    log::info!("deleted instance {id} (files kept: {keep_files})");
    Ok(())
}

pub fn activate(connection: &Connection, id: &str) -> Result<()> {
    get(connection, id)?;
    settings::set_active_instance(connection, Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::error::IoContext;

    const TOTAL: u32 = 16_000;

    struct Fixture {
        dir: tempfile::TempDir,
        connection: Connection,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let connection = db::open(&dir.path().join("launcher.db"))
                .unwrap()
                .connection;
            Self { dir, connection }
        }

        fn try_create(&self, input: Input) -> Result<Instance> {
            create(&self.connection, self.dir.path(), input, TOTAL)
        }

        fn create(&self, name: &str) -> Instance {
            self.try_create(input(name)).unwrap()
        }

        fn active(&self) -> Option<String> {
            settings::active_instance(&self.connection).unwrap()
        }

        fn folders(&self) -> usize {
            std::fs::read_dir(self.dir.path().join("instances")).map_or(0, Iterator::count)
        }

        fn duplicate(&self, id: &str) -> Instance {
            let duplicate = prepare_duplicate(&self.connection, self.dir.path(), id).unwrap();
            duplicate.copy_files().unwrap();
            finish_duplicate(&self.connection, duplicate).unwrap()
        }
    }

    fn input(name: &str) -> Input {
        Input {
            name: name.into(),
            minecraft_version: "1.21.11".into(),
            loader: Loader::Fabric,
            loader_version: None,
            java_path: None,
            jvm_args: String::new(),
            memory_mb: 4096,
            frost_integration: true,
            banner: None,
        }
    }

    fn erase(path: &Path) -> Result<()> {
        std::fs::remove_dir_all(path).context("test")
    }

    fn field(result: Result<Instance>) -> &'static str {
        match result {
            Err(AppError::Invalid { field, .. }) => field,
            other => panic!("expected invalid input, got {other:?}"),
        }
    }

    #[test]
    fn instances_survive_reopening_the_database() {
        let fixture = Fixture::new();
        let created = fixture.create("  Survival  ");
        assert_eq!(created.name, "Survival");
        assert!(Path::new(&created.directory).join("saves").is_dir());
        let Fixture { dir, connection } = fixture;
        drop(connection);
        let connection = db::open(&dir.path().join("launcher.db"))
            .unwrap()
            .connection;
        assert_eq!(list(&connection).unwrap(), vec![created.clone()]);
        assert_eq!(
            settings::active_instance(&connection).unwrap(),
            Some(created.id)
        );
    }

    #[test]
    fn rejects_bad_input_and_leaves_nothing_behind() {
        let fixture = Fixture::new();
        type Change = fn(&mut Input);
        let cases: [(&str, Change); 18] = [
            ("name", |i| i.name = "   ".into()),
            ("name", |i| i.name = "x".repeat(49)),
            ("name", |i| i.name = "a\nb".into()),
            ("minecraft_version", |i| {
                i.minecraft_version = "../..".into()
            }),
            ("loader", |i| i.minecraft_version = "1.8.9".into()),
            ("memory_mb", |i| i.memory_mb = 0),
            ("memory_mb", |i| i.memory_mb = u32::MAX),
            ("java_path", |i| {
                i.java_path = Some("C:\\Windows\\System32\\cmd.exe".into());
            }),
            ("jvm_args", |i| i.jvm_args = "-Xmx8G".into()),
            ("jvm_args", |i| i.jvm_args = "-Da=b\n-Dc=d".into()),
            ("jvm_args", |i| i.jvm_args = "calc.exe".into()),
            ("jvm_args", |i| i.jvm_args = "-Da=b other.Main".into()),
            ("frost_integration", |i| i.loader = Loader::Quilt),
            ("loader_version", |i| {
                i.loader_version = Some("../../x".into());
            }),
            ("loader_version", |i| {
                i.loader_version = Some("0.1.0".into())
            }),
            ("banner", |i| i.banner = Some("aurora".into())),
            ("banner", |i| i.banner = Some("../x:1".into())),
            ("banner", |i| i.banner = Some("aurora:1000".into())),
        ];
        for (expected, change) in cases {
            let mut bad = input("x");
            change(&mut bad);
            assert_eq!(field(fixture.try_create(bad)), expected);
        }
        assert!(list(&fixture.connection).unwrap().is_empty());
        assert_eq!(fixture.folders(), 0);
    }

    #[test]
    fn names_are_unique_ignoring_case() {
        let fixture = Fixture::new();
        let one = fixture.create("PvP");
        let two = fixture.create("Survival");
        assert_eq!(field(fixture.try_create(input("pvp"))), "name");
        let rename = |id: &str| update(&fixture.connection, id, input("PVP"), TOTAL);
        assert_eq!(field(rename(&two.id)), "name");
        // Changing only the case of its own name is fine.
        assert_eq!(rename(&one.id).unwrap().name, "PVP");
    }

    #[test]
    fn editing_keeps_identity_and_folder() {
        let fixture = Fixture::new();
        let created = fixture.create("Old");
        std::thread::sleep(std::time::Duration::from_millis(5));
        let change = Input {
            loader: Loader::Vanilla,
            frost_integration: false,
            memory_mb: 2048,
            ..input("New")
        };
        let edited = update(&fixture.connection, &created.id, change, TOTAL).unwrap();
        assert_eq!((edited.name.as_str(), edited.memory_mb), ("New", 2048));
        assert_eq!(edited.directory, created.directory);
        assert_eq!(edited.created_at, created.created_at);
        assert!(edited.modified_at > created.modified_at);
    }

    #[test]
    fn a_banner_is_kept_changed_and_not_copied() {
        let fixture = Fixture::new();
        let with = |banner: Option<&str>| Input {
            banner: banner.map(str::to_owned),
            ..input("One")
        };
        let created = fixture.try_create(with(Some("aurora:412"))).unwrap();
        assert_eq!(created.banner.as_deref(), Some("aurora:412"));
        let edited = update(
            &fixture.connection,
            &created.id,
            with(Some("dawn:7")),
            TOTAL,
        )
        .unwrap();
        assert_eq!(edited.banner.as_deref(), Some("dawn:7"));
        assert_eq!(fixture.duplicate(&created.id).banner, None);
    }

    #[test]
    fn changing_the_game_means_installing_again() {
        let fixture = Fixture::new();
        let created = fixture.create("One");
        assert_eq!(created.install_state, InstallState::NotInstalled);
        let installed = || {
            let state = InstallState::Installed;
            set_install(&fixture.connection, &created.id, state, None, None).unwrap();
        };
        let change = |input| {
            installed();
            let edited = update(&fixture.connection, &created.id, input, TOTAL).unwrap();
            edited.install_state
        };
        let plain = || input("One");
        let memory = Input {
            memory_mb: 2048,
            ..plain()
        };
        assert_eq!(change(memory), InstallState::Installed, "memory");
        let loader = Input {
            loader_version: Some("0.20.1".into()),
            ..plain()
        };
        assert_eq!(change(loader), InstallState::NotInstalled, "loader version");
        let frost = Input {
            frost_integration: false,
            ..plain()
        };
        assert_eq!(change(frost), InstallState::NotInstalled, "Frost modules");
        installed();
        let copy = fixture.duplicate(&created.id);
        assert_eq!(copy.install_state, InstallState::NotInstalled, "copy");
    }

    #[test]
    fn duplicates_files_and_picks_a_free_name() {
        let fixture = Fixture::new();
        let original = fixture.create("Survival");
        let options = Path::new(&original.directory).join("options.txt");
        std::fs::write(options, "fov:90").unwrap();
        let first = fixture.duplicate(&original.id);
        let second = fixture.duplicate(&original.id);
        assert_eq!(first.name, "Survival copy");
        assert_eq!(second.name, "Survival copy 2");
        assert_ne!(first.directory, original.directory);
        assert!(Path::new(&first.directory).join("options.txt").exists());
        let long = fixture.create(&"é".repeat(MAX_NAME));
        let copy = fixture.duplicate(&long.id);
        assert_eq!(copy.name.chars().count(), MAX_NAME);
    }

    #[test]
    fn deleting_updates_the_active_instance() {
        let fixture = Fixture::new();
        let one = fixture.create("One");
        let two = fixture.create("Two");
        assert_eq!(fixture.active(), Some(one.id.clone()));
        delete(&fixture.connection, &one.id, false, erase).unwrap();
        assert!(!Path::new(&one.directory).exists() && Path::new(&two.directory).exists());
        assert_eq!(fixture.active(), Some(two.id.clone()));
        let never = |_: &Path| -> Result<()> { panic!("the files must stay") };
        delete(&fixture.connection, &two.id, true, never).unwrap();
        assert!(Path::new(&two.directory).exists());
        assert_eq!(fixture.active(), None);
        assert!(matches!(
            delete(&fixture.connection, &two.id, false, erase),
            Err(AppError::NotFound(_))
        ));
    }

    #[test]
    fn a_tampered_directory_is_never_deleted() {
        let fixture = Fixture::new();
        let instance = fixture.create("One");
        let documents = fixture.dir.path().join("documents");
        std::fs::create_dir(&documents).unwrap();
        fixture
            .connection
            .execute(
                "UPDATE instances SET directory = ?1",
                [documents.to_string_lossy()],
            )
            .unwrap();
        let result = delete(&fixture.connection, &instance.id, false, erase);
        assert!(matches!(result, Err(AppError::Unsafe(_))));
        assert!(documents.is_dir());
        assert_eq!(list(&fixture.connection).unwrap().len(), 1, "still listed");
    }

    #[test]
    fn a_failed_removal_keeps_the_instance_listed() {
        let fixture = Fixture::new();
        let instance = fixture.create("One");
        let locked = |_: &Path| Err(std::io::Error::other("in use")).context("locked");
        assert!(delete(&fixture.connection, &instance.id, false, locked).is_err());
        assert_eq!(list(&fixture.connection).unwrap().len(), 1);
    }
}
