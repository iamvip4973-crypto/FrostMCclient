//! The life of villagers: a place to work, a bed, and trade.

use frost_net::{Nbt, Writer};
use frost_physics::Input;
use glam::DVec3;

use super::World;
use super::creatures::{Creature, Deed};
use crate::bag::Kind;
use crate::grow::upto;
use crate::land::random::Random;
use crate::loot::Case;
use crate::place::Rules;
use crate::trade::{LEVELS, Offer};

/// How far away villagers look for work and beds, to the sides and up.
const FAR: [i32; 2] = [24, 5];
/// The hours of work, and when they go to bed.
const WORK: std::ops::Range<i64> = 2000..9000;
const EVENING: i64 = 12000;
/// Ticks between two times that a villager fills up the offers.
const PAUSE: i64 = 2400;

/// What a villager has besides what all creatures have.
#[derive(Debug, Default)]
pub struct Trader {
    /// From 0 to 4.
    pub level: usize,
    pub learned: i32,
    pub offers: Vec<Offer>,
    /// Where they work and sleep.
    places: [Option<[i32; 3]>; 2],
    pub asleep: bool,
    /// A door to be closed again.
    door: Option<[i32; 3]>,
    /// When they last filled up their offers, and how often on that day.
    filled: (i64, i32),
}

/// The block at which someone works.
fn station(work: &str) -> &'static str {
    match work {
        "armorer" => "blast_furnace",
        "butcher" => "smoker",
        "cartographer" => "cartography_table",
        "cleric" => "brewing_stand",
        "farmer" => "composter",
        "fisherman" => "barrel",
        "fletcher" => "fletching_table",
        "leatherworker" => "cauldron",
        "librarian" => "lectern",
        "mason" => "stonecutter",
        "shepherd" => "loom",
        "toolsmith" => "smithing_table",
        "weaponsmith" => "grindstone",
        _ => "",
    }
}

impl Trader {
    pub fn save(&self, facts: &crate::facts::Facts) -> Vec<(&'static str, Nbt)> {
        let place = |i: usize| Nbt::Ints(self.places[i].map_or(Vec::new(), |p| p.to_vec()));
        vec![
            ("Offers", crate::save::compound([("Recipes", Nbt::List(self.offers.iter().map(|o| o.save(facts)).collect()))])),
            ("Xp", Nbt::Int(self.learned.into())),
            ("frost_level", Nbt::Int(self.level as i64)),
            ("frost_work", place(0)),
            ("frost_bed", place(1)),
            ("frost_filled", Nbt::List(vec![Nbt::Int(self.filled.0), Nbt::Int(self.filled.1.into())])),
        ]
    }

    pub fn read(nbt: &Nbt, facts: &crate::facts::Facts) -> Self {
        let place = |key: &str| match nbt.get(key) {
            Some(Nbt::Ints(p)) => <[i32; 3]>::try_from(p.as_slice()).ok(),
            _ => None,
        };
        let int = |key: &str| nbt.get(key).and_then(Nbt::int).unwrap_or(0);
        let offers = nbt.get("Offers").and_then(|o| o.get("Recipes")).map_or(&[][..], Nbt::list);
        let filled: Vec<i64> = nbt.get("frost_filled").map_or(&[][..], Nbt::list).iter().filter_map(Nbt::int).collect();
        Self {
            level: int("frost_level").clamp(0, 4) as usize,
            learned: int("Xp").clamp(0, 1_000_000) as i32,
            offers: offers.iter().filter_map(|o| Offer::read(o, facts)).collect(),
            places: [place("frost_work"), place("frost_bed")],
            asleep: false,
            door: None,
            filled: if let [when, times] = filled[..] { (when, times.clamp(0, 9) as i32) } else { (0, 0) },
        }
    }

    /// The bed in which this one lies.
    pub fn bed(&self) -> Option<[i32; 3]> {
        self.places[1].filter(|_| self.asleep)
    }
}

