//! Frost Discover inside the game: looking for mods and resource packs, and what is known about one.

use std::collections::HashMap;

use frost_discover::{Details, Page as Results, Project, Query, Release, Shot, Sort, Source};
use frost_resolver::status_of_project;

use super::*;
use crate::market::{self, Change, Market, News};

pub use frost_discover::Kind as Goods;

/// What Modrinth calls them, and what they are called here. The same as in the launcher.
const FOR_MODS: [(&str, &str); 8] = [
    ("optimization", "Performance"),
    ("utility", "Utility"),
    ("adventure", "Adventure"),
    ("decoration", "Decoration"),
    ("technology", "Technology"),
    ("magic", "Magic"),
    ("worldgen", "World generation"),
    ("library", "Libraries"),
];
const FOR_PACKS: [(&str, &str); 7] = [
    ("vanilla-like", "Close to vanilla"),
    ("simplistic", "Simple"),
    ("realistic", "Realistic"),
    ("themed", "Themed"),
    ("combat", "Combat"),
    ("utility", "Utility"),
    ("tweaks", "Tweaks"),
];
const FOR_SHADERS: [(&str, &str); 5] = [
    ("vanilla-like", "Close to vanilla"),
    ("semi-realistic", "Semi-realistic"),
    ("realistic", "Realistic"),
    ("fantasy", "Fantasy"),
    ("cartoon", "Cartoon"),
];
const SORTS: [(Sort, &str); 4] = [
    (Sort::Relevance, "Best match"),
    (Sort::Downloads, "Most downloads"),
    (Sort::Updated, "Last updated"),
    (Sort::Newest, "Newest"),
];
const LEAD: (Face, f32) = (Face::Strong, 17.0);
const HEADING: (Face, f32) = (Face::Strong, 19.0);
/// Screenshots beside each other.
const SHOTS: usize = 3;

/// What a click does here.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Open(Goods),
    /// What is here already, or everything that there is.
    Mine(bool),
    Source(Source),
    Loader(Loader),
    Sort(Sort),
    Category(Option<&'static str>),
    Search,
    Page(u32),
    /// By place in the list.
    Project(usize),
    Versions(bool),
    Browser,
    Change(Goods, Change),
    /// Asks once more before the file with this place in the list is removed.
    Remove(Goods, usize),
    Stop,
    /// Leaves the world for the change that waits, and comes back.
    Restart,
    /// Leaves it.
    NotNow,
}

/// A piece of what a project says about itself.
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Heading(String),
    Line(String),
    Gap,
}

pub struct Shop {
    pub market: Market,
    pub can_undo: bool,
    /// Mods are used by a world right now, so their files have to stay.
    pub in_use: bool,
    /// What the last change did.
    pub said: Option<String>,
    /// Can only be done while no world uses the mods.
    pub waiting: Option<(Goods, Change)>,
    /// How the last change ended, for the shell.
    pub done: Option<Result<(), String>>,
    /// A shader pack that is new and could be turned on.
    pub(super) fresh: Option<String>,
    goods: Goods,
    /// The page shows what is installed.
    mine: bool,
    source: Source,
    sort: Sort,
    category: Option<&'static str>,
    text: String,
    page: u32,
    /// The numbers of the last questions.
    asked: [u64; 2],
    found: Option<Result<Results, String>>,
    installed: HashMap<String, String>,
    project: Option<Project>,
    about: Option<Result<(Details, Vec<Release>), String>>,
    versions: bool,
    /// The text of the project in lines of a certain width.
    lines: Option<(f32, Vec<Piece>)>,
    /// Where the list was before a project was opened.
    scroll: usize,
}

impl Shop {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            market: Market::new(folder),
            can_undo: false,
            in_use: false,
            said: None,
            waiting: None,
            done: None,
            fresh: None,
            goods: Goods::Mod,
            mine: false,
            source: Source::Modrinth,
            sort: Sort::Relevance,
            category: None,
            text: String::new(),
            page: 0,
            asked: [0; 2],
            found: None,
            installed: HashMap::new(),
            project: None,
            about: None,
            versions: false,
            lines: None,
            scroll: 0,
        }
    }

    fn search(&mut self) {
        self.found = None;
        if let Some(reason) = self.source.blocked() {
            // An answer that is still on its way belongs to the other source.
            self.asked[0] = 0;
            self.found = Some(Err(reason.to_owned()));
            return;
        }
        self.asked[0] = self.market.search(Query {
            source: self.source,
            kind: self.goods,
            text: self.text.clone(),
            category: self.category.map(str::to_owned),
            minecraft_version: Some(version().name.clone()),
            loader: (self.goods == Goods::Mod).then(|| self.market.loader.word().to_owned()),
            sort: self.sort,
            page: self.page,
        });
    }

    fn look(&mut self) {
        self.installed = self.market.installed(self.goods);
        self.can_undo = self.market.look(|s| s.can_undo());
    }
}

