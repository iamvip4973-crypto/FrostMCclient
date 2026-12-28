//! Experiments 2 to 5, in one JVM without a mod loader. A process can hold only one JVM and this
//! crate has one engine, so the tests take turns.

use std::sync::{Mutex, OnceLock, PoisonError};

use frost_alloy::dispatch::Dispatcher;
use frost_alloy::engine;
use frost_alloy::host::{self, Error, checked};
use frost_core_poc::{Command, Engine};
use jni::objects::{JString, JValue, JValueOwned};
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::{Env, JavaVM, jni_sig, jni_str};

/// Runs one test on a fresh engine and the shared JVM.
fn with_java(test: impl FnOnce(&mut Env) -> Result<(), Error>) {
    static TURN: Mutex<()> = Mutex::new(());
    static VM: OnceLock<JavaVM> = OnceLock::new();
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    *engine() = Engine::default();
    // -Xcheck:jni makes the JVM report wrong use of JNI.
    let vm = VM.get_or_init(|| host::start_plain(&["-Xcheck:jni".into()]).expect("JVM starts"));
    vm.attach_current_thread(test).expect("no Java exception");
}

/// Calls a static method of `AlloySelfTest`.
fn java<'a>(env: &mut Env<'a>, name: &JNIStr, sig: MethodSignature, args: &[JValue]) -> Result<JValueOwned<'a>, Error> {
    let class = env.find_class(jni_str!("dev/frostclient/engine/alloy/AlloySelfTest"))?;
    checked(env, |env| env.call_static_method(&class, name, &sig, args))
}

fn dispatcher(env: &mut Env) -> Result<Dispatcher, Error> {
    let class = env.find_class(jni_str!("dev/frostclient/engine/alloy/EventDispatcher"))?;
    let class = env.new_global_ref(class)?;
    Ok(Dispatcher::new(env, class)?)
}

// Experiment 2: an embedded JVM and Rust call each other.

#[test]
fn e2_rust_calls_java_which_calls_rust() {
    with_java(|env| {
        let result = java(env, jni_str!("roundTrip"), jni_sig!("(I)I"), &[20.into()])?;
        assert_eq!(result.i()?, 42);
        Ok(())
    });
}

#[test]
fn e2_java_exception_becomes_a_rust_error() {
    with_java(|env| {
        let error = java(env, jni_str!("throwForTest"), jni_sig!("()V"), &[]).unwrap_err();
        assert_eq!(error.to_string(), "java.lang.IllegalStateException: thrown in Java");
        assert!(!env.exception_check());
        Ok(())
    });
}

#[test]
fn e2_rust_panic_becomes_a_java_exception() {
    with_java(|env| {
        let sig = jni_sig!("()Ljava/lang/String;");
        let message = java(env, jni_str!("catchPanic"), sig, &[])?.l()?;
        let message = env.cast_local::<JString>(message)?.try_to_string(env)?;
        assert!(message.contains("panic in Rust"), "{message}");
        Ok(())
    });
}

// Experiment 3: a Java façade over state that Rust owns.

#[test]
fn e3_facade_reads_the_rust_world() {
    with_java(|env| {
        let read = |env: &mut Env, x: i32| -> Result<i32, Error> {
            let args = [x.into(), 2.into(), 3.into()];
            Ok(java(env, jni_str!("readBlock"), jni_sig!("(III)I"), &args)?.i()?)
        };
        assert_eq!(read(env, 1)?, 0);
        engine().submit(Command::SetBlock { pos: [1, 2, 3], id: 65535 });
        engine().tick();
        assert_eq!(read(env, 1)?, 65535);
        let error = read(env, 32).unwrap_err().to_string();
        assert!(error.contains("IndexOutOfBoundsException"), "{error}");
        Ok(())
    });
}

