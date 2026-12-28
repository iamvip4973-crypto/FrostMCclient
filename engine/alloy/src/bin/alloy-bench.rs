//! Experiment 8: frequent against batched Alloy calls.
//!
//! `cargo run --release -p frost-alloy --bin alloy-bench`, about 30 seconds. Start it several
//! times: one process is one sample of JIT decisions.

use std::hint::black_box;
use std::time::{Duration, Instant};

use frost_alloy::dispatch::Dispatcher;
use frost_alloy::host::{self, Error, checked};
use frost_alloy::{engine, snapshot};
use frost_core_poc::{Command, Event};
use jni::{jni_sig, jni_str};

const SAMPLES: usize = 15;

fn main() -> Result<(), Error> {
    let vm = host::start_plain(&[])?;
    vm.attach_current_thread(|env| -> Result<(), Error> {
        {
            let mut engine = engine();
            for i in 0..32 * 32 * 32 {
                let pos = [i & 31, i >> 10, (i >> 5) & 31];
                let id = (i % 1000 + 1) as u16;
                engine.submit(Command::SetBlock { pos, id });
            }
            engine.tick();
            engine.take_events();
            // SAFETY: the only thread, and Java is not running.
            unsafe { snapshot::publish(&engine.world) };
        }
        let bench = env.find_class(jni_str!("dev/frostclient/engine/alloy/AlloyBench"))?;
        checked(env, |env| {
            env.call_static_method(&bench, jni_str!("reads"), jni_sig!("()V"), &[])?;
            env.call_static_method(&bench, jni_str!("registerEventListener"), jni_sig!("()V"), &[])
        })?;

        let class = env.find_class(jni_str!("dev/frostclient/engine/alloy/EventDispatcher"))?;
        let class = env.new_global_ref(class)?;
        let dispatcher = Dispatcher::new(env, class)?;
        let mut sent = 0;
        for count in [1, 16, 256, 4096] {
            let event = Event::BlockChanged { pos: [1, 2, 3], old: 0, new: 1 };
            let events = vec![event; count];
            sent += measure(&format!("{count} events, one call each"), count, || dispatcher.send_each(env, black_box(&events)))?;
            sent += measure(&format!("{count} events, one call"), count, || dispatcher.send_batch(env, black_box(&events)))?;
        }
        let received = env.call_static_method(&bench, jni_str!("eventSum"), jni_sig!("()I"), &[])?;
        // Java's int wraps around, so compare the low 32 bits.
        assert_eq!(received.i()?, sent as i32, "every event arrived");
        Ok(())
    })
}

/// Prints nanoseconds per event and returns how many events were sent.
fn measure(name: &str, items: usize, mut work: impl FnMut() -> jni::errors::Result<()>) -> Result<u64, Error> {
    let warmup = Duration::from_secs(1);
    let start = Instant::now();
    let mut warmup_rounds = 0_u64;
    while start.elapsed() < warmup {
        work()?;
        warmup_rounds += 1;
    }
    let per_sample = (warmup_rounds * 60 / 1000).max(1);
    let mut nanos = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        for _ in 0..per_sample {
            work()?;
        }
        nanos.push(start.elapsed().as_nanos() as f64 / per_sample as f64 / items as f64);
    }
    nanos.sort_by(f64::total_cmp);
    println!("{name:<34} {:>9.2} ns/item  ({:.2} to {:.2})", nanos[SAMPLES / 2], nanos[0], nanos[SAMPLES - 1]);
    Ok((warmup_rounds + per_sample * SAMPLES as u64) * items as u64)
}
