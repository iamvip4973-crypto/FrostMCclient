//! Starting Minecraft and watching it until it ends.
//!
//! Who plays is decided before, by `account` (see [`player`]).

pub mod command;
mod crash;
pub mod output;
pub mod player;
mod window;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::db::now_millis;
use crate::error::{AppError, IoContext, Result};
use output::{Level, Line, Log, Reader};
use player::Player;

const TICK: Duration = Duration::from_millis(200);
/// How long to wait for the last output after the game ended. A program that the game left
/// behind can keep the stream open for ever.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// No real line is longer. The rest of one arrives as the next line.
const MAX_LINE: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// The program runs, but shows no window yet.
    Starting,
    Running,
    /// Asked to save and close.
    Stopping,
    Closed,
    Crashed,
}

impl State {
    fn is_open(self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Stopping)
    }
}

/// What the interface shows about one game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub instance_id: String,
    pub name: String,
    pub player: String,
    pub state: State,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub exit_code: Option<i32>,
    /// Why it crashed, in words.
    pub reason: Option<String>,
    /// The crash report, inside the instance.
    pub report: Option<String>,
}

struct Game {
    pid: u32,
    directory: PathBuf,
    started: SystemTime,
    kill: AtomicBool,
    /// The player's token. Old versions of Minecraft print it.
    secret: Option<String>,
    status: Mutex<Status>,
    log: Mutex<Log>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Called with every game whenever the state of one changed.
type Listener = dyn Fn(Vec<Status>) + Send + Sync;

/// The games of this launcher session: at most one per instance, with the last one kept
/// so its log can still be read.
#[derive(Clone)]
pub struct Manager {
    games: Arc<Mutex<Vec<Arc<Game>>>>,
    listener: Arc<Listener>,
    /// Held while telling, so an older state never arrives after a newer one.
    telling: Arc<Mutex<()>>,
}

impl Manager {
    pub fn new(listener: Arc<Listener>) -> Self {
        Self {
            games: Arc::default(),
            listener,
            telling: Arc::default(),
        }
    }

    pub fn list(&self) -> Vec<Status> {
        let games = lock(&self.games);
        games
            .iter()
            .map(|game| lock(&game.status).clone())
            .collect()
    }

    fn changed(&self) {
        let _telling = lock(&self.telling);
        (self.listener)(self.list());
    }

    fn find(&self, instance_id: &str) -> Option<Arc<Game>> {
        let games = lock(&self.games);
        games
            .iter()
            .find(|game| lock(&game.status).instance_id == instance_id)
            .cloned()
    }

    pub fn is_open(&self, instance_id: &str) -> bool {
        self.find(instance_id)
            .is_some_and(|game| lock(&game.status).state.is_open())
    }

    /// The log lines after the one with the id `after`.
    pub fn log(&self, instance_id: &str, after: u64) -> Vec<Line> {
        self.find(instance_id)
            .map(|game| lock(&game.log).after(after))
            .unwrap_or_default()
    }

    /// Starts `command` and returns as soon as the program runs.
    pub fn start(
        &self,
        instance_id: &str,
        name: &str,
        player: &Player,
        directory: &Path,
        mut command: Command,
    ) -> Result<()> {
        let line = command
            .get_args()
            .any(|argument| argument == command::ACCOUNT)
            .then(|| {
                let Player { name, id, token } = player;
                format!(
                    "{}\n",
                    serde_json::json!({ "name": name, "id": id, "token": token })
                )
            });
        command
            .stdin(if line.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // java.exe would open a console window.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let (game, child) = {
            // Held while starting, so two clicks can't start two games.
            let mut games = lock(&self.games);
            let same = |game: &Arc<Game>| lock(&game.status).instance_id == instance_id;
            if games
                .iter()
                .any(|game| same(game) && lock(&game.status).state.is_open())
            {
                return Err(AppError::Busy(format!("{name} is already running.")));
            }
            let started = SystemTime::now();
            let mut child = command.spawn().context("Could not start the game")?;
            if let (Some(line), Some(mut input)) = (line, child.stdin.take()) {
                // If it has ended already, watching it says why.
                let _ = input.write_all(line.as_bytes());
            }
            let game = Arc::new(Game {
                pid: child.id(),
                directory: directory.to_owned(),
                started,
                kill: AtomicBool::new(false),
                secret: player.token.clone(),
                status: Mutex::new(Status {
                    instance_id: instance_id.to_owned(),
                    name: name.to_owned(),
                    player: player.name.clone(),
                    state: State::Starting,
                    started_at: now_millis(),
                    ended_at: None,
                    exit_code: None,
                    reason: None,
                    report: None,
                }),
                log: Mutex::default(),
            });
            games.retain(|game| !same(game));
            games.push(game.clone());
            (game, child)
        };
        log::info!("started {instance_id} as process {}", game.pid);
        self.changed();
        let manager = self.clone();
        std::thread::spawn(move || manager.watch(&game, child));
        Ok(())
    }

