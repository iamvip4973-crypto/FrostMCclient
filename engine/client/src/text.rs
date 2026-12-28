//! Letters, and the messages that servers send as nested descriptions.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use frost_assets::Image;
use frost_net::Nbt;
use frost_render::Rect;
use serde_json::Value;

use crate::art::Art;
use crate::files::{Drawn, Unifont};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Style {
    pub color: Option<[u8; 3]>,
    pub bold: bool,
    pub italic: bool,
    pub underlined: bool,
    pub struck: bool,
    pub scrambled: bool,
    /// Number of the font in [`Words`]. 0 is the usual one.
    pub font: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    /// What happens when the mouse is over it.
    pub does: Option<Rc<Does>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    Open(String),
    Run(String),
    Suggest(String),
    Copy(String),
    /// Another page of a book, counted from 1.
    Page(i64),
    /// A dialog, as in [`frost_net::Event::Dialog`].
    Show(Nbt),
    /// Only the server knows what it means.
    Custom(String, Nbt),
}

impl Click {
    pub fn read(kind: &str, event: &Nbt) -> Option<Self> {
        let word = |key: &str| event.get(key).and_then(Nbt::str).map(str::to_owned);
        match kind {
            "open_url" => word("url").map(Self::Open),
            "run_command" => word("command").map(Self::Run),
            "suggest_command" => word("command").map(Self::Suggest),
            "copy_to_clipboard" => word("value").map(Self::Copy),
            "change_page" => event.get("page").and_then(Nbt::int).map(Self::Page),
            "show_dialog" => event.get("dialog").cloned().map(Self::Show),
            "custom" => Some(Self::Custom(word("id")?, event.get("payload").cloned().unwrap_or(Nbt::End))),
            _ => None,
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Does {
    pub click: Option<Click>,
    /// Lines that the mouse shows.
    pub hint: Rc<Vec<Vec<Span>>>,
}

/// Pieces of letters that look and do the same.
fn gathered<'a>(letters: impl Iterator<Item = (char, &'a Span)>) -> Vec<Span> {
    let mut line: Vec<Span> = Vec::new();
    for (letter, from) in letters {
        match line.last_mut().filter(|s| s.style == from.style && s.does == from.does) {
            Some(span) => span.text.push(letter),
            None => line.push(Span { text: letter.into(), style: from.style, does: from.does.clone() }),
        }
    }
    line
}

/// The pieces as they stand from left to right. Another order only with text that is written from the right.
fn ordered(spans: &[Span]) -> Cow<'_, [Span]> {
    let text = match spans {
        [span] => Cow::Borrowed(span.text.as_str()),
        _ => Cow::Owned(joined(spans)),
    };
    let Some(letters) = crate::bidi::visual(&text) else { return Cow::Borrowed(spans) };
    let from: Vec<&Span> = spans.iter().flat_map(|s| s.text.chars().map(move |_| s)).collect();
    Cow::Owned(gathered(letters.into_iter().map(|(letter, place)| (letter, from[place]))))
}

pub fn plain(text: impl Into<String>) -> Vec<Span> {
    vec![Span { text: text.into(), ..Span::default() }]
}

pub fn colored(text: impl Into<String>, color: [u8; 3]) -> Vec<Span> {
    vec![Span { text: text.into(), style: Style { color: Some(color), ..Style::default() }, does: None }]
}