impl Menu {
    /// Whether packs are switched on and off in Frost Discover.
    pub(super) fn shows_packs(&self) -> bool {
        self.shop.mine && self.shop.goods != Goods::Mod && matches!(self.pages.last(), Some(Page::Shop))
    }

    /// Reads what is installed from the folders.
    fn list_goods(&mut self) {
        match self.shop.goods {
            Goods::Mod => self.java_mods = java_mods::list(&self.folder, &self.loaders),
            Goods::Shader => self.looks.look(&self.folder),
            _ => self.packs = packs::list(&self.folder, &self.jar),
        }
    }

    /// The page of installed things has its own list. This one looks what can be done to them.
    pub(super) fn look_at_goods(&mut self) {
        self.shop.look();
    }

    pub(super) fn back_to_shop(&mut self) {
        self.scroll = self.shop.scroll;
        self.shop.lines = None;
    }

    pub(super) fn shop(&mut self, what: Ask) -> Option<Order> {
        let removing = self.removing.take();
        let shop = &mut self.shop;
        match what {
            Ask::Open(goods) => {
                let same = shop.goods == goods && matches!(shop.found, Some(Ok(_)));
                if !same {
                    (shop.goods, shop.category, shop.page) = (goods, None, 0);
                    shop.search();
                }
                shop.look();
                if matches!(self.pages.last(), Some(Page::Shop)) {
                    self.turn();
                } else {
                    self.open(Page::Shop);
                }
                self.list_goods();
                self.focus = (!self.shop.mine).then_some(Field::Search);
                return Some(Order::Click);
            }
            Ask::Mine(mine) => {
                shop.mine = mine;
                self.list_goods();
                self.turn();
                self.focus = (!mine).then_some(Field::Search);
                return Some(Order::Click);
            }
            Ask::Source(source) => (shop.source, shop.page) = (source, 0),
            Ask::Loader(loader) => (shop.market.loader, shop.page) = (loader, 0),
            Ask::Sort(sort) => (shop.sort, shop.page) = (sort, 0),
            Ask::Category(category) => (shop.category, shop.page) = (category, 0),
            Ask::Search => {
                shop.text = self.fields[Field::Search as usize].text.trim().to_owned();
                shop.page = 0;
            }
            Ask::Page(page) => shop.page = page,
            Ask::Project(at) => {
                let Some(Ok(found)) = &shop.found else { return None };
                let project = found.projects.get(at)?.clone();
                (shop.about, shop.lines, shop.versions) = (None, None, false);
                shop.asked[1] = shop.market.about(project.id.clone(), shop.goods);
                shop.project = Some(project);
                shop.scroll = self.scroll;
                self.open(Page::Goods);
                return Some(Order::Click);
            }
            Ask::Versions(on) => {
                shop.versions = on;
                self.turn();
                return Some(Order::Click);
            }
            Ask::Browser => {
                if let Some(Ok((details, _))) = &shop.about {
                    crate::system::open_link(&details.address);
                }
                return Some(Order::Click);
            }
            Ask::Remove(goods, at) if removing != Some(at) => {
                let name = self.name_of(goods, at)?;
                let needed = self.shop.market.look(|s| s.needed_by(&name)).unwrap_or_default();
                self.removing = Some(at);
                self.error = (!needed.is_empty()).then(|| format!("{} would not work without it.", needed.join(", ")));
                return Some(Order::Click);
            }
            Ask::Remove(goods, at) => {
                let name = self.name_of(goods, at)?;
                return self.shop(Ask::Change(goods, Change::Remove(name)));
            }
            Ask::Change(goods, change) => {
                (shop.said, self.error) = (None, None);
                if shop.in_use && (goods == Goods::Mod || change == Change::Undo) {
                    shop.waiting = Some((goods, change));
                    return Some(Order::Click);
                }
                shop.market.change(goods, change);
                return Some(Order::LetGo);
            }
            Ask::Restart => return Some(Order::Restart),
            Ask::NotNow => {
                shop.waiting = None;
                return Some(Order::Click);
            }
            Ask::Stop => {
                shop.market.stop();
                return Some(Order::Click);
            }
        }
        shop.search();
        self.turn();
        Some(Order::Click)
    }

