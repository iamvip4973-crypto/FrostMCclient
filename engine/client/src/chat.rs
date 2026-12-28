//! The chat: what was said, writing, completing commands and clicking on words.

use std::rc::Rc;

use frost_net::send;
use winit::keyboard::KeyCode;

use crate::game::Game;
use crate::screen::{Line, Press, Screen};
use crate::text::{Click, Span};
use crate::ui::{Ui, WHITE};

#[derive(Debug, Default)]
pub struct Chat {
    /// With the tick in which each arrived.
    pub lines: Vec<(u64, Vec<Span>)>,
    /// What the player wrote.
    pub sent: Vec<String>,
    /// Words that the server wants to be completed besides names.
    offered: Vec<String>,
}

impl Chat {
    /// As in [`frost_net::Event::Completions`].
    pub fn offer(&mut self, change: i32, words: Vec<String>) {
        match change {
            0 => self.offered.extend(words),
            1 => self.offered.retain(|w| !words.contains(w)),
            _ => self.offered = words,
        }
    }

    pub fn add(&mut self, tick: u64, spans: Vec<Span>) {
        if self.lines.len() >= 200 {
            self.lines.drain(..100);
        }
        self.lines.push((tick, spans));
    }
}

/// The line that is being written.
#[derive(Debug, Default)]
pub struct Writing {
    pub line: Line,
    /// Place in what was sent before, counted from the newest.
    back: usize,
    pub scroll: usize,
    /// What could stand between these two places of the line, in bytes.
    ideas: Vec<String>,
    range: [usize; 2],
    chosen: usize,
    /// Number of the question to the server.
    asked: i32,
}

const SHOWN: usize = 10;

impl Writing {
    pub fn new(text: &str) -> Self {
        Self { line: Line::new(text), ..Self::default() }
    }

    /// Takes the server's answer. Its places count letters.
    pub fn answer(&mut self, id: i32, start: i32, length: i32, texts: Vec<String>) {
        if id != self.asked {
            return;
        }
        let place = |letters: i32| {
            let letters = usize::try_from(letters).unwrap_or(0);
            self.line.text.char_indices().nth(letters).map_or(self.line.text.len(), |(i, _)| i)
        };
        self.range = [place(start), place(start.saturating_add(length.max(0)))];
        (self.ideas, self.chosen) = (texts, 0);
    }

    fn accept(&mut self) {
        let Some(idea) = self.ideas.get(self.chosen) else { return };
        let [start, end] = self.range;
        self.line.text.replace_range(start..end, idea);
        self.line.cursor = start + idea.len();
        self.ideas.clear();
    }
}

/// Where the ideas are: the first one shown, their number, and the place of the list.
fn list_of_ideas(words: &crate::text::Words, writing: &Writing, size: [f32; 2]) -> (usize, usize, [f32; 4]) {
    let text = crate::text::plain(&writing.line.text[..writing.range[0].min(writing.line.text.len())]);
    let first = (writing.chosen + 1).saturating_sub(SHOWN);
    let shown = &writing.ideas[first..writing.ideas.len().min(first + SHOWN)];
    let width = shown.iter().map(|t| words.width(&crate::text::plain(t.as_str()))).fold(0.0, f32::max);
    let x = (4.0 + words.width(&text)).min(size[0] - width - 4.0).max(2.0);
    let height = 12.0 * shown.len() as f32;
    (first, shown.len(), [x - 1.0, size[1] - 17.0 - height, width + 2.0, height])
}

impl Game {
    /// Asks what could follow, or completes names of players.
    fn look_for_ideas(&self, writing: &mut Writing) {
        writing.ideas.clear();
        let before = &writing.line.text[..writing.line.cursor];
        if before.starts_with('/') {
            writing.asked = writing.asked.wrapping_add(1) & 0xffff;
            self.send(&send::suggest(writing.asked, before));
        }
    }

    fn names(&self, writing: &mut Writing) {
        let before = &writing.line.text[..writing.line.cursor];
        let start = before.rfind(' ').map_or(0, |i| i + 1);
        let word = before[start..].to_lowercase();
        let names = self.players.values().filter_map(|p| p.name.clone()).chain(self.chat.offered.iter().cloned());
        let mut names: Vec<String> = names.filter(|n| n.to_lowercase().starts_with(&word)).collect();
        names.sort_unstable();
        names.dedup();
        (writing.ideas, writing.range, writing.chosen) = (names, [start, before.len()], 0);
    }

