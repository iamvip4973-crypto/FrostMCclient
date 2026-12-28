//! Dialogs: pages with text, fields and buttons that servers and datapacks describe, and following clicks on words.

use frost_net::{Item, Nbt, send};
use winit::keyboard::KeyCode;

use crate::facts::local;
use crate::game::Game;
use crate::screen::{Line, Press, Screen, inside, plate};
use crate::text::{Click, Span, Words, joined, plain};
use crate::ui::{Ui, WHITE};

/// What Frost says about links that Minecraft knows by number.
const LINKS: [&str; 10] = [
    "report_bug",
    "community_guidelines",
    "support",
    "status",
    "feedback",
    "community",
    "website",
    "forums",
    "news",
    "announcements",
];
const EDGE: f32 = 34.0;
/// Ticks until the player may stop waiting for the server.
const PATIENCE: u64 = 100;

#[derive(Debug)]
enum Kind {
    Text { line: Line, most: usize, rows: Option<usize>, height: f32 },
    Switch { on: bool, words: [String; 2] },
    Choice { options: Vec<(String, Vec<Span>)>, at: usize },
    Range { form: String, from: f64, to: f64, step: Option<f64>, first: f64, value: f64 },
}

#[derive(Debug)]
struct Field {
    key: String,
    width: f32,
    label: Vec<Span>,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Does {
    Nothing,
    Click(Click),
    /// A command with places for the fields.
    Command(String),
    /// All fields, and more data.
    Send(String, Nbt),
}

#[derive(Debug)]
struct Button {
    label: Vec<Span>,
    hint: Vec<Vec<Span>>,
    width: f32,
    does: Does,
}

#[derive(Debug)]
enum Row {
    Space(f32),
    Line(Vec<Span>, f32),
    Item(Box<Item>, Vec<Vec<Span>>),
    Field(usize),
    Buttons(std::ops::Range<usize>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum After {
    Close,
    Stay,
    Wait,
}

#[derive(Debug)]
pub struct Form {
    title: Vec<Span>,
    rows: Vec<Row>,
    fields: Vec<Field>,
    buttons: Vec<Button>,
    /// The first of the buttons that stay at the bottom.
    below: usize,
    /// What Escape does.
    cancel: Option<usize>,
    can_close: bool,
    after: After,
    typing: Option<usize>,
    sliding: Option<usize>,
    /// Rows that are above the screen.
    scroll: usize,
    /// Not on the way to the game any more.
    playing: bool,
    /// Since when the server is to answer.
    waiting: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    Row(usize),
    Field(usize),
    Button(usize),
}

/// One thing may stand without a list around it.
fn many(data: Option<&Nbt>) -> &[Nbt] {
    match data {
        Some(Nbt::List(list)) => list,
        Some(one) => std::slice::from_ref(one),
        None => &[],
    }
}

fn number(value: f64) -> String {
    if value.fract() == 0.0 { format!("{value:.0}") } else { (value as f32).to_string() }
}

impl Field {
    fn new(data: &Nbt, words: &Words) -> Option<Self> {
        let text = |key: &str| data.get(key).and_then(Nbt::str);
        let float = |key: &str| data.get(key).and_then(Nbt::float);
        let whole = |data: &Nbt, key: &str| data.get(key).and_then(Nbt::int);
        let kind = match local(text("type")?) {
            "text" => {
                let lines = data.get("multiline");
                let rows = lines.and_then(|m| whole(m, "max_lines")).map(|n| n.max(1) as usize);
                let height = lines.and_then(|m| whole(m, "height")).map(|h| h.clamp(20, 512) as f32);
                let height =
                    height.or(rows.map(|r| (r.min(8) * 9 + 8) as f32)).unwrap_or(if lines.is_some() { 44.0 } else { 20.0 });
                Kind::Text {
                    line: Line::new(text("initial").unwrap_or("")),
                    most: whole(data, "max_length").unwrap_or(32).clamp(1, 65536) as usize,
                    rows: lines.map(|_| rows.unwrap_or(usize::MAX)),
                    height,
                }
            }
            "boolean" => Kind::Switch {
                on: whole(data, "initial").unwrap_or(0) != 0,
                words: [text("on_false").unwrap_or("false"), text("on_true").unwrap_or("true")].map(str::to_owned),
            },
            "single_option" => {
                let list = many(data.get("options"));
                let option = |o: &Nbt| {
                    let id = o.str().or(o.get("id").and_then(Nbt::str)).unwrap_or("");
                    (id.to_owned(), o.get("display").map_or_else(|| plain(id), |d| words.spans(d)))
                };
                let at = list.iter().position(|o| whole(o, "initial").unwrap_or(0) != 0).unwrap_or(0);
                Kind::Choice { options: Some(list.iter().map(option).collect::<Vec<_>>()).filter(|l| !l.is_empty())?, at }
            }
            "number_range" => {
                let (from, to) = (float("start")?, float("end")?);
                let first = float("initial").unwrap_or((from + to) / 2.0);
                let form = text("label_format").unwrap_or("options.generic_value").to_owned();
                Kind::Range { form, from, to, step: float("step").filter(|s| *s > 0.0), first, value: first }
            }
            _ => return None,
        };
        let shown = data.get("label_visible").and_then(Nbt::int) != Some(0);
        Some(Self {
            key: text("key")?.to_owned(),
            width: float("width").unwrap_or(200.0).clamp(20.0, 1024.0) as f32,
            label: data.get("label").filter(|_| shown).map_or_else(Vec::new, |l| words.spans(l)),
            kind,
        })
    }

    fn height(&self) -> f32 {
        match &self.kind {
            Kind::Text { height, .. } => height + if self.label.is_empty() { 0.0 } else { 12.0 },
            _ => 20.0,
        }
    }

    /// As it stands in a command.
    fn text(&self) -> String {
        match &self.kind {
            Kind::Text { line, .. } => line.text.replace('\\', "\\\\").replace('"', "\\\""),
            Kind::Switch { on, words } => words[usize::from(*on)].clone(),
            Kind::Choice { options, at } => options[*at].0.clone(),
            Kind::Range { value, .. } => number(*value),
        }
    }

    fn data(&self) -> Nbt {
        match &self.kind {
            Kind::Text { line, .. } => Nbt::String(line.text.clone()),
            Kind::Switch { on, .. } => Nbt::Int((*on).into()),
            Kind::Choice { .. } => Nbt::String(self.text()),
            Kind::Range { value, .. } => Nbt::Float(*value),
        }
    }

    /// Puts the handle of a slider at `way`, between 0 and 1.
    fn slide(&mut self, way: f32) {
        if let Kind::Range { from, to, step, first, value, .. } = &mut self.kind {
            let wanted = *from + (*to - *from) * f64::from(way.clamp(0.0, 1.0));
            let stepped = step.map_or(wanted, |s| *first + ((wanted - *first) / s).round() * s);
            *value = stepped.clamp(from.min(*to), to.max(*from));
        }
    }
}

/// Puts the fields into a command with places such as `$(name)`.
fn fill(command: &str, fields: &[Field]) -> String {
    let mut out = String::new();
    let mut rest = command;
    while let Some((before, after)) = rest.split_once("$(") {
        let Some((key, after)) = after.split_once(')') else { break };
        out.push_str(before);
        out.extend(fields.iter().find(|f| f.key == key).map(Field::text));
        rest = after;
    }
    out + rest
}

impl Form {
    fn button(&mut self, data: &Nbt, words: &Words, usual: f32) {
        let does = data.get("action").map_or(Does::Nothing, |action| {
            let text = |key: &str| action.get(key).and_then(Nbt::str).unwrap_or("").to_owned();
            match local(&text("type")) {
                "dynamic/run_command" => Does::Command(text("template")),
                "dynamic/custom" => Does::Send(text("id"), action.get("additions").cloned().unwrap_or(Nbt::End)),
                kind => Click::read(kind, action).map_or(Does::Nothing, Does::Click),
            }
        });
        self.buttons.push(Button {
            label: words.spans(data.get("label").unwrap_or(&Nbt::End)),
            hint: data.get("tooltip").map_or_else(Vec::new, |t| words.wrap(&words.spans(t), 200.0)),
            width: data.get("width").and_then(Nbt::float).map_or(usual, |w| w.clamp(20.0, 1024.0) as f32),
            does,
        });
    }

    fn text(&mut self, text: &Nbt, width: f32, words: &Words) {
        self.rows.extend(words.wrap(&words.spans(text), width).into_iter().map(|l| Row::Line(l, width)));
    }

    fn row_height(&self, row: &Row) -> f32 {
        match row {
            Row::Space(height) => *height,
            Row::Line(..) => 9.0,
            Row::Item(_, lines) => (9.0 * lines.len() as f32).max(16.0),
            Row::Field(i) => self.fields[*i].height() + 6.0,
            Row::Buttons(_) => 24.0,
        }
    }

    /// Everything that is to be seen, from above.
    fn spots(&self, size: [f32; 2]) -> Vec<(Spot, [f32; 4])> {
        let middle = (size[0] / 2.0).floor();
        let mut out = Vec::new();
        let mut line = |buttons: std::ops::Range<usize>, y: f32| {
            let all = &self.buttons[buttons.clone()];
            let width = all.iter().map(|b| b.width + 4.0).sum::<f32>() - 4.0;
            let mut x = (middle - width / 2.0).floor();
            for (i, button) in buttons.zip(all) {
                out.push((Spot::Button(i), [x, y, button.width, 20.0]));
                x += button.width + 4.0;
            }
        };
        line(self.below..self.buttons.len(), size[1] - 27.0);
        let mut y = EDGE;
        let mut rest = Vec::new();
        for (i, row) in self.rows.iter().enumerate().skip(self.scroll) {
            let height = self.row_height(row);
            if y + height > size[1] - EDGE {
                break;
            }
            match row {
                Row::Buttons(buttons) => line(buttons.clone(), y),
                Row::Field(i) => {
                    let field = &self.fields[*i];
                    let label = field.height() - if let Kind::Text { height, .. } = field.kind { height } else { 20.0 };
                    let area = [middle - (field.width / 2.0).floor(), y + label, field.width, field.height() - label];
                    rest.push((Spot::Field(*i), area));
                }
                Row::Line(_, width) => rest.push((Spot::Row(i), [middle - (width / 2.0).floor(), y, *width, height])),
                Row::Space(_) | Row::Item(..) => rest.push((Spot::Row(i), [middle - 100.0, y, 200.0, height])),
            }
            y += height;
        }
        out.extend(rest);
        out
    }

    /// The most rows that may be above the screen.
    fn end(&self, size: [f32; 2]) -> usize {
        let mut room = size[1] - 2.0 * EDGE;
        let fitting = self.rows.iter().rev().take_while(|r| {
            room -= self.row_height(r);
            room >= 0.0
        });
        self.rows.len() - fitting.count()
    }
}

/// Where the player can always leave: a server may show pages without a way out.
pub fn leave_area(size: [f32; 2]) -> [f32; 4] {
    [size[0] - 64.0, 7.0, 58.0, 20.0]
}

fn wait_button(size: [f32; 2]) -> [f32; 4] {
    [(size[0] / 2.0 - 100.0).floor(), (size[1] / 2.0 + 10.0).floor(), 200.0, 20.0]
}

impl Game {
    /// What the server means: a number or name in its registry, or everything about the dialog.
    fn dialog<'a>(&'a self, shown: &'a Nbt) -> Option<&'a Nbt> {
        let all = self.registries.get("dialog").map_or(&[][..], Vec::as_slice);
        match shown {
            Nbt::Int(id) => all.get(usize::try_from(*id).ok()?).map(|d| &d.1),
            Nbt::String(name) => all.iter().find(|d| local(&d.0) == local(name)).map(|d| &d.1),
            Nbt::Compound(_) => Some(shown),
            _ => None,
        }
    }

    pub fn show_dialog(&mut self, shown: &Nbt, playing: bool) {
        if let Some(form) = self.form(shown, playing) {
            self.close_screen();
            self.screen = Screen::Form(Box::new(form));
        }
    }

    fn members(&self, tag: &str) -> Vec<Nbt> {
        let ids = self.tags.get("dialog").and_then(|t| t.get(local(tag)));
        let mut ids: Vec<i64> = ids.into_iter().flatten().map(|i| i64::from(*i)).collect();
        ids.sort_unstable();
        ids.into_iter().map(Nbt::Int).collect()
    }

    /// The dialog for the pause menu, or for the key of quick actions.
    pub fn extra_dialog(&self, pause: bool) -> Option<Nbt> {
        let (tag, all) = if pause { ("pause_screen_additions", "custom_options") } else { ("quick_actions", "quick_actions") };
        match self.members(tag).as_slice() {
            [] if pause && !self.links.is_empty() => Some(Nbt::String("server_links".into())),
            [] => None,
            [one] => Some(one.clone()),
            _ => Some(Nbt::String(all.into())),
        }
    }

    /// What a button that opens the dialog says.
    pub fn dialog_name(&self, shown: &Nbt) -> Option<Vec<Span>> {
        let data = self.dialog(shown)?;
        Some(self.words.spans(data.get("external_title").or(data.get("title"))?))
    }

    fn form(&self, shown: &Nbt, playing: bool) -> Option<Form> {
        let data = self.dialog(shown)?;
        let words = &self.words;
        let whole = |key: &str, usual: i64| data.get(key).and_then(Nbt::int).unwrap_or(usual);
        let mut form = Form {
            title: words.spans(data.get("title")?),
            rows: Vec::new(),
            fields: Vec::new(),
            buttons: Vec::new(),
            below: 0,
            cancel: None,
            can_close: whole("can_close_with_escape", 1) != 0,
            after: match data.get("after_action").and_then(Nbt::str) {
                Some("none") => After::Stay,
                Some("wait_for_response") => After::Wait,
                _ => After::Close,
            },
            typing: None,
            sliding: None,
            scroll: 0,
            playing,
            waiting: None,
        };
        for part in many(data.get("body")) {
            let width = |d: &Nbt| d.get("width").and_then(Nbt::float).unwrap_or(200.0).clamp(20.0, 1024.0) as f32;
            let content = |d: &Nbt| d.get("contents").unwrap_or(&Nbt::End).clone();
            if let Some(item) = part.get("item") {
                // shortcut: only its kind and number. Its components come in a form that we do not read.
                let name = item.str().or(item.get("id").and_then(Nbt::str)).unwrap_or("");
                let count = item.get("count").and_then(Nbt::int).unwrap_or(1) as i32;
                let lines = part.get("description").map_or_else(Vec::new, |d| match d.get("contents") {
                    Some(text) => words.wrap(&words.spans(text), width(d)),
                    None => words.wrap(&words.spans(d), 200.0),
                });
                if let Some(id) = self.facts.id("item", name) {
                    form.rows.push(Row::Item(Box::new(Item { id: id as u16, count, ..Item::default() }), lines));
                }
            } else {
                form.text(&content(part), width(part), words);
            }
            form.rows.push(Row::Space(10.0));
        }
        for field in many(data.get("inputs")).iter().filter_map(|f| Field::new(f, words)) {
            form.rows.push(Row::Field(form.fields.len()));
            form.fields.push(field);
        }
        let kind = local(data.get("type")?.str()?);
        let usual = whole("button_width", 150).clamp(20, 1024) as f32;
        let opens = |label: Nbt, action: &str, key: &str, value: Nbt| {
            let action = vec![("type".to_owned(), Nbt::String(action.into())), (key.to_owned(), value)];
            Nbt::Compound(vec![("label".into(), label), ("action".into(), Nbt::Compound(action))])
        };
        let inner: Vec<Nbt> = match kind {
            "multi_action" => many(data.get("actions")).to_vec(),
            "server_links" => {
                let link = |(label, url): &(Nbt, String)| opens(label.clone(), "open_url", "url", Nbt::String(url.clone()));
                self.links.iter().map(link).collect()
            }
            "dialog_list" => {
                let dialogs = match data.get("dialogs") {
                    Some(Nbt::String(tag)) if tag.starts_with('#') => self.members(&tag[1..]),
                    list => many(list).to_vec(),
                };
                let one = |d: &Nbt| {
                    let about = self.dialog(d)?;
                    let label = about.get("external_title").or(about.get("title"))?.clone();
                    Some(opens(label, "show_dialog", "dialog", d.clone()))
                };
                dialogs.iter().filter_map(one).collect()
            }
            _ => Vec::new(),
        };
        inner.iter().for_each(|b| form.button(b, words, usual));
        form.below = form.buttons.len();
        let columns = whole("columns", 2).clamp(1, 64) as usize;
        for start in (0..form.below).step_by(columns) {
            form.rows.push(Row::Buttons(start..(start + columns).min(form.below)));
        }
        let word =
            |key: &str| Nbt::Compound(vec![("label".into(), Nbt::Compound(vec![("translate".into(), Nbt::String(key.into()))]))]);
        let outer = match kind {
            "notice" => vec![data.get("action").cloned().unwrap_or_else(|| word("gui.ok"))],
            "confirmation" => vec![data.get("yes")?.clone(), data.get("no")?.clone()],
            _ => data.get("exit_action").cloned().into_iter().collect(),
        };
        outer.iter().for_each(|b| form.button(b, words, 150.0));
        form.cancel = form.buttons.len().checked_sub(1).filter(|_| !outer.is_empty());
        Some(form)
    }

    /// Does what a click on a word or button means, except for writing into the chat.
    pub(crate) fn follow(&mut self, click: &Click, playing: bool) {
        match click {
            Click::Open(url) => self.next_screen = Some(Screen::Link(url.clone(), Box::default())),
            Click::Run(command) if playing => self.say(&format!("/{}", command.trim_start_matches('/'))),
            Click::Copy(text) => crate::system::copy(text),
            Click::Show(shown) => self.next_screen = self.form(shown, playing).map(|f| Screen::Form(Box::new(f))),
            Click::Custom(id, data) => self.send(&send::custom_click(playing, id, data)),
            Click::Run(_) | Click::Suggest(_) | Click::Page(_) => {}
        }
    }

    /// `false` if the page closes.
    fn push(&mut self, form: &mut Form, button: usize) -> bool {
        self.chime("ui.button.click", 0.25);
        match form.buttons[button].does.clone() {
            Does::Nothing => {}
            Does::Click(click) => self.follow(&click, form.playing),
            Does::Command(command) => self.follow(&Click::Run(fill(&command, &form.fields)), form.playing),
            Does::Send(id, more) => {
                let mut all = if let Nbt::Compound(all) = more { all } else { Vec::new() };
                for field in &form.fields {
                    all.retain(|(key, _)| *key != field.key);
                    all.push((field.key.clone(), field.data()));
                }
                self.follow(&Click::Custom(id, Nbt::Compound(all)), form.playing);
            }
        }
        if form.after == After::Wait {
            form.waiting = Some(self.ticks);
        }
        form.after != After::Close
    }

    pub(crate) fn press_form(&mut self, press: &Press, form: &mut Form, size: [f32; 2], mouse: [f32; 2]) -> bool {
        if let Some(since) = form.waiting {
            return !(self.ticks >= since + PATIENCE && *press == Press::Down(0) && inside(mouse, wait_button(size)));
        }
        let spots = form.spots(size);
        match press {
            Press::Key(KeyCode::Escape) if form.can_close => return form.cancel.is_some_and(|b| self.push(form, b)),
            Press::Key(KeyCode::Tab) => {
                let typed = |i: &usize| matches!(form.fields[*i].kind, Kind::Text { .. });
                let next = form.typing.map_or(0, |i| i + 1);
                form.typing = (next..form.fields.len()).chain(0..next.min(form.fields.len())).find(typed);
            }
            Press::Wheel(up) if *up > 0.0 => form.scroll = form.scroll.saturating_sub(2),
            Press::Wheel(_) => form.scroll = (form.scroll + 2).min(form.end(size)),
            Press::Down(0) => {
                form.typing = None;
                match spots.iter().find(|(_, area)| inside(mouse, *area)) {
                    Some((Spot::Button(i), _)) => return self.push(form, *i),
                    Some((Spot::Field(i), area)) => match &mut form.fields[*i].kind {
                        Kind::Text { .. } => form.typing = Some(*i),
                        Kind::Switch { on, .. } => *on ^= true,
                        Kind::Choice { options, at } => *at = (*at + 1) % options.len(),
                        Kind::Range { .. } => {
                            form.sliding = Some(*i);
                            form.fields[*i].slide((mouse[0] - area[0] - 4.0) / (area[2] - 8.0));
                        }
                    },
                    Some((Spot::Row(i), area)) => {
                        let click = form.word_at(*i, *area, mouse, &self.words).and_then(|s| s.does?.click.clone());
                        if let Some(click) = click {
                            self.follow(&click, form.playing);
                        }
                    }
                    None => {}
                }
            }
            Press::Up(0) => form.sliding = None,
            Press::Moved => {
                let slid = form.sliding.and_then(|i| Some((i, spots.iter().find(|s| s.0 == Spot::Field(i))?.1)));
                if let Some((i, area)) = slid {
                    form.fields[i].slide((mouse[0] - area[0] - 4.0) / (area[2] - 8.0));
                }
            }
            Press::Text(_) | Press::Key(_) => {
                let Some(field) = form.typing.map(|i| &mut form.fields[i]) else { return true };
                if let Kind::Text { line, most, rows, .. } = &mut field.kind {
                    match press {
                        Press::Text(text) => line.insert(text, *most),
                        Press::Key(KeyCode::Enter | KeyCode::NumpadEnter) => {
                            let breaks = line.text.matches('\n').count();
                            if rows.is_some_and(|r| breaks + 1 < r) && line.text.chars().count() < *most {
                                line.insert_break();
                            }
                        }
                        Press::Key(key) => drop(line.key(*key)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        true
    }
}

impl Form {
    fn word_at(&self, row: usize, area: [f32; 4], mouse: [f32; 2], words: &Words) -> Option<Span> {
        let Row::Line(line, width) = &self.rows[row] else { return None };
        words.word_at(line, area[0] + ((width - words.width(line)) / 2.0).floor(), mouse[0])
    }
}

impl Game {
    pub(crate) fn draw_form(&self, ui: &mut Ui, form: &Form) {
        let size = ui.size;
        ui.fill([0.0, 0.0, size[0], size[1]], [6, 12, 20, 190]);
        let middle = (size[0] / 2.0).floor();
        plate(ui, &plain("Leave"), leave_area(size), true);
        if let Some(since) = form.waiting {
            let title = plain(ui.words.say("gui.waitingForResponse.title"));
            ui.centered(&title, middle, size[1] / 2.0 - 14.0, WHITE);
            let left = (since + PATIENCE).saturating_sub(self.ticks);
            let word = if left > 0 {
                ui.words.say("gui.waitingForResponse.button.inactive").replace("%s", &left.div_ceil(20).to_string())
            } else {
                ui.words.say("gui.back")
            };
            return plate(ui, &plain(word), wait_button(size), left == 0);
        }
        ui.centered(&form.title, middle, 13.0, WHITE);
        ui.fill([0.0, EDGE - 4.0, size[0], 1.0], [52, 78, 104, 255]);
        ui.fill([0.0, size[1] - EDGE + 1.0, size[0], 1.0], [52, 78, 104, 255]);
        let mut hint = Vec::new();
        for (spot, area @ [x, y, width, height]) in form.spots(size) {
            match spot {
                Spot::Button(i) => {
                    plate(ui, &form.buttons[i].label, area, true);
                    if ui.is_over(area) {
                        hint.clone_from(&form.buttons[i].hint);
                    }
                }
                Spot::Field(i) => draw_field(ui, &form.fields[i], area, form.typing == Some(i)),
                Spot::Row(i) => match &form.rows[i] {
                    Row::Line(line, _) => {
                        ui.text(line, x + ((width - ui.words.width(line)) / 2.0).floor(), y, WHITE, true);
                        if ui.is_over(area)
                            && let Some(does) = form.word_at(i, area, ui.mouse, ui.words).and_then(|s| s.does)
                        {
                            hint.clone_from(&does.hint);
                        }
                    }
                    Row::Item(item, lines) => {
                        let wide = lines.iter().map(|l| ui.words.width(l) + 4.0).fold(0.0, f32::max);
                        let left = (middle - (16.0 + wide) / 2.0).floor();
                        ui.item(item, left, y + (height - 16.0) / 2.0);
                        ui.item_marks(item, left, y + (height - 16.0) / 2.0, 0.0);
                        let top = y + ((height - 9.0 * lines.len() as f32) / 2.0).floor();
                        for (i, line) in lines.iter().enumerate() {
                            ui.text(line, left + 20.0, top + 9.0 * i as f32, WHITE, true);
                        }
                        if ui.is_over([left, y, 16.0, height]) {
                            hint = crate::hints::describe(ui, item, self);
                        }
                    }
                    _ => {}
                },
            }
        }
        // How far down the page is.
        let end = form.end(size);
        if end > 0 {
            let room = size[1] - 2.0 * EDGE;
            let tall = (room * (form.rows.len() - end) as f32 / form.rows.len() as f32).max(8.0);
            ui.fill([size[0] - 6.0, EDGE + (room - tall) * form.scroll as f32 / end as f32, 2.0, tall], [143, 214, 255, 255]);
        }
        if !hint.is_empty() {
            ui.tooltip(&hint);
        }
    }
}

fn draw_field(ui: &mut Ui, field: &Field, area @ [x, y, width, height]: [f32; 4], typing: bool) {
    let named = |ui: &Ui, value: Vec<Span>| {
        if field.label.is_empty() {
            return value;
        }
        let mut all = field.label.clone();
        all.extend(plain(": "));
        all.extend(value);
        ui.words.wrap(&all, width - 4.0).into_iter().next().unwrap_or_default()
    };
    match &field.kind {
        Kind::Text { line, rows, .. } => {
            if !field.label.is_empty() {
                ui.text(&field.label, x, y - 11.0, WHITE, true);
            }
            ui.fill(area, if typing { [143, 214, 255, 255] } else { [52, 78, 104, 255] });
            ui.fill([x + 1.0, y + 1.0, width - 2.0, height - 2.0], [10, 16, 26, 255]);
            if rows.is_some() {
                let mark = if typing && (ui.tick / 6).is_multiple_of(2) { "|" } else { "" };
                let (before, after) = line.text.split_at(line.cursor);
                let lines = ui.words.wrap(&plain(format!("{before}{mark}{after}")), width - 8.0);
                let fitting = ((height - 6.0) / 9.0) as usize;
                // What is being written stays in sight.
                let at = ui.words.wrap(&plain(format!("{before}_")), width - 8.0).len();
                for (i, line) in lines.iter().skip(at.saturating_sub(fitting)).take(fitting).enumerate() {
                    ui.text(line, x + 4.0, y + 4.0 + 9.0 * i as f32, WHITE, true);
                }
            } else if typing {
                line.draw(ui, x + 4.0, y + 6.0, width - 8.0, WHITE);
            } else {
                let text = ui.words.wrap(&plain(&line.text), width - 8.0).into_iter().next().unwrap_or_default();
                ui.text(&text, x + 4.0, y + 6.0, WHITE, true);
            }
        }
        Kind::Switch { on, .. } => {
            let state = if *on { "_selected" } else { "" };
            let over = if ui.is_over(area) { "_highlighted" } else { "" };
            ui.sprite(&format!("widget/checkbox{state}{over}"), [x, y + 1.0, 17.0, 17.0]);
            ui.text(&field.label, x + 21.0, y + 6.0, WHITE, true);
        }
        Kind::Choice { options, at } => {
            let words = named(ui, options[*at].1.clone());
            plate(ui, &words, area, true);
        }
        Kind::Range { form, from, to, value, .. } => {
            plate(ui, &[], area, true);
            let way = if to == from { 0.0 } else { ((value - from) / (to - from)) as f32 };
            ui.fill([x + ((width - 8.0) * way).floor(), y, 8.0, height], [84, 140, 176, 255]);
            let label = Nbt::String(joined(&field.label));
            let form = vec![
                ("translate".to_owned(), Nbt::String(form.clone())),
                ("with".to_owned(), Nbt::List(vec![label, Nbt::String(number(*value))])),
            ];
            let words = ui.words.spans(&Nbt::Compound(form));
            ui.centered(&words, x + width / 2.0, y + 6.0, WHITE);
        }
    }
}

/// The links of the server's list, with names for those that have only a number.
pub fn links(list: Vec<(Nbt, String)>) -> Vec<(Nbt, String)> {
    let name = |label: Nbt| match label {
        Nbt::Int(i) => {
            let known = usize::try_from(i).ok().and_then(|i| LINKS.get(i)).unwrap_or(&"website");
            Nbt::Compound(vec![("translate".into(), Nbt::String(format!("known_server_link.{known}")))])
        }
        label => label,
    };
    list.into_iter().map(|(label, url)| (name(label), url)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(key: &str, kind: Kind) -> Field {
        Field { key: key.into(), width: 200.0, label: Vec::new(), kind }
    }

    #[test]
    fn fields_go_into_commands() {
        let line = Line::new(r#"a "b" \"#);
        let mut range =
            field("much", Kind::Range { form: String::new(), from: 0.0, to: 10.0, step: Some(4.0), first: 1.0, value: 1.0 });
        range.slide(0.52);
        assert_eq!(range.text(), "5");
        range.slide(7.0);
        assert_eq!(range.text(), "9", "10 is not one of the steps");
        let fields = [
            field("text", Kind::Text { line, most: 32, rows: None, height: 20.0 }),
            field("on", Kind::Switch { on: true, words: ["no".into(), "yes".into()] }),
            range,
        ];
        assert_eq!(fill("say $(text) $(on) $(much)$(other) $(", &fields), r#"say a \"b\" \\ yes 9 $("#);
        assert_eq!(number(0.1_f32.into()), "0.1");
    }
}
