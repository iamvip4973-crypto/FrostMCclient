//! The parts of the HUD that Frost adds. Each is drawn at the upper left corner of the screen first, which tells how
//! large it is, and then moved to its place.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use frost_render::Stats;

use crate::font::Face;
use crate::game::{Controls, Game};
use crate::input::Input;
use crate::keys::{self, Act};
use crate::menu;
use crate::modules::{MODULES, Modules, Spot};
use crate::system::{self, Usage};
use crate::ui::Ui;

const VALUE: (Face, f32) = (Face::Strong, 15.0);
const NAME: (Face, f32) = (Face::Body, 13.0);
const PALE: [u8; 4] = [156, 170, 177, 255];
const ICE: [u8; 4] = [140, 203, 240, 255];
const DARK: [u8; 3] = [15, 18, 20];

/// How long a frame counts for the frame rate.
const WINDOW: Duration = Duration::from_secs(5);

/// What is measured while playing.
#[derive(Debug)]
pub struct Meter {
    /// End and length of each frame.
    frames: VecDeque<(Instant, Duration)>,
    last_frame: Option<Instant>,
    /// The numbers change twice in a second, so that they can be read.
    shown_at: Option<Instant>,
    /// Frames in a second, milliseconds of one, and frames in a second as fast as the slowest hundredth.
    pub rate: [f32; 3],
    /// Left and right.
    clicks: [VecDeque<Instant>; 2],
    before: Option<(Instant, Usage)>,
    /// Share of the processor, 0 to 1, and bytes of memory.
    pub usage: Option<(f32, u64)>,
    /// What the ticks, the pictures and the waiting took, and the number of frames, since the numbers have changed.
    spent: ([Duration; 3], u32),
    /// The same in milliseconds of a frame.
    parts: [f32; 3],
    /// Frost's Java programs, and the memory of all of them.
    pub java: Vec<u32>,
    /// What the processor had done for each when it was asked last.
    java_before: Vec<(u32, Duration)>,
    java_usage: (f32, u64),
    /// Milliseconds of the graphics card for a frame, and the bytes that Frost has taken of its memory.
    pub graphics: Option<(Option<f32>, Option<u64>)>,
    /// Chunks so far, and in the last second.
    chunks: (u64, f32),
    /// Between the last two times that the numbers changed.
    passed: f32,
    pub joined: Instant,
    pub address: String,
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            frames: VecDeque::new(),
            last_frame: None,
            shown_at: None,
            rate: [0.0; 3],
            clicks: Default::default(),
            before: None,
            usage: None,
            spent: Default::default(),
            parts: [0.0; 3],
            java: Vec::new(),
            java_before: Vec::new(),
            java_usage: (0.0, 0),
            graphics: None,
            chunks: (0, 0.0),
            passed: 0.5,
            joined: Instant::now(),
            address: String::new(),
        }
    }
}

/// Mean rate, mean milliseconds, and rate of the mean of the slowest hundredth.
fn rates(mut frames: Vec<f32>) -> [f32; 3] {
    if frames.is_empty() {
        return [0.0; 3];
    }
    frames.sort_unstable_by(|a, b| b.total_cmp(a));
    let mean = |part: &[f32]| (part.iter().sum::<f32>() / part.len() as f32).max(0.001);
    let all = mean(&frames);
    [1000.0 / all, all, 1000.0 / mean(&frames[..frames.len().div_ceil(100)])]
}

