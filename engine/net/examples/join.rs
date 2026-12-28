//! Joins a server and prints what arrives: `join <port> <seconds>`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use frost_net::{Connection, Event, Options, send};

fn main() {
    let args: Vec<u16> = std::env::args().skip(1).map(|a| a.parse().expect("a number")).collect();
    let (host, name, language) = ("127.0.0.1".into(), "Frost".into(), "en_us".into());
    let options = Options {
        host,
        port: args[0],
        name,
        view_distance: 12,
        language,
        relays: Vec::new(),
        transferred: false,
        cookies: Default::default(),
        own: false,
    };
    let connection = Connection::open(options).expect("connect");
    let mut counts = BTreeMap::<String, u32>::new();
    let end = Instant::now() + Duration::from_secs(args[1].into());
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        let Ok(event) = connection.events.recv_timeout(left) else {
            break;
        };
        let text = format!("{event:?}");
        let name = text.split([' ', '(']).next().unwrap_or_default().to_owned();
        let count = counts.entry(name).or_default();
        *count += 1;
        match event {
            Event::Chunk { pos, chunk, .. } if *count == 1 => {
                let filled = chunk.sections.iter().filter(|s| !matches!(s.blocks, frost_world::Blocks::One(0))).count();
                println!("first chunk {pos:?}: {filled} sections with blocks");
            }
            Event::Chunk { .. } => {}
            Event::Teleport { id, to } => {
                connection.send(&send::accept_teleport(id, to.position, to.yaw, to.pitch));
                connection.send(&send::loaded());
                println!("{text}");
            }
            Event::Blocks(ref blocks) => println!("{blocks:?}"),
            _ if *count < 4 => println!("{}", text.chars().take(260).collect::<String>()),
            _ => {}
        }
    }
    println!("{counts:?}");
}
