//! How the client reaches the marketplaces for Frost Discover: questions, pictures and changes, each away from the
//! thread that draws. What a change does to the folder is in `frost_discover`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use frost_assets::Image;
use frost_discover::modrinth::{API, FILES, Modrinth};
use frost_discover::{Details, Kind, Page, Problem, Query, Release, Remote, Store, UP_TO_DATE, Web};
use frost_resolver::Loader;

use crate::packs;
use crate::server_packs::agent;
use crate::shaders;

/// Longer answers than this are not from a marketplace.
const MOST: u64 = 32 << 20;
const MOST_OF_A_PICTURE: u64 = 8 << 20;
/// Modrinth asks programs to say who they are.
const NAME: &str = concat!("FrostClient/", env!("CARGO_PKG_VERSION"));

/// One way to the marketplaces, for one question or one change.
struct Courier {
    /// Where files may come from.
    files: String,
    done: AtomicU64,
    whole: AtomicU64,
    stop: AtomicBool,
}

impl Courier {
    fn new(files: &str) -> Self {
        Self { files: files.to_owned(), done: AtomicU64::new(0), whole: AtomicU64::new(0), stop: AtomicBool::new(false) }
    }

    fn go_on(&self) -> frost_discover::Result<()> {
        if self.stop.load(Ordering::Relaxed) { Err(Problem::Stopped) } else { Ok(()) }
    }

    fn download(&self, agent: &ureq::Agent, file: &Remote, folder: &Path) -> frost_discover::Result<()> {
        let network = |e: &dyn std::fmt::Display| Problem::Network(format!("{} could not be downloaded: {e}", file.name));
        let disk = |e: std::io::Error| Problem::Disk(format!("{} could not be saved: {e}", file.name));
        let answer = agent.get(&file.url).header("User-Agent", NAME).call().map_err(|e| network(&e))?;
        let mut body = answer.into_body().into_with_config().limit(file.size + 1).reader();
        let part = folder.join(format!("{}.part", file.name));
        let mut out = File::create(&part).map_err(disk)?;
        let mut piece = vec![0; 1 << 16];
        loop {
            self.go_on()?;
            let read = body.read(&mut piece).map_err(|e| network(&e))?;
            if read == 0 {
                break;
            }
            out.write_all(&piece[..read]).map_err(disk)?;
            self.done.fetch_add(read as u64, Ordering::Relaxed);
        }
        drop(out);
        if frost_discover::sha512(&part).map_err(disk)? != file.sha512 {
            return Err(network(&"it is damaged"));
        }
        std::fs::rename(part, folder.join(&file.name)).map_err(disk)
    }
}

impl Web for Courier {
    fn ask(&self, url: &str, body: Option<&str>) -> frost_discover::Result<Vec<u8>> {
        self.go_on()?;
        let agent = agent(30);
        let answer = match body {
            Some(body) => {
                agent.post(url).header("User-Agent", NAME).header("Content-Type", "application/json").send(body.as_bytes())
            }
            None => agent.get(url).header("User-Agent", NAME).call(),
        };
        let answer = answer.map_err(|e| {
            Problem::Network(match e {
                ureq::Error::StatusCode(404) => "Modrinth does not have this any more.".into(),
                ureq::Error::StatusCode(429) => "Modrinth asks for a break. Try again in a minute.".into(),
                ureq::Error::StatusCode(code) => format!("Modrinth has a problem now (error {code}). Try again later."),
                e => format!("Modrinth cannot be reached. {e}"),
            })
        })?;
        let mut bytes = Vec::new();
        let read = answer.into_body().into_with_config().limit(MOST).reader().read_to_end(&mut bytes);
        read.map_err(|e| Problem::Network(format!("The answer of Modrinth was cut off: {e}")))?;
        Ok(bytes)
    }

    fn fetch(&self, files: &[Remote], folder: &Path) -> frost_discover::Result<()> {
        if let Some(file) = files.iter().find(|f| !f.url.starts_with(&self.files)) {
            return Err(Problem::Refused(format!("{} is not kept at Modrinth, so it was not downloaded.", file.name)));
        }
        self.whole.fetch_add(files.iter().map(|f| f.size).sum(), Ordering::Relaxed);
        let agent = agent(3600);
        for file in files {
            let before = self.done.load(Ordering::Relaxed);
            // Lines break now and then. Twice is no accident.
            match self.download(&agent, file, folder) {
                Err(Problem::Network(_)) => {
                    self.done.store(before, Ordering::Relaxed);
                    self.download(&agent, file, folder)?;
                }
                other => other?,
            }
        }
        Ok(())
    }
}

