//! Downloading many files at once, safely.
//!
//! Every file is written next to its destination as `.part`, checked against its official
//! hash while it arrives, and only then moved into place. So a file with its real name is
//! always complete, and an interrupted download continues where it stopped.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{CONTENT_RANGE, RANGE};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use super::hash::Hash;
use super::net::{self, Failure, Http};
use super::paths::Root;
use crate::error::{AppError, Result};

/// Minecraft's assets are thousands of small files, so waiting for the server is most of
/// the time. More than this is impolite to the servers and gains little.
pub const PARALLEL: usize = 16;
const ATTEMPTS: u32 = 5;
/// After this many files failed for good, the rest would most likely fail too.
const GIVE_UP: usize = 8;
/// No single Minecraft file is near this. Only used when the size is not known.
const MAX_SIZE: u64 = 1024 * 1024 * 1024;
/// Larger files are forced to disk before they get their real name.
const SYNC_FROM: u64 = 1024 * 1024;

/// One file to download: where from, where to inside the library, and how to check it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fetch {
    pub url: String,
    pub path: String,
    pub hash: Hash,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// Reading version files and lists.
    #[default]
    Preparing,
    /// Comparing files on disk with their hashes.
    Checking,
    Downloading,
    /// Unpacking native libraries and placing mods.
    Finishing,
}

/// Counters the interface reads while a task runs. Written from many downloads at once.
#[derive(Default)]
pub struct Progress {
    phase: Mutex<Phase>,
    /// Useful bytes: what is on disk and still counts.
    received: AtomicI64,
    total: AtomicU64,
    /// Everything that came over the network, for the speed. Never goes down.
    network: AtomicU64,
    files_done: AtomicUsize,
    files_total: AtomicUsize,
    problems: Mutex<Vec<String>>,
}

/// A consistent enough copy of the counters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Counters {
    pub phase: Phase,
    pub received_bytes: u64,
    /// None until it is known what has to be downloaded.
    pub total_bytes: Option<u64>,
    pub files_done: usize,
    pub files_total: usize,
    /// Files that could not be downloaded, with the reason. At most a few.
    pub problems: Vec<String>,
}

impl Progress {
    pub fn begin(&self, phase: Phase, files: usize, bytes: u64) {
        self.received.store(0, Ordering::Relaxed);
        self.total.store(bytes, Ordering::Relaxed);
        self.files_done.store(0, Ordering::Relaxed);
        self.files_total.store(files, Ordering::Relaxed);
        *self.phase.lock().unwrap_or_else(PoisonError::into_inner) = phase;
    }

    pub fn network(&self) -> u64 {
        self.network.load(Ordering::Relaxed)
    }

    pub fn read(&self) -> Counters {
        let phase = *self.phase.lock().unwrap_or_else(PoisonError::into_inner);
        let total = self.total.load(Ordering::Relaxed);
        Counters {
            phase,
            received_bytes: self.received.load(Ordering::Relaxed).max(0) as u64,
            total_bytes: (total > 0).then_some(total),
            files_done: self.files_done.load(Ordering::Relaxed),
            files_total: self.files_total.load(Ordering::Relaxed),
            problems: self.problems().clone(),
        }
    }

    fn problems(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.problems.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What one file adds to the counters. Taken back when the file has to start over.
struct Share<'a> {
    progress: &'a Progress,
    received: i64,
    size_known: bool,
}

impl Share<'_> {
    fn set(&mut self, received: u64) {
        let received = received as i64;
        let change = received - self.received;
        self.progress.received.fetch_add(change, Ordering::Relaxed);
        self.received = received;
    }

    /// For the few files whose size the official lists leave out.
    fn learn_size(&mut self, size: u64) {
        if !self.size_known {
            self.size_known = true;
            self.progress.total.fetch_add(size, Ordering::Relaxed);
        }
    }
}

/// Which files are not what they should be.
#[derive(Debug, Default)]
pub struct Scan {
    pub missing: Vec<Fetch>,
    pub damaged: Vec<Fetch>,
}

