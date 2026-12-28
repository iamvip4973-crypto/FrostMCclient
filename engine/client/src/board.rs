//! What the server writes on the screen: boss bars, scores, teams and the list of players.

use std::collections::HashMap;

use frost_net::board::{Boss, NumberFormat, Objective, Score, Team, TeamLook};
use frost_net::{Listed, Nbt};

use crate::game::Game;
use crate::text::{Span, plain, split};
use crate::ui::{Ui, WHITE};

const DYES: [&str; 7] = ["pink", "blue", "red", "green", "yellow", "purple", "white"];

#[derive(Debug)]
pub struct Bar {
    id: [u8; 16],
    title: Nbt,
    health: f32,
    /// Follows the health slowly.
    shown: f32,
    style: [i32; 2],
    pub flags: u8,
}

#[derive(Debug, Default)]
pub struct Board {
    pub bars: Vec<Bar>,
    objectives: HashMap<String, Objective>,
    /// By objective and owner.
    scores: HashMap<String, HashMap<String, Score>>,
    /// The objective at each place.
    places: HashMap<i32, String>,
    teams: HashMap<String, TeamLook>,
    members: HashMap<String, String>,
    header: Option<Nbt>,
    footer: Option<Nbt>,
}

impl Board {
    pub fn boss(&mut self, id: [u8; 16], change: Boss) {
        let known = self.bars.iter_mut().find(|b| b.id == id);
        match (change, known) {
            (Boss::Added { title, health, color, notches, flags }, _) => {
                self.bars.retain(|b| b.id != id);
                self.bars.push(Bar { id, title, health, shown: health, style: [color, notches], flags });
            }
            (Boss::Removed, _) => self.bars.retain(|b| b.id != id),
            (Boss::Health(health), Some(bar)) => bar.health = health,
            (Boss::Title(title), Some(bar)) => bar.title = title,
            (Boss::Style(color, notches), Some(bar)) => bar.style = [color, notches],
            (Boss::Flags(flags), Some(bar)) => bar.flags = flags,
            _ => {}
        }
    }

    pub fn objective(&mut self, name: String, objective: Option<Objective>) {
        match objective {
            Some(objective) => drop(self.objectives.insert(name, objective)),
            None => {
                self.objectives.remove(&name);
                self.scores.remove(&name);
                self.places.retain(|_, n| *n != name);
            }
        }
    }

    pub fn show(&mut self, place: i32, name: String) {
        if name.is_empty() {
            self.places.remove(&place);
        } else {
            self.places.insert(place, name);
        }
    }

    pub fn score(&mut self, score: Score) {
        self.scores.entry(score.objective.clone()).or_default().insert(score.owner.clone(), score);
    }

    pub fn forget_score(&mut self, owner: &str, objective: Option<&str>) {
        for (name, scores) in &mut self.scores {
            if objective.is_none_or(|o| o == name) {
                scores.remove(owner);
            }
        }
    }

    pub fn team(&mut self, name: String, change: Team) {
        match change {
            Team::Created(look, members) => {
                self.members.extend(members.into_iter().map(|m| (m, name.clone())));
                self.teams.insert(name, look);
            }
            Team::Changed(look) => drop(self.teams.insert(name, look)),
            Team::Joined(members) => self.members.extend(members.into_iter().map(|m| (m, name.clone()))),
            Team::Left(members) => members.iter().for_each(|m| {
                if self.members.get(m) == Some(&name) {
                    self.members.remove(m);
                }
            }),
            Team::Removed => {
                self.teams.remove(&name);
                self.members.retain(|_, team| *team != name);
            }
        }
    }

    pub fn list_texts(&mut self, header: Nbt, footer: Nbt) {
        (self.header, self.footer) = (Some(header), Some(footer));
    }

    pub fn tick(&mut self) {
        for bar in &mut self.bars {
            bar.shown += (bar.health - bar.shown) * 0.3;
        }
    }