impl World {
    fn is_place(&self, pos: [i32; 3], bed: bool, work: &str) -> bool {
        let Some(state) = self.map.block(pos) else { return false };
        let (table, name) = (&self.facts.table, self.name_at(pos));
        if bed {
            return name.ends_with("_bed") && table.property(state, "part") == Some("head");
        }
        // A cauldron may be full.
        let is = |work: &str| !work.is_empty() && name.strip_prefix("water_").unwrap_or(name) == station(work);
        if work == "none" { self.works_at(name).is_some() } else { is(work) }
    }

    /// The number of the work that belongs to a block.
    fn works_at(&self, block: &str) -> Option<i32> {
        let block = block.strip_prefix("water_").unwrap_or(block);
        let mut all = (0..).map_while(|i| Some((i, self.facts.name("villager_profession", i)?)));
        all.find(|(_, work)| station(work) == block && !block.is_empty()).map(|(i, _)| i.into())
    }

    fn work_of(&self, look: i32) -> &str {
        self.facts.name("villager_profession", (look >> 3) as u16).unwrap_or("none")
    }

    /// What a villager does if nothing frightens them. `None` to do as animals do.
    pub(super) fn dwell(&self, i: usize, c: &mut Creature, random: &mut Random, deeds: &mut Vec<Deed>) -> Option<Input> {
        let (hour, place, young) = (self.clock.rem_euclid(24000), c.body.position, c.young());
        let work = self.work_of(c.look);
        let at = |pos: [i32; 3]| DVec3::from(super::middle(pos)).distance(place);
        let mut trader = c.trader.take()?;
        if let Some(door) = trader.door
            && at(door) > 1.6
        {
            trader.door = None;
            deeds.push(Deed::Opens(door, false));
        } else if let Some(door) = c.way.last().copied().filter(|p| at(*p) < 1.6 && self.is_shut(*p)) {
            trader.door = Some(door);
            deeds.push(Deed::Opens(door, true));
        }
        for bed in [false, true] {
            // Nobody works who is a child or a fool, but everybody sleeps.
            let wants = bed || !young && work != "nitwit";
            let own = &mut trader.places[usize::from(bed)];
            if own.is_some_and(|p| self.map.block(p).is_some() && !self.is_place(p, bed, work)) {
                *own = None;
                // Whoever has not traded yet is free for other work.
                if !bed && trader.learned == 0 && trader.level == 0 {
                    c.look &= 7;
                    trader.offers.clear();
                }
            }
            if wants && own.is_none() && upto(random, 199) == 0 {
                deeds.push(Deed::Seeks(i, bed));
            }
        }
        let [site, bed] = trader.places;
        let customer = self.player.as_ref().filter(|p| p.open.as_ref().is_some_and(|o| o.1 == Kind::Trade) && p.trader.0 == c.id);
        let night = hour >= EVENING;
        trader.asleep &= night;
        let asleep = trader.asleep;
        if let Some(pos) = bed.filter(|p| night && !asleep && at(*p) < 2.2) {
            trader.asleep = true;
            let [x, y, z] = super::middle(pos);
            c.body.position = DVec3::new(x, y.floor() + 0.5625, z);
            c.body.velocity = DVec3::ZERO;
            c.way.clear();
        }
        c.trader = Some(trader);
        if asleep {
            return Some(Input { yaw: c.yaw, ..Input::default() });
        }
        if let Some(player) = customer {
            c.way.clear();
            c.gaze = (DVec3::from(player.position) + DVec3::Y * player.eyes(), 10);
            return Some(self.follow(c));
        }
        if let Some(pos) = bed.filter(|_| night) {
            return Some(self.approach(c, DVec3::from(super::middle(pos)), 2.0, 0.6));
        }
        // They are at their work about half of the time.
        let busy = WORK.contains(&hour) && (hour / 600 + i64::from(c.id)) % 2 == 0;
        let pos = site.filter(|_| busy && !young)?;
        if at(pos) < 2.2 {
            c.gaze = (super::middle(pos).into(), 10);
            if upto(random, 199) == 0 {
                deeds.push(Deed::Works(i));
            }
        }
        Some(self.approach(c, super::middle(pos).into(), 2.0, 0.6))
    }

