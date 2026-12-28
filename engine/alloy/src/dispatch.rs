//! Native events to Java events.

use std::sync::atomic::{AtomicBool, Ordering};

use frost_core_poc::{Command, Event};
use jni::objects::{JClass, JStaticMethodID};
use jni::refs::Global;
use jni::signature::{Primitive, ReturnType};
use jni::sys::{jint, jvalue};
use jni::{Env, jni_sig, jni_str};

use crate::{engine, snapshot};

/// Ints per event, equal to `EventDispatcher.STRIDE`.
const STRIDE: usize = 5;

/// Ints per change that is still to come, equal to `EventDispatcher.WAITING_STRIDE`.
const WAITING_STRIDE: usize = 4;

/// Whether anybody in Java wants to be asked before blocks change.
static ASK: AtomicBool = AtomicBool::new(false);

pub(crate) fn ask_before_blocks() {
    ASK.store(true, Ordering::Release);
}

/// Cached references to `EventDispatcher`.
pub struct Dispatcher {
    class: Global<JClass<'static>>,
    batch: JStaticMethodID,
    single: JStaticMethodID,
    waiting: JStaticMethodID,
}

impl Dispatcher {
    /// `class` is `EventDispatcher` from the class loader that the mods use.
    pub fn new(env: &mut Env, class: Global<JClass<'static>>) -> jni::errors::Result<Self> {
        let batch = env.get_static_method_id(&class, jni_str!("blocksChanged"), jni_sig!("([II)V"))?;
        let single = env.get_static_method_id(&class, jni_str!("blockChanged"), jni_sig!("(IIIII)V"))?;
        let waiting = env.get_static_method_id(&class, jni_str!("blocksChanging"), jni_sig!("([I)V"))?;
        Ok(Self { class, batch, single, waiting })
    }

    /// Runs one engine tick, then tells Java what happened. Changes that listeners ask for are
    /// applied in the next tick.
    pub fn tick(&self, env: &mut Env) -> jni::errors::Result<()> {
        if ASK.load(Ordering::Acquire) {
            self.ask(env)?;
        }
        let events = {
            let mut engine = engine();
            engine.tick();
            // SAFETY: this is the engine thread, and Java does not run during the lock.
            unsafe { snapshot::publish(&engine.world) };
            engine.take_events()
        };
        self.send_batch(env, &events)
    }

    /// Java mods may change or stop what the next tick would do to blocks. The engine is not locked while they decide:
    /// what they ask for meanwhile is checked in the next tick.
    fn ask(&self, env: &mut Env) -> jni::errors::Result<()> {
        let mut changes: Vec<jint> = Vec::new();
        for command in engine().waiting_blocks() {
            if let Command::SetBlock { pos: [x, y, z], id } = *command {
                changes.extend([x, y, z, id.into()]);
            }
        }
        if changes.is_empty() {
            return Ok(());
        }
        env.with_local_frame(4, |env| {
            let array = env.new_int_array(changes.len())?;
            array.set_region(env, 0, &changes)?;
            // SAFETY: the id belongs to this class and its signature is ([I)V.
            unsafe { self.call(env, self.waiting, &[jvalue { l: array.as_raw() }])? };
            array.get_region(env, 0, &mut changes)
        })?;
        let mut engine = engine();
        // New ones are behind the ones that Java has seen.
        let mut wanted = changes.as_chunks::<WAITING_STRIDE>().0.iter().map(|c| u16::try_from(c[3]).ok());
        for (command, wanted) in engine.waiting_blocks().zip(wanted.clone()) {
            if let (Command::SetBlock { id, .. }, Some(wanted)) = (command, wanted) {
                *id = wanted;
            }
        }
        engine.keep_waiting_blocks(|_, _| wanted.next().is_none_or(|w| w.is_some()));
        Ok(())
    }

    /// One crossing for all events.
    pub fn send_batch(&self, env: &mut Env, events: &[Event]) -> jni::errors::Result<()> {
        let ints: Vec<jint> = events.iter().filter_map(encode).flatten().collect();
        if ints.is_empty() {
            return Ok(());
        }
        // The frame frees the array at once: this thread never returns to Java, so local
        // references would otherwise pile up for the life of the game.
        env.with_local_frame(4, |env| {
            let array = env.new_int_array(ints.len())?;
            array.set_region(env, 0, &ints)?;
            let args = [jvalue { l: array.as_raw() }, jvalue { i: (ints.len() / STRIDE) as jint }];
            // SAFETY: the id belongs to this class and its signature is ([II)V.
            unsafe { self.call(env, self.batch, &args) }
        })
    }

    /// One crossing per event. Exists to be measured against [`Self::send_batch`].
    pub fn send_each(&self, env: &mut Env, events: &[Event]) -> jni::errors::Result<()> {
        for ints in events.iter().filter_map(encode) {
            // SAFETY: the id belongs to this class and its signature is (IIIII)V.
            unsafe { self.call(env, self.single, &ints.map(|i| jvalue { i }))? };
        }
        Ok(())
    }

    unsafe fn call(&self, env: &mut Env, method: JStaticMethodID, args: &[jvalue]) -> jni::errors::Result<()> {
        // SAFETY: passed on to the caller.
        unsafe {
            env.call_static_method_unchecked(&self.class, method, ReturnType::Primitive(Primitive::Void), args)?;
        }
        Ok(())
    }
}

/// Events that Java has no counterpart for yet are skipped.
fn encode(event: &Event) -> Option<[jint; STRIDE]> {
    match *event {
        Event::BlockChanged { pos: [x, y, z], old, new } => Some([x, y, z, old.into(), new.into()]),
        Event::EntityLanded { .. } => None,
    }
}
