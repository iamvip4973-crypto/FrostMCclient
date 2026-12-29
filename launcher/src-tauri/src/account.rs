//! Signing in with Microsoft, and the check that the player owns Minecraft: Java Edition.
//!
//! The player types a short code on Microsoft's own page, so Frost never sees a password. What
//! Microsoft gives back goes through Xbox Live to Minecraft's servers, which say who the player is
//! and what they own. Only the token for signing in again is kept, encrypted for this Windows
//! user. The one that Minecraft gets lives in memory. No token is written to a log.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, IoContext, Result};
use crate::install::net::{describe, write};
use crate::launch::player::Player;

/// The app "Frost Client" at Microsoft. Public by design: there is no secret with it.
const CLIENT_ID: &str = "488301c1-851b-4ac4-819c-8784ce371c4c";
const SCOPE: &str = "XboxLive.signin offline_access";
const DEVICE: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// Where people type the code, if Microsoft names a page that Frost doesn't know.
const PAGE: &str = "https://www.microsoft.com/link";
const PAGE_HOSTS: [&str; 4] = [
    "www.microsoft.com",
    "microsoft.com",
    "login.microsoftonline.com",
    "login.live.com",
];
const ANSWER_LIMIT: usize = 1024 * 1024;
/// A token that is about to run out is not given to a game.
const MARGIN: Duration = Duration::from_secs(300);

/// Where the tokens go, and nowhere else: redirects are not followed.
struct Endpoints {
    microsoft: String,
    xbox: String,
    xsts: String,
    minecraft: String,
}

impl Endpoints {
    fn official() -> Self {
        Self {
            microsoft: "https://login.microsoftonline.com/consumers/oauth2/v2.0".into(),
            xbox: "https://user.auth.xboxlive.com/user/authenticate".into(),
            xsts: "https://xsts.auth.xboxlive.com/xsts/authorize".into(),
            minecraft: "https://api.minecraftservices.com".into(),
        }
    }
}

/// What is kept on the disk, encrypted.
#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    id: String,
    name: String,
    refresh_token: String,
}

/// Lets a game into servers that check accounts.
struct Session {
    token: String,
    ends: Instant,
}

/// A sign-in that waits for the player to type the code.
struct Waiting {
    device_code: String,
    page: String,
    pause: Duration,
    ends: Instant,
    stop: CancellationToken,
}

/// What the player has to type, and where.
#[derive(Debug, Serialize)]
pub struct Code {
    pub code: String,
    pub page: String,
}

/// What the interface knows about the account.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Status {
    /// Its name. This account has shown that it owns Minecraft.
    pub name: Option<String>,
}

pub struct Accounts {
    file: PathBuf,
    client: Client,
    endpoints: Endpoints,
    saved: Mutex<Option<Saved>>,
    waiting: Mutex<Option<Waiting>>,
    /// Held while the account changes, so an old answer never overwrites a newer one.
    session: tokio::sync::Mutex<Option<Session>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn refused(message: impl Into<String>) -> AppError {
    AppError::SignIn(message.into())
}

fn strange() -> AppError {
    AppError::Network("The sign-in server's answer could not be understood.".to_owned())
}

fn text(value: &Value) -> Result<String> {
    let text = value.as_str().filter(|text| !text.is_empty());
    text.map(str::to_owned).ok_or_else(strange)
}

impl Accounts {
    pub fn open(file: PathBuf) -> Result<Self> {
        Self::build(file, Endpoints::official(), true)
    }

    fn build(file: PathBuf, endpoints: Endpoints, https_only: bool) -> Result<Self> {
        let client = Client::builder()
            .user_agent(concat!("FrostLauncher/", env!("CARGO_PKG_VERSION")))
            .https_only(https_only)
            .redirect(Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|error| AppError::Network(format!("Secure sign-in can't start: {error}")))?;
        let saved = std::fs::read(&file).ok().and_then(|sealed| {
            let saved = vault::open(&sealed).and_then(|bytes| serde_json::from_slice(&bytes).ok());
            if saved.is_none() {
                log::warn!("the saved account can't be read, so nobody is signed in");
            }
            saved
        });
        Ok(Self {
            file,
            client,
            endpoints,
            saved: Mutex::new(saved),
            waiting: Mutex::default(),
            session: tokio::sync::Mutex::default(),
        })
    }

