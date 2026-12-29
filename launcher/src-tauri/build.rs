use std::path::Path;

/// Compiles in the Frost mod and Frost Native, if `npm run frost:stage` and
/// `npm run native:stage` put them into `frost/`. Without them the launcher builds too, and
/// says that it doesn't have them.
fn include_frost() {
    let out = std::env::var("OUT_DIR").expect("set by Cargo");
    for name in [
        "frost-client.jar",
        "frost-client.json",
        "frost-native.exe",
        "frost-native.json",
    ] {
        println!("cargo:rerun-if-changed=frost/{name}");
        let content = std::fs::read(Path::new("frost").join(name)).unwrap_or_default();
        std::fs::write(Path::new(&out).join(name), content).expect("OUT_DIR is writable");
    }
}

fn main() {
    include_frost();
    // Listing the commands makes Tauri generate one permission per command, so the
    // capability file has to allow each of them by name. A command that is missing there
    // cannot be called from the frontend.
    let commands = tauri_build::AppManifest::new().commands(&[
        "app_info",
        "account_get",
        "account_begin",
        "account_open_page",
        "account_finish",
        "account_cancel",
        "account_sign_out",
        "catalog",
        "instances_list",
        "instance_create",
        "instance_update",
        "instance_duplicate",
        "instance_delete",
        "instance_activate",
        "instance_open_folder",
        "settings_get",
        "settings_update",
        "settings_reset",
        "settings_pick_java",
        "settings_pick_data_dir",
        "hardware_info",
        "java_runtimes",
        "content_search",
        "content_installed",
        "content_project",
        "content_change",
        "content_updates",
        "content_remove",
        "content_switch",
        "content_undo",
        "modpack_install",
        "modpack_import",
        "downloads_list",
        "catalog_refresh",
        "fabric_loaders",
        "instance_install",
        "instance_repair",
        "instance_check",
        "downloads_act",
        "downloads_clear",
        "game_start",
        "game_stop",
        "games_list",
        "game_log",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(commands);
    tauri_build::try_build(attributes).expect("tauri build script failed");
}
