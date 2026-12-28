//! Windows with more than places for items: traders, beacons, anvils, looms, stonecutters, signs and books.

use frost_net::recipe::Items;
use frost_net::{Change, Data, Item, Nbt, send};
use winit::keyboard::KeyCode;

use crate::art::{DYES, dye};
use crate::entities::Entity;
use crate::facts::local;
use crate::game::Game;
use crate::hints::describe;
use crate::hud::draw_figure;
use crate::screen::{Line, Press, button, face, inside, name};
use crate::text::{Click, Span, Words, joined, plain};
use crate::ui::{Ui, WHITE};

/// What an open container shows besides its items.
#[derive(Debug, Default)]
pub struct Extra {
    /// The name in an anvil, and the item it was made for.
    pub name: Line,
    named: Option<Item>,
    /// First row or offer that is seen.
    pub first: usize,
    /// The chosen offer.
    offer: Option<usize>,
    /// Effects of a beacon that are chosen, and what the server said last.
    powers: [Option<i32>; 2],
    told: [i16; 2],
}

#[derive(Debug)]
pub struct SignEdit {
    pub pos: [i32; 3],
    pub front: bool,
    pub lines: [Line; 4],
    pub row: usize,
}

#[derive(Debug)]
pub enum Pages {
    /// Finished pages.
    Read(Vec<Vec<Span>>),
    /// The slot of a book that is being written, and the title once the player signs it.
    Write { slot: i32, pages: Vec<Line>, title: Option<Line> },
}

#[derive(Debug)]
pub struct Book {
    pub pages: Pages,
    pub page: usize,
    /// It lies on a lectern: everybody turns the same page.
    pub lectern: bool,
}

const BOOK: [f32; 2] = [192.0, 192.0];
const INK: [u8; 4] = [0, 0, 0, 255];
const PAGE_WIDTH: f32 = 114.0;
const PAGE_LINES: usize = 14;

const POWERS: [&[&str]; 4] = [&["speed", "haste"], &["resistance", "jump_boost"], &["strength"], &["regeneration"]];

fn unpack<const N: usize>(list: &Nbt) -> [&Nbt; N] {
    std::array::from_fn(|i| list.list().get(i).unwrap_or(&Nbt::End))
}

impl Game {
    pub(crate) fn kind_of_window(&self) -> &str {
        self.inventory.open.as_ref().map_or("", |w| self.facts.name("menu", w.kind))
    }

    fn slot_item(&self, slot: usize) -> Option<&Item> {
        self.inventory.open.as_ref()?.slots.get(slot)?.as_ref()
    }

    fn window_value(&self, key: usize) -> i16 {
        self.inventory.open.as_ref().and_then(|w| w.values.get(key).copied()).unwrap_or(0)
    }

    fn press_container(&self, number: i32) {
        if let Some(window) = &self.inventory.open {
            self.send(&send::container_button(window.id, number));
        }
    }

    /// The book of a lectern and its page, once the server has told them.
    pub(crate) fn follow_lectern(&mut self) {
        if self.kind_of_window() != "lectern" {
            return;
        }
        if !matches!(self.screen, crate::screen::Screen::Book(_)) {
            let Some(item) = self.slot_item(0) else { return };
            match item.component("written_book_content").cloned() {
                Some(content) => self.read_book(&content),
                None => {
                    let pages = item.component("writable_book_content").map_or(&[][..], Nbt::list);
                    let pages = pages.iter().map(|p| plain(unpack::<1>(p)[0].str().unwrap_or(""))).collect();
                    self.screen = crate::screen::Screen::Book(Book { pages: Pages::Read(pages), page: 0, lectern: true });
                }
            }
        }
        let page = usize::try_from(self.window_value(0)).unwrap_or(0);
        if let crate::screen::Screen::Book(book) = &mut self.screen {
            (book.page, book.lectern) = (page, true);
        }
    }

    /// Follows what the server put into the window.
    pub(crate) fn tick_extra(&mut self, extra: &mut Extra) {
        match self.kind_of_window() {
            "anvil" if extra.named.as_ref() != self.slot_item(0) => {
                extra.named = self.slot_item(0).cloned();
                let text = extra.named.as_ref().map_or(String::new(), |i| joined(&name(&self.words, &self.facts, i)));
                extra.name = Line::new(&text);
            }
            "beacon" => {
                let told = [self.window_value(1), self.window_value(2)];
                if told != extra.told {
                    extra.told = told;
                    extra.powers = told.map(|p| Some(i32::from(p) - 1).filter(|p| *p >= 0));
                }
            }
            "stonecutter" | "loom" => {
                let most = self.choices().div_ceil(4).saturating_sub(self.seen_rows());
                extra.first = extra.first.min(most);
            }
            _ => {}
        }
    }

    fn seen_rows(&self) -> usize {
        if self.kind_of_window() == "loom" { 4 } else { 3 }
    }

    /// What the stonecutter makes of the item in it.
    fn cuts(&self) -> Vec<Item> {
        let Some(input) = self.slot_item(0) else { return Vec::new() };
        let fits = |items: &Items| match items {
            Items::Tag(tag) => self.tagged("item", tag, input.id.into()),
            Items::These(ids) => ids.contains(&input.id),
        };
        self.stonecutter.iter().filter(|(items, _)| fits(items)).filter_map(|(_, shown)| shown.item().cloned()).collect()
    }

