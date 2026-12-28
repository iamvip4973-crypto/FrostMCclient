//! Windows over the game: chat, inventory, containers, the creative inventory, the pause menu and the end of a life.

use frost_net::{Item, Nbt, send};
use winit::keyboard::KeyCode;

use crate::chat::Writing;
use crate::dialogs::{Book, Extra, SignEdit};
use crate::entities::Entity;
use crate::facts::Facts;
use crate::game::Game;
use crate::hints::describe;
use crate::hud::{draw_figure, draw_player};
use crate::inventory::{HOTBAR, OFF_HAND};
use crate::keys::{Act, Bind};
use crate::layout::{self, Layout};
use crate::text::{Span, Words, plain, split};
use crate::ui::{Ui, WHITE};

/// A line that the player types into.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub text: String,
    /// In bytes.
    pub cursor: usize,
}

impl Line {
    pub fn new(text: &str) -> Self {
        Self { text: text.to_owned(), cursor: text.len() }
    }

    pub fn insert(&mut self, text: &str, most: usize) {
        for letter in text.chars().filter(|c| !c.is_control() && *c != '§') {
            if self.text.chars().count() < most {
                self.text.insert(self.cursor, letter);
                self.cursor += letter.len_utf8();
            }
        }
    }

    fn before(&self) -> usize {
        self.text[..self.cursor].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    /// Another line within the same text.
    pub fn insert_break(&mut self) {
        self.text.insert(self.cursor, '\n');
        self.cursor += 1;
    }

    /// `true` if the key meant something for the line.
    pub fn key(&mut self, key: KeyCode) -> bool {
        let after = self.text[self.cursor..].chars().next().map_or(self.cursor, |c| self.cursor + c.len_utf8());
        match key {
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor = self.before();
                self.text.remove(self.cursor);
            }
            KeyCode::Delete if self.cursor < self.text.len() => {
                self.text.remove(self.cursor);
            }
            KeyCode::ArrowLeft => self.cursor = self.before(),
            KeyCode::ArrowRight => self.cursor = after,
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Backspace | KeyCode::Delete => {}
            _ => return false,
        }
        true
    }

    pub fn draw(&self, ui: &mut Ui, x: f32, y: f32, width: f32, color: [u8; 4]) {
        // The end of a long text is shown, or what is around the cursor.
        let mut start = 0;
        while ui.words.width(&plain(&self.text[start..self.cursor])) > width - 8.0 {
            start += self.text[start..].chars().next().map_or(1, char::len_utf8);
        }
        let mut shown = &self.text[start..];
        while ui.words.width(&plain(shown)) > width {
            shown = &shown[..shown.char_indices().next_back().map_or(0, |(i, _)| i)];
        }
        ui.write(shown, x, y, color);
        if (ui.tick / 6).is_multiple_of(2) {
            let at = x + ui.words.width(&plain(&self.text[start..self.cursor]));
            ui.fill([at, y - 1.0, 1.0, 10.0], color);
        }
    }
}

#[derive(Debug, Default)]
pub enum Screen {
    #[default]
    None,
    Chat(Writing),
    /// The player's own window or an open container.
    Items(Drag),
    Creative(Creative),
    Sign(SignEdit),
    Book(Book),
    Advancements(crate::advancements::Page),
    Form(Box<crate::forms::Form>),
    /// Whether to open an address, and what comes afterwards.
    Link(String, Box<Screen>),
    /// The player lies in a bed.
    Bed,
    /// Ticks since the end, because its buttons wait a moment.
    Dead(u32),
}

/// Spreading the carried items over several places.
#[derive(Debug, Default)]
pub struct Drag {
    button: Option<u8>,
    slots: Vec<usize>,
    /// When and where the last click was, for double clicks.
    last: Option<(u64, usize)>,
    pub extra: Extra,
    pub book: Box<crate::recipes::Book>,
    /// The slot of a bundle and the item in it that the wheel has reached.
    bundle: Option<(usize, usize)>,
}

#[derive(Debug, Default)]
pub struct Creative {
    pub tab: usize,
    /// Of the tabs.
    pub page: usize,
    pub scroll: f32,
    pub search: Line,
    pub found: Vec<Item>,
    scrolling: bool,
}

/// What the player did with keyboard or mouse.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    Key(KeyCode),
    Text(String),
    /// Button 0 is left, 1 right, 2 the middle.
    Down(u8),
    Up(u8),
    Moved,
    Wheel(f32),
}

/// Keys that change the meaning of others.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

/// What the window has to do after a press.
#[derive(Debug, PartialEq)]
pub enum Wish {
    Nothing,
    /// Shows the pause menu.
    Menu,
    /// To the page with the modules.
    Modules,
    /// One of the keys for shader packs.
    Shaders(Act),
    Leave,
}

/// A button's place in a column in the middle of the screen.
pub fn button(size: [f32; 2], number: usize) -> [f32; 4] {
    [size[0] / 2.0 - 100.0, (size[1] / 4.0 + 40.0 + 24.0 * number as f32).floor(), 200.0, 20.0]
}

pub fn inside([x, y]: [f32; 2], area: [f32; 4]) -> bool {
    x >= area[0] && x < area[0] + area[2] && y >= area[1] && y < area[1] + area[3]
}

fn corner(size: [f32; 2], window: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| ((size[i] - window[i]) / 2.0).floor())
}

const CREATIVE: [f32; 2] = [195.0, 136.0];

impl Game {
    pub fn has_screen(&self) -> bool {
        !matches!(self.screen, Screen::None)
    }

    /// The place of the hotbar that a key stands for.
    fn hotbar_key(&self, key: KeyCode) -> Option<u8> {
        self.settings.keys.on(Bind::Key(key)).find_map(|act| if let Act::Slot(slot) = act { Some(slot) } else { None })
    }

    fn layout(&self) -> Layout {
        match &self.inventory.open {
            Some(crate::inventory::Window { mount: Some((id, columns)), .. }) => {
                let nautilus = self.crowd.all.get(id).is_some_and(|m| m.kind.ends_with("nautilus"));
                layout::mount(nautilus, usize::try_from(*columns).unwrap_or(0).min(5))
            }
            Some(window) => layout::container(self.facts.name("menu", window.kind), window.slots.len()),
            None => layout::own(),
        }
    }

    /// The place under the mouse.
    fn slot_at(&self, size: [f32; 2], mouse: [f32; 2]) -> Option<usize> {
        let layout = self.layout();
        let [x, y] = corner(size, layout.size);
        layout.slots.iter().position(|s| inside(mouse, [x + s[0] - 1.0, y + s[1] - 1.0, 18.0, 18.0]))
    }