/// A change of the player's files.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Add {
        project: String,
        release: Option<String>,
    },
    /// All of this kind.
    Update,
    Remove(String),
    Switch(String, bool),
    Undo,
}

pub enum News {
    /// The answers have the number of their question, because a later one may be faster.
    Found(u64, Result<Page, String>),
    About(u64, Result<(Details, Vec<Release>), String>),
    Picture(String, Option<Image>),
    /// What was done, or why not.
    Changed(Kind, Result<String, String>),
}

pub struct Market {
    folder: PathBuf,
    /// Mods that the launcher looks after.
    pub fixed: Vec<String>,
    /// Whose mods are looked for.
    pub loader: Loader,
    asked: u64,
    out: Sender<News>,
    news: Receiver<News>,
    wishes: Option<Sender<String>>,
    /// None as long as they are not here, or if they cannot be shown.
    pub pictures: HashMap<String, Option<Arc<Image>>>,
    change: Option<Arc<Courier>>,
}

impl Market {
    pub fn new(folder: PathBuf) -> Self {
        let (out, news) = channel();
        Self {
            folder,
            fixed: Vec::new(),
            loader: Loader::Fabric,
            asked: 0,
            out,
            news,
            wishes: None,
            pictures: HashMap::new(),
            change: None,
        }
    }

    /// Asks something. Returns the number of the question.
    fn ask<T: Send + 'static>(
        &mut self,
        what: impl FnOnce(&Modrinth) -> frost_discover::Result<T> + Send + 'static,
        news: impl FnOnce(u64, Result<T, String>) -> News + Send + 'static,
    ) -> u64 {
        self.asked += 1;
        let (number, out) = (self.asked, self.out.clone());
        std::thread::spawn(move || {
            let answer = what(&Modrinth { web: &Courier::new(FILES), api: API });
            let _ = out.send(news(number, answer.map_err(|e| e.to_string())));
        });
        number
    }

    pub fn search(&mut self, query: Query) -> u64 {
        self.ask(move |market| market.search(&query), News::Found)
    }

    pub fn about(&mut self, project: String, kind: Kind) -> u64 {
        let loader = (kind == Kind::Mod).then_some(self.loader.word());
        let ask = move |market: &Modrinth| {
            Ok((market.details(&project)?, market.releases(&project, Some(&frost_net::version().name), loader)?))
        };
        self.ask(ask, News::About)
    }

    /// A picture, once it is here. The first call gets it.
    pub fn picture(&mut self, url: &str) -> Option<Arc<Image>> {
        if let Some(known) = self.pictures.get(url) {
            return known.clone();
        }
        if self.pictures.len() > 200 {
            self.pictures.clear();
        }
        self.pictures.insert(url.to_owned(), None);
        let wishes = self.wishes.get_or_insert_with(|| painters(&self.out));
        let _ = wishes.send(url.to_owned());
        None
    }

    /// Starts a change, if there is none.
    pub fn change(&mut self, kind: Kind, change: Change) {
        if self.change.is_some() {
            return;
        }
        let courier = Arc::new(Courier::new(FILES));
        self.change = Some(Arc::clone(&courier));
        let (folder, fixed, loader, out) = (self.folder.clone(), self.fixed.clone(), self.loader, self.out.clone());
        std::thread::spawn(move || {
            // shortcut: updates for several loaders are several changes, of which only the last one can be taken back.
            let all = [Loader::Fabric, Loader::NeoForge, Loader::Forge];
            let loaders = if kind == Kind::Mod && matches!(change, Change::Update) { &all[..] } else { &[loader] };
            let one = |loader: &Loader| store(&folder, (&fixed, *loader), &*courier, |store| apply(store, kind, &change));
            let done = loaders.iter().map(one).collect::<Result<Vec<_>, _>>().map(|said| {
                let new: Vec<_> = said.iter().filter(|s| *s != UP_TO_DATE).cloned().collect();
                if new.is_empty() { UP_TO_DATE.to_owned() } else { new.join(" ") }
            });
            let _ = out.send(News::Changed(kind, done.map_err(|e| e.to_string())));
        });
    }

    /// How much of a change is downloaded, from 0 to 100. None if there is no change.
    pub fn progress(&self) -> Option<u64> {
        let courier = self.change.as_ref()?;
        let whole = courier.whole.load(Ordering::Relaxed).max(1);
        Some((courier.done.load(Ordering::Relaxed) * 100 / whole).min(100))
    }

    pub fn stop(&self) {
        if let Some(courier) = &self.change {
            courier.stop.store(true, Ordering::Relaxed);
        }
    }

    /// What has come since the last call.
    pub fn receive(&mut self) -> Vec<News> {
        let mut rest = Vec::new();
        for news in self.news.try_iter() {
            match news {
                News::Picture(url, image) => drop(self.pictures.insert(url, image.map(Arc::new))),
                news => {
                    if matches!(news, News::Changed(..)) {
                        self.change = None;
                    }
                    rest.push(news);
                }
            }
        }
        rest
    }

    /// Looks into the folder, without the network.
    pub fn look<T>(&self, what: impl FnOnce(&Store) -> T) -> T {
        store(&self.folder, (&self.fixed, self.loader), &Courier::new(FILES), what)
    }

    /// The projects that are installed for this loader, and in which version.
    pub fn installed(&self, kind: Kind) -> HashMap<String, String> {
        let files = self.look(|s| s.list(kind)).unwrap_or_default();
        let own = files.into_iter().filter(|f| kind != Kind::Mod || f.loaders.contains(&self.loader));
        own.filter_map(|f| Some((f.project?, f.version))).collect()
    }
}