    /// Ids of the patterns that the loom offers.
    fn patterns(&self) -> Vec<usize> {
        if self.slot_item(0).is_none() || self.slot_item(1).is_none() {
            return Vec::new();
        }
        let tag = match self.slot_item(2) {
            Some(item) => self.facts.component(item, "provides_banner_patterns").as_str().unwrap_or("").trim_start_matches('#'),
            None => "no_item_required",
        };
        let Some(members) = self.tags.get("banner_pattern").and_then(|t| t.get(local(tag))) else { return Vec::new() };
        let mut patterns: Vec<usize> = members.iter().filter_map(|&id| usize::try_from(id).ok()).collect();
        patterns.sort_unstable();
        patterns
    }

    fn choices(&self) -> usize {
        match self.kind_of_window() {
            "stonecutter" => self.cuts().len(),
            "loom" => self.patterns().len(),
            _ => 0,
        }
    }

    /// Offers of the trader that is open.
    fn offers(&self) -> Option<&frost_net::board::Offers> {
        let window = self.inventory.open.as_ref()?;
        self.offers.as_ref().filter(|o| o.container == window.id && self.kind_of_window() == "merchant")
    }

    /// `true` if the press was for something else than an item.
    pub(crate) fn press_extra(&mut self, press: &Press, mouse: [f32; 2], [x, y]: [f32; 2], extra: &mut Extra) -> bool {
        let Some(window) = &self.inventory.open else { return false };
        let id = window.id;
        let hit = |area: [f32; 4]| *press == Press::Down(0) && inside(mouse, [x + area[0], y + area[1], area[2], area[3]]);
        match self.kind_of_window() {
            "anvil" if self.slot_item(0).is_some() => {
                let before = extra.name.text.clone();
                let taken = match press {
                    Press::Text(text) => {
                        extra.name.insert(text, 50);
                        true
                    }
                    Press::Key(key) => {
                        extra.name.key(*key);
                        true
                    }
                    _ => false,
                };
                if extra.name.text != before {
                    self.send(&send::rename(&extra.name.text));
                }
                taken
            }
            "merchant" => {
                let Some(count) = self.offers().map(|o| o.offers.len()) else { return false };
                let most = count.saturating_sub(7);
                if let Press::Wheel(up) = press {
                    extra.first = extra.first.saturating_add_signed(if *up > 0.0 { -1 } else { 1 }).min(most);
                    return true;
                }
                let row = (0..7.min(count)).find(|i| hit([5.0, 18.0 + 20.0 * *i as f32, 88.0, 20.0]));
                if let Some(offer) = row.map(|r| r + extra.first) {
                    extra.offer = Some(offer);
                    self.chime("ui.button.click", 0.25);
                    self.send(&send::choose_trade(offer as i32));
                }
                row.is_some()
            }
            "enchantment" => {
                let row = (0..3).find(|i| hit([60.0, 14.0 + 19.0 * *i as f32, 108.0, 19.0]));
                if let Some(row) = row {
                    self.send(&send::container_button(id, row));
                }
                row.is_some()
            }
            kind @ ("stonecutter" | "loom") => {
                let loom = kind == "loom";
                let [left, top, wide, tall] = if loom { [60.0, 13.0, 14.0, 14.0] } else { [52.0, 15.0, 16.0, 18.0] };
                let (rows, count) = (self.seen_rows(), self.choices());
                if let Press::Wheel(up) = press {
                    let most = count.div_ceil(4).saturating_sub(rows);
                    extra.first = extra.first.saturating_add_signed(if *up > 0.0 { -1 } else { 1 }).min(most);
                    return true;
                }
                let place = |i: &usize| [left + wide * (i % 4) as f32, top + tall * (i / 4) as f32, wide, tall];
                let Some(number) = (0..rows * 4).find(|i| hit(place(i))).map(|i| i + extra.first * 4) else { return false };
                if number < count {
                    self.chime(if loom { "ui.loom.select_pattern" } else { "ui.stonecutter.select_recipe" }, 0.25);
                    self.send(&send::container_button(id, number as i32));
                }
                true
            }
            "crafter_3x3" if self.inventory.carried.is_none() => {
                let slot = (0..9).find(|i| hit([26.0 + 18.0 * (i % 3) as f32, 17.0 + 18.0 * (i / 3) as f32, 16.0, 16.0]));
                let Some(slot) = slot.filter(|s| self.slot_item(*s).is_none()) else { return false };
                let used = self.window_value(slot) != 0;
                if let Some(value) = self.inventory.open.as_mut().and_then(|w| w.values.get_mut(slot)) {
                    *value = i16::from(!used);
                }
                self.chime("ui.button.click", 0.25);
                self.send(&send::crafter_slot(id, slot as i32, used));
                true
            }
            "beacon" => {
                let Some(pressed) = self.powers(extra).into_iter().find(|p| p.ready && hit(p.area)) else { return false };
                self.chime("ui.button.click", 0.25);
                match pressed.does {
                    Power::Choose(place, effect) => {
                        extra.powers[place] = Some(effect);
                        // The second one may only be new or the same as the first.
                        if place == 0 && extra.powers[1].is_some_and(|p| self.facts.name("mob_effect", p) != "regeneration") {
                            extra.powers[1] = Some(effect);
                        }
                    }
                    Power::Accept => {
                        self.send(&send::beacon(extra.powers));
                        self.close_later = true;
                    }
                    Power::Cancel => self.close_later = true,
                }
                true
            }
            _ => false,
        }
    }

