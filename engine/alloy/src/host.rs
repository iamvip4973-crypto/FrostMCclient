//! Creating the JVM, with or without Fabric Loader.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use jni::objects::{JClass, JString, JThrowable, JValue};
use jni::refs::Global;
use jni::{Env, InitArgsBuilder, JNIVersion, JavaVM, jni_sig, jni_str};

use crate::natives;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// `FabricHost`, looked up once before Fabric starts. Afterwards the thread's context class loader is
/// Fabric's, and looking classes up by name goes through it.
static FABRIC_HOST: OnceLock<Global<JClass<'static>>> = OnceLock::new();

fn fabric_host() -> &'static Global<JClass<'static>> {
    FABRIC_HOST.get().expect("start_fabric was called")
}

/// Output of `./gradlew -p engine/java stage`.
pub fn stage_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../java/build/stage");
    assert!(dir.join("game.jar").exists(), "Java half is missing. Run: ./gradlew -p engine/java stage");
    dir
}

/// Starts the JVM that `JAVA_HOME` points to. There can be one per process, for its whole life.
pub fn start_jvm(classpath: &[PathBuf], options: &[String]) -> Result<JavaVM, Error> {
    let classpath = std::env::join_paths(classpath)?;
    let mut args = InitArgsBuilder::new()
        .version(JNIVersion::V1_8)
        .option(format!("-Djava.class.path={}", classpath.display()))
        // The engine keeps Ctrl+C and other signals.
        .option("-Xrs")
        .option("-Xmx512m")
        .option("--enable-native-access=ALL-UNNAMED");
    for option in options {
        args = args.option(option);
    }
    Ok(JavaVM::new(args.build()?)?)
}

/// A JVM with only Frost's façade, no mod loader.
pub fn start_plain(options: &[String]) -> Result<JavaVM, Error> {
    let vm = start_jvm(&[stage_dir().join("game.jar")], options)?;
    vm.attach_current_thread(|env| -> Result<(), Error> {
        let class = env.find_class(jni_str!("dev/frostclient/engine/alloy/EngineNative"))?;
        natives::register(env, &class)?;
        Ok(())
    })?;
    Ok(vm)
}

/// A JVM with the unmodified Fabric Loader and Mixin around the façade, and `mods` installed.
///
/// Returns after every mod's `main` entrypoint ran.
pub fn start_fabric(mods: &[PathBuf], run_dir: &Path) -> Result<JavaVM, Error> {
    let stage = stage_dir();
    let mut classpath = vec![stage.join("host.jar")];
    for entry in std::fs::read_dir(stage.join("loader"))? {
        classpath.push(entry?.path());
    }
    std::fs::create_dir_all(run_dir)?;
    let options = [
        format!("-Dfrost.game.jar={}", stage.join("game.jar").display()),
        format!("-Dfrost.run.dir={}", run_dir.display()),
        format!("-Dfabric.addMods={}", std::env::join_paths(mods)?.display()),
        "-Dfabric.noGui=true".into(),
        "-Dfabric.debug.throwDirectly=true".into(),
    ];
    let vm = start_jvm(&classpath, &options)?;
    vm.attach_current_thread(|env| -> Result<(), Error> {
        let class = env.find_class(jni_str!("dev/frostclient/engine/host/FabricHost"))?;
        let class = env.new_global_ref(class)?;
        let host = FABRIC_HOST.get_or_init(|| class);
        checked(env, |env| {
            env.call_static_method(host, jni_str!("boot"), jni_sig!("()V"), &[])?;
            Ok(())
        })?;
        let natives_class = load_game_class(env, "dev.frostclient.engine.alloy.EngineNative")?;
        natives::register(env, &natives_class)?;
        checked(env, |env| {
            env.call_static_method(host, jni_str!("initMods"), jni_sig!("()V"), &[])?;
            Ok(())
        })
    })?;
    Ok(vm)
}

/// Loads a class through Fabric's class loader, so Mixins apply. `find_class` would use the
/// application class loader and get a second, unmodified copy of the class.
pub fn load_game_class(env: &mut Env, name: &str) -> Result<Global<JClass<'static>>, Error> {
    checked(env, |env| {
        let name = env.new_string(name)?;
        let class = env
            .call_static_method(
                fabric_host(),
                jni_str!("loadGameClass"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
                &[JValue::Object(&name)],
            )?
            .l()?;
        let class = env.cast_local::<JClass>(class)?;
        env.new_global_ref(class)
    })
}

pub fn is_mod_loaded(env: &mut Env, id: &str) -> Result<bool, Error> {
    checked(env, |env| {
        let id = env.new_string(id)?;
        env.call_static_method(fabric_host(), jni_str!("isModLoaded"), jni_sig!("(Ljava/lang/String;)Z"), &[JValue::Object(&id)])?
            .z()
    })
}

/// Turns a pending Java exception into an error that names it and all its causes.
pub fn checked<'a, T>(env: &mut Env<'a>, call: impl FnOnce(&mut Env<'a>) -> jni::errors::Result<T>) -> Result<T, Error> {
    let error = match call(env) {
        Ok(value) => return Ok(value),
        Err(error) => error,
    };
    let Some(mut throwable) = env.exception_occurred() else {
        return Err(error.into());
    };
    env.exception_clear();
    let mut message = String::new();
    // Bounded, because a chain of causes may be circular.
    for _ in 0..16 {
        let text = env.call_method(&throwable, jni_str!("toString"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        let text = env.cast_local::<JString>(text)?;
        message += &text.try_to_string(env)?;
        let cause = env.call_method(&throwable, jni_str!("getCause"), jni_sig!("()Ljava/lang/Throwable;"), &[])?.l()?;
        if cause.is_null() {
            break;
        }
        throwable = env.cast_local::<JThrowable>(cause)?;
        message += "\n  caused by ";
    }
    Err(message.into())
}
