//! The book of recipes beside a crafting table, a furnace or the player's own window.

use std::collections::BTreeMap;

use frost_net::recipe::{Items, Known, Recipe, Shown};
use frost_net::{Item, send};
use winit::keyboard::KeyCode;

use crate::game::Game;
use crate::screen::{Line, Press, inside, name};
use crate::text::{colored, joined, plain};
use crate::ui::{Ui, WHITE};

const CELL: f32 = 20.0;
/// Of the panel, as high as the windows that have it.
const HEIGHT: f32 = 166.0;
/// Above the recipes: the search and the filter.
const HEAD: f32 = 32.0;
const ROWS: usize = 6;
/// For each number in the `recipe_book_category` registry.
const ICONS: [&str; 10] =
    ["bricks", "redstone", "iron_axe", "lava_bucket", "porkchop", "stone", "emerald", "redstone_ore", "iron_shovel", "porkchop"];

#[derive(Debug, Default)]
pub struct Recipes {
    known: BTreeMap<i32, Known>,
    /// Counts changes of `known`.
    version: u32,
    /// For each kind of station: whether the book is open, and shows only what can be made.
    pub shown: [[bool; 2]; 4],
    /// What the server could not put into a container.
    pub ghost: Option<(i32, Recipe)>,
}

impl Recipes {
    pub fn add(&mut self, added: Vec<Known>, replace: bool) {
        if replace {
            self.known.clear();
        }
        self.known.extend(added.into_iter().map(|k| (k.id, k)));
        self.version += 1;
    }

    pub fn forget(&mut self, ids: &[i32]) {
        self.known.retain(|id, _| !ids.contains(id));
        self.version += 1;
    }
}

/// Ids, and whether there is enough for them. The possible ones come first.
type Group = Vec<(i32, bool)>;
/// Version, search, whether only what is possible, category, and what the player has.
type Basis = (u32, String, bool, Option<usize>, BTreeMap<u16, i32>);

/// The open book.
#[derive(Debug, Default)]
pub struct Book {
    search: Line,
    typing: bool,
    /// First row that is seen.
    first: usize,
    /// One of the categories of the station.
    tab: Option<usize>,
    listed: Vec<Group>,
    /// The group whose recipes lie side by side, and where.
    spread: Option<(Group, [f32; 2])>,
    /// What `listed` was made of.
    made_of: Option<Basis>,
}

/// Where recipes are used.
struct Station {
    /// As the server numbers them.
    kind: usize,
    button: [f32; 2],
    categories: std::ops::RangeInclusive<usize>,
    /// Columns and rows for what is needed, and the first of these places.
    grid: usize,
    first: usize,
}

/// Whether what the player has is enough when each need takes one of `options`.
fn enough(options: &[Vec<u16>], have: &BTreeMap<u16, i32>) -> bool {
    fn settle(
        need: usize,
        options: &[Vec<u16>],
        have: &BTreeMap<u16, i32>,
        given: &mut [Option<u16>],
        tried: &mut Vec<u16>,
    ) -> bool {
        for &item in &options[need] {
            if tried.contains(&item) {
                continue;
            }
            tried.push(item);
            let users: Vec<usize> = (0..given.len()).filter(|i| given[*i] == Some(item)).collect();
            let free = users.len() < have.get(&item).copied().unwrap_or(0) as usize;
            // Somebody else may be content with another item.
            if free || users.iter().any(|&user| settle(user, options, have, given, tried)) {
                given[need] = Some(item);
                return true;
            }
        }
        false
    }
    let mut given = vec![None; options.len()];
    (0..options.len()).all(|need| settle(need, options, have, &mut given, &mut Vec::new()))
}

/// The place of the `i`th thing of a recipe among those of a grid. Small ones lie in the middle.
fn grid_place(i: usize, size: Option<[usize; 2]>, grid: usize) -> usize {
    let Some([columns, rows]) = size else { return i };
    let gap = |n: usize| grid.saturating_sub(n) / 2;
    (i / columns + gap(rows)) * grid + i % columns + gap(columns)
}