    fn powers(&self, extra: &Extra) -> Vec<PowerButton> {
        let levels = usize::try_from(self.window_value(0)).unwrap_or(0);
        let effect = |name: &str| self.facts.id("mob_effect", name).unwrap_or(0) as i32;
        let mut all = Vec::new();
        let row = |all: &mut Vec<PowerButton>, middle: f32, y: f32, effects: Vec<i32>, place: usize, ready: bool| {
            let left = middle - (24.0 * effects.len() as f32 - 2.0) / 2.0;
            for (i, effect) in effects.into_iter().enumerate() {
                let area = [left + 24.0 * i as f32, y, 22.0, 22.0];
                all.push(PowerButton { area, ready, does: Power::Choose(place, effect) });
            }
        };
        for (i, names) in POWERS[..3].iter().enumerate() {
            row(&mut all, 76.0, 22.0 + 25.0 * i as f32, names.iter().map(|n| effect(n)).collect(), 0, levels > i);
        }
        let mut second = vec![effect(POWERS[3][0])];
        second.extend(extra.powers[0]);
        row(&mut all, 167.0, 47.0, second, 1, levels >= 4 && extra.powers[0].is_some());
        let paid = self.slot_item(0).is_some() && extra.powers[0].is_some();
        all.push(PowerButton { area: [164.0, 107.0, 22.0, 22.0], ready: paid, does: Power::Accept });
        all.push(PowerButton { area: [190.0, 107.0, 22.0, 22.0], ready: true, does: Power::Cancel });
        all
    }

