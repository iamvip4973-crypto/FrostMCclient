//! Lives in a world of Frost's own server: mines, picks up, crafts, wears out a tool, falls, eats, dies and comes back:
//! `survive <client.jar> <folder of engine/prepare> <folder for a new world>`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use frost_net::send::{self, Click, Dig};
use frost_net::{Change, Connection, Event, Item, Writer};
use frost_server::play::{News, Options, Server};

struct Life {
    _server: Server,
    connection: Connection,
    position: [f64; 3],
    chunks: HashMap<[i32; 2], Box<frost_world::Chunk>>,
    blocks: HashMap<[i32; 3], u16>,
    window: (i32, i32, Vec<Option<Item>>, Option<Item>),
    body: (f32, i32, f32),
    entities: usize,
    /// Where they lie.
    things: HashMap<i32, [f64; 3]>,
    /// The number of things that lie on the ground among the kinds of entities.
    stack: u16,
    died: bool,
}

impl Life {
    fn begin(jar: &Path, data: &Path, world: &Path) -> Self {
        let options = Options {
            jar: jar.to_owned(),
            data: data.to_owned(),
            world: world.to_owned(),
            player: "Frost".into(),
            seed: 1234,
            buildings: true,
            mode: 0,
            difficulty: 2,
            hardcore: false,
            commands: true,
            distance: 3,
            begin: || {},
        };
        let server = Server::start(options);
        let News::Ready(port) = server.news.recv().unwrap() else { panic!("it did not start") };
        let connection = Connection::open(frost_net::Options {
            host: "127.0.0.1".into(),
            port,
            name: "Frost".into(),
            view_distance: 3,
            language: "en_us".into(),
            relays: Vec::new(),
            transferred: false,
            cookies: Default::default(),
            account: None,
            own: true,
            guided: None,
        });
        let names = std::fs::read_to_string(data.join("registries.json")).unwrap();
        let names: serde_json::Value = serde_json::from_str(&names).unwrap();
        let stack = names["entity_type"].as_array().unwrap().iter().position(|n| n == "item").unwrap() as u16;
        let mut life = Life {
            _server: server,
            connection: connection.unwrap(),
            position: [0.0; 3],
            chunks: HashMap::new(),
            blocks: HashMap::new(),
            window: Default::default(),
            body: Default::default(),
            entities: 0,
            things: HashMap::new(),
            stack,
            died: false,
        };
        assert!(life.wait(60.0, |l| l.chunks.len() >= 25 && l.body.0 == 20.0));
        life
    }

    fn wait(&mut self, most: f64, enough: impl Fn(&Self) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs_f64(most);
        while !enough(self) {
            let Some(left) = end.checked_duration_since(Instant::now()) else { return false };
            match self.connection.events.recv_timeout(left) {
                Ok(Event::Chunk { pos, chunk, .. }) => drop(self.chunks.insert(pos, chunk)),
                Ok(Event::Blocks(blocks)) => self.blocks.extend(blocks),
                Ok(Event::Container { id, state, items, carried }) => self.window = (id, state, items, carried),
                Ok(Event::Health { health, food, saturation }) => self.body = (health, food, saturation),
                Ok(Event::EntityAdded { id, kind, position, .. }) if kind == self.stack => {
                    self.entities += 1;
                    self.things.insert(id, position);
                }
                Ok(Event::Entity(id, Change::Placed { position, .. })) => {
                    self.things.entry(id).and_modify(|p| *p = position);
                }
                Ok(Event::EntitiesRemoved(gone)) => self.things.retain(|id, _| !gone.contains(id)),
                Ok(Event::Died(_)) => self.died = true,
                Ok(Event::Teleport { id, to }) => {
                    self.position = to.position;
                    self.connection.send(&send::accept_teleport(id, to.position, to.yaw, to.pitch));
                }
                Ok(Event::Closed(why)) => panic!("{why:?}"),
                _ => {}
            }
        }
        true
    }

    fn pause(&mut self, seconds: f64) {
        self.wait(seconds, |_| false);
    }

    fn say(&mut self, text: &str) {
        self.connection.send(&send::command(text));
        self.pause(0.3);
    }

