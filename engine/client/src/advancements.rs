//! What the player can achieve: a page with a tree for each group, and a note when something is reached.

use std::collections::{BTreeMap, HashMap};

use frost_net::advancement::{Advancement, Advancements, Display};
use frost_net::{Item, Nbt};

use crate::game::Game;
use crate::keys::Act;
use crate::screen::{Press, inside};
use crate::text::{colored, joined, plain, split};
use crate::ui::{Ui, WHITE};

/// Ticks that a note stays.
const NOTE: u64 = 100;
/// Between two places of a tree.
const STEP: [f32; 2] = [28.0, 27.0];
/// A frame that no advancement has, for notes of new recipes.
const RECIPES: i32 = 3;
const TAB: f32 = 24.0;
const ICE: [u8; 4] = [143, 214, 255, 255];
const GREY: [u8; 4] = [70, 86, 100, 255];

#[derive(Debug, Default)]
pub struct Trees {
    all: BTreeMap<String, Advancement>,
    met: HashMap<String, HashMap<String, bool>>,
    /// What was reached just now, and when.
    notes: Vec<(Display, u64)>,
}

/// The open page.
#[derive(Debug, Default)]
pub struct Page {
    /// Id of the tree's root. The first one until the player chooses.
    pub tab: String,
    shift: [f32; 2],
    /// Where the mouse holds the tree.
    held: Option<[f32; 2]>,
}

impl Trees {
    /// Returns whether something hard was reached.
    pub fn change(&mut self, change: Advancements, tick: u64) -> bool {
        if change.reset {
            *self = Self::default();
        }
        for id in change.removed {
            self.all.remove(&id);
            self.met.remove(&id);
        }
        self.all.extend(change.added);
        self.notes.retain(|n| tick - n.1 < NOTE);
        let mut hard = false;
        for (id, met) in change.progress {
            let before = self.done(&id);
            self.met.insert(id.clone(), met);
            let shown = self.all.get(&id).and_then(|a| a.display.as_ref()).filter(|d| d.toast);
            if let Some(shown) = shown.filter(|_| change.tell && !change.reset && !before && self.done(&id)) {
                hard |= shown.frame == 1;
                self.notes.push((shown.clone(), tick));
            }
        }
        hard
    }

    /// One note for all that come together.
    pub fn new_recipes(&mut self, icon: Item, tick: u64) {
        self.notes.retain(|n| tick - n.1 < NOTE && n.0.frame != RECIPES);
        let title = Nbt::String("recipe.toast.description".into());
        let title = Nbt::Compound(vec![("translate".into(), title)]);
        let shown = Display { title, description: Nbt::End, icon, frame: RECIPES, toast: true, hidden: false, place: [0.0; 2] };
        self.notes.push((shown, tick));
    }

    /// How many groups of conditions are met, and how many there are.
    fn progress(&self, id: &str) -> [usize; 2] {
        let Some(needs) = self.all.get(id).map(|a| &a.needs) else { return [0, 0] };
        let met = self.met.get(id);
        let is_met = |name: &String| met.is_some_and(|m| m.get(name) == Some(&true));
        [needs.iter().filter(|group| group.iter().any(is_met)).count(), needs.len()]
    }

    fn done(&self, id: &str) -> bool {
        let [met, all] = self.progress(id);
        met == all && all > 0
    }

    fn roots(&self) -> Vec<(&str, &Display)> {
        self.all.iter().filter(|a| a.1.parent.is_none()).filter_map(|(id, a)| Some((id.as_str(), a.display.as_ref()?))).collect()
    }

    /// Those that hang on `root` and are shown.
    fn tree(&self, root: &str) -> Vec<(&str, &Advancement, &Display)> {
        let hangs = |id: &str| {
            let mut id = id;
            // A server could send a circle.
            for _ in 0..self.all.len() {
                match self.all.get(id).and_then(|a| a.parent.as_deref()) {
                    Some(parent) => id = parent,
                    None => return id == root,
                }
            }
            false
        };
        let shown = self.all.iter().filter_map(|(id, a)| Some((id.as_str(), a, a.display.as_ref()?)));
        shown.filter(|(id, _, d)| (!d.hidden || self.done(id)) && hangs(id)).collect()
    }

    /// The chosen root, or the first.
    fn tab<'a>(&'a self, page: &'a Page) -> &'a str {
        if self.all.contains_key(&page.tab) { &page.tab } else { self.roots().first().map_or("", |r| r.0) }
    }

