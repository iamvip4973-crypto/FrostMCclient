//! HTTPS requests to the servers of Minecraft, Fabric and Modrinth, and to nothing else.

use std::fs;
use std::path::Path;
use std::time::Duration;

use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, ETAG, IF_NONE_MATCH, RETRY_AFTER};
use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url};

use super::hash::Hash;
use crate::error::{AppError, IoContext, Result};

/// Every server the launcher may contact. Addresses come out of downloaded lists, so each
/// one is checked against this, also after a redirect.
const HOSTS: [&str; 15] = [
    "piston-meta.mojang.com",
    "piston-data.mojang.com",
    "launchermeta.mojang.com",
    "launcher.mojang.com",
    "libraries.minecraft.net",
    "resources.download.minecraft.net",
    "meta.fabricmc.net",
    "maven.fabricmc.net",
    "api.modrinth.com",
    "cdn.modrinth.com",
    // Modpacks may also take files from here, and GitHub sends releases on to the last two.
    "github.com",
    "raw.githubusercontent.com",
    "gitlab.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// Lists and version files are far smaller. Stops a broken server from filling the memory.
const METADATA_LIMIT: usize = 16 * 1024 * 1024;
const ATTEMPTS: u32 = 4;

/// Where the lists are. Tests point these at a server of their own.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub versions: String,
    pub runtimes: String,
    pub assets: String,
    pub fabric_meta: String,
    pub fabric_maven: String,
    pub modrinth: String,
}

impl Endpoints {
    pub fn official() -> Self {
        Self {
            versions: "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json".into(),
            // The fixed address of the runtime list the official launcher uses.
            runtimes: "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json".into(),
            assets: "https://resources.download.minecraft.net".into(),
            fabric_meta: "https://meta.fabricmc.net".into(),
            fabric_maven: "https://maven.fabricmc.net".into(),
            modrinth: frost_discover::modrinth::API.into(),
        }
    }
}

/// Why a request failed, and whether trying again can help.
#[derive(Debug)]
pub struct Failure {
    pub message: String,
    pub retry: bool,
    /// The server asked to wait this long.
    pub wait: Option<Duration>,
}

impl Failure {
    pub fn permanent(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retry: false,
            wait: None,
        }
    }

    pub fn temporary(message: impl Into<String>) -> Self {
        Self {
            retry: true,
            ..Self::permanent(message)
        }
    }
}

/// The pause before another attempt: 0.5 s, 1 s, 2 s, up to 8 s, plus up to a quarter so
/// that parallel downloads do not all come back at the same moment.
pub fn backoff(base: Duration, attempt: u32) -> Duration {
    let pause = base * 2u32.pow(attempt.saturating_sub(1).min(4));
    let noise = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |now| now.subsec_nanos() % 250);
    pause + pause * noise / 1000
}

#[derive(Clone)]
pub struct Http {
    client: Client,
    pub endpoints: Endpoints,
    /// First pause between attempts.
    pub pause: Duration,
    /// Only tests talk to this PC itself.
    loopback: bool,
}

impl Http {
    /// Make one per async runtime: open connections belong to the runtime that made them.
    pub fn new() -> Result<Self> {
        Self::build(Endpoints::official(), Duration::from_millis(500), false)
    }

    #[cfg(test)]
    pub fn for_test(endpoints: Endpoints) -> Self {
        Self::build(endpoints, Duration::from_millis(5), true).unwrap()
    }

