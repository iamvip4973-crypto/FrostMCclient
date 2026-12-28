//! Frost Discover in the launcher: mods, packs and modpacks.
//!
//! What a change does to an instance is written once for the launcher and the client, in
//! `engine/discover`. Here is how the launcher reaches the network, which instance is meant,
//! and how a modpack becomes an instance.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use frost_discover::modrinth::Modrinth;
use frost_discover::{
    Details, Installed, Page, Problem, Project, Query, Release, Remote, Source, Store, Update, Web,
    names,
};
use serde::{Deserialize, Serialize};
use tokio::runtime::{Builder, Runtime};
use tokio_util::sync::CancellationToken;

pub use frost_discover::Kind;

use crate::catalog::{self, Loader};
use crate::error::{AppError, IoContext, Result};
use crate::folders;
use crate::install::engine::{self, Fetch, Progress};
use crate::install::hash::Hash;
use crate::install::net::Http;
use crate::install::paths::Root;
use crate::install::{Recipe, frost};
use crate::instances::Instance;

/// Changes of the installed files wait for each other.
static CHANGING: Mutex<()> = Mutex::new(());

/// The modpack that an instance is made from, until all its files are in place.
const PACK_WISH: &str = ".frost/pack.json";
const PACK_FILE: &str = ".frost/pack.mrpack";

/// What a task on the Downloads page changes in an instance.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase", tag = "do")]
pub enum Change {
    Add {
        kind: Kind,
        project: String,
        /// None: the newest that fits.
        release: Option<String>,
    },
    /// These files, or all.
    Update { files: Vec<String> },
}

impl From<Problem> for AppError {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Stopped => Self::Cancelled,
            Problem::Network(text) => Self::Network(text),
            Problem::Refused(text) | Problem::Disk(text) => Self::Install(text),
        }
    }
}

fn problem(error: AppError) -> Problem {
    match error {
        AppError::Cancelled => Problem::Stopped,
        error => Problem::Network(error.to_string()),
    }
}

/// Brings answers and files for `frost_discover`, which knows nothing of async code.
struct Courier<'a> {
    http: Http,
    runtime: Runtime,
    progress: &'a Arc<Progress>,
    stop: &'a CancellationToken,
}

impl Web for Courier<'_> {
    fn ask(&self, url: &str, body: Option<&str>) -> frost_discover::Result<Vec<u8>> {
        self.runtime.block_on(async {
            tokio::select! {
                () = self.stop.cancelled() => Err(Problem::Stopped),
                answer = self.http.ask(url, body) => answer.map_err(problem),
            }
        })
    }

    fn fetch(&self, files: &[Remote], folder: &Path) -> frost_discover::Result<()> {
        let fetch = |file: &Remote| {
            Ok(Fetch {
                url: file.url.clone(),
                path: file.name.clone(),
                hash: Hash::sha512(&file.sha512)?,
                size: (file.size > 0).then_some(file.size),
            })
        };
        let files: Result<Vec<_>> = files.iter().map(fetch).collect();
        let done = files.and_then(|files| {
            let root = Arc::new(Root::open(folder)?);
            let download = engine::download(&self.http, &root, files, self.progress, self.stop);
            self.runtime.block_on(download)
        });
        done.map_err(problem)
    }
}

/// Runs `work` with a way to the marketplaces. On a thread of its own, because commands
/// already run inside an async runtime, and those can't be nested.
fn online<T: Send>(
    http: impl FnOnce() -> Result<Http> + Send,
    progress: &Arc<Progress>,
    stop: &CancellationToken,
    work: impl FnOnce(Modrinth) -> Result<T> + Send,
) -> Result<T> {
    let run = || {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|error| AppError::Install(format!("Could not start the download: {error}")))?;
        let http = runtime.block_on(async { http() })?;
        let api = http.endpoints.modrinth.clone();
        let courier = Courier {
            http,
            runtime,
            progress,
            stop,
        };
        work(Modrinth {
            web: &courier,
            api: &api,
        })
    };
    std::thread::scope(|scope| scope.spawn(run).join()).unwrap_or_else(|_| {
        Err(AppError::Install(
            "Something went wrong inside the launcher.".to_owned(),
        ))
    })
}

