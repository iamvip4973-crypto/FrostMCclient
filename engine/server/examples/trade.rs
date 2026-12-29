//! Lives next to a villager of Frost's own server: gives them work, trades until they know more, sees them go to bed through a
//! door, and comes back to the same offers: `trade <client.jar> <folder of engine/prepare> <folder for a new world>`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use frost_net::board::Offers;
use frost_net::{Change, Connection, Data, Event, Item, Nbt, send};
use frost_server::play::{News, Options, Server};

#[derive(Debug, Default)]
struct One {
    place: [f64; 3],
    /// Land, work and level.
    work: Vec<i64>,
    lies: bool,
}

struct Life {
    _server: Server,
    connection: Connection,
    names: serde_json::Value,
    position: [f64; 3],
    items: Vec<Option<Item>>,
    level: (f32, i32),
    /// The villagers.
    all: HashMap<i32, One>,
    offers: Option<Offers>,
    /// The lower half of the door, and how often it has moved.
    door: ([i32; 3], usize),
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
            mode: 0,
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
        let mut life = Life {
            _server: server,
            connection: connection.unwrap(),
            names: serde_json::from_str(&std::fs::read_to_string(data.join("registries.json")).unwrap()).unwrap(),
            position: [0.0; 3],
            items: Vec::new(),
            level: (0.0, 0),
            all: HashMap::new(),
            offers: None,
            door: ([0; 3], 0),
        };
        life.pause(5.0);
        life
    }

    fn wait(&mut self, most: f64, enough: impl Fn(&Self) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs_f64(most);
        while !enough(self) {
            let Some(left) = end.checked_duration_since(Instant::now()) else { return false };
            match self.connection.events.recv_timeout(left) {
                Ok(Event::Container { items, .. }) => self.items = items,
                Ok(Event::Blocks(all)) => self.door.1 += all.iter().filter(|b| b.0 == self.door.0).count(),
                Ok(Event::Offers(offers)) => self.offers = Some(offers),
                Ok(Event::Experience { progress, level }) => self.level = (progress, level),
                Ok(Event::EntityAdded { id, kind, position, .. })
                    if self.names["entity_type"][usize::from(kind)] == "villager" =>
                {
                    self.all.insert(id, One { place: position, ..One::default() });
                }
                Ok(Event::Entity(id, change)) => {
                    let Some(one) = self.all.get_mut(&id) else { continue };
                    match change {
                        Change::Placed { position, .. } => one.place = position,
                        Change::Data(all) => {
                            for (index, value) in all {
                                match (index, value) {
                                    (19, Data::Value(v)) => one.work = v.list().iter().filter_map(Nbt::int).collect(),
                                    (6, Data::Value(v)) => one.lies = v.int() == Some(2),
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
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

    fn name(&self, item: u16) -> &str {
        self.names["item"][usize::from(item)].as_str().unwrap()
    }

    /// Without the slot that only shows what could be had.
    fn count(&self, id: u16) -> i32 {
        self.items
            .iter()
            .enumerate()
            .filter(|(slot, _)| *slot != 2)
            .filter_map(|(_, i)| i.as_ref())
            .filter(|i| i.id == id)
            .map(|i| i.count)
            .sum()
    }

    fn greet(&mut self, id: i32) -> Option<Offers> {
        self.offers = None;
        self.connection.send(&send::interact(id, [0.0; 3], false));
        self.wait(1.0, |l| l.offers.is_some());
        self.offers.clone()
    }
}

fn main() {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [jar, data, world] = [&args[0], &args[1], &args[2]];
    assert!(!world.exists(), "it has to be a new world");
    let mut life = Life::begin(jar, data, world);
    life.say("gamemode creative");
    life.say("time set day");
    // Two rooms high up, with a door between them.
    let [x, y, z] = [life.position[0].floor() as i32, 200, life.position[2].floor() as i32];
    for (dx, dz) in (0..13).flat_map(|dx| (0..7).map(move |dz| (dx, dz))) {
        let wall = dx % 6 == 0 || dz % 6 == 0;
        for dy in 0..if wall { 4 } else { 1 } {
            life.connection.send(&send::command(&format!("setblock {} {} {} stone", x + dx, y + dy, z + dz)));
        }
    }
    life.pause(1.0);
    let put = |life: &mut Life, [dx, dy, dz]: [i32; 3], what: &str| {
        life.say(&format!("setblock {} {} {} {what}", x + dx, y + dy, z + dz));
    };
    put(&mut life, [6, 1, 3], "air");
    put(&mut life, [6, 2, 3], "air");
    put(&mut life, [10, 1, 3], "white_bed[part=foot,facing=east]");
    put(&mut life, [11, 1, 3], "white_bed[part=head,facing=east]");
    life.say(&format!("tp {} {} {}", f64::from(x) + 1.5, y + 1, f64::from(z) + 2.5));
    // To the east, where the villager appears.
    life.connection.send(&send::moved(None, Some([-90.0, 0.0]), 1));
    life.say("gamemode survival");
    // A door comes in one piece only from the hand.
    life.say("give oak_door 1");
    let slot = life.items.iter().position(|i| i.as_ref().is_some_and(|i| life.name(i.id) == "oak_door")).unwrap();
    life.connection.send(&send::hold_slot(slot as i16 - 36));
    life.door.0 = [x + 6, y + 1, z + 3];
    life.connection.send(&send::use_item_on([x + 6, y, z + 3], 1, [0.5, 1.0, 0.5], false, 7));
    assert!(life.wait(2.0, |l| l.door.1 > 0), "a door");
    let there: Vec<i32> = life.all.keys().copied().collect();
    life.door.1 = 0;
    life.say("summon villager 1");
    assert!(life.wait(3.0, |l| l.all.len() > there.len()), "a villager");
    let id = *life.all.keys().find(|id| !there.contains(id)).unwrap();
    assert!(life.greet(id).is_none(), "nobody without work trades");

    put(&mut life, [1, 1, 1], "lectern");
    assert!(life.wait(60.0, |l| l.all[&id].work.get(1).is_some_and(|w| *w != 0)), "{:?}", life.all[&id]);
    let work = life.names["villager_profession"][life.all[&id].work[1] as usize].clone();
    assert_eq!(work, "librarian");
    let mut offers = life.greet(id).expect("offers");
    assert_eq!((offers.offers.len(), offers.level), (2, 1));

    // Everything that they offer, as often as it goes, until they have reached the third level.
    while offers.level < 3 {
        for (i, offer) in offers.offers.clone().into_iter().enumerate().filter(|(_, o)| !o.sold_out) {
            let gives = offer.gives.clone().unwrap();
            let text = |life: &Life, i: &Item| format!("{} {}", i.count, life.name(i.id));
            let all: Vec<Item> = offer.wants.iter().flatten().cloned().collect();
            let names: Vec<String> = all.iter().map(|i| text(&life, i)).collect();
            println!(
                "level {}: {} for {names:?} {:?}",
                offers.level,
                text(&life, &gives),
                gives.parts().map(|p| p.0).collect::<Vec<_>>()
            );
            for wanted in &all {
                let name = life.name(wanted.id).to_owned();
                life.say(&format!("give {name} {}", wanted.count.max(offer.price)));
            }
            let (own, paid) = (life.count(gives.id), life.count(all[0].id));
            life.connection.send(&send::choose_trade(i as i32));
            life.pause(0.2);
            life.connection.send(&send::click(offers.container, 0, 2, 0, send::Click::Quick));
            life.pause(0.3);
            let times = (life.count(gives.id) - own) / gives.count;
            assert!(times >= 1, "nothing came: {offer:?}");
            assert_eq!(paid - life.count(all[0].id), times * offer.price, "{offer:?}");
        }
        life.connection.send(&send::close_container(offers.container));
        life.pause(0.3);
        let next = life.greet(id).expect("offers");
        assert!(next.experience > offers.experience, "{next:?}");
        println!("experience {} at level {}, the player has {:?}", next.experience, next.level, life.level);
        if next.level > offers.level {
            assert!(next.offers.len() > offers.offers.len());
        }
        offers = next;
    }
    life.connection.send(&send::close_container(offers.container));
    assert!(life.level.1 > 0 || life.level.0 > 0.0, "trading teaches the player");

    assert!(life.all[&id].place[0] < f64::from(x + 6), "still in the first room: {:?}", life.all[&id]);
    // To bed, through the door.
    life.say("time set 12500");
    let begun = Instant::now();
    assert!(life.wait(90.0, |l| l.all[&id].lies), "{:?} {:?}", life.all[&id], life.position);
    life.pause(0.5);
    println!("in bed after {:?}: {:?}, the door moved {} times", begun.elapsed(), life.all[&id], life.door.1);
    assert!(life.all[&id].place[0] > f64::from(x + 10));
    assert!(life.door.1 >= 2, "the door opened and closed");
    life.say(&format!("tp {} {} {}", f64::from(x) + 8.5, y + 1, f64::from(z) + 1.5));
    assert!(life.greet(id).is_none(), "nobody trades while asleep");
    life.say("time set day");
    assert!(life.wait(5.0, |l| !l.all[&id].lies));
    offers = life.greet(id).expect("offers");
    drop(life);

    let mut life = Life::begin(jar, data, world);
    assert!(life.wait(20.0, |l| !l.all.is_empty()));
    let id = *life.all.iter().find(|(_, o)| o.place[1] > 195.0).expect("the villager").0;
    let again = life.greet(id).expect("offers");
    assert_eq!((again.offers, again.level, again.experience), (offers.offers, offers.level, offers.experience));
    println!("everything holds");
}
