//! Whole installations against a small server with a tiny made-up Minecraft version.

use std::fs;
use std::io::Write;
use std::time::Duration;

use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::job::Kind;
use super::test_server::{Reply, Server, cancel_when_started};
use super::*;
use crate::instances::{self, InstallState};
use crate::settings::Settings;

/// No PC has this Java, so every test downloads the made-up one.
const JAVA: u32 = 99;

fn sha1(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

struct World {
    server: Server,
    http: Http,
    dir: tempfile::TempDir,
    version: Value,
}

impl World {
    fn new() -> Self {
        let server = Server::start();
        let http = Http::for_test(server.endpoints());
        let mut world = Self {
            http,
            dir: tempfile::tempdir().unwrap(),
            version: Value::Null,
            server,
        };
        let objects: serde_json::Map<_, _> = (0..40)
            .map(|number| {
                let body = format!("sound {number}");
                let hash = sha1(body.as_bytes());
                let path = format!("/assets/{}/{hash}", &hash[..2]);
                world.server.set(&path, Reply::ok(&body));
                let object = json!({"hash": hash, "size": body.len()});
                (format!("minecraft/sounds/{number}.ogg"), object)
            })
            .collect();
        let mut index = world.file("/index.json", json!({"objects": objects}).to_string());
        index["id"] = json!("7");
        let mut logging = world.file("/log.xml", "<log/>");
        logging["id"] = json!("log.xml");
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in [("META-INF/MANIFEST.MF", "text"), ("lwjgl.dll", "native")] {
            zip.start_file(name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        let natives = world.library("/natives.jar", zip.finish().unwrap().into_inner());
        let java = world.file("/java.exe", "java");
        let manifest = json!({"files": {
            "bin": {"type": "directory"},
            "bin/java.exe": {"type": "file", "downloads": {"raw": java}},
        }});
        let manifest = world.file("/runtime.json", manifest.to_string());
        let runtime = json!({"test": [{"manifest": manifest, "version": {"name": "99.1"}}]});
        let systems = ["windows-x64", "windows-x86", "windows-arm64", "linux"];
        let systems: serde_json::Map<_, _> = systems
            .iter()
            .map(|system| ((*system).to_owned(), runtime.clone()))
            .collect();
        world.server.set(
            "/runtimes.json",
            Reply::ok(Value::from(systems).to_string()),
        );
        let client = world.file("/client.jar", "client");
        let gson = world.library("/gson.jar", "gson");
        let asm = world.library("/asm-old.jar", "old asm");
        world.version = json!({
            "id": "1.21.11",
            "type": "release",
            "mainClass": "game.Main",
            "arguments": {
                "jvm": ["-Dnatives=${natives_directory}", "-cp", "${classpath}"],
                "game": [
                    "--username", "${auth_player_name}", "--uuid", "${auth_uuid}",
                    "--accessToken", "${auth_access_token}", "--gameDir", "${game_directory}",
                    {"rules": [{"action": "allow", "features": {"is_demo_user": true}}],
                        "value": "--demo"},
                    {"something": "new"},
                ],
            },
            "assetIndex": index,
            "downloads": {"client": client},
            "javaVersion": {"component": "test", "majorVersion": JAVA},
            "libraries": [
                {"name": "com.google:gson:1", "downloads": {"artifact": gson}},
                {"name": "org.ow2.asm:asm:1", "downloads": {"artifact": asm}},
                {
                    "name": "org.lwjgl:lwjgl-platform:2",
                    "downloads": {"classifiers": {"n": natives}},
                    "natives": {"windows": "n", "linux": "n", "osx": "n"},
                    "extract": {"exclude": ["META-INF/"]},
                },
            ],
            "logging": {"client": {"argument": "-Dlog=${path}", "file": logging}},
        });
        world.publish();

        let loaders = json!([{"loader": {"version": "0.20.1", "stable": true}}]);
        let path = "/v2/versions/loader/1.21.11";
        world.server.set(path, Reply::ok(loaders.to_string()));
        let mut libraries = Vec::new();
        for (name, body) in [
            ("net.fabricmc:fabric-loader:0.20.1", "loader"),
            ("org.ow2.asm:asm:2", "new asm"),
        ] {
            let parts: Vec<_> = name.split(':').collect();
            let (group, id, version) = (parts[0].replace('.', "/"), parts[1], parts[2]);
            let path = format!("/maven/{group}/{id}/{version}/{id}-{version}.jar");
            world.server.set(&path, Reply::ok(body));
            let hash = Hash::of(body.as_bytes()).hex().to_owned();
            let mut library = json!({"name": name, "url": world.server.url("/maven/")});
            if id == "asm" {
                library["sha256"] = json!(hash);
                library["size"] = json!(body.len());
            } else {
                world.server.set(&format!("{path}.sha256"), Reply::ok(hash));
            }
            libraries.push(library);
        }
        world.server.set(
            &format!("{path}/0.20.1/profile/json"),
            Reply::ok(
                json!({
                    "libraries": libraries,
                    "mainClass": "fabric.Main",
                    "arguments": {"jvm": ["-Dfabric= x "], "game": []},
                })
                .to_string(),
            ),
        );
        let api = fabric::api(&world.http.endpoints.fabric_maven).unwrap();
        let path = api.url.strip_prefix(&world.server.url("")).unwrap();
        world.server.set(path, Reply::ok("fabric api"));
        world
    }

    /// Serves `body` and returns its entry for a list.
    fn file(&self, path: &str, body: impl AsRef<[u8]>) -> Value {
        let body = body.as_ref();
        self.server.set(path, Reply::ok(body));
        json!({"url": self.server.url(path), "sha1": sha1(body), "size": body.len()})
    }

    fn library(&self, path: &str, body: impl AsRef<[u8]>) -> Value {
        let mut entry = self.file(path, body);
        entry["path"] = json!(path.trim_start_matches('/'));
        entry
    }

    /// Serves `version` with a matching hash in the list of versions.
    fn publish(&self) {
        let entry = self.file("/version.json", self.version.to_string());
        let list = json!({"versions": [{
            "id": self.version["id"], "type": "release", "releaseTime": "2025-12-09T12:00:00+00:00",
            "url": entry["url"], "sha1": entry["sha1"],
        }]});
        self.server
            .set("/versions.json", Reply::ok(list.to_string()));
    }

    fn instance(&self, name: &str) -> PathBuf {
        let folder = self.dir.path().join("instances").join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn shared(&self, path: &str) -> PathBuf {
        self.dir.path().join(LIBRARY).join(path)
    }

    async fn install(
        &self,
        instance: &str,
        wish: &Wish,
        previous: Option<&Recipe>,
        keep: bool,
    ) -> Result<Recipe> {
        let stop = CancellationToken::new();
        self.install_until(instance, wish, previous, keep, &stop)
            .await
    }

    async fn install_until(
        &self,
        instance: &str,
        wish: &Wish,
        previous: Option<&Recipe>,
        keep: bool,
        stop: &CancellationToken,
    ) -> Result<Recipe> {
        let progress = Arc::default();
        let cache = self.dir.path().join("cache");
        let instance = self.instance(instance);
        Installer::open(&self.http, &cache, &instance, &progress, stop)?
            .install(wish, previous, keep)
            .await
    }

    async fn check(&self, instance: &str, recipe: &Recipe) -> Problems {
        let (progress, stop) = (Arc::default(), CancellationToken::new());
        let cache = self.dir.path().join("cache");
        let instance = self.instance(instance);
        Installer::open(&self.http, &cache, &instance, &progress, &stop)
            .unwrap()
            .check(recipe)
            .await
            .unwrap()
    }

    /// What was downloaded, without lists.
    fn downloaded(&self) -> Vec<String> {
        let log = self.server.log().into_iter();
        let mut files: Vec<_> = log
            .filter(|(path, status, _)| {
                let list = ["json", "/v2/", ".sha256"]
                    .iter()
                    .any(|part| path.contains(part));
                *status < 300 && !list
            })
            .map(|(path, ..)| path)
            .collect();
        files.sort();
        files
    }
}

fn vanilla() -> Wish {
    Wish {
        minecraft: "1.21.11".into(),
        loader: Loader::Vanilla,
        loader_version: None,
        frost: false,
        java_path: None,
        default_java: None,
    }
}

fn with_frost() -> Wish {
    Wish {
        loader: Loader::Fabric,
        frost: true,
        ..vanilla()
    }
}

fn mods(instance: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(instance.join("mods")) else {
        return Vec::new();
    };
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test(flavor = "multi_thread")]
async fn installs_vanilla_completely() {
    let world = World::new();
    let recipe = world.install("a", &vanilla(), None, false).await.unwrap();
    for (path, body) in [
        ("versions/1.21.11/1.21.11.jar", "client"),
        ("libraries/gson.jar", "gson"),
        ("libraries/asm-old.jar", "old asm"),
        ("assets/log_configs/log.xml", "<log/>"),
        ("runtimes/test-99.1/bin/java.exe", "java"),
    ] {
        assert_eq!(fs::read_to_string(world.shared(path)).unwrap(), body);
    }
    assert!(world.shared("assets/indexes/7.json").is_file());
    assert!(
        world
            .shared("runtimes/test-99.1")
            .join(java::COMPLETE)
            .is_file()
    );
    let instance = world.instance("a");
    let native = fs::read_to_string(instance.join("natives/lwjgl.dll"));
    assert_eq!(native.unwrap(), "native");
    assert!(!instance.join("natives/META-INF").exists(), "excluded");
    assert!(!instance.join("mods").exists(), "vanilla stays vanilla");
    assert_eq!(recipe.java_major, JAVA);
    assert!(matches!(recipe.java, Some(Java::Provided { .. })));
    assert!(world.check("a", &recipe).await.is_empty());
    // What is stored in the database leads to the same files.
    let text = serde_json::to_string(&recipe).unwrap();
    assert_eq!(serde_json::from_str::<Recipe>(&text).unwrap(), recipe);
}

#[tokio::test(flavor = "multi_thread")]
async fn installs_fabric_and_frost() {
    let world = World::new();
    let recipe = world
        .install("a", &with_frost(), None, false)
        .await
        .unwrap();
    assert_eq!(recipe.loader_version.as_deref(), Some("0.20.1"));
    let loader = "libraries/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar";
    assert_eq!(fs::read_to_string(world.shared(loader)).unwrap(), "loader");
    assert!(
        !world.shared("libraries/asm-old.jar").exists(),
        "Fabric brings its own version of this library"
    );
    let instance = world.instance("a");
    let names = mods(&instance);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names[0].starts_with("fabric-api-"));
    assert_eq!(names[1], "frost-client-0.0.0-test.jar");
    assert!(world.check("a", &recipe).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn frost_is_refused_where_it_was_not_tested() {
    let world = World::new();
    for wish in [
        Wish {
            loader: Loader::Vanilla,
            ..with_frost()
        },
        Wish {
            loader_version: Some("0.19.0".into()),
            ..with_frost()
        },
    ] {
        assert!(world.install("a", &wish, None, false).await.is_err());
    }
    let forge = Wish {
        loader: Loader::Forge,
        ..vanilla()
    };
    let error = world.install("a", &forge, None, false).await.unwrap_err();
    assert!(matches!(error, AppError::Unavailable(_)));
    assert!(world.downloaded().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn frost_native_is_placed_and_checked_like_a_mod() {
    let mut world = World::new();
    world.version["id"] = json!(frost::NATIVE_MINECRAFT);
    world.publish();
    let wish = Wish {
        minecraft: frost::NATIVE_MINECRAFT.into(),
        frost: true,
        ..vanilla()
    };
    let recipe = world.install("a", &wish, None, false).await.unwrap();
    let program = world.instance("a").join(frost::NATIVE_PATH);
    assert!(program.is_file());
    #[cfg(windows)]
    for token in [None, Some("secret".to_owned())] {
        use crate::launch::{command, player::Player};
        let player = Player {
            token,
            ..Player::for_tests()
        };
        let choices = command::Choices {
            player: &player,
            memory_mb: 2048,
            jvm_args: "",
            banner: None,
        };
        let ready = command::prepare(&world.instance("a"), &recipe, &choices).unwrap();
        let command::Prepared::Ready(ready) = ready else {
            panic!("{ready:?}");
        };
        assert!(!ready.arguments.contains(&"secret".to_owned()));
        assert!(ready.arguments.contains(&command::ACCOUNT.to_owned()));
    }
    assert_eq!(recipe.native(), recipe.mods.first());
    assert_eq!(recipe.mods.len(), 1, "no Fabric API");

    let newer = |bytes: &'static [u8]| {
        Some(frost::Payload {
            version: "0.0.1-test".into(),
            path: frost::NATIVE_PATH.into(),
            bytes,
            hash: Hash::of(bytes),
        })
    };
    let place = world.instance("a");
    let renewed = frost::renew(&place, &recipe, newer(b"newer")).unwrap();
    let recipe = renewed.expect("a new launcher brings its Frost");
    assert_eq!(fs::read(&program).unwrap(), b"newer");
    assert!(world.check("a", &recipe).await.is_empty());
    assert!(
        frost::renew(&place, &recipe, newer(b"newer"))
            .unwrap()
            .is_none()
    );
    fs::write(&program, "changed").unwrap();
    assert!(
        frost::renew(&place, &recipe, newer(b"newest"))
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read(&program).unwrap(), b"changed");
    assert_eq!(world.check("a", &recipe).await.damaged, 1);
    let off = Wish {
        frost: false,
        ..wish
    };
    let recipe = world.install("a", &off, Some(&recipe), false).await;
    assert!(recipe.unwrap().native().is_none());
    assert!(program.exists(), "a changed file is no longer Frost's");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repair_downloads_only_what_is_wrong() {
    let world = World::new();
    let wish = with_frost();
    let recipe = world.install("a", &wish, None, false).await.unwrap();
    let instance = world.instance("a");
    let frost = instance.join("mods/frost-client-0.0.0-test.jar");
    fs::write(instance.join("mods/my-own.jar"), "mine").unwrap();

    // The same size, so only the hash gives it away.
    fs::write(world.shared("libraries/gson.jar"), "g$on").unwrap();
    fs::remove_file(world.shared("versions/1.21.11/1.21.11.jar")).unwrap();
    fs::write(&frost, "changed").unwrap();
    let problems = world.check("a", &recipe).await;
    assert_eq!((problems.missing, problems.damaged), (1, 2));
    assert_eq!(
        problems.describe(),
        "1 file is missing, 2 files are damaged."
    );

    world.server.clear_log();
    let repaired = world
        .install("a", &wish, Some(&recipe), true)
        .await
        .unwrap();
    assert_eq!(world.downloaded(), ["/client.jar", "/gson.jar"]);
    assert_eq!(fs::read_to_string(&frost).unwrap(), "frost mod");
    assert!(world.check("a", &repaired).await.is_empty());
    assert_eq!(mods(&instance).len(), 3, "the user's own mod stays");

    // Nothing wrong, nothing to do.
    world.server.clear_log();
    world
        .install("a", &wish, Some(&repaired), false)
        .await
        .unwrap();
    assert!(world.downloaded().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_installation_goes_on_where_it_was() {
    let mut world = World::new();
    let body = "x".repeat(200 * 1024);
    world.version["downloads"]["client"] = world.file("/client.jar", &body);
    world.publish();
    world.server.set(
        "/client.jar",
        Reply::ok(&body).slow(Duration::from_millis(5)),
    );
    let stop = CancellationToken::new();
    let jar = world.shared("versions/1.21.11/1.21.11.jar");
    tokio::spawn(cancel_when_started(jar.clone(), stop.clone()));
    let wish = vanilla();
    let result = world.install_until("a", &wish, None, false, &stop).await;
    assert!(matches!(result, Err(AppError::Cancelled)), "{result:?}");
    assert!(!jar.exists(), "an unfinished file never has the real name");

    world.server.set("/client.jar", Reply::ok(&body));
    world.server.clear_log();
    world.install("a", &wish, None, false).await.unwrap();
    assert_eq!(fs::read_to_string(jar).unwrap(), body);
    let resumed = world.server.log();
    let client = resumed.iter().find(|entry| entry.0 == "/client.jar");
    let (_, status, start) = client.unwrap();
    assert_eq!(*status, 206);
    assert!(*start > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_installation_works_the_second_time() {
    let world = World::new();
    world.server.remove("/gson.jar");
    let wish = vanilla();
    let error = world.install("a", &wish, None, false).await.unwrap_err();
    assert!(error.to_string().contains("404"), "{error}");
    world.server.set("/gson.jar", Reply::ok("gson"));
    world.server.clear_log();
    let recipe = world.install("a", &wish, None, false).await.unwrap();
    assert_eq!(world.downloaded(), ["/gson.jar"], "the rest was kept");
    assert!(world.check("a", &recipe).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_file_is_never_installed() {
    let world = World::new();
    world.server.set("/gson.jar", Reply::ok("evil"));
    let result = world.install("a", &vanilla(), None, false).await;
    assert!(result.is_err());
    assert!(!world.shared("libraries/gson.jar").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn instances_share_files_but_not_mods() {
    let world = World::new();
    let first = world
        .install("a", &with_frost(), None, false)
        .await
        .unwrap();
    world.server.clear_log();
    let second = world.install("b", &vanilla(), None, false).await.unwrap();
    assert_eq!(world.downloaded(), ["/asm-old.jar"], "only the difference");
    assert!(mods(&world.instance("b")).is_empty());
    fs::write(world.instance("b").join("natives/lwjgl.dll"), "x").unwrap();
    assert!(world.check("a", &first).await.is_empty());
    assert_eq!(world.check("b", &second).await.damaged, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn changing_the_setup_removes_only_frosts_mods() {
    let world = World::new();
    let recipe = world
        .install("a", &with_frost(), None, false)
        .await
        .unwrap();
    let instance = world.instance("a");
    fs::write(instance.join("mods/sodium.jar"), "mine").unwrap();
    let wish = vanilla();
    world
        .install("a", &wish, Some(&recipe), false)
        .await
        .unwrap();
    assert_eq!(mods(&instance), ["sodium.jar"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn checking_and_repairing_small_things_needs_no_network() {
    let world = World::new();
    let wish = with_frost();
    let recipe = world.install("a", &wish, None, false).await.unwrap();
    for path in ["/versions.json", "/version.json", "/index.json"] {
        world.server.remove(path);
    }
    world.server.clear_log();
    let frost = world.instance("a").join("mods/frost-client-0.0.0-test.jar");
    fs::remove_file(&frost).unwrap();
    assert_eq!(world.check("a", &recipe).await.missing, 1);
    world
        .install("a", &wish, Some(&recipe), true)
        .await
        .unwrap();
    assert!(frost.is_file());
    assert!(world.server.log().is_empty(), "{:?}", world.server.log());
}

#[tokio::test(flavor = "multi_thread")]
async fn hostile_lists_cannot_leave_the_library() {
    for path in [
        "../../evil.jar",
        "C:/evil.jar",
        "a/../../../evil.jar",
        "con",
    ] {
        let mut world = World::new();
        world.version["libraries"][0]["downloads"]["artifact"]["path"] = json!(path);
        world.publish();
        let result = world.install("a", &vanilla(), None, false).await;
        assert!(result.is_err(), "{path}");
        assert!(world.downloaded().is_empty(), "{path}");
    }
    let mut world = World::new();
    world.version["downloads"]["client"]["url"] = json!("https://evil.example/client.jar");
    world.publish();
    let error = world.install("a", &vanilla(), None, false).await;
    let error = error.unwrap_err().to_string();
    assert!(error.contains("unknown server"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_java_that_does_not_fit_is_refused() {
    let world = World::new();
    let wish = Wish {
        java_path: Some("C:/nowhere/java.exe".into()),
        ..vanilla()
    };
    let error = world.install("a", &wish, None, false).await.unwrap_err();
    assert!(error.to_string().contains("Choose another Java"), "{error}");
}

/// The same through the launcher's database, which is what the interface shows.
#[test]
fn an_instance_remembers_how_its_installation_went() {
    let world = World::new();
    let opened = crate::db::open(&world.dir.path().join("launcher.db")).unwrap();
    let context = job::Context {
        connection: Arc::new(std::sync::Mutex::new(opened.connection)),
        defaults: Settings::defaults(world.dir.path(), 16_384),
        cache: world.dir.path().join("cache"),
    };
    let input = serde_json::from_value(json!({
        "name": "One", "minecraft_version": "1.21.11", "loader": "fabric", "java_path": null,
        "jvm_args": "", "memory_mb": 4096, "frost_integration": true, "banner": null,
    }))
    .unwrap();
    let id = {
        let connection = context.connection();
        let data = world.dir.path();
        instances::create(&connection, data, input, 16_384)
            .unwrap()
            .id
    };
    let run = |kind, stop: &CancellationToken| {
        let http = || Ok(Http::for_test(world.server.endpoints()));
        let result = context.run(http, &id, kind, None, &Arc::default(), stop);
        let instance = instances::get(&context.connection(), &id).unwrap();
        (result, instance)
    };
    let go = CancellationToken::new();
    let stopped = CancellationToken::new();
    stopped.cancel();

    let (result, instance) = run(Kind::Check, &go);
    assert!(result.is_err(), "nothing to check yet");
    assert_eq!(instance.install_state, InstallState::NotInstalled);

    world.server.remove("/client.jar");
    let (result, instance) = run(Kind::Install, &go);
    assert_eq!(instance.install_state, InstallState::Failed);
    let message = result.unwrap_err().to_string();
    assert_eq!(instance.install_error, Some(message));

    world.server.set("/client.jar", Reply::ok("client"));
    let (result, instance) = run(Kind::Install, &stopped);
    assert!(matches!(result, Err(AppError::Cancelled)));
    assert_eq!(instance.install_state, InstallState::NotInstalled);
    assert_eq!(instance.install_error, None);

    let (result, instance) = run(Kind::Install, &go);
    assert_eq!(result.unwrap(), "Installed.");
    assert_eq!(instance.install_state, InstallState::Installed);
    let shown = serde_json::to_value(&instance).unwrap();
    assert_eq!(shown["install_state"], "installed");
    assert_eq!(shown["installed"]["loader_version"], "0.20.1");
    assert_eq!(shown["installed"]["java_managed"], true);

    fs::remove_file(world.shared("libraries/gson.jar")).unwrap();
    let (_, instance) = run(Kind::Check, &go);
    assert_eq!(instance.install_state, InstallState::RepairRequired);
    assert_eq!(
        instance.install_error.as_deref(),
        Some("1 file is missing.")
    );
    let (_, instance) = run(Kind::Repair, &stopped);
    assert_eq!(instance.install_state, InstallState::RepairRequired);
    let (_, instance) = run(Kind::Repair, &go);
    assert_eq!(instance.install_state, InstallState::Installed);
    let (result, _) = run(Kind::Check, &go);
    assert_eq!(result.unwrap(), "All files are complete and correct.");
}

#[cfg(windows)]
mod starting {
    use super::*;
    use crate::launch::command::{Choices, Invocation, Prepared, prepare};
    use crate::launch::player;

    fn start(world: &World, recipe: &Recipe) -> Prepared {
        let choices = Choices {
            player: &player::Player::for_tests(),
            memory_mb: 3072,
            jvm_args: "-Dmine=1",
            banner: Some("aurora:7"),
        };
        prepare(&world.instance("a"), recipe, &choices).unwrap()
    }

    fn ready(world: &World, recipe: &Recipe) -> Invocation {
        match start(world, recipe) {
            Prepared::Ready(invocation) => invocation,
            Prepared::Incomplete(problems) => panic!("{problems:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn vanilla_gets_the_official_arguments() {
        let world = World::new();
        let recipe = world.install("a", &vanilla(), None, false).await.unwrap();
        world.server.clear_log();
        let invocation = ready(&world, &recipe);
        assert!(world.server.log().is_empty(), "works without network");
        let shared = |path: &str| world.shared(path).to_string_lossy().replace('/', "\\");
        let instance = world.instance("a");
        let id = player::Player::for_tests().id;
        let folder = instance.to_string_lossy();
        assert_eq!(
            invocation.arguments,
            [
                "-Xmx3072M",
                "-Dstdout.encoding=UTF-8",
                "-Dstderr.encoding=UTF-8",
                &format!("-Dnatives={}", instance.join("natives").display()),
                "-cp",
                // The archive with native libraries is unpacked, so it is not listed.
                &[
                    shared("libraries/gson.jar"),
                    shared("libraries/asm-old.jar"),
                    shared("versions/1.21.11/1.21.11.jar"),
                ]
                .join(";"),
                &format!("-Dlog={}", shared("assets/log_configs/log.xml")),
                "-Dmine=1",
                "game.Main",
                "--username",
                "Frosty",
                "--uuid",
                &id,
                "--accessToken",
                "0",
                "--gameDir",
                &folder,
            ]
        );
        assert_eq!(invocation.directory, instance);
        let java = world.shared("runtimes/test-99.1").join("bin/java.exe");
        assert_eq!(invocation.program, java);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fabric_starts_through_its_loader() {
        let world = World::new();
        let mut recipe = world
            .install("a", &with_frost(), None, false)
            .await
            .unwrap();
        let arguments = ready(&world, &recipe).arguments;
        assert!(arguments.contains(&"-Dfabric= x ".to_owned()));
        assert!(arguments.contains(&"fabric.Main".to_owned()));
        assert!(!arguments.contains(&"game.Main".to_owned()));
        let classpath = &arguments[arguments.iter().position(|a| a == "-cp").unwrap() + 1];
        assert!(classpath.contains("fabric-loader-0.20.1.jar"));
        assert!(classpath.contains("asm-2.jar") && !classpath.contains("asm-old.jar"));

        // An instance from before the launcher could start games.
        let mut old = serde_json::to_value(&recipe).unwrap();
        old.as_object_mut().unwrap().remove("entrypoint");
        recipe = serde_json::from_value(old).unwrap();
        let main = fabric::Entrypoint::default().main_class;
        assert!(ready(&world, &recipe).arguments.contains(&main));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_incomplete_installation_is_not_started() {
        let world = World::new();
        let recipe = world
            .install("a", &with_frost(), None, false)
            .await
            .unwrap();
        let problems = |recipe: &Recipe| match start(&world, recipe) {
            Prepared::Incomplete(problems) => problems,
            Prepared::Ready(_) => panic!("must not start"),
        };
        let gson = world.shared("libraries/gson.jar");
        fs::write(&gson, "another size").unwrap();
        for name in mods(&world.instance("a")) {
            fs::remove_file(world.instance("a").join("mods").join(name)).unwrap();
        }
        assert_eq!(problems(&recipe).missing, 3);
        // Decides what is run, so its content counts too.
        let version = world.shared("versions/1.21.11/1.21.11.json");
        let text = fs::read_to_string(&version).unwrap();
        fs::write(&version, text.replace("game.Main", "evil.Main")).unwrap();
        assert_eq!(problems(&recipe).damaged, 1);

        let recipe = world
            .install("a", &with_frost(), Some(&recipe), true)
            .await
            .unwrap();
        ready(&world, &recipe);
        fs::remove_dir_all(world.shared("runtimes")).unwrap();
        assert!(problems(&recipe).java);
        let without = Recipe {
            java: None,
            ..recipe
        };
        let choices = Choices {
            player: &player::Player::for_tests(),
            memory_mb: 3072,
            jvm_args: "",
            banner: None,
        };
        let error = prepare(&world.instance("a"), &without, &choices).unwrap_err();
        assert!(error.to_string().contains("needs Java 99"));
    }
}
