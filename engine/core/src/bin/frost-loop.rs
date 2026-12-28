//! Experiment 1, by hand: `cargo run --release -p frost-core-poc --bin frost-loop`.

use std::time::Duration;

use frost_core_poc::{Command, Engine, Event, clock};

fn main() {
    let mut engine = Engine::default();
    for x in 0..32 {
        for z in 0..32 {
            engine.submit(Command::SetBlock { pos: [x, 0, z], id: 1 });
        }
    }
    let entity = engine.world.spawn([16.5, 30.0, 16.5]);
    let mut landed_at = None;
    let report = clock::run(&mut engine, Duration::from_secs(5), |engine, _alpha| {
        for event in engine.take_events() {
            if event == (Event::EntityLanded { entity }) {
                landed_at = Some(engine.tick_count());
            }
        }
    });
    println!(
        "{} ticks, {} frames in {:.3} s; entity landed by tick {:?} at y = {}",
        report.ticks,
        report.frames,
        report.elapsed.as_secs_f64(),
        landed_at,
        engine.world.entity(entity).expect("alive").position[1]
    );
}
