//! Shader packs: which one is on, and what the player sets in it.

use frost_shaders::{Entry, Properties, ShaderPack};

use super::*;
use crate::shaders;

/// What a click does here.
#[derive(Clone, Debug, PartialEq)]
pub enum Wear {
    List,
    Folder,
    /// By place in the list, or none.
    On(Option<usize>),
    /// A page of the pack's settings.
    Settings(String),
    /// Another value for one of them.
    Turn(String, isize),
    Profile(isize),
    Reset,
    /// Turns the pack on that has just come.
    Fresh,
    /// Shows what was changed.
    Now,
    /// Looks for settings that suit this computer, or puts the old ones back.
    Light,
    /// Uses a slow pack as it is.
    Heavy,
    /// Ends the search of light mode.
    Stop,
}

/// What the page of light mode says.
#[derive(Clone, Debug, PartialEq)]
pub enum Lighter {
    /// A pack is slow, with so many frames in a second.
    Heavy(f32),
    Trying(String),
    /// What it was and what it is, in frames in a second, and the settings.
    Done([f32; 2], String),
}

#[derive(Default)]
pub struct Looks {
    pub names: Vec<String>,
    on: Option<String>,
    /// Light mode is on.
    light: bool,
    /// What is seen is not yet what was chosen.
    pub changed: bool,
    /// What the graphics driver says about the one that is on.
    pub problems: Vec<String>,
    /// The one whose settings are shown, and its words for them.
    open: Option<(String, ShaderPack, Properties)>,
}

impl Looks {
    /// Reads the folder again.
    pub fn look(&mut self, folder: &std::path::Path) {
        self.names = shaders::list(folder);
        self.on = shaders::worn(folder).map(|w| w.name);
        self.light = shaders::light(folder).is_some_and(|l| Some(l.name) == self.on);
    }
}

impl Menu {
    /// Puts the settings from before light mode back.
    fn end_light(&mut self, settings: &mut Settings) -> Result<(), String> {
        let Some(light) = shaders::light(&self.folder) else { return Ok(()) };
        if shaders::list(&self.folder).contains(&light.name) {
            shaders::keep_choices(&self.folder, &light.name, &light.choices)?;
        }
        shaders::keep_light(&self.folder, None)?;
        settings.shader_resolution = light.resolution;
        self.keep(settings);
        Ok(())
    }

    /// Another pack, or none. Light mode was for the old one.
    fn put_on(&mut self, name: Option<&str>, settings: &mut Settings) -> Result<(), String> {
        if name.is_some() && shaders::light(&self.folder).is_some_and(|l| Some(l.name.as_str()) != name) {
            self.end_light(settings)?;
        }
        shaders::wear(&self.folder, name)
    }

    pub(super) fn wear(&mut self, what: Wear, settings: &mut Settings) -> Order {
        self.error = None;
        match what {
            Wear::List => self.open(Page::ShaderPacks),
            Wear::Folder => self.error = shaders::open_folder(&self.folder).err(),
            Wear::On(at) => {
                let name = at.and_then(|i| self.looks.names.get(i));
                self.error = self.put_on(name.cloned().as_deref(), settings).err();
                self.looks.problems.clear();
                self.looks.look(&self.folder);
                self.looks.changed = true;
                return Order::Changed;
            }
            Wear::Fresh => {
                let name = self.shop.fresh.take();
                self.error = self.put_on(name.as_deref(), settings).err();
                self.shop.said = None;
                self.looks.look(&self.folder);
                return Order::Dress;
            }
            Wear::Now => return Order::Dress,
            Wear::Light if self.looks.light => {
                self.error = self.end_light(settings).err();
                self.looks.look(&self.folder);
                if matches!(self.pages.last(), Some(Page::Light(_))) {
                    self.back();
                }
                return Order::Dress;
            }
            Wear::Light => return Order::Light(true),
            Wear::Stop => return Order::Light(false),
            Wear::Heavy => {
                self.error = self.looks.on.clone().and_then(|n| shaders::keep_heavy(&self.folder, n).err());
                self.back();
            }
            Wear::Settings(screen) => {
                if screen.is_empty() {
                    let Some(name) = self.looks.on.clone() else { return Order::Click };
                    match shaders::open(&self.folder, &name) {
                        Ok(pack) => self.looks.open = Some((name, pack, Properties::default())),
                        Err(reason) => {
                            self.error = Some(reason);
                            return Order::Click;
                        }
                    }
                }
                self.open(Page::ShaderSettings(screen));
            }
            Wear::Turn(..) | Wear::Profile(_) | Wear::Reset => {
                let Some((name, pack, _)) = &mut self.looks.open else { return Order::Click };
                match what {
                    Wear::Turn(choice, by) => pack.turn(&choice, by),
                    Wear::Profile(by) => pack.turn_profile(by),
                    _ => pack.choose(""),
                }
                self.error = shaders::keep_choices(&self.folder, name, &pack.written()).err();
                self.looks.changed = true;
            }
        }
        Order::Click
    }