    pub fn team_of(&self, name: &str) -> Option<(&str, &TeamLook)> {
        let team = self.members.get(name)?;
        Some((team, self.teams.get(team)?))
    }

    pub fn team_look(&self, team: &str) -> Option<&TeamLook> {
        self.teams.get(team)
    }

    /// The scores of an objective, the highest first.
    fn ranking(&self, objective: &str) -> Vec<&Score> {
        let scores = self.scores.get(objective).into_iter().flat_map(HashMap::values);
        // Owners that begin with # are hidden.
        let mut scores: Vec<&Score> = scores.filter(|s| !s.owner.starts_with('#')).collect();
        scores.sort_by(|a, b| b.value.cmp(&a.value).then_with(|| a.owner.to_lowercase().cmp(&b.owner.to_lowercase())));
        scores
    }
}

pub const CHAT_COLORS: [u32; 16] = [
    0x000000, 0x0000aa, 0x00aa00, 0x00aaaa, 0xaa0000, 0xaa00aa, 0xffaa00, 0xaaaaaa, 0x555555, 0x5555ff, 0x55ff55, 0x55ffff,
    0xff5555, 0xff55ff, 0xffff55, 0xffffff,
];

impl Game {
    /// A name with what its team puts around it.
    pub fn dressed(&self, name: &str) -> Vec<Span> {
        let Some((_, team)) = self.board.team_of(name) else { return plain(name) };
        let mut spans = self.words.spans(&team.prefix);
        spans.extend(plain(name));
        spans.extend(self.words.spans(&team.suffix));
        if let Some(color) = team.color {
            let color = split(CHAT_COLORS[usize::from(color & 15)]);
            spans.iter_mut().for_each(|s| s.style.color = s.style.color.or(Some(color)));
        }
        spans
    }

    pub fn listed_name(&self, player: &Listed) -> Vec<Span> {
        match &player.display_name {
            Some(name) if *name != Nbt::End => self.words.spans(name),
            _ => self.dressed(player.name.as_deref().unwrap_or_default()),
        }
    }

    /// Whether the player may see this name above a head.
    pub fn sees_name(&self, name: &str) -> bool {
        let Some((team, look)) = self.board.team_of(name) else { return true };
        let own = self.board.team_of(self.own_name()).is_some_and(|(own, _)| own == team);
        match look.name_tags {
            1 => false,
            2 => own,
            3 => !own,
            _ => true,
        }
    }

    fn number(&self, format: Option<&NumberFormat>, value: i32, usual: u32) -> Vec<Span> {
        match format {
            Some(NumberFormat::Blank) => Vec::new(),
            Some(NumberFormat::Fixed(text)) => self.words.spans(text),
            Some(NumberFormat::Styled(style)) => {
                let mut parts = vec![("text".to_owned(), Nbt::String(value.to_string()))];
                if let Nbt::Compound(style) = style {
                    parts.extend(style.iter().filter(|(k, _)| k != "text").cloned());
                }
                self.words.spans(&Nbt::Compound(parts))
            }
            None => crate::text::colored(value.to_string(), split(usual)),
        }
    }

    pub fn draw_bars(&self, ui: &mut Ui) {
        let middle = (ui.size[0] / 2.0).floor();
        for (i, bar) in self.board.bars.iter().enumerate() {
            let y = 12.0 + 19.0 * i as f32;
            if y > ui.size[1] / 3.0 {
                break;
            }
            let color = DYES[usize::try_from(bar.style[0]).unwrap_or(0).min(6)];
            let notches = [0, 6, 10, 12, 20][usize::try_from(bar.style[1]).unwrap_or(0).min(4)];
            let done = (bar.shown.clamp(0.0, 1.0) * 182.0).ceil();
            for (part, width) in [("background", 182.0), ("progress", done)] {
                ui.image(&format!("gui/sprites/boss_bar/{color}_{part}"), [middle - 91.0, y], [0.0, 0.0, width, 5.0]);
                if notches > 0 {
                    let name = format!("gui/sprites/boss_bar/notched_{notches}_{part}");
                    ui.image(&name, [middle - 91.0, y], [0.0, 0.0, width, 5.0]);
                }
            }
            let title = ui.words.spans(&bar.title);
            ui.centered(&title, middle, y - 9.0, WHITE);
        }
    }