impl Meter {
    /// Tells whether the numbers change now.
    pub fn frame(&mut self, now: Instant) -> bool {
        if let Some(last) = self.last_frame.replace(now) {
            self.frames.push_back((now, now - last));
        }
        while self.frames.front().is_some_and(|f| now - f.0 > WINDOW) {
            self.frames.pop_front();
        }
        if self.shown_at.is_some_and(|at| now - at < Duration::from_millis(500)) {
            return false;
        }
        self.passed = self.shown_at.replace(now).map_or(0.5, |at| (now - at).as_secs_f32());
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f32;
        let (spent, frames) = std::mem::take(&mut self.spent);
        self.parts = spent.map(|s| s.as_secs_f32() * 1000.0 / frames.max(1) as f32);
        self.java_usage = (0.0, 0);
        let before = std::mem::take(&mut self.java_before);
        for &process in &self.java {
            let Some(usage) = system::usage_of(process) else { continue };
            let last = before.iter().find(|b| b.0 == process).map_or(usage.busy, |b| b.1);
            self.java_usage.0 += usage.busy.saturating_sub(last).as_secs_f32() / self.passed / cores;
            self.java_usage.1 += usage.memory;
            self.java_before.push((process, usage.busy));
        }
        let ms = |f: &(Instant, Duration)| f.1.as_secs_f32() * 1000.0;
        // The mean of the last second, but the slowest ones of the whole time.
        let recent = self.frames.iter().filter(|f| now - f.0 <= Duration::from_secs(1)).map(ms).collect();
        let [rate, time, _] = rates(recent);
        self.rate = [rate, time, rates(self.frames.iter().map(ms).collect())[2]];
        if let Some(usage) = system::usage() {
            if let Some((at, before)) = &self.before {
                let share = usage.busy.saturating_sub(before.busy).as_secs_f32() / (now - *at).as_secs_f32().max(0.001);
                self.usage = Some(((share / cores).min(1.0), usage.memory));
            }
            self.before = Some((now, usage));
        }
        true
    }

    /// After the numbers have changed: how many chunks have come since joining.
    pub fn chunks(&mut self, now: u64) {
        self.chunks = (now, now.saturating_sub(self.chunks.0) as f32 / self.passed);
    }

    pub fn ticked(&mut self, time: Duration) {
        self.spent.0[0] += time;
    }

    /// A frame is done: what it took, and how much of that was waiting.
    pub fn drew(&mut self, time: Duration, waited: Duration) {
        self.spent.0[1] += time.saturating_sub(waited);
        self.spent.0[2] += waited;
        self.spent.1 += 1;
    }

    pub fn click(&mut self, right: bool) {
        self.clicks[usize::from(right)].push_back(Instant::now());
    }

    /// In the last second.
    fn cps(&mut self, right: bool) -> usize {
        let clicks = &mut self.clicks[usize::from(right)];
        while clicks.front().is_some_and(|c| c.elapsed() > Duration::from_secs(1)) {
            clicks.pop_front();
        }
        clicks.len()
    }
}

/// Words next to each other, each with its colour. Pale ones are smaller.
type Row = Vec<(String, [u8; 4])>;

fn row(name: &str, value: String, color: [u8; 4]) -> Row {
    let mut row = vec![(value, color)];
    if !name.is_empty() {
        row.insert(0, (name.to_owned(), PALE));
    }
    row
}

fn font(color: [u8; 4]) -> (Face, f32) {
    if color == PALE { NAME } else { VALUE }
}

const EDGE: f32 = 10.0;
const LINE: f32 = 20.0;

fn rows(ui: &mut Ui, rows: &[Row]) -> [f32; 2] {
    let mut widest = 0.0_f32;
    for (i, row) in rows.iter().enumerate() {
        let mut x = EDGE;
        for (text, color) in row {
            ui.label(font(*color), text, [x, 5.0 + LINE * (i as f32 + 0.5)], 0.0, *color);
            x += ui.text_width(font(*color), text) + 6.0;
        }
        widest = widest.max(x - 6.0 + EDGE);
    }
    // Numbers change all the time, the box should not.
    if rows.is_empty() { [0.0; 2] } else { [(widest / 8.0).ceil() * 8.0, LINE * rows.len() as f32 + 10.0] }
}

fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// What the panels show apart from the game itself.
pub struct Sources<'a> {
    pub meter: &'a mut Meter,
    pub input: &'a Input,
    /// Of the last tick.
    pub keys: &'a Controls,
    /// The player is arranging the panels: those with nothing to show are there as well.
    pub arranging: bool,
    pub terrain: Stats,
}

/// Where a panel is in pixels, and which.
pub type Area = (usize, [f32; 4]);

/// The place of something `size` large, in pixels of the screen.
pub fn place(spot: &Spot, size: [f32; 2], screen: [f32; 2], unit: f32) -> [f32; 2] {
    std::array::from_fn(|i| {
        let free = screen[i] - size[i];
        // Always on the screen, also after the window became smaller.
        (free * f32::from(spot.anchor[i]) / 2.0 + spot.shift[i] * unit).min(free).max(0.0).round()
    })
}