    fn block(&self, pos: [i32; 3]) -> u16 {
        let [x, y, z] = pos;
        let section = || &self.chunks[&[x >> 4, z >> 4]].sections[((y >> 4) + 4) as usize];
        let index = frost_world::Blocks::index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize);
        self.blocks.get(&pos).copied().unwrap_or_else(|| section().blocks.get(index))
    }

    fn click(&mut self, slot: i16, button: u8, kind: Click) {
        self.connection.send(&send::click(self.window.0, self.window.1, slot, button, kind));
        self.pause(0.15);
    }

    /// How many of an item the player has.
    fn count(&self, id: u16) -> i32 {
        self.window.2.iter().flatten().filter(|i| i.id == id).map(|i| i.count).sum()
    }

    fn mine(&mut self, pos: [i32; 3], seconds: f64) {
        self.connection.send(&send::dig(Dig::Start, pos, 1, 1));
        self.pause(seconds);
        self.connection.send(&send::dig(Dig::Finish, pos, 1, 2));
        self.pause(0.2);
    }

    /// Falls as fast as the server lets it.
    fn fall(&mut self, blocks: i32) {
        let [x, y, z] = self.position;
        self.say(&format!("tp {x} {} {z}", y + f64::from(blocks)));
        for i in (0..=blocks * 2).rev() {
            self.connection.send(&send::moved(Some([x, y + f64::from(i) / 2.0, z]), None, u8::from(i == 0)));
        }
        self.position = [x, y, z];
    }
}