    pub(crate) fn slots(&self) -> (&[Option<Item>], i32, i32) {
        let window = self.inventory.open.as_ref().unwrap_or(&self.inventory.own);
        (&window.slots, window.id, window.state)
    }

    fn click(&mut self, slot: i16, button: u8, how: send::Click) {
        let (_, id, state) = self.slots();
        self.recipes.ghost = None;
        self.send(&send::click(id, state, slot, button, how));
    }

    pub fn open_inventory(&mut self) {
        self.screen = if self.player.creative() {
            let mut creative =
                Creative { tab: self.creative_tab, page: self.facts.tabs[self.creative_tab].page, ..Creative::default() };
            self.fill(&mut creative);
            Screen::Creative(creative)
        } else {
            Screen::Items(Drag::default())
        };
    }

    fn close_container(&mut self) {
        let id = self.inventory.open.take().map_or(0, |w| w.id);
        self.send(&send::close_container(id));
        self.inventory.carried = None;
        self.recipes.ghost = None;
    }

    pub fn close_screen(&mut self) {
        match std::mem::take(&mut self.screen) {
            Screen::Items(_) => self.close_container(),
            Screen::Sign(sign) => self.send_sign(&sign),
            Screen::Book(book) if book.lectern => self.close_container(),
            Screen::Book(book) => self.send_book(&book),
            Screen::Creative(creative) => {
                self.creative_tab = creative.tab;
                self.send(&send::close_container(0));
                self.inventory.carried = None;
            }
            _ => {}
        }
    }

    /// Handles a press while a window is open. `size` and `mouse` are in pixels of the interface.
    pub fn press(&mut self, press: &Press, held: Held, size: [f32; 2], mouse: [f32; 2]) -> Wish {
        if held.control && *press == Press::Key(KeyCode::KeyV) {
            return crate::system::pasted().map_or(Wish::Nothing, |t| self.press(&Press::Text(t), Held::default(), size, mouse));
        }
        // What control does with a letter is no letter.
        if held.control && !held.alt && matches!(press, Press::Text(_)) {
            return Wish::Nothing;
        }
        if *press == Press::Key(KeyCode::Escape) && !matches!(self.screen, Screen::Dead(_) | Screen::Form(_)) {
            if matches!(self.screen, Screen::Bed) {
                self.send(&send::leave_bed(self.player.entity_id));
            }
            self.close_screen();
            return Wish::Nothing;
        }
        let mut screen = std::mem::take(&mut self.screen);
        let keep = match &mut screen {
            Screen::None => false,
            Screen::Chat(writing) => self.press_chat(press, writing, held.shift, size, mouse),
            Screen::Sign(sign) => self.press_sign(press, sign, size, mouse),
            Screen::Book(book) => self.press_book(press, book, size, mouse),
            Screen::Advancements(page) => self.press_advancements(press, page, size, mouse),
            Screen::Form(_) if *press == Press::Down(0) && inside(mouse, crate::forms::leave_area(size)) => return Wish::Leave,
            Screen::Form(form) => self.press_form(press, form, size, mouse),
            Screen::Link(url, before) => {
                let [yes, no] = crate::chat::link_buttons(size).map(|b| *press == Press::Down(0) && inside(mouse, b));
                if yes {
                    crate::system::open_link(url);
                }
                if yes || no {
                    self.next_screen = Some(std::mem::take(before));
                }
                true
            }
            Screen::Bed => {
                if *press == Press::Down(0) && inside(mouse, bed_button(size)) {
                    self.send(&send::leave_bed(self.player.entity_id));
                }
                true
            }
            Screen::Items(drag) => self.press_items(press, held, size, mouse, drag),
            Screen::Creative(creative) => self.press_creative(press, held, size, mouse, creative),
            Screen::Dead(ticks) => {
                let hit = |number| *press == Press::Down(0) && *ticks > 20 && inside(mouse, button(size, number));
                if hit(1) {
                    return Wish::Leave;
                }
                if hit(0) {
                    self.send(&send::respawn());
                }
                !hit(0)
            }
        };
        self.screen = screen;
        if !keep || std::mem::take(&mut self.close_later) {
            self.close_screen();
        }
        match self.next_screen.take() {
            Some(Screen::Link(url, _)) => self.screen = Screen::Link(url, Box::new(std::mem::take(&mut self.screen))),
            Some(next) => {
                self.close_screen();
                self.screen = next;
            }
            None => {}
        }
        Wish::Nothing
    }