/// The spot that means this place. Things near an edge stay there when the window changes.
pub fn spot(at: [f32; 2], size: [f32; 2], screen: [f32; 2], unit: f32, scale: f32) -> Spot {
    let anchor = std::array::from_fn(|i| (((at[i] + size[i] / 2.0) / screen[i] * 3.0) as i32).clamp(0, 2) as u8);
    let shift = std::array::from_fn(|i| (at[i] - (screen[i] - size[i]) * f32::from(anchor[i]) / 2.0) / unit);
    Spot { anchor, shift, scale }
}

/// The nearest height at which nothing else is in the way, further down or further up.
fn beside(at: [f32; 2], size: [f32; 2], others: &[Area], up: bool, gap: f32) -> f32 {
    let mut y = at[1];
    let meets = |y: f32, [ox, oy, ow, oh]: [f32; 4]| at[0] < ox + ow && ox < at[0] + size[0] && y < oy + oh && oy < y + size[1];
    while let Some((_, other)) = others.iter().find(|(_, other)| meets(y, *other)) {
        y = if up { other[1] - gap - size[1] } else { other[1] + other[3] + gap };
    }
    y
}

impl Game {
    /// Draws every panel that is on, and tells where.
    pub fn draw_panels(&self, ui: &mut Ui, sources: &mut Sources) -> Vec<Area> {
        let modules = &self.settings.modules;
        let screen = sources.input.screen_size;
        let unit = menu::scale(screen);
        let (scale, depth) = (ui.scale, ui.depth);
        let mut areas: Vec<Area> = Vec::new();
        for (number, module) in MODULES.iter().enumerate().filter(|(_, m)| modules.on(m.id)) {
            let Some(spot) = modules.spot(module.id) else { continue };
            (ui.scale, ui.depth) = (unit * spot.scale, depth);
            let start = ui.batch.0.len();
            let [r, g, b] = modules.color(module.id);
            let mut size = self.panel(ui, module.id, modules, sources, [r, g, b, 255]);
            if size[0] <= 0.0 {
                if !sources.arranging {
                    continue;
                }
                size = rows(ui, &[row("", module.name.into(), PALE)]);
            }
            let size = size.map(|v| (v * ui.scale).round());
            let end = ui.batch.0.len();
            let background = (modules.value(module.id, "background") * 255.0) as u8;
            if background > 0 && module.id != "keystrokes" {
                let [r, g, b] = DARK;
                ui.batch.fill([0.0, 0.0, size[0], size[1]], depth, [r, g, b, background]);
                let added = ui.batch.0.len() - end;
                ui.batch.0[start..].rotate_right(added);
            }
            let mut at = place(&spot, size, screen.map(|s| s as f32), unit);
            if !modules.is_moved(module.id) {
                at[1] = beside(at, size, &areas, spot.anchor[1] == 2, (6.0 * unit).round());
            }
            for point in &mut ui.batch.0[start..] {
                point.position.x += at[0];
                point.position.y += at[1];
            }
            areas.push((number, [at[0], at[1], size[0], size[1]]));
        }
        (ui.scale, ui.depth) = (scale, depth);
        ui.above();
        ui.above();
        areas
    }