/// Reads every file and compares it with its hash.
pub fn scan(
    root: &Root,
    files: &[Fetch],
    progress: &Progress,
    stop: &CancellationToken,
) -> Result<Scan> {
    progress.begin(Phase::Checking, files.len(), 0);
    let next = AtomicUsize::new(0);
    let result = Mutex::new(Scan::default());
    let failed = Mutex::new(None);
    let threads = std::thread::available_parallelism().map_or(2, |count| count.get().min(4));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while !stop.is_cancelled()
                    && let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    let found = || result.lock().unwrap_or_else(PoisonError::into_inner);
                    match state_of(root, file) {
                        Ok(State::Good) => {}
                        Ok(State::Missing) => found().missing.push(file.clone()),
                        Ok(State::Damaged) => found().damaged.push(file.clone()),
                        Err(error) => {
                            let mut failed = failed.lock().unwrap_or_else(PoisonError::into_inner);
                            *failed = Some(error);
                        }
                    }
                    progress.files_done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    if stop.is_cancelled() {
        return Err(AppError::Cancelled);
    }
    match failed.into_inner().unwrap_or_else(PoisonError::into_inner) {
        Some(error) => Err(error),
        None => Ok(result.into_inner().unwrap_or_else(PoisonError::into_inner)),
    }
}

enum State {
    Good,
    Missing,
    Damaged,
}

fn state_of(root: &Root, file: &Fetch) -> Result<State> {
    let path = root.join(&file.path)?;
    Ok(match fs::metadata(&path) {
        Err(_) => State::Missing,
        Ok(data) if !data.is_file() => State::Damaged,
        Ok(data) if file.size.is_some_and(|size| size != data.len()) => State::Damaged,
        // An unreadable file is treated like a damaged one: both need a new copy.
        Ok(_) if file.hash.matches_file(&path).unwrap_or(false) => State::Good,
        Ok(_) => State::Damaged,
    })
}

/// Downloads `files` into `root`. Other files continue when one fails, so a second try has
/// less to do.
pub async fn download(
    http: &Http,
    root: &Arc<Root>,
    mut files: Vec<Fetch>,
    progress: &Arc<Progress>,
    stop: &CancellationToken,
) -> Result<()> {
    let bytes = files.iter().filter_map(|file| file.size).sum();
    progress.problems().clear();
    progress.begin(Phase::Downloading, files.len(), bytes);
    // Large files first, so the end is not one slow file on its own.
    files.sort_by_key(|file| std::cmp::Reverse(file.size));
    let giving_up = stop.child_token();
    let slots = Arc::new(Semaphore::new(PARALLEL));
    let mut tasks = JoinSet::new();
    for file in files {
        let (http, root) = (http.clone(), root.clone());
        let (progress, slots, stop) = (progress.clone(), slots.clone(), giving_up.clone());
        tasks.spawn(async move {
            let Ok(_slot) = slots.acquire().await else {
                return Err(None);
            };
            if stop.is_cancelled() {
                return Err(None);
            }
            match with_retries(&http, &root, &file, &progress, &stop).await {
                Ok(()) => {
                    progress.files_done.fetch_add(1, Ordering::Relaxed);
                    Ok(())
                }
                Err(failure) => Err(failure.map(|failure| {
                    let name = file.path.rsplit('/').next().unwrap_or_default();
                    format!("{name}: {}", failure.message)
                })),
            }
        });
    }
    let mut failed = 0;
    while let Some(result) = tasks.join_next().await {
        let problem = match result {
            Ok(Ok(()) | Err(None)) => continue,
            Ok(Err(Some(problem))) => problem,
            Err(panic) => format!("internal error: {panic}"),
        };
        log::error!("{problem}");
        failed += 1;
        if failed <= GIVE_UP {
            progress.problems().push(problem);
        }
        if failed >= GIVE_UP {
            giving_up.cancel();
        }
    }
    if stop.is_cancelled() {
        return Err(AppError::Cancelled);
    }
    if failed > 0 {
        let first = progress.problems().first().cloned().unwrap_or_default();
        let reason = first.split_once(": ").map_or("", |(_, reason)| reason);
        return Err(AppError::Network(if failed == 1 {
            format!("One file could not be downloaded. {reason}")
        } else if failed >= GIVE_UP {
            format!("The download stopped after several files failed. {reason}")
        } else {
            format!("{failed} files could not be downloaded. {reason}")
        }));
    }
    Ok(())
}

/// Err(None) means "stopped", which is not a problem of this file.
async fn with_retries(
    http: &Http,
    root: &Root,
    file: &Fetch,
    progress: &Progress,
    stop: &CancellationToken,
) -> std::result::Result<(), Option<Failure>> {
    let permanent = |error: AppError| Some(Failure::permanent(error.to_string()));
    let target = root.prepare(&file.path).map_err(permanent)?;
    let mut share = Share {
        progress,
        received: 0,
        size_known: file.size.is_some(),
    };
    let mut attempt = 1;
    loop {
        // Dropping the download closes its file and keeps what has arrived.
        let result = tokio::select! {
            biased;
            () = stop.cancelled() => return Err(None),
            result = once(http, file, &target, &mut share) => result,
        };
        match result {
            Ok(()) => return Ok(()),
            Err(failure) if failure.retry && attempt < ATTEMPTS => {
                log::warn!("{}: {} (attempt {attempt})", file.path, failure.message);
                let pause = failure.wait.unwrap_or(net::backoff(http.pause, attempt));
                tokio::select! {
                    () = stop.cancelled() => return Err(None),
                    () = tokio::time::sleep(pause) => {}
                }
                attempt += 1;
            }
            Err(failure) => return Err(Some(failure)),
        }
    }
}

