//! The commands the frontend may call. Each one converts types and calls a module.
//!
//! All commands are marked `async`, which makes Tauri run them on worker threads, so file
//! copies and database writes never block the window.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, State, Window};
use tauri_plugin_dialog::DialogExt;

use crate::account::{self, Accounts};
use crate::catalog::{self, Catalog, Loader};
use crate::error::{AppError, IoContext, Result};
use crate::install::job::{Context, Kind};
use crate::install::net::Http;
use crate::install::{self, fabric, frost};
use crate::instances::{self, InstallState, Instance};
use crate::launch::command::{self, Choices, Prepared};
use crate::launch::player::Player;
use crate::settings::{self, Settings};
use crate::{content, db, downloads, folders, hardware, java, launch};

/// Everything the commands share.
pub struct Backend {
    context: Context,
    downloads: downloads::Manager,
    games: launch::Manager,
    accounts: Accounts,
    /// Held while a task or a game is started, so neither begins under the other.
    starting: Mutex<()>,
    total_memory_mb: u32,
    /// Shown by the interface when something was repaired at startup.
    notice: Option<String>,
}

impl Backend {
    /// `home` is the launcher's own folder, with the database and, by default, instances.
    /// The listeners hear about every change of the Downloads page and of running games.
    pub fn open(
        home: &Path,
        tasks: Arc<dyn Fn(Vec<downloads::Task>) + Send + Sync>,
        games: Arc<dyn Fn(Vec<launch::Status>) + Send + Sync>,
    ) -> Result<Self> {
        let opened = db::open(&home.join("launcher.db"))?;
        let total_memory_mb = hardware::total_memory_mb()?;
        let context = Context {
            connection: Arc::new(Mutex::new(opened.connection)),
            defaults: Settings::defaults(home, total_memory_mb),
            cache: home.join("cache"),
        };
        let runner = context.clone();
        Ok(Self {
            downloads: downloads::Manager::new(
                Arc::new(move |id, kind, change, progress, stop| {
                    runner.run(Http::new, id, kind, change, progress, stop)
                }),
                tasks,
            ),
            games: launch::Manager::new(games),
            accounts: Accounts::open(home.join("account.bin"))?,
            starting: Mutex::default(),
            context,
            total_memory_mb,
            notice: opened.quarantined.map(|path| {
                format!(
                    "The launcher database was damaged, so Frost started with an empty one. Your \
					 instance folders are untouched. The damaged file was kept at {}.",
                    path.display()
                )
            }),
        })
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.context.connection()
    }

    /// Files must not change under a running installation or game.
    fn check_idle(&self, id: &str, name: &str) -> Result<()> {
        if self.games.is_open(id) {
            return Err(AppError::Busy(format!(
                "{name} is running. Close the game first."
            )));
        }
        match self.downloads.open_kind(id) {
            Some(_) => Err(AppError::Busy(format!(
                "Frost is working on the files of {name}. Wait until that is done, or cancel it on \
                 the Downloads page."
            ))),
            None => Ok(()),
        }
    }

    fn start(&self, id: &str, kind: Kind) -> Result<()> {
        let _starting = self.starting.lock().unwrap_or_else(PoisonError::into_inner);
        let instance = instances::get(&self.connection(), id)?;
        folders::verify(Path::new(&instance.directory), id)?;
        // Looking at the files of a running game does no harm.
        if kind != Kind::Check {
            self.check_idle(id, &instance.name)?;
        }
        self.downloads.add(id, &instance.name, kind)
    }

    /// Changes files of an instance at once, without a task.
    fn change<T>(
        &self,
        id: &str,
        work: impl FnOnce(&frost_discover::Store) -> frost_discover::Result<T>,
    ) -> Result<T> {
        let _starting = self.starting.lock().unwrap_or_else(PoisonError::into_inner);
        let instance = instances::get(&self.connection(), id)?;
        self.check_idle(id, &instance.name)?;
        content::change(&instance, work)
    }

    /// Makes an instance for a modpack and starts its installation.
    fn install_pack(&self, source: &content::PackSource) -> Result<Instance> {
        let game = source.look()?;
        let data_dir = self.data_dir()?;
        let input = instances::Input {
            name: instances::free_name(&self.connection(), &game.name)?,
            minecraft_version: game.minecraft,
            loader: game.loader,
            loader_version: game.loader_version,
            java_path: None,
            jvm_args: String::new(),
            memory_mb: self.settings()?.default_memory_mb,
            frost_integration: false,
            banner: None,
        };
        let connection = self.connection();
        let instance = instances::create(&connection, &data_dir, input, self.total_memory_mb)?;
        drop(connection);
        source.leave(Path::new(&instance.directory))?;
        self.start(&instance.id, Kind::Install)?;
        Ok(instance)
    }