    fn is_shut(&self, pos: [i32; 3]) -> bool {
        let state = self.map.block(pos).unwrap_or(0);
        super::path::is_door(self.name_at(pos)) && self.facts.table.property(state, "open") == Some("false")
    }

    /// Opens or closes a door, if it is not so already.
    pub(super) fn move_door(&mut self, pos: [i32; 3], open: bool) {
        if !super::path::is_door(self.name_at(pos)) || self.is_shut(pos) != open {
            return;
        }
        let changes = Rules { map: &self.map, facts: &self.facts }.used(pos, 0.0);
        self.change(&changes);
        self.noise(&format!("block.wooden_door.{}", if open { "open" } else { "close" }), super::middle(pos), 1.0);
    }

    /// Looks for a place to work or a bed that nobody else has.
    pub(super) fn seek(&mut self, i: usize, bed: bool) {
        let Some(c) = self.creatures.get(i) else { return };
        let (work, kind) = (self.work_of(c.look), usize::from(bed));
        let taken: Vec<_> = self.creatures.iter().filter_map(|c| c.trader.as_ref()?.places[kind]).collect();
        let from = c.body.position.floor().as_ivec3().to_array();
        let far = |p: [i32; 3]| (0..3).map(|k| (p[k] - from[k]).pow(2)).sum::<i32>();
        let [side, up] = FAR;
        let all = (-up..=up).flat_map(|y| (-side..=side).flat_map(move |z| (-side..=side).map(move |x| [x, y, z])));
        let all = all.map(|d| [from[0] + d[0], from[1] + d[1], from[2] + d[2]]);
        let Some(found) = all.filter(|p| self.is_place(*p, bed, work) && !taken.contains(p)).min_by_key(|p| far(*p)) else {
            return;
        };
        let learns = !bed && work == "none";
        let number = self.works_at(self.name_at(found));
        let c = &mut self.creatures[i];
        let Some(trader) = &mut c.trader else { return };
        trader.places[kind] = Some(found);
        let new = trader.offers.is_empty();
        if let Some(number) = number.filter(|_| learns) {
            c.look = c.look & 7 | number << 3;
        }
        if !bed {
            if new {
                self.stock(i);
            }
            self.cheer(i);
        }
    }

    /// New offers for the level that a villager has reached.
    fn stock(&mut self, i: usize) {
        let c = &self.creatures[i];
        let work = self.work_of(c.look).to_owned();
        let land = self.facts.name("villager_type", (c.look & 7) as u16).unwrap_or("plains");
        let Some(trader) = &c.trader else { return };
        let case = Case { facts: &self.facts, tool: None, pos: [0; 3], state: 0, at: &|_| None, player: false, victim: None };
        let set = format!("{work}/level_{}", trader.level + 1);
        let new = self.works.trades.offers(&set, land, &self.works.loot, &case, &mut self.ways.random);
        if let Some(trader) = &mut self.creatures[i].trader {
            trader.offers.extend(new);
        }
    }

    /// Green sparks, and the sound of the work.
    fn cheer(&mut self, i: usize) {
        let c = &self.creatures[i];
        let (name, at) = (format!("entity.villager.work_{}", self.work_of(c.look)), c.body.position);
        if let Some(player) = self.player.as_ref().filter(|_| c.shown) {
            player.send(&Writer::packet(35).raw(&c.id.to_be_bytes()).u8(14));
        }
        self.noise_as(&name, at.into(), 1.0, 6);
    }

    /// A villager at work, who fills up what was sold up to twice a day.
    pub(super) fn work(&mut self, i: usize) {
        let now = self.clock;
        let Some(trader) = self.creatures.get_mut(i).and_then(|c| c.trader.as_mut()) else { return };
        let (last, times) = trader.filled;
        let times = if last.div_euclid(24000) == now.div_euclid(24000) { times } else { 0 };
        if trader.offers.iter().any(|o| o.uses > 0) && times < 2 && (times == 0 || now - last >= PAUSE) {
            trader.offers.iter_mut().for_each(Offer::refill);
            trader.filled = (now, times + 1);
        }
        let c = &self.creatures[i];
        let (name, at) = (format!("entity.villager.work_{}", self.work_of(c.look)), c.body.position);
        self.noise_as(&name, at.into(), 1.0, 6);
        self.show_offers();
    }

