//! Frost Launcher backend. See docs/ARCHITECTURE.md, "Launcher".

mod account;
mod catalog;
mod commands;
mod content;
mod db;
mod downloads;
mod error;
mod folders;
mod hardware;
mod install;
mod instances;
mod java;
mod launch;
mod settings;

use std::path::PathBuf;
use std::sync::Arc;

use commands::{Backend, Startup};
use tauri::webview::PageLoadEvent;
use tauri::{App, Emitter, Manager};
use tauri_plugin_log::{RotationStrategy, Target, TargetKind};
use tauri_plugin_window_state::{StateFlags, WindowExt};

/// Points the launcher at another data folder, for tests and portable copies.
const HOME_VARIABLE: &str = "FROST_LAUNCHER_HOME";

const WINDOW_FLAGS: StateFlags = StateFlags::POSITION
    .union(StateFlags::SIZE)
    .union(StateFlags::MAXIMIZED);

pub fn run() {
    let mut builder = tauri::Builder::default();
    // shortcut: nothing stops two launchers with the same other data folder.
    if std::env::var_os(HOME_VARIABLE).is_none() {
        // Must be the first plugin, so a second launcher stops before opening anything.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .setup(setup)
        // The window starts hidden and appears with its content, not as a white flash.
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Finished {
                let _ = webview.window().show();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::account_get,
            commands::account_begin,
            commands::account_open_page,
            commands::account_finish,
            commands::account_cancel,
            commands::account_sign_out,
            commands::catalog,
            commands::instances_list,
            commands::instance_create,
            commands::instance_update,
            commands::instance_duplicate,
            commands::instance_delete,
            commands::instance_activate,
            commands::instance_open_folder,
            commands::settings_get,
            commands::settings_update,
            commands::settings_reset,
            commands::settings_pick_java,
            commands::settings_pick_data_dir,
            commands::hardware_info,
            commands::java_runtimes,
            commands::content_search,
            commands::content_installed,
            commands::content_project,
            commands::content_change,
            commands::content_updates,
            commands::content_remove,
            commands::content_switch,
            commands::content_undo,
            commands::modpack_install,
            commands::modpack_import,
            commands::downloads_list,
            commands::catalog_refresh,
            commands::fabric_loaders,
            commands::instance_install,
            commands::instance_repair,
            commands::instance_check,
            commands::downloads_act,
            commands::downloads_clear,
            commands::game_start,
            commands::game_stop,
            commands::games_list,
            commands::game_log,
        ])
        .run(tauri::generate_context!())
        .expect("the launcher window could not be created");
}

fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let home = match std::env::var_os(HOME_VARIABLE) {
        Some(path) => PathBuf::from(path),
        None => app.path().app_local_data_dir()?,
    };
    app.handle().plugin(
        tauri_plugin_log::Builder::new()
            .clear_targets()
            .targets([
                Target::new(TargetKind::Stdout),
                Target::new(TargetKind::Folder {
                    path: home.join("logs"),
                    file_name: Some("launcher".to_owned()),
                }),
            ])
            .level(log::LevelFilter::Info)
            .max_file_size(1_000_000)
            .rotation_strategy(RotationStrategy::KeepOne)
            .build(),
    )?;
    // An absolute file name makes the plugin store its state next to the database.
    app.handle().plugin(
        tauri_plugin_window_state::Builder::new()
            .with_filename(home.join("window.json").to_string_lossy())
            .with_state_flags(WINDOW_FLAGS)
            .skip_initial_state("main")
            .build(),
    )?;

    let handle = app.handle().clone();
    // Emitting fails only while the window closes.
    let downloads = move |tasks| drop(handle.emit("downloads", tasks));
    let handle = app.handle().clone();
    let games = move |games| drop(handle.emit("games", games));
    let backend = Backend::open(&home, Arc::new(downloads), Arc::new(games))
        .map_err(|error| error.to_string());
    match &backend {
        Ok(_) => log::info!("Frost Launcher {} started", env!("CARGO_PKG_VERSION")),
        Err(message) => log::error!("startup failed: {message}"),
    }
    let remember_window = backend
        .as_ref()
        .ok()
        .and_then(|backend| backend.settings().ok())
        .is_some_and(|settings| settings.remember_window);
    app.manage(Startup(backend));
    if remember_window && let Some(window) = app.get_webview_window("main") {
        window.restore_state(WINDOW_FLAGS)?;
    }
    Ok(())
}