    /// Asks the game to save and close. With `force`, or without a window to close, it is
    /// ended at once.
    pub fn stop(&self, instance_id: &str, force: bool) -> Result<()> {
        let game = self
            .find(instance_id)
            .ok_or_else(|| AppError::NotFound("This game isn't running.".to_owned()))?;
        {
            let mut status = lock(&game.status);
            if !status.state.is_open() {
                return Err(AppError::NotFound("The game has already ended.".to_owned()));
            }
            // Before the game ends, so the end is not mistaken for a crash.
            status.state = State::Stopping;
        }
        if force || !window::close(game.pid) {
            game.kill.store(true, Ordering::SeqCst);
        }
        self.changed();
        Ok(())
    }

    /// Runs on its own thread for as long as the game does.
    fn watch(&self, game: &Arc<Game>, mut child: Child) {
        let (done, ended) = channel();
        if let Some(stream) = child.stdout.take() {
            read(game.clone(), stream, Level::Info, done.clone());
        }
        if let Some(stream) = child.stderr.take() {
            read(game.clone(), stream, Level::Warn, done.clone());
        }
        drop(done);
        let exit = loop {
            match child.try_wait() {
                Ok(Some(exit)) => break Some(exit),
                Ok(None) => {}
                Err(error) => {
                    log::error!("lost process {}: {error}", game.pid);
                    break None;
                }
            }
            if game.kill.load(Ordering::SeqCst)
                && let Err(error) = child.kill()
            {
                log::error!("could not end process {}: {error}", game.pid);
            }
            if self.has_opened(game) {
                self.changed();
            }
            std::thread::sleep(TICK);
        };
        // Nothing is ever sent: the readers drop their ends when the streams close.
        let _ = ended.recv_timeout(LAST_WORDS);
        self.finish(game, exit.and_then(|exit| exit.code()));
        self.changed();
    }

    /// Notices the first window of the game. True once.
    fn has_opened(&self, game: &Game) -> bool {
        if lock(&game.status).state != State::Starting || !window::exists(game.pid) {
            return false;
        }
        let mut status = lock(&game.status);
        let starting = status.state == State::Starting;
        if starting {
            status.state = State::Running;
        }
        starting
    }

    fn finish(&self, game: &Game, code: Option<i32>) {
        let report = crash::report(&game.directory, game.started, game.pid);
        let hint = crash::hint(lock(&game.log).newest());
        let mut status = lock(&game.status);
        status.ended_at = Some(now_millis());
        status.exit_code = code;
        let asked = status.state == State::Stopping;
        if asked || (code == Some(0) && report.is_none()) {
            status.state = State::Closed;
        } else {
            status.state = State::Crashed;
            let (path, reason) =
                report.map_or((None, None), |report| (Some(report.path), report.reason));
            status.report = path;
            let reason = hint.map(str::to_owned).or(reason);
            status.reason = Some(reason.unwrap_or_else(|| {
                "Minecraft ended unexpectedly. The log may say why.".to_owned()
            }));
        }
        let (id, state) = (&status.instance_id, status.state);
        log::info!("{id} ended, code {code:?}, {state:?}");
    }
}

/// Reads a stream to its end on its own thread. `done` is dropped with it.
fn read(game: Arc<Game>, stream: impl Read + Send + 'static, level: Level, done: Sender<()>) {
    std::thread::spawn(move || {
        let _done = done;
        let mut stream = BufReader::new(stream);
        let mut reader = Reader::new(level);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let mut line = stream.by_ref().take(MAX_LINE);
            if matches!(line.read_until(b'\n', &mut bytes), Ok(0) | Err(_)) {
                break;
            }
            if let Some(mut entry) = reader.feed(&String::from_utf8_lossy(&bytes)) {
                if let Some(secret) = &game.secret {
                    entry.text = entry.text.replace(secret, "[hidden]");
                }
                lock(&game.log).push(entry);
            }
        }
    });
}

#[cfg(all(test, windows))]
mod tests {
    use std::os::windows::process::CommandExt;
    use std::time::Instant;

    use super::*;

    struct Setup {
        dir: tempfile::TempDir,
        manager: Manager,
        states: Arc<Mutex<Vec<State>>>,
    }

