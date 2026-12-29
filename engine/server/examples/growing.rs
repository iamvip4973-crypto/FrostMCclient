//! Farms on Frost's own server: fields, trees, reeds, bone meal, tools on blocks:
//! `growing <client.jar> <folder of engine/prepare> <folder for a new world>`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use frost_net::{Connection, Event, Item, Writer, send};
use frost_server::play::{News, Options, Server};
use frost_world::BlockTable;

/// The height of the field, above everything else.
const FIELD: i32 = 150;

struct Farm {
    _server: Server,
    connection: Connection,
    table: BlockTable,
    names: serde_json::Value,
    blocks: HashMap<[i32; 3], u16>,
    chunks: HashSet<[i32; 2]>,
    items: Vec<Option<Item>>,
    fallen: u32,
}

impl Farm {
    fn wait(&mut self, most: f64, enough: impl Fn(&Self) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs_f64(most);
        while !enough(self) {
            let Some(left) = end.checked_duration_since(Instant::now()) else { return false };
            match self.connection.events.recv_timeout(left) {
                Ok(Event::Chunk { pos, .. }) => drop(self.chunks.insert(pos)),
                Ok(Event::Blocks(blocks)) => self.blocks.extend(blocks),
                Ok(Event::Container { items, .. }) => self.items = items,
                Ok(Event::EntityAdded { .. }) => self.fallen += 1,
                Ok(Event::Teleport { id, to }) => {
                    self.connection.send(&send::accept_teleport(id, to.position, to.yaw, to.pitch));
                }
                Ok(Event::Closed(why)) => panic!("{why:?}"),
                _ => {}
            }
        }
        true
    }

    fn say(&mut self, text: &str) {
        self.connection.send(&send::command(text));
        self.wait(0.1, |_| false);
    }

    fn set(&mut self, [x, y, z]: [i32; 3], state: &str) {
        self.connection.send(&send::command(&format!("setblock {x} {} {z} {state}", FIELD + y)));
    }

    /// The name of a block, and with its properties.
    fn at(&self, [x, y, z]: [i32; 3]) -> &str {
        &self.table.block(self.blocks.get(&[x, FIELD + y, z]).copied().unwrap_or(0)).name
    }

    fn property(&self, [x, y, z]: [i32; 3], name: &str) -> &str {
        let state = self.blocks.get(&[x, FIELD + y, z]).copied().unwrap_or(0);
        self.table.property(state, name).unwrap_or("")
    }

    fn count(&self, name: &str) -> usize {
        self.blocks.iter().filter(|(p, s)| p[1] > FIELD && self.table.block(**s).name.ends_with(name)).count()
    }

    /// Uses an item on the top of a block.
    fn using(&mut self, item: &str, [x, y, z]: [i32; 3]) {
        let id = self.names["item"].as_array().unwrap().iter().position(|n| n == item).unwrap() as u16;
        let slot = |f: &Self| (0..9).find(|i| f.items.get(36 + i).is_some_and(|s| s.as_ref().is_some_and(|i| i.id == id)));
        if slot(self).is_none() {
            self.say(&format!("give {item} 1"));
        }
        let slot = slot(self).unwrap_or_else(|| panic!("no {item} in the hand"));
        self.connection.send(&Writer::packet(54).i16(slot as i16));
        self.connection.send(&send::use_item_on([x, FIELD + y, z], 1, [0.5, 1.0, 0.5], false, 2));
        self.wait(0.15, |_| false);
    }

    /// An empty field of dirt with a border.
    fn clear(&mut self) {
        self.say("gamerule random_tick_speed 0");
        let old: Vec<_> = self.blocks.iter().filter(|(p, s)| p[1] >= FIELD && **s != 0).map(|(p, _)| *p).collect();
        old.iter().for_each(|p| self.set([p[0], p[1] - FIELD, p[2]], "air"));
        for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
            self.set([x, 0, z], "dirt");
        }
        self.wait(1.0, |_| false);
    }
}