    fn build(endpoints: Endpoints, pause: Duration, loopback: bool) -> Result<Self> {
        let policy = Policy::custom(move |attempt| {
            if attempt.previous().len() > 5 {
                attempt.error("too many redirects")
            } else if allowed(attempt.url(), loopback) {
                attempt.follow()
            } else {
                attempt.error("the server redirected to an unknown address")
            }
        });
        let client = Client::builder()
            .user_agent(concat!("FrostLauncher/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            // Time without any data, not the time for a whole file.
            .read_timeout(Duration::from_secs(30))
            .redirect(policy)
            .build()
            .map_err(|error| AppError::Network(format!("Secure downloads can't start: {error}")))?;
        Ok(Self {
            client,
            endpoints,
            pause,
            loopback,
        })
    }

    /// A GET request, refused before it is sent when the address is not an official one.
    pub fn get(&self, url: &str) -> std::result::Result<RequestBuilder, Failure> {
        match Url::parse(url) {
            Ok(parsed) if allowed(&parsed, self.loopback) => Ok(self.client.get(parsed)),
            _ => {
                log::error!("refused the address {url:?}");
                Err(Failure::permanent(
                    "The download list points to an unknown server, so nothing was downloaded.",
                ))
            }
        }
    }

    pub async fn send(request: RequestBuilder) -> std::result::Result<Response, Failure> {
        let response = request.send().await.map_err(describe)?;
        let status = response.status();
        if status.is_success() || status == StatusCode::NOT_MODIFIED {
            return Ok(response);
        }
        let host = response.url().host_str().unwrap_or("The server").to_owned();
        let message = format!("{host} answered with error {}.", status.as_u16());
        let retry = status.is_server_error()
            || matches!(
                status,
                StatusCode::REQUEST_TIMEOUT
                    | StatusCode::TOO_MANY_REQUESTS
                    // A leftover that no longer fits. The caller starts over.
                    | StatusCode::RANGE_NOT_SATISFIABLE
            );
        let wait = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok()?.parse().ok())
            .map(|seconds: u64| Duration::from_secs(seconds.min(30)));
        Err(Failure {
            message,
            retry,
            wait,
        })
    }

    /// Downloads something small into memory, trying again when that can help.
    /// Returns None when `etag` is still current.
    async fn fetch(
        &self,
        url: &str,
        etag: Option<&str>,
        body: Option<&str>,
    ) -> Result<Option<(Vec<u8>, String)>> {
        let mut attempt = 1;
        loop {
            match self.fetch_once(url, etag, body).await {
                Ok(found) => return Ok(found),
                Err(failure) if failure.retry && attempt < ATTEMPTS => {
                    log::warn!("{url}: {} (attempt {attempt})", failure.message);
                    let pause = failure.wait.unwrap_or(backoff(self.pause, attempt));
                    tokio::time::sleep(pause).await;
                    attempt += 1;
                }
                Err(failure) => {
                    log::warn!("{url}: {}", failure.message);
                    return Err(AppError::Network(failure.message));
                }
            }
        }
    }

    async fn fetch_once(
        &self,
        url: &str,
        etag: Option<&str>,
        body: Option<&str>,
    ) -> std::result::Result<Option<(Vec<u8>, String)>, Failure> {
        let mut request = self.get(url)?;
        if let Some(body) = body {
            // The address went through the same check.
            let address = request.build().map_err(describe)?.url().clone();
            request = self.client.post(address).body(body.to_owned());
            request = request.header(CONTENT_TYPE, "application/json");
        }
        if let Some(etag) = etag {
            request = request.header(IF_NONE_MATCH, etag);
        }
        let mut response = Self::send(request).await?;
        if response.status() == StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        let header = |name| {
            let value = response.headers().get(name)?;
            Some(value.to_str().ok()?.to_owned())
        };
        let etag = header(ETAG).unwrap_or_default();
        let expected: Option<usize> = header(CONTENT_LENGTH).and_then(|text| text.parse().ok());
        let mut bytes = Vec::with_capacity(expected.unwrap_or(0).min(METADATA_LIMIT));
        while let Some(chunk) = response.chunk().await.map_err(describe)? {
            if bytes.len() + chunk.len() > METADATA_LIMIT {
                return Err(Failure::permanent("The server sent far too much data."));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Some((bytes, etag)))
    }

    /// The answer to a question, which is sent as JSON if there is a body.
    pub async fn ask(&self, url: &str, body: Option<&str>) -> Result<Vec<u8>> {
        Ok(self.fetch(url, None, body).await?.unwrap_or_default().0)
    }

    pub async fn text(&self, url: &str) -> Result<String> {
        let (bytes, _) = self.fetch(url, None, None).await?.unwrap_or_default();
        String::from_utf8(bytes)
            .map_err(|_| AppError::Network("The server sent unreadable text.".to_owned()))
    }

    /// A list that changes over time. Kept in `cache`, asked for again with its ETag, and
    /// taken from the cache when the server can't be reached. The flag says "up to date".
    ///
    /// `valid` decides whether an answer is usable, so a login page of a hotel network
    /// never replaces a good list.
    pub async fn cached<T>(
        &self,
        url: &str,
        cache: &Path,
        valid: impl Fn(&[u8]) -> Option<T>,
    ) -> Result<(T, bool)> {
        let etag_file = cache.with_extension("etag");
        let old = fs::read(cache).ok().and_then(|bytes| valid(&bytes));
        let etag = old
            .as_ref()
            .and_then(|_| fs::read_to_string(&etag_file).ok())
            .filter(|etag| !etag.is_empty());
        let answer = self.fetch(url, etag.as_deref(), None).await;
        match (answer, old) {
            (Ok(None), Some(old)) => Ok((old, true)),
            (Ok(Some((bytes, etag))), old) => match (valid(&bytes), old) {
                (Some(value), _) => {
                    // A list that can't be stored still works for now.
                    let stored =
                        write(cache, &bytes).and_then(|()| write(&etag_file, etag.as_bytes()));
                    if let Err(error) = stored {
                        log::warn!("{error}");
                    }
                    Ok((value, true))
                }
                (None, Some(old)) => Ok((old, false)),
                (None, None) => Err(AppError::Network(
                    "The server's answer could not be understood.".to_owned(),
                )),
            },
            (Err(_), Some(old)) => Ok((old, false)),
            (Err(error), None) => Err(error),
            (Ok(None), None) => Err(AppError::Network(
                "The server's answer could not be understood.".to_owned(),
            )),
        }
    }

    /// A file whose hash is known, so a copy on disk is as good as the server's.
    pub async fn verified(&self, url: &str, hash: &Hash, file: &Path) -> Result<Vec<u8>> {
        if let Ok(bytes) = fs::read(file)
            && hash.matches(&bytes)
        {
            return Ok(bytes);
        }
        let (bytes, _) = self.fetch(url, None, None).await?.unwrap_or_default();
        if !hash.matches(&bytes) {
            return Err(AppError::Network(
                "A downloaded list doesn't match its checksum, so it was not used.".to_owned(),
            ));
        }
        write(file, &bytes)?;
        Ok(bytes)
    }
}

fn allowed(url: &Url, loopback: bool) -> bool {
    let host = url.host_str().unwrap_or_default();
    let official = url.scheme() == "https" && url.port().is_none() && HOSTS.contains(&host);
    official && url.username().is_empty() || loopback && host == "127.0.0.1"
}

/// Replaces `file` in one step, so a crash leaves the old or the new version.
pub fn write(file: &Path, bytes: &[u8]) -> Result<()> {
    let context = || format!("Could not write {}", file.display());
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).context(context())?;
    }
    let mut name = file.as_os_str().to_owned();
    name.push(".part");
    let part = Path::new(&name);
    fs::write(part, bytes).context(context())?;
    super::engine::replace(part, file).context(context())
}