    /// Draws one at the corner and gives its size, nothing if there is nothing to show.
    fn panel(&self, ui: &mut Ui, id: &str, modules: &Modules, sources: &mut Sources, color: [u8; 4]) -> [f32; 2] {
        let has = |knob: &str| modules.value(id, knob) > 0.5;
        let meter = &mut *sources.meter;
        let body = &self.player.body;
        let lines: Vec<Row> = match id {
            "fps" => {
                let [rate, time, low] = meter.rate;
                let mut out = vec![vec![(format!("{rate:.0}"), color), ("FPS".into(), PALE)]];
                if has("time") {
                    out.push(vec![(format!("{time:.1}"), color), ("ms".into(), PALE)]);
                }
                if has("low") {
                    out.push(vec![(format!("{low:.0}"), color), ("1% low".into(), PALE)]);
                }
                out
            }
            "coordinates" => {
                let p = body.position;
                let mut out = vec![vec![
                    ("X".into(), PALE),
                    (format!("{:.1}", p.x), color),
                    ("Y".into(), PALE),
                    (format!("{:.1}", p.y), color),
                    ("Z".into(), PALE),
                    (format!("{:.1}", p.z), color),
                ]];
                if has("other") && !self.spawn.dimension.ends_with("the_end") {
                    let nether = self.spawn.dimension.ends_with("the_nether");
                    let (name, factor) = if nether { ("Overworld", 8.0) } else { ("Nether", 0.125) };
                    out.push(row(name, format!("{:.0}  {:.0}", p.x * factor, p.z * factor), color));
                }
                if has("facing") {
                    let turn = (self.player.yaw / 45.0).round().rem_euclid(8.0) as usize % 8;
                    let name = ["South", "Southwest", "West", "Northwest", "North", "Northeast", "East", "Southeast"][turn];
                    let along = ["+Z", "-X +Z", "-X", "-X -Z", "-Z", "+X -Z", "+X", "+X +Z"][turn];
                    out.push(vec![(name.into(), color), (along.into(), PALE)]);
                }
                if has("biome")
                    && let Some((name, _)) = self.biome_at(self.eyes(1.0)).and_then(|b| self.registry("worldgen/biome").get(b))
                {
                    let shown = ui.words.say(&if name.contains(':') {
                        format!("biome.{}", name.replace(':', "."))
                    } else {
                        format!("biome.minecraft.{name}")
                    });
                    out.push(row("Biome", shown, color));
                }
                out
            }
            "cps" => {
                let left = meter.cps(false).to_string();
                let shown = if has("right") { format!("{left} | {}", meter.cps(true)) } else { left };
                vec![vec![(shown, color), ("CPS".into(), PALE)]]
            }
            "ping" => {
                let own = self.players.values().find(|p| p.name.as_deref() == Some(self.own_name()));
                let ping = own.and_then(|p| p.latency).filter(|l| *l >= 0);
                vec![vec![(ping.map_or("n/a".into(), |p| p.to_string()), color), ("ms".into(), PALE)]]
            }
            "clock" => {
                let [_, _, _, hour, minute, second] = system::now();
                let (shown, half) = match (has("half"), hour) {
                    (false, _) => (hour, ""),
                    (true, h) => ((h + 11) % 12 + 1, if h < 12 { "am" } else { "pm" }),
                };
                let seconds = if has("seconds") { format!(":{second:02}") } else { String::new() };
                let mut line = vec![(format!("{shown}:{minute:02}{seconds}"), color)];
                if !half.is_empty() {
                    line.push((half.into(), PALE));
                }
                vec![line]
            }
            "world_time" => {
                let minutes = (self.clock.rem_euclid(24000) * 1440 / 24000 + 360) % 1440;
                let day = (self.clock.div_euclid(24000) + 1).to_string();
                vec![vec![("Day".into(), PALE), (day, color), (format!("{:02}:{:02}", minutes / 60, minutes % 60), color)]]
            }
            "speed" => {
                let way = body.position - self.player.before.0;
                vec![vec![(format!("{:.1}", way.x.hypot(way.z) * 20.0), color), ("blocks/s".into(), PALE)]]
            }
            "target" => match self.target {
                Some(target) => {
                    let block = self.look.table.block(self.map.block(target.block).unwrap_or(0));
                    let name = crate::facts::local(&block.name);
                    let mut out = vec![row("", ui.words.say(&format!("block.minecraft.{name}")), color)];
                    if has("place") {
                        let [x, y, z] = target.block;
                        out.push(vec![(format!("{x} {y} {z}"), PALE)]);
                    }
                    out
                }
                None => Vec::new(),
            },
            "server" => {
                let mut out = vec![row("", meter.address.clone(), color)];
                if has("since") {
                    out.push(row("Since", clock(meter.joined.elapsed().as_secs()), color));
                }
                out
            }
            "performance" => {
                let (processor, memory) = match meter.usage {
                    Some((share, memory)) => (format!("{:.0}%", share * 100.0), format!("{} MB", memory >> 20)),
                    None => ("n/a".into(), "n/a".into()),
                };
                vec![row("Processor", processor, color), row("Memory", memory, color)]
            }
            "pulse" => return self.pulse(ui, modules, sources, color),
            "toggle_sprint" if self.toggles[0] && has("show") => vec![row("", "Sprinting".into(), color)],
            "toggle_sneak" if self.toggles[1] && has("show") => vec![row("", "Sneaking".into(), color)],
            "keystrokes" => return self.keystrokes(ui, modules, sources, color),
            "armor" => return self.worn(ui, modules, color),
            "effects" => return self.lasting(ui, color),
            "compass" => return self.compass(ui, color),
            _ => Vec::new(),
        };
        rows(ui, &lines)
    }