    /// Who plays. Asks Microsoft when the player wants to be online.
    async fn player(&self) -> Result<Player> {
        let settings = self.settings()?;
        match self.accounts.offline() {
            Some(player) if settings.play_offline => Ok(player),
            Some(_) => self.accounts.online().await.map_err(|error| match error {
                AppError::Network(message) => AppError::Network(format!(
                    "{message} You can still play: turn on \"Play offline\" under your name."
                )),
                other => other,
            }),
            None => Err(AppError::SignIn(
                "Sign in with Microsoft first. After that you can also play offline.".to_owned(),
            )),
        }
    }

    /// Starts the installed game.
    fn play(&self, id: &str, player: &Player) -> Result<()> {
        let _starting = self.starting.lock().unwrap_or_else(PoisonError::into_inner);
        let instance = instances::get(&self.connection(), id)?;
        self.check_idle(id, &instance.name)?;
        let directory = Path::new(&instance.directory);
        folders::verify(directory, id)?;
        if content::is_pack_open(directory) {
            return Err(AppError::Launch(format!(
                "The modpack of {} isn't complete. Install it again.",
                instance.name
            )));
        }
        // A power cut can have left half of a change.
        frost_discover::recover(directory)?;
        let recipe = match (instance.install_state, &instance.recipe) {
            (InstallState::Installed, Some(recipe)) => recipe,
            (InstallState::RepairRequired, _) => {
                return Err(AppError::Launch(format!(
                    "{} has to be repaired before it can start.",
                    instance.name
                )));
            }
            _ => {
                return Err(AppError::Launch(format!(
                    "{} has to be installed before it can start.",
                    instance.name
                )));
            }
        };
        let newer = frost::renew(directory, recipe, frost::payload(&recipe.minecraft)?)?;
        if let Some(newer) = &newer {
            log::info!("{id} now has the Frost Native of this launcher");
            instances::set_install(
                &self.connection(),
                id,
                InstallState::Installed,
                None,
                Some(newer),
            )?;
        }
        let recipe = newer.as_ref().unwrap_or(recipe);
        let choices = Choices {
            player,
            memory_mb: instance.memory_mb,
            jvm_args: &instance.jvm_args,
            banner: instance.banner.as_deref(),
        };
        let invocation = match command::prepare(directory, recipe, &choices)? {
            Prepared::Ready(invocation) => invocation,
            Prepared::Incomplete(problems) => {
                let reason = problems.describe();
                let state = InstallState::RepairRequired;
                let connection = self.connection();
                instances::set_install(&connection, id, state, Some(&reason), Some(recipe))?;
                return Err(AppError::Launch(format!(
                    "{} can't start: {reason} A repair fixes this.",
                    instance.name
                )));
            }
        };
        log::info!(
            "starting Minecraft {} in {id} with {} and {} MB",
            recipe.minecraft,
            invocation.program.display(),
            instance.memory_mb
        );
        let command = invocation.command();
        self.games
            .start(id, &instance.name, player, directory, command)?;
        instances::set_played(&self.connection(), id)
    }

    pub fn settings(&self) -> Result<Settings> {
        settings::load(&self.connection(), &self.context.defaults)
    }

    /// The folder for new instances, checked right before it is used.
    fn data_dir(&self) -> Result<PathBuf> {
        let path = PathBuf::from(self.settings()?.data_dir);
        folders::check_data_dir(&path)?;
        Ok(path)
    }
}

/// The backend, or the reason it could not start. The window opens either way, so the
/// user gets an explanation instead of a program that silently fails to start.
pub struct Startup(pub std::result::Result<Backend, String>);

impl Startup {
    fn backend(&self) -> Result<&Backend> {
        self.0
            .as_ref()
            .map_err(|message| AppError::Startup(message.clone()))
    }
}

#[derive(Serialize)]
pub struct AppInfo {
    version: &'static str,
    notice: Option<String>,
    memory_total_mb: u32,
}

#[derive(Serialize)]
pub struct InstanceList {
    instances: Vec<Instance>,
    active_id: Option<String>,
}

#[tauri::command(async)]
pub fn app_info(startup: State<'_, Startup>) -> Result<AppInfo> {
    let backend = startup.backend()?;
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        notice: backend.notice.clone(),
        memory_total_mb: backend.total_memory_mb,
    })
}

#[tauri::command(async)]
pub fn catalog() -> Arc<Catalog> {
    catalog::catalog()
}