fn store<T>(folder: &Path, (fixed, loader): (&[String], Loader), web: &dyn Web, what: impl FnOnce(&Store) -> T) -> T {
    let market = Modrinth { web, api: API };
    let loader = Some(loader);
    what(&Store { folder, minecraft: &frost_net::version().name, loader, native: true, fixed, market })
}

fn apply(store: &Store, kind: Kind, change: &Change) -> frost_discover::Result<String> {
    // The packs that are on are known by the names of their files, which an update changes.
    let names = |kind| -> frost_discover::Result<HashMap<String, String>> {
        Ok(store.list(kind)?.into_iter().filter_map(|f| Some((f.project?, f.name))).collect())
    };
    let before = [names(Kind::ResourcePack)?, names(Kind::Shader)?];
    let text = match change {
        Change::Add { project, release } => store.install(kind, project, release.as_deref())?,
        Change::Update => {
            let files: Vec<_> = store.list(kind)?.into_iter().map(|f| f.name).collect();
            let has_new = |u: &frost_discover::Update| files.contains(&u.file);
            let new: Vec<_> = store.updates()?.into_iter().filter(has_new).map(|u| u.file).collect();
            // No names would mean all of every kind.
            if new.is_empty() { UP_TO_DATE.into() } else { store.update(&new)? }
        }
        Change::Remove(name) => store.remove(kind, name).map(|()| format!("{name} is removed."))?,
        Change::Switch(name, on) => store.switch(kind, name, *on).map(|()| String::new())?,
        Change::Undo => store.undo().map(|()| "The last change is taken back.".into())?,
    };
    let after = [names(Kind::ResourcePack)?, names(Kind::Shader)?];
    let [packs, shaders] = [0, 1].map(|i| {
        let moved = before[i].iter().filter_map(|(project, old)| Some((old, after[i].get(project)?)));
        moved.filter(|(old, new)| old != new).collect::<Vec<_>>()
    });
    packs::rename(store.folder, &packs).and_then(|()| shaders::rename(store.folder, &shaders)).map_err(Problem::Disk)?;
    Ok(text)
}