    pub(crate) fn draw_extra(&self, ui: &mut Ui, extra: &Extra, [x, y]: [f32; 2]) {
        match self.kind_of_window() {
            "anvil" => self.draw_anvil(ui, extra, [x, y]),
            "merchant" => self.draw_offers(ui, extra, [x, y]),
            "beacon" => self.draw_beacon(ui, extra, [x, y]),
            "loom" => self.draw_loom(ui, extra, [x, y]),
            "smithing" => {
                let Some(kind) = self.facts.id("entity_type", "armor_stand") else { return };
                let mut stand = Entity::new(&self.facts, 0, [0; 16], kind as u16, [0.0; 3], [0.0; 3], [0.0; 2], 0.0, 0);
                // It has arms and stands on nothing.
                stand.change(Change::Data(vec![(15, Data::Value(Nbt::Int(12)))]));
                if let Some(made) = self.slot_item(3) {
                    let slot = match self.facts.component(made, "equippable")["slot"].as_str() {
                        Some("feet") => 2,
                        Some("legs") => 3,
                        Some("chest") => 4,
                        Some("head") => 5,
                        _ => 0,
                    };
                    stand.equipment[slot] = Some(made.clone());
                }
                draw_figure(ui, self, &stand, [x + 121.0, y + 15.0, 40.0, 62.0], 25.0);
            }
            "stonecutter" => {
                let (cuts, chosen) = (self.cuts(), self.window_value(0));
                self.draw_scroller(ui, "stonecutter", [x + 119.0, y + 15.0], 41.0, extra.first, cuts.len(), 3);
                for (i, item) in cuts.iter().enumerate().skip(extra.first * 4).take(12) {
                    let place = i - extra.first * 4;
                    let area = [x + 52.0 + 16.0 * (place % 4) as f32, y + 15.0 + 18.0 * (place / 4) as f32, 16.0, 18.0];
                    let state = choice_state(ui, area, usize::try_from(chosen).ok() == Some(i));
                    ui.sprite(&format!("container/stonecutter/recipe{state}"), area);
                    ui.item(item, area[0], area[1] + 1.0);
                }
            }
            "crafter_3x3" => {
                for i in (0..9).filter(|i| self.window_value(*i) != 0) {
                    let at = [x + 25.0 + 18.0 * (i % 3) as f32, y + 16.0 + 18.0 * (i / 3) as f32, 18.0, 18.0];
                    ui.sprite("container/crafter/disabled_slot", at);
                }
                let power = if self.window_value(9) != 0 { "powered" } else { "unpowered" };
                ui.sprite(&format!("container/crafter/{power}_redstone"), [x + 97.0, y + 35.0, 16.0, 16.0]);
            }
            "cartography_table" => self.draw_cartography(ui, [x, y]),
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_scroller(&self, ui: &mut Ui, of: &str, [x, y]: [f32; 2], way: f32, first: usize, count: usize, rows: usize) {
        let most = count.div_ceil(4).saturating_sub(rows);
        let done = if most > 0 { (way * first as f32 / most as f32).floor() } else { 0.0 };
        let state = if most > 0 { "" } else { "_disabled" };
        ui.sprite(&format!("container/{of}/scroller{state}"), [x, y + done, 12.0, 15.0]);
    }

    fn draw_anvil(&self, ui: &mut Ui, extra: &Extra, [x, y]: [f32; 2]) {
        let filled = self.slot_item(0).is_some();
        let state = if filled { "" } else { "_disabled" };
        ui.sprite(&format!("container/anvil/text_field{state}"), [x + 59.0, y + 20.0, 110.0, 16.0]);
        if filled {
            extra.name.draw(ui, x + 62.0, y + 24.0, 103.0, WHITE);
        }
        if (filled || self.slot_item(1).is_some()) && self.slot_item(2).is_none() {
            ui.sprite("container/anvil/error", [x + 99.0, y + 45.0, 28.0, 21.0]);
        }
        let cost = self.window_value(0);
        if cost <= 0 || !filled {
            return;
        }
        let creative = self.player.creative();
        let (text, possible) = if cost >= 40 && !creative {
            (ui.words.say("container.repair.expensive"), false)
        } else if self.slot_item(2).is_none() {
            return;
        } else {
            let text = ui.words.say("container.repair.cost").replace("%1$s", &cost.to_string());
            (text, creative || self.player.experience.1 >= i32::from(cost))
        };
        let text = plain(text);
        let width = ui.words.width(&text);
        ui.fill([x + 168.0 - width - 2.0, y + 67.0, width + 4.0, 12.0], [0, 0, 0, 79]);
        ui.text(&text, x + 168.0 - width, y + 69.0, if possible { [128, 255, 32, 255] } else { [255, 96, 96, 255] }, true);
    }

    fn draw_offers(&self, ui: &mut Ui, extra: &Extra, [x, y]: [f32; 2]) {
        let Some(offers) = self.offers() else { return };
        let trades = plain(ui.words.say("merchant.trades"));
        ui.text(&trades, x + 53.0 - (ui.words.width(&trades) / 2.0).floor(), y + 6.0, [64, 64, 64, 255], false);
        let chosen = extra.offer.and_then(|o| offers.offers.get(o));
        if chosen.is_some_and(|o| o.sold_out) {
            ui.sprite("container/villager/out_of_stock", [x + 183.0, y + 35.0, 28.0, 21.0]);
        }
        if offers.regular && offers.level < 5 {
            const NEEDED: [i32; 5] = [0, 10, 70, 150, 250];
            let level = offers.level.clamp(1, 4) as usize;
            let (from, to) = (NEEDED[level - 1], NEEDED[level]);
            ui.sprite("container/villager/experience_bar_background", [x + 136.0, y + 16.0, 102.0, 5.0]);
            let done = ((offers.experience - from) as f32 / (to - from) as f32).clamp(0.0, 1.0);
            let name = "gui/sprites/container/villager/experience_bar_current";
            ui.image(name, [x + 136.0, y + 16.0], [0.0, 0.0, (done * 101.0).floor() + 1.0, 5.0]);
        }
        let most = offers.offers.len().saturating_sub(7);
        let (state, down) = if most > 0 { ("", (113.0 * extra.first as f32 / most as f32).floor()) } else { ("_disabled", 0.0) };
        ui.sprite(&format!("container/villager/scroller{state}"), [x + 94.0, y + 18.0 + down, 6.0, 27.0]);
        let mut pointed = None;
        for (i, offer) in offers.offers.iter().enumerate().skip(extra.first).take(7) {
            let top = y + 18.0 + 20.0 * (i - extra.first) as f32;
            let area = [x + 5.0, top, 88.0, 20.0];
            let state = if ui.is_over(area) || extra.offer == Some(i) { "_highlighted" } else { "" };
            ui.sprite(&format!("widget/button{state}"), area);
            let arrow = if offer.sold_out { "trade_arrow_out_of_stock" } else { "trade_arrow" };
            ui.sprite(&format!("container/villager/{arrow}"), [x + 60.0, top + 5.0, 10.0, 9.0]);
            let items = [(&offer.wants[0], 10.0), (&offer.wants[1], 35.0), (&offer.gives, 73.0)];
            for (k, (item, left)) in items.into_iter().enumerate() {
                let Some(item) = item else { continue };
                let (left, top) = (x + left, top + 2.0);
                ui.item(item, left, top);
                ui.above();
                if k == 0 && offer.price != item.count {
                    ui.item_marks(&Item { count: item.count, ..item.clone() }, left, top, 0.0);
                    ui.sprite("container/villager/discount_strikethrough", [left + 7.0, top + 12.0, 9.0, 2.0]);
                    let price = plain(offer.price.to_string());
                    ui.text(&price, left + 31.0 - ui.words.width(&price), top + 9.0, WHITE, true);
                } else {
                    ui.item_marks(item, left, top, 0.0);
                }
                if ui.is_over([left, top, 16.0, 16.0]) {
                    pointed = Some(item);
                }
            }
        }
        if let Some(item) = pointed {
            let lines = describe(ui, item, self);
            ui.tooltip(&lines);
        }
    }

    fn draw_beacon(&self, ui: &mut Ui, extra: &Extra, [x, y]: [f32; 2]) {
        for (key, middle) in [("primary", 62.0), ("secondary", 169.0)] {
            let text = plain(ui.words.say(&format!("block.minecraft.beacon.{key}")));
            ui.centered(&text, x + middle, y + 10.0, [224, 224, 224, 255]);
        }
        let payments = ["netherite_ingot", "emerald", "diamond", "gold_ingot", "iron_ingot"];
        for (i, payment) in payments.into_iter().enumerate() {
            let id = self.facts.id("item", payment).unwrap_or(0) as u16;
            ui.item(&Item { id, count: 1, ..Item::default() }, x + 20.0 + 22.0 * i as f32, y + 109.0);
        }
        let mut pointed = None;
        for power in self.powers(extra) {
            let area = [x + power.area[0], y + power.area[1], 22.0, 22.0];
            let chosen = matches!(power.does, Power::Choose(place, effect) if extra.powers[place] == Some(effect));
            let state = match (power.ready, chosen) {
                (false, _) => "_disabled",
                (_, true) => "_selected",
                _ if ui.is_over(area) => "_highlighted",
                _ => "",
            };
            ui.sprite(&format!("container/beacon/button{state}"), area);
            let icon = [area[0] + 2.0, area[1] + 2.0];
            match power.does {
                Power::Choose(place, effect) => {
                    let name = self.facts.name("mob_effect", effect);
                    ui.image(&format!("mob_effect/{name}"), icon, [0.0, 0.0, 18.0, 18.0]);
                    if ui.is_over(area) {
                        let strong = if place == 1 && name != "regeneration" { " II" } else { "" };
                        pointed = Some(ui.words.say(&format!("effect.minecraft.{name}")) + strong);
                    }
                }
                Power::Accept => ui.sprite("container/beacon/confirm", [icon[0], icon[1], 18.0, 18.0]),
                Power::Cancel => ui.sprite("container/beacon/cancel", [icon[0], icon[1], 18.0, 18.0]),
            }
        }
        if let Some(text) = pointed {
            ui.tooltip(&[plain(text)]);
        }
    }

    /// The flag of a banner with one pattern after the other.
    fn draw_flag(&self, ui: &mut Ui, [x, y]: [f32; 2], size: f32, base: usize, layers: &[(String, usize)]) {
        let ground = ("base".to_owned(), base);
        for (pattern, color) in [&ground].into_iter().chain(layers) {
            if let Some(whole) = ui.art.texture(ui.atlas, &format!("entity/banner/{}", local(pattern))) {
                ui.picture([x, y, 20.0 * size, 40.0 * size], whole.part(1.0, 1.0, 20.0, 40.0), dye(*color));
            }
        }
    }

    fn draw_loom(&self, ui: &mut Ui, extra: &Extra, [x, y]: [f32; 2]) {
        let (patterns, chosen) = (self.patterns(), usize::try_from(self.window_value(0)).ok());
        self.draw_scroller(ui, "loom", [x + 119.0, y + 13.0], 41.0, extra.first, patterns.len(), 4);
        for (slot, name, at) in [(0, "banner", [13.0, 26.0]), (1, "dye", [33.0, 26.0]), (2, "banner_pattern", [23.0, 45.0])] {
            if self.slot_item(slot).is_none() {
                ui.sprite(&format!("container/slot/{name}"), [x + at[0], y + at[1], 16.0, 16.0]);
            }
        }
        let asset = |id: usize| self.named.banners.get(id).cloned();
        for (i, &id) in patterns.iter().enumerate().skip(extra.first * 4).take(16) {
            let place = i - extra.first * 4;
            let area = [x + 60.0 + 14.0 * (place % 4) as f32, y + 13.0 + 14.0 * (place / 4) as f32, 14.0, 14.0];
            let state = choice_state(ui, area, chosen == Some(i));
            ui.sprite(&format!("container/loom/pattern{state}"), area);
            if let Some(asset) = asset(id) {
                self.draw_flag(ui, [area[0] + 4.5, area[1] + 2.0], 0.25, 7, &[(asset, 0)]);
            }
        }
        let color = |item: &Item, end: &str| {
            let name = &self.facts.item(item.id).name;
            DYES.iter().position(|d| name.strip_suffix(end) == Some(d))
        };
        let Some((banner, base)) = self.slot_item(0).and_then(|b| Some((b, color(b, "_banner")?))) else { return };
        let mut layers = self.named.patterns(banner);
        if layers.len() >= 6 {
            ui.sprite("container/loom/error", [x + 138.0, y + 52.0, 26.0, 26.0]);
        } else if let Some(new) = chosen.and_then(|c| asset(*patterns.get(c)?)) {
            layers.extend(self.slot_item(1).and_then(|d| color(d, "_dye")).map(|color| (new, color)));
        }
        self.draw_flag(ui, [x + 141.0, y + 8.0], 1.0, base, &layers);
    }

    fn draw_cartography(&self, ui: &mut Ui, [x, y]: [f32; 2]) {
        let Some(id) = self.slot_item(0).and_then(crate::maps::map_id) else { return };
        let other = self.slot_item(1).map(|i| self.facts.item(i.id).name.as_str());
        match other {
            Some("paper") => {
                ui.sprite("container/cartography_table/scaled_map", [x + 67.0, y + 13.0, 66.0, 66.0]);
                self.draw_map_flat(ui, id, [x + 85.0, y + 31.0], 0.234);
            }
            Some("map") => {
                for shift in [16.0, 0.0] {
                    let at = [x + 67.0 + shift, y + 13.0 + shift, 50.0, 66.0];
                    ui.sprite("container/cartography_table/duplicated_map", at);
                    self.draw_map_flat(ui, id, [at[0] + 4.0, at[1] + 4.0], 0.33);
                    ui.above();
                }
            }
            _ => {
                ui.sprite("container/cartography_table/map", [x + 67.0, y + 13.0, 66.0, 66.0]);
                self.draw_map_flat(ui, id, [x + 71.0, y + 17.0], 0.45);
                if other.is_some() && self.slot_item(2).is_none() {
                    ui.sprite("container/cartography_table/error", [x + 35.0, y + 31.0, 28.0, 21.0]);
                }
            }
        }
    }
}

fn choice_state(ui: &Ui, area: [f32; 4], chosen: bool) -> &'static str {
    if chosen {
        "_selected"
    } else if ui.is_over(area) {
        "_highlighted"
    } else {
        ""
    }
}

#[derive(Clone, Copy, Debug)]
enum Power {
    Choose(usize, i32),
    Accept,
    Cancel,
}

struct PowerButton {
    area: [f32; 4],
    ready: bool,
    does: Power,
}

impl Game {
    pub(crate) fn edit_sign(&mut self, pos: [i32; 3], front: bool) {
        let side = if front { "front_text" } else { "back_text" };
        let old = self.things.data(pos).and_then(|d| d.get(side)?.get("messages")).map_or(&[][..], Nbt::list);
        let lines = std::array::from_fn(|i| Line::new(&old.get(i).map_or(String::new(), |t| joined(&self.words.spans(t)))));
        self.screen = crate::screen::Screen::Sign(SignEdit { pos, front, lines, row: 0 });
    }

