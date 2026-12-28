//! N0 proof of concept: the Rust engine creates a JVM and stays in charge of it.
//!
//! Rust owns the process, the loop and the state. Java is called at points the engine chooses and
//! asks for changes through [`natives`]. The engine lock is never held while Java runs, because
//! Java calls back in.

pub mod dispatch;
pub mod host;
pub mod natives;
pub mod snapshot;

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use frost_core_poc::Engine;

/// The one engine of this process.
// shortcut: a global, because native methods carry no context; make it a checked handle like
// native/src/sessions.rs if a process ever needs two engines.
static ENGINE: LazyLock<Mutex<Engine>> = LazyLock::new(Mutex::default);

pub fn engine() -> MutexGuard<'static, Engine> {
    // A panic while the lock was held already reached Java as an exception.
    ENGINE.lock().unwrap_or_else(PoisonError::into_inner)
}
