//! Launcher settings: one typed struct, stored as one database row per value so a single
//! bad value falls back to its default without losing the others.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::catalog::{self, Loader};
use crate::error::{AppError, Result};
use crate::{folders, java, launch};

pub const MIN_MEMORY_MB: u32 = 1024;
const ACTIVE_INSTANCE: &str = "active_instance_id";
/// Worlds and servers know an offline player by name, so a reset must not change who that is.
const PLAYER_NAME: &str = "player_name";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReducedMotion {
    /// Follow the Windows "Show animations" setting.
    System,
    On,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub default_memory_mb: u32,
    /// None means "no Java chosen".
    pub default_java_path: Option<String>,
    /// Where new instance folders are created. Existing instances stay where they are.
    pub data_dir: String,
    /// The name in offline mode. Empty until the user chose one.
    pub player_name: String,
    pub default_minecraft_version: String,
    pub default_loader: Loader,
    pub default_frost_integration: bool,
    /// Offer test versions of Minecraft too.
    pub show_snapshots: bool,
    /// Falling snow in the home artwork.
    pub ambient_motion: bool,
    pub reduced_motion: ReducedMotion,
    /// Restore the window's last size and position at startup.
    pub remember_window: bool,
}

impl Settings {
    pub fn defaults(data_dir: &Path, total_memory_mb: u32) -> Self {
        Self {
            default_memory_mb: (total_memory_mb / 2).clamp(MIN_MEMORY_MB, 4096),
            default_java_path: None,
            data_dir: data_dir.to_string_lossy().into_owned(),
            player_name: String::new(),
            default_minecraft_version: catalog::FROST_MINECRAFT_VERSION.to_owned(),
            default_loader: Loader::Fabric,
            default_frost_integration: true,
            show_snapshots: false,
            ambient_motion: true,
            reduced_motion: ReducedMotion::System,
            remember_window: true,
        }
    }

    fn validate(&self, previous: &Self, total_memory_mb: u32) -> Result<()> {
        check_memory("default_memory_mb", self.default_memory_mb, total_memory_mb)?;
        if self.player_name != previous.player_name {
            launch::player::check_name(&self.player_name)?;
        }
        // Paths are checked only when they change: an unplugged drive or an uninstalled
        // Java must not block every other setting.
        if let Some(path) = &self.default_java_path
            && self.default_java_path != previous.default_java_path
        {
            java::inspect(Path::new(path))
                .map_err(|message| AppError::invalid("default_java_path", message))?;
        }
        if self.data_dir != previous.data_dir {
            folders::check_data_dir(Path::new(&self.data_dir))?;
        }
        // Like paths: a version that left the list must not block the other settings.
        if self.default_minecraft_version == previous.default_minecraft_version
            && self.default_loader == previous.default_loader
        {
            return Ok(());
        }
        catalog::check(&self.default_minecraft_version, self.default_loader).map_err(|error| {
            let field = match &error {
                AppError::Invalid {
                    field: "loader", ..
                } => "default_loader",
                _ => "default_minecraft_version",
            };
            AppError::invalid(field, error.to_string())
        })
    }
}

/// Shared by settings and instances.
pub fn check_memory(field: &'static str, memory_mb: u32, total_memory_mb: u32) -> Result<()> {
    if memory_mb < MIN_MEMORY_MB {
        return Err(AppError::invalid(
            field,
            format!("Minecraft needs at least {MIN_MEMORY_MB} MB."),
        ));
    }
    if memory_mb > total_memory_mb {
        return Err(AppError::invalid(
            field,
            format!("This PC has {total_memory_mb} MB of memory. Choose less than that."),
        ));
    }
    Ok(())
}

pub fn load(connection: &Connection, defaults: &Settings) -> Result<Settings> {
    let mut current = to_map(defaults);
    let mut statement = connection.prepare("SELECT key, value FROM settings")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (key, text) = row?;
        // Unknown keys are left alone: a newer launcher may have written them.
        if !current.contains_key(&key) {
            continue;
        }
        let accepted = serde_json::from_str::<Value>(&text).ok().and_then(|value| {
            let mut candidate = current.clone();
            candidate.insert(key.clone(), value);
            serde_json::from_value::<Settings>(Value::Object(candidate.clone()))
                .ok()
                .map(|_| candidate)
        });
        match accepted {
            Some(candidate) => current = candidate,
            None => log::warn!("setting {key} is unreadable, using its default"),
        }
    }
    Ok(serde_json::from_value(Value::Object(current)).expect("each value was checked above"))
}

pub fn save(
    connection: &mut Connection,
    defaults: &Settings,
    new: Settings,
    total_memory_mb: u32,
) -> Result<Settings> {
    new.validate(&load(connection, defaults)?, total_memory_mb)?;
    let transaction = connection.transaction()?;
    for (key, value) in to_map(&new) {
        write(&transaction, &key, &value.to_string())?;
    }
    transaction.commit()?;
    Ok(new)
}