    pub fn draw_scores(&self, ui: &mut Ui) {
        let board = &self.board;
        let own = board.team_of(self.own_name()).and_then(|(_, t)| t.color).map(|c| 3 + i32::from(c));
        let shown = own.and_then(|place| board.places.get(&place)).or(board.places.get(&1));
        let Some((name, objective)) = shown.and_then(|n| Some((n, board.objectives.get(n)?))) else { return };
        let lines = board.ranking(name).into_iter().take(15).map(|score| {
            let text = score.shown.as_ref().map_or_else(|| self.dressed(&score.owner), |t| self.words.spans(t));
            (text, self.number(score.format.as_ref().or(objective.format.as_ref()), score.value, 0xff5555))
        });
        let numbers = self.settings.modules.value("minecraft_hud", "numbers") > 0.5;
        let lines = lines.map(|(text, value)| (text, if numbers { value } else { Vec::new() }));
        let lines: Vec<_> = lines.collect();
        let title = self.words.spans(&objective.title);
        let widths = lines.iter().map(|(name, value)| {
            let value = ui.words.width(value);
            ui.words.width(name) + if value > 0.0 { value + 10.0 } else { 0.0 }
        });
        let width = widths.fold(ui.words.width(&title), f32::max);
        let height = 9.0 * lines.len() as f32;
        let bottom = (ui.size[1] / 2.0 + height / 3.0).floor();
        let left = ui.size[0] - width - 3.0;
        let top = bottom - height;
        ui.fill([left - 2.0, top - 10.0, width + 4.0, 9.0], [0, 0, 0, 102]);
        ui.fill([left - 2.0, top - 1.0, width + 4.0, height + 1.0], [0, 0, 0, 76]);
        let title_x = left + ((width - ui.words.width(&title)) / 2.0).floor();
        ui.text(&title, title_x, top - 9.0, WHITE, false);
        for (i, (name, value)) in lines.iter().enumerate() {
            let y = top + 9.0 * i as f32;
            ui.text(name, left, y, WHITE, false);
            ui.text(value, left + width - ui.words.width(value), y, WHITE, false);
        }
    }