    /// The file of a mod or pack in the list that is shown.
    fn name_of(&self, goods: Goods, at: usize) -> Option<String> {
        if goods == Goods::Shader {
            return self.looks.names.get(at).cloned();
        }
        let file = match goods {
            Goods::Mod => &self.java_mods.get(at)?.file,
            _ => &self.packs.get(at)?.file,
        };
        Some(file.file_name()?.to_string_lossy().into_owned())
    }

    /// Takes in what came from the marketplace. `shown` is the page that is drawn.
    pub(super) fn receive_goods(&mut self, shown: &Page) {
        for news in self.shop.market.receive() {
            match news {
                News::Found(number, answer) if number == self.shop.asked[0] => self.shop.found = Some(answer),
                News::About(number, answer) if number == self.shop.asked[1] => self.shop.about = Some(answer),
                News::Changed(goods, answer) => {
                    self.shop.look();
                    self.removing = None;
                    if goods == Goods::Shader && answer.is_ok() {
                        let old = std::mem::take(&mut self.looks.names);
                        self.looks.look(&self.folder);
                        let new = &self.looks.names;
                        self.shop.fresh = new.iter().find(|n| new.len() > old.len() && !old.contains(n)).cloned();
                    }
                    self.shop.done = Some(answer.as_ref().map(|_| ()).map_err(Clone::clone));
                    match shown {
                        Page::JavaMods => self.java_mods = java_mods::list(&self.folder, &self.loaders),
                        Page::ResourcePacks => self.packs = packs::list(&self.folder, &self.jar),
                        Page::ShaderPacks => self.looks.look(&self.folder),
                        Page::Shop => self.list_goods(),
                        _ => {}
                    }
                    let hint = if goods == Goods::Mod {
                        " Worlds use it from the next time that you open them."
                    } else if self.shop.fresh.is_some() {
                        ""
                    } else if goods != Goods::Mod && !matches!(shown, Page::ResourcePacks | Page::ShaderPacks) {
                        " Turn it on under Installed."
                    } else {
                        ""
                    };
                    match answer {
                        Ok(text) if text.is_empty() => self.shop.said = None,
                        Ok(text) => self.shop.said = Some(text + hint),
                        Err(reason) => self.error = Some(reason),
                    }
                }
                _ => {}
            }
        }
    }

    /// What is being changed, at the lower edge of every page.
    pub(super) fn draw_change(&mut self, ui: &mut Ui, playing: bool) {
        let [width, height] = ui.size;
        let progress = self.shop.market.progress();
        let ask = if progress.is_some() {
            None
        } else if self.shop.waiting.is_some() {
            Some(("Mods can only change while the world is closed.", "Restart the world", Do::Shop(Ask::Restart)))
        } else if self.shop.fresh.is_some() {
            Some(("The shader pack is installed.", "Turn it on", Do::Shaders(Wear::Fresh)))
        } else if playing && self.looks.changed && self.shop.said.is_none() {
            Some(("Your changes show when you go back.", "Show them now", Do::Shaders(Wear::Now)))
        } else {
            None
        };
        if let Some((text, button, what)) = ask {
            ui.block([0.0, height - 36.0, width, 36.0], DEEP_ICE);
            ui.label(NORMAL, text, [64.0, height - 18.0], 0.0, TEXT);
            self.button(ui, [width - 64.0 - 160.0, height - 32.0, 160.0, 28.0], button, what, true);
            if self.shop.waiting.is_some() {
                let area = [width - 64.0 - 260.0, height - 32.0, 92.0, 28.0];
                self.button(ui, area, "Not now", Do::Shop(Ask::NotNow), false);
            }
            return;
        }
        let text = match (progress, &self.shop.said) {
            (Some(0), _) => "Getting ready...".to_owned(),
            (Some(part), _) => format!("Downloading, {part}%"),
            (None, Some(said)) => ui.fitted(NORMAL, said, width - 128.0),
            (None, None) => return,
        };
        ui.block([0.0, height - 36.0, width, 36.0], DEEP_ICE);
        ui.label(NORMAL, &text, [64.0, height - 18.0], 0.0, TEXT);
        if let Some(part) = progress {
            ui.block([0.0, height - 38.0, width * part as f32 / 100.0, 2.0], ICE);
            self.button(ui, [width - 64.0 - 90.0, height - 32.0, 90.0, 28.0], "Cancel", Do::Shop(Ask::Stop), false);
        }
    }

