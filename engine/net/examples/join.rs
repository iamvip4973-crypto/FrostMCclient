//! Joins a server and prints what arrives: `join <port> <seconds> [port of tools/accounts.mjs [protocol]]`. With the
//! port the player has an account there and says something. The protocol is that of an older Minecraft, such as 777.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use frost_net::{Account, ChatKey, Connection, Event, Options, send};

fn ask(port: u16, method: &str, path: &str, body: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    let size = body.len();
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: here\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}")?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    Ok(answer)
}

fn account(port: u16) -> Account {
    let key = ask(port, "GET", "/key", "").expect("accounts.mjs");
    // Two lines of hexadecimal digits and a time, whatever else HTTP puts around them.
    let lines = key.lines().skip_while(|l| l.len() < 100).collect::<Vec<_>>();
    let bytes = |s: &str| (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<_>>();
    let key = ChatKey::new(&bytes(lines[0]), bytes(lines[1]), lines[2].parse().unwrap()).expect("a key");
    let join = move |mark: &str| {
        let answer = ask(port, "POST", "/session/minecraft/join", &format!(r#"{{"serverId":"{mark}"}}"#));
        answer.map(drop).map_err(|e| e.to_string())
    };
    let id = 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef_u128.to_be_bytes();
    Account { id, join: Arc::new(join), key: Some(Arc::new(key)) }
}

fn main() {
    let args: Vec<u16> = std::env::args().skip(1).map(|a| a.parse().expect("a number")).collect();
    if let Some(protocol) = args.get(3) {
        let version = frost_net::Version { name: "older".into(), protocol: (*protocol).into(), data: 0 };
        frost_net::play(version).expect("a version that Frost knows");
    }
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
        guided: None,
        account: args.get(2).map(|port| account(*port)),
    };
    let connection = Connection::open(options).expect("connect");
    let mut counts = BTreeMap::<String, u32>::new();
    let (mut said, mut commands, mut joined) = (0, frost_net::Commands::default(), None);
    let end = Instant::now() + Duration::from_secs(args[1].into());
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        // Its key needs a moment to arrive. Many messages, because the server counts what was answered.
        if args.len() > 2 && said < 200 && joined.is_some_and(|j: Instant| j.elapsed() > Duration::from_millis(3000 + said * 20))
        {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            connection.say(&format!("said {said} ❄"), now);
            if let Some(command) = [
                "say one",
                "me two",
                "msg Frost three",
                "tell @a[name=Frost, limit=1] four",
                "w Frost five",
                "execute as @s run say six",
            ]
            .get(said as usize)
            {
                connection.command(command, &commands, now);
            }
            said += 1;
        }
        let Ok(event) = connection.events.recv_timeout(left.min(Duration::from_millis(20))) else {
            continue;
        };
        // The list "minecraft:command_argument_type" out of the reports of Minecraft's data generator.
        if let (Event::Commands(data), Ok(kinds)) = (&event, std::env::var("FROST_KINDS")) {
            let kinds = kinds.split(',').map(str::to_owned).collect::<Vec<_>>();
            commands = frost_net::Commands::read(data, &kinds).expect("the server's commands");
            println!("commands read");
        }
        let text = format!("{event:?}");
        let name = text.split([' ', '(']).next().unwrap_or_default().to_owned();
        let count = counts.entry(name).or_default();
        *count += 1;
        match event {
            Event::Chunk { pos, chunk, .. } if *count == 1 => {
                let filled = chunk.sections.iter().filter(|s| !matches!(s.blocks, frost_world::Blocks::One(0))).count();
                println!("first chunk {pos:?}: {filled} sections with blocks");
            }
            Event::Joined { .. } => joined = Some(Instant::now()),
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