    fn sign_picture(&self, sign: &SignEdit) -> (String, bool) {
        let name = &self.look.table.block(self.map.block(sign.pos).unwrap_or(0)).name;
        let name = local(name).trim_end_matches("_sign");
        let hanging = name.ends_with("_hanging");
        let wood = name.trim_end_matches("_hanging").trim_end_matches("_wall");
        (format!("gui/{}/{wood}", if hanging { "hanging_signs" } else { "signs" }), hanging)
    }

    /// `false` when the sign is finished.
    pub(crate) fn press_sign(&mut self, press: &Press, sign: &mut SignEdit, size: [f32; 2], mouse: [f32; 2]) -> bool {
        let most = if self.sign_picture(sign).1 { 60.0 } else { 90.0 };
        let line = &mut sign.lines[sign.row];
        match press {
            Press::Text(text) => {
                for letter in text.chars() {
                    let old = line.clone();
                    line.insert(letter.encode_utf8(&mut [0; 4]), 384);
                    if self.words.width(&plain(line.text.clone())) > most {
                        *line = old;
                    }
                }
            }
            Press::Key(KeyCode::ArrowUp) => sign.row = (sign.row + 3) % 4,
            Press::Key(KeyCode::ArrowDown | KeyCode::Enter | KeyCode::NumpadEnter) => sign.row = (sign.row + 1) % 4,
            Press::Key(key) => drop(line.key(*key)),
            Press::Down(0) if inside(mouse, done_button(size)) => return false,
            _ => {}
        }
        true
    }