    /// A list of things to choose one from, at the left. Gives where the next one starts.
    fn choices(&mut self, ui: &mut Ui, [left, mut y]: [f32; 2], heading: &str, choices: &[(&str, Ask, bool)]) -> f32 {
        ui.label(SMALL, heading, [left, y + 8.0], 0.0, FAINT);
        y += 22.0;
        for (name, what, active) in choices {
            let over = self.hit(ui, [left - 8.0, y, 184.0, 27.0], Do::Shop(what.clone()));
            if *active {
                ui.shard([left, y + 13.5], 14.0, ICE);
            }
            let tone = match (active, over) {
                (true, _) => TEXT,
                (_, true) => BRIGHT_ICE,
                _ => MUTED,
            };
            ui.label(NORMAL, name, [left + 14.0, y + 13.5], 0.0, tone);
            y += 27.0;
        }
        y + 12.0
    }

    /// The picture of a project, or its first letter until it is here.
    fn icon(&mut self, ui: &mut Ui, project: &Project, [x, y, size]: [f32; 3]) {
        if let Some(url) = &project.icon
            && self.draw_picture(ui, url, [x, y, size, size])
        {
            return;
        }
        ui.block([x, y, size, size], RAISED);
        let first = project.title.chars().next().unwrap_or('?').to_uppercase().to_string();
        ui.label((Face::Display, size * 0.5), &first, [x + size / 2.0, y + size / 2.0], 0.5, FAINT);
    }

    /// Fits a picture from the marketplace into a place. `false` if it is not here.
    fn draw_picture(&mut self, ui: &mut Ui, url: &str, [x, y, width, height]: [f32; 4]) -> bool {
        let Some(image) = self.shop.market.picture(url) else { return false };
        let scale = ui.scale;
        let zoom = (width * scale / image.width as f32).min(height * scale / image.height as f32);
        let size = [image.width, image.height].map(|v| ((v as f32 * zoom).round() as usize).max(1));
        let name = format!("market/{url}/{}x{}", size[0], size[1]);
        let Some(place) = ui.atlas.get(&name, || Some(market::resized(&image, size))) else { return false };
        let left = ((x + width / 2.0) * scale - size[0] as f32 / 2.0).round();
        let top = ((y + height / 2.0) * scale - size[1] as f32 / 2.0).round();
        ui.batch.rect([left, top, place.width, place.height], ui.depth, place, WHITE);
        true
    }

    /// Whether it is installed, or a button for that.
    fn install(&mut self, ui: &mut Ui, project: &str, [right, middle]: [f32; 2]) {
        if self.shop.installed.contains_key(project) {
            ui.label(NORMAL, "Installed", [right, middle], 1.0, ICE);
        } else {
            let add = Change::Add { project: project.to_owned(), release: None };
            let what = Do::Shop(Ask::Change(self.shop.goods, add));
            let fits = self.shop.goods != Goods::Mod || status_of_project(project).0 != Status::Incompatible;
            self.button(ui, [right - 88.0, middle - 16.0, 88.0, 32.0], "Install", what, fits);
        }
    }