fn fits(recipe: &Recipe, grid: usize) -> bool {
    recipe.size.map_or(recipe.needs.len() <= grid * grid, |s| s.iter().all(|n| *n <= grid))
}

/// Columns and place of the panel, left of the window at `x` and `y`.
fn panel([x, y]: [f32; 2]) -> (usize, [f32; 4]) {
    let columns = (((x - 12.0) / CELL) as usize).clamp(1, 6);
    let width = columns as f32 * CELL + 4.0;
    (columns, [x - 4.0 - width, y, width, HEIGHT])
}

fn search_area([x, y, width, _]: [f32; 4]) -> [f32; 4] {
    [x + 2.0, y + 2.0, width - 4.0, 13.0]
}

/// The first is for all. None if there is only one category.
fn tabs(categories: &std::ops::RangeInclusive<usize>, [x, y, ..]: [f32; 4]) -> Vec<(Option<usize>, [f32; 4])> {
    let all: Vec<_> = std::iter::once(None).chain(categories.clone().map(Some)).collect();
    let all = if all.len() > 2 { all } else { Vec::new() };
    all.into_iter().enumerate().map(|(i, tab)| (tab, [x + CELL * i as f32, y - CELL, CELL, CELL])).collect()
}

/// Where the recipes of a group lie side by side, at most five in a row.
fn spread_areas(count: usize, [x, y]: [f32; 2]) -> impl Iterator<Item = [f32; 4]> {
    (0..count).map(move |i| [x + CELL * (i % 5) as f32, y + CELL * (i / 5) as f32, CELL, CELL])
}

fn filter_area([x, y, width, _]: [f32; 4]) -> [f32; 4] {
    [x + 2.0, y + 17.0, width - 4.0, 13.0]
}

impl Game {
    fn station(&self) -> Option<Station> {
        let (kind, button, categories, grid, first) = match self.kind_of_window() {
            "" => (0, [104.0, 61.0], 0..=3, 2, 1),
            "crafting" => (0, [5.0, 34.0], 0..=3, 3, 1),
            "furnace" => (1, [20.0, 34.0], 4..=6, 1, 0),
            "blast_furnace" => (2, [20.0, 34.0], 7..=8, 1, 0),
            "smoker" => (3, [20.0, 34.0], 9..=9, 1, 0),
            _ => return None,
        };
        Some(Station { kind, button, categories, grid, first })
    }

    fn matches(&self, items: &Items, id: u16) -> bool {
        match items {
            Items::These(ids) => ids.contains(&id),
            Items::Tag(tag) => self.tagged("item", tag, id.into()),
        }
    }

    /// Of several things that fit, one after the other.
    fn pictured(&self, shown: &Shown) -> Option<Item> {
        let turn = (self.ticks / 20) as usize;
        match shown {
            Shown::Nothing => None,
            Shown::Item(item) => Some((**item).clone()),
            Shown::Any(all) => all.get(turn % all.len().max(1)).and_then(|s| self.pictured(s)),
            Shown::Tag(tag) => {
                let members = self.tags.get("item")?.get(crate::facts::local(tag))?;
                let mut members: Vec<i32> = members.iter().copied().collect();
                members.sort_unstable();
                let id = u16::try_from(*members.get(turn % members.len().max(1))?).ok()?;
                Some(Item { id, count: 1, ..Item::default() })
            }
        }
    }

    /// Items of each kind that can be used, those that already lie in the container as well.
    fn have(&self, station: &Station) -> BTreeMap<u16, i32> {
        let used = self.slots().0.iter().skip(station.first).take(station.grid * station.grid);
        let mut have = BTreeMap::new();
        // What has a name, wear or enchantments is not used up without asking.
        for item in self.inventory.own.slots[9..45].iter().chain(used).flatten().filter(|i| i.components.is_empty()) {
            *have.entry(item.id).or_default() += item.count;
        }
        have
    }

