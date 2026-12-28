//! Experiment 1: a native game loop without a JVM. This crate has no dependencies at all.

use std::time::Duration;

use frost_core_poc::clock::{FixedStep, MAX_TICKS_PER_FRAME, run};
use frost_core_poc::{Command, Engine, Event};

#[test]
fn uneven_frames_give_steady_ticks() {
    let mut clock = FixedStep::new(20);
    // 1 second in frames of 7 ms and 13 ms.
    let ticks: u32 = (0..100).map(|i| clock.advance(Duration::from_millis(if i % 2 == 0 { 7 } else { 13 }))).sum();
    assert_eq!(ticks, 20);
    assert!((0.0..1.0).contains(&clock.alpha()));
}

#[test]
fn long_stall_does_not_cause_a_tick_storm() {
    let mut clock = FixedStep::new(20);
    assert_eq!(clock.advance(Duration::from_secs(60)), MAX_TICKS_PER_FRAME);
    assert_eq!(clock.advance(Duration::from_millis(1)), 0);
}

#[test]
fn loop_runs_in_real_time() {
    let mut engine = Engine::default();
    let report = run(&mut engine, Duration::from_secs(1), |_, _| {});
    // The upper bound is exact; the lower one leaves room for a loaded machine.
    assert!((10..=20).contains(&report.ticks), "{report:?}");
    assert!(report.frames >= report.ticks, "{report:?}");
}

#[test]
fn commands_apply_on_the_next_tick_in_order() {
    let mut engine = Engine::default();
    let pos = [1, 2, 3];
    engine.submit(Command::SetBlock { pos, id: 5 });
    engine.submit(Command::SetBlock { pos, id: 6 });
    engine.submit(Command::SetBlock { pos: [99, 0, 0], id: 1 });
    assert_eq!(engine.world.block(pos), Some(0));
    engine.tick();
    assert_eq!(engine.world.block(pos), Some(6));
    assert_eq!(engine.rejected_commands(), 1);
    assert_eq!(engine.take_events(), [Event::BlockChanged { pos, old: 0, new: 5 }, Event::BlockChanged { pos, old: 5, new: 6 }]);
}

#[test]
fn entity_falls_and_lands_on_a_block() {
    let mut engine = Engine::default();
    engine.submit(Command::SetBlock { pos: [4, 3, 4], id: 1 });
    let entity = engine.world.spawn([4.5, 30.0, 4.5]);
    for _ in 0..60 {
        engine.tick();
    }
    let state = engine.world.entity(entity).expect("alive");
    assert_eq!(state.position, [4.5, 4.0, 4.5]);
    assert!(engine.take_events().contains(&Event::EntityLanded { entity }));
}

#[test]
fn handle_of_a_removed_entity_stays_dead() {
    let mut engine = Engine::default();
    let first = engine.world.spawn([0.0; 3]);
    engine.world.remove(first);
    let second = engine.world.spawn([0.0; 3]);
    assert_ne!(first, second);
    assert!(engine.world.entity(first).is_none());
    assert!(engine.world.entity(second).is_some());
    engine.submit(Command::Push { entity: first, velocity: [1.0; 3] });
    engine.tick();
    assert_eq!(engine.rejected_commands(), 1);
}
