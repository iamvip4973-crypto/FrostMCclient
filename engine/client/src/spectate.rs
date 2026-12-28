//! The menu of a spectator, for going to other players. It lies where others have their hotbar.

use frost_net::{Listed, send};

use crate::board::CHAT_COLORS;
use crate::game::Game;
use crate::text::{Span, colored, split};
use crate::ui::{Ui, WHITE};

/// Ticks until it closes by itself, and how long it fades before that.
const STAYS: u64 = 100;
const FADES: u64 = 20;
/// Players or teams on a page. Beside them are the arrows and the way out.
const ON_PAGE: usize = 6;

#[derive(Clone, Debug, Default, PartialEq)]
enum List {
    #[default]
    Start,
    Teams,
    Players,
    Team(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Does {
    Open(List, usize),
    Go([u8; 16]),
    Close,
}

enum Icon {
    Sprite(&'static str),
    Face([u8; 16]),
    /// The first letters of a name.
    Letters(String, [u8; 3]),
}

struct Entry {
    name: Vec<Span>,
    icon: Icon,
    does: Does,
}

#[derive(Debug, Default)]
pub struct Spectate {
    list: List,
    page: usize,
    chosen: Option<usize>,
    used_at: u64,
}

impl Game {
    /// A number key: the first press shows the menu, the next one chooses, and the same again does it.
    pub fn spectate(&mut self, slot: usize) {
        let ticks = self.ticks;
        let Some(menu) = &mut self.spectating else {
            self.spectating = Some(Spectate { used_at: ticks, ..Spectate::default() });
            return;
        };
        menu.used_at = ticks;
        let again = menu.chosen == Some(slot);
        let Some(entry) = self.entry(slot) else { return };
        let next = match entry.does {
            _ if !again => {
                self.spectating.iter_mut().for_each(|m| m.chosen = Some(slot));
                return;
            }
            Does::Open(list, page) => Some(Spectate { list, page, chosen: None, used_at: ticks }),
            Does::Go(player) => {
                self.send(&send::teleport_to(player));
                None
            }
            Does::Close => None,
        };
        self.spectating = next;
    }

    /// Without a number: shows the menu, or does what is chosen.
    pub fn spectate_chosen(&mut self) {
        match &self.spectating {
            None => self.spectate(0),
            Some(menu) => menu.chosen.into_iter().for_each(|slot| self.spectate(slot)),
        }
    }

    /// The wheel goes through the menu, or changes how fast a spectator flies.
    pub fn spectate_wheel(&mut self, up: bool) {
        let Some(menu) = &self.spectating else {
            let faster = if up { 0.005 } else { -0.005 };
            self.player.fly_speed = (self.player.fly_speed + faster).clamp(0.0, 0.2);
            return;
        };
        let step = if up { 8 } else { 1 };
        let first = menu.chosen.unwrap_or(if up { 0 } else { 8 });
        let next = (1..=9).map(|i| (first + step * i) % 9).find(|slot| self.entry(*slot).is_some());
        let ticks = self.ticks;
        self.spectating.iter_mut().for_each(|m| (m.chosen, m.used_at) = (next, ticks));
    }

    pub fn tick_spectating(&mut self) {
        let over = |m: &Spectate| self.ticks.saturating_sub(m.used_at) >= STAYS;
        if !self.player.spectator() || self.spectating.as_ref().is_some_and(over) {
            self.spectating = None;
        }
    }

    /// Those who are not spectators themselves, by name.
    fn others(&self, team: Option<&str>) -> Vec<&Listed> {
        let team_of = |p: &Listed| self.board.team_of(p.name.as_deref()?).map(|t| t.0.to_owned());
        let fits = |p: &&Listed| {
            p.uuid != self.me.uuid && p.game_mode != Some(3) && team.is_none_or(|t| team_of(p).as_deref() == Some(t))
        };
        let mut all: Vec<_> = self.players.values().filter(fits).collect();
        all.sort_by_cached_key(|p| p.name.as_deref().unwrap_or_default().to_lowercase());
        all
    }

    /// Teams with someone to go to.
    fn teams(&self) -> Vec<String> {
        let names = self.others(None).into_iter().filter_map(|p| self.board.team_of(p.name.as_deref()?));
        let mut teams: Vec<_> = names.map(|t| t.0.to_owned()).collect();
        teams.sort();
        teams.dedup();
        teams
    }

    /// What is at this slot.
    fn entry(&self, slot: usize) -> Option<Entry> {
        let Spectate { list, page, .. } = self.spectating.as_ref()?;
        let entry = |key: &str, icon, does| {
            let name = colored(self.words.say(&format!("spectatorMenu.{key}")), [255; 3]);
            Some(Entry { name, icon: Icon::Sprite(icon), does })
        };
        let players = |team| -> Vec<Entry> {
            let one = |p: &Listed| Entry { name: self.listed_name(p), icon: Icon::Face(p.uuid), does: Does::Go(p.uuid) };
            self.others(team).into_iter().map(one).collect()
        };
        let all = match list {
            List::Start => {
                return match slot {
                    0 => entry("teleport", "teleport_to_player", Does::Open(List::Players, 0)),
                    1 if !self.teams().is_empty() => entry("team_teleport", "teleport_to_team", Does::Open(List::Teams, 0)),
                    8 => entry("close", "close", Does::Close),
                    _ => None,
                };
            }
            List::Players => players(None),
            List::Team(team) => players(Some(team)),
            List::Teams => {
                let one = |team: String| {
                    let look = self.board.team_look(&team);
                    let name = look.map_or_else(Vec::new, |l| self.words.spans(&l.name));
                    let text: String = name.iter().map(|s| s.text.as_str()).collect();
                    let icon = Icon::Letters(short(&text), team_color(look.and_then(|l| l.color)));
                    Entry { name, icon, does: Does::Open(List::Team(team), 0) }
                };
                self.teams().into_iter().map(one).collect()
            }
        };
        match at(slot, *page, all.len())? {
            At::Back => entry("previous_page", "scroll_left", Does::Open(list.clone(), page - 1)),
            At::On => entry("next_page", "scroll_right", Does::Open(list.clone(), page + 1)),
            At::Close => entry("close", "close", Does::Close),
            At::One(i) => all.into_iter().nth(i),
        }
    }

    pub fn draw_spectating(&self, ui: &mut Ui, middle: f32, height: f32) {
        let Some(menu) = &self.spectating else { return };
        let left = (menu.used_at + STAYS).saturating_sub(self.ticks);
        let white = [255, 255, 255, (left * 255 / FADES).min(255) as u8];
        let (x, y) = (middle - 91.0, height - 22.0);
        ui.tinted_sprite("hud/hotbar", [x, y, 182.0, 22.0], white);
        if let Some(slot) = menu.chosen {
            ui.tinted_sprite("hud/hotbar_selection", [x - 1.0 + 20.0 * slot as f32, y - 1.0, 24.0, 23.0], white);
        }
        // Letters this faint would be drawn as if they were not faint at all.
        let written = white[3] > 8;
        for (slot, entry) in (0..9).filter_map(|slot| Some((slot, self.entry(slot)?))) {
            let x = x + 3.0 + 20.0 * slot as f32;
            match &entry.icon {
                Icon::Sprite(name) => ui.tinted_sprite(&format!("spectator/{name}"), [x, y + 3.0, 16.0, 16.0], white),
                Icon::Face(uuid) => {
                    let textures = self.players.get(uuid).and_then(|p| p.textures.as_deref());
                    ui.face(textures, uuid, [x + 2.0, y + 5.0, 12.0], white);
                }
                Icon::Letters(text, color) if written => ui.centered(&colored(text, *color), x + 8.0, y + 7.0, white),
                Icon::Letters(..) => {}
            }
        }
        let text = match (menu.chosen.and_then(|slot| self.entry(slot)), &menu.list) {
            (Some(entry), _) => entry.name,
            (None, List::Start) => colored(self.words.say("spectatorMenu.root.prompt"), [255; 3]),
            (None, List::Teams) => colored(self.words.say("spectatorMenu.team_teleport.prompt"), [255; 3]),
            (None, _) => colored(self.words.say("spectatorMenu.teleport.prompt"), [255; 3]),
        };
        if written {
            ui.centered(&text, middle, height - 35.0, white);
        }
    }
}

#[derive(Debug, PartialEq)]
enum At {
    Back,
    One(usize),
    On,
    Close,
}

/// What is at a slot of a page of a list with `count` entries.
fn at(slot: usize, page: usize, count: usize) -> Option<At> {
    match slot {
        0 => (page > 0).then_some(At::Back),
        7 => (count > (page + 1) * ON_PAGE).then_some(At::On),
        8 => Some(At::Close),
        _ => Some(page * ON_PAGE + slot - 1).filter(|i| *i < count).map(At::One),
    }
}

fn short(name: &str) -> String {
    name.chars().take(2).collect()
}

fn team_color(color: Option<u8>) -> [u8; 3] {
    color.map_or([WHITE[0], WHITE[1], WHITE[2]], |c| split(CHAT_COLORS[usize::from(c & 15)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lists_have_pages() {
        let page = |page, count| (0..9).filter_map(|slot| at(slot, page, count)).collect::<Vec<_>>();
        assert_eq!(page(0, 2), [At::One(0), At::One(1), At::Close]);
        assert_eq!(page(0, 6).len(), 7, "six fit on one page");
        assert_eq!(page(0, 7)[5..], [At::One(5), At::On, At::Close]);
        assert_eq!(page(1, 7), [At::Back, At::One(6), At::Close]);
    }
}