    pub(super) fn draw_shop(&mut self, ui: &mut Ui, playing: bool) {
        let [left, width] = self.sheet(ui, "Discover", playing);
        let goods = self.shop.goods;
        let mods = goods == Goods::Mod;
        for (goods_here, name, area) in [
            (Goods::Mod, "Mods", [left + width - 332.0, 36.0, 76.0, 36.0]),
            (Goods::ResourcePack, "Resource packs", [left + width - 248.0, 36.0, 144.0, 36.0]),
            (Goods::Shader, "Shaders", [left + width - 96.0, 36.0, 96.0, 36.0]),
        ] {
            self.button(ui, area, name, Do::Shop(Ask::Open(goods_here)), goods == goods_here);
        }
        let mine = self.shop.mine;
        for (i, loader) in [Loader::Forge, Loader::NeoForge, Loader::Fabric].into_iter().enumerate().filter(|_| mods && !mine) {
            let area = [left + width - 440.0 - 96.0 * i as f32, 36.0, 92.0, 36.0];
            let on = self.shop.market.loader == loader;
            self.button(ui, area, loader.label(), Do::Shop(Ask::Loader(loader)), on);
        }

        for (i, (name, on)) in [("Browse", false), ("Installed", true)].into_iter().enumerate() {
            let area = [left + 94.0 * i as f32, 104.0, 90.0, 38.0];
            self.button(ui, area, name, Do::Shop(Ask::Mine(on)), mine == on);
        }
        if mine {
            return self.draw_mine(ui, [left, width]);
        }
        let source = self.shop.source;
        let sources = [("Modrinth", Source::Modrinth), ("CurseForge", Source::CurseForge)];
        let sources = sources.map(|(name, s)| (name, Ask::Source(s), s == source));
        let y = self.choices(ui, [left, 156.0], "Source", &sources);
        let sort = self.shop.sort;
        let y = self.choices(ui, [left, y], "Order", &SORTS.map(|(s, name)| (name, Ask::Sort(s), s == sort)));
        let chosen = self.shop.category;
        let (names, hint): (&[_], _) = match goods {
            Goods::Mod => (&FOR_MODS, "Search for mods"),
            Goods::Shader => (&FOR_SHADERS, "Search for shader packs"),
            _ => (&FOR_PACKS, "Search for resource packs"),
        };
        let names = names.iter().map(|(id, name)| (*name, Ask::Category(Some(*id)), chosen == Some(*id)));
        let all = [("All", Ask::Category(None), chosen.is_none())].into_iter().chain(names).collect::<Vec<_>>();
        self.choices(ui, [left, y], "Category", &all);

        let (x, wide) = (left + 208.0, width - 208.0);
        self.field(ui, Field::Search, [x, 104.0, wide - 108.0, 38.0], hint);
        self.button(ui, [x + wide - 100.0, 104.0, 100.0, 38.0], "Search", Do::Shop(Ask::Search), false);
        let found = match self.shop.found.take() {
            Some(Ok(found)) => found,
            other => {
                let (text, tone) = match &other {
                    Some(Err(reason)) => (reason.as_str(), WARNING),
                    _ => ("Searching...", MUTED),
                };
                for (i, line) in wrapped(ui, NORMAL, text, wide).iter().enumerate() {
                    ui.label(NORMAL, line, [x, 172.0 + 22.0 * i as f32], 0.0, tone);
                }
                self.shop.found = other;
                return;
            }
        };
        if found.projects.is_empty() {
            ui.label(NORMAL, &format!("Nothing found for Minecraft {}.", version().name), [x, 172.0], 0.0, MUTED);
        }
        let bottom = ui.size[1] - 88.0;
        for (i, y) in self.visible(ui, &vec![92.0; found.projects.len()], [left + width + 12.0, 156.0, bottom]) {
            let project = &found.projects[i];
            let area = [x, y, wide, 84.0];
            let over = self.hit(ui, area, Do::Shop(Ask::Project(i)));
            ui.block(area, if over || ui.is_over(area) { RAISED } else { PANEL });
            if over {
                ui.block([x, y, 3.0, 84.0], ICE);
            }
            self.icon(ui, project, [x + 14.0, y + 14.0, 56.0]);
            let text = x + 86.0;
            let title = ui.fitted(LEAD, &project.title, wide * 0.5);
            ui.label(LEAD, &title, [text, y + 21.0], 0.0, TEXT);
            let beside = text + ui.text_width(LEAD, &title) + 10.0;
            ui.label(SMALL, &ui.fitted(SMALL, &format!("by {}", project.author), 160.0), [beside, y + 22.0], 0.0, FAINT);
            let summary = ui.fitted(SMALL, &project.summary, wide - 220.0);
            ui.label(SMALL, &summary, [text, y + 43.0], 0.0, MUTED);
            let facts = format!("{} downloads, updated {}", short(project.downloads), worlds::ago(moment(&project.updated)));
            ui.label(SMALL, &facts, [text, y + 64.0], 0.0, FAINT);
            let right = x + wide - 16.0;
            if mods {
                let (word, tone) = state_word(status_of_project(&project.id).0);
                ui.label(SMALL, word, [right, y + 68.0], 1.0, tone);
            }
            self.install(ui, &project.id, [right, y + if mods { 32.0 } else { 42.0 }]);
        }
        let pages = found.total.div_ceil(u64::from(found.per_page.max(1))) as u32;
        if pages > 1 {
            let y = ui.size[1] - 78.0;
            let page = self.shop.page;
            let right = x + wide;
            ui.label(NORMAL, &format!("Page {} of {pages}", page + 1), [x, y + 16.0], 0.0, MUTED);
            if page > 0 {
                self.button(ui, [right - 196.0, y, 94.0, 32.0], "Previous", Do::Shop(Ask::Page(page - 1)), false);
            }
            if page + 1 < pages {
                self.button(ui, [right - 94.0, y, 94.0, 32.0], "Next", Do::Shop(Ask::Page(page + 1)), false);
            }
        }
        self.shop.found = Some(Ok(found));
    }