/// Four that get pictures at the same time, until the market is gone.
fn painters(out: &Sender<News>) -> Sender<String> {
    let (wish, wishes) = channel::<String>();
    let wishes = Arc::new(Mutex::new(wishes));
    for _ in 0..4 {
        let (wishes, out) = (Arc::clone(&wishes), out.clone());
        std::thread::spawn(move || {
            let agent = agent(30);
            loop {
                let next = wishes.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok(url) = next else { break };
                let image = get_picture(&agent, &url);
                if out.send(News::Picture(url, image)).is_err() {
                    break;
                }
            }
        });
    }
    wish
}

fn get_picture(agent: &ureq::Agent, url: &str) -> Option<Image> {
    let mut bytes = Vec::new();
    let answer = agent.get(url).header("User-Agent", NAME).call().ok()?;
    answer.into_body().into_with_config().limit(MOST_OF_A_PICTURE).reader().read_to_end(&mut bytes).ok()?;
    decode(&bytes)
}

/// PNG and WebP, which nearly all pictures there are.
// shortcut: no JPEG and GIF, whose places stay empty. Add a reader when marketplaces send them for icons.
fn decode(bytes: &[u8]) -> Option<Image> {
    if !bytes.starts_with(b"RIFF") {
        return Image::decode(bytes);
    }
    let mut reader = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (width, height) = reader.dimensions();
    if width.max(height) > 4096 {
        return None;
    }
    let mut data = vec![0; reader.output_buffer_size()?];
    reader.read_image(&mut data).ok()?;
    let rgba = if reader.has_alpha() {
        data.as_chunks::<4>().0.to_vec()
    } else {
        data.as_chunks::<3>().0.iter().map(|&[r, g, b]| [r, g, b, 255]).collect()
    };
    Some(Image { width: width as usize, height: height as usize, rgba })
}

/// The picture in another size. Each new pixel is the mean of those that it covers.
pub fn resized(image: &Image, [width, height]: [usize; 2]) -> Image {
    let covered = |at: usize, new: usize, old: usize| {
        let start = at * old / new;
        start..((at + 1) * old).div_ceil(new).clamp(start + 1, old.max(start + 1))
    };
    let mut rgba = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let (mut sum, mut count) = ([0_u32; 4], 0);
            for v in covered(y, height, image.height) {
                for u in covered(x, width, image.width) {
                    let [r, g, b, a] = image.at(u, v).map(u32::from);
                    sum = [sum[0] + r * a, sum[1] + g * a, sum[2] + b * a, sum[3] + a];
                    count += 1;
                }
            }
            let alpha = sum[3].max(1);
            rgba.push([sum[0] / alpha, sum[1] / alpha, sum[2] / alpha, sum[3] / count].map(|v| v as u8));
        }
    }
    Image { width, height, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_files_from_the_right_place_arrive() {
        let folder = std::env::temp_dir().join(format!("frost-market-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("right"), "abc").unwrap();
        let sha512 = frost_discover::sha512(&folder.join("right")).unwrap();
        let url = crate::server_packs::tests::serve(b"abc".to_vec(), 3);
        let courier = Courier::new("http://127.0.0.1:");
        let file = Remote { url, name: "a.jar".into(), sha512, size: 3 };
        courier.fetch(std::slice::from_ref(&file), &folder).unwrap();
        assert_eq!(std::fs::read(folder.join("a.jar")).unwrap(), b"abc");
        assert_eq!(courier.done.load(Ordering::Relaxed), 3);

        let bad = Remote { name: "b.jar".into(), sha512: "0".repeat(128), ..file.clone() };
        assert!(matches!(courier.fetch(&[bad], &folder), Err(Problem::Network(_))));
        assert!(!folder.join("b.jar").exists());
        let elsewhere = Remote { url: "http://example.org/a.jar".into(), ..file.clone() };
        assert!(matches!(courier.fetch(&[elsewhere], &folder), Err(Problem::Refused(_))));
        courier.stop.store(true, Ordering::Relaxed);
        assert_eq!(courier.ask("http://127.0.0.1:1", None), Err(Problem::Stopped));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_smaller_picture_has_the_mean_of_the_larger() {
        let rgba = vec![[255, 0, 0, 255], [0, 0, 255, 255], [9, 9, 9, 0], [9, 9, 9, 0]];
        let small = resized(&Image { width: 4, height: 1, rgba }, [2, 1]);
        assert_eq!(small.rgba, [[127, 0, 127, 255], [0, 0, 0, 0]]);
    }
}