/// The unfinished copy. Named after the hash, so it is never continued as another file.
fn part_path(target: &Path, hash: &Hash) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(format!(".{}.part", &hash.hex()[..8]));
    PathBuf::from(name)
}

fn disk(error: &io::Error) -> Failure {
    Failure::permanent(match error.kind() {
        io::ErrorKind::StorageFull => "The drive is full.".to_owned(),
        io::ErrorKind::PermissionDenied => {
            "Windows refused to write the file. Another program may be using it.".to_owned()
        }
        _ => format!("The file could not be written: {error}"),
    })
}

/// One attempt, continuing an unfinished copy when there is one.
async fn once(
    http: &Http,
    file: &Fetch,
    target: &Path,
    share: &mut Share<'_>,
) -> std::result::Result<(), Failure> {
    let part = part_path(target, &file.hash);
    let limit = file.size.unwrap_or(MAX_SIZE);
    let mut hasher = file.hash.hasher();
    let mut have = match File::open(&part) {
        Ok(mut old) => hasher.read(&mut old).map_err(|error| disk(&error))?,
        Err(_) => 0,
    };
    if have > limit {
        have = 0;
    }
    if have == 0 || file.size != Some(have) {
        let mut request = http.get(&file.url)?;
        if have > 0 {
            request = request.header(RANGE, format!("bytes={have}-"));
        }
        let mut response = Http::send(request).await.inspect_err(|_| {
            // Covers "range not satisfiable". Starting over is always right.
            if have > 0 && file.size.is_none() {
                let _ = fs::remove_file(&part);
            }
        })?;
        let continues = response.status() == StatusCode::PARTIAL_CONTENT
            && response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|range| range.to_str().ok())
                .is_some_and(|range| range.starts_with(&format!("bytes {have}-")));
        if !continues {
            have = 0;
            hasher = file.hash.hasher();
        }
        if let Some(rest) = response.content_length() {
            share.learn_size(have + rest);
        }
        share.set(have);
        let mut out = OpenOptions::new()
            .create(true)
            .write(true)
            .append(continues)
            .truncate(!continues)
            .open(&part)
            .map_err(|error| disk(&error))?;
        while let Some(chunk) = response.chunk().await.map_err(net::describe)? {
            have += chunk.len() as u64;
            if have > limit {
                break;
            }
            out.write_all(&chunk).map_err(|error| disk(&error))?;
            hasher.update(&chunk);
            let count = chunk.len() as u64;
            share.progress.network.fetch_add(count, Ordering::Relaxed);
            share.set(have);
        }
        if have >= SYNC_FROM {
            out.sync_data().map_err(|error| disk(&error))?;
        }
    } else {
        share.set(have);
    }
    if file.size.is_some_and(|size| have < size) {
        return Err(Failure::temporary("The download ended too early."));
    }
    if have > limit || hasher.finish() != file.hash.hex() {
        let _ = fs::remove_file(&part);
        share.set(0);
        return Err(Failure::temporary(
            "The downloaded file doesn't match its official checksum.",
        ));
    }
    replace(&part, target).map_err(|error| disk(&error))
}