    /// Smallest and largest place.
    fn extent(&self, root: &str) -> [[f32; 2]; 2] {
        let places = self.tree(root).into_iter().map(|a| a.2.place);
        let ends = places.fold([[f32::MAX; 2], [f32::MIN; 2]], |[low, high], p| {
            [[low[0].min(p[0]), low[1].min(p[1])], [high[0].max(p[0]), high[1].max(p[1])]]
        });
        if ends[0][0] > ends[1][0] { [[0.0; 2]; 2] } else { ends }
    }
}

fn tab_area(size: [f32; 2], number: usize) -> [f32; 4] {
    let in_row = ((size[0] / TAB) as usize).max(1);
    [(number % in_row) as f32 * TAB, (number / in_row) as f32 * TAB, TAB, TAB]
}

fn title_color(display: &Display) -> [u8; 3] {
    split(if display.frame == 1 { 0xff55ff } else { 0x55ff55 })
}

impl Game {
    pub(crate) fn press_advancements(&mut self, press: &Press, page: &mut Page, size: [f32; 2], mouse: [f32; 2]) -> bool {
        match press {
            Press::Key(key) if self.settings.keys.is(*key, Act::Advancements) => return false,
            Press::Down(0) => {
                let roots = self.trees.roots();
                match (0..roots.len()).find(|i| inside(mouse, tab_area(size, *i))) {
                    Some(i) => {
                        *page = Page { tab: roots[i].0.to_owned(), ..Page::default() };
                        self.chime("ui.button.click", 0.25);
                    }
                    None => page.held = Some(mouse),
                }
            }
            Press::Up(_) => page.held = None,
            Press::Moved => {
                if let Some(from) = page.held.replace(mouse) {
                    page.shift = [page.shift[0] + mouse[0] - from[0], page.shift[1] + mouse[1] - from[1]];
                } else {
                    page.held = None;
                }
            }
            Press::Wheel(up) => page.shift[1] += up * 20.0,
            _ => {}
        }
        // The middle of the screen stays on the tree.
        let [low, high] = self.trees.extent(self.trees.tab(page));
        for i in 0..2 {
            let most = (high[i] - low[i]) * STEP[i] / 2.0;
            page.shift[i] = page.shift[i].clamp(-most, most);
        }
        true
    }

    pub(crate) fn draw_advancements(&self, ui: &mut Ui, page: &Page) {
        let trees = &self.trees;
        ui.fill([0.0, 0.0, ui.size[0], ui.size[1]], [10, 16, 26, 255]);
        let tab = trees.tab(page);
        let shown = trees.tree(tab);
        let [low, high] = trees.extent(tab);
        let place = |ui: &Ui, d: &Display| -> [f32; 2] {
            std::array::from_fn(|i| {
                let from_middle = (d.place[i] - (low[i] + high[i]) / 2.0) * STEP[i];
                (ui.size[i] / 2.0 + from_middle + page.shift[i] - 13.0 + if i == 1 { TAB / 2.0 } else { 0.0 }).floor()
            })
        };
        for (id, advancement, display) in &shown {
            let parent = shown.iter().find(|a| Some(a.0) == advancement.parent.as_deref());
            let Some(parent) = parent else { continue };
            let color = if trees.done(id) { ICE } else { GREY };
            let ([x, y], [to_x, to_y]) = (place(ui, parent.2).map(|v| v + 13.0), place(ui, display).map(|v| v + 13.0));
            let turn = to_x - 14.0;
            ui.fill([x, y, turn - x, 1.0], color);
            ui.fill([turn, y.min(to_y), 1.0, (to_y - y).abs() + 1.0], color);
            ui.fill([turn, to_y, to_x - turn, 1.0], color);
        }
        let mut hint = None;
        for (id, _, display) in &shown {
            let [x, y] = place(ui, display);
            let kind = ["task", "challenge", "goal"][display.frame.clamp(0, 2) as usize];
            let state = if trees.done(id) { "obtained" } else { "unobtained" };
            ui.sprite(&format!("advancements/{kind}_frame_{state}"), [x, y, 26.0, 26.0]);
            ui.item(&display.icon, x + 5.0, y + 5.0);
            if ui.is_over([x, y, 26.0, 26.0]) {
                hint = Some((*id, *display));
            }
        }
        ui.above();
        let roots = trees.roots();
        let bottom = tab_area(ui.size, roots.len().saturating_sub(1))[1] + TAB;
        ui.fill([0.0, 0.0, ui.size[0], bottom], [14, 22, 34, 255]);
        ui.fill([0.0, bottom - 1.0, ui.size[0], 1.0], [52, 78, 104, 255]);
        for (i, (id, display)) in roots.iter().enumerate() {
            let area @ [x, y, ..] = tab_area(ui.size, i);
            if *id == tab {
                ui.fill([x, y + TAB - 1.0, TAB, 1.0], ICE);
            }
            if ui.is_over(area) {
                ui.fill(area, [28, 46, 66, 235]);
            }
            ui.item(&display.icon, x + 4.0, y + 3.0);
        }
        let middle = ui.size[0] / 2.0;
        let Some(root) = trees.all.get(tab).and_then(|a| a.display.as_ref()) else {
            let text = ui.words.say("advancements.empty");
            return ui.centered(&plain(text), middle, ui.size[1] / 2.0, WHITE);
        };
        let done = shown.iter().filter(|a| trees.done(a.0)).count();
        let title = joined(&ui.words.spans(&root.title));
        let title = plain(format!("{title}  {done} / {}", shown.len()));
        ui.text(&title, ui.size[0] - ui.words.width(&title) - 8.0, bottom + 6.0, WHITE, true);
        if let Some(i) = (0..roots.len()).find(|i| ui.is_over(tab_area(ui.size, *i))) {
            let title = ui.words.spans(&roots[i].1.title);
            ui.tooltip(&[title]);
        } else if let Some((id, display)) = hint.filter(|_| ui.mouse[1] >= bottom) {
            let mut lines = vec![colored(joined(&ui.words.spans(&display.title)), title_color(display))];
            lines.extend(ui.words.wrap(&ui.words.spans(&display.description), 180.0));
            let [met, all] = trees.progress(id);
            if all > 1 {
                lines.push(colored(format!("{met} / {all}"), [143, 214, 255]));
            }
            ui.tooltip(&lines);
        }
    }

