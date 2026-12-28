//! Limit of experiment 7: a method implemented in Rust has no bytecode, so a Mixin that injects
//! into it stops the game from starting. Alone in its file because a process has one JVM.

use std::path::Path;

use frost_alloy::host;

#[test]
fn e7_limit_mixin_into_a_native_method_fails() {
    let run_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e7_native");
    let mods = [host::stage_dir().join("nativemixinmod.jar")];
    let error = host::start_fabric(&mods, &run_dir).expect_err("must fail").to_string();
    println!("{error}");
    for part in ["Mixin transformation of dev.frostclient.engine.alloy.EngineNative failed", "InvalidMixinException"] {
        assert!(error.contains(part), "{error}");
    }
}