    /// Lists again what the book shows if something changed.
    pub(crate) fn tick_recipes(&self, book: &mut Book) {
        let Some(station) = self.station() else { return };
        let [true, only] = self.recipes.shown[station.kind] else { return };
        let made_of = (self.recipes.version, book.search.text.trim().to_lowercase(), only, book.tab, self.have(&station));
        if book.made_of.as_ref() == Some(&made_of) {
            return;
        }
        let (_, text, _, tab, have) = &made_of;
        let is_found = |known: &Known| {
            text.is_empty()
                || known
                    .recipe
                    .result
                    .item()
                    .is_some_and(|item| joined(&name(&self.words, &self.facts, item)).to_lowercase().contains(text.as_str()))
        };
        let is_possible = |known: &Known| {
            let Some(needs) = &known.needs else { return false };
            let mut options = Vec::with_capacity(needs.len());
            for need in needs {
                let fitting: Vec<u16> = have.keys().copied().filter(|id| self.matches(need, *id)).collect();
                if fitting.is_empty() {
                    return false;
                }
                options.push(fitting);
            }
            enough(&options, have)
        };
        let here = |k: &&Known| {
            tab.is_none_or(|t| t == k.category)
                && station.categories.contains(&k.category)
                && fits(&k.recipe, station.grid)
                && is_found(k)
        };
        // Without a group a recipe is alone. The smallest id says where a group stands.
        let mut groups: BTreeMap<_, Group> = BTreeMap::new();
        for known in self.recipes.known.values().filter(here) {
            let possible = is_possible(known);
            if possible || !only {
                groups.entry((known.category, known.group.ok_or(known.id))).or_default().push((known.id, possible));
            }
        }
        let mut listed: Vec<_> = groups.into_iter().map(|((category, _), group)| (category, group)).collect();
        listed.iter_mut().for_each(|(_, group)| group.sort_by_key(|(id, possible)| (!possible, *id)));
        listed.sort_by_key(|(category, group)| (!group[0].1, *category, group.iter().map(|g| g.0).min()));
        book.listed = listed.into_iter().map(|(_, group)| group).collect();
        book.spread = None;
        book.made_of = Some(made_of);
    }

    /// `true` if the press was for the book. `at` is the corner of the window.
    pub(crate) fn press_recipes(&mut self, press: &Press, all: bool, mouse: [f32; 2], at: [f32; 2], book: &mut Book) -> bool {
        let Some(station) = self.station() else { return false };
        let [open, only] = self.recipes.shown[station.kind];
        let down = matches!(press, Press::Down(0));
        let show = |game: &mut Self, how| {
            game.recipes.shown[station.kind] = how;
            game.send(&send::recipe_book(station.kind, how));
            game.chime("ui.button.click", 0.25);
        };
        if down && inside(mouse, [at[0] + station.button[0], at[1] + station.button[1], 20.0, 18.0]) {
            show(self, [!open, only]);
            return true;
        }
        if !open {
            return false;
        }
        let (columns, area) = panel(at);
        if let Some((group, corner)) = &book.spread
            && let Press::Down(_) | Press::Wheel(_) = press
        {
            let chosen = group.iter().zip(spread_areas(group.len(), *corner)).find(|(_, area)| inside(mouse, *area));
            if let Some(((id, _), _)) = chosen.filter(|_| down) {
                self.make(*id, all);
            }
            book.spread = None;
            return true;
        }
        match press {
            Press::Moved => {
                if let Some(group) = self.recipes_at(book, at, mouse) {
                    let seen: Vec<i32> = group.iter().map(|g| g.0).collect();
                    for id in seen {
                        if let Some(known) = self.recipes.known.get_mut(&id).filter(|k| k.new) {
                            known.new = false;
                            self.send(&send::recipe_seen(id));
                        }
                    }
                }
                return false;
            }
            Press::Text(text) if book.typing => {
                book.search.insert(text, 50);
                book.first = 0;
            }
            Press::Key(KeyCode::Enter) if book.typing => book.typing = false,
            Press::Key(key) if book.typing => {
                book.search.key(*key);
            }
            Press::Wheel(up) if inside(mouse, area) => {
                let most = book.listed.len().div_ceil(columns).saturating_sub(ROWS);
                book.first = book.first.saturating_add_signed(if *up > 0.0 { -1 } else { 1 }).min(most);
            }
            Press::Down(_) => {
                book.typing = down && inside(mouse, search_area(area));
                if down && inside(mouse, filter_area(area)) {
                    book.first = 0;
                    show(self, [true, !only]);
                } else if let Some((tab, _)) = tabs(&station.categories, area).into_iter().find(|t| down && inside(mouse, t.1)) {
                    (book.tab, book.first) = (tab, 0);
                    self.chime("ui.button.click", 0.25);
                    return true;
                } else if let Some(group) = self.recipes_at(book, at, mouse) {
                    if down {
                        self.make(self.current(group).0, all);
                    } else if group.len() > 1 {
                        let corner = [area[0] + 2.0 + ((mouse[0] - area[0] - 2.0) / CELL).floor() * CELL, mouse[1].floor()];
                        book.spread = Some((group.clone(), corner));
                    }
                }
                return inside(mouse, area);
            }
            _ => return false,
        }
        true
    }

