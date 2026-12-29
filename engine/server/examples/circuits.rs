//! Builds small circuits on Frost's own server and watches what they do and when: `circuits <client.jar> <folder of
//! engine/prepare> <folder for a new world>`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use frost_net::{Connection, Event, Item, send};
use frost_server::play::{News, Options, Server};
use frost_world::BlockTable;

type Pos = [i32; 3];

struct Life {
    _server: Server,
    connection: Connection,
    table: BlockTable,
    names: serde_json::Value,
    position: [f64; 3],
    items: Vec<Option<Item>>,
    container: i32,
    blocks: HashMap<Pos, u16>,
    /// When a block became what, since the last look.
    seen: Vec<(Instant, Pos, u16)>,
    /// Kinds of what has appeared, and sounds with their pitch.
    came: Vec<String>,
    heard: Vec<(String, f32)>,
    /// Where the circuits stand.
    corner: Pos,
}

impl Life {
    fn begin(jar: &Path, data: &Path, world: &Path) -> Self {
        let options = Options {
            jar: jar.to_owned(),
            data: data.to_owned(),
            world: world.to_owned(),
            player: "Frost".into(),
            seed: 1234,
            buildings: false,
            mode: 1,
            difficulty: 0,
            hardcore: false,
            commands: true,
            distance: 4,
            begin: || {},
        };
        let server = Server::start(options);
        let News::Ready(port) = server.news.recv().unwrap() else { panic!("it did not start") };
        let connection = Connection::open(frost_net::Options {
            host: "127.0.0.1".into(),
            port,
            name: "Frost".into(),
            view_distance: 4,
            language: "en_us".into(),
            relays: Vec::new(),
            transferred: false,
            cookies: Default::default(),
            account: None,
            own: true,
            guided: None,
        });
        let read = |name: &str| std::fs::read_to_string(data.join(name)).unwrap();
        let mut life = Life {
            _server: server,
            connection: connection.unwrap(),
            table: BlockTable::parse(&read("blocks.json")).unwrap(),
            names: serde_json::from_str(&read("registries.json")).unwrap(),
            position: [0.0; 3],
            items: Vec::new(),
            container: 0,
            blocks: HashMap::new(),
            seen: Vec::new(),
            came: Vec::new(),
            heard: Vec::new(),
            corner: [0; 3],
        };
        life.wait(5.0, |_| false);
        life
    }