    fn press_items(&mut self, press: &Press, held: Held, size: [f32; 2], mouse: [f32; 2], drag: &mut Drag) -> bool {
        let slot = self.slot_at(size, mouse);
        let layout = self.layout();
        let [x, y] = corner(size, layout.size);
        let outside = !inside(mouse, [x, y, layout.size[0], layout.size[1]]);
        if self.press_extra(press, mouse, [x, y], &mut drag.extra)
            || self.press_recipes(press, held.shift, mouse, [x, y], &mut drag.book)
        {
            return true;
        }
        match press {
            Press::Key(key) if self.settings.keys.is(*key, Act::Inventory) => return false,
            Press::Key(key) if self.settings.keys.is(*key, Act::Drop) => {
                if let Some(slot) = slot {
                    self.click(slot as i16, u8::from(held.control), send::Click::Throw);
                }
            }
            Press::Key(key) => {
                let number = self.hotbar_key(*key);
                let number = number.or(self.settings.keys.is(*key, Act::Swap).then_some(40));
                if let (Some(slot), Some(number)) = (slot, number) {
                    self.click(slot as i16, number, send::Click::Swap);
                }
            }
            Press::Down(button @ (0 | 1)) => {
                let twice = drag.last.is_some_and(|(at, s)| Some(s) == slot && self.ticks < at + 5) && *button == 0;
                drag.last = slot.map(|s| (self.ticks, s));
                match slot {
                    Some(slot) if held.shift => self.click(slot as i16, *button, send::Click::Quick),
                    Some(slot) if twice && self.inventory.carried.is_some() => self.click(slot as i16, 0, send::Click::Collect),
                    // The end of the press tells whether the items are spread.
                    Some(slot) if self.inventory.carried.is_some() => (drag.button, drag.slots) = (Some(*button), vec![slot]),
                    Some(slot) => self.click(slot as i16, *button, send::Click::Pickup),
                    None if outside => self.click(-999, *button, send::Click::Pickup),
                    None => {}
                }
            }
            Press::Down(2) if self.player.creative() => {
                if let Some(slot) = slot {
                    self.click(slot as i16, 2, send::Click::Clone);
                }
            }
            Press::Wheel(up) => {
                let held = |s: usize| Some(self.slots().0.get(s)?.as_ref()?.component("bundle_contents")?.list().len());
                if let Some((slot, count)) = slot.and_then(|s| Some((s, held(s)?))).filter(|s| s.1 > 0) {
                    let step = if *up > 0.0 { count - 1 } else { 1 };
                    let next = drag.bundle.filter(|b| b.0 == slot).map_or(0, |b| (b.1 + step) % count);
                    drag.bundle = Some((slot, next));
                    self.send(&send::bundle_item(slot as i32, next as i32));
                }
            }
            Press::Moved => {
                if let Some((before, _)) = drag.bundle.filter(|b| Some(b.0) != slot) {
                    drag.bundle = None;
                    self.send(&send::bundle_item(before as i32, -1));
                }
                if let Some(slot) = slot.filter(|s| drag.button.is_some() && !drag.slots.contains(s)) {
                    let items = self.slots().0;
                    let there = items.get(slot).and_then(Option::as_ref);
                    let fits = there.is_none_or(|i| self.inventory.carried.as_ref().is_some_and(|c| c.stacks_with(i)));
                    let enough = self.inventory.carried.as_ref().is_some_and(|c| c.count as usize > drag.slots.len());
                    if fits && enough {
                        drag.slots.push(slot);
                    }
                }
            }
            Press::Up(_) => {
                if let Some(button) = drag.button.take() {
                    match &drag.slots[..] {
                        [slot] => self.click(*slot as i16, button, send::Click::Pickup),
                        slots => {
                            self.click(-999, button * 4, send::Click::Drag);
                            for slot in slots {
                                self.click(*slot as i16, button * 4 + 1, send::Click::Drag);
                            }
                            self.click(-999, button * 4 + 2, send::Click::Drag);
                        }
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn press_creative(&mut self, press: &Press, held: Held, size: [f32; 2], mouse: [f32; 2], creative: &mut Creative) -> bool {
        let [x, y] = corner(size, CREATIVE);
        let facts = std::rc::Rc::clone(&self.facts);
        let tabs = &facts.tabs;
        let kind = tabs[creative.tab].kind.as_str();
        let most = creative.most_scroll();
        let over = |at: [f32; 2]| inside(mouse, [x + at[0] - 1.0, y + at[1] - 1.0, 18.0, 18.0]);
        let own = creative_slots(kind).find(|(_, at)| over(*at)).map(|s| s.0);
        match press {
            Press::Text(text) if kind == "search" => {
                creative.search.insert(text, 50);
                self.fill(creative);
            }
            Press::Key(key) if kind == "search" && creative.search.key(*key) => self.fill(creative),
            Press::Key(key) if kind != "search" && self.settings.keys.is(*key, Act::Inventory) => return false,
            Press::Key(key) if let Some(slot) = own => {
                if kind != "search" && self.settings.keys.is(*key, Act::Drop) {
                    self.throw_creative(slot, held.control);
                }
                let number = self.hotbar_key(*key).map(|n| HOTBAR + usize::from(n));
                let number = number.or(self.settings.keys.is(*key, Act::Swap).then_some(OFF_HAND));
                if let Some(number) = number.filter(|n| *n != slot && kind != "search") {
                    let (here, there) = (self.inventory.own.slots[slot].clone(), self.inventory.own.slots[number].clone());
                    if there.as_ref().is_none_or(|i| i.count <= self.room(slot, i)) {
                        self.put(slot, there);
                        self.put(number, here);
                    }
                }
            }
            Press::Key(key) => {
                let number = self.hotbar_key(*key).filter(|_| kind != "search");
                if let (Some(number), Some(item)) = (number, self.creative_item(creative, [x, y], mouse)) {
                    let item = Item { count: self.facts.max_stack(&item), ..item };
                    self.put(HOTBAR + usize::from(number), Some(item));
                }
            }
            Press::Wheel(up) if most > 0.0 => creative.scroll = (creative.scroll - up.signum() / most).clamp(0.0, 1.0),
            Press::Up(_) => creative.scrolling = false,
            Press::Moved if creative.scrolling => creative.scroll = ((mouse[1] - y - 25.5) / 97.0).clamp(0.0, 1.0),
            Press::Down(button) => {
                let (shown, pages) = tabs_on(tabs, creative.page);
                let turn = pages_area([x, y]);
                if pages > 1 && inside(mouse, turn) {
                    let step = if mouse[0] < turn[0] + turn[2] / 2.0 { pages - 1 } else { 1 };
                    creative.page = (creative.page + step) % pages;
                    return true;
                }
                if let Some(tab) = shown.into_iter().find(|t| inside(mouse, tab_area(&tabs[*t], [x, y]))) {
                    creative.tab = tab;
                    creative.scroll = 0.0;
                    self.fill(creative);
                    return true;
                }
                if !inside(mouse, [x, y, CREATIVE[0], CREATIVE[1]]) {
                    if let Some(carried) = &mut self.inventory.carried {
                        let count = if *button == 1 { 1 } else { carried.count };
                        let thrown = Item { count, ..carried.clone() };
                        carried.count -= count;
                        self.send(&send::creative_slot(-1, Some(&thrown)));
                        self.inventory.carried = self.inventory.carried.take().filter(|c| c.count > 0);
                    }
                    return true;
                }
                if inside(mouse, [x + 175.0, y + 18.0, 14.0, 112.0]) && kind != "inventory" {
                    creative.scrolling = most > 0.0;
                    creative.scroll = ((mouse[1] - y - 25.5) / 97.0).clamp(0.0, 1.0);
                    return true;
                }
                if kind == "inventory" && inside(mouse, [x + 172.0, y + 111.0, 18.0, 18.0]) {
                    if held.shift {
                        (0..46).for_each(|slot| self.put(slot, None));
                    }
                    self.inventory.carried = None;
                    return true;
                }
                if let Some(slot) = own.filter(|_| held.shift && kind == "inventory") {
                    self.move_creative(slot);
                } else if let Some(slot) = own {
                    self.click_creative(slot, *button, held.shift);
                } else if let Some(item) = self.creative_item(creative, [x, y], mouse) {
                    let most = self.facts.max_stack(&item);
                    self.inventory.carried = match self.inventory.carried.take() {
                        Some(carried) if carried.stacks_with(&item) => {
                            let count = if *button == 1 {
                                carried.count - 1
                            } else if held.shift {
                                most
                            } else {
                                (carried.count + 1).min(most)
                            };
                            Some(Item { count, ..carried }).filter(|c| c.count > 0)
                        }
                        Some(_) => None,
                        None => Some(Item { count: if held.shift || *button == 2 { most } else { 1 }, ..item }),
                    };
                } else if kind != "inventory" && inside(mouse, [x + 9.0, y + 18.0, 162.0, 90.0]) {
                    self.inventory.carried = None;
                }
            }
            _ => {}
        }
        true
    }

    /// Changes one place of the own inventory, as only creative players may.
    fn put(&mut self, slot: usize, item: Option<Item>) {
        self.send(&send::creative_slot(slot as i16, item.as_ref()));
        self.inventory.own.slots[slot] = item;
    }

    /// How many of an item a place of the own inventory takes.
    fn room(&self, slot: usize, item: &Item) -> i32 {
        match slot {
            5..=8 => i32::from(self.facts.component(item, "equippable")["slot"].as_str() == Some(ARMOR[slot - 5])),
            _ => self.facts.max_stack(item),
        }
    }

    fn throw_creative(&mut self, slot: usize, all: bool) {
        let Some(item) = self.inventory.own.slots[slot].clone() else { return };
        let count = if all { item.count } else { 1 };
        self.send(&send::creative_slot(-1, Some(&Item { count, ..item.clone() })));
        self.put(slot, Some(Item { count: item.count - count, ..item }).filter(|i| i.count > 0));
    }

    /// With shift: armour goes on or off, other things change between the bag and the hotbar.
    fn move_creative(&mut self, slot: usize) {
        let Some(mut item) = self.inventory.own.slots[slot].clone() else { return };
        let worn = self.facts.component(&item, "equippable")["slot"].as_str();
        let place = ARMOR.iter().position(|a| worn == Some(*a)).map(|i| i + 5);
        let place = place.or((worn == Some("offhand")).then_some(OFF_HAND));
        let place = place.filter(|p| slot >= 9 && slot != OFF_HAND && self.inventory.own.slots[*p].is_none());
        let other = match slot {
            9..HOTBAR => HOTBAR..OFF_HAND,
            HOTBAR..OFF_HAND => 9..HOTBAR,
            _ => 9..OFF_HAND,
        };
        let goals: Vec<usize> = place.into_iter().chain(other).collect();
        // First to others of its kind, then to an empty place.
        for empty in [false, true] {
            for &goal in &goals {
                let there = self.inventory.own.slots[goal].as_ref();
                let count = match there {
                    Some(there) if !empty && there.stacks_with(&item) => there.count,
                    None if empty => 0,
                    _ => continue,
                };
                let moved = (self.room(goal, &item) - count).min(item.count);
                if moved > 0 {
                    item.count -= moved;
                    self.put(goal, Some(Item { count: count + moved, ..item.clone() }));
                }
                if item.count == 0 {
                    return self.put(slot, None);
                }
            }
        }
        self.put(slot, Some(item));
    }

    fn click_creative(&mut self, slot: usize, button: u8, shift: bool) {
        let room = self.inventory.carried.as_ref().map_or(64, |c| self.room(slot, c));
        if room == 0 && !shift {
            return;
        }
        let there = self.inventory.own.slots[slot].take();
        let carried = self.inventory.carried.take();
        // Only one hat fits on a head.
        let button = if there.is_none() && button == 0 && room == 1 { 1 } else { button };
        let most = there.as_ref().or(carried.as_ref()).map_or(64, |i| self.facts.max_stack(i));
        let with = |item: Item, count: i32| Some(Item { count, ..item }).filter(|i| i.count > 0);
        let (new, carried) = match (there, carried) {
            (_, carried) if shift => (None, carried),
            (Some(there), carried) if button == 2 => (Some(there.clone()), carried.or(with(there, most))),
            (Some(there), None) if button == 1 => {
                let taken = (there.count + 1) / 2;
                (with(there.clone(), there.count - taken), with(there, taken))
            }
            (None, Some(carried)) if button == 1 => (with(carried.clone(), 1), with(carried.clone(), carried.count - 1)),
            (Some(there), Some(carried)) if there.stacks_with(&carried) => {
                let moved = if button == 1 { 1 } else { carried.count }.min(most - there.count).max(0);
                (with(there.clone(), there.count + moved), with(carried.clone(), carried.count - moved))
            }
            (there, carried) => (carried, there),
        };
        self.put(slot, new);
        self.inventory.carried = carried;
    }

    fn creative_item(&self, creative: &Creative, [x, y]: [f32; 2], mouse: [f32; 2]) -> Option<Item> {
        let area = [x + 8.0, y + 17.0, 162.0, 90.0];
        if self.facts.tabs[creative.tab].kind == "inventory" || !inside(mouse, area) {
            return None;
        }
        let (column, row) = (((mouse[0] - area[0]) / 18.0) as usize, ((mouse[1] - area[1]) / 18.0) as usize);
        creative.found.get((creative.first_row() + row) * 9 + column).filter(|i| i.count > 0).cloned()
    }

    fn fill(&self, creative: &mut Creative) {
        creative.fill(&self.facts);
        if self.facts.tabs[creative.tab].kind == "hotbar" {
            let nothing = || Item { id: 0, count: 0, ..Item::default() };
            let row = |number| self.hotbars.get(number, &self.facts).unwrap_or_else(|| vec![None; 9]);
            creative.found = (0..9).flat_map(row).map(|item| item.unwrap_or_else(nothing)).collect();
        }
    }

    pub(crate) fn keep_hotbar(&mut self, number: u8) {
        let items = &self.inventory.own.slots[HOTBAR..HOTBAR + 9];
        let text = match self.hotbars.keep(number, items, &self.facts, &self.folder) {
            Ok(()) => self.hotbar_text("inventory.hotbarSaved", Act::LoadHotbar, number),
            Err(error) => error,
        };
        self.titles.bar = (plain(text), self.ticks);
    }

    pub(crate) fn load_hotbar(&mut self, number: u8) {
        let items = self.hotbars.get(number, &self.facts).into_iter().flatten();
        for (i, item) in items.enumerate() {
            self.put(HOTBAR + i, item);
        }
    }

    fn hotbar_text(&self, key: &str, act: Act, number: u8) -> String {
        let bind = |act| crate::keys::name(self.settings.keys.of(act));
        self.words.say(key).replace("%1$s", &bind(act)).replace("%2$s", &bind(Act::Slot(number)))
    }
}

const ARMOR: [&str; 4] = ["head", "chest", "legs", "feet"];

/// Places of the player's own window that a creative tab shows.
fn creative_slots(kind: &str) -> impl Iterator<Item = (usize, [f32; 2])> + use<> {
    let all = kind == "inventory";
    (5..46).filter(move |s| all || (HOTBAR..HOTBAR + 9).contains(s)).map(|slot| {
        let at = match slot {
            5..=8 => [54.0 + 54.0 * ((slot - 5) / 2) as f32, 6.0 + 27.0 * ((slot - 5) % 2) as f32],
            45 => [35.0, 20.0],
            HOTBAR.. => [9.0 + 18.0 * (slot - HOTBAR) as f32, 112.0],
            _ => [9.0 + 18.0 * (slot % 9) as f32, 54.0 + 18.0 * (slot / 9 - 1) as f32],
        };
        (slot, at)
    })
}

fn tab_area(tab: &crate::facts::Tab, [x, y]: [f32; 2]) -> [f32; 4] {
    let left = if tab.right { CREATIVE[0] - 27.0 * (7 - tab.column) as f32 + 1.0 } else { 27.0 * tab.column as f32 };
    [x + left, if tab.top { y - 28.0 } else { y + CREATIVE[1] - 4.0 }, 26.0, 32.0]
}

/// The two halves turn the pages of tabs.
fn pages_area([x, y]: [f32; 2]) -> [f32; 4] {
    [x + CREATIVE[0] / 2.0 - 30.0, y - 41.0, 60.0, 11.0]
}

/// The tabs of a page, and how many pages there are.
fn tabs_on(tabs: &[crate::facts::Tab], page: usize) -> (Vec<usize>, usize) {
    let shown = (0..tabs.len()).filter(|i| tabs[*i].right || tabs[*i].page == page);
    (shown.collect(), tabs.iter().map(|t| t.page + 1).max().unwrap_or(1))
}

impl Creative {
    pub fn fill(&mut self, facts: &Facts) {
        let tab = &facts.tabs[self.tab];
        self.found = tab.items.clone();
        if tab.kind == "search" {
            let wanted = self.search.text.to_lowercase();
            // shortcut: finds names of items as in the game's files, with spaces. Not the names of enchantments and tags.
            self.found.retain(|item| {
                facts.item(item.id).name.replace('_', " ").contains(&wanted) || facts.item(item.id).name.contains(&wanted)
            });
            self.scroll = 0.0;
        }
    }

    /// Rows that do not fit on the page.
    fn most_scroll(&self) -> f32 {
        self.found.len().div_ceil(9).saturating_sub(5) as f32
    }

    fn first_row(&self) -> usize {
        (self.scroll * self.most_scroll()).round() as usize
    }
}

/// The name of an item with the colour of its rarity.
pub fn name(words: &Words, facts: &Facts, item: &Item) -> Vec<Span> {
    let own = item.component("custom_name").map(|n| (n, true)).or(item.component("item_name").map(|n| (n, false)));
    let kind = facts.item(item.id);
    let book = item.component("written_book_content").and_then(|b| b.list().first()?.list().first()?.str());
    let mut spans = match own {
        Some((name, _)) => words.spans(name),
        None if book.is_some_and(|title| !title.is_empty()) => plain(book.unwrap_or_default()),
        None => {
            let key = kind.components["minecraft:item_name"]["translate"].as_str().unwrap_or(&kind.name);
            // A shield is named after its colour.
            let dyed = item.component("base_color").and_then(Nbt::int).and_then(|c| crate::art::DYES.get(c as usize));
            if let Some(text) = dyed.and_then(|c| words.translated(&format!("{key}.{c}"))) {
                return plain(text);
            }
            let potion = item.component("potion_contents").and_then(|p| p.list().first()?.int());
            let holds = kind.components["minecraft:potion_contents"].is_object();
            let potion = potion.map(|id| facts.name("potion", id).trim_start_matches("long_").trim_start_matches("strong_"));
            match potion.or(holds.then_some("empty")) {
                Some(potion) => plain(words.translated(&format!("{key}.effect.{potion}")).unwrap_or(&words.say(key))),
                None => plain(words.say(key)),
            }
        }
    };
    let rarity = ["common", "uncommon", "rare", "epic"];
    let usual = kind.components["minecraft:rarity"].as_str().and_then(|r| rarity.iter().position(|n| *n == r));
    let mut rare = item.component("rarity").and_then(Nbt::int).map(|r| r as usize).or(usual).unwrap_or(0);
    if item.component("enchantments").is_some_and(|e| !e.list().is_empty()) {
        rare = if rare < 2 { 2 } else { 3 };
    }
    let color = [0xffffff, 0xffff55, 0x55ffff, 0xff55ff][rare.min(3)];
    for span in &mut spans {
        span.style.color = span.style.color.or(Some(split(color)));
        span.style.italic |= own.is_some_and(|o| o.1);
    }
    spans
}

impl Screen {
    pub fn draw(&self, ui: &mut Ui, game: &Game) {
        match self {
            Self::None => {}
            Self::Chat(writing) => game.draw_writing(ui, writing),
            Self::Sign(sign) => {
                ui.fill([0.0, 0.0, ui.size[0], ui.size[1]], [6, 12, 20, 150]);
                game.draw_sign(ui, sign);
            }
            Self::Book(book) => {
                ui.fill([0.0, 0.0, ui.size[0], ui.size[1]], [6, 12, 20, 150]);
                game.draw_book(ui, book);
            }
            Self::Advancements(page) => game.draw_advancements(ui, page),
            Self::Form(form) => game.draw_form(ui, form),
            Self::Link(url, before) => {
                before.draw(ui, game);
                crate::chat::draw_link(ui, url);
            }
            Self::Bed => {
                let text = ui.words.say("multiplayer.stopSleeping");
                face(ui, &text, bed_button(ui.size), true);
            }
            Self::Items(drag) => game.draw_items(ui, drag),
            Self::Creative(creative) => game.draw_creative(ui, creative),
            Self::Dead(ticks) => {
                ui.fill([0.0, 0.0, ui.size[0], ui.size[1]], [80, 0, 0, 120]);
                menu(ui, "You died!", &["Respawn", "Disconnect"], *ticks > 20);
                if let Some(reason) = &game.death {
                    let spans = ui.words.spans(reason);
                    ui.centered(&spans, ui.size[0] / 2.0, ui.size[1] / 4.0 + 20.0, WHITE);
                }
            }
        }
    }
}

/// Title and buttons in the look of Frost: dark surfaces, one icy line, no pictures.
fn menu(ui: &mut Ui, title: &str, buttons: &[&str], ready: bool) {
    ui.centered(&plain(title), ui.size[0] / 2.0, ui.size[1] / 4.0, [232, 244, 255, 255]);
    for (i, text) in buttons.iter().enumerate() {
        face(ui, text, button(ui.size, i), ready);
    }
}

/// One button.
pub fn face(ui: &mut Ui, text: &str, area: [f32; 4], ready: bool) {
    plate(ui, &plain(text), area, ready);
}

pub fn plate(ui: &mut Ui, text: &[Span], area @ [x, y, width, height]: [f32; 4], ready: bool) {
    let over = ready && ui.is_over(area);
    ui.fill(area, if over { [28, 46, 66, 235] } else { [14, 22, 34, 225] });
    ui.fill([x, y + height - 1.0, width, 1.0], if over { [143, 214, 255, 255] } else { [52, 78, 104, 255] });
    // shortcut: a text that is too long is cut. Minecraft moves it to and fro.
    let cut = if ui.words.width(text) > width - 4.0 { ui.words.wrap(text, width - 4.0).into_iter().next() } else { None };
    ui.centered(
        cut.as_deref().unwrap_or(text),
        x + width / 2.0,
        y + 6.0,
        if ready { [232, 244, 255, 255] } else { [120, 130, 140, 255] },
    );
}

fn bed_button(size: [f32; 2]) -> [f32; 4] {
    [(size[0] / 2.0 - 100.0).floor(), size[1] - 40.0, 200.0, 20.0]
}

impl Game {
    fn draw_slot(&self, ui: &mut Ui, item: Option<&Item>, [x, y]: [f32; 2], over: bool) {
        if over {
            ui.fill([x, y, 16.0, 16.0], [255, 255, 255, 60]);
        }
        if let Some(item) = item {
            ui.item(item, x, y);
        }
    }

    fn draw_marks(&self, ui: &mut Ui, item: Option<&Item>, [x, y]: [f32; 2]) {
        if let Some(item) = item {
            ui.item_marks(item, x, y, self.waiting(item));
        }
    }

    fn draw_carried(&self, ui: &mut Ui, left: Option<i32>) {
        let Some(carried) = &self.inventory.carried else { return };
        let shown = Item { count: left.unwrap_or(carried.count), ..carried.clone() };
        let [x, y] = ui.mouse.map(|v| v - 8.0);
        ui.above();
        ui.item(&shown, x, y);
        ui.above();
        ui.item_marks(&shown, x, y, 0.0);
    }

    fn draw_items(&self, ui: &mut Ui, drag: &Drag) {
        ui.fill([0.0, 0.0, ui.size[0], ui.size[1]], [6, 12, 20, 150]);
        let layout = self.layout();
        let [x, y] = corner(ui.size, layout.size);
        let picture = format!("gui/container/{}", layout.picture);
        let [width, height] = layout.size;
        match layout.rows {
            Some(rows) => {
                let top = 17.0 + 18.0 * rows as f32;
                ui.image(&picture, [x, y], [0.0, 0.0, width, top]);
                ui.image(&picture, [x, y + top], [0.0, 126.0, width, 96.0]);
            }
            None => ui.image(&picture, [x, y], [0.0, 0.0, width, height]),
        }
        let dark = [64, 64, 64, 255];
        if let Some(window) = &self.inventory.open {
            let mount = window.mount.and_then(|(id, columns)| Some((self.crowd.all.get(&id)?, columns)));
            let title = match (&window.title, mount) {
                (Some(title), _) => ui.words.spans(title),
                (_, Some((mount, _))) => self.name_of(mount),
                _ => Vec::new(),
            };
            if let Some((mount, columns)) = mount {
                self.draw_bags(ui, mount, columns as f32, [x, y]);
            }
            let left = match layout.picture {
                "furnace" | "smoker" | "blast_furnace" | "brewing_stand" | "dispenser" => {
                    ((width - ui.words.width(&title)) / 2.0).floor()
                }
                "crafting_table" => 29.0,
                _ => 8.0,
            };
            if layout.picture == "villager" {
                let mut title = title;
                if let Some(offers) = self.offers.as_ref().filter(|o| o.regular && (1..=5).contains(&o.level)) {
                    title.extend(plain(format!(" - {}", ui.words.say(&format!("merchant.level.{}", offers.level)))));
                }
                ui.text(&title, x + 187.0 - (ui.words.width(&title) / 2.0).floor(), y + 6.0, dark, false);
            } else if layout.picture != "beacon" {
                let (left, top) = match layout.picture {
                    "anvil" => (60.0, 6.0),
                    "smithing" => (44.0, 15.0),
                    _ => (left, 6.0),
                };
                ui.text(&title, x + left, y + top, dark, false);
            }
            self.draw_extra(ui, &drag.extra, [x, y]);
            self.draw_progress(ui, layout.picture, &window.values, [x, y]);
        } else {
            ui.text(&plain("Crafting"), x + 97.0, y + 8.0, dark, false);
            draw_player(ui, self, [x + 26.0, y + 8.0, 49.0, 70.0]);
        }
        if let Some([lx, ly]) = layout.label {
            ui.text(&plain("Inventory"), x + lx, y + ly, dark, false);
        }
        let slots = self.slots().0;
        let over = self.slot_at(ui.size, ui.mouse);
        // Items that are being spread already lie in their new places.
        let carried = self.inventory.carried.as_ref().filter(|_| drag.button.is_some() && drag.slots.len() > 1);
        let mut left = carried.map(|c| c.count);
        let mut shown: Vec<Option<Item>> = slots.to_vec();
        if let (Some(carried), Some(left)) = (carried, &mut left) {
            let share = if drag.button == Some(1) { 1 } else { carried.count / drag.slots.len() as i32 };
            for &slot in &drag.slots {
                let Some(place) = shown.get_mut(slot) else { continue };
                let had = place.as_ref().map_or(0, |i| i.count);
                let count = (had + share).min(self.facts.max_stack(carried));
                *left -= count - had;
                *place = Some(Item { count, ..carried.clone() });
            }
        }
        if layout.picture == "inventory" {
            for (slot, name) in [(5, "helmet"), (6, "chestplate"), (7, "leggings"), (8, "boots"), (45, "shield")] {
                if slots.get(slot).is_some_and(Option::is_none) {
                    let [sx, sy] = layout.slots[slot];
                    ui.sprite(&format!("container/slot/{name}"), [x + sx, y + sy, 16.0, 16.0]);
                }
            }
        }
        let places: Vec<[f32; 2]> = layout.slots.iter().map(|s| [x + s[0], y + s[1]]).collect();
        for (i, (&place, item)) in places.iter().zip(&shown).enumerate() {
            self.draw_slot(ui, item.as_ref(), place, over == Some(i) || drag.button.is_some() && drag.slots.contains(&i));
        }
        ui.above();
        for (&place, item) in places.iter().zip(&shown) {
            self.draw_marks(ui, item.as_ref(), place);
        }
        self.draw_ghost(ui, &places);
        self.draw_recipes(ui, &drag.book, [x, y]);
        self.draw_carried(ui, left);
        if let Some(item) = over.and_then(|s| slots.get(s)?.as_ref()).filter(|_| self.inventory.carried.is_none()) {
            let lines = describe(ui, item, self);
            let chosen = drag.bundle.filter(|b| Some(b.0) == over).map(|b| b.1);
            self.draw_bundle(ui, item, &lines, chosen);
        }
    }

    /// What there is to say about an item, and what is in it if it is a bundle.
    fn draw_bundle(&self, ui: &mut Ui, item: &Item, lines: &[Vec<Span>], chosen: Option<usize>) {
        let items: Vec<Item> = item.component("bundle_contents").map_or(&[][..], Nbt::list).iter().filter_map(Item::of).collect();
        if items.is_empty() {
            return ui.tooltip(lines);
        }
        let rows = items.len().div_ceil(4) as f32;
        let [x, y] = ui.tooltip_above(lines, [80.0, rows * 20.0 + 12.0]);
        let place = |i: usize| [x + 20.0 * (i % 4) as f32, y + 4.0 + 20.0 * (i / 4) as f32];
        for (i, item) in items.iter().enumerate() {
            let [left, top] = place(i);
            ui.fill([left, top, 19.0, 19.0], if chosen == Some(i) { [70, 110, 140, 255] } else { [255, 255, 255, 24] });
            ui.item(item, left + 1.5, top + 1.5);
        }
        ui.above();
        for (i, item) in items.iter().enumerate() {
            let [left, top] = place(i);
            ui.item_marks(item, left + 1.5, top + 1.5, 0.0);
        }
        let full = self.facts.fullness(item).min(1.0);
        let bar = y + 6.0 + rows * 20.0;
        ui.fill([x, bar, 79.0, 4.0], [0, 0, 0, 160]);
        ui.fill([x, bar, 79.0 * full, 4.0], if full < 1.0 { [102, 102, 255, 255] } else { [255, 85, 85, 255] });
    }

    /// Its own name, or what it is.
    fn name_of(&self, who: &Entity) -> Vec<Span> {
        match who.value(2).filter(|n| **n != Nbt::End) {
            Some(name) => self.words.spans(name),
            None => plain(self.words.say(&format!("entity.minecraft.{}", who.kind))),
        }
    }

    /// Behind the items of a mount: its places and itself.
    fn draw_bags(&self, ui: &mut Ui, mount: &Entity, columns: f32, [x, y]: [f32; 2]) {
        if columns > 0.0 {
            ui.image("gui/sprites/container/horse/chest_slots", [x + 79.0, y + 17.0], [0.0, 0.0, columns * 18.0, 54.0]);
        }
        let kind = mount.kind.as_str();
        let armor = match kind {
            "horse" | "zombie_horse" => Some("horse_armor"),
            "llama" | "trader_llama" => Some("llama_armor"),
            "nautilus" | "zombie_nautilus" => Some("nautilus_armor_inventory"),
            _ => None,
        };
        let saddle = (!kind.contains("llama")).then_some("saddle");
        for (i, name) in [saddle, armor].into_iter().enumerate() {
            let Some(name) = name else { continue };
            let top = y + 17.0 + 18.0 * i as f32;
            ui.sprite("container/slot", [x + 7.0, top, 18.0, 18.0]);
            if self.slots().0.get(i).is_some_and(Option::is_none) {
                ui.sprite(&format!("container/slot/{name}"), [x + 8.0, top + 1.0, 16.0, 16.0]);
            }
        }
        draw_figure(ui, self, mount, [x + 26.0, y + 18.0, 52.0, 52.0], 17.0);
    }

    /// Flames, arrows and bubbles of things that work.
    fn draw_progress(&self, ui: &mut Ui, picture: &str, values: &[i16], [x, y]: [f32; 2]) {
        let value = |i: usize| f32::from(values.get(i).copied().unwrap_or(0));
        let share = |i: usize, of: usize| if value(of) > 0.0 { (value(i) / value(of)).clamp(0.0, 1.0) } else { 0.0 };
        let mut part = |name: &str, [left, top]: [f32; 2], [u, v, width, height]: [f32; 4]| {
            ui.image(&format!("gui/sprites/container/{name}"), [x + left, y + top], [u, v, width, height]);
        };
        match picture {
            "furnace" | "smoker" | "blast_furnace" => {
                if value(0) > 0.0 {
                    let burnt = (share(0, 1) * 13.0).ceil() + 1.0;
                    part(&format!("{picture}/lit_progress"), [56.0, 36.0 + 14.0 - burnt], [0.0, 14.0 - burnt, 14.0, burnt]);
                }
                part(&format!("{picture}/burn_progress"), [79.0, 34.0], [0.0, 0.0, (share(2, 3) * 24.0).ceil(), 16.0]);
            }
            "brewing_stand" => {
                part(
                    "brewing_stand/fuel_length",
                    [60.0, 44.0],
                    [0.0, 0.0, (value(1) * 18.0 / 20.0).ceil().clamp(0.0, 18.0), 4.0],
                );
                if value(0) > 0.0 {
                    let done = (28.0 * (1.0 - value(0) / 400.0)).floor();
                    part("brewing_stand/brew_progress", [97.0, 16.0], [0.0, 0.0, 9.0, done]);
                    let bubbles = [29.0, 24.0, 20.0, 16.0, 11.0, 6.0, 0.0][(value(0) / 2.0) as usize % 7];
                    part("brewing_stand/bubbles", [63.0, 14.0 + 29.0 - bubbles], [0.0, 29.0 - bubbles, 12.0, bubbles]);
                }
            }
            "enchanting_table" => {
                for i in 0..3 {
                    let cost = value(i);
                    let area = [x + 60.0, y + 14.0 + 19.0 * i as f32, 108.0, 19.0];
                    if cost <= 0.0 {
                        ui.sprite("container/enchanting_table/enchantment_slot_disabled", area);
                        continue;
                    }
                    let can = self.player.creative() || self.player.experience.1 as f32 >= cost;
                    let state = if !can {
                        "_disabled"
                    } else if ui.is_over(area) {
                        "_highlighted"
                    } else {
                        ""
                    };
                    ui.sprite(&format!("container/enchanting_table/enchantment_slot{state}"), area);
                    let name = usize::try_from(values.get(4 + i).copied().unwrap_or(-1)).ok();
                    let name = name.and_then(|n| self.registry("enchantment").get(n)).and_then(|(_, e)| e.get("description"));
                    let spans = name.map_or_else(Vec::new, |n| ui.words.spans(n));
                    ui.text(&spans, area[0] + 20.0, area[1] + 2.0, [104, 94, 74, 255], false);
                    let text = plain(format!("{cost}"));
                    let color = if can { [128, 255, 32, 255] } else { [64, 127, 16, 255] };
                    ui.text(&text, area[0] + 106.0 - ui.words.width(&text), area[1] + 9.0, color, true);
                }
            }
            _ => {}
        }
    }

    fn draw_creative(&self, ui: &mut Ui, creative: &Creative) {
        ui.fill([0.0, 0.0, ui.size[0], ui.size[1]], [6, 12, 20, 150]);
        let [x, y] = corner(ui.size, CREATIVE);
        let tabs = &self.facts.tabs;
        let kind = tabs[creative.tab].kind.as_str();
        let draw_tab = |ui: &mut Ui, i: usize| {
            let tab = &tabs[i];
            let [left, top, width, height] = tab_area(tab, [x, y]);
            let state = if i == creative.tab { "selected" } else { "unselected" };
            let side = if tab.top { "top" } else { "bottom" };
            ui.sprite(&format!("container/creative_inventory/tab_{side}_{state}_{}", tab.column + 1), [left, top, width, height]);
            ui.item(&Item { id: tab.icon, count: 1, ..Item::default() }, left + 5.0, top + if tab.top { 9.0 } else { 7.0 });
        };
        let (tabs_here, pages) = tabs_on(tabs, creative.page);
        tabs_here.iter().copied().filter(|i| *i != creative.tab).for_each(|i| draw_tab(ui, i));
        ui.above();
        let picture = match kind {
            "inventory" => "tab_inventory",
            "search" => "tab_item_search",
            _ => "tab_items",
        };
        ui.image(&format!("gui/container/creative_inventory/{picture}"), [x, y], [0.0, 0.0, CREATIVE[0], CREATIVE[1]]);
        if tabs_here.contains(&creative.tab) {
            draw_tab(ui, creative.tab);
        }
        if pages > 1 {
            let [left, top, width, _] = pages_area([x, y]);
            let text = plain(format!("<  {} / {pages}  >", creative.page + 1));
            ui.text(&text, left + (width - ui.words.width(&text)) / 2.0, top + 1.0, WHITE, true);
        }
        if kind == "inventory" {
            draw_player(ui, self, [x + 73.0, y + 6.0, 32.0, 43.0]);
        } else {
            let title = ui.words.say(&tabs[creative.tab].title);
            ui.text(&plain(title), x + 8.0, y + 6.0, [64, 64, 64, 255], false);
            let state = if creative.most_scroll() > 0.0 { "scroller" } else { "scroller_disabled" };
            ui.sprite(
                &format!("container/creative_inventory/{state}"),
                [x + 175.0, y + 18.0 + (creative.scroll * 97.0).floor(), 12.0, 15.0],
            );
        }
        if kind == "search" {
            creative.search.draw(ui, x + 82.0, y + 6.0, 80.0, WHITE);
        }
        let mut shown: Vec<(Option<&Item>, [f32; 2])> =
            creative_slots(kind).map(|(slot, at)| (self.inventory.own.slots[slot].as_ref(), [x + at[0], y + at[1]])).collect();
        if kind != "inventory" {
            let first = creative.first_row() * 9;
            for (i, item) in creative.found.iter().skip(first).take(45).enumerate() {
                shown.push((
                    Some(item).filter(|i| i.count > 0),
                    [x + 9.0 + 18.0 * (i % 9) as f32, y + 18.0 + 18.0 * (i / 9) as f32],
                ));
            }
        }
        if kind == "hotbar" {
            for (i, row) in creative.found.chunks(9).enumerate().skip(creative.first_row()).take(5) {
                if row.iter().all(|item| item.count == 0) {
                    let text = self.hotbar_text("inventory.hotbarInfo", Act::SaveHotbar, i as u8);
                    let top = y + 23.0 + 18.0 * (i - creative.first_row()) as f32;
                    ui.text(&plain(text), x + 12.0, top, [64, 64, 64, 255], false);
                }
            }
        }
        let mut pointed = None;
        for &(item, at) in &shown {
            let over = ui.is_over([at[0] - 1.0, at[1] - 1.0, 18.0, 18.0]);
            self.draw_slot(ui, item, at, over);
            if over {
                pointed = item;
            }
        }
        ui.above();
        for &(item, at) in &shown {
            self.draw_marks(ui, item, at);
        }
        self.draw_carried(ui, None);
        if let Some(item) = pointed.filter(|_| self.inventory.carried.is_none()) {
            let lines = describe(ui, item, self);
            ui.tooltip(&lines);
        } else if let Some(tab) = tabs_here.iter().map(|i| &tabs[*i]).find(|t| ui.is_over(tab_area(t, [x, y]))) {
            let title = plain(ui.words.say(&tab.title));
            ui.tooltip(&[title]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_deleting_keep_whole_letters() {
        let mut line = Line::default();
        line.insert("aäß\n§b", 256);
        assert_eq!(line.text, "aäßb");
        line.key(KeyCode::ArrowLeft);
        line.key(KeyCode::Backspace);
        assert_eq!((line.text.as_str(), line.cursor), ("aäb", 3));
        line.key(KeyCode::Home);
        line.key(KeyCode::Delete);
        line.insert("xyz", 4);
        assert_eq!(line.text, "xyäb", "no more than four letters");
    }
}
