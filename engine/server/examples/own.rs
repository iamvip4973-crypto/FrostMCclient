//! Plays in a world of Frost's own server, builds, leaves and comes back:
//! `own <client.jar> <folder of engine/prepare> <folder for a new world> [distance]`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use frost_net::{Connection, Event, Item, send};
use frost_server::play::{News, Options, Server};

struct Seen {
    server: Server,
    connection: Connection,
    position: [f64; 3],
    chunks: HashMap<[i32; 2], Box<frost_world::Chunk>>,
    blocks: Vec<([i32; 3], u16)>,
    items: Vec<Option<Item>>,
    /// Falling blocks by their number: where they began, and whether they are gone.
    falling: HashMap<i32, ([f64; 3], bool)>,
    /// The number of falling blocks among the kinds of entities.
    falls: u16,
}

impl Seen {
    fn join(jar: &Path, data: &Path, world: &Path, distance: u8) -> Self {
        let start = Instant::now();
        let options = Options {
            jar: jar.to_owned(),
            data: data.to_owned(),
            world: world.to_owned(),
            player: "Frost".into(),
            seed: 1234,
            buildings: true,
            mode: 1,
            difficulty: 0,
            hardcore: false,
            commands: true,
            distance,
            begin: || {},
        };
        let server = Server::start(options);
        let News::Ready(port) = server.news.recv().unwrap() else { panic!("it did not start") };
        println!("ready after {:?}", start.elapsed());
        let options = frost_net::Options {
            host: "127.0.0.1".into(),
            port,
            name: "Frost".into(),
            view_distance: distance,
            language: "en_us".into(),
            relays: Vec::new(),
            transferred: false,
            cookies: Default::default(),
            account: None,
            own: true,
            guided: None,
        };
        let connection = Connection::open(options).unwrap();
        let names = std::fs::read_to_string(data.join("registries.json")).unwrap();
        let names: serde_json::Value = serde_json::from_str(&names).unwrap();
        let mut seen = Self {
            server,
            connection,
            position: [0.0; 3],
            chunks: HashMap::new(),
            blocks: Vec::new(),
            items: Vec::new(),
            falling: HashMap::new(),
            falls: names["entity_type"].as_array().unwrap().iter().position(|n| n == "falling_block").unwrap() as u16,
        };
        let wanted = (-40..=40).flat_map(|x| (-40..=40).map(move |z| x * x + z * z));
        let wanted = wanted.filter(|d| *d <= (i32::from(distance) + 1).pow(2)).count();
        seen.hear(Duration::from_secs(120), |s| s.chunks.len() >= wanted);
        println!("{} of {wanted} chunks after {:?}, at {:?}", seen.chunks.len(), start.elapsed(), seen.position);
        assert_eq!(seen.chunks.len(), wanted);
        seen
    }

    fn hear(&mut self, most: Duration, enough: impl Fn(&Self) -> bool) {
        let end = Instant::now() + most;
        while !enough(self)
            && let Some(left) = end.checked_duration_since(Instant::now())
        {
            match self.connection.events.recv_timeout(left) {
                Ok(Event::Chunk { pos, chunk, .. }) => drop(self.chunks.insert(pos, chunk)),
                Ok(Event::ForgetChunk(pos)) => drop(self.chunks.remove(&pos)),
                Ok(Event::Blocks(blocks)) => self.blocks.extend(blocks),
                Ok(Event::EntityAdded { id, kind, position, .. }) if kind == self.falls => {
                    self.falling.insert(id, (position, false));
                }
                Ok(Event::EntitiesRemoved(all)) => {
                    self.falling.iter_mut().filter(|f| all.contains(f.0)).for_each(|f| f.1.1 = true);
                }
                Ok(Event::Container { items, .. }) => self.items = items,
                Ok(Event::Teleport { id, to }) => {
                    self.position = to.position;
                    self.connection.send(&send::accept_teleport(id, to.position, to.yaw, to.pitch));
                }
                Ok(Event::Chat { text, .. }) => println!("{text:?}"),
                Ok(Event::Closed(why)) => panic!("{why:?}"),
                Ok(_) => {}
                Err(_) => return,
            }
        }
    }

    fn leave(self) {
        let start = Instant::now();
        drop(self.connection);
        // As when the window is closed.
        drop(self.server);
        println!("saved after {:?}", start.elapsed());
    }

    fn block(&self, [x, y, z]: [i32; 3]) -> u16 {
        let section = &self.chunks[&[x >> 4, z >> 4]].sections[((y >> 4) + 4) as usize];
        section.blocks.get(frost_world::Blocks::index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize))
    }
}