    pub fn status(&self) -> Status {
        Status {
            name: lock(&self.saved).as_ref().map(|saved| saved.name.clone()),
        }
    }

    /// The account's player without a token: for playing offline, after one sign-in.
    pub fn offline(&self) -> Option<Player> {
        lock(&self.saved).as_ref().map(|saved| Player {
            name: saved.name.clone(),
            id: saved.id.clone(),
            token: None,
        })
    }

    /// Asks Microsoft for a code. [`Self::finish`] waits until the player has typed it.
    pub async fn begin(&self) -> Result<Code> {
        let url = format!("{}/devicecode", self.endpoints.microsoft);
        let fields = [("client_id", CLIENT_ID), ("scope", SCOPE)];
        let (status, answer) = self.ask(self.form(&url, &fields)).await?;
        if !status.is_success() {
            return Err(oauth_problem(&answer));
        }
        let page = Url::parse(answer["verification_uri"].as_str().unwrap_or_default()).ok();
        let known = page.filter(|url| {
            url.scheme() == "https" && PAGE_HOSTS.contains(&url.host_str().unwrap_or_default())
        });
        let page = known.map_or_else(|| PAGE.to_owned(), String::from);
        let seconds =
            |name: &str, usual| Duration::from_secs(answer[name].as_u64().unwrap_or(usual));
        let waiting = Waiting {
            device_code: text(&answer["device_code"])?,
            page: page.clone(),
            pause: seconds("interval", 5),
            ends: Instant::now() + seconds("expires_in", 900).min(Duration::from_secs(3600)),
            stop: CancellationToken::new(),
        };
        let code = text(&answer["user_code"])?;
        if let Some(older) = lock(&self.waiting).replace(waiting) {
            older.stop.cancel();
        }
        Ok(Code { code, page })
    }

    /// The page for the code of the sign-in that waits.
    pub fn page(&self) -> Option<String> {
        lock(&self.waiting).as_ref().map(|w| w.page.clone())
    }

    pub fn cancel(&self) {
        if let Some(waiting) = lock(&self.waiting).take() {
            waiting.stop.cancel();
        }
    }

    pub async fn finish(&self) -> Result<Status> {
        let (device_code, mut pause, ends, stop) = {
            let waiting = lock(&self.waiting);
            let Some(w) = waiting.as_ref() else {
                return Err(AppError::Cancelled);
            };
            (w.device_code.clone(), w.pause, w.ends, w.stop.clone())
        };
        let work = async {
            let answer = loop {
                tokio::time::sleep(pause).await;
                if Instant::now() > ends {
                    return Err(oauth_problem(&json!({"error": "expired_token"})));
                }
                let fields = [
                    ("grant_type", DEVICE),
                    ("client_id", CLIENT_ID),
                    ("device_code", &device_code),
                ];
                match self.token(&fields).await {
                    // The player may take a while, and so may their network.
                    Err(AppError::Network(_)) => {}
                    Err(error) => return Err(error),
                    Ok((true, answer)) => break answer,
                    Ok((false, answer)) => match answer["error"].as_str() {
                        Some("authorization_pending") => {}
                        Some("slow_down") => pause += Duration::from_secs(5),
                        _ => return Err(oauth_problem(&answer)),
                    },
                }
            };
            let mut session = self.session.lock().await;
            let refresh_token = text(&answer["refresh_token"])?;
            let (saved, new) = self.enter(&answer, refresh_token).await?;
            // Pressing Cancel in the last moment counts too.
            if stop.is_cancelled() {
                return Err(AppError::Cancelled);
            }
            self.keep(saved)?;
            *session = Some(new);
            Ok(())
        };
        let done = tokio::select! {
            () = stop.cancelled() => return Err(AppError::Cancelled),
            done = work => done,
        };
        self.cancel();
        done.map(|()| self.status())
    }

