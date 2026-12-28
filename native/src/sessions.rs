//! Owns the native state that Java refers to with a handle.
//!
//! A handle is a slot number plus a generation, **not** a pointer. A wrong, closed or
//! invented handle is an error and can never reach freed memory, so this needs no `unsafe`.
//! The number of sessions is fixed, so a Java-side leak cannot grow without limit.

use std::fmt;
use std::sync::{Mutex, PoisonError};

use crate::analytics::{AnalyticsError, FIELD_COUNT, FrameWindow};

pub const MAX_SESSIONS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionError {
    InvalidHandle,
    TooMany,
    /// A call panicked earlier while it held the lock. The state may be half changed, so
    /// everything except closing is refused and Java switches to its own implementation.
    Broken,
    Analytics(AnalyticsError),
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHandle => write!(f, "invalid or closed analytics handle"),
            Self::TooMany => write!(f, "more than {MAX_SESSIONS} analytics sessions"),
            Self::Broken => write!(f, "analytics unavailable after an earlier panic"),
            Self::Analytics(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<AnalyticsError> for SessionError {
    fn from(error: AnalyticsError) -> Self {
        Self::Analytics(error)
    }
}

struct Slot {
    handle: i64,
    window: FrameWindow,
}

struct Registry {
    slots: [Option<Slot>; MAX_SESSIONS],
    generation: i64,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    slots: [const { None }; MAX_SESSIONS],
    generation: 0,
});

/// Creates a window and returns its handle, which is never 0.
pub fn create(capacity: usize, window_nanos: i64) -> Result<i64, SessionError> {
    // Allocate before taking the lock.
    let window = FrameWindow::new(capacity, window_nanos)?;
    let mut registry = REGISTRY.lock().map_err(|_| SessionError::Broken)?;
    let index = registry
        .slots
        .iter()
        .position(Option::is_none)
        .ok_or(SessionError::TooMany)?;
    registry.generation += 1;
    let handle = registry.generation * MAX_SESSIONS as i64 + index as i64;
    registry.slots[index] = Some(Slot { handle, window });
    Ok(handle)
}

fn index_of(registry: &Registry, handle: i64) -> Result<usize, SessionError> {
    registry
        .slots
        .iter()
        .position(|slot| slot.as_ref().is_some_and(|slot| slot.handle == handle))
        .ok_or(SessionError::InvalidHandle)
}

fn with<T>(
    handle: i64,
    action: impl FnOnce(&mut FrameWindow) -> Result<T, AnalyticsError>,
) -> Result<T, SessionError> {
    let mut registry = REGISTRY.lock().map_err(|_| SessionError::Broken)?;
    let index = index_of(&registry, handle)?;
    let slot = registry.slots[index]
        .as_mut()
        .ok_or(SessionError::InvalidHandle)?;
    Ok(action(&mut slot.window)?)
}

pub fn add(handle: i64, frames: &[i64]) -> Result<(), SessionError> {
    with(handle, |window| window.add(frames))
}

pub fn compute(handle: i64) -> Result<[f64; FIELD_COUNT], SessionError> {
    with(handle, |window| Ok(window.compute()))
}

pub fn reset(handle: i64) -> Result<(), SessionError> {
    with(handle, |window| {
        window.reset();
        Ok(())
    })
}

/// Frees a session. Works after a panic too, so memory is always given back.
pub fn destroy(handle: i64) -> Result<(), SessionError> {
    let mut registry = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);
    let index = index_of(&registry, handle)?;
    registry.slots[index] = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test, because the registry is shared by the whole process.
    #[test]
    fn handles_are_checked_and_sessions_are_limited() {
        let first = create(16, 1000).unwrap();
        add(first, &[1, 2, 3]).unwrap();
        assert!((compute(first).unwrap()[1] - 6.0).abs() < f64::EPSILON);
        destroy(first).unwrap();

        // The slot is used again, but the old handle stays invalid.
        let second = create(16, 1000).unwrap();
        assert_ne!(first, second);
        for handle in [first, 0, -1, i64::MIN, i64::MAX] {
            assert_eq!(add(handle, &[1]), Err(SessionError::InvalidHandle));
            assert_eq!(compute(handle), Err(SessionError::InvalidHandle));
            assert_eq!(reset(handle), Err(SessionError::InvalidHandle));
            assert_eq!(destroy(handle), Err(SessionError::InvalidHandle));
        }

        let mut open = vec![second];
        while open.len() < MAX_SESSIONS {
            open.push(create(16, 1000).unwrap());
        }
        assert_eq!(create(16, 1000), Err(SessionError::TooMany));

        // Use from many threads at once.
        std::thread::scope(|scope| {
            for &handle in &open {
                scope.spawn(move || {
                    for _ in 0..1000 {
                        add(handle, &[1]).unwrap();
                    }
                });
            }
        });
        for handle in open {
            assert!((compute(handle).unwrap()[0] - 16.0).abs() < f64::EPSILON);
            destroy(handle).unwrap();
        }
    }
}
