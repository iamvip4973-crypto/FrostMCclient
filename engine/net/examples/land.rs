//! Times how fast a server makes new land: `land <port> <distance> <x> <z> [<x> <z> ...]`. The player must be an operator.
//! With `STAY=<seconds>` it stays at the end, to see what a finished world costs.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use frost_net::{Connection, Event, Options, send};

fn main() {
    let args: Vec<i32> = std::env::args().skip(1).map(|a| a.parse().expect("a number")).collect();
    let distance = args[1];
    let options = Options {
        host: "127.0.0.1".into(),
        port: args[0] as u16,
        name: "Bench".into(),
        view_distance: distance as u8,
        language: "en_us".into(),
        relays: Vec::new(),
        transferred: false,
        cookies: Default::default(),
        account: None,
        own: false,
        guided: None,
    };
    let connection = Connection::open(options).expect("connect");
    let mut there = HashSet::new();
    let mut places = args[2..].chunks(2);
    let (mut around, mut since) = (None, Instant::now());
    loop {
        match connection.events.recv_timeout(Duration::from_secs(120)).expect("nothing came for two minutes") {
            Event::Chunk { pos, .. } => {
                there.insert(pos);
            }
            Event::ForgetChunk(pos) => {
                there.remove(&pos);
            }
            Event::Teleport { id, to } => {
                connection.send(&send::accept_teleport(id, to.position, to.yaw, to.pitch));
                connection.send(&send::loaded());
                around = Some([to.position[0], to.position[2]].map(|v| (v / 16.0).floor() as i32));
            }
            _ => continue,
        }
        let r = distance - 1;
        let Some([x, z]) = around else { continue };
        let mut all = (-r..=r).flat_map(|dx| (-r..=r).map(move |dz| [dx, dz])).filter(|[dx, dz]| dx * dx + dz * dz <= r * r);
        if all.all(|[dx, dz]| there.contains(&[x + dx, z + dz])) {
            println!("{:.1}", since.elapsed().as_secs_f32());
            let Some([x, z]) = places.next().map(|p| [p[0], p[1]]) else { break };
            (around, since) = (None, Instant::now());
            connection.send(&send::command(&format!("tp @s {x} 200 {z}")));
        }
    }
    let stay = std::env::var("STAY").ok().and_then(|s| s.parse().ok()).map(|s| Instant::now() + Duration::from_secs(s));
    while let Some(left) = stay.and_then(|end| end.checked_duration_since(Instant::now())) {
        let _ = connection.events.recv_timeout(left);
    }
}