    /// The page of light mode, small enough to see the world behind it. `looks` has to be up to date.
    pub fn show_light(&mut self, what: Lighter) {
        self.looks.look(&self.folder);
        self.show(Page::Light(what));
    }

    pub(super) fn draw_light(&mut self, ui: &mut Ui, what: &Lighter) {
        let [x, y, width, height] = [(ui.size[0] - 560.0) / 2.0, 60.0, 560.0, 150.0];
        ui.block([x, y, width, height], color(BACKGROUND, 240));
        ui.outline([x, y, width, height], LINE);
        ui.block([x, y, 3.0, height], ICE);
        let (left, row) = (x + 24.0, y + 96.0);
        let (title, line) = match what {
            Lighter::Heavy(rate) => (
                "This shader is a lot for your PC".to_owned(),
                format!("It runs at {rate:.0} frames a second. Light mode finds faster settings for it."),
            ),
            Lighter::Trying(doing) => ("Finding the best settings for your PC".to_owned(), doing.clone()),
            Lighter::Done([before, after], how) => (format!("From {before:.0} to {after:.0} frames a second"), how.clone()),
        };
        ui.label((Face::Strong, 20.0), &title, [left, y + 30.0], 0.0, TEXT);
        ui.label(NORMAL, &ui.fitted(NORMAL, &line, width - 48.0), [left, y + 62.0], 0.0, MUTED);
        match what {
            Lighter::Heavy(_) => {
                self.button(ui, [left, row, 190.0, 36.0], "Turn on light mode", Do::Shaders(Wear::Light), true);
                self.button(ui, [left + 202.0, row, 220.0, 36.0], "Continue without it", Do::Shaders(Wear::Heavy), false);
            }
            Lighter::Trying(_) => {
                self.button(ui, [left, row, 120.0, 36.0], "Cancel", Do::Shaders(Wear::Stop), false);
            }
            Lighter::Done(..) => {
                self.button(ui, [left, row, 120.0, 36.0], "Play", Do::Back, true);
                if self.looks.light {
                    let back = Do::Shaders(Wear::Light);
                    self.button(ui, [left + 132.0, row, 220.0, 36.0], "Put my settings back", back, false);
                }
            }
        }
    }

    pub(super) fn draw_shader_packs(&mut self, ui: &mut Ui, playing: bool) {
        let [left, width] = self.sheet(ui, "Shaders", playing);
        self.goods_buttons(ui, left + width, Goods::Shader, "Find shaders", Do::Shaders(Wear::Folder));
        let line = "Packs made for OptiFine and Iris. They need a strong graphics card. Go back to see them.";
        ui.label(SMALL, line, [left, 114.0], 0.0, MUTED);
        self.shader_rows(ui, [left, width], 136.0);
    }

    pub(super) fn shader_rows(&mut self, ui: &mut Ui, [left, width]: [f32; 2], top: f32) {
        if self.looks.names.is_empty() {
            let text = "No shader packs yet. Find some, or put their files into the folder.";
            ui.label(NORMAL, text, [left, top + 22.0], 0.0, MUTED);
            return;
        }
        let names = std::mem::take(&mut self.looks.names);
        let bottom = ui.size[1] - 44.0;
        for (i, y) in self.visible(ui, &vec![76.0; names.len()], [left + width + 12.0, top, bottom]) {
            let on = self.looks.on.as_ref() == Some(&names[i]);
            ui.block([left, y, width, 68.0], if on { RAISED } else { PANEL });
            if on {
                ui.block([left, y, 3.0, 68.0], ICE);
            }
            let name = names[i].trim_end_matches(".zip");
            let room = width - if on { 440.0 } else { 330.0 };
            let name = ui.fitted((Face::Strong, 17.0), name, room);
            let problems = if on { &self.looks.problems[..] } else { &[] };
            let middle = y + 34.0;
            let above = if problems.is_empty() { middle } else { y + 22.0 };
            ui.label((Face::Strong, 17.0), &name, [left + 20.0, above], 0.0, TEXT);
            if let Some(first) = problems.first() {
                let parts = if problems.len() == 1 { "One part does" } else { "Some parts do" };
                let first = first.lines().next().unwrap_or_default();
                let text = ui.fitted(SMALL, &format!("{parts} not work here: {first}"), room);
                ui.label(SMALL, &text, [left + 20.0, y + 46.0], 0.0, WARNING);
            }
            let right = left + width - 16.0;
            self.remove_button(ui, Goods::Shader, i, [right, middle]);
            self.switch(ui, on, Do::Shaders(Wear::On((!on).then_some(i))), [right - 88.0, middle]);
            if on {
                let what = Do::Shaders(Wear::Settings(String::new()));
                self.button(ui, [right - 272.0, y + 18.0, 90.0, 32.0], "Settings", what, false);
                let area = [right - 380.0, y + 18.0, 100.0, 32.0];
                self.button(ui, area, "Light mode", Do::Shaders(Wear::Light), self.looks.light);
            }
        }
        self.looks.names = names;
    }