#[test]
fn e3_handle_of_a_removed_entity_throws_in_java() {
    with_java(|env| {
        let entity = engine().world.spawn([4.0, 20.0, 4.0]);
        let y = |env: &mut Env| -> Result<f64, Error> {
            let handle = entity.to_bits().cast_signed();
            Ok(java(env, jni_str!("entityY"), jni_sig!("(J)D"), &[handle.into()])?.d()?)
        };
        assert_eq!(y(env)?, 20.0);
        engine().world.remove(entity);
        // The slot is reused, the old handle must not see the new entity.
        engine().world.spawn([4.0, 10.0, 4.0]);
        let error = y(env).unwrap_err().to_string();
        assert!(error.contains("IllegalStateException"), "{error}");
        Ok(())
    });
}

// Experiment 4: a Java API call becomes a native operation, decided by the engine.

#[test]
fn e4_java_set_block_is_applied_by_the_next_tick() {
    with_java(|env| {
        let args = [1.into(), 1.into(), 1.into(), 9.into()];
        java(env, jni_str!("setBlock"), jni_sig!("(IIII)V"), &args)?;
        assert_eq!(engine().world.block([1, 1, 1]), Some(0));
        engine().tick();
        assert_eq!(engine().world.block([1, 1, 1]), Some(9));
        Ok(())
    });
}

#[test]
fn e4_engine_rejects_an_invalid_request() {
    with_java(|env| {
        let args = [99.into(), 1.into(), 1.into(), 9.into()];
        java(env, jni_str!("setBlock"), jni_sig!("(IIII)V"), &args)?;
        engine().tick();
        assert_eq!(engine().rejected_commands(), 1);
        Ok(())
    });
}

#[test]
fn e4_java_push_moves_a_rust_entity() {
    with_java(|env| {
        let entity = engine().world.spawn([4.0, 20.0, 4.0]);
        let args = [entity.to_bits().cast_signed().into(), 1.0.into()];
        java(env, jni_str!("pushEntity"), jni_sig!("(JD)V"), &args)?;
        engine().tick();
        let y = engine().world.entity(entity).expect("alive").position[1];
        assert!(y > 20.5, "{y}");
        Ok(())
    });
}

// Experiment 5: a native event becomes a Java event.

#[test]
fn e5_native_event_reaches_java_and_a_broken_listener_stays_alone() {
    with_java(|env| {
        let dispatcher = dispatcher(env)?;
        let args = [7.into(), 8.into()];
        java(env, jni_str!("registerListeners"), jni_sig!("(II)V"), &args)?;
        // Nothing in Java asked for these. Both travel in one crossing.
        for x in [1, 2] {
            engine().submit(Command::SetBlock { pos: [x, 1, 1], id: 7 });
        }
        dispatcher.tick(env)?;
        assert_eq!(engine().world.block([1, 2, 1]), Some(0), "not yet applied");
        dispatcher.tick(env)?;
        assert_eq!(engine().world.block([1, 2, 1]), Some(8));
        assert_eq!(engine().world.block([2, 2, 1]), Some(8));
        // Two changes by Rust and the two that answered them.
        let failures = java(env, jni_str!("listenerFailures"), jni_sig!("()I"), &[])?;
        assert_eq!(failures.i()?, 4);
        Ok(())
    });
}

// Frost Hooks from Java: asked before a change, in one crossing for all of them.

#[test]
fn java_hooks_change_and_stop_what_the_engine_does() {
    with_java(|env| {
        let dispatcher = dispatcher(env)?;
        java(env, jni_str!("registerHooks"), jni_sig!("()V"), &[])?;
        for (y, id) in [(0, 5), (1, 5), (2, 9)] {
            engine().submit(Command::SetBlock { pos: [20, y, 20], id });
        }
        dispatcher.tick(env)?;
        assert_eq!([0, 1, 2].map(|y| engine().world.block([20, y, 20])), [Some(0), Some(6), Some(9)]);
        // Not asked about the one at the ground, because it was stopped before.
        assert_eq!(java(env, jni_str!("hookFailures"), jni_sig!("()I"), &[])?.i()?, 2);
        Ok(())
    });
}