    /// The account's player with a token for servers that check accounts.
    pub async fn online(&self) -> Result<Player> {
        let mut session = self.session.lock().await;
        let old = lock(&self.saved).clone();
        let Some(old) = old else {
            return Err(refused("Sign in with Microsoft first."));
        };
        if let Some(known) = session.as_ref()
            && known.ends > Instant::now() + MARGIN
        {
            return Ok(player(&old, known));
        }
        let fields = [
            ("grant_type", "refresh_token"),
            ("client_id", CLIENT_ID),
            ("scope", SCOPE),
            ("refresh_token", &old.refresh_token),
        ];
        let (good, answer) = self.token(&fields).await?;
        if !good {
            return Err(oauth_problem(&answer));
        }
        // Microsoft gives a new one each time. It counts even if a later step fails.
        let refresh_token = text(&answer["refresh_token"]).unwrap_or(old.refresh_token.clone());
        self.keep(Saved {
            refresh_token: refresh_token.clone(),
            ..old
        })?;
        match self.enter(&answer, refresh_token).await {
            Ok((saved, new)) => {
                let player = player(&saved, &new);
                self.keep(saved)?;
                *session = Some(new);
                Ok(player)
            }
            Err(error) => {
                if matches!(error, AppError::NotOwned) {
                    self.forget()?;
                }
                Err(error)
            }
        }
    }

    pub async fn sign_out(&self) -> Result<Status> {
        self.cancel();
        let mut session = self.session.lock().await;
        *session = None;
        self.forget()?;
        Ok(self.status())
    }

    fn keep(&self, saved: Saved) -> Result<()> {
        let bytes = serde_json::to_vec(&saved).expect("text can be written as JSON");
        let sealed = vault::seal(&bytes).context("Windows could not protect the account")?;
        write(&self.file, &sealed)?;
        *lock(&self.saved) = Some(saved);
        Ok(())
    }

    fn forget(&self) -> Result<()> {
        match std::fs::remove_file(&self.file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error).context("Could not remove the saved account");
            }
            _ => *lock(&self.saved) = None,
        }
        Ok(())
    }

    /// From Microsoft's token to the player: Xbox Live, its token for Minecraft, Minecraft.
    async fn enter(&self, microsoft: &Value, refresh_token: String) -> Result<(Saved, Session)> {
        let ticket = format!("d={}", text(&microsoft["access_token"])?);
        let body = json!({
            "Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": ticket},
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        });
        let (status, xbox) = self.ask(self.json(&self.endpoints.xbox, &body)).await?;
        expect(status, "Xbox Live")?;
        let body = json!({
            "Properties": {"SandboxId": "RETAIL", "UserTokens": [text(&xbox["Token"])?]},
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT",
        });
        let (status, xsts) = self.ask(self.json(&self.endpoints.xsts, &body)).await?;
        if status == StatusCode::UNAUTHORIZED {
            return Err(xbox_problem(xsts["XErr"].as_u64().unwrap_or(0)));
        }
        expect(status, "Xbox Live")?;
        let identity = format!(
            "XBL3.0 x={};{}",
            text(&xsts["DisplayClaims"]["xui"][0]["uhs"])?,
            text(&xsts["Token"])?
        );
        let base = &self.endpoints.minecraft;
        let url = format!("{base}/authentication/login_with_xbox");
        let body = json!({ "identityToken": identity });
        let (status, login) = self.ask(self.json(&url, &body)).await?;
        if status == StatusCode::FORBIDDEN {
            return Err(refused(
                "Minecraft's servers don't accept sign-ins from Frost yet. Mojang has to approve \
                 the launcher first.",
            ));
        }
        expect(status, "Minecraft")?;
        let token = text(&login["access_token"])?;
        let lifetime = Duration::from_secs(login["expires_in"].as_u64().unwrap_or(0).min(86_400));

        let get = |path: &str| {
            let request = self.client.get(format!("{base}{path}"));
            request.header(AUTHORIZATION, format!("Bearer {token}"))
        };
        let (status, owned) = self.ask(get("/entitlements/mcstore")).await?;
        expect(status, "Minecraft")?;
        if !owns_java(&owned["items"]) {
            return Err(AppError::NotOwned);
        }
        let (status, profile) = self.ask(get("/minecraft/profile")).await?;
        if status == StatusCode::NOT_FOUND {
            return Err(refused(
                "This account has no player name yet. Open the official Minecraft Launcher once, \
                 choose a name there, and sign in again.",
            ));
        }
        expect(status, "Minecraft")?;
        let (id, name) = (text(&profile["id"])?, text(&profile["name"])?);
        // Both end up in a command line. Some very old names break today's rules for names.
        let good_id = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
        let good_name = name.len() <= 25
            && !name.starts_with('-')
            && name.bytes().all(|b| b.is_ascii_graphic());
        if !good_id || !good_name {
            return Err(strange());
        }
        let session = Session {
            token,
            ends: Instant::now() + lifetime,
        };
        let saved = Saved {
            id,
            name,
            refresh_token,
        };
        Ok((saved, session))
    }

    /// Whether Microsoft gave tokens, and its answer.
    async fn token(&self, fields: &[(&str, &str)]) -> Result<(bool, Value)> {
        let url = format!("{}/token", self.endpoints.microsoft);
        let (status, answer) = self.ask(self.form(&url, fields)).await?;
        Ok((status.is_success(), answer))
    }

    fn form(&self, url: &str, fields: &[(&str, &str)]) -> RequestBuilder {
        let mut encoded = Url::parse("form:/").expect("a constant");
        encoded.query_pairs_mut().extend_pairs(fields);
        let request = self.client.post(url);
        let request = request.header(CONTENT_TYPE, "application/x-www-form-urlencoded");
        request.body(encoded.query().unwrap_or_default().to_owned())
    }

    fn json(&self, url: &str, body: &Value) -> RequestBuilder {
        let request = self.client.post(url);
        let request = request.header(CONTENT_TYPE, "application/json");
        request.body(body.to_string())
    }

    /// Answers with an error code are answers too. A server that has trouble is not.
    async fn ask(&self, request: RequestBuilder) -> Result<(StatusCode, Value)> {
        let failed = |error| AppError::Network(describe(error).message);
        let request = request.header(ACCEPT, "application/json");
        let mut response = request.send().await.map_err(failed)?;
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(AppError::Network(
                "There were too many sign-ins in a short time. Wait a few minutes.".to_owned(),
            ));
        }
        if status.is_server_error() {
            return Err(AppError::Network(format!(
                "The sign-in server has a problem right now (error {}).",
                status.as_u16()
            )));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            if bytes.len() + chunk.len() > ANSWER_LIMIT {
                return Err(strange());
            }
            bytes.extend_from_slice(&chunk);
        }
        // Errors can come without a body.
        let answer = serde_json::from_slice(&bytes);
        match answer {
            Ok(answer) => Ok((status, answer)),
            Err(_) if status.is_success() => Err(strange()),
            Err(_) => Ok((status, Value::Null)),
        }
    }
}