    /// A bar for each of the last frames, and below it where the time goes.
    fn pulse(&self, ui: &mut Ui, modules: &Modules, sources: &Sources, color: [u8; 4]) -> [f32; 2] {
        const BARS: usize = 120;
        const HEIGHT: f32 = 48.0;
        /// Milliseconds at the upper edge.
        const MOST: f32 = 50.0;
        let has = |knob: &str| modules.value("pulse", knob) > 0.5;
        let meter = &sources.meter;
        let [_, usual, low] = meter.rate;
        let first = meter.frames.len().saturating_sub(BARS);
        for (i, (_, time)) in meter.frames.iter().skip(first).enumerate() {
            let time = time.as_secs_f32() * 1000.0;
            let tall = (time / MOST).min(1.0) * HEIGHT;
            // What can be felt: far longer than those around it.
            let tone = match time / usual.max(4.0) {
                r if r > 3.0 => [242, 133, 124, 255],
                r if r > 1.7 => [233, 189, 107, 255],
                _ => ICE,
            };
            ui.fill([EDGE + 2.0 * i as f32, 8.0 + HEIGHT - tall, 2.0, tall], tone);
        }
        let ms = |v: f32| format!("{v:.1} ms");
        let mut lines =
            vec![vec![("Frame".into(), PALE), (ms(usual), color), ("1% low".into(), PALE), (format!("{low:.0}"), color)]];
        if has("parts") {
            let names = ["Ticks", "Picture", "Waiting for the graphics"];
            lines.extend(names.iter().zip(meter.parts).map(|(name, part)| row(name, ms(part), color)));
        }
        let megabytes = |v: u64| format!("{} MB", v >> 20);
        if let Some((time, memory)) = meter.graphics.filter(|_| has("graphics")) {
            lines.push(row("Graphics card", time.map_or("n/a".into(), ms), color));
            lines.push(row("Its memory for Frost", memory.map_or("n/a".into(), megabytes), color));
        }
        let shares = |(share, memory): (f32, u64)| format!("{:.0}%  {}", share * 100.0, megabytes(memory));
        if has("frost") {
            lines.push(row("Frost", meter.usage.map_or("n/a".into(), shares), color));
        }
        if has("world") {
            let t = &sources.terrain;
            lines.push(row("Chunks", format!("{}, {:.0} new/s", self.map.len(), meter.chunks.1), color));
            lines.push(row("Sections drawn", format!("{} of {}", t.drawn, t.sections), color));
            lines.push(row("Faces drawn", t.quads.to_string(), color));
            lines.push(row("Being built", t.waiting.to_string(), color));
            lines.push(row("Its graphics memory", megabytes(t.memory), color));
        }
        if has("server") {
            lines.push(row("Server", self.pace().map_or("n/a".into(), |p| format!("{p:.1} ticks/s")), color));
        }
        if has("java") && !meter.java.is_empty() {
            lines.push(row("Java", shares(meter.java_usage), color));
        }
        let start = ui.batch.0.len();
        let [width, height] = rows(ui, &lines);
        let below = HEIGHT + 6.0;
        ui.batch.0[start..].iter_mut().for_each(|p| p.position.y += below * ui.scale);
        [width.max(2.0 * BARS as f32 + 2.0 * EDGE), height + below]
    }