/// Loads the official version lists. Keeps the known ones when there is no network.
#[tauri::command]
pub async fn catalog_refresh(startup: State<'_, Startup>) -> Result<Arc<Catalog>> {
    let cache = &startup.backend()?.context.cache;
    Ok(catalog::refresh(&Http::new()?, cache).await)
}

#[derive(Serialize)]
pub struct FabricLoader {
    version: String,
    stable: bool,
    /// Tested with Frost modules.
    frost: bool,
}

#[tauri::command]
pub async fn fabric_loaders(
    startup: State<'_, Startup>,
    minecraft_version: String,
) -> Result<Vec<FabricLoader>> {
    let cache = &startup.backend()?.context.cache;
    catalog::check(&minecraft_version, Loader::Fabric)?;
    let loaders = fabric::loaders(&Http::new()?, cache, &minecraft_version).await?;
    Ok(loaders
        .into_iter()
        .map(|loader| FabricLoader {
            frost: catalog::frost_compatible(&minecraft_version, Loader::Fabric)
                && frost::VERIFIED_LOADERS.contains(&loader.version.as_str()),
            version: loader.version,
            stable: loader.stable,
        })
        .collect())
}

/// Puts the installation on the Downloads page. Progress arrives as "downloads" events.
#[tauri::command(async)]
pub fn instance_install(startup: State<'_, Startup>, id: String) -> Result<()> {
    startup.backend()?.start(&id, Kind::Install)
}

#[tauri::command(async)]
pub fn instance_repair(startup: State<'_, Startup>, id: String) -> Result<()> {
    startup.backend()?.start(&id, Kind::Repair)
}

#[tauri::command(async)]
pub fn instance_check(startup: State<'_, Startup>, id: String) -> Result<()> {
    startup.backend()?.start(&id, Kind::Check)
}

#[tauri::command(async)]
pub fn instances_list(startup: State<'_, Startup>) -> Result<InstanceList> {
    let backend = startup.backend()?;
    let (mut instances, active_id) = {
        let connection = backend.connection();
        (
            instances::list(&connection)?,
            settings::active_instance(&connection)?,
        )
    };
    for instance in &mut instances {
        let open = backend.downloads.open_kind(&instance.id);
        if open.is_some_and(|kind| !matches!(kind, Kind::Check | Kind::Content)) {
            instance.install_state = InstallState::Installing;
            instance.install_error = None;
        }
    }
    Ok(InstanceList {
        instances,
        active_id,
    })
}

#[tauri::command(async)]
pub fn instance_create(startup: State<'_, Startup>, input: instances::Input) -> Result<Instance> {
    let backend = startup.backend()?;
    let data_dir = backend.data_dir()?;
    instances::create(
        &backend.connection(),
        &data_dir,
        input,
        backend.total_memory_mb,
    )
}

#[tauri::command(async)]
pub fn instance_update(
    startup: State<'_, Startup>,
    id: String,
    input: instances::Input,
) -> Result<Instance> {
    let backend = startup.backend()?;
    let connection = backend.connection();
    let instance = instances::get(&connection, &id)?;
    if input.touches_files(&instance) {
        backend.check_idle(&id, &instance.name)?;
    }
    instances::update(&connection, &id, input, backend.total_memory_mb)
}

#[tauri::command(async)]
pub fn instance_duplicate(startup: State<'_, Startup>, id: String) -> Result<Instance> {
    let backend = startup.backend()?;
    let data_dir = backend.data_dir()?;
    let name = instances::get(&backend.connection(), &id)?.name;
    backend.check_idle(&id, &name)?;
    let duplicate = instances::prepare_duplicate(&backend.connection(), &data_dir, &id)?;
    duplicate.copy_files()?;
    instances::finish_duplicate(&backend.connection(), duplicate)
}

#[tauri::command(async)]
pub fn instance_delete(startup: State<'_, Startup>, id: String, keep_files: bool) -> Result<()> {
    let backend = startup.backend()?;
    let connection = backend.connection();
    let name = instances::get(&connection, &id)?.name;
    backend.check_idle(&id, &name)?;
    instances::delete(&connection, &id, keep_files, |directory| {
        trash::delete(directory).map_err(|error| {
            log::error!("recycle bin refused {}: {error}", directory.display());
            AppError::Unsafe(
                "Windows could not move the folder to the Recycle Bin. Close anything that uses \
				 its files and try again."
                    .to_owned(),
            )
        })
    })
}

#[tauri::command(async)]
pub fn instance_activate(startup: State<'_, Startup>, id: String) -> Result<()> {
    instances::activate(&startup.backend()?.connection(), &id)
}