/// Moves a finished file over the old one in a single step. Virus scanners like to open new
/// files for a moment, which makes Windows refuse the move, so it is tried a few times.
pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempt = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && attempt < 10 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(20 * attempt));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_server::{Reply, Server, cancel_when_started};
    use super::*;

    struct Fixture {
        server: Server,
        dir: tempfile::TempDir,
        root: Arc<Root>,
        progress: Arc<Progress>,
        stop: CancellationToken,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            Self {
                server: Server::start(),
                root: Arc::new(Root::open(dir.path()).unwrap()),
                dir,
                progress: Arc::default(),
                stop: CancellationToken::new(),
            }
        }

        /// Puts a file on the server and describes it the way an official list would.
        fn serve(&self, name: &str, body: &[u8], change: impl Fn(Reply) -> Reply) -> Fetch {
            self.server
                .set(&format!("/{name}"), change(Reply::ok(body)));
            let mut hasher = Hash::Sha1(String::new()).hasher();
            hasher.update(body);
            Fetch {
                url: self.server.url(&format!("/{name}")),
                path: format!("files/{name}"),
                hash: Hash::Sha1(hasher.finish()),
                size: Some(body.len() as u64),
            }
        }

        async fn run(&self, files: &[Fetch]) -> Result<()> {
            let http = Http::for_test(self.server.endpoints());
            download(
                &http,
                &self.root,
                files.to_vec(),
                &self.progress,
                &self.stop,
            )
            .await
        }

        fn read(&self, name: &str) -> Option<Vec<u8>> {
            fs::read(self.dir.path().join("files").join(name)).ok()
        }

        fn leftovers(&self) -> usize {
            let Ok(all) = fs::read_dir(self.dir.path().join("files")) else {
                return 0;
            };
            all.flatten()
                .filter(|entry| entry.file_name().to_string_lossy().ends_with(".part"))
                .count()
        }
    }

    fn body(size: usize) -> Vec<u8> {
        (0..size).map(|index| (index % 251) as u8).collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn downloads_many_files_with_a_limit_and_counts_them() {
        let fixture = Fixture::new();
        let files: Vec<Fetch> = (0..60)
            .map(|index| {
                fixture.serve(&format!("f{index}"), &body(2000 + index), |reply| {
                    reply.slow(Duration::from_millis(3))
                })
            })
            .collect();
        fixture.run(&files).await.unwrap();
        for index in 0..60 {
            assert_eq!(
                fixture.read(&format!("f{index}")).unwrap(),
                body(2000 + index)
            );
        }
        let parallel = fixture.server.most_parallel();
        assert!((2..=PARALLEL as u32).contains(&parallel), "{parallel}");
        let counters = fixture.progress.read();
        assert_eq!((counters.files_done, counters.files_total), (60, 60));
        assert_eq!(Some(counters.received_bytes), counters.total_bytes);
        assert_eq!(fixture.progress.network(), counters.received_bytes);
        assert_eq!(fixture.leftovers(), 0);
    }

    #[tokio::test]
    async fn an_interrupted_download_continues_where_it_stopped() {
        let fixture = Fixture::new();
        let content = body(50_000);
        let file = fixture.serve("big", &content, |reply| reply.cut(2, 20_000));
        fixture.run(std::slice::from_ref(&file)).await.unwrap();
        assert_eq!(fixture.read("big").unwrap(), content);
        let starts: Vec<_> = fixture.server.log().iter().map(|entry| entry.2).collect();
        assert_eq!(starts, [0, 20_000, 40_000]);
        assert_eq!(fixture.progress.read().received_bytes, 50_000);
        assert_eq!(fixture.progress.network(), 50_000, "nothing came twice");
    }

    #[tokio::test]
    async fn a_server_without_ranges_means_starting_over() {
        let fixture = Fixture::new();
        let content = body(30_000);
        let file = fixture.serve("big", &content, |reply| reply.cut(1, 9_000).ignore_range());
        fixture.run(&[file]).await.unwrap();
        assert_eq!(fixture.read("big").unwrap(), content);
        assert_eq!(fixture.progress.read().received_bytes, 30_000);
    }

    #[tokio::test]
    async fn damaged_leftovers_are_thrown_away() {
        let fixture = Fixture::new();
        let content = body(10_000);
        let file = fixture.serve("a", &content, |reply| reply);
        let target = fixture.root.prepare(&file.path).unwrap();
        fs::write(part_path(&target, &file.hash), vec![9; 4_000]).unwrap();
        fixture.run(&[file]).await.unwrap();
        assert_eq!(fixture.read("a").unwrap(), content);
        let starts: Vec<_> = fixture.server.log().iter().map(|entry| entry.2).collect();
        assert_eq!(starts, [4_000, 0]);
    }

    #[tokio::test]
    async fn a_wrong_file_is_never_kept_and_the_old_one_stays() {
        let fixture = Fixture::new();
        let good = fixture.serve("good", b"good", |reply| reply);
        let mut wrong = fixture.serve("wrong", b"evil", |reply| reply);
        wrong.hash = good.hash.clone();
        let target = fixture.root.prepare(&wrong.path).unwrap();
        fs::write(&target, "old version").unwrap();
        let error = fixture.run(&[wrong, good]).await.unwrap_err();
        assert!(error.to_string().contains("checksum"), "{error}");
        assert_eq!(fixture.read("wrong").unwrap(), b"old version");
        assert_eq!(fixture.read("good").unwrap(), b"good", "others continue");
        assert_eq!(fixture.leftovers(), 0);
        assert_eq!(fixture.progress.read().problems.len(), 1);
        assert_eq!(fixture.server.count("/wrong", 200), ATTEMPTS as usize);
    }

    #[tokio::test]
    async fn more_data_than_announced_is_refused() {
        let fixture = Fixture::new();
        let mut file = fixture.serve("a", &body(5_000), |reply| reply);
        file.size = Some(1_000);
        assert!(fixture.run(&[file]).await.is_err());
        assert!(fixture.read("a").is_none());
    }

    #[tokio::test]
    async fn errors_of_the_server_are_tried_again_but_missing_files_are_not() {
        let fixture = Fixture::new();
        let flaky = fixture.serve("flaky", b"fine", |reply| reply.fail_first(3, 503));
        fixture.run(&[flaky]).await.unwrap();
        assert_eq!(fixture.server.count("/flaky", 503), 3);
        let gone = fixture.serve("gone", b"x", |reply| reply);
        fixture.server.remove("/gone");
        assert!(fixture.run(&[gone]).await.is_err());
        assert_eq!(fixture.server.count("/gone", 404), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancelling_is_quick_and_the_next_try_continues() {
        let fixture = Fixture::new();
        let content = body(200_000);
        // Ten seconds or more, so that stopping within five cannot be the end of the file.
        let file = fixture.serve("big", &content, |reply| {
            reply.slow(Duration::from_millis(50))
        });
        let target = fixture.dir.path().join("files/big");
        let stopped = tokio::spawn(cancel_when_started(target, fixture.stop.clone()));
        let result = fixture.run(std::slice::from_ref(&file)).await;
        assert!(matches!(result, Err(AppError::Cancelled)), "{result:?}");
        assert!(stopped.await.unwrap().elapsed() < Duration::from_secs(5));
        assert!(
            fixture.read("big").is_none(),
            "no half file with a real name"
        );
        assert_eq!(fixture.leftovers(), 1);
        let again = Fixture {
            stop: CancellationToken::new(),
            ..fixture
        };
        again.server.set("/big", Reply::ok(&content));
        again.run(&[file]).await.unwrap();
        assert_eq!(again.read("big").unwrap(), content);
        assert!(again.server.log().last().unwrap().2 > 0, "started over");
    }

    #[tokio::test]
    async fn gives_up_when_everything_fails() {
        let fixture = Fixture::new();
        let files: Vec<Fetch> = (0..100)
            .map(|index| {
                let name = format!("f{index}");
                let file = fixture.serve(&name, b"x", |reply| reply);
                fixture.server.remove(&format!("/{name}"));
                file
            })
            .collect();
        let error = fixture.run(&files).await.unwrap_err();
        assert!(error.to_string().contains("several files"), "{error}");
        assert!(fixture.server.log().len() < 60);
        assert_eq!(fixture.progress.read().problems.len(), GIVE_UP);
    }

    #[tokio::test]
    async fn a_hostile_path_or_server_is_refused() {
        let fixture = Fixture::new();
        let mut file = fixture.serve("a", b"x", |reply| reply);
        file.path = "../outside.txt".into();
        assert!(fixture.run(&[file.clone()]).await.is_err());
        assert!(
            !fixture
                .dir
                .path()
                .parent()
                .unwrap()
                .join("outside.txt")
                .exists()
        );
        file.path = "a.txt".into();
        file.url = "https://evil.example/a".into();
        assert!(fixture.run(&[file]).await.is_err());
        assert!(fixture.server.log().is_empty());
    }

    #[tokio::test]
    async fn the_scan_finds_missing_and_damaged_files() {
        let fixture = Fixture::new();
        let names = ["good", "gone", "short", "flipped"];
        let files: Vec<Fetch> = names
            .iter()
            .map(|name| fixture.serve(name, name.repeat(50).as_bytes(), |reply| reply))
            .collect();
        fixture.run(&files).await.unwrap();
        let at = |name: &str| fixture.dir.path().join("files").join(name);
        fs::remove_file(at("gone")).unwrap();
        fs::write(at("short"), "x").unwrap();
        // Same size, other content: only the hash can tell.
        fs::write(at("flipped"), "FLIPPED".repeat(50)).unwrap();
        let found = scan(&fixture.root, &files, &fixture.progress, &fixture.stop).unwrap();
        let paths = |list: &[Fetch]| {
            let mut all: Vec<_> = list.iter().map(|file| file.path.clone()).collect();
            all.sort();
            all
        };
        assert_eq!(paths(&found.missing), ["files/gone"]);
        assert_eq!(paths(&found.damaged), ["files/flipped", "files/short"]);
    }
}