    fn keystrokes(&self, ui: &mut Ui, modules: &Modules, sources: &mut Sources, color: [u8; 4]) -> [f32; 2] {
        const KEY: f32 = 38.0;
        const STEP: f32 = 42.0;
        const WIDE: f32 = STEP * 3.0 - 4.0;
        let k = sources.keys;
        let binds = &self.settings.keys;
        let held = |act| binds.of(act).is_some_and(|b| sources.input.down.contains(&b));
        let strength = (modules.value("keystrokes", "background") * 255.0) as u8;
        let key = |ui: &mut Ui, [x, y, width, height]: [f32; 4], text: &str, small: &str, down: bool| {
            let [r, g, b] = DARK;
            ui.fill([x, y, width, height], if down { ICE } else { [r, g, b, strength] });
            let front = if down { [6, 28, 43, 255] } else { color };
            let middle = [x + width / 2.0, y + height / 2.0];
            if small.is_empty() {
                let text = ui.fitted(VALUE, text, width - 4.0);
                ui.label(VALUE, &text, middle, 0.5, front);
            } else {
                ui.label(VALUE, text, [middle[0], middle[1] - 6.0], 0.5, front);
                ui.label((Face::Body, 11.0), small, [middle[0], middle[1] + 9.0], 0.5, if down { front } else { PALE });
            }
        };
        let name = |act| keys::name(binds.of(act));
        key(ui, [STEP, 0.0, KEY, KEY], &name(Act::Forward), "", held(Act::Forward) || k.forward > 0.0);
        key(ui, [0.0, STEP, KEY, KEY], &name(Act::Left), "", held(Act::Left) || k.left > 0.0);
        key(ui, [STEP, STEP, KEY, KEY], &name(Act::Back), "", held(Act::Back) || k.forward < 0.0);
        key(ui, [2.0 * STEP, STEP, KEY, KEY], &name(Act::Right), "", held(Act::Right) || k.left < 0.0);
        let mut y = 2.0 * STEP;
        if modules.value("keystrokes", "mouse") > 0.5 {
            let half = (WIDE - 4.0) / 2.0;
            let clicks = [false, true].map(|right| format!("{} CPS", sources.meter.cps(right)));
            key(ui, [0.0, y, half, KEY], "LMB", &clicks[0], held(Act::Attack) || k.attack);
            key(ui, [half + 4.0, y, half, KEY], "RMB", &clicks[1], held(Act::Use) || k.use_item);
            y += STEP;
        }
        if modules.value("keystrokes", "jump") > 0.5 {
            key(ui, [0.0, y, WIDE, 22.0], &name(Act::Jump), "", held(Act::Jump) || k.jump);
            y += 26.0;
        }
        [WIDE, y - 4.0]
    }

    /// Armour from head to feet, then what is in the hands.
    fn worn(&self, ui: &mut Ui, modules: &Modules, color: [u8; 4]) -> [f32; 2] {
        const STEP: f32 = 30.0;
        let worn = &self.me.equipment;
        let hands = modules.value("armor", "held") > 0.5;
        let items: Vec<_> = [5, 4, 3, 2, 0, 1].iter().take(if hands { 6 } else { 4 }).filter_map(|i| worn[*i].as_ref()).collect();
        // Items are drawn for whole pixels.
        let scale = ui.scale;
        let zoom = (scale * 1.5).round().max(1.0);
        for (i, item) in items.iter().enumerate() {
            ui.scale = zoom;
            ui.item(item, (6.0 * scale / zoom).round(), ((4.0 + STEP * i as f32) * scale / zoom).round());
            ui.scale = scale;
        }
        ui.above();
        let mut width = 0.0_f32;
        for (i, item) in items.iter().enumerate() {
            let most = item.component("max_damage").and_then(frost_net::Nbt::int);
            let most = most.or_else(|| self.facts.component(item, "max_damage").as_i64()).unwrap_or(0);
            let left = most - item.component("damage").and_then(frost_net::Nbt::int).unwrap_or(0);
            let part = left as f32 / most.max(1) as f32;
            let text = match (most > 0, modules.value("armor", "wear") as u8) {
                (true, 0) => left.to_string(),
                (true, 1) => format!("{:.0}%", part * 100.0),
                (false, _) if item.count > 1 => item.count.to_string(),
                _ => continue,
            };
            let tone = match part {
                _ if most <= 0 => color,
                p if p < 0.1 => [242, 133, 124, 255],
                p if p < 0.25 => [233, 189, 107, 255],
                _ => color,
            };
            ui.label(VALUE, &text, [38.0, 4.0 + STEP * i as f32 + 12.0], 0.0, tone);
            width = width.max(ui.text_width(VALUE, &text) + 6.0);
        }
        if items.is_empty() { [0.0; 2] } else { [36.0 + (width / 8.0).ceil() * 8.0, 2.0 + STEP * items.len() as f32] }
    }