fn main() {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let distance = args.get(3).map_or(8, |d| d.to_str().unwrap().parse().unwrap());
    let [jar, data, world] = [&args[0], &args[1], &args[2]];
    assert!(!world.exists(), "it has to be a new world");
    let read = |name: &str| std::fs::read_to_string(data.join(name)).unwrap();
    let table = frost_world::BlockTable::parse(&read("blocks.json")).unwrap();
    let names: serde_json::Value = serde_json::from_str(&read("registries.json")).unwrap();
    let item = |name: &str| names["item"].as_array().unwrap().iter().position(|n| n == name).unwrap() as u16;

    let mut game = Seen::join(jar, data, world, distance);
    let feet = game.position.map(|v| v.floor() as i32);
    let hold = |game: &Seen, name: &str| {
        let item = Item { id: item(name), count: 1, ..Item::default() };
        game.connection.send(&send::creative_slot(36, Some(&item)));
    };
    // On the ground two blocks away: a fence with one beside it, stairs, a torch on the side of a stone.
    let ground = |x: i32, z: i32| {
        (-64..320).rev().map(|y| [feet[0] + x, y, feet[2] + z]).find(|p| !table.state(game.block(*p)).is(32)).unwrap()
    };
    let places = [ground(2, 0), ground(2, 1), ground(-2, 0), ground(0, 2)];
    for (name, place, face) in [("oak_fence", places[0], 1), ("oak_fence", places[1], 1), ("oak_stairs", places[2], 1)] {
        hold(&game, name);
        game.connection.send(&send::use_item_on(place, face, [0.5, 1.0, 0.5], false, 1));
    }
    hold(&game, "stone");
    game.connection.send(&send::use_item_on(places[3], 1, [0.5, 1.0, 0.5], false, 2));
    hold(&game, "torch");
    let stone = [places[3][0], places[3][1] + 1, places[3][2]];
    game.connection.send(&send::use_item_on(stone, 5, [1.0, 0.5, 0.5], false, 3));
    game.connection.send(&send::dig(send::Dig::Start, ground(0, -2), 1, 4));
    game.hear(Duration::from_secs(1), |_| false);
    let mut last: HashMap<[i32; 3], u16> = HashMap::new();
    last.extend(game.blocks.iter().copied());
    for (pos, state) in &last {
        println!("{pos:?} {}[{}]", table.block(*state).name, table.properties[usize::from(*state)]);
    }
    assert!(last.len() >= 6);
    // Water from a bucket on a stone, a bridge of sand that falls into it, and a torch that loses its stone.
    let top = |x: i32, z: i32| (-64..320).rev().find(|y| !table.state(game.block([x, *y, z])).is(32)).unwrap();
    let is_flat = |x: &i32| (0..9).all(|i| top(x + i % 3, feet[2] + i / 3) == top(*x, feet[2]));
    let flat = (feet[0] + 20..feet[0] + 150).find(is_flat).unwrap();
    let high = [flat, feet[1] + 30, feet[2]];
    game.connection.send(&send::command(&format!("tp {} {} {}", high[0], high[1], high[2])));
    game.hear(Duration::from_secs(1), |_| false);
    game.blocks.clear();
    let ground = (-64..320).rev().find(|y| !table.state(game.block([high[0], *y, high[2]])).is(32)).unwrap();
    game.connection.send(&send::command(&format!("tp {} {} {}", high[0], ground + 3, high[2])));
    game.hear(Duration::from_secs(1), |_| false);
    hold(&game, "water_bucket");
    game.connection.send(&send::use_item(5, 0.0, 90.0));
    game.hear(Duration::from_secs(3), |_| false);
    let wet: HashMap<_, _> = game.blocks.iter().copied().collect();
    println!("{} blocks changed by water", wet.len());
    assert!(wet.len() > 10);
    hold(&game, "sand");
    game.blocks.clear();
    let at = [high[0] + 1, ground, high[2] + 1];
    game.connection.send(&send::use_item_on(at, 1, [0.5, 1.0, 0.5], false, 6));
    game.hear(Duration::from_secs(2), |_| false);
    // Three on top of it, and one at the side of the highest.
    for (height, face) in [(1, 1), (2, 1), (3, 1), (4, 5)] {
        let on = [at[0], at[1] + height, at[2]];
        game.connection.send(&send::use_item_on(on, face, [0.5, 0.5, 0.5], false, 7));
    }
    game.hear(Duration::from_secs(3), |_| false);
    // Springs flow and gravel falls below us as well.
    let ours = |p: [f64; 3]| (0..3).all(|i| (p[i] - f64::from(at[i])).abs() < 7.0);
    let fallen: Vec<bool> = game.falling.values().filter(|f| ours(f.0)).map(|f| f.1).collect();
    assert_eq!(fallen, [true], "{:?} at {at:?}", game.falling);
    println!("sand: {:?}", game.blocks.iter().map(|(p, s)| (p, &table.block(*s).name)).collect::<Vec<_>>());
    last.extend(wet);
    last.extend(game.blocks.iter().copied());
    last.retain(|p, _| ours(p.map(f64::from)) || (0..3).all(|i| (p[i] - feet[i]).abs() < 7));
    game.connection.send(&send::command("tp ~ ~40 ~1000"));
    game.hear(Duration::from_secs(1), |_| false);
    let start = Instant::now();
    let goal = [(game.position[0] as i32) >> 4, (game.position[2] as i32) >> 4];
    game.hear(Duration::from_secs(60), |s| (0..9).all(|i| s.chunks.contains_key(&[goal[0] + i % 3 - 1, goal[1] + i / 3 - 1])));
    println!("land around the new place after {:?} more", start.elapsed());
    game.connection.send(&send::command(&format!("tp {} {} {}", feet[0], feet[1], feet[2])));
    game.hear(Duration::from_secs(2), |_| false);
    game.leave();

    let game = Seen::join(jar, data, world, distance);
    for (pos, state) in &last {
        assert_eq!(game.block(*pos), *state, "{pos:?}");
    }
    assert_eq!(game.items[36].as_ref().map(|i| i.id), Some(item("sand")));
    // The torch shines, in the chunk as it was sent.
    let torch = [stone[0] + 1, stone[1], stone[2]];
    let lit = &game.chunks[&[torch[0] >> 4, torch[2] >> 4]].sections[((torch[1] >> 4) + 4) as usize].block_light;
    let index = frost_world::Blocks::index((torch[0] & 15) as usize, (torch[1] & 15) as usize, (torch[2] & 15) as usize);
    assert_eq!(lit.get(index), 14);
    game.leave();
    println!("everything is still there");
}