    /// The list of players, while its key is held.
    pub fn draw_list(&self, ui: &mut Ui) {
        let mut players: Vec<&Listed> = self.players.values().filter(|p| p.shown.unwrap_or(true)).collect();
        let team = |p: &Listed| self.board.team_of(p.name.as_deref().unwrap_or_default()).map_or("", |t| t.0).to_owned();
        players.sort_by_cached_key(|p| (p.game_mode == Some(3), team(p), p.name.as_deref().unwrap_or_default().to_lowercase()));
        players.truncate(80);
        let objective = self.board.places.get(&0).and_then(|n| Some((n, self.board.objectives.get(n)?)));
        let score = |p: &Listed| -> Vec<Span> {
            let Some((name, objective)) = objective else { return Vec::new() };
            let owner = p.name.as_deref().unwrap_or_default();
            let Some(score) = self.board.scores.get(name).and_then(|s| s.get(owner)) else { return Vec::new() };
            if objective.hearts {
                return crate::text::colored(format!("{}\u{2764}", f64::from(score.value) / 2.0), split(0xff5555));
            }
            self.number(score.format.as_ref().or(objective.format.as_ref()), score.value, 0xffff55)
        };
        let names: Vec<_> = players.iter().map(|p| (self.listed_name(p), score(p))).collect();
        let columns = players.len().div_ceil(20).max(1);
        let rows = players.len().div_ceil(columns);
        let widest = names.iter().map(|(n, _)| ui.words.width(n)).fold(0.0, f32::max);
        let numbers = names.iter().map(|(_, s)| ui.words.width(s)).fold(0.0, f32::max);
        let numbers = if numbers > 0.0 { numbers + 5.0 } else { 0.0 };
        let wide = (widest + numbers + 13.0).min((ui.size[0] - 50.0) / columns as f32).floor();
        let total = wide * columns as f32 + 5.0 * (columns - 1) as f32;
        let texts = [&self.board.header, &self.board.footer].map(|t| {
            let spans = t.as_ref().map_or_else(Vec::new, |t| self.words.spans(t));
            let empty = spans.iter().all(|s| s.text.is_empty());
            if empty { Vec::new() } else { ui.words.wrap(&spans, ui.size[0] - 50.0) }
        });
        let all_lines = texts.iter().flatten().map(|l| ui.words.width(l)).fold(total, f32::max);
        let middle = (ui.size[0] / 2.0).floor();
        let mut y = 10.0;
        let block = |ui: &mut Ui, y: &mut f32, lines: &[Vec<Span>]| {
            if lines.is_empty() {
                return;
            }
            let height = 9.0 * lines.len() as f32;
            ui.fill([middle - (all_lines / 2.0).floor() - 1.0, *y - 1.0, all_lines + 2.0, height + 1.0], [0, 0, 0, 128]);
            for line in lines {
                ui.centered(line, middle, *y, WHITE);
                *y += 9.0;
            }
            *y += 1.0;
        };
        block(ui, &mut y, &texts[0]);
        let left = middle - (total / 2.0).floor();
        ui.fill([middle - (all_lines / 2.0).floor() - 1.0, y - 1.0, all_lines + 2.0, 9.0 * rows as f32 + 1.0], [0, 0, 0, 128]);
        for (i, (player, (name, score))) in players.iter().zip(&names).enumerate() {
            let (x, y) = (left + (wide + 5.0) * (i / rows) as f32, y + 9.0 * (i % rows) as f32);
            ui.fill([x, y, wide, 8.0], [255, 255, 255, 32]);
            let away = player.game_mode == Some(3);
            ui.text(name, x + 1.0, y, if away { [255, 255, 255, 144] } else { WHITE }, true);
            ui.text(score, x + wide - 12.0 - ui.words.width(score), y, WHITE, true);
            let ping = match player.latency.unwrap_or(-1) {
                ..0 => "ping_unknown",
                0..150 => "ping_5",
                150..300 => "ping_4",
                300..600 => "ping_3",
                600..1000 => "ping_2",
                _ => "ping_1",
            };
            ui.sprite(&format!("icon/{ping}"), [x + wide - 11.0, y, 10.0, 8.0]);
        }
        y += 9.0 * rows as f32 + 1.0;
        block(ui, &mut y, &texts[1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(owner: &str, value: i32) -> Score {
        Score { owner: owner.into(), objective: "o".into(), value, shown: None, format: None }
    }

    #[test]
    fn scores_are_ranked_and_forgotten() {
        let mut board = Board::default();
        for (owner, value) in [("b", 1), ("A", 1), ("c", 5), ("#hidden", 9)] {
            board.score(score(owner, value));
        }
        let names = |b: &Board| b.ranking("o").iter().map(|s| s.owner.clone()).collect::<Vec<_>>();
        assert_eq!(names(&board), ["c", "A", "b"]);
        board.forget_score("A", None);
        board.forget_score("b", Some("other"));
        assert_eq!(names(&board), ["c", "b"]);
    }

    #[test]
    fn who_changes_the_team_belongs_to_the_new_one() {
        let look = || TeamLook { name: Nbt::End, prefix: Nbt::End, suffix: Nbt::End, color: None, name_tags: 0 };
        let mut board = Board::default();
        board.team("red".into(), Team::Created(look(), vec!["x".into()]));
        board.team("blue".into(), Team::Created(look(), vec!["x".into()]));
        board.team("red".into(), Team::Left(vec!["x".into()]));
        assert_eq!(board.team_of("x").map(|t| t.0), Some("blue"));
        board.team("blue".into(), Team::Removed);
        assert_eq!(board.team_of("x"), None);
    }
}
