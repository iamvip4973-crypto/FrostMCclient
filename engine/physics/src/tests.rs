use std::sync::Arc;

use frost_world::{Blocks, Chunk, Light, Section};

use super::*;

/// Air, stone, ice, a lower slab, a fence, water, a ladder.
fn table() -> BlockTable {
    let blocks = [("air", 0.6), ("stone", 0.6), ("ice", 0.98), ("slab", 0.6), ("fence", 0.6), ("water", 0.6), ("ladder", 0.6)];
    let blocks = blocks.map(|(name, friction)| format!(r#"["{name}",{friction},1,1,0,false,""]"#)).join(",");
    let states = [(1, 0, ""), (6, 1, ""), (6, 1, ""), (2, 2, ""), (0, 3, ""), (0, 0, "water"), (0, 0, "")];
    let states = states
        .iter()
        .enumerate()
        .map(|(i, (flags, shape, fluid))| format!(r#"[{i},"",{flags},0,0,{shape},{shape},0,0,1,1,"MODEL","{fluid}",8,[]]"#));
    let shapes = "[],[0,0,0,1,1,1],[0,0,0,1,0.5,1],[0.375,0,0.375,0.625,1.5,0.625]";
    BlockTable::parse(&format!(
        r#"{{"blocks":[{blocks}],"states":[{}],"shapes":[{shapes}]}}"#,
        states.collect::<Vec<_>>().join(",")
    ))
    .unwrap()
}

struct Place {
    map: ChunkMap,
    table: BlockTable,
    surfaces: Surfaces,
}

impl Place {
    /// A floor of one block from y = 0 to 1.
    fn new(floor: u16) -> Self {
        let mut map = ChunkMap::new(0, 4);
        let mut ground = Blocks::One(0);
        (0..256).for_each(|i| ground.set(i, floor));
        let ground = Arc::new(Section { blocks: ground, ..Section::default() });
        for (x, z) in (-6..6).flat_map(|x| (-6..6).map(move |z| (x, z))) {
            let sections = vec![Arc::clone(&ground), Arc::default(), Arc::default(), Arc::default()];
            map.insert([x, z], Chunk { sections, sky_above: Light::Full });
        }
        let table = table();
        Self { map, surfaces: Surfaces::new(&table), table }
    }

    fn run(&self, body: &mut Body, input: Input, ticks: usize) {
        let world = World { map: &self.map, table: &self.table, surfaces: &self.surfaces, on_lava: false, moving: &[] };
        (0..ticks).for_each(|_| body.tick(&world, &input, &Abilities::default()));
    }

    /// Blocks per second once the speed is steady.
    fn speed(&self, input: Input) -> f64 {
        let mut body = Body { position: DVec3::new(0.5, 1.0, -80.0), ..Body::default() };
        self.run(&mut body, input, 100);
        let start = body.position;
        self.run(&mut body, input, 240);
        body.position.distance(start) / 12.0
    }
}

const FORWARD: Input = Input { forward: 1.0, left: 0.0, jump: false, sneak: false, sprint: false, yaw: 0.0, pitch: 0.0 };

fn near(value: f64, wanted: f64) {
    assert!((value - wanted).abs() < 0.01 * wanted.abs().max(0.1), "{value} instead of {wanted}");
}

/// Speeds as the Minecraft Wiki lists them.
#[test]
fn speeds_are_those_of_the_game() {
    let stone = Place::new(1);
    near(stone.speed(FORWARD), 4.317);
    near(stone.speed(Input { sprint: true, ..FORWARD }), 5.612);
    near(stone.speed(Input { sneak: true, ..FORWARD }), 1.295);
    near(stone.speed(Input { sprint: true, jump: true, ..FORWARD }), 7.127);
}

#[test]
fn a_jump_is_a_block_and_a_quarter_high() {
    let place = Place::new(1);
    let mut body = Body { position: DVec3::new(0.5, 1.0, 0.5), ..Body::default() };
    place.run(&mut body, Input::default(), 2);
    assert!(body.on_ground);
    let mut top: f64 = 0.0;
    for _ in 0..12 {
        place.run(&mut body, Input { jump: true, ..Input::default() }, 1);
        top = top.max(body.position.y);
    }
    near(top - 1.0, 1.2522);
    assert!(body.on_ground, "back after 12 ticks");
}

#[test]
fn steps_are_climbed_and_walls_are_not() {
    let mut place = Place::new(1);
    for x in -1..=1 {
        place.map.set_block([x, 1, 3], 3);
        place.map.set_block([x, 1, 6], 1);
        place.map.set_block([x, 1, -3], 4);
    }
    let mut body = Body { position: DVec3::new(0.5, 1.0, 0.5), ..Body::default() };
    place.run(&mut body, FORWARD, 13);
    near(body.position.y, 1.5);
    place.run(&mut body, FORWARD, 60);
    near(body.position.z, 6.0 - 0.3);
    near(body.position.y, 1.0);
    // A fence is higher than a jump.
    let jump_back = Input { yaw: 180.0, jump: true, ..FORWARD };
    place.run(&mut body, jump_back, 120);
    assert!(body.position.z > -2.4, "{}", body.position);
}

#[test]
fn sneaking_stops_at_an_edge() {
    let mut place = Place::new(1);
    for z in 3..8 {
        (-2..=2).for_each(|x| {
            place.map.set_block([x, 0, z], 0);
        });
    }
    let mut body = Body { position: DVec3::new(0.5, 1.0, 0.5), ..Body::default() };
    place.run(&mut body, Input { sneak: true, ..FORWARD }, 100);
    assert!(body.on_ground && body.position.y == 1.0 && body.position.z > 3.0, "{}", body.position);
    place.run(&mut body, FORWARD, 10);
    assert!(body.position.y < 1.0, "falls without sneaking");
}

#[test]
fn water_carries_and_ladders_are_climbed() {
    let mut place = Place::new(1);
    for y in 1..12 {
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            place.map.set_block([x, y, z], 5);
        }
        place.map.set_block([20, y, 5], 6);
        place.map.set_block([20, y, 6], 1);
    }
    let mut body = Body { position: DVec3::new(0.5, 5.0, 0.5), ..Body::default() };
    place.run(&mut body, Input::default(), 20);
    assert!(body.in_water && body.eyes_in_water && body.position.y > 4.0, "sinks slowly: {}", body.position);
    place.run(&mut body, Input { jump: true, ..Input::default() }, 100);
    assert!(body.position.y > 10.5, "swims up: {}", body.position);
    let mut body = Body { position: DVec3::new(20.5, 1.0, 5.5), ..Body::default() };
    place.run(&mut body, FORWARD, 5);
    let start = body.position.y;
    place.run(&mut body, FORWARD, 40);
    near((body.position.y - start) / 2.0, 2.35);
}

/// Speed of a boat that is rowed for a while.
fn boat_speed(place: &Place, height: f64, oars: Oars) -> f64 {
    let world = World { map: &place.map, table: &place.table, surfaces: &place.surfaces, on_lava: false, moving: &[] };
    let mut body = Body { position: DVec3::new(0.5, height, -90.0), size: Some([1.375, 0.5625]), ..Body::default() };
    let (mut boat, mut yaw) = (Boat::default(), if oars.back { 180.0 } else { 0.0 });
    (0..40).for_each(|_| body.row(&world, &mut boat, oars, &mut yaw));
    let start = body.position;
    (0..40).for_each(|_| body.row(&world, &mut boat, oars, &mut yaw));
    (body.position - start).length() / 2.0
}

#[test]
fn boats_are_as_fast_as_the_wiki_says() {
    let (forward, back) = (Oars { forward: true, ..Oars::default() }, Oars { back: true, ..Oars::default() });
    near(boat_speed(&Place::new(1), 1.0, forward), 2.0);
    near(boat_speed(&Place::new(1), 1.0, back), 0.25);
    let sea = Place::new(5);
    let speed = boat_speed(&sea, 0.7, forward);
    assert!((7.8..8.05).contains(&speed), "{speed}");
}

#[test]
fn boats_float() {
    let sea = Place::new(5);
    let world = World { map: &sea.map, table: &sea.table, surfaces: &sea.surfaces, on_lava: false, moving: &[] };
    let mut body = Body { position: DVec3::new(0.5, 6.0, 0.5), size: Some([1.375, 0.5625]), ..Body::default() };
    (0..200).for_each(|_| body.row(&world, &mut Boat::default(), Oars::default(), &mut 0.0));
    assert!((0.4..0.7).contains(&body.position.y), "{}", body.position);
}

/// 43.17 times the speed attribute, and a pig is slower.
#[test]
fn mounts_run_as_fast_as_their_attribute() {
    let place = Place::new(1);
    let world = World { map: &place.map, table: &place.table, surfaces: &place.surfaces, on_lava: false, moving: &[] };
    for (attribute, wanted) in [(0.225, 9.71), (0.09, 3.885), (0.25 * 0.225, 2.42)] {
        let mut body = Body { position: DVec3::new(0.5, 1.0, -80.0), size: Some([1.4, 1.6]), ..Body::default() };
        let abilities = Abilities { walk_speed: attribute, step_height: 1.0, ..Abilities::default() };
        (0..60).for_each(|_| body.tick(&world, &FORWARD, &abilities));
        let start = body.position;
        (0..100).for_each(|_| body.tick(&world, &FORWARD, &abilities));
        near(body.position.distance(start) / 5.0, wanted);
    }
}

/// The speeds along the ground of an elytra that the Minecraft Wiki lists, by the angle down. Straight down it falls.
#[test]
fn wings_carry_as_far_as_the_wiki_says() {
    let place = Place::new(0);
    let world = World { map: &place.map, table: &place.table, surfaces: &place.surfaces, on_lava: false, moving: &[] };
    for (pitch, rocket, wanted) in [(0.0, false, 30.0), (52.0, false, 67.3), (90.0, false, 78.4), (0.0, true, 33.5)] {
        let mut body = Body { position: DVec3::new(0.5, 50.0, 0.5), gliding: true, rocket, ..Body::default() };
        let input = Input { pitch, ..Input::default() };
        for _ in 0..1000 {
            body.tick(&world, &input, &Abilities::default());
            // Endless air.
            body.position = DVec3::new(0.5, 50.0, 0.5);
        }
        let along = DVec3::new(1.0, if pitch == 90.0 { 1.0 } else { 0.0 }, 1.0);
        let speed = (body.velocity * along).length() * 20.0;
        assert!((speed - wanted).abs() < wanted * 0.02, "{pitch}: {speed} instead of {wanted}");
    }
}

#[test]
fn abilities_of_enchantments_count() {
    let speed = |place: &Place, input: Input, abilities: Abilities| {
        let world = World { map: &place.map, table: &place.table, surfaces: &place.surfaces, on_lava: false, moving: &[] };
        let mut body = Body { position: DVec3::new(0.5, 1.0, -80.0), ..Body::default() };
        (0..100).for_each(|_| body.tick(&world, &input, &abilities));
        let start = body.position;
        (0..100).for_each(|_| body.tick(&world, &input, &abilities));
        body.position.distance(start) / 5.0
    };
    let mut place = Place::new(1);
    // Swift Sneak III sneaks with three quarters of the speed.
    let sneak = Input { sneak: true, ..FORWARD };
    near(speed(&place, sneak, Abilities { sneak_speed: 0.75, ..Abilities::default() }), 4.317 * 0.75);
    // With Depth Strider III one walks through water as over land.
    for (x, z) in (-3..3).flat_map(|x| (-84..84).map(move |z| (x, z))) {
        place.map.set_block([x, 1, z], 5);
    }
    near(speed(&place, FORWARD, Abilities { wade: 1.0, ..Abilities::default() }), 4.317);
    assert!(speed(&place, FORWARD, Abilities::default()) < 2.5);
}

#[test]
fn size_changes_the_body() {
    let body = Body { grown: -0.5, ..Body::at(DVec3::ZERO) };
    assert_eq!(body.bounds(), [-0.15, 0.0, -0.15, 0.15, 0.9, 0.15]);
    near(body.eyes(), 0.81);
}

#[test]
fn absurd_speeds_do_not_take_forever() {
    let place = Place::new(1);
    let world = World { map: &place.map, table: &place.table, surfaces: &place.surfaces, on_lava: false, moving: &[] };
    let area = [0.0, 10.0, 0.0, 0.6, 11.8, 0.6];
    let moved = sweep(&world, area, DVec3::new(1e300, f64::NEG_INFINITY, f64::NAN));
    assert_eq!(moved.y, -9.0);
    assert!(moved.is_finite());
}