    fn lasting(&self, ui: &mut Ui, color: [u8; 4]) -> [f32; 2] {
        const STEP: f32 = 32.0;
        let effects = self.lasting_effects();
        let mut width = 0.0_f32;
        for (i, (name, strength, left)) in effects.iter().enumerate() {
            let y = 6.0 + STEP * i as f32;
            if let Some(picture) = ui.art.texture(ui.atlas, &format!("mob_effect/{name}")) {
                ui.picture([8.0, y + 2.0, 24.0, 24.0], picture, [255; 4]);
            }
            let mut text = ui.words.say(&format!("effect.minecraft.{name}"));
            if *strength > 0 {
                let level = format!("potion.potency.{strength}");
                text = format!("{text} {}", ui.words.translated(&level).map_or((strength + 1).to_string(), str::to_owned));
            }
            ui.label(VALUE, &text, [40.0, y + 7.0], 0.0, color);
            let time = left.map_or("No end".into(), |ticks| clock(ticks / 20));
            // The last seconds are worth a look.
            let tone = if left.is_some_and(|t| t < 200) { [233, 189, 107, 255] } else { PALE };
            ui.label(NAME, &time, [40.0, y + 22.0], 0.0, tone);
            width = width.max(ui.text_width(VALUE, &text)).max(ui.text_width(NAME, &time));
        }
        if effects.is_empty() { [0.0; 2] } else { [50.0 + width, 8.0 + STEP * effects.len() as f32] }
    }

    fn compass(&self, ui: &mut Ui, [r, g, b, _]: [u8; 4]) -> [f32; 2] {
        const WIDTH: f32 = 300.0;
        /// Degrees from the middle to the edge.
        const HALF: f32 = 90.0;
        const NAMES: [&str; 8] = ["S", "SW", "W", "NW", "N", "NE", "E", "SE"];
        for step in 0..24 {
            let away = (step as f32 * 15.0 - self.player.yaw + 180.0).rem_euclid(360.0) - 180.0;
            if away.abs() >= HALF - 4.0 {
                continue;
            }
            let x = WIDTH / 2.0 + away / HALF * WIDTH / 2.0;
            // Fades towards the ends.
            let alpha = (255.0 * (1.0 - (away / HALF).powi(4))) as u8;
            if step % 3 == 0 {
                let main = step % 6 == 0;
                let font = if main { (Face::Display, 18.0) } else { NAME };
                ui.label(font, NAMES[step / 3], [x, 15.0], 0.5, if main { [r, g, b, alpha] } else { [156, 170, 177, alpha] });
            } else {
                ui.fill([x - 0.5, 11.0, 1.0, 8.0], [156, 170, 177, alpha / 2]);
            }
        }
        ui.fill([WIDTH / 2.0 - 1.0, 26.0, 2.0, 6.0], ICE);
        [WIDTH, 32.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slowest_hundredth_and_mean() {
        let mut frames = vec![10.0; 198];
        frames.extend([50.0, 150.0]);
        let [rate, time, low] = rates(frames);
        assert!((time - 10.9).abs() < 0.001 && (rate - 1000.0 / 10.9).abs() < 0.01);
        assert!((low - 10.0).abs() < 0.001);
        assert_eq!(rates(Vec::new()), [0.0; 3]);
    }

    #[test]
    fn panels_do_not_cover_each_other() {
        let others = [(0, [12.0, 12.0, 100.0, 30.0]), (1, [12.0, 48.0, 50.0, 30.0]), (2, [400.0, 12.0, 50.0, 30.0])];
        assert_eq!(beside([12.0, 12.0], [40.0, 30.0], &others, false, 6.0), 84.0);
        assert_eq!(beside([80.0, 12.0], [40.0, 30.0], &others, false, 6.0), 48.0);
        assert_eq!(beside([12.0, 60.0], [40.0, 30.0], &others, true, 6.0), -24.0);
    }

    #[test]
    fn panels_keep_their_place_and_stay_on_the_screen() {
        let (size, screen) = ([200.0, 40.0], [1920.0, 1080.0]);
        for at in [[12.0, 12.0], [860.0, 500.0], [1700.0, 1030.0]] {
            let spot = spot(at, size, screen, 1.5, 1.0);
            assert_eq!(place(&spot, size, screen, 1.5), at);
        }
        let right = spot([1700.0, 1030.0], size, screen, 1.5, 1.0);
        assert_eq!(place(&right, size, [1280.0, 720.0], 1.5), [1060.0, 670.0]);
        let middle = spot([1100.0, 500.0], size, screen, 1.5, 1.0);
        assert_eq!(place(&middle, size, [300.0, 200.0], 1.5)[0], 100.0);
    }
}
