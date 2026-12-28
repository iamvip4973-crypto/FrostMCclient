//! A copy of all block ids in memory that Java reads without calling Rust.

use std::cell::UnsafeCell;

use frost_core_poc::world::{VOLUME, World};

struct Shared(UnsafeCell<[u16; VOLUME]>);

// SAFETY: written by `publish` and read by Java, both only on the engine thread.
unsafe impl Sync for Shared {}

static BLOCKS: Shared = Shared(UnsafeCell::new([0; VOLUME]));

pub const BYTES: usize = VOLUME * 2;

/// Valid for the life of the process.
pub fn address() -> *mut u8 {
    BLOCKS.0.get().cast()
}

/// Copies the world for Java.
///
/// # Safety
///
/// Call on the engine thread only, and not while Java code on another thread reads the memory.
// shortcut: one buffer for the engine thread, use two and swap them when other threads read.
pub unsafe fn publish(world: &World) {
    // SAFETY: the caller guarantees that nobody else touches the buffer now.
    unsafe { (*BLOCKS.0.get()).copy_from_slice(world.blocks()) };
}