    /// What is installed, and what can be done with it.
    fn draw_mine(&mut self, ui: &mut Ui, [left, width]: [f32; 2]) {
        let goods = self.shop.goods;
        let folder = match goods {
            Goods::Mod => Do::ModFolder,
            Goods::Shader => Do::Shaders(Wear::Folder),
            _ => Do::PackFolder,
        };
        let right = left + width;
        self.button(ui, [right - 116.0, 104.0, 116.0, 38.0], "Update all", Do::Shop(Ask::Change(goods, Change::Update)), false);
        self.button(ui, [right - 264.0, 104.0, 140.0, 38.0], "Open the folder", folder, false);
        if self.shop.can_undo {
            let undo = Do::Shop(Ask::Change(goods, Change::Undo));
            self.button(ui, [right - 420.0, 104.0, 148.0, 38.0], "Undo last change", undo, false);
        }
        match goods {
            Goods::Mod => self.mod_rows(ui, [left, width], 156.0),
            Goods::Shader => self.shader_rows(ui, [left, width], 156.0),
            _ => self.pack_rows(ui, [left, width], 156.0),
        }
    }

    pub(super) fn draw_goods(&mut self, ui: &mut Ui, playing: bool) {
        let Some(project) = self.shop.project.clone() else { return };
        let title = ui.fitted(TITLE, &project.title, 620.0);
        let [left, width] = self.sheet(ui, &title, playing);
        let right = left + width;
        self.install(ui, &project.id, [right, 54.0]);
        self.button(ui, [right - 250.0, 38.0, 150.0, 32.0], "Open in browser", Do::Shop(Ask::Browser), false);

        self.icon(ui, &project, [left, 104.0, 72.0]);
        let text = left + 92.0;
        for (i, line) in wrapped(ui, NORMAL, &project.summary, width - 92.0).iter().take(2).enumerate() {
            ui.label(NORMAL, line, [text, 114.0 + 21.0 * i as f32], 0.0, TEXT);
        }
        let mut facts = format!("By {}, {} downloads", project.author, short(project.downloads));
        if let Some(Ok((details, _))) = &self.shop.about
            && !details.license.is_empty()
        {
            facts += &format!(", licence {}", details.license);
        }
        ui.label(SMALL, &ui.fitted(SMALL, &facts, width - 92.0), [text, 162.0], 0.0, FAINT);
        let mut top = 192.0;
        if self.shop.goods == Goods::Mod {
            let (status, note) = status_of_project(&project.id);
            let (word, tone) = state_word(status);
            ui.shard([left + 2.0, top + 4.0], 14.0, tone);
            ui.label(STRONG, word, [left + 16.0, top + 4.0], 0.0, tone);
            let beside = left + 28.0 + ui.text_width(STRONG, word);
            ui.label(SMALL, &ui.fitted(SMALL, &note, right - beside), [beside, top + 4.0], 0.0, MUTED);
            top += 26.0;
        }
        for (i, (name, on)) in [("About", false), ("Versions", true)].into_iter().enumerate() {
            let area = [left + 108.0 * i as f32, top, 100.0, 32.0];
            self.button(ui, area, name, Do::Shop(Ask::Versions(on)), self.shop.versions == on);
        }
        top += 48.0;
        let edges = [right + 12.0, top, ui.size[1] - 44.0];
        let about = self.shop.about.take();
        match &about {
            None => ui.label(NORMAL, "Loading...", [left, top + 10.0], 0.0, MUTED),
            Some(Err(reason)) => ui.label(NORMAL, reason, [left, top + 10.0], 0.0, WARNING),
            Some(Ok((_, releases))) if self.shop.versions => self.draw_releases(ui, releases, [left, width], edges),
            Some(Ok((details, _))) => self.draw_text(ui, details, [left, width], edges),
        }
        self.shop.about = about;
    }

    fn draw_releases(&mut self, ui: &mut Ui, releases: &[Release], [left, width]: [f32; 2], edges: [f32; 3]) {
        if releases.is_empty() {
            let text = format!("There is no version for Minecraft {}.", version().name);
            return ui.label(NORMAL, &text, [left, edges[1] + 10.0], 0.0, MUTED);
        }
        for (i, y) in self.visible(ui, &vec![52.0; releases.len()], edges) {
            let release = &releases[i];
            ui.block([left, y, width, 46.0], PANEL);
            let name = ui.fitted(STRONG, &release.number, width * 0.5);
            ui.label(STRONG, &name, [left + 16.0, y + 23.0], 0.0, TEXT);
            let preview = if release.channel == "release" { "" } else { "Preview, " };
            let text = format!("{preview}{}", worlds::ago(moment(&release.published)));
            ui.label(SMALL, &text, [left + width - 128.0, y + 23.0], 1.0, if preview.is_empty() { MUTED } else { WARNING });
            if self.shop.installed.get(&release.project) == Some(&release.number) {
                ui.label(NORMAL, "Installed", [left + width - 16.0, y + 23.0], 1.0, ICE);
                continue;
            }
            let add = Change::Add { project: release.project.clone(), release: Some(release.id.clone()) };
            let what = Do::Shop(Ask::Change(self.shop.goods, add));
            self.button(ui, [left + width - 104.0, y + 8.0, 92.0, 30.0], "Install", what, false);
        }
    }