/// For questions of the interface, which are short and can't be stopped.
fn quick<T: Send>(work: impl FnOnce(Modrinth) -> Result<T> + Send) -> Result<T> {
    online(Http::new, &Arc::default(), &CancellationToken::new(), work)
}

fn check_source(source: Source) -> Result<()> {
    match source.blocked() {
        Some(reason) => Err(AppError::Unavailable(reason.to_owned())),
        None => Ok(()),
    }
}

/// A search result, with what is known about it in Frost Native.
#[derive(Serialize)]
pub struct Found {
    #[serde(flatten)]
    project: Project,
    native: (frost_resolver::Status, String),
}

#[derive(Serialize)]
pub struct Results {
    #[serde(flatten)]
    page: Page,
    found: Vec<Found>,
}

pub fn search(query: &Query) -> Result<Results> {
    check_source(query.source)?;
    if let Some(version) = &query.minecraft_version {
        let loader = match &query.loader {
            Some(id) => Loader::from_id(id)
                .ok_or_else(|| AppError::invalid("loader", "Unknown mod loader."))?,
            None => Loader::Vanilla,
        };
        catalog::check(version, loader)?;
    }
    let mut page = quick(|market| Ok(market.search(query)?))?;
    let found = std::mem::take(&mut page.projects)
        .into_iter()
        .map(|project| Found {
            native: frost_resolver::status_of_project(&project.id),
            project,
        })
        .collect();
    Ok(Results { page, found })
}

#[derive(Serialize)]
pub struct ProjectPage {
    #[serde(flatten)]
    details: Details,
    releases: Vec<Release>,
}

/// The page of a project, with its releases for an instance, or all without one.
pub fn project(
    source: Source,
    id: &str,
    kind: Kind,
    instance: Option<&Instance>,
) -> Result<ProjectPage> {
    check_source(source)?;
    let minecraft = instance.map(|instance| instance.minecraft_version.as_str());
    let loader = instance
        .filter(|_| kind == Kind::Mod)
        .map(|instance| instance.loader.id());
    quick(|market| {
        Ok(ProjectPage {
            details: market.details(id)?,
            releases: market.releases(id, minecraft, loader)?,
        })
    })
}

/// Whether Frost Native plays this instance.
fn is_native(instance: &Instance) -> bool {
    instance.frost_integration
        && frost::NATIVE_VERSIONS.contains(&instance.minecraft_version.as_str())
}

/// The mods that the installation placed, such as Fabric API. A repair would put them back.
pub fn fixed(recipe: Option<&Recipe>) -> Vec<String> {
    let mods = recipe.into_iter().flat_map(|recipe| &recipe.mods);
    mods.filter_map(|placed| placed.path.strip_prefix("mods/").map(str::to_owned))
        .collect()
}

fn with_store<T>(instance: &Instance, market: Modrinth, work: impl FnOnce(&Store) -> T) -> T {
    use frost_resolver::Loader as Known;
    let fixed = fixed(instance.recipe.as_ref());
    work(&Store {
        folder: Path::new(&instance.directory),
        minecraft: &instance.minecraft_version,
        loader: match instance.loader {
            Loader::Vanilla => None,
            Loader::Fabric => Some(Known::Fabric),
            Loader::Forge => Some(Known::Forge),
            Loader::NeoForge => Some(Known::NeoForge),
            Loader::Quilt => Some(Known::Quilt),
        },
        native: is_native(instance),
        fixed: &fixed,
        market,
    })
}

/// For work that needs no network.
struct Nobody;

