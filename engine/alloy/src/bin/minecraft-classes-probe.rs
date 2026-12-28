//! Extra experiment 9: can the JVM inside a Rust process use the user's own Minecraft classes as a
//! library, with real Fabric mods applied, while the game itself never starts?
//!
//! Needs files that must never be in this repository, so it is run by hand and not in CI:
//!
//! `cargo run --release --bin minecraft-classes-probe -- <classpath file> <run dir> [mod jars]`
//!
//! The classpath file has one jar per line: Fabric Loader and its libraries, intermediary, and
//! Minecraft 1.21.11 with its libraries, as the launcher installs them.

use std::path::PathBuf;
use std::time::Instant;

use frost_alloy::host::{self, Error, checked};
use jni::objects::JString;
use jni::{jni_sig, jni_str};

fn main() -> Result<(), Error> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(classpath), Some(run_dir)) = (args.next(), args.next()) else {
        return Err("usage: minecraft-classes-probe <classpath file> <run dir> [mod jars]".into());
    };
    let mods = std::env::join_paths(args)?;
    let mut jars = vec![host::stage_dir().join("host.jar")];
    jars.extend(std::fs::read_to_string(classpath)?.lines().map(PathBuf::from));
    std::fs::create_dir_all(&run_dir)?;
    std::env::set_current_dir(run_dir)?;

    let start = Instant::now();
    // No frost.game.jar, so Fabric uses its own provider for Minecraft.
    let options = [
        format!("-Dfabric.addMods={}", mods.display()),
        "-Dfabric.noGui=true".into(),
        "-Dfabric.debug.throwDirectly=true".into(),
    ];
    let vm = host::start_jvm(&jars, &options)?;
    vm.attach_current_thread(|env| -> Result<(), Error> {
        // Before Fabric starts, see `host::FABRIC_HOST`.
        let fabric = env.find_class(jni_str!("dev/frostclient/engine/host/FabricHost"))?;
        let probe = env.find_class(jni_str!("dev/frostclient/engine/host/MinecraftProbe"))?;
        let text = checked(env, |env| {
            env.call_static_method(&fabric, jni_str!("boot"), jni_sig!("()V"), &[])?;
            println!("Fabric ready after {:.1} s", start.elapsed().as_secs_f64());
            env.call_static_method(&probe, jni_str!("run"), jni_sig!("()Ljava/lang/String;"), &[])?.l()
        })?;
        println!("{}", env.cast_local::<JString>(text)?.try_to_string(env)?);
        Ok(())
    })
}