pub fn joined(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

const COLORS: [(&str, u32); 16] = [
    ("black", 0x000000),
    ("dark_blue", 0x0000aa),
    ("dark_green", 0x00aa00),
    ("dark_aqua", 0x00aaaa),
    ("dark_red", 0xaa0000),
    ("dark_purple", 0xaa00aa),
    ("gold", 0xffaa00),
    ("gray", 0xaaaaaa),
    ("dark_gray", 0x555555),
    ("blue", 0x5555ff),
    ("green", 0x55ff55),
    ("aqua", 0x55ffff),
    ("red", 0xff5555),
    ("light_purple", 0xff55ff),
    ("yellow", 0xffff55),
    ("white", 0xffffff),
];

pub const fn split(color: u32) -> [u8; 3] {
    [(color >> 16) as u8, (color >> 8) as u8, color as u8]
}

pub fn named_color(name: &str) -> Option<[u8; 3]> {
    if let Some(hex) = name.strip_prefix('#') {
        return u32::from_str_radix(hex, 16).ok().map(split);
    }
    COLORS.iter().find(|c| c.0 == name).map(|c| split(c.1))
}

/// A letter's picture. Sizes are in pixels of the interface.
#[derive(Clone, Copy, Debug)]
struct Glyph {
    sheet: u16,
    /// Place on the sheet.
    part: [f32; 4],
    height: f32,
    /// How far the picture reaches above the line that letters stand on.
    ascent: f32,
    /// Way to the next letter.
    advance: f32,
}

/// Where the picture of a letter is.
#[derive(Clone, Copy, Debug)]
pub enum Sheet<'a> {
    /// Among others in a file below `textures/`.
    File(&'a str),
    Own(char, &'a Drawn),
}

/// Number of the sheet of letters that are pictures of their own.
const OWN: u16 = u16::MAX;

pub struct Words {
    /// Code of the language.
    pub code: String,
    unifont: Rc<Unifont>,
    fonts: Vec<(String, HashMap<char, Glyph>)>,
    sheets: Vec<String>,
    language: HashMap<String, String>,
    /// How much of a message may still be worked on. Sentences within sentences can grow without end and show nothing.
    left: Cell<usize>,
}

/// How many letters and parts of a message are looked at.
const WORK: usize = 1 << 18;
/// Longest message that is looked at. Servers may send far more.
const MAX_TEXT: usize = 1 << 16;

impl Words {
    pub fn load(art: &mut Art, unifont: &Rc<Unifont>, code: &str) -> Self {
        // What a language does not say stays English.
        let mut languages = art.every_json("lang/en_us.json");
        if code != "en_us" {
            let file = format!("lang/{code}.json");
            languages.extend(unifont.files.as_ref().and_then(|f| f.json(&file)));
            languages.extend(art.every_json(&file));
        }
        let language = languages.into_iter().filter_map(|l| serde_json::from_value::<HashMap<_, _>>(l).ok()).flatten();
        let mut language: HashMap<String, String> = language.collect();
        for old in art.every_json("lang/deprecated.json") {
            for (from, to) in old["renamed"].as_object().into_iter().flatten() {
                if let Some((text, to)) = language.remove(from).zip(to.as_str()) {
                    language.insert(to.to_owned(), text);
                }
            }
        }
        let unifont = Rc::clone(unifont);
        let mut words =
            Self { code: code.to_owned(), unifont, fonts: Vec::new(), sheets: Vec::new(), language, left: Cell::default() };
        let fonts = art.fonts();
        let own = fonts.keys().filter(|n| *n != "default" && !n.starts_with("include/")).take(usize::from(u8::MAX));
        for name in std::iter::once("default").chain(own.map(String::as_str)) {
            let mut glyphs = HashMap::new();
            for provider in fonts.get(name).into_iter().flatten() {
                words.add(art, &fonts, provider, &mut glyphs, &mut Vec::new());
            }
            words.fonts.push((name.to_owned(), glyphs));
        }
        words
    }

    pub fn unifont(&self) -> &Rc<Unifont> {
        &self.unifont
    }

    /// Adds the letters that are not there yet.
    fn add(
        &mut self,
        art: &mut Art,
        fonts: &BTreeMap<String, Vec<Value>>,
        provider: &Value,
        glyphs: &mut HashMap<char, Glyph>,
        within: &mut Vec<String>,
    ) -> Option<()> {
        // For a setting of Minecraft that Frost does not have.
        if provider["filter"]["uniform"] == true || self.sheets.len() >= usize::from(OWN) {
            return None;
        }
        match crate::facts::local(provider["type"].as_str()?) {
            "bitmap" => {}
            "space" => {
                for (letter, advance) in provider["advances"].as_object()? {
                    let (letter, advance) = (letter.chars().next()?, advance.as_f64()? as f32);
                    glyphs.entry(letter).or_insert(Glyph { sheet: 0, part: [0.0; 4], height: 0.0, ascent: 0.0, advance });
                }
                return Some(());
            }
            "reference" => {
                // Letters that are there already do not change, so a second time would do nothing.
                let id = crate::facts::local(provider["id"].as_str()?);
                if within.iter().any(|w| w == id) || within.len() > 32 {
                    return None;
                }
                within.push(id.to_owned());
                for provider in fonts.get(id)? {
                    self.add(art, fonts, provider, glyphs, within);
                }
                return Some(());
            }
            _ => return None,
        }
        let file = crate::facts::local(provider["file"].as_str()?).trim_end_matches(".png").to_owned();
        let image = Image::decode(&art.file(&format!("textures/{file}.png"))?)?;
        let rows: Vec<Vec<char>> =
            provider["chars"].as_array()?.iter().map(|r| r.as_str().unwrap_or("").chars().collect()).collect();
        let (columns, sheet) = (rows.first()?.len(), self.sheets.len() as u16);
        let (width, height) = (image.width.checked_div(columns)?, image.height / rows.len());
        if width == 0 || height == 0 {
            return None;
        }
        let size = provider["height"].as_f64().unwrap_or(8.0) as f32;
        let ascent = provider["ascent"].as_f64()? as f32;
        let scale = size / height as f32;
        self.sheets.push(file);
        for (y, row) in rows.iter().enumerate() {
            for (x, &letter) in row.iter().enumerate().filter(|(_, c)| **c != '\0') {
                let used = |column: &usize| (0..height).any(|i| image.at(x * width + column, y * height + i)[3] > 0);
                let used = (0..width).rev().find(used).map_or(0, |c| c + 1);
                let part = [(x * width) as f32, (y * height) as f32, used as f32, height as f32];
                let advance = (0.5 + used as f32 * scale).floor() + 1.0;
                glyphs.entry(letter).or_insert(Glyph { sheet, part, height: size, ascent, advance });
            }
        }
        Some(())
    }

    fn glyph(&self, letter: char, font: u8) -> Option<Glyph> {
        let find = |font: usize, letter| self.fonts.get(font)?.1.get(&letter).copied();
        let own = || {
            let width = f32::from(self.unifont.get(letter)?.width);
            // Half as large as it is drawn.
            let advance = (width / 2.0).floor() + 1.0;
            Some(Glyph { sheet: OWN, part: [0.0, 0.0, width, 16.0], height: 8.0, ascent: 7.0, advance })
        };
        find(font.into(), letter).or_else(|| find(0, letter)).or_else(own).or_else(|| find(0, '\u{fffd}'))
    }

    fn advance(&self, letter: char, style: Style) -> f32 {
        let own = self.glyph(letter, style.font).map_or(6.0, |g| g.advance);
        own + f32::from(u8::from(style.bold))
    }

    pub fn width(&self, spans: &[Span]) -> f32 {
        ordered(spans).iter().map(|s| s.text.chars().map(|c| self.advance(c, s.style)).sum::<f32>()).sum()
    }

    /// The piece of a line that starts at `left` which is at `x`.
    pub fn word_at(&self, line: &[Span], left: f32, x: f32) -> Option<Span> {
        let mut end = left;
        let line = ordered(line);
        let mut pieces = line.iter().filter(|_| x >= left);
        let found = pieces.find(|span| {
            end += span.text.chars().map(|c| self.advance(c, span.style)).sum::<f32>();
            x < end
        });
        found.cloned()
    }

    /// Breaks between words where a line gets too long, and at line breaks.
    pub fn wrap(&self, spans: &[Span], width: f32) -> Vec<Vec<Span>> {
        let letters: Vec<(char, &Span)> = spans.iter().flat_map(|s| s.text.chars().map(move |c| (c, s))).collect();
        let mut lines = Vec::new();
        let mut start = 0;
        while start < letters.len() {
            let (mut end, mut used, mut space) = (start, 0.0, None);
            while end < letters.len() && letters[end].0 != '\n' {
                used += self.advance(letters[end].0, letters[end].1.style);
                if used > width && end > start {
                    break;
                }
                if letters[end].0 == ' ' {
                    space = Some(end);
                }
                end += 1;
            }
            let full = end < letters.len() && letters[end].0 != '\n';
            let (end, next) = match space.filter(|_| full) {
                Some(space) => (space, space + 1),
                None => (end, if full { end } else { end + 1 }),
            };
            lines.push(gathered(letters[start..end].iter().copied()));
            start = next;
        }
        lines
    }

    /// Calls `out` for each picture: its corners from the upper left on, the sheet's name with the part of it (`None` for a
    /// plain surface), and the colour.
    pub fn draw(
        &self,
        spans: &[Span],
        color: [u8; 4],
        tick: u64,
        mut out: impl FnMut([[f32; 2]; 4], Option<(Sheet, [f32; 4])>, [u8; 4]),
    ) {
        let mut x = 0.0;
        for span in ordered(spans).iter() {
            let style = span.style;
            let color = style.color.map_or(color, |[r, g, b]| [r, g, b, color[3]]);
            let start = x;
            for (i, letter) in span.text.chars().enumerate() {
                let advance = self.advance(letter, style);
                let mut shown = self.glyph(letter, style.font);
                if shown.is_some_and(|g| g.part[2] == 0.0) {
                    x += advance;
                    continue;
                }
                if style.scrambled {
                    // Any letter of the same width.
                    let from = (i as u32 * 7 + tick as u32 * 13) % 94;
                    let mut same = (0..94).filter_map(|n| self.glyph(char::from_u32(33 + (from + n) % 94)?, style.font));
                    shown = same.find(|g| g.sheet != OWN && shown.is_some_and(|s| s.advance == g.advance)).or(shown);
                }
                let sheet = shown.and_then(|g| match g.sheet {
                    OWN => Some(Sheet::Own(letter, self.unifont.get(letter)?)),
                    sheet => Some(Sheet::File(&self.sheets[usize::from(sheet)])),
                });
                if let Some((glyph, sheet)) = shown.zip(sheet) {
                    let scale = glyph.height / glyph.part[3];
                    let (top, bottom) = (7.0 - glyph.ascent, 7.0 - glyph.ascent + glyph.height);
                    let (left, right) = (x, x + glyph.part[2] * scale);
                    let lean = |y: f32| if style.italic { 1.0 - 0.25 * y } else { 0.0 };
                    let corners = [
                        [left + lean(top), top],
                        [left + lean(bottom), bottom],
                        [right + lean(bottom), bottom],
                        [right + lean(top), top],
                    ];
                    let sheet = Some((sheet, glyph.part));
                    out(corners, sheet, color);
                    if style.bold {
                        out(corners.map(|[x, y]| [x + 1.0, y]), sheet, color);
                    }
                }
                x += advance;
            }
            let mut line = |y: f32| out([[start - 1.0, y], [start - 1.0, y + 1.0], [x, y + 1.0], [x, y]], None, color);
            if style.struck {
                line(3.5);
            }
            if style.underlined {
                line(8.0);
            }
        }
    }

    pub fn translated(&self, key: &str) -> Option<&str> {
        self.language.get(key).map(String::as_str)
    }

    /// The name of something from the language file, or a readable form of its key.
    pub fn say(&self, key: &str) -> String {
        self.translated(key).unwrap_or(key).to_owned()
    }

    /// A sentence with its values.
    pub fn fit(&self, key: &str, values: &[&str]) -> String {
        let (mut out, values) = (Vec::new(), values.iter().map(|v| Nbt::String((*v).to_owned())).collect::<Vec<_>>());
        self.left.set(WORK);
        self.fill(self.translated(key).unwrap_or(key), &values, Style::default(), &mut out, 0);
        out.into_iter().map(|s| s.text).collect()
    }

    pub fn spans(&self, component: &Nbt) -> Vec<Span> {
        self.left.set(WORK);
        let mut out = Vec::new();
        self.add_spans(component, Style::default(), &mut out, 0);
        out
    }

    /// Whether there is enough left for this much work.
    fn spend(&self, work: usize) -> bool {
        let left = self.left.get().checked_sub(work);
        self.left.set(left.unwrap_or(0));
        left.is_some()
    }

    fn add_spans(&self, component: &Nbt, style: Style, out: &mut Vec<Span>, depth: u32) {
        if depth > 32 || out.len() > 4096 || !self.spend(1) {
            return;
        }
        match component {
            Nbt::String(text) => legacy(text, style, out),
            Nbt::Int(number) => legacy(&number.to_string(), style, out),
            Nbt::Float(number) => legacy(&number.to_string(), style, out),
            Nbt::List(parts) => {
                // The first one is the parent of the others.
                let mut style = style;
                let first = out.len();
                for (i, part) in parts.iter().enumerate() {
                    self.add_spans(part, style, out, depth + 1);
                    if i == 0 {
                        style = self.restyled(part, style);
                    }
                }
                if let Some(does) = parts.first().and_then(|p| self.does(p, depth)) {
                    out[first..].iter_mut().filter(|s| s.does.is_none()).for_each(|s| s.does = Some(Rc::clone(&does)));
                }
            }
            Nbt::Compound(_) => {
                let style = self.restyled(component, style);
                let first = out.len();
                if let Some(text) = component.get("text").or(component.get("")) {
                    self.add_spans(text, style, out, depth + 1);
                } else if let Some(key) = component.get("translate").and_then(Nbt::str) {
                    let fallback = component.get("fallback").and_then(Nbt::str).unwrap_or(key);
                    let form = self.language.get(key).map_or(fallback, String::as_str);
                    self.fill(form, component.get("with").map_or(&[][..], Nbt::list), style, out, depth);
                } else if let Some(key) = component.get("keybind").and_then(Nbt::str) {
                    legacy(&self.say(key), style, out);
                } else if let Some(text) = component.get("selector").or(component.get("nbt")) {
                    self.add_spans(text, style, out, depth + 1);
                }
                for part in component.get("extra").map_or(&[][..], Nbt::list) {
                    self.add_spans(part, style, out, depth + 1);
                }
                if let Some(does) = self.does(component, depth) {
                    // What the inner ones do counts more.
                    out[first..].iter_mut().filter(|s| s.does.is_none()).for_each(|s| s.does = Some(Rc::clone(&does)));
                }
            }
            _ => {}
        }
    }

    fn restyled(&self, component: &Nbt, mut style: Style) -> Style {
        if let Some(color) = component.get("color").and_then(Nbt::str) {
            style.color = named_color(color);
        }
        if let Some(font) = component.get("font").and_then(Nbt::str).map(crate::facts::local) {
            style.font = self.fonts.iter().position(|f| f.0 == font).unwrap_or(0) as u8;
        }
        let flag = |key: &str, old| component.get(key).and_then(Nbt::int).map_or(old, |v| v != 0);
        Style {
            bold: flag("bold", style.bold),
            italic: flag("italic", style.italic),
            underlined: flag("underlined", style.underlined),
            struck: flag("strikethrough", style.struck),
            scrambled: flag("obfuscated", style.scrambled),
            ..style
        }
    }

    fn does(&self, component: &Nbt, depth: u32) -> Option<Rc<Does>> {
        let click = component.get("click_event").and_then(|event| Click::read(event.get("action")?.str()?, event));
        let hint = component.get("hover_event").map_or_else(Vec::new, |event| {
            let mut spans = Vec::new();
            match event.get("action").and_then(Nbt::str) {
                Some("show_text") => {
                    self.add_spans(event.get("value").unwrap_or(&Nbt::End), Style::default(), &mut spans, depth + 1)
                }
                Some("show_entity") => {
                    self.add_spans(event.get("name").unwrap_or(&Nbt::End), Style::default(), &mut spans, depth + 1)
                }
                Some("show_item") => {
                    // shortcut: only the kind of the item. Its components come in a form that we do not read.
                    let id = crate::facts::local(event.get("id").and_then(Nbt::str).unwrap_or(""));
                    let keys = [format!("item.minecraft.{id}"), format!("block.minecraft.{id}")];
                    spans = plain(keys.iter().find_map(|k| self.translated(k)).unwrap_or(id));
                }
                _ => {}
            }
            self.wrap(&spans, 240.0)
        });
        (click.is_some() || !hint.is_empty()).then(|| Rc::new(Does { click, hint: Rc::new(hint) }))
    }

    /// Puts the values into a sentence with places such as `%s` and `%2$s`.
    fn fill(&self, form: &str, values: &[Nbt], style: Style, out: &mut Vec<Span>, depth: u32) {
        if !self.spend(form.len()) {
            return;
        }
        let mut rest = form;
        let mut next = 0;
        while let Some(at) = rest.find('%') {
            legacy(&rest[..at], style, out);
            rest = &rest[at + 1..];
            if let Some(after) = rest.strip_prefix('%') {
                legacy("%", style, out);
                rest = after;
                continue;
            }
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let mut which = next;
            if digits > 0 && rest[digits..].starts_with('$') {
                which = rest[..digits].parse::<usize>().unwrap_or(1).saturating_sub(1);
                rest = &rest[digits + 1..];
            } else {
                next += 1;
            }
            let mut letters = rest.chars();
            letters.next();
            rest = letters.as_str();
            if let Some(value) = values.get(which) {
                self.add_spans(value, style, out, depth + 1);
            }
        }
        legacy(rest, style, out);
    }
}

/// Text with the old signs for colours, such as `§a`.
fn legacy(text: &str, base: Style, out: &mut Vec<Span>) {
    let end = text.char_indices().nth(MAX_TEXT).map_or(text.len(), |(i, _)| i);
    let mut style = base;
    let mut pieces = text[..end].split('§');
    let mut add = |text: &str, style| {
        if !text.is_empty() {
            out.push(Span { text: text.to_owned(), style, does: None });
        }
    };
    add(pieces.next().unwrap_or(""), style);
    for piece in pieces {
        let mut letters = piece.chars();
        let code = letters.next().unwrap_or(' ').to_ascii_lowercase();
        match code {
            '0'..='9' | 'a'..='f' => {
                let color = COLORS[code.to_digit(16).unwrap_or(15) as usize].1;
                style = Style { color: Some(split(color)), ..Style::default() };
            }
            'k' => style.scrambled = true,
            'l' => style.bold = true,
            'm' => style.struck = true,
            'n' => style.underlined = true,
            'o' => style.italic = true,
            'r' => style = base,
            _ => {}
        }
        add(letters.as_str(), style);
    }
}

/// The part of a sheet that a letter takes, once the sheet has its place in the atlas.
pub fn part(sheet: Rect, [x, y, width, height]: [f32; 4]) -> Rect {
    sheet.part(x, y, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> Words {
        let glyph = Glyph { sheet: 0, part: [0.0, 0.0, 5.0, 8.0], height: 8.0, ascent: 7.0, advance: 6.0 };
        let language = HashMap::from([("hit".to_owned(), "%2$s was hit by %1$s, 100%%".to_owned())]);
        let space = Glyph { part: [0.0; 4], advance: 4.0, ..glyph };
        let usual = ('!'..='~').map(|c| (c, glyph)).chain([(' ', space)]).collect();
        let wide = HashMap::from([('a', Glyph { advance: 9.0, ..glyph })]);
        let fonts = vec![("default".into(), usual), ("my:wide".into(), wide)];
        Words { code: "en_us".into(), unifont: Rc::default(), fonts, sheets: vec!["a".into()], language, left: Cell::default() }
    }

    fn compound(entries: &[(&str, Nbt)]) -> Nbt {
        Nbt::Compound(entries.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect())
    }

    #[test]
    fn sentences_within_sentences_come_to_an_end() {
        let places = Nbt::String("%1$s".repeat(100));
        let mut message = Nbt::String(String::new());
        for _ in 0..30 {
            message = compound(&[
                ("translate", Nbt::String("none".into())),
                ("fallback", places.clone()),
                ("with", Nbt::List(vec![message])),
            ]);
        }
        assert!(words().spans(&message).is_empty());
    }

    #[test]
    fn sentences_get_their_values_and_colors() {
        let red = compound(&[("text", Nbt::String("Cow".into())), ("color", Nbt::String("red".into()))]);
        let message = compound(&[
            ("translate", Nbt::String("hit".into())),
            ("with", Nbt::List(vec![Nbt::String("Pig".into()), red])),
            ("bold", Nbt::Int(1)),
        ]);
        let spans = words().spans(&message);
        assert_eq!(joined(&spans), "Cow was hit by Pig, 100%");
        assert_eq!(spans[0].style, Style { color: Some([255, 85, 85]), bold: true, ..Style::default() });
        assert!(spans[1..].iter().all(|s| s.style.color.is_none() && s.style.bold));
    }

    #[test]
    fn a_font_of_a_pack_has_its_own_letters() {
        let words = words();
        let text = compound(&[("text", Nbt::String("ab".into())), ("font", Nbt::String("my:wide".into()))]);
        assert_eq!(words.width(&words.spans(&text)), 9.0 + 6.0);
        let unknown = compound(&[("text", Nbt::String("ab".into())), ("font", Nbt::String("no:such".into()))]);
        assert_eq!(words.width(&words.spans(&unknown)), 6.0 + 6.0);
    }

    #[test]
    fn old_signs_change_the_style() {
        let spans = words().spans(&Nbt::String("a§cb§lc§rd§".into()));
        assert_eq!(joined(&spans), "abcd");
        assert_eq!(spans[2].style, Style { color: Some([255, 85, 85]), bold: true, ..Style::default() });
        assert_eq!(spans[3].style, Style::default());
    }

    #[test]
    fn long_lines_break_between_words() {
        let words = words();
        let lines = words.wrap(&plain("one two three\nfourfourfour"), 6.0 * 8.0);
        let lines: Vec<String> = lines.iter().map(|l| joined(l)).collect();
        assert_eq!(lines, ["one two", "three", "fourfour", "four"]);
    }
}