fn player(saved: &Saved, session: &Session) -> Player {
    Player {
        name: saved.name.clone(),
        id: saved.id.clone(),
        token: Some(session.token.clone()),
    }
}

fn expect(status: StatusCode, who: &str) -> Result<()> {
    if status.is_success() {
        return Ok(());
    }
    log::warn!("{who} refused the sign-in with {status}");
    Err(refused(format!(
        "{who} refused the sign-in (error {}).",
        status.as_u16()
    )))
}

/// Bought, or part of a Game Pass.
fn owns_java(items: &Value) -> bool {
    let owned = [
        "product_minecraft",
        "game_minecraft",
        "product_game_pass_pc",
        "product_game_pass_ultimate",
    ];
    let items = items.as_array().into_iter().flatten();
    items
        .filter_map(|item| item["name"].as_str())
        .any(|name| owned.contains(&name))
}

fn oauth_problem(answer: &Value) -> AppError {
    let error = answer["error"].as_str().unwrap_or("unknown");
    log::warn!("Microsoft refused the sign-in: {}", error.escape_debug());
    refused(match error {
        "authorization_declined" | "access_denied" => "The sign-in was declined.",
        "expired_token" | "bad_verification_code" => "The code has run out. Try again.",
        "invalid_grant" | "interaction_required" => "Your sign-in has run out. Sign in again.",
        _ => "Microsoft refused the sign-in.",
    })
}

fn xbox_problem(code: u64) -> AppError {
    log::warn!("Xbox Live refused the sign-in with {code}");
    refused(match code {
        2_148_916_227 => "This account is banned from Xbox Live.",
        2_148_916_233 => {
            "This Microsoft account has no Xbox profile yet. Sign in once at xbox.com, then try \
             again."
        }
        2_148_916_235 => "Xbox Live isn't available in this account's country.",
        2_148_916_236 | 2_148_916_237 => {
            "Xbox wants to check the age of this account. Sign in at xbox.com to do that."
        }
        2_148_916_238 => {
            "This is a child's account. A parent has to add it to a Microsoft family first."
        }
        _ => "Xbox Live refused the sign-in.",
    })
}

