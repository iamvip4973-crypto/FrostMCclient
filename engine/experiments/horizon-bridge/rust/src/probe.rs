//! The Horizon side: starts Java, hands it the tick's block changes and checks what it asks for.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use frost_alloy::dispatch::Dispatcher;
use frost_alloy::host;
use frost_core_poc::Event;
use jni::JavaVM;
use mod_api::{
    BlockChangedEvent, BlockState, BlockUpdateFlags, Hooks, LevelHost, LevelRef, ServerHost,
    ServerTickEvent, ServerTickPhase,
};

use crate::natives::{self, Request, SHARED_BLOCKS, STATE};

pub const ID: &str = "frost_experiment";
const LEVEL: &str = "minecraft:overworld";
/// How far from a player Java may change blocks.
const REACH: f64 = 64.0;
const MAX_REQUESTS_PER_TICK: usize = 256;

struct Java {
    vm: JavaVM,
    dispatcher: Dispatcher,
}

#[derive(Default)]
pub struct Probe {
    /// `Some(None)` after a failed start: the game goes on without Java.
    java: Mutex<Option<Option<Java>>>,
    changes: Mutex<Vec<([i32; 3], BlockState, BlockState)>>,
}

#[mod_api::horizon_mod]
impl Hooks for Probe {
    /// Only notes the change. Java hears of it once per tick.
    fn block_changed(&self, _level: &dyn LevelHost, event: &mut BlockChangedEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        self.changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((pos, event.old, event.new));
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        let Some(level) = host.level(LEVEL) else {
            return;
        };
        if matches!(event.phase, ServerTickPhase::ServerTickStart { .. }) {
            apply_requests(host, level);
            return;
        }
        STATE.with_borrow_mut(|s| s.ticks += 1);
        let mut java = self.java.lock().unwrap_or_else(PoisonError::into_inner);
        let java = java.get_or_insert_with(|| match start_java() {
            Ok(java) => Some(java),
            Err(error) => {
                eprintln!("frost: Java did not start: {error}");
                None
            }
        });
        let changes =
            std::mem::take(&mut *self.changes.lock().unwrap_or_else(PoisonError::into_inner));
        if let (Some(java), false) = (java, changes.is_empty()) {
            send(java, host, level, &changes);
        }
    }
}

fn start_java() -> Result<Java, host::Error> {
    let started = Instant::now();
    let mods: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("FROST_MODS").ok_or("FROST_MODS is not set")?)
            .collect();
    let run_dir = std::env::temp_dir().join("frost-horizon-experiment");
    let vm = host::start_fabric(&mods, &run_dir)?;
    let dispatcher = vm.attach_current_thread(|env| -> Result<_, host::Error> {
        let engine = host::load_game_class(env, "dev.frostclient.engine.alloy.EngineNative")?;
        let probe = host::load_game_class(env, "dev.frostclient.engine.horizonprobe.HorizonProbe")?;
        natives::register(env, &engine, &probe)?;
        let class = host::load_game_class(env, "dev.frostclient.engine.alloy.EventDispatcher")?;
        Ok(Dispatcher::new(env, class)?)
    })?;
    eprintln!(
        "frost: JVM, Fabric Loader and mod started in {:?}",
        started.elapsed()
    );
    Ok(Java { vm, dispatcher })
}

fn send(
    java: &Java,
    host: &dyn ServerHost,
    level: LevelRef,
    changes: &[([i32; 3], BlockState, BlockState)],
) {
    let published = Instant::now();
    if !publish_column(host, level, changes[0].0) {
        eprintln!("frost: the changed chunk is not readable");
    }
    let published = published.elapsed();
    let events: Vec<Event> = STATE.with_borrow_mut(|s| {
        let id = |state, s: &mut natives::State| s.blocks.id_of_state(host, state);
        let encode = |&(pos, old, new): &([i32; 3], BlockState, BlockState)| {
            Some(Event::BlockChanged {
                pos,
                old: id(old, s)?,
                new: id(new, s)?,
            })
        };
        changes.iter().filter_map(encode).collect()
    });
    let called = Instant::now();
    let result = natives::with_host(host, level, || {
        java.vm
            .attach_current_thread(|env| java.dispatcher.send_batch(env, &events))
    });
    if let Err(error) = result {
        eprintln!("frost: Java failed: {error}");
    }
    eprintln!(
        "frost: {} change(s) sent, column published in {published:?}, Java ran {:?}",
        events.len(),
        called.elapsed()
    );
}

/// Copies the chunk column around `pos` into the memory that Java reads.
fn publish_column(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
    let sections = level
        .chunk_ref(host, [pos[0] >> 4, pos[2] >> 4])
        .and_then(|chunk| chunk.sections(host));
    let (Some(sections), Some((min_y, _))) = (sections, level.height(host)) else {
        return false;
    };
    STATE.with_borrow_mut(|s| {
        for section in &sections {
            let palette: Vec<u16> = section
                .block_palette
                .iter()
                .map(|name| s.blocks.id_of_name(name))
                .collect();
            let Ok(index) = usize::try_from(section.y - (min_y >> 4)) else {
                continue;
            };
            let Some(out) = s.shared.get_mut(index * 4096..(index + 1) * 4096) else {
                continue;
            };
            for (out, &block) in out.iter_mut().zip(&section.blocks) {
                *out = palette[usize::from(block)];
            }
        }
    });
    sections.len() * 4096 == SHARED_BLOCKS
}

/// Horizon's `set_block` checks the state, the height and that the chunk is loaded. The rest is
/// Frost's policy.
fn apply_requests(host: &mut dyn ServerHost, level: LevelRef) {
    let requests = STATE.with_borrow_mut(|s| std::mem::take(&mut s.requests));
    for (i, Request { pos, id }) in requests.into_iter().enumerate() {
        let state = STATE.with_borrow(|s| s.blocks.state(id));
        let near = level.online_players(host).is_some_and(|players| {
            players
                .iter()
                .filter_map(|p| p.entity().position(host))
                .any(|p| {
                    let [x, y, z] = pos.map(f64::from);
                    (p[0] - x).powi(2) + (p[1] - y).powi(2) + (p[2] - z).powi(2) <= REACH * REACH
                })
        });
        let outcome = match state {
            _ if i >= MAX_REQUESTS_PER_TICK => "refused: too many requests".to_owned(),
            None => "refused: unknown block".to_owned(),
            Some(_) if !near => "refused: too far from a player".to_owned(),
            Some(state) => {
                format!(
                    "{:?}",
                    level.set_block(
                        host,
                        pos,
                        state,
                        BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS
                    )
                )
            }
        };
        eprintln!("frost: request {pos:?} id {id}: {outcome}");
    }
}