    fn draw_text(&mut self, ui: &mut Ui, details: &Details, [left, width]: [f32; 2], edges: [f32; 3]) {
        let wide = width.min(820.0);
        if self.shop.lines.as_ref().is_none_or(|l| l.0 != wide) {
            let lines = pieces(&details.body).into_iter().flat_map(|piece| match piece {
                Piece::Line(text) => wrapped(ui, NORMAL, &text, wide).into_iter().map(Piece::Line).collect(),
                Piece::Heading(text) => wrapped(ui, HEADING, &text, wide).into_iter().map(Piece::Heading).collect(),
                Piece::Gap => vec![Piece::Gap],
            });
            self.shop.lines = Some((wide, lines.collect()));
        }
        let (_, lines) = self.shop.lines.take().unwrap_or_default();
        let shots: Vec<&[Shot]> = details.gallery.chunks(SHOTS).collect();
        let tall = 176.0;
        // One row of them before the text, the others after it.
        let first = shots.len().min(1);
        let of_text = lines.iter().map(|l| match l {
            Piece::Heading(_) => 32.0,
            Piece::Line(_) => 22.0,
            Piece::Gap => 10.0,
        });
        let row = |_: &&[Shot]| tall + 16.0;
        let heights = shots[..first].iter().map(row).chain(of_text).chain(shots[first..].iter().map(row));
        for (i, y) in self.visible(ui, &heights.collect::<Vec<_>>(), edges) {
            let line = i.checked_sub(first).and_then(|i| lines.get(i));
            let Some(row) = shots.get(if i < first { i } else { i.saturating_sub(lines.len()) }).filter(|_| line.is_none())
            else {
                match line.unwrap_or(&Piece::Gap) {
                    Piece::Heading(text) => ui.label(HEADING, text, [left, y + 20.0], 0.0, TEXT),
                    Piece::Line(text) => ui.label(NORMAL, text, [left, y + 11.0], 0.0, color(0xc4d2d9, 255)),
                    Piece::Gap => {}
                }
                continue;
            };
            let each = (width - 12.0 * (SHOTS - 1) as f32) / SHOTS as f32;
            for (at, shot) in row.iter().enumerate() {
                let area = [left + (each + 12.0) * at as f32, y, each, tall];
                ui.block(area, PANEL);
                if !self.draw_picture(ui, &shot.url, area) {
                    let title = ui.fitted(SMALL, &shot.title, each - 24.0);
                    ui.label(SMALL, &title, [area[0] + each / 2.0, y + tall / 2.0], 0.5, FAINT);
                }
            }
        }
        self.shop.lines = Some((wide, lines));
    }
}

/// What the player reads about how well a mod is known to work here.
pub fn state_word(status: Status) -> (&'static str, [u8; 4]) {
    match status {
        Status::Verified => ("Verified", ICE),
        Status::Experimental => ("Experimental", MUTED),
        Status::Untested => ("Untested", FAINT),
        Status::Incompatible => ("Incompatible", WARNING),
    }
}

/// Lines that are not wider than this. A word that is too long has a line of its own.
fn wrapped(ui: &Ui, font: (Face, f32), text: &str, width: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("there is one from the start");
        let longer = format!("{line} {word}");
        if line.is_empty() {
            line.push_str(word);
        } else if ui.text_width(font, &longer) <= width {
            *line = longer;
        } else {
            lines.push(word.to_owned());
        }
    }
    lines.into_iter().map(|l| ui.fitted(font, &l, width)).collect()
}

/// Milliseconds since 1970 of a time as `2026-12-18T01:22:54Z`, or 0.
fn moment(text: &str) -> i64 {
    let numbers: Vec<i64> = text.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    let [year, month, day, hour, minute, second, ..] = numbers[..] else { return 0 };
    // Years that start in March have the odd day at their end.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days =
        year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (month * 153 + 2) / 5 + day - 719_469;
    (((days * 24 + hour) * 60 + minute) * 60 + second) * 1000
}

fn short(number: u64) -> String {
    match number {
        0..1_000 => number.to_string(),
        1_000..1_000_000 => format!("{:.1}K", number as f64 / 1e3),
        _ => format!("{:.1}M", number as f64 / 1e6),
    }
}