fn main() {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [jar, data, world] = [&args[0], &args[1], &args[2]];
    assert!(!world.exists(), "it has to be a new world");
    let read = |name: &str| std::fs::read_to_string(data.join(name)).unwrap();
    let options = Options {
        jar: jar.clone(),
        data: data.clone(),
        world: world.clone(),
        player: "Frost".into(),
        seed: 1234,
        buildings: true,
        mode: 1,
        difficulty: 0,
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
    let mut farm = Farm {
        _server: server,
        connection: connection.unwrap(),
        table: BlockTable::parse(&read("blocks.json")).unwrap(),
        names: serde_json::from_str(&read("registries.json")).unwrap(),
        blocks: HashMap::new(),
        chunks: HashSet::new(),
        items: Vec::new(),
        fallen: 0,
    };
    farm.say("gamemode creative");
    farm.say(&format!("tp 0.5 {} 0.5", FIELD + 3));
    let near = |f: &Farm| (-2..=1).all(|x| (-2..=1).all(|z| f.chunks.contains(&[x, z])));
    assert!(farm.wait(60.0, near), "no land");
    farm.clear();

    // A field with water in the middle: two hoed places, and the rest already hoed.
    farm.set([0, 0, 0], "water");
    farm.using("iron_hoe", [1, 0, 0]);
    farm.using("wheat_seeds", [1, 0, 0]);
    assert_eq!([farm.at([1, 0, 0]), farm.at([1, 1, 0])], ["farmland", "wheat"]);
    farm.using("bone_meal", [1, 1, 0]);
    println!("wheat after bone meal: age {}", farm.property([1, 1, 0], "age"));
    assert_ne!(farm.property([1, 1, 0], "age"), "0");
    farm.set([-1, 0, 0], "farmland");
    farm.set([-1, 1, 0], "pumpkin_stem");
    // Too far from the water.
    farm.set([6, 0, 6], "farmland");
    farm.set([0, 1, 1], "sugar_cane");
    farm.set([-5, 0, -5], "grass_block");
    farm.set([5, 1, -5], "bamboo_sapling");
    farm.say("gamerule random_tick_speed 1500");
    let begin = Instant::now();
    let ripe = farm.wait(60.0, |f| f.property([1, 1, 0], "age") == "7");
    assert!(ripe, "no ripe wheat: {} {} on {}", farm.at([1, 1, 0]), farm.property([1, 1, 0], "age"), farm.at([1, 0, 0]));
    println!("ripe wheat after {:.1?}, the ground has moisture {}", begin.elapsed(), farm.property([1, 0, 0], "moisture"));
    assert_eq!(farm.property([1, 0, 0], "moisture"), "7");
    assert!(farm.wait(60.0, |f| f.at([-1, 1, 0]) == "attached_pumpkin_stem" && f.count("pumpkin") == 1), "no pumpkin");
    assert!(farm.wait(60.0, |f| f.at([0, 3, 1]) == "sugar_cane"), "no sugar cane");
    assert!(farm.wait(60.0, |f| f.count("bamboo") >= 12), "bamboo: {}", farm.count("bamboo"));
    println!("a pumpkin, sugar cane, {} bamboo, {} grass blocks", farm.count("bamboo"), farm.blocks.len());
    farm.wait(3.0, |_| false);
    assert_eq!([farm.at([0, 4, 1]), farm.at([6, 0, 6])], ["air", "grass_block"]);
    assert_eq!(farm.at([5, 0, 5]), "grass_block");
    farm.say("gamerule random_tick_speed 0");
    let pumpkin = *farm.blocks.iter().find(|(_, s)| farm.table.block(**s).name == "pumpkin").unwrap().0;
    farm.set([pumpkin[0], pumpkin[1] - FIELD, pumpkin[2]], "air");
    farm.wait(0.3, |_| false);
    assert_eq!([farm.at([-1, 1, 0]), farm.property([-1, 1, 0], "age")], ["pumpkin_stem", "7"]);

    // Each kind of tree, and what happens to its leaves.
    let alone = ["oak", "birch", "spruce", "jungle", "acacia", "cherry", "poplar"].map(|t| (format!("{t}_sapling"), false));
    let four = ["dark_oak", "pale_oak", "spruce", "jungle"].map(|t| (format!("{t}_sapling"), true));
    let other = ["mangrove_propagule", "azalea", "brown_mushroom"].map(|t| (t.to_owned(), false));
    for (sapling, four) in alone.into_iter().chain(four).chain(other) {
        farm.clear();
        assert!(farm.wait(5.0, |f| f.count("") == f.count("air")), "the field is not empty");
        let places = [[0, 1, 0], [1, 1, 0], [0, 1, 1], [1, 1, 1]];
        places[..if four { 4 } else { 1 }].iter().for_each(|p| farm.set(*p, &sapling));
        let mut times = 0;
        while farm.at([0, 1, 0]) == sapling && times < 60 || times == 0 {
            farm.using("bone_meal", [0, 1, 0]);
            times += 1;
        }
        farm.wait(0.5, |_| false);
        let (logs, leaves) =
            (farm.count("log") + farm.count("mushroom_stem"), farm.count("leaves") + farm.count("mushroom_block"));
        println!("{sapling}, four: {four}: {logs} logs, {leaves} leaves after {times} times bone meal");
        assert!(logs >= 3 && leaves >= 10, "{:?}", farm.at([0, 1, 0]));
        if sapling == "oak_sapling" {
            farm.say("gamerule random_tick_speed 1500");
            farm.wait(4.0, |_| false);
            println!("{} leaves stay", farm.count("leaves"));
            assert!(farm.count("leaves") + 5 >= leaves, "leaves fall from a whole tree");
            let logs: Vec<_> =
                farm.blocks.iter().filter(|(_, s)| farm.table.block(**s).name == "oak_log").map(|(p, _)| *p).collect();
            let before = farm.fallen;
            logs.iter().for_each(|p| farm.set([p[0], p[1] - FIELD, p[2]], "air"));
            assert!(farm.wait(20.0, |f| f.count("leaves") == 0), "{} leaves hang there", farm.count("leaves"));
            println!("without its logs all leaves fell, with {} saplings, sticks and apples", farm.fallen - before);
        }
    }

    // Tools on blocks, and berries.
    farm.clear();
    farm.set([1, 1, 0], "oak_log[axis=x]");
    farm.set([2, 1, 0], "sweet_berry_bush[age=3]");
    farm.set([-2, 0, 0], "grass_block");
    farm.using("iron_axe", [1, 1, 0]);
    farm.using("iron_shovel", [0, 0, 1]);
    let before = farm.fallen;
    farm.using("iron_axe", [2, 1, 0]);
    assert_eq!([farm.at([1, 1, 0]), farm.property([1, 1, 0], "axis")], ["stripped_oak_log", "x"]);
    assert_eq!([farm.at([0, 0, 1]), farm.property([2, 1, 0], "age")], ["dirt_path", "1"]);
    assert!(farm.fallen > before, "no berries");
    farm.using("bone_meal", [-2, 0, 0]);
    println!("a stripped log, a path, berries, everything holds");
}