    /// The player speaks to a villager.
    pub(super) fn greet(&mut self, i: usize) {
        let c = &self.creatures[i];
        let (id, at, work) = (c.id, c.body.position, self.work_of(c.look).to_owned());
        let ready = c.trader.as_ref().is_some_and(|t| !t.asleep && !t.offers.is_empty()) && !c.young();
        if !ready {
            return self.noise_as("entity.villager.no", at.into(), 1.0, 6);
        }
        self.open_window(Kind::Trade, "merchant", &format!("entity.minecraft.villager.{work}"), Vec::new());
        if let Some(player) = &mut self.player {
            player.trader = (id, 0);
        }
        self.show_offers();
    }

    /// The place in the list of the villager with whom the player trades.
    pub(super) fn partner(&self) -> Option<usize> {
        let player = self.player.as_ref()?;
        player.open.as_ref().filter(|o| o.1 == Kind::Trade)?;
        self.creatures.iter().position(|c| c.id == player.trader.0 && c.alive())
    }

    fn show_offers(&self) {
        let Some(c) = self.partner().map(|i| &self.creatures[i]) else { return };
        let (Some(player), Some(trader)) = (&self.player, &c.trader) else { return };
        let Some((window, ..)) = player.open else { return };
        let packet = Writer::packet(54).var(window).var(trader.offers.len() as i32);
        let packet = trader.offers.iter().fold(packet, |p, o| o.show(p));
        player.send(&packet.var(trader.level as i32 + 1).var(trader.learned).bool(true).bool(true));
    }

    /// The player has chosen one of the offers, and the items for it go to their places.
    pub(super) fn choose_offer(&mut self, chosen: i32) {
        let (Some(_), Some(player), Ok(chosen)) = (self.partner(), &mut self.player, usize::try_from(chosen)) else { return };
        player.trader.1 = chosen;
        self.in_window(|window, _| window.fill());
    }

    /// The player has bought or sold something, once for each number in the list.
    pub(super) fn traded(&mut self, deals: &[usize]) {
        let Some(i) = self.partner().filter(|_| !deals.is_empty()) else { return };
        let c = &mut self.creatures[i];
        let at = c.body.position;
        let Some(trader) = &mut c.trader else { return };
        let before = trader.learned;
        let mut worth = 0;
        for offer in deals {
            let Some(offer) = trader.offers.get_mut(*offer) else { continue };
            offer.uses += 1;
            trader.learned += offer.worth;
            worth += 3 + upto(&mut self.ways.random, 3);
        }
        if LEVELS.get(trader.level + 1).is_some_and(|next| (before..=trader.learned).contains(next)) {
            worth += 5;
        }
        self.reward(worth, at + DVec3::Y * 0.5);
        self.noise_as("entity.villager.yes", at.into(), 1.0, 6);
        self.show_offers();
    }

    /// After a trade a villager may know more, and has more to offer.
    pub(super) fn part(&mut self, i: usize) {
        while let Some(trader) = self.creatures[i].trader.as_mut()
            && LEVELS.get(trader.level + 1).is_some_and(|next| trader.learned >= *next)
        {
            trader.level += 1;
            self.stock(i);
            self.cheer(i);
        }
    }

    /// Whether the player still stands with the villager.
    pub(super) fn is_with_trader(&self) -> bool {
        let near = |i: usize, p: &super::Player| self.creatures[i].body.position.distance(DVec3::from(p.position)) < 8.0;
        self.partner().zip(self.player.as_ref()).is_some_and(|(i, p)| near(i, p))
    }

    /// The offers that count for the open window, and the one that is chosen.
    pub(super) fn offers<'a>(creatures: &'a [Creature], player: &super::Player) -> (&'a [Offer], usize) {
        let own = creatures.iter().find(|c| c.id == player.trader.0).and_then(|c| c.trader.as_ref());
        (own.map_or(&[][..], |t| &t.offers), player.trader.1)
    }
}