/// The words of a text in Markdown or HTML, without pictures, addresses and marks.
fn pieces(text: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for line in without_marks(text).lines() {
        let line = line.trim();
        let rule = !line.is_empty() && line.chars().all(|c| "-=*_|: ".contains(c));
        let bare = line.trim_start_matches('#');
        if line.is_empty() || rule {
            if !matches!(out.last(), None | Some(Piece::Gap)) {
                out.push(Piece::Gap);
            }
        } else if bare.len() < line.len() && !bare.trim().is_empty() {
            out.push(Piece::Heading(bare.trim().to_owned()));
        } else if let Some(entry) = line.strip_prefix("* ").or(line.strip_prefix("- ")).or(line.strip_prefix("+ ")) {
            out.push(Piece::Line(format!("- {}", entry.trim())));
        } else if !bare.is_empty() {
            let words = line.trim_start_matches(['>', ' ']).trim_matches('|').replace('|', "  ");
            out.push(Piece::Line(words));
        }
    }
    out
}

fn without_marks(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(letter) = rest.chars().next() {
        let after = &rest[letter.len_utf8()..];
        let picture = rest.starts_with("![");
        if picture || letter == '[' {
            // The words of a link stay. It may be a picture itself.
            if let Some((words, behind)) = link(if picture { after } else { rest }) {
                if !picture {
                    out += &without_marks(words);
                }
                rest = behind;
                continue;
            }
        } else if letter == '<' && after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
            if let Some(end) = rest.find('>') {
                let tag = after[..end - 1].trim_start_matches('/').to_ascii_lowercase();
                let name: String = tag.chars().take_while(char::is_ascii_alphanumeric).collect();
                match name.as_str() {
                    "br" | "p" | "div" | "tr" | "center" | "ul" | "details" | "summary" => out.push('\n'),
                    "li" if !after.starts_with('/') => out += "\n- ",
                    "h1" | "h2" | "h3" | "h4" if !after.starts_with('/') => out += "\n# ",
                    "h1" | "h2" | "h3" | "h4" => out.push('\n'),
                    _ => {}
                }
                rest = &rest[end + 1..];
                continue;
            }
        } else if letter == '`' || rest.starts_with("**") || rest.starts_with("__") || rest.starts_with("~~") {
            rest = if letter == '`' { after } else { &rest[2..] };
            continue;
        } else if letter == '&' {
            let known = [("&amp;", "&"), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&nbsp;", " "), ("&#39;", "'")];
            if let Some((name, sign)) = known.into_iter().find(|(name, _)| rest.starts_with(name)) {
                out += sign;
                rest = &rest[name.len()..];
                continue;
            }
        }
        // Signs that only change the one before.
        if !matches!(letter, '\r' | '\u{fe0f}' | '\u{200d}' | '\u{200b}') {
            out.push(letter);
        }
        rest = after;
    }
    out
}

/// The words of `[words](address)` and what comes after it.
fn link(text: &str) -> Option<(&str, &str)> {
    let mut depth = 0;
    let end = text.char_indices().take(4000).find(|(_, c)| {
        depth += i32::from(*c == '[') - i32::from(*c == ']');
        depth == 0
    })?;
    let behind = text[end.0 + 1..].strip_prefix('(')?;
    Some((&text[1..end.0], &behind[behind.find(')')? + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_of_projects_lose_their_marks() {
        let line = |t: &str| Piece::Line(t.to_owned());
        let text = "# A **mod**\r\n\n[![badge](https://x/y.png)](https://z)\n\nSee [the *wiki*](https://w) &amp; more\n* one\n<ul><li>two</li></ul>\n---\n<h2 align=\"center\">End</h2><img src=\"a.png\">1 < 2 [x]";
        let heading = |t: &str| Piece::Heading(t.to_owned());
        let expected =
            [heading("A mod"), Piece::Gap, line("See the *wiki* & more"), line("- one"), Piece::Gap, line("- two"), Piece::Gap];
        let found = pieces(text);
        assert_eq!(found[..7], expected);
        assert_eq!(found[7..], [heading("End"), line("1 < 2 [x]")]);
        // Nothing here ends.
        for odd in ["[", "![a](", "<a", "&", "[[[", "`"] {
            pieces(odd);
        }
    }

    #[test]
    fn times_and_numbers_are_read() {
        assert_eq!(moment("1970-01-01T00:00:00Z"), 0);
        assert_eq!(moment("2024-02-29T12:00:01.123Z"), 1_709_208_001_000);
        assert_eq!(moment("soon"), 0);
        assert_eq!([short(999), short(1500), short(12_345_678)], ["999", "1.5K", "12.3M"]);
    }
}
