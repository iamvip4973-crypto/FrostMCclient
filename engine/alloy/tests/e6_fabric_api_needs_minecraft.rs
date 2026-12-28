//! Limit of experiment 6, with a real published file: `fabric-api-base`, the lowest layer of
//! Fabric API. Fabric Loader accepts it, but its event class needs a Minecraft class.

use std::path::Path;

use frost_alloy::host::{self, Error, load_game_class};

#[test]
fn e6_limit_published_fabric_api_does_not_run_without_minecraft() {
    let run_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e6_fabric_api");
    let mods = [host::stage_dir().join("fabric-api-base.jar")];
    let vm = host::start_fabric(&mods, &run_dir).expect("the loader accepts it");
    vm.attach_current_thread(|env| -> Result<(), Error> {
        assert!(host::is_mod_loaded(env, "fabric-api-base")?);
        let error = load_game_class(env, "net.fabricmc.fabric.api.event.Event").expect_err("must fail").to_string();
        println!("{error}");
        // class_2960 is the intermediary name of Minecraft's Identifier.
        assert!(error.contains("net/minecraft/class_2960"), "{error}");
        Ok(())
    })
    .expect("no other error");
}