    /// At the upper right.
    pub(crate) fn draw_notes(&self, ui: &mut Ui) {
        for (i, (display, since)) in self.trees.notes.iter().filter(|n| self.ticks - n.1 < NOTE).take(4).enumerate() {
            let age = (self.ticks - since).min(NOTE - (self.ticks - since)).min(4) as f32 / 4.0;
            let [x, y] = [ui.size[0] - (160.0 * age).floor(), 32.0 * i as f32];
            ui.sprite("toast/advancement", [x, y, 160.0, 32.0]);
            let heading = match display.frame {
                RECIPES => "recipe.toast.title",
                1 => "advancements.toast.challenge",
                2 => "advancements.toast.goal",
                _ => "advancements.toast.task",
            };
            let heading = ui.words.say(heading);
            let color = if display.frame == 1 { 0xff88ff } else { 0xffff00 };
            ui.text(&colored(heading, split(color)), x + 30.0, y + 7.0, WHITE, false);
            let title = ui.words.wrap(&ui.words.spans(&display.title), 125.0);
            ui.text(title.first().map_or(&[], |t| &t[..]), x + 30.0, y + 18.0, WHITE, false);
            ui.item(&display.icon, x + 8.0, y + 8.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(parent: Option<&str>, needs: &[&[&str]]) -> Advancement {
        let place = [0.0; 2];
        let (title, description) = (Nbt::End, Nbt::End);
        let display = Display { title, description, icon: Item::default(), frame: 1, toast: true, hidden: false, place };
        let needs = needs.iter().map(|g| g.iter().map(|n| (*n).to_owned()).collect()).collect();
        Advancement { parent: parent.map(str::to_owned), display: Some(display), needs }
    }

    #[test]
    fn a_note_comes_once_and_only_when_all_is_met() {
        let nothing = Advancements { reset: false, added: vec![], removed: vec![], progress: vec![], tell: true };
        let added =
            [("a", one(None, &[&["x"]])), ("b", one(Some("a"), &[&["x", "y"], &["z"]])), ("c", one(Some("d"), &[&["x"]]))];
        let mut added: Vec<_> = added.into_iter().map(|(id, a)| (id.to_owned(), a)).collect();
        added.push(("d".into(), one(Some("c"), &[])));
        let mut trees = Trees::default();
        trees.change(Advancements { reset: true, added, ..nothing.clone() }, 0);
        assert_eq!(trees.tree("a").iter().map(|a| a.0).collect::<Vec<_>>(), ["a", "b"], "a circle belongs to no tree");
        let mut meet = |names: &[&str]| {
            let met = names.iter().map(|n| ((*n).to_owned(), true)).collect();
            trees.change(Advancements { progress: vec![("b".into(), met)], ..nothing.clone() }, 5);
            (trees.progress("b"), trees.notes.len())
        };
        assert_eq!(meet(&["y"]), ([1, 2], 0));
        assert_eq!(meet(&["y", "z"]), ([2, 2], 1));
        assert_eq!(meet(&["x", "y", "z"]), ([2, 2], 1));
    }
}
