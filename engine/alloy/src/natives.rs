//! Implementations of `dev.frostclient.engine.alloy.EngineNative`.

use std::ffi::c_void;

use frost_core_poc::Command;
use frost_core_poc::world::EntityHandle;
use jni::errors::{Error, Result, ThrowRuntimeExAndDefault};
use jni::objects::{JByteBuffer, JClass, JDoubleArray, JIntArray};
use jni::strings::JNIStr;
use jni::sys::{jdouble, jint, jlong};
use jni::{Env, EnvUnowned, NativeMethod, jni_str};

use crate::{dispatch, engine, snapshot};

/// Binds every native method to `class`, which may come from any class loader.
pub fn register(env: &mut Env, class: &JClass) -> Result<()> {
    let method = |name: &'static JNIStr, sig: &'static JNIStr, function: *mut c_void| {
        // SAFETY: each pair below matches the declaration in EngineNative.java, and every
        // method is static, so the second parameter is a class.
        unsafe { NativeMethod::from_raw_parts(name, sig, function) }
    };
    #[rustfmt::skip] // One line per method reads as a table.
    let methods = [
        method(jni_str!("nop"), jni_str!("(I)I"), nop as *mut c_void),
        method(jni_str!("tickCount"), jni_str!("()J"), tick_count as *mut c_void),
        method(jni_str!("getBlock"), jni_str!("(III)I"), get_block as *mut c_void),
        method(jni_str!("getBlocks"), jni_str!("(IIIIII[I)V"), get_blocks as *mut c_void),
        method(jni_str!("submitSetBlock"), jni_str!("(IIII)V"), submit_set_block as *mut c_void),
        method(jni_str!("askBeforeBlocks"), jni_str!("()V"), ask_before_blocks as *mut c_void),
        method(jni_str!("entityState"), jni_str!("(J[D)V"), entity_state as *mut c_void),
        method(jni_str!("submitPush"), jni_str!("(JDDD)V"), submit_push as *mut c_void),
        method(jni_str!("blockSnapshot"), jni_str!("()Ljava/nio/ByteBuffer;"), block_snapshot as *mut c_void),
        method(jni_str!("panicForTest"), jni_str!("()V"), panic_for_test as *mut c_void),
    ];
    // SAFETY: as above.
    unsafe { env.register_native_methods(class, &methods) }
}

fn throw(env: &mut Env, class: &'static JNIStr, message: &'static JNIStr) -> Error {
    match env.throw_new(class, message) {
        Ok(()) => Error::JavaException,
        Err(error) => error,
    }
}

fn outside(env: &mut Env) -> Error {
    throw(env, jni_str!("java/lang/IndexOutOfBoundsException"), jni_str!("Position outside the world"))
}

extern "system" fn nop<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, value: jint) -> jint {
    env.with_env(|_| -> Result<_> { Ok(value) }).resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn tick_count<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>) -> jlong {
    env.with_env(|_| -> Result<_> { Ok(engine().tick_count().cast_signed()) }).resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn get_block<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, x: jint, y: jint, z: jint) -> jint {
    env.with_env(|env| -> Result<_> {
        let block = engine().world.block([x, y, z]);
        block.map(jint::from).ok_or_else(|| outside(env))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[allow(clippy::too_many_arguments)] // The signature is Java's.
extern "system" fn get_blocks<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    x: jint,
    y: jint,
    z: jint,
    size_x: jint,
    size_y: jint,
    size_z: jint,
    out: JIntArray<'a>,
) {
    env.with_env(|env| -> Result<_> {
        let blocks: Option<Vec<jint>> = {
            let engine = engine();
            let span = |from: jint, size: jint| from..from.saturating_add(size);
            span(y, size_y)
                .flat_map(|y| span(z, size_z).map(move |z| (y, z)))
                .flat_map(|(y, z)| span(x, size_x).map(move |x| [x, y, z]))
                .map(|pos| engine.world.block(pos).map(jint::from))
                .collect()
        };
        let blocks = blocks.ok_or_else(|| outside(env))?;
        // Throws ArrayIndexOutOfBoundsException if `out` is too small.
        out.set_region(env, 0, &blocks)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn submit_set_block<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, x: jint, y: jint, z: jint, id: jint) {
    env.with_env(|env| -> Result<_> {
        let id = u16::try_from(id)
            .map_err(|_| throw(env, jni_str!("java/lang/IllegalArgumentException"), jni_str!("Block id out of range")))?;
        engine().submit(Command::SetBlock { pos: [x, y, z], id });
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn ask_before_blocks<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>) {
    env.with_env(|_| -> Result<_> {
        dispatch::ask_before_blocks();
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn entity_state<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, handle: jlong, out: JDoubleArray<'a>) {
    env.with_env(|env| -> Result<_> {
        let entity = engine().world.entity(EntityHandle::from_bits(handle.cast_unsigned())).copied();
        let e = entity
            .ok_or_else(|| throw(env, jni_str!("java/lang/IllegalStateException"), jni_str!("The entity no longer exists")))?;
        let ([x, y, z], [vx, vy, vz]) = (e.position, e.velocity);
        let on_ground = f64::from(u8::from(e.on_ground));
        out.set_region(env, 0, &[x, y, z, vx, vy, vz, on_ground])
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn submit_push<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, handle: jlong, x: jdouble, y: jdouble, z: jdouble) {
    env.with_env(|_| -> Result<_> {
        engine().submit(Command::Push { entity: EntityHandle::from_bits(handle.cast_unsigned()), velocity: [x, y, z] });
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn block_snapshot<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>) -> JByteBuffer<'a> {
    env.with_env(|env| {
        // SAFETY: the memory is a static of exactly this size.
        unsafe { env.new_direct_byte_buffer(snapshot::address(), snapshot::BYTES) }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn panic_for_test<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>) {
    env.with_env(|_| -> Result<()> { panic!("panic in Rust") }).resolve::<ThrowRuntimeExAndDefault>()
}
