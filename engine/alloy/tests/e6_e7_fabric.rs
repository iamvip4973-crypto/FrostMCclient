//! Experiments 6 and 7: the unmodified Fabric Loader and Mixin inside the JVM of the Rust engine.
//!
//! The mod is our own and uses Frost's façade. This is NOT evidence that published Fabric mods
//! work; `e6_fabric_api_needs_minecraft.rs` shows that they do not.

use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};

use frost_alloy::dispatch::Dispatcher;
use frost_alloy::engine;
use frost_alloy::host::{self, Error, checked, load_game_class};
use frost_core_poc::{Command, Engine};
use jni::{Env, JavaVM, jni_sig, jni_str};

struct Game {
    vm: JavaVM,
    /// What the mod's initializer placed at 1, 1, 1.
    placed_by_mod: Option<u16>,
}

fn with_mod(test: impl FnOnce(&mut Env, &Game) -> Result<(), Error>) {
    static TURN: Mutex<()> = Mutex::new(());
    static GAME: OnceLock<Game> = OnceLock::new();
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let game = GAME.get_or_init(|| {
        let run_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e6_e7");
        let mods = [host::stage_dir().join("testmod.jar")];
        let vm = host::start_fabric(&mods, &run_dir).expect("Fabric starts with the test mod");
        engine().tick();
        let placed_by_mod = engine().world.block([1, 1, 1]);
        Game { vm, placed_by_mod }
    });
    *engine() = Engine::default();
    game.vm.attach_current_thread(|env| test(env, game)).expect("no Java exception");
}

fn set_block(env: &mut Env, x: i32, id: i32) -> Result<(), Error> {
    let class = load_game_class(env, "dev.frostclient.engine.alloy.AlloySelfTest")?;
    let args = [x.into(), 1.into(), 1.into(), id.into()];
    checked(env, |env| {
        env.call_static_method(&class, jni_str!("setBlock"), jni_sig!("(IIII)V"), &args)?;
        Ok(())
    })
}

#[test]
fn e6_mod_is_found_and_initialised() {
    with_mod(|env, game| {
        assert!(host::is_mod_loaded(env, "frost-testmod")?);
        assert!(!host::is_mod_loaded(env, "minecraft")?);
        assert_eq!(game.placed_by_mod, Some(42));
        Ok(())
    });
}

#[test]
fn e6_mod_answers_a_native_event() {
    with_mod(|env, _| {
        let class = load_game_class(env, "dev.frostclient.engine.alloy.EventDispatcher")?;
        let dispatcher = Dispatcher::new(env, class)?;
        engine().submit(Command::SetBlock { pos: [5, 5, 5], id: 50 });
        dispatcher.tick(env)?;
        dispatcher.tick(env)?;
        assert_eq!(engine().world.block([5, 6, 5]), Some(51));
        Ok(())
    });
}

#[test]
fn e7_mixin_cancels_a_call_and_changes_an_argument() {
    with_mod(|env, _| {
        set_block(env, 1, 7)?;
        set_block(env, 2, 666)?;
        set_block(env, 3, 100)?;
        engine().tick();
        let ids = [1, 2, 3].map(|x| engine().world.block([x, 1, 1]).expect("inside"));
        assert_eq!(ids, [7, 0, 101]);
        Ok(())
    });
}

#[test]
fn e7_mixin_changes_a_result() {
    with_mod(|env, _| {
        set_block(env, 1, 200)?;
        engine().tick();
        let class = load_game_class(env, "dev.frostclient.engine.alloy.AlloySelfTest")?;
        let args = [1.into(), 1.into(), 1.into()];
        let seen = checked(env, |env| env.call_static_method(&class, jni_str!("readBlock"), jni_sig!("(III)I"), &args)?.i())?;
        assert_eq!(seen, 201);
        // Only Java is told something else. The engine's state is unchanged.
        assert_eq!(engine().world.block([1, 1, 1]), Some(200));
        Ok(())
    });
}

#[test]
fn e7_mixin_redirects_a_call_inside_a_body() {
    with_mod(|env, _| {
        let class = load_game_class(env, "dev.frostclient.engine.alloy.AlloySelfTest")?;
        let args = [4.into(), 4.into(), 2.into(), 30.into()];
        checked(env, |env| {
            env.call_static_method(&class, jni_str!("fillColumn"), jni_sig!("(IIII)V"), &args)?;
            Ok(())
        })?;
        engine().tick();
        let column = [0, 1, 2, 3].map(|y| engine().world.block([4, y, 4]).expect("inside"));
        assert_eq!(column, [31, 31, 31, 0]);
        Ok(())
    });
}

/// The limit that matters most: a Mixin only sees calls that go through Java. What the engine does
/// itself never passes the façade, so the "cancelled" id 666 appears in the world.
#[test]
fn e7_limit_mixin_does_not_see_what_the_engine_does() {
    with_mod(|_, _| {
        engine().submit(Command::SetBlock { pos: [2, 1, 1], id: 666 });
        engine().tick();
        assert_eq!(engine().world.block([2, 1, 1]), Some(666));
        Ok(())
    });
}
