//! Snow and lightning on Frost's own server: `weather <client.jar> <folder of engine/prepare> <folder for a new world>`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use frost_net::{Connection, Event, send};
use frost_server::play::{News, Options, Server};
use frost_world::BlockTable;

fn main() {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [jar, data, world] = &args[..] else { panic!("three arguments are needed") };
    assert!(!world.exists(), "it has to be a new world");
    let read = |name: &str| std::fs::read_to_string(data.join(name)).unwrap();
    let table = BlockTable::parse(&read("blocks.json")).unwrap();
    let names: serde_json::Value = serde_json::from_str(&read("registries.json")).unwrap();
    let bolt = names["entity_type"].as_array().unwrap().iter().position(|n| n == "lightning_bolt").unwrap();
    let server = Server::start(Options {
        jar: jar.clone(),
        data: data.clone(),
        world: world.clone(),
        player: "Frost".into(),
        seed: 1234,
        buildings: true,
        mode: 3,
        difficulty: 2,
        hardcore: false,
        commands: true,
        distance: 9,
        begin: || {},
    });
    let News::Ready(port) = server.news.recv().unwrap() else { panic!("it did not start") };
    let connection = Connection::open(frost_net::Options {
        host: "127.0.0.1".into(),
        port,
        name: "Frost".into(),
        view_distance: 9,
        language: "en_us".into(),
        relays: Vec::new(),
        transferred: false,
        cookies: Default::default(),
        own: true,
        guided: None,
        account: None,
    })
    .unwrap();
    let say = |text: &str| connection.send(&send::command(text));
    let (mut chunks, mut bolts, mut white, mut levels) = (0, 0, 0, [0.0; 2]);
    let mut wait = |most: u64| {
        let end = Instant::now() + Duration::from_secs(most);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match connection.events.recv_timeout(left) {
                Ok(Event::Chunk { .. }) => chunks += 1,
                Ok(Event::Game { event: event @ (7 | 8), value }) => levels[usize::from(event) - 7] = value,
                Ok(Event::EntityAdded { kind, .. }) if usize::from(kind) == bolt => bolts += 1,
                Ok(Event::Blocks(blocks)) => {
                    white += blocks.iter().filter(|b| ["snow", "ice"].contains(&table.block(b.1).name.as_str())).count();
                }
                Ok(Event::Teleport { id, to }) => connection.send(&send::accept_teleport(id, to.position, to.yaw, to.pitch)),
                Ok(Event::Closed(why)) => panic!("{why:?}"),
                _ => {}
            }
        }
        (chunks, bolts, white, levels)
    };
    say("tp -960 125 80");
    wait(12);
    say("weather thunder 300");
    let (chunks, bolts, ..) = wait(50);
    println!("{chunks} chunks, {bolts} bolts in 45 seconds of a storm");

    say("tp 560 260 860");
    wait(15);
    say("weather clear");
    let before = wait(7).2;
    let clear = wait(8).2 - before;
    // Holes in the snow, for new snow.
    for (x, z) in (0..12).flat_map(|x| (0..12).map(move |z| (x, z))) {
        say(&format!("setblock {} 250 {} stone", 560 + x, 860 + z));
    }
    say("weather rain 300");
    let (.., white, levels) = wait(20);
    println!("snow or ice: {clear} in 8 seconds of sun, {} in 20 seconds of snow; levels {levels:?}", white - before - clear);
    assert!(bolts > 0 && white > before + clear && levels == [1.0, 0.0]);
    println!("the weather holds");
}