    pub(crate) fn send_sign(&self, sign: &SignEdit) {
        self.send(&send::sign(sign.pos, sign.front, &std::array::from_fn(|i| sign.lines[i].text.clone())));
    }

    pub(crate) fn draw_sign(&self, ui: &mut Ui, sign: &SignEdit) {
        let middle = (ui.size[0] / 2.0).floor();
        ui.centered(&plain(ui.words.say("sign.edit")), middle, 40.0, WHITE);
        let (picture, hanging) = self.sign_picture(sign);
        let Some(whole) = ui.art.texture(ui.atlas, &picture) else { return };
        let large = if hanging { 4.5 } else { 96.0 / whole.width * 1.0 };
        let (width, height) = (whole.width * large, whole.height * large);
        let top = 70.0;
        ui.picture([middle - width / 2.0, top, width, height], whole, WHITE);
        // The board's middle: a standing sign has its post below, a hanging one its chains above.
        let (center, line, scale) = if hanging { (top + height * 0.72, 9.0, 1.0) } else { (top + 24.0, 10.0, 0.976) };
        let data = self.things.data(sign.pos).and_then(|d| d.get(if sign.front { "front_text" } else { "back_text" }));
        let color = data.and_then(|d| d.get("color")).and_then(Nbt::str).unwrap_or("black");
        let color = crate::blocks::sign_color(color);
        let whole_scale = ui.scale;
        ui.scale *= scale;
        for (i, text) in sign.lines.iter().enumerate() {
            let y = center / scale + (i as f32 - 2.0) * line;
            let spans = plain(text.text.clone());
            let left = middle / scale - (ui.words.width(&spans) / 2.0).floor();
            ui.text(&spans, left, y, color, false);
            if i == sign.row && (ui.tick / 6).is_multiple_of(2) {
                let at = left + ui.words.width(&plain(&text.text[..text.cursor]));
                ui.fill([at, y - 1.0, 1.0, 9.0], color);
            }
        }
        ui.scale = whole_scale;
        frost_button(ui, "gui.done", done_button(ui.size));
    }

    pub(crate) fn open_book(&mut self, off_hand: bool) {
        let slot = if off_hand { crate::inventory::OFF_HAND } else { crate::inventory::HOTBAR + self.player.slot };
        let Some(content) = self.inventory.own.slots[slot].as_ref().and_then(|i| i.component("written_book_content")).cloned()
        else {
            return;
        };
        self.read_book(&content);
    }