/// Encrypts with a key that Windows keeps for this user, so a copied file is worth nothing.
#[cfg(windows)]
mod vault {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr().cast_mut(),
        }
    }

    fn take(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: Windows filled the blob: that many bytes, made with LocalAlloc, now ours.
        unsafe {
            let bytes = std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec();
            LocalFree(Some(HLOCAL(blob.pbData.cast())));
            bytes
        }
    }

    pub fn seal(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
        let mut out = CRYPT_INTEGER_BLOB::default();
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        // SAFETY: the input is only read and outlives the call, `out` is ours.
        unsafe { CryptProtectData(&blob(bytes), None, None, None, None, flags, &mut out) }?;
        Ok(take(out))
    }

    pub fn open(sealed: &[u8]) -> Option<Vec<u8>> {
        let mut out = CRYPT_INTEGER_BLOB::default();
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        // SAFETY: as above.
        unsafe { CryptUnprotectData(&blob(sealed), None, None, None, None, flags, &mut out) }
            .ok()?;
        Some(take(out))
    }
}

/// Nothing is kept where Frost can't encrypt it.
#[cfg(not(windows))]
mod vault {
    pub fn seal(_: &[u8]) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn open(_: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::install::test_server::{Reply, Server};

    const ID: &str = "0123456789abcdef0123456789abcdef";

    struct World {
        server: Server,
        dir: tempfile::TempDir,
    }

    impl World {
        /// Servers where everything goes well.
        fn new() -> Self {
            let server = Server::start();
            let set = |path: &str, body: Value| server.set(path, Reply::ok(body.to_string()));
            set(
                "/ms/devicecode",
                json!({"device_code": "dev", "user_code": "ABCD1234", "interval": 0,
                    "verification_uri": "https://evil.example/link", "expires_in": 900}),
            );
            set(
                "/ms/token",
                json!({"access_token": "ms-secret", "refresh_token": "refresh-1"}),
            );
            let claims = json!({"xui": [{"uhs": "hash"}]});
            set("/xbox", json!({"Token": "xbl", "DisplayClaims": claims}));
            set("/xsts", json!({"Token": "xsts", "DisplayClaims": claims}));
            set(
                "/mc/authentication/login_with_xbox",
                json!({"access_token": "mc-secret", "expires_in": 86400}),
            );
            set(
                "/mc/entitlements/mcstore",
                json!({"items": [{"name": "product_minecraft"}, {"name": "game_minecraft"}]}),
            );
            set("/mc/minecraft/profile", json!({"id": ID, "name": "Frosty"}));
            Self {
                server,
                dir: tempfile::tempdir().unwrap(),
            }
        }

        fn file(&self) -> PathBuf {
            self.dir.path().join("account.bin")
        }

        fn open(&self) -> Accounts {
            let endpoints = Endpoints {
                microsoft: self.server.url("/ms"),
                xbox: self.server.url("/xbox"),
                xsts: self.server.url("/xsts"),
                minecraft: self.server.url("/mc"),
            };
            Accounts::build(self.file(), endpoints, false).unwrap()
        }

        fn set(&self, path: &str, status: u16, body: Value) {
            let reply = Reply::ok(body.to_string()).status(status);
            self.server.set(path, reply);
        }

        async fn sign_in(&self, accounts: &Accounts) -> Result<Status> {
            accounts.begin().await?;
            accounts.finish().await
        }
    }

    #[tokio::test]
    async fn one_sign_in_allows_online_and_offline_play() {
        let world = World::new();
        let accounts = world.open();
        assert!(accounts.offline().is_none());
        let code = accounts.begin().await.unwrap();
        assert_eq!(code.code, "ABCD1234");
        assert_eq!(code.page, PAGE, "only Microsoft's own pages are opened");
        let status = accounts.finish().await.unwrap();
        assert_eq!(status.name.as_deref(), Some("Frosty"));
        let player = accounts.online().await.unwrap();
        assert_eq!(player.token.as_deref(), Some("mc-secret"));
        assert_eq!(
            world.server.count("/ms/token", 200),
            1,
            "the session is kept"
        );

        let sealed = std::fs::read(world.file()).unwrap();
        for secret in ["refresh-1", "Frosty", "mc-secret"] {
            let found = sealed.windows(secret.len()).any(|w| w == secret.as_bytes());
            assert!(!found, "{secret} is readable in the file");
        }

        // Another start of the launcher, without any network.
        let World { server, dir } = world;
        let file = dir.path().join("account.bin");
        let endpoints = Endpoints {
            microsoft: server.url("/ms"),
            ..Endpoints::official()
        };
        drop(server);
        let later = Accounts::build(file.clone(), endpoints, false).unwrap();
        assert!(matches!(later.online().await, Err(AppError::Network(_))));
        let player = later.offline().unwrap();
        assert_eq!((player.name.as_str(), player.id.as_str()), ("Frosty", ID));
        assert!(player.token.is_none());
        assert_eq!(later.sign_out().await.unwrap().name, None);
        assert!(!file.exists() && later.offline().is_none());
    }

    #[tokio::test]
    async fn an_account_without_the_game_gets_nothing() {
        let world = World::new();
        let accounts = world.open();
        let bedrock = json!({"items": [{"name": "product_minecraft_bedrock"}]});
        world.set("/mc/entitlements/mcstore", 200, bedrock.clone());
        assert!(matches!(
            world.sign_in(&accounts).await,
            Err(AppError::NotOwned)
        ));
        assert!(accounts.offline().is_none() && !world.file().exists());

        // The same when the game is gone later, for example with a Game Pass.
        let game_pass = json!({"items": [{"name": "product_game_pass_pc"}]});
        world.set("/mc/entitlements/mcstore", 200, game_pass);
        world.sign_in(&accounts).await.unwrap();
        world.set("/mc/entitlements/mcstore", 200, bedrock);
        let accounts = world.open();
        assert!(accounts.offline().is_some());
        assert!(matches!(accounts.online().await, Err(AppError::NotOwned)));
        assert!(accounts.offline().is_none() && !world.file().exists());
    }

    #[tokio::test]
    async fn refusals_are_explained_and_change_nothing() {
        let world = World::new();
        let accounts = world.open();
        for (path, status, body, words) in [
            (
                "/ms/token",
                400,
                json!({"error": "authorization_declined"}),
                "declined",
            ),
            (
                "/ms/token",
                400,
                json!({"error": "expired_token"}),
                "run out",
            ),
            ("/xsts", 401, json!({"XErr": 2_148_916_238_u64}), "child"),
            (
                "/mc/authentication/login_with_xbox",
                403,
                json!({}),
                "approve",
            ),
            ("/mc/minecraft/profile", 404, json!({}), "no player name"),
        ] {
            let world = World::new();
            world.set(path, status, body);
            let accounts = world.open();
            let error = world.sign_in(&accounts).await.unwrap_err();
            assert!(matches!(error, AppError::SignIn(_)));
            assert!(error.to_string().contains(words), "{error}");
            assert!(accounts.offline().is_none());
        }
        // A refresh token that no longer works keeps the account for playing offline.
        world.sign_in(&accounts).await.unwrap();
        world.set("/ms/token", 400, json!({"error": "invalid_grant"}));
        let accounts = world.open();
        assert!(matches!(accounts.online().await, Err(AppError::SignIn(_))));
        assert!(accounts.offline().is_some());
    }

    #[tokio::test]
    async fn waiting_can_be_cancelled() {
        let world = World::new();
        world.set("/ms/token", 400, json!({"error": "authorization_pending"}));
        let accounts = world.open();
        accounts.begin().await.unwrap();
        let stop = async {
            // Until Microsoft was asked once. A fixed time is too short on a busy computer.
            let end = Instant::now() + Duration::from_secs(30);
            while world.server.count("/ms/token", 400) == 0 && Instant::now() < end {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            accounts.cancel();
        };
        let (done, ()) = tokio::join!(accounts.finish(), stop);
        assert!(matches!(done, Err(AppError::Cancelled)));
        assert!(world.server.count("/ms/token", 400) > 0);
        assert!(accounts.finish().await.is_err(), "nothing waits any more");
    }

    #[test]
    fn a_damaged_file_means_signed_out() {
        let world = World::new();
        std::fs::write(world.file(), b"nonsense").unwrap();
        assert!(world.open().offline().is_none());
    }
}
