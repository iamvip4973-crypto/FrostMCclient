//! A small HTTP server for tests: ranges, ETags, errors, slow and broken answers.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::net::Endpoints;

#[derive(Clone, Default)]
pub struct Reply {
    body: Vec<u8>,
    etag: Option<String>,
    status: Option<u16>,
    redirect: Option<String>,
    fail_first: (u32, u16),
    /// Hang up after this many bytes, this many times.
    cut: (u32, usize),
    chunk_pause: Option<Duration>,
    ignore_range: bool,
}

impl Reply {
    pub fn ok(body: impl AsRef<[u8]>) -> Self {
        Self {
            body: body.as_ref().to_vec(),
            ..Self::default()
        }
    }

    pub fn redirect(to: &str) -> Self {
        Self {
            redirect: Some(to.to_owned()),
            ..Self::default()
        }
    }

    pub fn status(mut self, status: u16) -> Self {
        self.status = Some(status);
        self
    }

    pub fn etag(mut self, etag: &str) -> Self {
        self.etag = Some(format!("\"{etag}\""));
        self
    }

    pub fn fail_first(mut self, times: u32, status: u16) -> Self {
        self.fail_first = (times, status);
        self
    }

    pub fn cut(mut self, times: u32, after: usize) -> Self {
        self.cut = (times, after);
        self
    }

    /// Sends 1 KB at a time with this pause in between.
    pub fn slow(mut self, pause: Duration) -> Self {
        self.chunk_pause = Some(pause);
        self
    }

    pub fn ignore_range(mut self) -> Self {
        self.ignore_range = true;
        self
    }
}

/// Path, status and the first byte that was asked for.
type Log = Vec<(String, u16, usize)>;

#[derive(Default)]
struct Shared {
    replies: Mutex<HashMap<String, Reply>>,
    log: Mutex<Log>,
    stop: AtomicBool,
    running: Mutex<(u32, u32)>,
}

pub struct Server {
    port: u16,
    shared: Arc<Shared>,
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Arc::new(Shared::default());
        let state = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if state.stop.load(Ordering::SeqCst) {
                    break;
                }
                let state = state.clone();
                std::thread::spawn(move || {
                    let _ = serve(&stream.unwrap(), &state);
                });
            }
        });
        Self { port, shared }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    pub fn endpoints(&self) -> Endpoints {
        Endpoints {
            versions: self.url("/versions.json"),
            runtimes: self.url("/runtimes.json"),
            assets: self.url("/assets"),
            fabric_meta: self.url(""),
            fabric_maven: self.url("/maven"),
            modrinth: self.url("/modrinth"),
        }
    }

    pub fn set(&self, path: &str, reply: Reply) {
        let mut replies = self.shared.replies.lock().unwrap();
        replies.insert(path.to_owned(), reply);
    }

    pub fn remove(&self, path: &str) {
        self.shared.replies.lock().unwrap().remove(path);
    }

    pub fn log(&self) -> Log {
        self.shared.log.lock().unwrap().clone()
    }

    pub fn clear_log(&self) {
        self.shared.log.lock().unwrap().clear();
    }

    pub fn count(&self, path: &str, status: u16) -> usize {
        let log = self.log();
        log.iter().filter(|e| e.0 == path && e.1 == status).count()
    }

    /// The most requests that were answered at the same time.
    pub fn most_parallel(&self) -> u32 {
        self.shared.running.lock().unwrap().1
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn serve(stream: &TcpStream, shared: &Shared) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut lines = reader.by_ref().lines();
    let request = lines.next().unwrap_or(Ok(String::new()))?;
    let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
    let mut headers = HashMap::new();
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(": ") {
            headers.insert(name.to_ascii_lowercase(), value.to_owned());
        }
    }
    if let Some(size) = headers.get("content-length") {
        let body = &mut reader.take(size.parse().unwrap_or(0));
        std::io::copy(body, &mut std::io::sink())?;
    }
    {
        let mut running = shared.running.lock().unwrap();
        running.0 += 1;
        running.1 = running.1.max(running.0);
    }
    let result = answer(stream, shared, &path, &headers);
    shared.running.lock().unwrap().0 -= 1;
    result
}

fn answer(
    mut stream: &TcpStream,
    shared: &Shared,
    path: &str,
    headers: &HashMap<String, String>,
) -> std::io::Result<()> {
    let mut cut = None;
    let (status, reply) = {
        let mut replies = shared.replies.lock().unwrap();
        match replies.get_mut(path) {
            _ if shared.stop.load(Ordering::SeqCst) => return Ok(()),
            None => (404, Reply::default()),
            Some(reply) if reply.fail_first.0 > 0 => {
                reply.fail_first.0 -= 1;
                (reply.fail_first.1, Reply::default())
            }
            Some(reply) => {
                if reply.cut.0 > 0 {
                    reply.cut.0 -= 1;
                    cut = Some(reply.cut.1);
                }
                let unchanged =
                    reply.etag.is_some() && headers.get("if-none-match") == reply.etag.as_ref();
                let status = if reply.redirect.is_some() {
                    302
                } else if unchanged {
                    304
                } else {
                    reply.status.unwrap_or(200)
                };
                (status, reply.clone())
            }
        }
    };
    let start: usize = headers
        .get("range")
        .filter(|_| status == 200 && !reply.ignore_range)
        .and_then(|range| {
            range
                .strip_prefix("bytes=")?
                .strip_suffix('-')?
                .parse()
                .ok()
        })
        .unwrap_or(0);
    let size = reply.body.len();
    let (status, body) = match status {
        200 if start > 0 && start >= size => (416, &[][..]),
        200 if start > 0 => (206, &reply.body[start..]),
        other if other == 200 || reply.status == Some(other) => (other, &reply.body[..]),
        other => (other, &[][..]),
    };
    let entry = (path.to_owned(), status, start);
    shared.log.lock().unwrap().push(entry);
    let mut head = format!(
        "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if status == 206 {
        head += &format!("Content-Range: bytes {start}-{}/{size}\r\n", size - 1);
    }
    if let Some(etag) = &reply.etag {
        head += &format!("ETag: {etag}\r\n");
    }
    if let Some(to) = &reply.redirect {
        head += &format!("Location: {to}\r\n");
    }
    stream.write_all(format!("{head}\r\n").as_bytes())?;
    let body = &body[..cut.unwrap_or(size).min(body.len())];
    match reply.chunk_pause {
        None => stream.write_all(body)?,
        Some(pause) => {
            for chunk in body.chunks(1024) {
                stream.write_all(chunk)?;
                std::thread::sleep(pause);
            }
        }
    }
    stream.flush()
}

/// Cancels as soon as the unfinished copy of this file has content, and says when that was. A
/// fixed time would be too early on a slow computer, where nothing has arrived by then.
pub async fn cancel_when_started(target: PathBuf, stop: CancellationToken) -> Instant {
    let folder = target.parent().unwrap();
    let name = target.file_name().unwrap().to_string_lossy();
    let has_content = |entry: std::fs::DirEntry| {
        let path = entry.path();
        let unfinished = entry.file_name().to_string_lossy().into_owned();
        unfinished.starts_with(&*name)
            && unfinished.ends_with(".part")
            && std::fs::metadata(path).is_ok_and(|file| file.len() > 0)
    };
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if std::fs::read_dir(folder).is_ok_and(|files| files.flatten().any(has_content)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    stop.cancel();
    Instant::now()
}