    /// `content` as in the component of a written book.
    pub(crate) fn read_book(&mut self, content: &Nbt) {
        let [_, _, _, pages, _] = unpack(content);
        let pages = pages.list().iter().map(|page| self.words.spans(unpack::<1>(page)[0])).collect();
        self.screen = crate::screen::Screen::Book(Book { pages: Pages::Read(pages), page: 0, lectern: false });
    }

    /// `true` if the held item is a book that can be written.
    pub(crate) fn write_book(&mut self) -> bool {
        let Some(item) = self.held().filter(|i| self.facts.item(i.id).name == "writable_book") else { return false };
        let pages = item.component("writable_book_content").map_or(&[][..], Nbt::list);
        let mut pages: Vec<Line> = pages.iter().map(|p| Line::new(unpack::<1>(p)[0].str().unwrap_or(""))).collect();
        if pages.is_empty() {
            pages.push(Line::default());
        }
        let pages = Pages::Write { slot: self.player.slot as i32, pages, title: None };
        self.screen = crate::screen::Screen::Book(Book { pages, page: 0, lectern: false });
        true
    }

    pub(crate) fn send_book(&self, book: &Book) {
        if let Pages::Write { slot, pages, title } = &book.pages {
            let mut texts: Vec<String> = pages.iter().map(|p| p.text.clone()).collect();
            while texts.last().is_some_and(String::is_empty) {
                texts.pop();
            }
            let title = title.as_ref().map(|t| t.text.trim()).filter(|t| !t.is_empty());
            self.send(&send::book(*slot, &texts, title));
        }
    }

    /// `false` when the book is closed.
    pub(crate) fn press_book(&mut self, press: &Press, book: &mut Book, size: [f32; 2], mouse: [f32; 2]) -> bool {
        let [x, y] = [((size[0] - BOOK[0]) / 2.0).floor(), 2.0];
        let hit = |area: [f32; 4]| *press == Press::Down(0) && inside(mouse, area);
        let mut turn = match press {
            Press::Key(KeyCode::PageUp) => -1,
            Press::Key(KeyCode::PageDown) => 1,
            _ if hit([x + 43.0, y + 157.0, 23.0, 13.0]) => -1,
            _ if hit([x + 116.0, y + 157.0, 23.0, 13.0]) => 1,
            _ => 0,
        };
        let [first, second] = book_buttons(size);
        match &mut book.pages {
            Pages::Read(pages) => {
                if book.lectern && hit(first) {
                    self.press_container(3);
                    return true;
                }
                if hit(second) || hit(first) {
                    return false;
                }
                let word = pages.get(book.page).filter(|_| *press == Press::Down(0));
                let word = word.and_then(|p| word_of_page(&self.words, p, [x, y], mouse)?.does?.click.clone());
                if let Some(click) = word {
                    let count = pages.len() as i64;
                    match click {
                        Click::Page(page) if (1..=count).contains(&page) => turn = page as isize - 1 - book.page as isize,
                        _ => self.follow(&click, true),
                    }
                    if matches!(click, Click::Run(_)) {
                        return false;
                    }
                }
                turn += match press {
                    Press::Wheel(up) if *up > 0.0 => -1,
                    Press::Wheel(_) => 1,
                    _ => 0,
                };
                let next = book.page.saturating_add_signed(turn).min(pages.len().saturating_sub(1));
                if next != book.page && book.lectern {
                    self.press_container(if next > book.page { 2 } else { 1 });
                } else if next != book.page {
                    book.page = next;
                    self.chime("item.book.page_turn", 0.25);
                }
            }
            Pages::Write { title: Some(title), .. } => {
                match press {
                    Press::Text(text) => title.insert(text, 15),
                    Press::Key(key) => drop(title.key(*key)),
                    _ => {}
                }
                let named = !title.text.trim().is_empty();
                if hit(second) {
                    if let Pages::Write { title, .. } = &mut book.pages {
                        *title = None;
                    }
                } else if hit(first) && named {
                    return false;
                }
            }
            Pages::Write { pages, title, .. } => {
                if hit(first) {
                    *title = Some(Line::default());
                } else if hit(second) {
                    return false;
                }
                let next = book.page.saturating_add_signed(turn);
                if next == pages.len() && next < 100 {
                    pages.push(Line::default());
                }
                let next = next.min(pages.len() - 1);
                if next != book.page {
                    book.page = next;
                    self.chime("item.book.page_turn", 0.25);
                }
                let page = &mut pages[book.page];
                let old = page.clone();
                match press {
                    Press::Text(text) => page.insert(text, 1024),
                    Press::Key(KeyCode::Enter | KeyCode::NumpadEnter) => page.insert_break(),
                    Press::Key(key) => drop(page.key(*key)),
                    _ => {}
                }
                // An empty last line needs its place as well.
                let lines = self.words.wrap(&plain(format!("{}_", page.text)), PAGE_WIDTH).len();
                if page.text != old.text && lines > PAGE_LINES {
                    *page = old;
                }
            }
        }
        true
    }

