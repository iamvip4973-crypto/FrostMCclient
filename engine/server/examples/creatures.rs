//! Lives among the animals and monsters of Frost's own server: fights, feeds, is hunted, shot at and blown up:
//! `creatures <client.jar> <folder of engine/prepare> <folder for a new world>`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use frost_net::send;
use frost_net::{Change, Connection, Event, Item, Writer};
use frost_server::play::{News, Options, Server};

#[derive(Debug, Default)]
struct One {
    kind: String,
    place: [f64; 3],
    first: [f64; 3],
    hurt: u32,
}

struct Life {
    _server: Server,
    connection: Connection,
    names: serde_json::Value,
    position: [f64; 3],
    chunks: HashMap<[i32; 2], Box<frost_world::Chunk>>,
    blocks: HashMap<[i32; 3], u16>,
    items: Vec<Option<Item>>,
    health: f32,
    level: (f32, i32),
    all: HashMap<i32, One>,
    died: Vec<String>,
    explosions: i32,
    pushed: u32,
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
            distance: 8,
            begin: || {},
        };
        let server = Server::start(options);
        let News::Ready(port) = server.news.recv().unwrap() else { panic!("it did not start") };
        let connection = Connection::open(frost_net::Options {
            host: "127.0.0.1".into(),
            port,
            name: "Frost".into(),
            view_distance: 8,
            language: "en_us".into(),
            relays: Vec::new(),
            transferred: false,
            cookies: Default::default(),
            account: None,
            own: true,
            guided: None,
        });
        let mut life = Life {
            _server: server,
            connection: connection.unwrap(),
            names: serde_json::from_str(&std::fs::read_to_string(data.join("registries.json")).unwrap()).unwrap(),
            position: [0.0; 3],
            chunks: HashMap::new(),
            blocks: HashMap::new(),
            items: Vec::new(),
            health: 0.0,
            level: (0.0, 0),
            all: HashMap::new(),
            died: Vec::new(),
            explosions: 0,
            pushed: 0,
        };
        assert!(life.wait(60.0, |l| l.chunks.len() >= 200 && l.health > 0.0), "{} chunks", life.chunks.len());
        life.pause(1.0);
        life
    }

    fn wait(&mut self, most: f64, enough: impl Fn(&Self) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs_f64(most);
        while !enough(self) {
            let Some(left) = end.checked_duration_since(Instant::now()) else { return false };
            match self.connection.events.recv_timeout(left) {
                Ok(Event::Chunk { pos, chunk, .. }) => drop(self.chunks.insert(pos, chunk)),
                Ok(Event::Blocks(blocks)) => self.blocks.extend(blocks),
                Ok(Event::Container { items, .. }) => self.items = items,
                Ok(Event::Health { health, .. }) => self.health = health,
                Ok(Event::Experience { progress, level }) => self.level = (progress, level),
                Ok(Event::Explosion { .. }) => self.explosions += 1,
                Ok(Event::EntityAdded { id, kind, position, .. }) => {
                    let kind = self.names["entity_type"][usize::from(kind)].as_str().unwrap().to_owned();
                    self.all.insert(id, One { kind, place: position, first: position, hurt: 0 });
                }
                Ok(Event::EntitiesRemoved(gone)) => gone.iter().for_each(|id| drop(self.all.remove(id))),
                Ok(Event::Entity(1, Change::Velocity(_))) => self.pushed += 1,
                Ok(Event::Entity(id, change)) => {
                    if let Some(one) = self.all.get_mut(&id) {
                        match change {
                            Change::Placed { position, .. } => one.place = position,
                            Change::Hurt { .. } => one.hurt += 1,
                            Change::Status(3) => self.died.push(one.kind.clone()),
                            _ => {}
                        }
                    }
                }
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
        self.pause(0.2);
    }

    fn item(&self, name: &str) -> u16 {
        self.names["item"].as_array().unwrap().iter().position(|n| n == name).unwrap() as u16
    }

    fn count(&self, name: &str) -> i32 {
        let id = self.item(name);
        self.items.iter().flatten().filter(|i| i.id == id).map(|i| i.count).sum()
    }

    fn hold(&mut self, name: &str) {
        let id = self.item(name);
        let slot = (0..9).find(|i| self.items[36 + i].as_ref().is_some_and(|i| i.id == id)).unwrap();
        self.connection.send(&Writer::packet(54).i16(slot as i16));
    }

    fn of(&self, kind: &str) -> Vec<i32> {
        self.all.iter().filter(|(_, o)| o.kind == kind).map(|(id, _)| *id).collect()
    }

    fn kinds(&self) -> BTreeMap<&str, u32> {
        self.all.values().fold(BTreeMap::new(), |mut all, one| {
            *all.entry(one.kind.as_str()).or_default() += 1;
            all
        })
    }

    fn turn(&mut self, yaw: f32, pitch: f32) {
        self.connection.send(&send::moved(Some(self.position), Some([yaw, pitch]), 1));
    }

    /// Goes to a creature and hits it until it is dead.
    fn slay(&mut self, id: i32) {
        for _ in 0..40 {
            let Some([x, y, z]) = self.all.get(&id).map(|o| o.place) else { return };
            self.say(&format!("tp {} {y} {z}", x + 1.0));
            self.connection.send(&send::attack(id));
            self.pause(0.5);
        }
        panic!("it does not die: {:?}", self.all.get(&id));
    }
}

fn main() {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [jar, data, world] = [&args[0], &args[1], &args[2]];
    assert!(!world.exists(), "it has to be a new world");
    let mut life = Life::begin(jar, data, world);
    // Open ground, with this seed.
    let home = [-463.5, 72.0, -183.5];
    life.say("gamemode creative");
    let found = life.kinds();
    println!("in {} new chunks: {found:?}", life.chunks.len());
    life.pause(20.0);
    let walked = life.all.values().filter(|o| (0..3).any(|i| (o.place[i] - o.first[i]).abs() > 1.0)).count();
    println!("after 20 seconds {walked} of {} have moved, now {:?}", life.all.len(), life.kinds());

    life.say("gamemode survival");
    life.say("difficulty peaceful");
    life.say("give iron_sword 1");
    life.say("give wheat 8");
    life.hold("wheat");
    let before: Vec<i32> = life.of("cow");
    life.say("summon cow 2");
    let own: Vec<i32> = life.of("cow").into_iter().filter(|c| !before.contains(c)).collect();
    assert_eq!(own.len(), 2);
    own.iter().for_each(|c| life.connection.send(&send::interact(*c, [0.0; 3], false)));
    life.pause(0.3);
    assert_eq!(life.count("wheat"), 6);
    // Wild ones may walk out of sight in the meantime.
    let known = life.all.keys().max().copied().unwrap_or(0);
    assert!(
        life.wait(40.0, |l| l.of("cow").iter().any(|c| *c > known)),
        "no calf: {:?}",
        own.iter().map(|c| life.all.get(c)).collect::<Vec<_>>()
    );
    println!("a calf; experience {:?}", life.level);
    life.hold("iron_sword");
    life.slay(own[0]);
    // It may lie a little further away.
    let [x, y, z] = life.position;
    // They roll, so where they are is asked anew each time.
    for _ in 0..20 {
        let away = |p: &[f64; 3]| (p[0] - x).powi(2) + (p[1] - y).powi(2) + (p[2] - z).powi(2);
        let things = life.all.values().filter(|o| ["item", "experience_orb"].contains(&o.kind.as_str())).map(|o| o.place);
        let Some(to) = things.filter(|p| away(p) < 100.0).min_by(|a, b| away(a).total_cmp(&away(b))) else { break };
        life.say(&format!("tp {} {} {}", to[0], to[1], to[2]));
        life.pause(0.5);
    }
    println!("a dead cow left {} beef, {} leather, experience {:?}", life.count("beef"), life.count("leather"), life.level);
    assert!(life.count("beef") >= 1 && life.level.0 > 0.0);

    // Wool of a sheep.
    life.say("give shears 1");
    life.hold("shears");
    let before = life.of("sheep");
    life.say("summon sheep");
    let sheep = life.of("sheep").into_iter().find(|s| !before.contains(s)).unwrap();
    life.connection.send(&send::interact(sheep, [0.0; 3], false));
    life.pause(0.5);
    let near = |l: &Life| l.all.values().filter(|o| o.kind == "item").count();
    println!("{} stacks of wool on the ground", near(&life));
    assert!(near(&life) >= 1);

    // A zombie comes and hits, and an arrow of the player hurts it.
    let [x, y, z] = home;
    life.say(&format!("tp {x} {y} {z}"));
    life.say("time set night");
    life.say("difficulty normal");
    life.say("give bow 1");
    life.say("give arrow 10");
    life.hold("bow");
    life.connection.send(&send::use_item(3, 0.0, 0.0));
    life.pause(1.2);
    life.say("summon zombie");
    let far = |o: &One| (0..3).map(|k| (o.place[k] - home[k]).powi(2)).sum::<f64>();
    let zombie = life.of("zombie").into_iter().min_by(|a, b| far(&life.all[a]).total_cmp(&far(&life.all[b]))).unwrap();
    let full = life.health;
    let bitten = life.wait(15.0, |l| l.health < full);
    assert!(bitten, "nobody bites, {:?}, the player is at {:?}", life.all.get(&zombie), life.position);
    println!("bitten: {full} -> {}, pushed {} times", life.health, life.pushed);
    // Otherwise it may kill the player before an arrow hits.
    life.say("gamemode creative");
    // It moves, and others may be in the way, so there are several arrows.
    let hit = (0..6).any(|_| {
        life.connection.send(&send::use_item(4, 0.0, 0.0));
        life.pause(1.1);
        let Some(to) = life.all.get(&zombie).map(|o| o.place) else { return true };
        let way = [to[0] - life.position[0], to[1] + 1.0 - life.position[1] - 1.5, to[2] - life.position[2]];
        let (yaw, pitch) = ((-way[0]).atan2(way[2]).to_degrees(), (-way[1]).atan2(way[0].hypot(way[2])).to_degrees());
        life.turn(yaw as f32, pitch as f32);
        life.connection.send(&send::stop_using());
        println!("  shot from {:?} at {to:?}, health {}", life.position, life.health);
        life.wait(1.0, |l| l.all.get(&zombie).is_none_or(|o| o.hurt > 0))
    });
    assert!(hit, "all arrows missed");
    println!("the arrow hit, {} arrows are left", life.count("arrow"));
    life.say("gamemode survival");
    life.say("give golden_apple 3");
    life.hold("iron_sword");
    life.slay(zombie);

    // A skeleton shoots from afar.
    life.say(&format!("tp {x} {y} {z}"));
    life.say("gamemode creative");
    life.say("gamemode survival");
    life.turn(0.0, 0.0);
    life.say("summon skeleton");
    assert!(life.wait(10.0, |l| !l.of("arrow").is_empty()), "no arrow");
    let full = life.health;
    let hit = life.wait(20.0, |l| l.health < full);
    println!("a skeleton shoots, hit: {hit}, health {}", life.health);
    life.say("difficulty peaceful");
    life.pause(15.0);
    life.say("difficulty normal");

    let changed = life.blocks.len();
    life.turn(0.0, 0.0);
    life.say("summon creeper");
    assert!(life.wait(10.0, |l| l.explosions > 0), "no explosion");
    life.pause(0.5);
    println!("a creeper took {} blocks, health {}", life.blocks.len() - changed, life.health);

    // Those who come by themselves.
    life.say("gamemode spectator");
    life.say("difficulty peaceful");
    life.say("difficulty hard");
    life.pause(60.0);
    println!("after a minute of the night: {:?}", life.kinds());
    life.say("time set day");
    life.pause(20.0);
    println!("20 seconds after the sun has risen: {:?}, died: {:?}", life.kinds(), life.died);

    let cows = life.of("cow").len();
    drop(life);
    let life = Life::begin(jar, data, world);
    println!("after coming back: {:?}", life.kinds());
    assert!(life.of("cow").len() + 2 >= cows && !life.of("cow").is_empty());
    println!("everything holds");
}