fn main() {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [jar, data, world] = [&args[0], &args[1], &args[2]];
    assert!(!world.exists(), "it has to be a new world");
    let read = |name: &str| std::fs::read_to_string(data.join(name)).unwrap();
    let table = frost_world::BlockTable::parse(&read("blocks.json")).unwrap();
    let names: serde_json::Value = serde_json::from_str(&read("registries.json")).unwrap();
    let item = |name: &str| names["item"].as_array().unwrap().iter().position(|n| n == name).unwrap() as u16;
    let mut life = Life::begin(jar, data, world);
    let feet = life.position.map(|v| v.floor() as i32);

    // By hand: the ground two blocks away.
    let top = |life: &Life, x, z| (-64..320).rev().map(|y| [x, y, z]).find(|p| !table.state(life.block(*p)).is(32)).unwrap();
    let flat = |life: &Life, x| (0..3).all(|i| top(life, x + i, feet[2])[1] == top(life, x, feet[2])[1]);
    let x = (feet[0] - 24..feet[0] + 24).find(|x| flat(&life, *x)).unwrap();
    let ground = top(&life, x + 1, feet[2]);
    let beside = format!("tp {} {} {}", f64::from(x) + 0.5, ground[1] + 1, f64::from(feet[2]) + 0.5);
    let hole = format!("tp {} {} {}", f64::from(x) + 1.5, ground[1], f64::from(feet[2]) + 0.5);
    life.say(&beside);
    println!("mines {} at {ground:?}, stands at {:?}", table.block(life.block(ground)).name, life.position);
    life.mine(ground, 1.2);
    assert_eq!(life.block(ground), 0);
    assert!(life.entities >= 1, "nothing fell out");
    life.say(&hole);
    assert!(life.wait(3.0, |l| l.window.2.iter().any(Option::is_some)), "nothing was picked up");
    println!("picked up {:?}", life.window.2.iter().flatten().collect::<Vec<_>>());

    life.say(&beside);

    // Stone by hand gives nothing, with a pickaxe it gives cobblestone.
    let on = [ground[0], ground[1] - 1, ground[2]];
    let (stone, cobble, pick) = (item("stone"), item("cobblestone"), item("wooden_pickaxe"));
    life.say("give stone 2");
    life.say("give wooden_pickaxe 1");
    let slot = |life: &Life, id: u16| (0..9).find(|i| life.window.2[36 + i].as_ref().is_some_and(|i| i.id == id)).unwrap();
    for (hold, seconds, gives) in [(None, 7.6, 0), (Some(pick), 1.2, 1)] {
        let held = slot(&life, stone);
        life.connection.send(&Writer::packet(54).i16(held as i16));
        life.connection.send(&send::use_item_on(on, 1, [0.5, 1.0, 0.5], false, 3));
        life.pause(0.2);
        assert_eq!(table.block(life.block(ground)).name, "stone");
        let held = hold.map_or(8, |id| slot(&life, id));
        life.connection.send(&Writer::packet(54).i16(held as i16));
        life.mine(ground, 0.3);
        assert_eq!(table.block(life.block(ground)).name, "stone", "too fast");
        life.mine(ground, seconds);
        assert_eq!(life.block(ground), 0, "with {hold:?}");
        life.say(&hole);
        life.pause(1.0);
        assert_eq!(life.count(cobble), gives);
        life.say(&beside);
    }
    assert_eq!(life.count(stone), 0);
    let worn = life.window.2.iter().flatten().find(|i| i.id == pick).unwrap().damage();
    assert_eq!(worn, 1);

    // Planks from logs, a table from planks, and with the table a pickaxe.
    let (log, planks, bench) = (item("oak_log"), item("oak_planks"), item("crafting_table"));
    life.say("give oak_log 3");
    let from = 36 + slot(&life, log) as i16;
    life.click(from, 0, Click::Pickup);
    life.click(1, 0, Click::Pickup);
    life.click(0, 0, Click::Quick);
    assert_eq!((life.count(log), life.count(planks)), (0, 12));
    let from = life.window.2.iter().position(|i| i.as_ref().is_some_and(|i| i.id == planks)).unwrap() as i16;
    life.click(from, 0, Click::Pickup);
    life.click(-999, 4, Click::Drag);
    (1..5).for_each(|i| life.click(i, 5, Click::Drag));
    life.click(-999, 6, Click::Drag);
    assert_eq!(life.window.2[0].as_ref().map(|i| i.id), Some(bench));
    life.click(0, 0, Click::Swap);
    life.click(from, 0, Click::Pickup);
    // Slot 0 of the hotbar is full, so the table stays where it was made.
    assert_eq!((life.count(planks), life.count(bench)), (12, 1));
    life.click(0, 0, Click::Quick);
    assert_eq!((life.count(planks), life.count(bench)), (8, 1));
    let held = slot(&life, bench);
    life.connection.send(&Writer::packet(54).i16(held as i16));
    life.connection.send(&send::use_item_on(on, 1, [0.5, 1.0, 0.5], false, 4));
    life.connection.send(&send::use_item_on(ground, 1, [0.5, 1.0, 0.5], false, 5));
    life.pause(0.3);
    assert_eq!((life.window.0 > 0, life.window.2.len()), (true, 46), "the table is open");
    println!("the table is open: {} slots", life.window.2.len());
    life.connection.send(&send::close_container(life.window.0));
    life.pause(0.2);
    assert_eq!(life.window.0, 0);

    // Seven of ten blocks hurt.
    life.fall(10);
    assert!(life.wait(2.0, |l| l.body.0 < 20.0));
    println!("after ten blocks: {:?}", life.body);
    assert_eq!(life.body.0, 13.0);
    life.say("give golden_apple 1");
    let apple = item("golden_apple");
    let held = slot(&life, apple);
    life.connection.send(&Writer::packet(54).i16(held as i16));
    life.connection.send(&send::use_item(6, 0.0, 0.0));
    life.pause(1.0);
    assert_eq!(life.count(apple), 1);
    assert!(life.wait(1.5, |l| l.count(apple) == 0));
    assert!(life.wait(20.0, |l| l.body.0 >= 15.0), "{:?}", life.body);
    println!("after eating: {:?}", life.body);

    // The end, and what was in the bag lies there.
    life.fall(40);
    assert!(life.wait(2.0, |l| l.died && l.body.0 == 0.0));
    life.pause(0.3);
    assert_eq!(life.window.2.iter().flatten().count(), 0);
    life.connection.send(&send::respawn());
    assert!(life.wait(2.0, |l| l.body.0 == 20.0));
    // They have scattered.
    life.say(&beside);
    life.pause(2.5);
    for _ in 0..80 {
        let away = |p: &[f64; 3]| (0..3).map(|i| (p[i] - life.position[i]).powi(2)).sum::<f64>();
        let near = life.things.values().filter(|p| away(p) < 400.0).min_by(|a, b| away(a).total_cmp(&away(b)));
        let Some([x, y, z]) = near.copied() else { break };
        life.say(&format!("tp {x} {y} {z}"));
    }
    assert!(life.wait(5.0, |l| l.count(pick) == 1), "{:?}", life.window.2);
    println!("a new life with the old things");

    // Two chests become one, and what is in it is still there after leaving.
    life.say(&format!("tp {} {} {}", f64::from(x) + 0.5, ground[1] + 1, f64::from(feet[2]) + 0.5));
    let place = |life: &mut Life, name: &str, on: [i32; 3]| {
        life.say(&format!("give {name} 1"));
        life.connection.send(&Writer::packet(54).i16(slot(life, item(name)) as i16));
        life.connection.send(&send::use_item_on(on, 1, [0.5, 1.0, 0.5], false, 7));
        life.pause(0.3);
    };
    let floor = |life: &Life, dx: i32, dz: i32| top(life, x + dx, feet[2] + dz);
    let up = |p: [i32; 3]| [p[0], p[1] + 1, p[2]];
    // The player looks to the south, so chests side by side are next to each other from west to east.
    let pairs = (-9..100).map(|i| (floor(&life, i % 10 / 2 * 2 - 4, i / 10 - 5), floor(&life, i % 10 / 2 * 2 - 3, i / 10 - 5)));
    let mut pairs = pairs.filter(|(a, b)| a[1] == b[1] && (a[1] - ground[1]).abs() < 3 && *a != ground && *b != ground);
    let (one, other) = pairs.find(|(a, _)| a[2] != feet[2]).unwrap();
    place(&mut life, "chest", one);
    let kind = |life: &Life, p: [i32; 3]| table.property(life.block(p), "type").map(str::to_owned);
    assert_eq!(kind(&life, up(one)).as_deref(), Some("single"));
    {
        place(&mut life, "chest", other);
        println!("chests: {:?} {:?}", kind(&life, up(one)), kind(&life, up(other)));
        assert_ne!(kind(&life, up(one)), kind(&life, up(other)));
    }
    life.connection.send(&send::use_item_on(up(one), 1, [0.5, 1.0, 0.5], false, 8));
    life.pause(0.3);
    let size = 54;
    assert_eq!(life.window.2.len(), size + 36);
    let from = life.window.2.iter().position(|i| i.as_ref().is_some_and(|i| i.id == pick)).unwrap();
    assert!(from >= size);
    life.click(from as i16, 0, Click::Quick);
    assert_eq!(life.window.2[0].as_ref().map(|i| i.id), Some(pick));
    life.connection.send(&send::close_container(life.window.0));

    // Iron from its ore, with two planks as fuel.
    let hearth = floor(&life, -1, 0);
    place(&mut life, "furnace", hearth);
    life.say("give raw_iron 1");
    life.say("give oak_planks 2");
    life.connection.send(&send::use_item_on(up(hearth), 1, [0.5, 1.0, 0.5], false, 9));
    life.pause(0.3);
    assert_eq!(life.window.2.len(), 39);
    for name in ["raw_iron", "oak_planks"] {
        let from = life.window.2.iter().rposition(|i| i.as_ref().is_some_and(|i| i.id == item(name))).unwrap();
        life.click(from as i16, 0, Click::Quick);
    }
    println!("in the furnace: {:?}", &life.window.2[..3]);
    let start = Instant::now();
    assert!(life.wait(12.0, |l| l.window.2[2].as_ref().is_some_and(|i| i.id == item("iron_ingot"))));
    println!("iron after {:?}", start.elapsed());
    assert_eq!(table.property(life.block(up(hearth)), "lit"), Some("true"));
    drop(life);

    let mut life = Life::begin(jar, data, world);
    life.connection.send(&send::use_item_on(up(one), 1, [0.5, 1.0, 0.5], false, 1));
    life.pause(0.3);
    assert_eq!(life.window.2[0].as_ref().map(|i| (i.id, i.damage())), Some((pick, 1)));
    // Without its half it is a small one, and what was in the first half falls out.
    life.connection.send(&send::use_item_on(up(hearth), 1, [0.5, 1.0, 0.5], false, 2));
    life.pause(0.3);
    assert_eq!(life.window.2[2].as_ref().map(|i| i.id), Some(item("iron_ingot")));
    life.say("gamemode creative");
    life.entities = 0;
    life.connection.send(&send::dig(Dig::Start, up(one), 1, 3));
    life.connection.send(&send::dig(Dig::Start, up(hearth), 1, 3));
    life.pause(0.5);
    println!("{} stacks fell out", life.entities);
    assert!(life.entities >= 2);
    assert_eq!(kind(&life, up(other)).as_deref(), Some("single"));
    println!("everything holds");
}
