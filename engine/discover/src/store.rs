//! What is installed in one instance, and every change to it.
//!
//! A change happens in this order: download into a folder of Frost's own, look at the new set of mods with Alloy
//! Resolver, write down which files will move, move them. If anything fails, or the program ends in between, the moves
//! are taken back, so that an instance never stays with half of a change.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use frost_resolver::{Finding, Level, Loader, ModFile, Place, Status, resolve, status};
use serde::{Deserialize, Serialize};

use crate::modrinth::Modrinth;
use crate::names::is_plain;
use crate::{Kind, Problem, Release, Remote, Result, Source, Wanted, sha512};

/// Frost's own folder within an instance.
const OWN: &str = ".frost";
const RECORD: &str = ".frost/content.json";
/// The change that is being made. It is only there if the program ended during it.
const CHANGE: &str = ".frost/change.json";
/// The last change, so that it can be taken back.
const LAST: &str = ".frost/last.json";
const INCOMING: &str = ".frost/incoming";
const PREVIOUS: &str = ".frost/previous";
const OFF: &str = ".disabled";
/// No sane mod needs more others than this.
const MOST: usize = 100;

/// One file that came from a marketplace.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Entry {
    kind: Kind,
    /// Without the ending of files that are off.
    file: String,
    source: Source,
    project: String,
    release: String,
    title: String,
    number: String,
    sha512: String,
    size: u64,
    /// The player chose it. Otherwise another one needed it.
    asked: bool,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct Change {
    /// From and to, within the instance.
    moves: Vec<(String, String)>,
    record: Vec<Entry>,
}

/// A file in the instance, whoever put it there.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Installed {
    pub name: String,
    pub title: String,
    pub version: String,
    pub size_bytes: u64,
    pub enabled: bool,
    pub source: Option<Source>,
    pub project: Option<String>,
    /// Another mod needed it.
    pub brought: bool,
    /// The launcher put it there and keeps it.
    pub fixed: bool,
    /// Those that a mod is made for.
    pub loaders: Vec<Loader>,
    /// Only for mods in Frost Native.
    pub status: Option<Status>,
    pub note: Option<String>,
    pub problem: Option<Finding>,
}

/// What an update says that has found nothing.
pub const UP_TO_DATE: &str = "Everything is up to date.";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Update {
    pub file: String,
    pub title: String,
    pub from: String,
    pub to: String,
    #[serde(skip)]
    kind: Kind,
    #[serde(skip)]
    release: Release,
}

pub struct Store<'a> {
    pub folder: &'a Path,
    pub minecraft: &'a str,
    /// None: no mods.
    pub loader: Option<Loader>,
    pub native: bool,
    /// Files in `mods` that somebody else looks after.
    pub fixed: &'a [String],
    pub market: Modrinth<'a>,
}

fn disk(what: &str) -> impl Fn(io::Error) -> Problem {
    move |error| Problem::Disk(format!("{what}: {error}"))
}

fn refused<T>(text: impl Into<String>) -> Result<T> {
    Err(Problem::Refused(text.into()))
}

fn load<T: Default + for<'de> Deserialize<'de>>(file: &Path) -> T {
    fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn save(file: &Path, value: &impl Serialize) -> io::Result<()> {
    let new = file.with_extension("new");
    fs::write(&new, serde_json::to_vec_pretty(value)?)?;
    fs::rename(new, file)
}

/// Virus scanners open new files for a moment, and Windows refuses to move them then.
fn shift(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is there already", to.display())));
    }
    let mut attempt = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && attempt < 10 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(20 * attempt));
            }
            result => return result,
        }
    }
}

fn take_back(folder: &Path, change: &Change) -> io::Result<()> {
    for (from, to) in change.moves.iter().rev() {
        let (from, to) = (folder.join(from), folder.join(to));
        if to.exists() && !from.exists() {
            shift(&to, &from)?;
        }
    }
    save(&folder.join(RECORD), &change.record)
}