impl Web for Nobody {
    fn ask(&self, _: &str, _: Option<&str>) -> frost_discover::Result<Vec<u8>> {
        Err(Problem::Network("This works without a network.".to_owned()))
    }

    fn fetch(&self, _: &[Remote], _: &Path) -> frost_discover::Result<()> {
        Err(Problem::Network("This works without a network.".to_owned()))
    }
}

/// Changes the files of an instance without the network. The caller made sure that no task
/// and no game uses them.
pub fn change<T>(
    instance: &Instance,
    work: impl FnOnce(&Store) -> frost_discover::Result<T>,
) -> Result<T> {
    let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let directory = Path::new(&instance.directory);
    folders::verify(directory, &instance.id)?;
    frost_discover::recover(directory)?;
    let market = Modrinth {
        web: &Nobody,
        api: "",
    };
    Ok(with_store(instance, market, work)?)
}

#[derive(Serialize)]
pub struct Contents {
    files: Vec<Installed>,
    /// The last change can be taken back.
    can_undo: bool,
}

/// Lists the files of one kind that are in an instance folder right now.
pub fn installed(instance: &Instance, kind: Kind) -> Result<Contents> {
    folders::verify(Path::new(&instance.directory), &instance.id)?;
    let market = Modrinth {
        web: &Nobody,
        api: "",
    };
    with_store(instance, market, |store| {
        Ok(Contents {
            files: store.list(kind)?,
            can_undo: store.can_undo(),
        })
    })
}

pub fn updates(instance: &Instance) -> Result<Vec<Update>> {
    let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let directory = Path::new(&instance.directory);
    folders::verify(directory, &instance.id)?;
    frost_discover::recover(directory)?;
    quick(|market| Ok(with_store(instance, market, |store| store.updates())?))
}

/// One task of the Downloads page. Returns a sentence about the result.
pub fn run(
    http: impl FnOnce() -> Result<Http> + Send,
    instance: &Instance,
    change: &Change,
    progress: &Arc<Progress>,
    stop: &CancellationToken,
) -> Result<String> {
    let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    frost_discover::recover(Path::new(&instance.directory))?;
    online(http, progress, stop, |market| {
        let done = with_store(instance, market, |store| match change {
            Change::Add {
                kind,
                project,
                release,
            } => store.install(*kind, project, release.as_deref()),
            Change::Update { files } => store.update(files),
        });
        Ok(done?)
    })
}

/// What a new instance for a modpack has to be.
pub struct PackGame {
    pub name: String,
    pub minecraft: String,
    pub loader: Loader,
    pub loader_version: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct PackWish {
    release: String,
}

/// Where the files of a modpack come from.
pub enum PackSource {
    Release(String),
    File(PathBuf),
}

fn pack_loader(id: Option<&str>) -> Result<Loader> {
    match id {
        None => Ok(Loader::Vanilla),
        Some("fabric") => Ok(Loader::Fabric),
        Some(other) => {
            let label = Loader::from_id(other).map_or(other, |loader| loader.label());
            Err(AppError::Install(format!(
                "This modpack is for {label}, which Frost can't install yet."
            )))
        }
    }
}

impl PackSource {
    pub fn look(&self) -> Result<PackGame> {
        match self {
            Self::Release(id) => {
                let (release, titles) = quick(|market| {
                    let release = market.release(id)?;
                    let titles = market.titles(std::slice::from_ref(&release.project))?;
                    Ok((release, titles))
                })?;
                let has_fabric = release.loaders.iter().any(|loader| loader == "fabric");
                let other = release.loaders.first().map(String::as_str);
                Ok(PackGame {
                    name: titles.into_values().next().unwrap_or(release.name),
                    minecraft: release
                        .minecraft_versions
                        .last()
                        .cloned()
                        .unwrap_or_default(),
                    loader: pack_loader(if has_fabric { Some("fabric") } else { other })?,
                    loader_version: None,
                })
            }
            Self::File(path) => game_of(path),
        }
    }