/// Opens an instance folder in the file manager. Takes an id, never a path.
#[tauri::command(async)]
pub fn instance_open_folder(startup: State<'_, Startup>, id: String) -> Result<()> {
    let instance = instances::get(&startup.backend()?.connection(), &id)?;
    let directory = Path::new(&instance.directory);
    folders::verify(directory, &id)?;
    show(directory.as_ref(), "Could not open the file manager")
}

/// Shows a checked folder or web page outside of the launcher.
fn show(what: &std::ffi::OsStr, problem: &str) -> Result<()> {
    let program = if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    let started = std::process::Command::new(program).arg(what).spawn();
    started.context(problem).map(drop)
}

#[tauri::command(async)]
pub fn settings_get(startup: State<'_, Startup>) -> Result<Settings> {
    startup.backend()?.settings()
}

#[tauri::command(async)]
pub fn settings_update(startup: State<'_, Startup>, settings: Settings) -> Result<Settings> {
    let backend = startup.backend()?;
    settings::save(
        &mut backend.connection(),
        &backend.context.defaults,
        settings,
        backend.total_memory_mb,
    )
}

#[tauri::command(async)]
pub fn settings_reset(startup: State<'_, Startup>) -> Result<Settings> {
    let backend = startup.backend()?;
    settings::reset(&backend.connection(), &backend.context.defaults)
}

/// Shows the Windows file picker. Returns None when the user cancels.
#[tauri::command(async)]
pub fn settings_pick_java(app: AppHandle, window: Window) -> Option<String> {
    let picker = app
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose javaw.exe");
    let picker = if cfg!(windows) {
        picker.add_filter("Java", &["exe"])
    } else {
        picker
    };
    picker.blocking_pick_file().map(|path| path.to_string())
}

#[tauri::command(async)]
pub fn settings_pick_data_dir(app: AppHandle, window: Window) -> Option<String> {
    app.dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose a folder for new instances")
        .blocking_pick_folder()
        .map(|path| path.to_string())
}

#[tauri::command(async)]
pub fn hardware_info() -> Result<hardware::Hardware> {
    hardware::read()
}

#[tauri::command(async)]
pub fn java_runtimes(startup: State<'_, Startup>) -> Result<Vec<java::JavaRuntime>> {
    let data_dir = startup.backend()?.settings()?.data_dir;
    Ok(java::discover(&install::runtimes_in(Path::new(&data_dir))))
}

#[tauri::command(async)]
pub fn content_search(query: frost_discover::Query) -> Result<content::Results> {
    content::search(&query)
}

/// The page of a project. With an instance, only the releases that fit it.
#[tauri::command(async)]
pub fn content_project(
    startup: State<'_, Startup>,
    source: frost_discover::Source,
    project: String,
    kind: content::Kind,
    id: Option<String>,
) -> Result<content::ProjectPage> {
    content::check_id(&project)?;
    let instance = id
        .map(|id| instances::get(&startup.backend()?.connection(), &id))
        .transpose()?;
    content::project(source, &project, kind, instance.as_ref())
}

/// Puts an installation or updates of mods and packs on the Downloads page.
#[tauri::command(async)]
pub fn content_change(
    startup: State<'_, Startup>,
    id: String,
    subject: Option<String>,
    change: content::Change,
) -> Result<()> {
    if let content::Change::Add { project, .. } = &change {
        content::check_id(project)?;
    }
    let backend = startup.backend()?;
    let _starting = backend
        .starting
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let instance = instances::get(&backend.connection(), &id)?;
    if backend.games.is_open(&id) {
        return Err(AppError::Busy(format!(
            "{} is running. Close the game first.",
            instance.name
        )));
    }
    let subject = subject.map(|text| text.chars().take(100).collect());
    backend
        .downloads
        .add_change(&id, &instance.name, subject, change)
}

#[tauri::command(async)]
pub fn content_installed(
    startup: State<'_, Startup>,
    id: String,
    kind: content::Kind,
) -> Result<content::Contents> {
    let instance = instances::get(&startup.backend()?.connection(), &id)?;
    content::installed(&instance, kind)
}

#[tauri::command(async)]
pub fn content_updates(
    startup: State<'_, Startup>,
    id: String,
) -> Result<Vec<frost_discover::Update>> {
    let backend = startup.backend()?;
    let instance = instances::get(&backend.connection(), &id)?;
    backend.check_idle(&id, &instance.name)?;
    content::updates(&instance)
}