/// Takes back a change that was interrupted. Has to be called before a game starts. True if there was one.
pub fn recover(folder: &Path) -> Result<bool> {
    let file = folder.join(CHANGE);
    if !file.exists() {
        return Ok(false);
    }
    let failed = "An interrupted change of the mods could not be taken back";
    let bytes = fs::read(&file).map_err(disk(failed))?;
    // It is moved to its place whole, so it is never half written.
    let change: Change = serde_json::from_slice(&bytes).map_err(|e| Problem::Disk(format!("{failed}: {e}")))?;
    take_back(folder, &change).map_err(disk(failed))?;
    fs::remove_file(file).map_err(disk(failed))?;
    Ok(true)
}

fn is_on(name: &str) -> bool {
    !name.ends_with(OFF)
}

fn plain_name(name: &str) -> &str {
    name.strip_suffix(OFF).unwrap_or(name)
}

/// A stable release if there is one, otherwise the newest preview.
fn best(mut releases: Vec<Release>) -> Option<Release> {
    let at = releases.iter().position(|r| r.channel == "release").unwrap_or(0);
    (!releases.is_empty()).then(|| releases.swap_remove(at))
}

impl Store<'_> {
    fn at(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    fn record(&self) -> Vec<Entry> {
        load(&self.at(RECORD))
    }

    /// The files of one kind, with the ending of those that are off.
    fn files(&self, kind: Kind) -> Result<Vec<(String, u64)>> {
        let Some((folder, ending)) = kind.place() else { return Ok(Vec::new()) };
        let entries = match fs::read_dir(self.at(folder)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            other => other.map_err(disk(&format!("Could not read the {folder} folder")))?,
        };
        let mut files = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let fits = Path::new(plain_name(&name)).extension().is_some_and(|e| e.eq_ignore_ascii_case(ending));
            if let Ok(facts) = entry.metadata()
                && fits
                && facts.is_file()
            {
                files.push((name, facts.len()));
            }
        }
        files.sort_by_key(|(name, _)| name.to_lowercase());
        Ok(files)
    }

    fn place(&self) -> Option<Place> {
        let loader = self.loader?;
        Some(Place { minecraft: self.minecraft.to_owned(), loader, loader_version: None, native: self.native })
    }

    /// The facts of the mods that are on.
    fn mods_on(&self, without: &HashSet<String>) -> Result<Vec<ModFile>> {
        let Some(loader) = self.loader else { return Ok(Vec::new()) };
        let on = self.files(Kind::Mod)?.into_iter().map(|(name, _)| name).filter(|name| is_on(name) && !without.contains(name));
        let facts = on.filter_map(|name| frost_resolver::read_file(&self.at("mods").join(name), loader).ok());
        // In Frost Native each loader has a Minecraft of its own, so its mods do not meet those of others.
        Ok(facts.filter(|m| !self.native || m.runs_on(loader)).collect())
    }

    pub fn list(&self, kind: Kind) -> Result<Vec<Installed>> {
        let record = self.record();
        let place = self.place().filter(|_| kind == Kind::Mod);
        let problems = match &place {
            Some(place) => resolve(&self.mods_on(&HashSet::new())?, place),
            None => Vec::new(),
        };
        let folder = kind.place().map_or("", |(folder, _)| folder);
        let show = |(name, size): (String, u64)| {
            let entry = record.iter().find(|e| e.kind == kind && e.file == plain_name(&name) && e.size == size);
            let path = self.at(folder).join(&name);
            let facts = place.as_ref().and_then(|p| frost_resolver::read_file(&path, p.loader).ok());
            let known = facts.as_ref().zip(place.as_ref()).filter(|_| self.native).map(|(m, place)| status(m, place));
            let of_jar = |get: fn(&ModFile) -> &String| facts.as_ref().map(get).cloned();
            Installed {
                title: entry.map(|e| e.title.clone()).or(of_jar(|m| &m.name)).unwrap_or_else(|| plain_name(&name).to_owned()),
                version: entry.map(|e| e.number.clone()).or(of_jar(|m| &m.version)).unwrap_or_default(),
                size_bytes: size,
                enabled: is_on(&name),
                source: entry.map(|e| e.source),
                project: entry.map(|e| e.project.clone()),
                brought: entry.is_some_and(|e| !e.asked),
                loaders: facts.as_ref().map(|m| m.loaders.clone()).unwrap_or_default(),
                fixed: kind == Kind::Mod && self.fixed.contains(&name),
                status: known.as_ref().map(|k| k.0),
                note: known.map(|k| k.1),
                problem: problems.iter().find(|f| f.file == name && f.level != Level::Note).cloned(),
                name,
            }
        };
        Ok(self.files(kind)?.into_iter().map(show).collect())
    }

    /// Looks up files that somebody put there by hand, or that came with a modpack.
    fn identify(&self) -> Result<Vec<Entry>> {
        let mut record = self.record();
        let mut unknown = Vec::new();
        let mut there = HashSet::new();
        for kind in [Kind::Mod, Kind::Shader, Kind::ResourcePack] {
            let folder = kind.place().map_or("", |(folder, _)| folder);
            for (name, size) in self.files(kind)? {
                let file = plain_name(&name).to_owned();
                if !record.iter().any(|e| e.kind == kind && e.file == file && e.size == size) {
                    let hash = sha512(&self.at(folder).join(&name)).map_err(disk(&format!("Could not read {name}")))?;
                    unknown.push((kind, file.clone(), size, hash));
                }
                there.insert((kind.place(), file));
            }
        }
        record.retain(|e| {
            there.contains(&(e.kind.place(), e.file.clone())) && !unknown.iter().any(|u| u.0 == e.kind && u.1 == e.file)
        });
        let hashes: Vec<_> = unknown.iter().map(|u| u.3.clone()).collect();
        let known = self.market.known(&hashes)?;
        let projects: Vec<_> = known.values().map(|r| r.project.clone()).collect();
        let titles = self.market.titles(&projects)?;
        for (kind, file, size, sha512) in unknown {
            if let Some(release) = known.get(&sha512) {
                let title = titles.get(&release.project).cloned().unwrap_or_else(|| release.name.clone());
                record.push(Entry { size, sha512, ..entry(kind, release, file, title, true) });
            }
        }
        if !hashes.is_empty() {
            fs::create_dir_all(self.at(OWN)).and_then(|()| save(&self.at(RECORD), &record)).map_err(disk("Could not write"))?;
        }
        Ok(record)
    }

    /// Whether a change may touch it. In Frost Native a mod can be there for two loaders at once.
    fn is_own(&self, e: &Entry) -> bool {
        let Some(loader) = self.loader.filter(|_| self.native && e.kind == Kind::Mod) else { return true };
        let path = self.at("mods").join(&e.file);
        let path = if path.exists() { path } else { self.at("mods").join(format!("{}{OFF}", e.file)) };
        frost_resolver::read_file(&path, loader).map_or(true, |m| m.runs_on(loader))
    }

    fn newest_for(&self, project: &str, kind: Kind) -> Result<Release> {
        let loader = self.loader.filter(|_| kind == Kind::Mod).map(Loader::word);
        if let Some(release) = best(self.market.releases(project, Some(self.minecraft), loader)?) {
            return Ok(release);
        }
        let title = self.market.titles(&[project.to_owned()])?.remove(project).unwrap_or_else(|| project.to_owned());
        let for_loader = self.loader.filter(|_| kind == Kind::Mod).map(|l| format!(" for {}", l.label())).unwrap_or_default();
        refused(format!("There is no version of {title}{for_loader} on Minecraft {}.", self.minecraft))
    }

    /// Installs a project, or another release of it, with what it needs. Returns a sentence about the result.
    pub fn install(&self, kind: Kind, project: &str, release: Option<&str>) -> Result<String> {
        if kind.place().is_none() || kind == Kind::Mod && self.loader.is_none() {
            return refused("This instance has no mod loader, so it cannot use mods.");
        }
        let main = match release {
            Some(id) => self.market.release(id)?,
            None => self.newest_for(project, kind)?,
        };
        if main.project != project {
            return refused("This version belongs to another project.");
        }
        let fits = main.minecraft_versions.iter().any(|v| v == self.minecraft);
        if !fits {
            return refused(format!("{} is not for Minecraft {}.", main.name, self.minecraft));
        }
        self.put(vec![(kind, main)])
    }

    /// Files with a newer release for this instance.
    pub fn updates(&self) -> Result<Vec<Update>> {
        let record = self.identify()?;
        let mut updates = Vec::new();
        for kind in [Kind::Mod, Kind::Shader, Kind::ResourcePack] {
            let own: Vec<_> =
                record.iter().filter(|e| e.kind == kind && !self.fixed.contains(&e.file) && self.is_own(e)).collect();
            let hashes: Vec<_> = own.iter().map(|e| e.sha512.clone()).collect();
            let loader = self.loader.filter(|_| kind == Kind::Mod).map(Loader::word);
            let newest = self.market.newest(&hashes, self.minecraft, loader)?;
            let changed: Vec<_> = own.iter().filter(|e| newest.get(&e.sha512).is_some_and(|r| r.id != e.release)).collect();
            let old = self.market.known(&changed.iter().map(|e| e.sha512.clone()).collect::<Vec<_>>())?;
            for e in changed {
                let release = &newest[&e.sha512];
                // "Newest" can be an older one, if the file that is there was made for another version of Minecraft.
                let is_newer = old.get(&e.sha512).is_none_or(|old| old.published < release.published);
                // Whoever has a stable release does not want a preview.
                let is_wanted = release.channel == "release" || old.get(&e.sha512).is_some_and(|old| old.channel != "release");
                if is_newer && is_wanted {
                    updates.push(Update {
                        file: e.file.clone(),
                        title: e.title.clone(),
                        from: e.number.clone(),
                        to: release.number.clone(),
                        kind,
                        release: release.clone(),
                    });
                }
            }
        }
        Ok(updates)
    }

    /// Installs the updates of these files, or all.
    pub fn update(&self, files: &[String]) -> Result<String> {
        let wanted = self.updates()?.into_iter().filter(|u| files.is_empty() || files.contains(&u.file));
        let releases: Vec<_> = wanted.map(|u| (u.kind, u.release)).collect();
        if releases.is_empty() { Ok(UP_TO_DATE.to_owned()) } else { self.put(releases) }
    }

    /// Adds what the releases need, downloads all, looks whether it fits together, and moves it to its place.
    fn put(&self, wanted: Vec<(Kind, Release)>) -> Result<String> {
        let record = self.identify()?;
        let own: Vec<_> = record.iter().filter(|e| self.is_own(e)).collect();
        let has = |project: &str| own.iter().find(|e| e.project == project).copied();
        let asked = wanted.len();
        let mut chosen = wanted;
        let mut at = 0;
        while at < chosen.len() {
            let (kind, needs) = (chosen[at].0, chosen[at].1.needs.clone());
            at += 1;
            // What a pack of pictures needs is a wish, and may be of any kind.
            for need in needs.iter().filter(|_| kind == Kind::Mod) {
                let release = match need {
                    Wanted::Project(id) if has(id).is_some() || chosen.iter().any(|(_, r)| r.project == *id) => continue,
                    Wanted::Project(id) => self.newest_for(id, Kind::Mod)?,
                    Wanted::Release(id) => self.market.release(id)?,
                };
                let known = has(&release.project).is_some() || chosen.iter().any(|(_, r)| r.project == release.project);
                if !known {
                    chosen.push((Kind::Mod, release));
                }
                if chosen.len() > MOST {
                    return refused("This needs far too many other projects.");
                }
            }
        }
        let projects: Vec<_> = chosen.iter().flat_map(|(_, r)| r.refuses.iter().chain([&r.project])).cloned().collect();
        let titles = self.market.titles(&projects)?;
        let title = |id: &str| titles.get(id).cloned().unwrap_or_else(|| id.to_owned());
        for (_, release) in &chosen {
            if let Some(enemy) =
                release.refuses.iter().find(|id| has(id).is_some() || chosen.iter().any(|(_, r)| r.project == **id))
            {
                return refused(format!("{} does not work together with {}.", title(&release.project), title(enemy)));
            }
            if let Some(e) = has(&release.project) {
                if self.fixed.contains(&e.file) {
                    return refused(format!("The launcher looks after {} in this instance.", e.title));
                }
                if e.release == release.id && chosen.len() == 1 {
                    return refused(format!("{} {} is installed already.", e.title, e.number));
                }
            }
        }

        let incoming = self.at(INCOMING);
        self.clear(INCOMING)?;
        let files: Vec<Remote> = chosen.iter().map(|(_, r)| r.file.clone()).collect();
        self.market.web.fetch(&files, &incoming)?;

        let mut moves = Vec::new();
        let mut after = record.clone();
        let mut gone = HashSet::new();
        for (i, (kind, release)) in chosen.iter().enumerate() {
            let folder = kind.place().map_or("", |(folder, _)| folder);
            let mut off = "";
            let mut was_asked = i < asked;
            for &old in own.iter().filter(|e| e.project == release.project && e.kind == *kind) {
                let name = if self.at(folder).join(&old.file).exists() { old.file.clone() } else { format!("{}{OFF}", old.file) };
                off = if is_on(&name) { "" } else { OFF };
                was_asked = old.asked;
                moves.push((format!("{folder}/{name}"), format!("{PREVIOUS}/{name}")));
                gone.insert(name);
                after.retain(|e| e != old);
            }
            let name = &release.file.name;
            moves.push((format!("{INCOMING}/{name}"), format!("{folder}/{name}{off}")));
            after.push(entry(*kind, release, name.clone(), title(&release.project), was_asked));
        }
        self.check(&chosen, &gone)?;
        self.apply(moves, record, &after)?;

        let name = |(_, r): &(Kind, Release)| format!("{} {}", title(&r.project), r.number);
        let (main, others) = chosen.split_at(asked);
        let main = if main.len() > 3 {
            format!("{} projects", main.len())
        } else {
            main.iter().map(name).collect::<Vec<_>>().join(", ")
        };
        let others: Vec<_> = others.iter().map(|(_, r)| title(&r.project)).collect();
        let with = if others.is_empty() { String::new() } else { format!(", with {}", others.join(", ")) };
        Ok(format!("{main} installed{with}."))
    }

    /// Refuses a set of mods that would not start, if the present one does.
    fn check(&self, chosen: &[(Kind, Release)], gone: &HashSet<String>) -> Result<()> {
        let Some(place) = self.place() else { return Ok(()) };
        let mut mods = self.mods_on(gone)?;
        let stops =
            |mods: &[ModFile]| -> Vec<Finding> { resolve(mods, &place).into_iter().filter(|f| f.level == Level::Stop).collect() };
        let before: HashSet<_> = stops(&self.mods_on(&HashSet::new())?).into_iter().map(|f| f.what).collect();
        for (_, release) in chosen.iter().filter(|(kind, _)| *kind == Kind::Mod) {
            let file = self.at(INCOMING).join(&release.file.name);
            match frost_resolver::read_file(&file, place.loader) {
                Ok(facts) => mods.push(facts),
                Err(reason) => return refused(format!("{} cannot be used. {reason}", release.name)),
            }
        }
        match stops(&mods).into_iter().find(|f| !before.contains(&f.what)) {
            Some(new) => refused(format!("Nothing was changed. {} {}", new.what, new.help)),
            None => Ok(()),
        }
    }

    /// An empty folder of Frost's own.
    fn clear(&self, folder: &str) -> Result<()> {
        let path = self.at(folder);
        match fs::remove_dir_all(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => fs::create_dir_all(&path),
        }
        .map_err(disk("Could not prepare Frost's folder in the instance"))
    }

    fn apply(&self, moves: Vec<(String, String)>, before: Vec<Entry>, after: &[Entry]) -> Result<()> {
        self.clear(PREVIOUS)?;
        let _ = fs::remove_file(self.at(LAST));
        let change = Change { moves, record: before };
        save(&self.at(CHANGE), &change).map_err(disk("Could not write"))?;
        let done = (|| {
            for (from, to) in &change.moves {
                let to = self.at(to);
                to.parent().map_or(Ok(()), fs::create_dir_all)?;
                shift(&self.at(from), &to)?;
            }
            save(&self.at(RECORD), &after)
        })();
        if let Err(error) = done {
            recover(self.folder)?;
            return Err(Problem::Disk(format!("Nothing was changed, because a file could not be moved: {error}")));
        }
        fs::rename(self.at(CHANGE), self.at(LAST)).map_err(disk("Could not finish the change"))
    }

    pub fn can_undo(&self) -> bool {
        self.at(LAST).exists()
    }

    /// Takes back the last installation, update or removal.
    pub fn undo(&self) -> Result<()> {
        let change: Change = load(&self.at(LAST));
        let is_whole = change.moves.iter().all(|(from, to)| self.at(to).exists() && !self.at(from).exists());
        if change.moves.is_empty() || !is_whole {
            return refused("The last change cannot be taken back, because its files have changed since.");
        }
        fs::rename(self.at(LAST), self.at(CHANGE)).map_err(disk("Could not take back the change"))?;
        recover(self.folder).map(|_| ())
    }

    fn find(&self, kind: Kind, name: &str) -> Result<&'static str> {
        let folder = kind.place().map(|(folder, _)| folder);
        match folder {
            Some(folder) if is_plain(name) && self.files(kind)?.iter().any(|(file, _)| file == name) => Ok(folder),
            _ => refused("This file is gone."),
        }
    }

    /// Which mods stop working without this file.
    pub fn needed_by(&self, name: &str) -> Result<Vec<String>> {
        let Some(place) = self.place() else { return Ok(Vec::new()) };
        let broken = |mods: &[ModFile]| -> HashSet<String> {
            resolve(mods, &place).into_iter().filter(|f| f.missing.is_some()).map(|f| f.file).collect()
        };
        let before = broken(&self.mods_on(&HashSet::new())?);
        let mods = self.mods_on(&HashSet::from([name.to_owned()]))?;
        let after = broken(&mods);
        Ok(mods.into_iter().filter(|m| after.contains(&m.file) && !before.contains(&m.file)).map(|m| m.name).collect())
    }

    /// Takes a file out. It can be taken back until the next change.
    pub fn remove(&self, kind: Kind, name: &str) -> Result<()> {
        let folder = self.find(kind, name)?;
        if kind == Kind::Mod && self.fixed.iter().any(|f| f == name) {
            return refused("The launcher looks after this file.");
        }
        let before = self.record();
        let after: Vec<_> = before.iter().filter(|e| e.kind != kind || e.file != plain_name(name)).cloned().collect();
        self.apply(vec![(format!("{folder}/{name}"), format!("{PREVIOUS}/{name}"))], before, &after)
    }

    /// Turns a file on or off, by its ending.
    pub fn switch(&self, kind: Kind, name: &str, on: bool) -> Result<()> {
        let folder = self.at(self.find(kind, name)?);
        if kind == Kind::Mod && self.fixed.iter().any(|f| f == name) {
            return refused("The launcher looks after this file.");
        }
        if is_on(name) == on {
            return Ok(());
        }
        let new = if on { plain_name(name).to_owned() } else { format!("{name}{OFF}") };
        shift(&folder.join(name), &folder.join(new)).map_err(disk("The file could not be renamed"))
    }

    /// Puts a modpack into an instance that is still empty.
    pub fn install_pack(&self, pack: &crate::Pack, archive: &Path) -> Result<String> {
        self.clear(INCOMING)?;
        let mut moves = crate::modpack::unpack(pack, archive, &self.at(INCOMING))?;
        // Numbers instead of names, because two folders can have files of the same name.
        let numbered = pack.files.iter().enumerate().map(|(i, (_, file))| Remote { name: format!("f{i}"), ..file.clone() });
        self.market.web.fetch(&numbered.collect::<Vec<_>>(), &self.at(INCOMING))?;
        // What the pack packs itself counts more than its list, as in other launchers.
        let packed: HashSet<String> = moves.iter().map(|(_, to)| to.clone()).collect();
        let listed = pack.files.iter().enumerate().filter(|(_, (path, _))| !packed.contains(path));
        moves.extend(listed.map(|(i, (path, _))| (format!("f{i}"), path.clone())));
        for (from, to) in &mut moves {
            *from = format!("{INCOMING}/{from}");
            if self.at(to).exists() {
                return refused(format!("The instance has {to} already, so the modpack was not installed."));
            }
        }
        let count = moves.len();
        self.apply(moves, self.record(), &[])?;
        // Names and updates for its mods. Without the network they are looked up another time.
        let known: HashMap<_, _> = self.identify().unwrap_or_default().into_iter().map(|e| (e.file, ())).collect();
        Ok(format!("{} {} installed: {count} files, {} projects.", pack.name, pack.version, known.len()))
    }
}

fn entry(kind: Kind, release: &Release, file: String, title: String, asked: bool) -> Entry {
    Entry {
        kind,
        file,
        source: Source::Modrinth,
        project: release.project.clone(),
        release: release.id.clone(),
        title,
        number: release.number.clone(),
        sha512: release.file.sha512.clone(),
        size: release.file.size,
        asked,
    }
}

#[cfg(test)]
mod tests;