    /// Leaves in a new instance what its installation has to do.
    pub fn leave(&self, directory: &Path) -> Result<()> {
        let context = "Could not prepare the modpack";
        fs::create_dir_all(directory.join(".frost")).context(context)?;
        if let Self::File(path) = self {
            fs::copy(path, directory.join(PACK_FILE)).context(context)?;
        }
        let release = match self {
            Self::Release(id) => id.clone(),
            Self::File(_) => String::new(),
        };
        let wish = serde_json::to_vec(&PackWish { release }).expect("plain data");
        fs::write(directory.join(PACK_WISH), wish).context(context)
    }
}

fn game_of(archive: &Path) -> Result<PackGame> {
    let pack = frost_discover::read_pack(archive)?;
    Ok(PackGame {
        name: pack.name,
        minecraft: pack.minecraft,
        loader: pack_loader(pack.loader.as_ref().map(|(id, _)| id.as_str()))?,
        loader_version: pack.loader.map(|(_, version)| version),
    })
}

/// Whether the modpack of an instance is not complete yet.
pub fn is_pack_open(directory: &Path) -> bool {
    directory.join(PACK_WISH).exists()
}

/// Downloads the modpack of an instance, if it still waits for one, and says which game it
/// needs. Comes before the installation of Minecraft.
pub fn begin_pack(
    http: impl FnOnce() -> Result<Http> + Send,
    directory: &Path,
    progress: &Arc<Progress>,
    stop: &CancellationToken,
) -> Result<Option<PackGame>> {
    if !is_pack_open(directory) {
        return Ok(None);
    }
    let archive = directory.join(PACK_FILE);
    if !archive.exists() {
        let wish = fs::read(directory.join(PACK_WISH)).context("Could not read the modpack")?;
        let wish: PackWish = serde_json::from_slice(&wish)
            .map_err(|_| AppError::Install("The modpack's note is damaged.".to_owned()))?;
        online(http, progress, stop, |market| {
            let file = market.release(&wish.release)?.file;
            let file = Remote {
                name: "pack.mrpack".to_owned(),
                ..file
            };
            Ok(market.web.fetch(&[file], &directory.join(".frost"))?)
        })?;
    }
    game_of(&archive).map(Some)
}

/// Puts the files of the modpack into the instance, after Minecraft was installed.
pub fn finish_pack(
    http: impl FnOnce() -> Result<Http> + Send,
    instance: &Instance,
    progress: &Arc<Progress>,
    stop: &CancellationToken,
) -> Result<Option<String>> {
    let directory = Path::new(&instance.directory);
    if !is_pack_open(directory) {
        return Ok(None);
    }
    let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    frost_discover::recover(directory)?;
    let archive = directory.join(PACK_FILE);
    let pack = frost_discover::read_pack(&archive)?;
    let note = online(http, progress, stop, |market| {
        Ok(with_store(instance, market, |store| {
            store.install_pack(&pack, &archive)
        })?)
    })?;
    fs::remove_file(directory.join(PACK_WISH)).context("Could not finish the modpack")?;
    let _ = fs::remove_file(archive);
    Ok(Some(note))
}

/// Ids come from the window, and become a part of addresses.
pub fn check_id(id: &str) -> Result<()> {
    if names::is_id(id) {
        Ok(())
    } else {
        Err(AppError::NotFound("That project is gone.".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use sha2::{Digest, Sha512};

    use super::*;
    use crate::install::test_server::{Reply, Server};

    /// The logic is tested in `engine/discover`. This is about the way there.
    #[test]
    fn a_pack_is_asked_for_downloaded_and_placed() {
        let server = Server::start();
        let hash: String = Sha512::digest(b"a pack")
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let release = serde_json::json!({
            "id": "r1", "project_id": "p1", "name": "One", "version_number": "1",
            "version_type": "release", "date_published": "2026", "loaders": ["minecraft"],
            "game_versions": ["1.21.11"], "dependencies": [],
            "files": [{"url": server.url("/file"), "filename": "One.zip", "size": 6,
                "primary": true, "hashes": {"sha512": hash}}],
        });
        let releases = "/modrinth/project/p1/version?include_changelog=false\
                        &game_versions=%5B%221.21.11%22%5D";
        server.set(releases, Reply::ok(format!("[{release}]")));
        server.set(
            "/modrinth/projects?ids=%5B%22p1%22%5D",
            Reply::ok(r#"[{"id":"p1","title":"One"}]"#),
        );
        server.set("/file", Reply::ok("a pack"));
        server.set(
            "/modrinth/version_files",
            Reply::ok(format!(r#"{{"{hash}":{release}}}"#)),
        );

        let data = tempfile::tempdir().unwrap();
        let opened = crate::db::open(&data.path().join("launcher.db")).unwrap();
        let connection = opened.connection;
        let input = crate::instances::Input {
            name: "One".into(),
            minecraft_version: "1.21.11".into(),
            loader: Loader::Vanilla,
            loader_version: None,
            java_path: None,
            jvm_args: String::new(),
            memory_mb: 2048,
            frost_integration: false,
            banner: None,
        };
        let instance = crate::instances::create(&connection, data.path(), input, 8192).unwrap();
        let add = |kind, project: &str| {
            let change = Change::Add {
                kind,
                project: project.into(),
                release: None,
            };
            let http = || Ok(Http::for_test(server.endpoints()));
            run(
                http,
                &instance,
                &change,
                &Arc::default(),
                &CancellationToken::new(),
            )
        };
        assert_eq!(add(Kind::ResourcePack, "p1").unwrap(), "One 1 installed.");
        let pack = Path::new(&instance.directory).join("resourcepacks/One.zip");
        assert_eq!(fs::read(&pack).unwrap(), b"a pack");
        let list = installed(&instance, Kind::ResourcePack).unwrap();
        assert!(list.can_undo && list.files[0].title == "One");
        assert!(add(Kind::Mod, "p1").is_err(), "no loader");
        change(&instance, |store| store.undo()).unwrap();
        assert!(!pack.exists());

        // Recognised by its content: a question with a body.
        fs::write(&pack, "a pack").unwrap();
        assert!(
            add(Kind::ResourcePack, "p1")
                .unwrap_err()
                .to_string()
                .contains("already")
        );
        assert_eq!(server.count("/modrinth/version_files", 200), 1);
    }

    #[test]
    fn a_modpack_from_a_file_names_its_game() {
        use std::io::Write;
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("a.mrpack");
        let write = |loader: &str| {
            let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
            zip.start_file(
                "modrinth.index.json",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            write!(
                zip,
                r#"{{"formatVersion":1,"game":"minecraft","name":"Fun","versionId":"1","files":[],
                    "dependencies":{{"minecraft":"1.21.11","{loader}":"0.20.1"}}}}"#
            )
            .unwrap();
            zip.finish().unwrap();
        };
        write("fabric-loader");
        let source = PackSource::File(archive.clone());
        let game = source.look().unwrap();
        assert_eq!((game.name.as_str(), game.loader), ("Fun", Loader::Fabric));
        assert_eq!(game.loader_version.as_deref(), Some("0.20.1"));
        let instance = folder.path().join("instance");
        source.leave(&instance).unwrap();
        assert!(is_pack_open(&instance));
        let nothing = || panic!("the file is there, so there is nothing to ask");
        let found = begin_pack(
            nothing,
            &instance,
            &Arc::default(),
            &CancellationToken::new(),
        );
        assert_eq!(found.unwrap().unwrap().minecraft, "1.21.11");
        write("neoforge");
        let error = source.look().err().unwrap().to_string();
        assert!(error.contains("NeoForge"), "{error}");
    }
}