    pub(crate) fn draw_book(&self, ui: &mut Ui, book: &Book) {
        let [x, y] = [((ui.size[0] - BOOK[0]) / 2.0).floor(), 2.0];
        ui.image("gui/book", [x, y], [0.0, 0.0, BOOK[0], BOOK[1]]);
        let [first, second] = book_buttons(ui.size);
        let count = match &book.pages {
            Pages::Read(pages) => pages.len().max(1),
            Pages::Write { title: Some(title), .. } => {
                let middle = x + 36.0 + 57.0;
                let centered = |ui: &mut Ui, text: String, y: f32, color| {
                    let text = plain(text);
                    ui.text(&text, middle - (ui.words.width(&text) / 2.0).floor(), y, color, false);
                };
                centered(ui, ui.words.say("book.editTitle"), y + 34.0, INK);
                let cursor = if (ui.tick / 6).is_multiple_of(2) { "_" } else { " " };
                centered(ui, format!("{}{cursor}", title.text), y + 50.0, INK);
                let by = ui.words.say("book.byAuthor").replace("%1$s", self.own_name());
                centered(ui, by, y + 60.0, [85, 85, 85, 255]);
                for (i, line) in ui.words.wrap(&plain(ui.words.say("book.finalizeWarning")), PAGE_WIDTH).iter().enumerate() {
                    ui.text(line, x + 36.0, y + 82.0 + 9.0 * i as f32, INK, false);
                }
                frost_button(ui, "book.finalizeButton", first);
                return frost_button(ui, "gui.cancel", second);
            }
            Pages::Write { pages, .. } => pages.len(),
        };
        let number = ui.words.say("book.pageIndicator");
        let number = plain(number.replace("%1$s", &(book.page + 1).to_string()).replace("%2$s", &count.to_string()));
        ui.text(&number, x + 148.0 - ui.words.width(&number), y + 16.0, INK, false);
        let mut lines = Vec::new();
        match &book.pages {
            Pages::Read(pages) => {
                lines = pages.get(book.page).map_or_else(Vec::new, |p| ui.words.wrap(p, PAGE_WIDTH));
                if book.lectern {
                    frost_button(ui, "lectern.take_book", first);
                    frost_button(ui, "gui.done", second);
                } else {
                    frost_button(ui, "gui.done", [first[0], first[1], 200.0, 20.0]);
                }
            }
            Pages::Write { pages, .. } => {
                if let Some(page) = pages.get(book.page) {
                    lines = ui.words.wrap(&plain(page.text.clone()), PAGE_WIDTH);
                    // Where the letters before the cursor end.
                    let before = ui.words.wrap(&plain(format!("{}_", &page.text[..page.cursor])), PAGE_WIDTH);
                    if let Some(last) = before.last().filter(|_| (ui.tick / 6).is_multiple_of(2)) {
                        let end = plain("_");
                        let at = x + 36.0 + ui.words.width(last) - ui.words.width(&end);
                        ui.fill([at, y + 31.0 + 9.0 * (before.len() - 1) as f32, 1.0, 9.0], INK);
                    }
                }
                frost_button(ui, "book.signButton", first);
                frost_button(ui, "gui.done", second);
            }
        }
        for (i, line) in lines.iter().take(PAGE_LINES).enumerate() {
            ui.text(line, x + 36.0, y + 32.0 + 9.0 * i as f32, INK, false);
        }
        if let Pages::Read(pages) = &book.pages
            && let Some(does) = pages.get(book.page).and_then(|p| word_of_page(ui.words, p, [x, y], ui.mouse)?.does)
            && !does.hint.is_empty()
        {
            ui.tooltip(&does.hint);
        }
        let more = book.page + 1 < count || matches!(book.pages, Pages::Write { .. }) && count < 100;
        for (shown, name, left) in [(book.page > 0, "backward", 43.0), (more, "forward", 116.0)] {
            if shown {
                let area = [x + left, y + 157.0, 23.0, 13.0];
                let state = if ui.is_over(area) { "_highlighted" } else { "" };
                ui.sprite(&format!("widget/page_{name}{state}"), area);
            }
        }
    }
}

/// What is under the mouse on a finished page of a book at `x` and `y`.
fn word_of_page(words: &Words, page: &[Span], [x, y]: [f32; 2], mouse: [f32; 2]) -> Option<Span> {
    let row = ((mouse[1] - y - 32.0) / 9.0).floor();
    let row = Some(row).filter(|r| (0.0..PAGE_LINES as f32).contains(r))? as usize;
    words.word_at(words.wrap(page, PAGE_WIDTH).get(row)?, x + 36.0, mouse[0])
}

fn done_button(size: [f32; 2]) -> [f32; 4] {
    let [x, _, width, height] = button(size, 0);
    [x, size[1] / 4.0 + 144.0, width, height]
}

fn book_buttons(size: [f32; 2]) -> [[f32; 4]; 2] {
    let middle = (size[0] / 2.0).floor();
    [[middle - 100.0, 196.0, 98.0, 20.0], [middle + 2.0, 196.0, 98.0, 20.0]]
}

/// A button in the look of Frost with a text from the language file.
fn frost_button(ui: &mut Ui, key: &str, area: [f32; 4]) {
    let text = ui.words.say(key);
    face(ui, &text, area, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_of_a_component_are_empty() {
        assert_eq!(unpack::<2>(&Nbt::List(vec![Nbt::Int(1)])), [&Nbt::Int(1), &Nbt::End]);
    }
}
