//! Opening, checking and migrating the SQLite database.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use crate::error::{AppError, IoContext, Result};

/// One entry per schema version. Never edit a released entry: append a new one.
const MIGRATIONS: &[&str] = &[
    // 1: first schema (M3A)
    "CREATE TABLE instances (
		id TEXT PRIMARY KEY NOT NULL,
		name TEXT NOT NULL COLLATE NOCASE UNIQUE,
		minecraft_version TEXT NOT NULL,
		loader TEXT NOT NULL,
		java_path TEXT,
		jvm_args TEXT NOT NULL,
		memory_mb INTEGER NOT NULL,
		frost_integration INTEGER NOT NULL,
		directory TEXT NOT NULL UNIQUE,
		created_at INTEGER NOT NULL,
		modified_at INTEGER NOT NULL,
		last_played_at INTEGER
	) STRICT;
	CREATE TABLE settings (
		key TEXT PRIMARY KEY NOT NULL,
		value TEXT NOT NULL
	) STRICT;",
    // 2: the pixel-art banner chosen for an instance. NULL: derived from its id.
    "ALTER TABLE instances ADD COLUMN banner TEXT;",
    // 3: installing (M3B). loader_version NULL: Frost chooses. install_recipe is the JSON of
    // install::Recipe, NULL until the first successful installation.
    "ALTER TABLE instances ADD COLUMN loader_version TEXT;
	ALTER TABLE instances ADD COLUMN install_state TEXT NOT NULL DEFAULT 'not_installed';
	ALTER TABLE instances ADD COLUMN install_error TEXT;
	ALTER TABLE instances ADD COLUMN install_recipe TEXT;",
];

pub const SCHEMA_VERSION: usize = MIGRATIONS.len();

pub struct Opened {
    pub connection: Connection,
    /// Where a damaged database was moved to, if that happened.
    pub quarantined: Option<PathBuf>,
}

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// Opens the database, creating or migrating it as needed. A damaged file is moved
/// aside, never deleted, and replaced by an empty database.
pub fn open(path: &Path) -> Result<Opened> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("Could not create the launcher data folder")?;
    }
    match open_checked(path) {
        Ok(connection) => Ok(Opened {
            connection,
            quarantined: None,
        }),
        Err(AppError::Database(error)) if is_damaged(&error) => {
            let target = path.with_extension(format!("db.corrupt-{}", now_millis()));
            std::fs::rename(path, &target).context("Could not move the damaged database aside")?;
            log::error!("database damaged ({error}), moved to {}", target.display());
            Ok(Opened {
                connection: open_checked(path)?,
                quarantined: Some(target),
            })
        }
        Err(error) => Err(error),
    }
}

fn is_damaged(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
    )
}

fn open_checked(path: &Path) -> Result<Connection> {
    let mut connection = Connection::open(path)?;
    connection.busy_timeout(Duration::from_secs(3))?;
    let check: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if check != "ok" {
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
            Some(check),
        )
        .into());
    }
    migrate(&mut connection, path)?;
    Ok(connection)
}

fn migrate(connection: &mut Connection, path: &Path) -> Result<()> {
    let version: usize =
        connection.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))? as usize;
    if version > SCHEMA_VERSION {
        return Err(AppError::Startup(format!(
            "This launcher data was written by a newer version of Frost (schema {version}, this \
			 version understands {SCHEMA_VERSION}). Update the launcher. Nothing was changed."
        )));
    }
    if version > 0 && version < SCHEMA_VERSION {
        let backup = path.with_extension(format!("db.schema-{version}.bak"));
        std::fs::copy(path, &backup)
            .context("Could not back up the database before updating it")?;
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "user_version", (index + 1) as u32)?;
        transaction.commit()?;
        log::info!("database migrated to schema {}", index + 1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_the_schema_once_and_reopens_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("launcher.db");
        for _ in 0..2 {
            let opened = open(&path).unwrap();
            assert!(opened.quarantined.is_none());
            let version: u32 = opened
                .connection
                .query_row("PRAGMA user_version", [], |row| row.get(0))
                .unwrap();
            assert_eq!(version as usize, SCHEMA_VERSION);
        }
    }

    #[test]
    fn upgrades_an_older_database_and_keeps_its_instances() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher.db");
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch(MIGRATIONS[0]).unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        connection
            .execute(
                "INSERT INTO instances VALUES
					('id', 'Old', '1.21.11', 'fabric', NULL, '', 4096, 1, 'C:\\x', 1, 2, NULL)",
                [],
            )
            .unwrap();
        drop(connection);
        let connection = open(&path).unwrap().connection;
        let (name, banner): (String, Option<String>) = connection
            .query_row("SELECT name, banner FROM instances", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!((name.as_str(), banner), ("Old", None));
        assert!(path.with_extension("db.schema-1.bak").exists());
    }

    #[test]
    fn refuses_a_newer_schema_without_changing_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher.db");
        let connection = Connection::open(&path).unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        drop(connection);
        let before = std::fs::read(&path).unwrap();
        assert!(matches!(open(&path), Err(AppError::Startup(_))));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn moves_a_damaged_file_aside_and_starts_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher.db");
        let garbage = b"this is not a database, not even close".repeat(100);
        std::fs::write(&path, &garbage).unwrap();
        let opened = open(&path).unwrap();
        let kept = opened.quarantined.expect("damaged file should be kept");
        assert_eq!(std::fs::read(kept).unwrap(), garbage);
        let count: i64 = opened
            .connection
            .query_row("SELECT count(*) FROM instances", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}