/// Back to defaults. Instances, the active instance and the player are not touched.
pub fn reset(connection: &Connection, defaults: &Settings) -> Result<Settings> {
    connection.execute(
        "DELETE FROM settings WHERE key NOT IN (?1, ?2)",
        [ACTIVE_INSTANCE, PLAYER_NAME],
    )?;
    load(connection, defaults)
}

pub fn active_instance(connection: &Connection) -> Result<Option<String>> {
    Ok(connection
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [ACTIVE_INSTANCE],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn set_active_instance(connection: &Connection, id: Option<&str>) -> Result<()> {
    match id {
        Some(id) => write(connection, ACTIVE_INSTANCE, id),
        None => {
            connection.execute("DELETE FROM settings WHERE key = ?1", [ACTIVE_INSTANCE])?;
            Ok(())
        }
    }
}

fn write(connection: &Connection, key: &str, value: &str) -> Result<()> {
    connection.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
		 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn to_map(settings: &Settings) -> Map<String, Value> {
    match serde_json::to_value(settings) {
        Ok(Value::Object(map)) => map,
        _ => unreachable!("settings always serialize to an object"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    const TOTAL: u32 = 16_000;

    fn setup() -> (tempfile::TempDir, Connection, Settings) {
        let dir = tempfile::tempdir().unwrap();
        let connection = db::open(&dir.path().join("launcher.db"))
            .unwrap()
            .connection;
        let defaults = Settings::defaults(dir.path(), TOTAL);
        (dir, connection, defaults)
    }

    #[test]
    fn values_survive_reopening_the_database() {
        let (dir, mut connection, defaults) = setup();
        let changed = Settings {
            default_memory_mb: 6144,
            reduced_motion: ReducedMotion::On,
            default_loader: Loader::Quilt,
            ..defaults.clone()
        };
        save(&mut connection, &defaults, changed.clone(), TOTAL).unwrap();
        drop(connection);
        let connection = db::open(&dir.path().join("launcher.db"))
            .unwrap()
            .connection;
        assert_eq!(load(&connection, &defaults).unwrap(), changed);
    }

    #[test]
    fn invalid_values_are_rejected_and_nothing_is_saved() {
        let (_dir, mut connection, defaults) = setup();
        let with = |change: fn(&mut Settings)| {
            let mut settings = defaults.clone();
            change(&mut settings);
            settings
        };
        let cases = [
            ("default_memory_mb", with(|s| s.default_memory_mb = 100)),
            (
                "default_memory_mb",
                with(|s| s.default_memory_mb = TOTAL + 1),
            ),
            (
                "default_java_path",
                with(|s| s.default_java_path = Some("C:\\nope\\java.exe".into())),
            ),
            ("data_dir", with(|s| s.data_dir = "relative".into())),
            ("player_name", with(|s| s.player_name = "no spaces".into())),
            (
                "default_minecraft_version",
                with(|s| s.default_minecraft_version = "9.9".into()),
            ),
            // 1.8.9 exists, but Fabric does not support it.
            (
                "default_loader",
                with(|s| s.default_minecraft_version = "1.8.9".into()),
            ),
        ];
        for (expected, settings) in cases {
            match save(&mut connection, &defaults, settings, TOTAL) {
                Err(AppError::Invalid { field, .. }) => assert_eq!(field, expected),
                other => panic!("{expected}: {other:?}"),
            }
        }
        assert_eq!(load(&connection, &defaults).unwrap(), defaults);
    }

    #[test]
    fn one_bad_row_only_resets_itself() {
        let (_dir, mut connection, defaults) = setup();
        let changed = Settings {
            default_memory_mb: 6144,
            ambient_motion: false,
            ..defaults.clone()
        };
        save(&mut connection, &defaults, changed, TOTAL).unwrap();
        write(&connection, "default_memory_mb", "\"lots\"").unwrap();
        write(&connection, "reduced_motion", "{{{").unwrap();
        write(&connection, "from_the_future", "1").unwrap();
        let expected = Settings {
            ambient_motion: false,
            ..defaults.clone()
        };
        assert_eq!(load(&connection, &defaults).unwrap(), expected);
    }

    #[test]
    fn reset_keeps_the_active_instance_and_the_player() {
        let (_dir, mut connection, defaults) = setup();
        set_active_instance(&connection, Some("abc")).unwrap();
        let changed = Settings {
            remember_window: false,
            player_name: "Frosty".into(),
            ..defaults.clone()
        };
        save(&mut connection, &defaults, changed, TOTAL).unwrap();
        let expected = Settings {
            player_name: "Frosty".into(),
            ..defaults.clone()
        };
        assert_eq!(reset(&connection, &defaults).unwrap(), expected);
        assert_eq!(load(&connection, &defaults).unwrap(), expected);
        assert_eq!(
            active_instance(&connection).unwrap().as_deref(),
            Some("abc")
        );
    }
}