/// Says what went wrong without the long technical chain, which goes to the log.
pub fn describe(error: reqwest::Error) -> Failure {
    let host = error
        .url()
        .and_then(|url| url.host_str())
        .unwrap_or("the server")
        .to_owned();
    let mut chain = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(inner) = source {
        chain = format!("{chain}: {inner}");
        source = inner.source();
    }
    log::warn!("{chain}");
    if error.is_redirect() {
        return Failure::permanent(format!(
            "{host} redirected to an address Frost doesn't know."
        ));
    }
    Failure::temporary(if error.is_timeout() {
        format!("{host} stopped answering.")
    } else if error.is_connect() {
        format!("Frost can't reach {host}. Check your internet connection.")
    } else {
        format!("The connection to {host} was interrupted.")
    })
}

#[cfg(test)]
mod tests {
    use super::super::test_server::{Reply, Server};
    use super::*;

    #[test]
    fn only_official_https_addresses_are_allowed() {
        let ok = |url: &str| allowed(&Url::parse(url).unwrap(), false);
        assert!(ok("https://piston-data.mojang.com/v1/objects/x/client.jar"));
        for url in [
            "http://piston-data.mojang.com/x",
            "https://piston-data.mojang.com.evil.example/x",
            "https://evil.example/piston-data.mojang.com",
            "https://piston-data.mojang.com:8443/x",
            "https://user@piston-data.mojang.com/x",
            "file:///C:/Windows/x",
            "https://127.0.0.1/x",
        ] {
            assert!(!ok(url), "{url}");
        }
    }