    /// `false` when the chat is closed.
    pub(crate) fn press_chat(
        &mut self,
        press: &Press,
        writing: &mut Writing,
        shift: bool,
        size: [f32; 2],
        mouse: [f32; 2],
    ) -> bool {
        let before = (writing.line.text.clone(), writing.line.cursor);
        let ideas = writing.ideas.len();
        let (first, _, area) = list_of_ideas(&self.words, writing, size);
        let over = (ideas > 0 && crate::screen::inside(mouse, area)).then(|| first + ((mouse[1] - area[1]) / 12.0) as usize);
        match press {
            Press::Moved if let Some(over) = over => writing.chosen = over,
            Press::Down(0) if let Some(over) = over => {
                writing.chosen = over;
                writing.accept();
            }
            Press::Wheel(up) if over.is_some() => {
                writing.chosen = if *up > 0.0 { writing.chosen.saturating_sub(1) } else { (writing.chosen + 1).min(ideas - 1) };
            }
            Press::Text(text) => writing.line.insert(text, 256),
            Press::Wheel(up) => {
                let way = if shift { 1 } else { 7 };
                let most = self.chat.lines.len().saturating_sub(10);
                writing.scroll = writing.scroll.saturating_add_signed(if *up > 0.0 { way } else { -way }).min(most);
            }
            Press::Key(KeyCode::Tab) if ideas > 0 => {
                writing.accept();
            }
            Press::Key(KeyCode::Tab) => {
                self.names(writing);
                if writing.ideas.len() == 1 {
                    writing.accept();
                }
                return true;
            }
            Press::Key(KeyCode::Enter | KeyCode::NumpadEnter) => {
                let text = writing.line.text.split_whitespace().collect::<Vec<_>>().join(" ");
                if !text.is_empty() {
                    self.say(&text);
                    self.chat.sent.push(text);
                }
                return false;
            }
            Press::Key(key @ (KeyCode::ArrowUp | KeyCode::ArrowDown)) if ideas > 0 => {
                let step = if *key == KeyCode::ArrowUp { ideas - 1 } else { 1 };
                writing.chosen = (writing.chosen + step) % ideas;
                return true;
            }
            Press::Key(key @ (KeyCode::ArrowUp | KeyCode::ArrowDown)) => {
                let most = self.chat.sent.len();
                writing.back =
                    if *key == KeyCode::ArrowUp { (writing.back + 1).min(most) } else { writing.back.saturating_sub(1) };
                writing.line = Line::new(if writing.back == 0 { "" } else { &self.chat.sent[most - writing.back] });
                return true;
            }
            Press::Key(key) => drop(writing.line.key(*key)),
            Press::Down(0) => {
                let span = self.word_at(writing.scroll, size, mouse);
                if let Some(click) = span.and_then(|s| s.does?.click.clone()) {
                    self.follow(&click, true);
                    match click {
                        Click::Run(_) => return false,
                        Click::Suggest(text) => writing.line = Line::new(&text),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        if before != (writing.line.text.clone(), writing.line.cursor) {
            self.look_for_ideas(writing);
        }
        true
    }

    /// Lines of the chat that are seen, from below: height, strength and text.
    fn seen_lines(&self, scroll: Option<usize>, height: f32, width: f32) -> Vec<(f32, f32, Vec<Span>)> {
        let mut y = height - 40.0;
        let mut left = if scroll.is_some() { 20 } else { 10 };
        let mut out = Vec::new();
        for (tick, spans) in self.chat.lines.iter().rev().skip(scroll.unwrap_or(0)) {
            let age = self.ticks.saturating_sub(*tick);
            let strength = if scroll.is_some() { 1.0 } else { ((200.0 - age as f32) / 20.0).clamp(0.0, 1.0) };
            if strength == 0.0 || left == 0 {
                break;
            }
            for line in self.words.wrap(spans, width).into_iter().rev().take(left) {
                y -= 9.0;
                left -= 1;
                out.push((y, strength, line));
            }
        }
        out
    }

    fn word_at(&self, scroll: usize, size: [f32; 2], mouse: [f32; 2]) -> Option<Span> {
        let lines = self.seen_lines(Some(scroll), size[1], chat_width(size));
        let (_, _, line) = lines.into_iter().find(|(y, ..)| mouse[1] >= *y && mouse[1] < y + 9.0)?;
        self.words.word_at(&line, 4.0, mouse[0])
    }

    pub(crate) fn draw_chat(&self, ui: &mut Ui) {
        let scroll = if let Screen::Chat(writing) = &self.screen { Some(writing.scroll) } else { None };
        let width = chat_width(ui.size);
        let dark = self.settings.modules.active("chat", "background").unwrap_or(0.5) * 255.0;
        for (y, strength, line) in self.seen_lines(scroll, ui.size[1], width) {
            ui.fill([0.0, y, width + 8.0, 9.0], [0, 0, 0, (strength * dark) as u8]);
            ui.text(&line, 4.0, y + 1.0, [255, 255, 255, (strength * 255.0) as u8], true);
        }
    }

    pub(crate) fn draw_writing(&self, ui: &mut Ui, writing: &Writing) {
        let y = ui.size[1] - 14.0;
        ui.fill([2.0, y, ui.size[0] - 4.0, 12.0], [0, 0, 0, 128]);
        writing.line.draw(ui, 4.0, y + 2.0, ui.size[0] - 8.0, [224, 224, 224, 255]);
        if !writing.ideas.is_empty() {
            let (first, count, [left, top, width, _]) = list_of_ideas(ui.words, writing, ui.size);
            ui.above();
            for (row, (i, idea)) in writing.ideas.iter().enumerate().skip(first).take(count).enumerate() {
                let at = top + 12.0 * row as f32;
                ui.fill([left, at, width, 12.0], [10, 16, 26, 225]);
                let color = if i == writing.chosen { [143, 214, 255, 255] } else { [170, 180, 190, 255] };
                ui.write(idea, left + 1.0, at + 2.0, color);
            }
        }
        if let Some(does) = self.word_at(writing.scroll, ui.size, ui.mouse).and_then(|s| s.does) {
            let hint: Rc<Vec<Vec<Span>>> = Rc::clone(&does.hint);
            if !hint.is_empty() {
                ui.tooltip(&hint);
            }
        }
    }
}

fn chat_width(size: [f32; 2]) -> f32 {
    320.0_f32.min(size[0] - 12.0)
}

/// Asks before the browser opens.
pub fn draw_link(ui: &mut Ui, link: &str) {
    ui.above();
    ui.fill([0.0, 0.0, ui.size[0], ui.size[1]], [6, 12, 20, 200]);
    let middle = ui.size[0] / 2.0;
    ui.centered(&crate::text::plain("Open this address in the browser?"), middle, ui.size[1] / 2.0 - 40.0, WHITE);
    let lines = ui.words.wrap(&crate::text::plain(link), ui.size[0] - 40.0);
    for (i, line) in lines.iter().take(3).enumerate() {
        ui.centered(line, middle, ui.size[1] / 2.0 - 25.0 + 9.0 * i as f32, [143, 214, 255, 255]);
    }
    let [yes, no] = link_buttons(ui.size);
    crate::screen::face(ui, "Open", yes, true);
    crate::screen::face(ui, "Cancel", no, true);
}

pub fn link_buttons(size: [f32; 2]) -> [[f32; 4]; 2] {
    let (middle, y) = ((size[0] / 2.0).floor(), (size[1] / 2.0 + 14.0).floor());
    [[middle - 102.0, y, 100.0, 20.0], [middle + 2.0, y, 100.0, 20.0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ideas_replace_what_they_were_made_for() {
        let mut writing = Writing::new("/gamemode ü cre");
        writing.asked = 4;
        writing.answer(3, 0, 1, vec!["old".into()]);
        assert!(writing.ideas.is_empty());
        writing.answer(4, 12, 3, vec!["creative".into()]);
        writing.accept();
        assert_eq!((writing.line.text.as_str(), writing.line.cursor), ("/gamemode ü creative", 21));
        // Places beyond the line end at its end.
        writing.answer(4, 900, i32::MAX, vec!["!".into()]);
        writing.accept();
        assert_eq!(writing.line.text, "/gamemode ü creative!");
        writing.answer(4, 5, -3, vec!["?".into()]);
        writing.accept();
        assert_eq!(writing.line.text, "/game?mode ü creative!");
    }
}