    fn wait(&mut self, most: f64, enough: impl Fn(&Self) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs_f64(most);
        while !enough(self) {
            let Some(left) = end.checked_duration_since(Instant::now()) else { return false };
            match self.connection.events.recv_timeout(left) {
                Ok(Event::Blocks(all)) => {
                    for (pos, state) in all {
                        if self.blocks.insert(pos, state) != Some(state) {
                            self.seen.push((Instant::now(), pos, state));
                        }
                    }
                }
                Ok(Event::Container { id, items, .. }) => (self.container, self.items) = (id, items),
                Ok(Event::EntityAdded { kind, .. }) => self.came.push(self.word("entity_type", kind)),
                Ok(Event::Sound { id: Some(id), pitch, .. }) => self.heard.push((self.word("sound_event", id), pitch)),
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

    fn word(&self, list: &str, id: u16) -> String {
        self.names[list][usize::from(id)].as_str().unwrap_or_default().to_owned()
    }

    fn at(&self, [x, y, z]: Pos) -> Pos {
        [self.corner[0] + x, self.corner[1] + y, self.corner[2] + z]
    }

    fn put(&mut self, pos: Pos, what: &str) {
        let [x, y, z] = self.at(pos);
        self.connection.send(&send::command(&format!("setblock {x} {y} {z} {what}")));
        self.wait(0.1, |_| false);
    }

    fn value(&self, pos: Pos, key: &str) -> &str {
        let state = self.blocks.get(&self.at(pos)).copied().unwrap_or(0);
        self.table.property(state, key).unwrap_or("nothing")
    }

    fn name(&self, pos: Pos) -> &str {
        &self.table.block(self.blocks.get(&self.at(pos)).copied().unwrap_or(0)).name
    }

    fn is(&mut self, pos: Pos, name: &str) {
        assert!(self.wait(3.0, |l| l.name(pos) == name), "{pos:?} is {} and not {name}", self.name(pos));
    }

    /// Opens a box and puts things from the bag in, or only looks. Says how many there are of it then.
    fn stock(&mut self, pos: Pos, slots: usize, item: &str, give: i32) -> i32 {
        if give > 0 {
            self.connection.send(&send::command(&format!("give {item} {give}")));
            self.wait(0.5, |_| false);
        }
        self.container = 0;
        self.touch(pos);
        assert!(self.wait(2.0, |l| l.container != 0), "{pos:?} does not open");
        let is = |l: &Self, i: &Option<Item>| i.as_ref().is_some_and(|i| l.word("item", i.id) == item);
        if give > 0 {
            let slot = (slots..self.items.len()).find(|s| is(self, &self.items[*s])).expect("it is in the bag");
            self.connection.send(&send::click(self.container, 0, slot as i16, 0, send::Click::Quick));
            self.wait(0.3, |_| false);
        }
        let count = self.items[..slots].iter().filter(|i| is(self, i)).flatten().map(|i| i.count).sum();
        self.connection.send(&send::close_container(self.container));
        self.wait(0.2, |_| false);
        count
    }

    /// Waits for a value.
    fn becomes(&mut self, pos: Pos, key: &str, value: &str) {
        let good = self.wait(3.0, |l| l.value(pos, key) == value);
        assert!(
            good,
            "{key} at {pos:?} is {} and not {value}, seen {:?}, the player is at {:?}",
            self.value(pos, key),
            self.seen,
            self.position
        );
    }

    /// The right mouse button.
    fn touch(&mut self, pos: Pos) {
        self.seen.clear();
        self.connection.send(&send::use_item_on(self.at(pos), 1, [0.5, 0.5, 0.5], false, 1));
    }

    /// When the block at a place first had a value, since the last touch.
    fn when(&self, pos: Pos, key: &str, value: &str) -> Instant {
        let pos = self.at(pos);
        let found = self.seen.iter().find(|s| s.1 == pos && self.table.property(s.2, key) == Some(value));
        found.unwrap_or_else(|| panic!("{key} never was {value}")).0
    }

    fn to(&mut self, [x, y, z]: [f64; 3]) {
        let c = self.corner.map(f64::from);
        self.connection.send(&send::command(&format!("tp {} {} {}", c[0] + x, c[1] + y, c[2] + z)));
        self.wait(0.4, |_| false);
    }
}

/// Whether two moments are as many ticks apart as they should be. The computer may be busy, so not to the tick.
fn apart(from: Instant, to: Instant, ticks: u32) {
    let took = to.duration_since(from).as_secs_f64() * 20.0;
    println!("  {took:.1} ticks, {ticks} expected");
    assert!((took - f64::from(ticks)).abs() < 1.9, "{took} ticks and not {ticks}");
}

/// Pistons, hoppers and what else moves things. In a second row, away from the first circuits.
fn machines(life: &mut Life) {
    let old = life.corner;
    life.corner = [old[0], old[1] + 20, old[2]];
    for (x, z) in (0..20).flat_map(|x| (0..14).map(move |z| (x, z))) {
        let [x, y, z] = life.at([x, 0, z]);
        life.connection.send(&send::command(&format!("setblock {x} {y} {z} stone")));
    }
    life.to([2.5, 1.0, 3.5]);
    life.wait(1.0, |_| false);

    println!("pistons push and pull");
    life.put([1, 1, 1], "lever[face=floor,facing=north]");
    life.put([2, 1, 1], "sticky_piston[facing=east]");
    for x in 3..6 {
        life.put([x, 1, 1], ["gold_block", "iron_block", "dirt"][x as usize - 3]);
    }
    life.put([6, 1, 1], "dandelion");
    life.touch([1, 1, 1]);
    life.is([3, 1, 1], "piston_head");
    for (x, name) in [(4, "gold_block"), (5, "iron_block"), (6, "dirt")] {
        life.is([x, 1, 1], name);
    }
    let base = life.at([2, 1, 1]);
    let base = life.seen.iter().find(|s| s.1 == base).unwrap().0;
    let place = life.at([3, 1, 1]);
    let head = life.table.find("piston_head").map(|s| life.table.state(s).block);
    let end = life.seen.iter().find(|s| s.1 == place && Some(life.table.state(s.2).block) == head).unwrap().0;
    apart(base, end, 3);
    life.touch([1, 1, 1]);
    life.is([3, 1, 1], "gold_block");
    life.is([4, 1, 1], "air");
    life.is([5, 1, 1], "iron_block");
    life.becomes([2, 1, 1], "extended", "false");
    // A short pulse leaves the block behind.
    life.put([1, 1, 1], "observer[facing=west]");
    life.put([0, 1, 1], "dirt");
    life.is([4, 1, 1], "gold_block");
    life.becomes([2, 1, 1], "extended", "false");
    life.is([3, 1, 1], "air");
    // Power above it counts too, and it does not push obsidian.
    life.put([8, 1, 1], "piston[facing=east]");
    life.put([9, 2, 1], "redstone_block");
    life.becomes([8, 1, 1], "extended", "true");
    life.put([9, 2, 1], "air");
    life.becomes([8, 1, 1], "extended", "false");
    life.put([9, 1, 1], "obsidian");
    life.put([8, 2, 1], "redstone_block");
    life.wait(0.5, |_| false);
    assert_ne!(life.value([8, 1, 1], "extended"), "true");

    println!("a chest, a hopper and another chest");
    life.to([7.5, 1.0, 6.5]);
    life.put([6, 1, 4], "chest");
    life.put([5, 1, 4], "hopper[facing=east]");
    life.put([5, 2, 4], "chest");
    life.put([4, 1, 4], "redstone_block");
    life.becomes([5, 1, 4], "enabled", "false");
    assert_eq!(life.stock([5, 2, 4], 27, "cobblestone", 20), 20);
    life.wait(1.0, |_| false);
    assert_eq!(life.stock([5, 1, 4], 5, "cobblestone", 0), 0, "a hopper with power stands still");
    life.put([4, 1, 4], "air");
    let begun = Instant::now();
    life.wait(4.0, |_| false);
    let there = life.stock([6, 1, 4], 27, "cobblestone", 0);
    let expected = begun.elapsed().as_secs_f64() * 2.5;
    println!("  {there} came over in {:.1} s", begun.elapsed().as_secs_f64());
    assert!((f64::from(there) - expected).abs() < 3.0, "{there} and not {expected}");
    life.wait(6.0, |_| false);
    assert_eq!(life.stock([6, 1, 4], 27, "cobblestone", 0), 20, "nothing is lost");

    println!("droppers and dispensers");
    life.put([10, 1, 4], "dropper[facing=east]");
    life.put([11, 1, 4], "chest");
    life.put([9, 1, 4], "lever[face=floor,facing=north]");
    assert_eq!(life.stock([10, 1, 4], 9, "cobblestone", 3), 3);
    life.touch([9, 1, 4]);
    life.wait(0.6, |_| false);
    assert_eq!(life.stock([11, 1, 4], 27, "cobblestone", 0), 1);
    life.put([10, 1, 7], "dispenser[facing=east]");
    life.put([9, 1, 7], "lever[face=floor,facing=north]");
    assert_eq!(life.stock([10, 1, 7], 9, "arrow", 1), 1);
    life.came.clear();
    life.touch([9, 1, 7]);
    assert!(life.wait(2.0, |l| l.came.iter().any(|k| k == "arrow")), "{:?}", life.came);
    life.stock([10, 1, 7], 9, "water_bucket", 1);
    life.touch([9, 1, 7]);
    life.wait(0.4, |_| false);
    life.touch([9, 1, 7]);
    life.is([11, 1, 7], "water");
    assert_eq!(life.stock([10, 1, 7], 9, "bucket", 0), 1);
    life.touch([9, 1, 7]);
    life.wait(0.4, |_| false);
    life.touch([9, 1, 7]);
    life.is([11, 1, 7], "air");

    println!("note blocks and TNT");
    life.put([14, 0, 4], "gold_block");
    life.put([14, 1, 4], "note_block[note=11]");
    life.to([12.5, 1.0, 5.5]);
    life.heard.clear();
    life.touch([14, 1, 4]);
    assert!(life.wait(1.0, |l| l.heard.iter().any(|h| h.0 == "block.note_block.bell" && h.1 == 1.0)), "{:?}", life.heard);
    life.heard.clear();
    life.put([15, 1, 4], "redstone_block");
    assert!(life.wait(1.0, |l| !l.heard.is_empty()), "power plays it as well");
    life.to([3.5, 1.0, 11.5]);
    life.put([17, 1, 10], "tnt");
    life.put([18, 1, 10], "tnt");
    life.came.clear();
    life.seen.clear();
    life.put([17, 2, 10], "redstone_block");
    life.is([17, 1, 10], "air");
    let place = life.at([17, 1, 10]);
    let lit = life.seen.iter().rfind(|s| s.1 == place && s.2 == 0).unwrap().0;
    assert!(life.wait(6.0, |l| l.name([17, 0, 10]) == "air"), "a hole in the floor");
    apart(lit, Instant::now(), 80);
    let two = |l: &Life| l.came.iter().filter(|k| *k == "tnt").count() == 2;
    assert!(life.wait(1.0, two), "one lights the other: {:?}", life.came);
    life.wait(2.0, |_| false);
    life.corner = old;
}

fn main() {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [jar, data, world] = [&args[0], &args[1], &args[2]];
    assert!(!world.exists(), "it has to be a new world");
    let mut life = Life::begin(jar, data, world);
    life.corner = [life.position[0].floor() as i32, 200, life.position[2].floor() as i32];
    for (x, z) in (0..20).flat_map(|x| (0..14).map(move |z| (x, z))) {
        let [x, y, z] = life.at([x, 0, z]);
        life.connection.send(&send::command(&format!("setblock {x} {y} {z} stone")));
    }
    life.to([8.5, 1.0, 2.5]);
    life.wait(1.0, |_| false);

    println!("dust loses one with each block");
    life.put([0, 1, 0], "lever[face=floor,facing=north]");
    for x in 1..17 {
        life.put([x, 1, 0], "redstone_wire");
    }
    life.put([15, 0, 0], "redstone_lamp");
    life.put([17, 1, 0], "redstone_lamp");
    life.to([3.5, 1.0, 1.5]);
    life.touch([0, 1, 0]);
    life.becomes([1, 1, 0], "power", "15");
    life.becomes([15, 1, 0], "power", "1");
    life.becomes([16, 1, 0], "power", "0");
    life.becomes([15, 0, 0], "lit", "true");
    assert_ne!(life.value([17, 1, 0], "lit"), "true");
    assert_eq!([life.value([5, 1, 0], "east"), life.value([5, 1, 0], "north")], ["side", "none"]);
    life.touch([0, 1, 0]);
    life.becomes([1, 1, 0], "power", "0");
    life.becomes([15, 0, 0], "lit", "false");
    apart(life.when([1, 1, 0], "power", "0"), life.when([15, 0, 0], "lit", "false"), 4);

    println!("a torch turns it around, repeaters wait");
    life.to([5.5, 1.0, 5.5]);
    life.put([2, 1, 4], "stone");
    life.put([1, 1, 4], "lever[face=wall,facing=west]");
    life.put([3, 1, 4], "redstone_wall_torch[facing=east]");
    life.put([4, 1, 4], "repeater[facing=west,delay=4]");
    life.put([5, 1, 4], "redstone_wire");
    life.becomes([5, 1, 4], "power", "15");
    life.touch([1, 1, 4]);
    life.becomes([5, 1, 4], "power", "0");
    let torch = life.when([3, 1, 4], "lit", "false");
    apart(life.when([1, 1, 4], "powered", "true"), torch, 2);
    apart(torch, life.when([5, 1, 4], "power", "0"), 8);
    life.touch([4, 1, 4]);
    life.becomes([4, 1, 4], "delay", "1");
    life.put([4, 1, 5], "redstone_block");
    life.put([4, 1, 5], "repeater[facing=south,powered=false]");
    life.put([4, 1, 6], "redstone_block");
    life.becomes([4, 1, 4], "locked", "true");
    life.touch([1, 1, 4]);
    life.becomes([3, 1, 4], "lit", "true");
    life.wait(0.5, |_| false);
    assert_eq!(life.value([4, 1, 4], "powered"), "false", "a locked repeater keeps what it has");
    life.put([4, 1, 6], "air");
    life.becomes([4, 1, 4], "powered", "true");

    println!("dust climbs, and not through what covers it");
    life.put([8, 1, 4], "redstone_block");
    life.put([9, 1, 4], "redstone_wire");
    life.put([10, 1, 4], "stone");
    life.put([10, 2, 4], "redstone_wire");
    life.becomes([10, 2, 4], "power", "14");
    life.becomes([9, 1, 4], "east", "up");
    life.put([9, 2, 4], "stone");
    life.becomes([10, 2, 4], "power", "0");
    life.becomes([9, 1, 4], "east", "side");

    println!("buttons, plates, doors, observers");
    life.to([9.5, 1.0, 8.5]);
    life.put([8, 1, 7], "stone_button[face=floor,facing=north]");
    life.put([9, 1, 7], "iron_trapdoor[half=bottom,facing=north]");
    life.touch([8, 1, 7]);
    life.becomes([9, 1, 7], "open", "true");
    life.becomes([9, 1, 7], "open", "false");
    apart(life.when([9, 1, 7], "open", "true"), life.when([9, 1, 7], "open", "false"), 20);
    life.put([12, 1, 7], "stone_pressure_plate");
    life.put([13, 1, 7], "redstone_lamp");
    life.to([12.5, 1.0, 7.5]);
    life.becomes([13, 1, 7], "lit", "true");
    life.to([9.5, 1.0, 8.5]);
    life.becomes([13, 1, 7], "lit", "false");
    life.put([12, 1, 9], "observer[facing=west]");
    life.put([13, 1, 9], "redstone_lamp");
    life.wait(0.5, |_| false);
    life.seen.clear();
    life.put([11, 1, 9], "stone");
    life.becomes([12, 1, 9], "powered", "true");
    life.becomes([12, 1, 9], "powered", "false");
    apart(life.when([12, 1, 9], "powered", "true"), life.when([12, 1, 9], "powered", "false"), 2);

    println!("a comparator reads a chest");
    life.to([5.5, 1.0, 10.5]);
    life.put([2, 1, 10], "chest");
    life.put([3, 1, 10], "comparator[facing=west]");
    life.put([4, 1, 10], "redstone_wire");
    life.connection.send(&send::command("give cobblestone 64"));
    life.wait(0.5, |_| false);
    life.touch([2, 1, 10]);
    assert!(life.wait(2.0, |l| l.container != 0), "the chest");
    let stone = |i: &Option<Item>| i.as_ref().is_some_and(|i| life.names["item"][usize::from(i.id)] == "cobblestone");
    let slot = life.items.iter().position(stone).expect("the stones");
    life.connection.send(&send::click(life.container, 0, slot as i16, 0, send::Click::Quick));
    // One full slot of 27 is a little more than nothing.
    life.becomes([4, 1, 10], "power", "1");
    life.connection.send(&send::close_container(life.container));
    // A cake counts double, and what comes from the side is taken off.
    life.put([2, 1, 10], "cake");
    life.becomes([4, 1, 10], "power", "14");
    life.put([3, 1, 11], "redstone_wire");
    for x in 4..9 {
        life.put([x, 1, 11], "air");
    }
    life.put([3, 1, 12], "redstone_block");
    life.becomes([4, 1, 10], "power", "0");
    life.touch([3, 1, 10]);
    life.becomes([3, 1, 10], "mode", "subtract");
    life.put([3, 1, 12], "air");
    life.becomes([4, 1, 10], "power", "14");

    machines(&mut life);

    println!("a clock goes on, also after a restart");
    life.to([14.5, 1.0, 12.5]);
    life.put([15, 1, 4], "redstone_wire");
    life.put([16, 1, 4], "repeater[facing=west,delay=2]");
    life.put([17, 1, 4], "redstone_wire");
    life.put([17, 1, 5], "redstone_wire");
    life.put([16, 1, 5], "repeater[facing=east,delay=2]");
    life.put([15, 1, 5], "redstone_wire");
    life.put([14, 1, 4], "redstone_block");
    life.wait(0.05, |_| false);
    life.put([14, 1, 4], "air");
    let runs = |life: &mut Life| {
        life.seen.clear();
        life.wait(3.0, |_| false);
        let place = life.at([16, 1, 4]);
        life.seen.iter().filter(|s| s.1 == place).count()
    };
    let before = runs(&mut life);
    println!("  {before} changes in three seconds");
    assert!(before >= 6);
    let corner = life.corner;
    drop(life);
    let mut life = Life::begin(jar, data, world);
    life.corner = corner;
    let after = runs(&mut life);
    println!("  {after} after coming back");
    assert!(after >= 6);
    println!("everything holds");
}
