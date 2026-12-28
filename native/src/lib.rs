//! Frost Client native core.
//!
//! This crate is loaded by the Java client through JNI (see
//! `src/main/java/dev/frostclient/nativebridge`). It is split in two layers:
//!
//! * Plain Rust with no JNI types, unit tested with `cargo test` without a JVM:
//!   [`core`] (versions, probe), [`analytics`] (frame time statistics), [`sessions`]
//!   (native state behind handles) and [`telemetry`] (CPU and memory counters).
//! * [`ffi`] - thin `extern "system"` JNI exports that convert arguments, call the
//!   modules above and convert results back. No logic beyond that.
//!
//! The library starts no threads: Java decides when and where work runs (ADR-0024).
//!
//! Rules for anything added here (also in AGENTS.md):
//! * Every export must go through `EnvUnowned::with_env`, which catches panics
//!   so they never unwind into the JVM.
//! * Every export needs a Java fallback with identical results in
//!   `JavaFallbackCore`, and a parity test.
//! * Changing an export's name or signature means bumping [`core::ABI_VERSION`]
//!   and `FrostNative.EXPECTED_ABI_VERSION` together.

pub mod analytics;
pub mod core;
mod ffi;
pub mod sessions;
pub mod telemetry;
