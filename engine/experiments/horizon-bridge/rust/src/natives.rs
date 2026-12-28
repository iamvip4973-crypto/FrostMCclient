//! The native methods of Frost's Java façade, answered from Horizon's world instead of the N0 core.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use jni::errors::{Error, Result, ThrowRuntimeExAndDefault};
use jni::objects::{JByteBuffer, JClass, JObject, JString};
use jni::strings::JNIStr;
use jni::sys::{jint, jlong};
use jni::{Env, EnvUnowned, NativeMethod, jni_str};
use mod_api::{LevelRef, ServerHost};

use crate::blocks::Blocks;

/// 24 sections of 16x16x16 blocks, the overworld's height.
pub const SHARED_BLOCKS: usize = 24 * 4096;

pub struct Request {
    pub pos: [i32; 3],
    pub id: u16,
}

/// Everything the server thread shares with Java. Java runs only on that thread.
pub struct State {
    pub blocks: Blocks,
    pub requests: Vec<Request>,
    pub ticks: u64,
    /// One chunk column, y then z then x, bottom section first. Never reallocated.
    pub shared: Box<[u16]>,
}

thread_local! {
    pub static STATE: RefCell<State> = RefCell::new(State {
        blocks: Blocks::default(),
        requests: Vec::new(),
        ticks: 0,
        shared: vec![0; SHARED_BLOCKS].into(),
    });
    static HOST: Cell<Option<(*const (dyn ServerHost + 'static), LevelRef)>> = const { Cell::new(None) };
}

/// Lets native methods read `level` through `host` while `call` runs, on this thread only.
pub fn with_host<R>(host: &dyn ServerHost, level: LevelRef, call: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            HOST.set(None);
        }
    }
    // SAFETY: only the lifetime changes. `Reset` clears the pointer before `host` ends, also when
    // `call` panics, and the thread-local keeps it on this thread.
    let host: *const (dyn ServerHost + 'static) = unsafe { std::mem::transmute(host) };
    HOST.set(Some((host, level)));
    let _reset = Reset;
    call()
}

/// `None` outside the world, in a chunk that is not loaded, or when Java calls at a wrong time.
fn block(pos: [i32; 3]) -> Option<u16> {
    let (host, level) = HOST.get()?;
    // SAFETY: `with_host` keeps the host borrowed for as long as the pointer is set.
    let host = unsafe { &*host };
    let state = level.block_state(host, pos)?;
    STATE.with_borrow_mut(|s| s.blocks.id_of_state(host, state))
}

fn throw(env: &mut Env, class: &'static JNIStr, message: &'static JNIStr) -> Error {
    match env.throw_new(class, message) {
        Ok(()) => Error::JavaException,
        Err(error) => error,
    }
}

/// Points `EngineNative` at Horizon. The methods left out keep the N0 core's version.
pub fn register(env: &mut Env, engine: &JClass, probe: &JClass) -> Result<()> {
    let method = |name: &'static JNIStr, sig: &'static JNIStr, function: *mut c_void| {
        // SAFETY: each pair matches its static Java declaration.
        unsafe { NativeMethod::from_raw_parts(name, sig, function) }
    };
    #[rustfmt::skip] // One line per method reads as a table.
    let methods = [
        method(jni_str!("tickCount"), jni_str!("()J"), tick_count as *mut c_void),
        method(jni_str!("getBlock"), jni_str!("(III)I"), get_block as *mut c_void),
        method(jni_str!("submitSetBlock"), jni_str!("(IIII)V"), submit_set_block as *mut c_void),
        method(jni_str!("blockSnapshot"), jni_str!("()Ljava/nio/ByteBuffer;"), block_snapshot as *mut c_void),
    ];
    // SAFETY: as above.
    unsafe { env.register_native_methods(engine, &methods)? };
    let name = method(
        jni_str!("blockName"),
        jni_str!("(I)Ljava/lang/String;"),
        block_name as *mut c_void,
    );
    // SAFETY: as above.
    unsafe { env.register_native_methods(probe, &[name]) }
}

extern "system" fn tick_count<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>) -> jlong {
    env.with_env(|_| -> Result<_> { Ok(STATE.with_borrow(|s| s.ticks).cast_signed()) })
        .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn get_block<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    x: jint,
    y: jint,
    z: jint,
) -> jint {
    env.with_env(|env| -> Result<_> {
        block([x, y, z]).map(jint::from).ok_or_else(|| {
            throw(
                env,
                jni_str!("java/lang/IndexOutOfBoundsException"),
                jni_str!("Outside the loaded world, or not called from an event"),
            )
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// Only queues. `Probe` checks the request against the world before it asks Horizon to do it.
extern "system" fn submit_set_block<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    x: jint,
    y: jint,
    z: jint,
    id: jint,
) {
    env.with_env(|env| -> Result<_> {
        let id = u16::try_from(id).map_err(|_| {
            throw(
                env,
                jni_str!("java/lang/IllegalArgumentException"),
                jni_str!("Block id out of range"),
            )
        })?;
        let request = Request { pos: [x, y, z], id };
        STATE.with_borrow_mut(|s| s.requests.push(request));
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn block_snapshot<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>) -> JByteBuffer<'a> {
    env.with_env(|env| {
        let address = STATE.with_borrow_mut(|s| s.shared.as_mut_ptr());
        // SAFETY: the box lives as long as the server thread, the only thread that runs Java.
        unsafe { env.new_direct_byte_buffer(address.cast(), SHARED_BLOCKS * 2) }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn block_name<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, id: jint) -> JString<'a> {
    env.with_env(|env| -> Result<_> {
        let name = u16::try_from(id)
            .ok()
            .and_then(|id| STATE.with_borrow(|s| s.blocks.name(id).map(str::to_owned)));
        match name {
            Some(name) => env.new_string(name),
            None => env.cast_local::<JString>(JObject::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