    /// A value between two arrows.
    fn turner(&mut self, ui: &mut Ui, [right, middle]: [f32; 2], text: &str, turn: impl Fn(isize) -> Do) {
        self.button(ui, [right - 262.0, middle - 16.0, 32.0, 32.0], "<", turn(-1), false);
        self.button(ui, [right - 32.0, middle - 16.0, 32.0, 32.0], ">", turn(1), false);
        let text = ui.fitted(STRONG, text, 186.0);
        ui.label(STRONG, &text, [right - 131.0, middle], 0.5, ICE);
    }

    pub(super) fn draw_shader_settings(&mut self, ui: &mut Ui, settings: &Settings, screen: &str, playing: bool) {
        let Some((name, pack, mut words)) = self.looks.open.take() else { return };
        if words.0.is_empty() {
            words = pack.words(&settings.language);
        }
        let say = |key: String, usual: &str| words.get(&key).unwrap_or(usual).to_owned();
        let title =
            if screen.is_empty() { name.trim_end_matches(".zip").to_owned() } else { say(format!("screen.{screen}"), screen) };
        let title = ui.fitted(TITLE, &title, 560.0);
        let [left, width] = self.sheet(ui, &title, playing);
        let right = left + width;
        self.button(ui, [right - 116.0, 36.0, 116.0, 36.0], "Reset all", Do::Shaders(Wear::Reset), false);
        self.button(ui, [right - 240.0, 36.0, 116.0, 36.0], "Light mode", Do::Shaders(Wear::Light), self.looks.light);
        let entries = pack.screen(screen);
        if entries.is_empty() {
            ui.label(NORMAL, "This pack has nothing to set.", [left, 122.0], 0.0, MUTED);
        }
        let about = |entry: &Entry| match entry {
            Entry::Choice(name) => {
                let own = pack.choices.get(name).map_or("", |c| c.about.as_str());
                say(format!("option.{name}.comment"), own)
            }
            Entry::Screen(name) => say(format!("screen.{name}.comment"), ""),
            Entry::Profiles => say("profile.comment".into(), ""),
        };
        let abouts: Vec<String> = entries.iter().map(about).collect();
        let heights: Vec<f32> = abouts.iter().map(|a| if a.is_empty() { 46.0 } else { 60.0 }).collect();
        for (i, y) in self.visible(ui, &heights, [right + 12.0, 104.0, ui.size[1] - 44.0]) {
            let middle = y + heights[i] / 2.0;
            let above = if abouts[i].is_empty() { middle } else { middle - 9.0 };
            let label = |ui: &mut Ui, text: &str| {
                let text = ui.fitted(NORMAL, text, width - 340.0);
                ui.label(NORMAL, &text, [left, above], 0.0, TEXT);
            };
            let about = ui.fitted(SMALL, &abouts[i], width - 340.0);
            ui.label(SMALL, &about, [left, middle + 11.0], 0.0, FAINT);
            match &entries[i] {
                Entry::Screen(name) => {
                    label(ui, &say(format!("screen.{name}"), name));
                    let what = Do::Shaders(Wear::Settings(name.clone()));
                    self.button(ui, [right - 90.0, middle - 16.0, 90.0, 32.0], "Open", what, false);
                }
                Entry::Profiles => {
                    label(ui, "Profile");
                    let text = pack.current_profile().map_or("Your own".into(), |name| say(format!("profile.{name}"), &name));
                    self.turner(ui, [right, middle], &text, |by| Do::Shaders(Wear::Profile(by)));
                }
                Entry::Choice(name) => {
                    label(ui, &say(format!("option.{name}"), name));
                    let value = pack.value(name).unwrap_or_default();
                    let turn = |by| Do::Shaders(Wear::Turn(name.clone(), by));
                    if matches!(value, "true" | "false") {
                        self.switch(ui, value == "true", turn(1), [right, middle]);
                    } else {
                        let text = ["prefix", "value", "suffix"].map(|part| match part {
                            "value" => say(format!("value.{name}.{value}"), value),
                            _ => say(format!("{part}.{name}"), ""),
                        });
                        self.turner(ui, [right, middle], &text.concat(), turn);
                    }
                }
            }
            if i + 1 < entries.len() {
                ui.block([left, y + heights[i] - 1.0, width, 1.0], RAISED);
            }
        }
        self.looks.open = Some((name, pack, words));
    }
}