/// Takes a file out. If other mods need it, nothing happens without `force`, and their names
/// come back.
#[tauri::command(async)]
pub fn content_remove(
    startup: State<'_, Startup>,
    id: String,
    kind: content::Kind,
    name: String,
    force: bool,
) -> Result<Vec<String>> {
    startup.backend()?.change(&id, |store| {
        if kind == content::Kind::Mod && !force {
            let needed_by = store.needed_by(&name)?;
            if !needed_by.is_empty() {
                return Ok(needed_by);
            }
        }
        store.remove(kind, &name).map(|()| Vec::new())
    })
}

#[tauri::command(async)]
pub fn content_switch(
    startup: State<'_, Startup>,
    id: String,
    kind: content::Kind,
    name: String,
    on: bool,
) -> Result<()> {
    startup
        .backend()?
        .change(&id, |store| store.switch(kind, &name, on))
}

/// Takes back the last installation, update or removal of files.
#[tauri::command(async)]
pub fn content_undo(startup: State<'_, Startup>, id: String) -> Result<()> {
    startup.backend()?.change(&id, |store| store.undo())
}

/// Makes a new instance from a release of a modpack.
#[tauri::command(async)]
pub fn modpack_install(startup: State<'_, Startup>, release: String) -> Result<Instance> {
    content::check_id(&release)?;
    startup
        .backend()?
        .install_pack(&content::PackSource::Release(release))
}

/// Makes a new instance from a modpack on this computer. None when the user cancels.
#[tauri::command(async)]
pub fn modpack_import(
    app: AppHandle,
    window: Window,
    startup: State<'_, Startup>,
) -> Result<Option<Instance>> {
    let picked = app
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose a modpack")
        .add_filter("Modrinth modpack", &["mrpack"])
        .blocking_pick_file()
        .and_then(|path| path.into_path().ok());
    picked
        .map(|path| {
            startup
                .backend()?
                .install_pack(&content::PackSource::File(path))
        })
        .transpose()
}

#[tauri::command(async)]
pub fn downloads_list(startup: State<'_, Startup>) -> Result<Vec<downloads::Task>> {
    Ok(startup.backend()?.downloads.list())
}

#[tauri::command(async)]
pub fn downloads_act(
    startup: State<'_, Startup>,
    id: String,
    action: downloads::Action,
) -> Result<()> {
    startup.backend()?.downloads.act(&id, action)
}

#[tauri::command(async)]
pub fn downloads_clear(startup: State<'_, Startup>) -> Result<()> {
    startup.backend()?.downloads.clear();
    Ok(())
}

/// Starts the game. How it goes on arrives as "games" events.
#[tauri::command]
pub async fn game_start(startup: State<'_, Startup>, id: String) -> Result<()> {
    let backend = startup.backend()?;
    let player = backend.player().await?;
    backend.play(&id, &player)
}

#[tauri::command(async)]
pub fn account_get(startup: State<'_, Startup>) -> Result<account::Status> {
    Ok(startup.backend()?.accounts.status())
}

/// Starts a sign-in and gives the code for Microsoft's page.
#[tauri::command]
pub async fn account_begin(startup: State<'_, Startup>) -> Result<account::Code> {
    startup.backend()?.accounts.begin().await
}

/// Opens Microsoft's page for the code in the browser.
#[tauri::command(async)]
pub fn account_open_page(startup: State<'_, Startup>) -> Result<()> {
    let page = startup.backend()?.accounts.page();
    let page = page.ok_or(AppError::Cancelled)?;
    show(page.as_ref(), "Could not open the browser")
}

/// Waits until the player has typed the code, and checks that they own the game.
#[tauri::command]
pub async fn account_finish(startup: State<'_, Startup>) -> Result<account::Status> {
    startup.backend()?.accounts.finish().await
}

#[tauri::command(async)]
pub fn account_cancel(startup: State<'_, Startup>) -> Result<()> {
    startup.backend()?.accounts.cancel();
    Ok(())
}

#[tauri::command]
pub async fn account_sign_out(startup: State<'_, Startup>) -> Result<account::Status> {
    startup.backend()?.accounts.sign_out().await
}

/// Asks the game to save and close, or ends it at once with `force`.
#[tauri::command(async)]
pub fn game_stop(startup: State<'_, Startup>, id: String, force: bool) -> Result<()> {
    startup.backend()?.games.stop(&id, force)
}

#[tauri::command(async)]
pub fn games_list(startup: State<'_, Startup>) -> Result<Vec<launch::Status>> {
    Ok(startup.backend()?.games.list())
}

/// The lines of the game's log that came after the one with the id `after`.
#[tauri::command(async)]
pub fn game_log(
    startup: State<'_, Startup>,
    id: String,
    after: u64,
) -> Result<Vec<launch::output::Line>> {
    Ok(startup.backend()?.games.log(&id, after))
}
