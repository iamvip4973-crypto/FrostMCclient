//! JNI exports for `dev.frostclient.nativebridge.FrostNative`.
//!
//! Function names follow the JNI mangling scheme:
//! `Java_<package with _>_<Class>_<method>`. Keep this file free of logic:
//! convert, call the module that does the work, convert back.

use std::fmt;

use jni::EnvUnowned;
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JDoubleArray, JLongArray, JString, ReleaseMode};
use jni::sys::{jboolean, jint, jlong};

use crate::sessions::{self, SessionError};
use crate::{core, telemetry};

/// `static native int abiVersion();`
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_abiVersion<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) -> jint {
    unowned_env
        .with_env(|_env| -> jni::errors::Result<jint> { Ok(core::ABI_VERSION) })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `static native String coreVersion();`
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_coreVersion<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) -> JString<'caller> {
    unowned_env
        .with_env(|env| JString::from_str(env, core::CORE_VERSION))
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `static native long fnv1a64(byte[] data);`
///
/// Uses a critical array section so the bytes are read in place instead of
/// copied. The hash is short and makes no JNI calls, which is what critical
/// sections require. The Java caller must not mutate `data` during the call.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_fnv1a64<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    data: JByteArray<'caller>,
) -> jlong {
    unowned_env
        .with_env(|env| -> jni::errors::Result<jlong> {
            // SAFETY: the array is only read, no other AutoElements exist for
            // it, and no JNI calls happen while the critical section is held.
            let elements = unsafe { data.get_elements_critical(env, ReleaseMode::NoCopyBack)? };
            // SAFETY: i8 and u8 have identical size and alignment.
            let bytes: &[u8] = unsafe {
                std::slice::from_raw_parts(elements.as_ptr().cast::<u8>(), elements.len())
            };
            // Reinterpret the u64 bits as a Java long (no numeric conversion).
            Ok(core::fnv1a64(bytes).cast_signed())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// Everything an analytics export can fail with. Becomes a Java `RuntimeException`.
#[derive(Debug)]
enum FfiError {
    Jni(jni::errors::Error),
    Session(SessionError),
    Telemetry(std::io::Error),
    Argument(&'static str),
}

impl fmt::Display for FfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Jni(error) => error.fmt(f),
            Self::Session(error) => error.fmt(f),
            Self::Telemetry(error) => write!(f, "could not read system counters: {error}"),
            Self::Argument(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for FfiError {}

impl From<jni::errors::Error> for FfiError {
    fn from(error: jni::errors::Error) -> Self {
        Self::Jni(error)
    }
}

impl From<SessionError> for FfiError {
    fn from(error: SessionError) -> Self {
        Self::Session(error)
    }
}

/// `static native long analyticsCreate(int capacity, long windowNanos);`
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_analyticsCreate<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    capacity: jint,
    window_nanos: jlong,
) -> jlong {
    unowned_env
        .with_env(|_env| -> Result<jlong, FfiError> {
            let capacity = usize::try_from(capacity)
                .map_err(|_| FfiError::Argument("capacity must not be negative"))?;
            Ok(sessions::create(capacity, window_nanos)?)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `static native void analyticsAdd(long handle, long[] frames, int count);`
///
/// Copies through a small stack buffer instead of a critical section: on Java 21 a critical
/// section can hold up a garbage collection, and with it the render thread.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_analyticsAdd<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    handle: jlong,
    frames: JLongArray<'caller>,
    count: jint,
) {
    unowned_env
        .with_env(|env| -> Result<(), FfiError> {
            let count = usize::try_from(count)
                .ok()
                .filter(|&count| frames.len(env).is_ok_and(|length| count <= length))
                .ok_or(FfiError::Argument("count does not fit the frame array"))?;
            let mut buffer = [0_i64; 512];
            let mut done = 0;
            while done < count {
                let part = &mut buffer[..(count - done).min(512)];
                // A Java array length always fits an i32, so `done` does too.
                frames.get_region(env, done as jint, part)?;
                sessions::add(handle, part)?;
                done += part.len();
            }
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

/// `static native void analyticsCompute(long handle, double[] out);`
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_analyticsCompute<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    handle: jlong,
    out: JDoubleArray<'caller>,
) {
    unowned_env
        .with_env(|env| -> Result<(), FfiError> {
            // set_region checks the length of `out`.
            Ok(out.set_region(env, 0, &sessions::compute(handle)?)?)
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

/// `static native void analyticsReset(long handle);`
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_analyticsReset<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    handle: jlong,
) {
    unowned_env
        .with_env(|_env| -> Result<(), FfiError> { Ok(sessions::reset(handle)?) })
        .resolve::<ThrowRuntimeExAndDefault>();
}

/// `static native void analyticsDestroy(long handle);`
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_analyticsDestroy<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    handle: jlong,
) {
    unowned_env
        .with_env(|_env| -> Result<(), FfiError> { Ok(sessions::destroy(handle)?) })
        .resolve::<ThrowRuntimeExAndDefault>();
}

/// `static native boolean telemetryRead(long[] out);` False: not supported on this platform.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_telemetryRead<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    out: JLongArray<'caller>,
) -> jboolean {
    unowned_env
        .with_env(|env| -> Result<jboolean, FfiError> {
            let Some(counters) = telemetry::read().map_err(FfiError::Telemetry)? else {
                return Ok(false);
            };
            out.set_region(env, 0, &counters)?;
            Ok(true)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `static native String cpuName();`
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_frostclient_nativebridge_FrostNative_cpuName<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) -> JString<'caller> {
    unowned_env
        .with_env(|env| JString::from_str(env, telemetry::cpu_name()))
        .resolve::<ThrowRuntimeExAndDefault>()
}