    fn number(bytes: &[u8]) -> Option<u32> {
        std::str::from_utf8(bytes).ok()?.parse().ok()
    }

    #[tokio::test]
    async fn a_list_is_cached_and_survives_losing_the_network() {
        let server = Server::start();
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache").join("list.json");
        let http = Http::for_test(server.endpoints());
        let url = server.url("/list");

        server.set("/list", Reply::ok("1").etag("a"));
        assert_eq!(http.cached(&url, &cache, number).await.unwrap(), (1, true));
        // Unchanged: the server sends no body.
        assert_eq!(http.cached(&url, &cache, number).await.unwrap(), (1, true));
        assert_eq!(server.count("/list", 304), 1);
        server.set("/list", Reply::ok("2").etag("b"));
        assert_eq!(http.cached(&url, &cache, number).await.unwrap(), (2, true));
        // An answer that makes no sense does not replace the good one.
        server.set("/list", Reply::ok("<html>log in</html>"));
        assert_eq!(http.cached(&url, &cache, number).await.unwrap(), (2, false));
        drop(server);
        assert_eq!(http.cached(&url, &cache, number).await.unwrap(), (2, false));
        let other = dir.path().join("other.json");
        assert!(matches!(
            http.cached(&url, &other, number).await,
            Err(AppError::Network(_))
        ));
    }

    #[tokio::test]
    async fn temporary_errors_are_tried_again_and_permanent_ones_are_not() {
        let server = Server::start();
        let http = Http::for_test(server.endpoints());
        server.set("/flaky", Reply::ok("fine").fail_first(2, 503));
        assert_eq!(http.text(&server.url("/flaky")).await.unwrap(), "fine");
        assert!(http.text(&server.url("/missing")).await.is_err());
        assert_eq!(server.count("/missing", 404), 1);
    }

    #[tokio::test]
    async fn redirects_to_other_servers_are_refused() {
        let server = Server::start();
        let http = Http::for_test(server.endpoints());
        server.set("/moved", Reply::redirect("https://evil.example/x"));
        let error = http.text(&server.url("/moved")).await.unwrap_err();
        assert!(error.to_string().contains("doesn't know"), "{error}");
    }

    #[tokio::test]
    async fn a_list_with_the_wrong_hash_is_not_used() {
        let server = Server::start();
        let http = Http::for_test(server.endpoints());
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.json");
        let hash = Hash::sha1("a9993e364706816aba3e25717850c26c9cd0d89d").unwrap();
        server.set("/a", Reply::ok("abd"));
        assert!(
            http.verified(&server.url("/a"), &hash, &file)
                .await
                .is_err()
        );
        assert!(!file.exists());
        server.set("/a", Reply::ok("abc"));
        assert_eq!(
            http.verified(&server.url("/a"), &hash, &file)
                .await
                .unwrap(),
            b"abc"
        );
        drop(server);
        assert!(http.verified("", &hash, &file).await.is_ok(), "from disk");
    }
}