    /// Lets the server fill the container.
    fn make(&mut self, id: i32, all: bool) {
        let window = self.slots().1;
        self.recipes.ghost = None;
        self.send(&send::place_recipe(window, id, all));
        self.chime("ui.button.click", 0.25);
    }

    /// The recipe that a group shows now: one after the other of those that are possible, or of all.
    fn current(&self, group: &[(i32, bool)]) -> (i32, bool) {
        let possible = group.iter().filter(|g| g.1).count();
        group[(self.ticks / 30) as usize % if possible > 0 { possible } else { group.len() }]
    }

    fn result(&self, id: i32) -> Option<Item> {
        self.pictured(&self.recipes.known.get(&id)?.recipe.result)
    }

    fn recipes_at<'a>(&self, book: &'a Book, at: [f32; 2], mouse: [f32; 2]) -> Option<&'a Group> {
        let (columns, [x, y, ..]) = panel(at);
        let [column, row] = [(mouse[0] - x - 2.0) / CELL, (mouse[1] - y - HEAD) / CELL];
        let is_cell = (0.0..columns as f32).contains(&column) && (0.0..ROWS as f32).contains(&row);
        let number = (row.max(0.0) as usize + book.first) * columns + column.max(0.0) as usize;
        book.listed.get(number).filter(|_| is_cell)
    }

    /// The button and, if it is open, the book.
    pub(crate) fn draw_recipes(&self, ui: &mut Ui, book: &Book, at: [f32; 2]) {
        let Some(station) = self.station() else { return };
        let button = [at[0] + station.button[0], at[1] + station.button[1], 20.0, 18.0];
        let state = if ui.is_over(button) { "_highlighted" } else { "" };
        ui.sprite(&format!("recipe_book/button{state}"), button);
        let [true, only] = self.recipes.shown[station.kind] else { return };
        let (columns, area @ [x, y, width, _]) = panel(at);
        ui.fill(area, [10, 16, 26, 240]);
        for (tab, place @ [left, top, ..]) in tabs(&station.categories, area) {
            let lit = tab == book.tab || ui.is_over(place);
            ui.fill([left, top, CELL - 1.0, CELL], if lit { [28, 46, 66, 250] } else { [14, 22, 34, 240] });
            if tab == book.tab {
                ui.fill([left, top, CELL - 1.0, 1.0], [143, 214, 255, 255]);
            }
            if let Some(id) = ui.facts.id("item", tab.map_or("compass", |t| ICONS[t])) {
                ui.item(&Item { id: id as u16, count: 1, ..Item::default() }, left + 1.5, top + 2.0);
            }
        }
        let line = |ui: &mut Ui, area: [f32; 4], lit: bool| {
            ui.fill(area, [14, 22, 34, 255]);
            ui.fill([area[0], area[1] + 12.0, area[2], 1.0], if lit { [143, 214, 255, 255] } else { [52, 78, 104, 255] });
        };
        let field = search_area(area);
        line(ui, field, book.typing);
        if book.typing {
            book.search.draw(ui, field[0] + 3.0, field[1] + 2.0, field[2] - 6.0, WHITE);
        } else {
            let (text, color) =
                if book.search.text.is_empty() { ("Search", [120, 134, 146, 255]) } else { (book.search.text.as_str(), WHITE) };
            let text = ui.words.wrap(&plain(text), field[2] - 6.0);
            ui.text(text.first().map_or(&[], |l| &l[..]), field[0] + 3.0, field[1] + 2.0, color, true);
        }
        let filter = filter_area(area);
        line(ui, filter, ui.is_over(filter));
        ui.write(if only { "Possible" } else { "All" }, filter[0] + 3.0, filter[1] + 2.0, WHITE);
        let cell = |i: usize| [x + 2.0 + (i % columns) as f32 * CELL, y + HEAD + (i / columns) as f32 * CELL];
        let seen = || book.listed.iter().skip(book.first * columns).take(columns * ROWS).enumerate();
        for (i, group) in seen() {
            let (id, possible) = self.current(group);
            let Some(item) = self.result(id) else { continue };
            let [left, top] = cell(i);
            let over = ui.is_over([left, top, CELL, CELL]);
            ui.fill([left + 0.5, top + 0.5, 19.0, 19.0], if over { [28, 46, 66, 255] } else { [18, 27, 40, 255] });
            if possible {
                ui.fill([left + 0.5, top + 18.5, 19.0, 1.0], [143, 214, 255, 255]);
            }
            ui.item(&item, left + 2.0, top + 2.0);
        }
        ui.above();
        for (i, group) in seen() {
            let (id, possible) = self.current(group);
            let [left, top] = cell(i);
            if group.len() > 1 {
                // More of them below: three dots.
                (0..3).for_each(|n| ui.fill([left + 13.0 + 2.0 * n as f32, top + 2.0, 1.0, 1.0], WHITE));
            }
            if group.iter().any(|(id, _)| self.recipes.known.get(id).is_some_and(|k| k.new)) {
                ui.fill([left + 1.5, top + 1.5, 3.0, 3.0], [255, 214, 102, 255]);
            }
            if !possible {
                ui.fill([left + 0.5, top + 0.5, 19.0, 19.0], [10, 16, 26, 130]);
            } else if let Some(item) = self.result(id) {
                ui.item_marks(&item, left + 2.0, top + 2.0, 0.0);
            }
        }
        if book.listed.len() > columns * ROWS {
            // How far the list goes on.
            let rows = book.listed.len().div_ceil(columns) as f32;
            let tall = ROWS as f32 * CELL;
            let part = [book.first as f32 / rows * tall, ROWS as f32 / rows * tall];
            ui.fill([x + width - 1.0, y + HEAD + part[0], 1.0, part[1].max(4.0)], [143, 214, 255, 255]);
        }
        let mut pointed = self.recipes_at(book, at, ui.mouse).map(|g| self.current(g).0);
        if let Some((group, corner)) = &book.spread {
            pointed = None;
            ui.above();
            let areas = || spread_areas(group.len(), *corner);
            for ((id, possible), place @ [left, top, ..]) in group.iter().zip(areas()) {
                let over = ui.is_over(place);
                ui.fill(place, [52, 78, 104, 255]);
                ui.fill([left + 0.5, top + 0.5, 19.0, 19.0], if over { [28, 46, 66, 255] } else { [18, 27, 40, 255] });
                if *possible {
                    ui.fill([left + 0.5, top + 18.5, 19.0, 1.0], [143, 214, 255, 255]);
                }
                if let Some(item) = self.result(*id) {
                    ui.item(&item, left + 2.0, top + 2.0);
                }
                if over {
                    pointed = Some(*id);
                }
            }
            ui.above();
            for (_, [left, top, ..]) in group.iter().zip(areas()).filter(|g| !g.0.1) {
                ui.fill([left + 0.5, top + 0.5, 19.0, 19.0], [10, 16, 26, 130]);
            }
        }
        if let Some(id) = pointed
            && let Some(known) = self.recipes.known.get(&id)
            && let Some(result) = self.pictured(&known.recipe.result)
        {
            let mut needs: Vec<(String, i32)> = Vec::new();
            for item in known.recipe.needs.iter().filter_map(|n| self.pictured(n)) {
                let text = joined(&name(ui.words, ui.facts, &item));
                match needs.iter_mut().find(|n| n.0 == text) {
                    Some(need) => need.1 += 1,
                    None => needs.push((text, 1)),
                }
            }
            let mut lines = vec![name(ui.words, ui.facts, &result)];
            let more = book.spread.is_none() && self.recipes_at(book, at, ui.mouse).is_some_and(|g| g.len() > 1);
            lines.extend(needs.into_iter().map(|(text, count)| colored(format!("{count} {text}"), [170, 180, 190])));
            if more {
                lines.push(colored("Right click for all of them", [143, 214, 255]));
            }
            ui.tooltip(&lines);
        }
    }

    /// What is missing for a recipe, in the places where it belongs.
    pub(crate) fn draw_ghost(&self, ui: &mut Ui, places: &[[f32; 2]]) {
        let (slots, window, _) = self.slots();
        let Some((_, recipe)) = self.recipes.ghost.as_ref().filter(|g| g.0 == window) else { return };
        let Some(station) = self.station().filter(|s| fits(recipe, s.grid)) else { return };
        let needs = recipe.needs.iter().enumerate().map(|(i, n)| (station.first + grid_place(i, recipe.size, station.grid), n));
        let result = (station.first == 1).then_some((0, &recipe.result));
        let missing = needs.chain(result).filter(|(slot, _)| slots.get(*slot).is_some_and(Option::is_none));
        let missing: Vec<_> = missing.filter_map(|(slot, n)| Some((*places.get(slot)?, self.pictured(n)?))).collect();
        for ([x, y], item) in &missing {
            ui.fill([*x, *y, 16.0, 16.0], [255, 0, 0, 48]);
            ui.item(item, *x, *y);
        }
        ui.above();
        for ([x, y], _) in &missing {
            ui.fill([*x, *y, 16.0, 16.0], [139, 139, 139, 120]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_share_what_there_is() {
        let have = BTreeMap::from([(1, 1), (2, 2)]);
        assert!(enough(&[vec![1, 2], vec![1]], &have), "the first has to give way");
        assert!(enough(&[vec![2, 1], vec![2, 1], vec![2]], &have));
        assert!(!enough(&[vec![1], vec![1]], &have));
        assert!(!enough(&[vec![1, 2], vec![1, 2], vec![1, 2], vec![1, 2]], &have));
        assert!(!enough(&[vec![]], &have));
        assert!(enough(&[], &have));
    }

    #[test]
    fn small_recipes_lie_in_the_middle() {
        let places = |size: [usize; 2], grid| (0..size[0] * size[1]).map(|i| grid_place(i, Some(size), grid)).collect::<Vec<_>>();
        assert_eq!(places([1, 2], 3), [1, 4]);
        assert_eq!(places([2, 2], 3), [0, 1, 3, 4]);
        assert_eq!(places([3, 1], 3), [3, 4, 5]);
        assert_eq!(places([2, 1], 2), [0, 1]);
    }
}