    impl Setup {
        fn new() -> Self {
            let states: Arc<Mutex<Vec<State>>> = Arc::default();
            let seen = states.clone();
            Self {
                dir: tempfile::tempdir().unwrap(),
                manager: Manager::new(Arc::new(move |games| lock(&seen).push(games[0].state))),
                states,
            }
        }

        /// Runs a line of cmd.exe in place of the game.
        fn start(&self, script: &str) -> Result<()> {
            let mut command = Command::new("cmd.exe");
            command.raw_arg(format!("/D /C {script}"));
            command.current_dir(self.dir.path());
            let player = Player {
                token: Some("secret-token".to_owned()),
                ..Player::for_tests()
            };
            self.manager
                .start("id", "Test", &player, self.dir.path(), command)
        }

        fn end(&self) -> Status {
            let limit = Instant::now() + Duration::from_secs(20);
            while self.manager.is_open("id") {
                assert!(Instant::now() < limit, "the program did not end");
                std::thread::sleep(Duration::from_millis(20));
            }
            self.manager.list().remove(0)
        }
    }

    #[test]
    fn frost_native_hears_who_plays_and_the_log_hides_the_token() {
        let setup = Setup::new();
        let mut command = Command::new("cmd.exe");
        // Prints its input. The rest is only a remark for cmd.exe.
        command.args(["/D", "/C", "more", "&rem", command::ACCOUNT]);
        let player = Player {
            token: Some("secret-token".to_owned()),
            ..Player::for_tests()
        };
        setup
            .manager
            .start("id", "Test", &player, setup.dir.path(), command)
            .unwrap();
        setup.end();
        let lines = setup.manager.log("id", 0);
        let heard = lines.iter().find(|line| line.entry.text.starts_with('{'));
        let heard: serde_json::Value = serde_json::from_str(&heard.unwrap().entry.text).unwrap();
        assert_eq!(
            heard,
            serde_json::json!({"name": "Frosty", "id": player.id, "token": "[hidden]"})
        );
    }

    #[test]
    fn a_normal_end_is_not_a_crash() {
        let setup = Setup::new();
        setup.start("echo one& echo two secret-token 1>&2").unwrap();
        let status = setup.end();
        assert_eq!(status.state, State::Closed);
        assert_eq!((status.exit_code, status.reason), (Some(0), None));
        let mut lines = setup.manager.log("id", 0);
        lines.sort_by(|a, b| a.entry.text.cmp(&b.entry.text));
        assert_eq!(lines[0].entry.text, "one");
        assert_eq!(lines[1].entry.text, "two [hidden]");
        assert_eq!(lines[1].entry.level, Level::Warn);
        // The place is free again, with a new log.
        setup.start("exit 0").unwrap();
        setup.end();
        assert_eq!(setup.manager.list().len(), 1);
        assert!(setup.manager.log("id", 0).is_empty());
        assert_eq!(lock(&setup.states)[..2], [State::Starting, State::Closed]);
    }

    #[test]
    fn a_crash_is_explained() {
        let setup = Setup::new();
        setup
            .start("echo Unrecognized VM option 'X' 1>&2& exit 1")
            .unwrap();
        let status = setup.end();
        assert_eq!(status.state, State::Crashed);
        assert_eq!(status.exit_code, Some(1));
        assert!(status.reason.unwrap().contains("Java arguments"));

        setup
            .start("mkdir crash-reports& echo Description: Boom> crash-reports\\a.txt")
            .unwrap();
        let status = setup.end();
        assert_eq!(status.state, State::Crashed, "also with exit code 0");
        assert_eq!(status.report.as_deref(), Some("crash-reports/a.txt"));
        assert_eq!(status.reason.as_deref(), Some("Boom"));
    }

    #[test]
    fn a_running_game_can_be_stopped_and_not_started_twice() {
        let setup = Setup::new();
        setup.start("ping -n 60 127.0.0.1 >nul").unwrap();
        assert!(matches!(setup.start("exit 0"), Err(AppError::Busy(_))));
        // It has no window, so there is nothing to ask politely.
        setup.manager.stop("id", false).unwrap();
        let status = setup.end();
        assert_eq!((status.state, status.reason), (State::Closed, None));
        assert!(setup.manager.stop("id", true).is_err());
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let setup = Setup::new();
        let command = Command::new("C:\\nothing\\javaw.exe");
        let player = Player::for_tests();
        let result = setup
            .manager
            .start("id", "Test", &player, setup.dir.path(), command);
        assert!(matches!(result, Err(AppError::Io { .. })));
        assert!(setup.manager.list().is_empty());
    }
}
