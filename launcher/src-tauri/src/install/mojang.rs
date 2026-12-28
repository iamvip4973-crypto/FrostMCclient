//! Mojang's official lists: versions, libraries, assets and Java runtimes.
//!
//! This module reads them and answers "which files does this PC need?". It downloads
//! nothing itself.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::engine::Fetch;
use super::hash::Hash;
use super::paths;
use crate::error::{AppError, Result};

pub fn parse<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|error| {
        log::error!("{what}: {error}");
        AppError::Install(format!("Frost doesn't understand the {what}."))
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub versions: Vec<ManifestVersion>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestVersion {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub sha1: String,
    pub release_time: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X64,
    X86,
    Arm64,
}

impl Arch {
    pub fn current() -> Self {
        match std::env::consts::ARCH {
            "aarch64" => Self::Arm64,
            "x86" => Self::X86,
            _ => Self::X64,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::X64 => "64-bit",
            Self::X86 => "32-bit",
            Self::Arm64 => "ARM64",
        }
    }
}

/// The system files are chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    /// Mojang's name: windows, osx or linux.
    pub os: &'static str,
    pub arch: Arch,
}

impl Platform {
    pub fn current() -> Self {
        Self {
            os: match std::env::consts::OS {
                "macos" => "osx",
                "windows" => "windows",
                _ => "linux",
            },
            arch: Arch::current(),
        }
    }

    /// The name of this system in the runtime list.
    fn runtime_key(self) -> &'static str {
        match (self.os, self.arch) {
            ("windows", Arch::X64) => "windows-x64",
            ("windows", Arch::X86) => "windows-x86",
            ("windows", Arch::Arm64) => "windows-arm64",
            ("osx", Arch::Arm64) => "mac-os-arm64",
            ("osx", _) => "mac-os",
            (_, Arch::X86) => "linux-i386",
            _ => "linux",
        }
    }

    /// Whether a library variant such as "natives-windows-arm64" is for this processor. The
    /// official rules only name the system, so the processor is read from the name.
    fn runs(self, classifier: &str) -> bool {
        let has = |text: &str| classifier.contains(text);
        if has("arm64") || has("aarch64") || has("aarch_64") {
            self.arch == Arch::Arm64
        } else if has("x86_64") || has("x64") || has("amd64") {
            self.arch == Arch::X64
        } else if classifier.ends_with("x86") || has("x86_32") {
            self.arch == Arch::X86
        } else {
            true
        }
    }
}

/// The part of a version file that says what to install and how to start it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub id: String,
    /// "release" or "snapshot". The game shows it.
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub main_class: String,
    /// Since 1.13.
    pub arguments: Option<Arguments>,
    /// Before 1.13: the arguments of the game in one text.
    pub minecraft_arguments: Option<String>,
    pub asset_index: AssetIndexRef,
    pub downloads: Downloads,
    /// Missing in some very old versions, which run on Java 8.
    pub java_version: Option<JavaVersion>,
    pub libraries: Vec<Library>,
    pub logging: Option<Logging>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<Argument>,
    #[serde(default)]
    pub jvm: Vec<Argument>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Argument {
    Always(String),
    When {
        rules: Vec<Rule>,
        value: Values,
    },
    /// Something newer than this launcher. It must not stop an installation.
    Unknown(serde::de::IgnoredAny),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Values {
    One(String),
    Many(Vec<String>),
}

/// The arguments that apply to this system, with their placeholders.
pub fn arguments(list: &[Argument], platform: Platform) -> Vec<String> {
    list.iter()
        .flat_map(|argument| match argument {
            Argument::Always(text) => vec![text.clone()],
            Argument::When { rules, value } if allowed(rules, platform) => match value {
                Values::One(text) => vec![text.clone()],
                Values::Many(texts) => texts.clone(),
            },
            _ => Vec::new(),
        })
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetIndexRef {
    pub id: String,
    #[serde(flatten)]
    pub file: Artifact,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Downloads {
    pub client: Artifact,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Artifact {
    /// Only libraries have one.
    pub path: Option<String>,
    pub sha1: String,
    pub size: u64,
    pub url: String,
}

impl Artifact {
    pub fn fetch(&self, path: String) -> Result<Fetch> {
        paths::relative(&path)?;
        Ok(Fetch {
            url: self.url.clone(),
            path,
            hash: Hash::sha1(&self.sha1)?,
            size: Some(self.size),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaVersion {
    pub component: String,
    pub major_version: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Logging {
    pub client: Option<LoggingClient>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoggingClient {
    /// The JVM argument that points at the file, with a ${path} placeholder.
    #[serde(default)]
    pub argument: String,
    pub file: LoggingFile,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoggingFile {
    pub id: String,
    #[serde(flatten)]
    pub file: Artifact,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Library {
    pub name: String,
    pub downloads: Option<LibraryDownloads>,
    /// Older versions: which classifier holds the native libraries of each system.
    pub natives: Option<HashMap<String, String>>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    pub extract: Option<Extract>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LibraryDownloads {
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: HashMap<String, Artifact>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Extract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rule {
    pub action: String,
    pub os: Option<RuleOs>,
    /// Anything else this launcher doesn't know, so it never matches.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RuleOs {
    pub name: Option<String>,
    pub arch: Option<String>,
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// The last matching rule decides. Without rules everything is allowed.
pub fn allowed(rules: &[Rule], platform: Platform) -> bool {
    let matches = |rule: &&Rule| {
        rule.other.is_empty()
            && rule.os.as_ref().is_none_or(|os| {
                os.other.is_empty()
                    && os.name.as_deref().is_none_or(|name| name == platform.os)
                    && os.arch.as_deref().is_none_or(|arch| {
                        arch == match platform.arch {
                            Arch::X64 => "x86_64",
                            Arch::X86 => "x86",
                            Arch::Arm64 => "arm64",
                        }
                    })
            })
    };
    rules.is_empty()
        || rules
            .iter()
            .rfind(matches)
            .is_some_and(|rule| rule.action == "allow")
}

/// A library archive whose native files have to be unpacked before the game can start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeArchive {
    /// Inside the library folder.
    pub path: String,
    pub exclude: Vec<String>,
}

/// "group:artifact:version:classifier" without the version: what a mod loader replaces.
pub fn library_key(name: &str) -> String {
    let mut parts: Vec<_> = name.split(':').collect();
    if parts.len() > 2 {
        parts.remove(2);
    }
    parts.join(":")
}

/// The libraries this PC needs, without the ones in `replaced`, which the mod loader brings
/// in another version.
pub fn libraries(
    version: &Version,
    platform: Platform,
    replaced: &HashSet<String>,
) -> Result<(Vec<Fetch>, Vec<NativeArchive>)> {
    let mut files = Vec::new();
    let mut archives = Vec::new();
    for library in &version.libraries {
        let classifier = library.name.split(':').nth(3).unwrap_or_default();
        if !allowed(&library.rules, platform)
            || !platform.runs(classifier)
            || replaced.contains(&library_key(&library.name))
        {
            continue;
        }
        let Some(downloads) = &library.downloads else {
            return Err(AppError::Install(format!(
                "Frost can't install Minecraft {}: its list has no download for {}.",
                version.id, library.name
            )));
        };
        let mut add = |artifact: &Artifact| -> Result<String> {
            let path = artifact.path.as_deref().unwrap_or_default();
            let path = format!("libraries/{path}");
            files.push(artifact.fetch(path.clone())?);
            Ok(path)
        };
        if let Some(artifact) = &downloads.artifact {
            add(artifact)?;
        }
        let native = library
            .natives
            .as_ref()
            .and_then(|all| all.get(platform.os));
        if let Some(classifier) = native {
            let bits = if platform.arch == Arch::X86 {
                "32"
            } else {
                "64"
            };
            let classifier = classifier.replace("${arch}", bits);
            if let Some(artifact) = downloads.classifiers.get(&classifier) {
                archives.push(NativeArchive {
                    path: add(artifact)?,
                    exclude: library
                        .extract
                        .as_ref()
                        .map(|extract| extract.exclude.clone())
                        .unwrap_or_default(),
                });
            }
        }
    }
    Ok((files, archives))
}

#[derive(Deserialize)]
struct AssetIndex {
    objects: HashMap<String, AssetObject>,
}

#[derive(Deserialize)]
struct AssetObject {
    hash: String,
    size: u64,
}

/// Every asset once: many names share the same file.
pub fn assets(index: &[u8], server: &str) -> Result<Vec<Fetch>> {
    let index: AssetIndex = parse(index, "list of game assets")?;
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for object in index.objects.into_values() {
        let hash = Hash::sha1(&object.hash)?;
        let name = format!("{}/{}", &hash.hex()[..2], hash.hex());
        if seen.insert(name.clone()) {
            files.push(Fetch {
                url: format!("{server}/{name}"),
                path: format!("assets/objects/{name}"),
                hash,
                size: Some(object.size),
            });
        }
    }
    Ok(files)
}

#[derive(Debug, Clone, Deserialize)]
struct RuntimeEntry {
    manifest: RuntimeManifestRef,
    version: RuntimeName,
}

#[derive(Debug, Clone, Deserialize)]
struct RuntimeManifestRef {
    sha1: String,
    url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct RuntimeName {
    name: String,
}

/// A Java runtime Mojang offers for this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runtime {
    /// Its folder inside the library, with the exact version: an update is a new folder, so
    /// a running game never loses its files.
    pub folder: String,
    pub version: String,
    pub manifest_url: String,
    pub manifest_hash: Hash,
}

/// Oracle's Java 8, which needs a licence Frost doesn't have. The other components are
/// builds of OpenJDK (GPL with the Classpath Exception).
const NOT_REDISTRIBUTABLE: &str = "jre-legacy";

pub fn runtime(list: &[u8], component: &str, platform: Platform) -> Result<Option<Runtime>> {
    if component == NOT_REDISTRIBUTABLE {
        return Ok(None);
    }
    // Some systems and components have an empty list.
    let all: HashMap<String, HashMap<String, Vec<RuntimeEntry>>> =
        parse(list, "list of Java runtimes")?;
    let entry = all
        .get(platform.runtime_key())
        .and_then(|components| components.get(component)?.first());
    let Some(entry) = entry else {
        return Ok(None);
    };
    let folder = format!("runtimes/{component}-{}", entry.version.name);
    paths::relative(&folder)?;
    Ok(Some(Runtime {
        folder,
        version: entry.version.name.clone(),
        manifest_url: entry.manifest.url.clone(),
        manifest_hash: Hash::sha1(&entry.manifest.sha1)?,
    }))
}

#[derive(Deserialize)]
struct RuntimeManifest {
    files: HashMap<String, RuntimeFile>,
}

#[derive(Deserialize)]
struct RuntimeFile {
    #[serde(rename = "type")]
    kind: String,
    downloads: Option<RuntimeDownloads>,
}

#[derive(Deserialize)]
struct RuntimeDownloads {
    raw: Artifact,
}

/// The files of a runtime. Links only occur on other systems than Windows and are refused.
pub fn runtime_files(manifest: &[u8], folder: &str) -> Result<Vec<Fetch>> {
    let manifest: RuntimeManifest = parse(manifest, "list of Java files")?;
    let mut files = Vec::new();
    for (name, file) in manifest.files {
        match (file.kind.as_str(), file.downloads) {
            ("directory", _) => {}
            ("file", Some(downloads)) => {
                files.push(downloads.raw.fetch(format!("{folder}/{name}"))?);
            }
            _ => {
                return Err(AppError::Install(
                    "Frost can't install Java on this system.".to_owned(),
                ));
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS: Platform = Platform {
        os: "windows",
        arch: Arch::X64,
    };
    const SHA: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

    fn rules(json: &str) -> Vec<Rule> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn rules_follow_the_system() {
        let not_mac = rules(r#"[{"action":"allow"},{"action":"disallow","os":{"name":"osx"}}]"#);
        assert!(allowed(&not_mac, WINDOWS));
        let mac = Platform {
            os: "osx",
            ..WINDOWS
        };
        assert!(!allowed(&not_mac, mac));
        let only_mac = rules(r#"[{"action":"allow","os":{"name":"osx"}}]"#);
        assert!(!allowed(&only_mac, WINDOWS) && allowed(&only_mac, mac));
        let x86 = rules(r#"[{"action":"allow","os":{"arch":"x86"}}]"#);
        assert!(!allowed(&x86, WINDOWS));
        // Conditions this launcher doesn't know never match.
        let unknown = rules(r#"[{"action":"allow","features":{"is_demo_user":true}}]"#);
        assert!(!allowed(&unknown, WINDOWS));
        let range = r#"[{"action":"allow","os":{"name":"windows","versionRange":{"max":"1"}}}]"#;
        assert!(!allowed(&rules(range), WINDOWS));
        assert!(allowed(&[], WINDOWS));
    }

    fn version(libraries: &str) -> Version {
        let file = format!(r#"{{"sha1":"{SHA}","size":3,"url":"https://x/y"}}"#);
        serde_json::from_str(&format!(
            r#"{{"id":"1.0","assetIndex":{{"id":"1","sha1":"{SHA}","size":3,"url":"https://x"}},
            "downloads":{{"client":{file}}},"libraries":{libraries}}}"#
        ))
        .unwrap()
    }

    fn modern(classifier: &str) -> String {
        format!(
            r#"{{"name":"org.lwjgl:lwjgl:3.3.3:{classifier}","downloads":{{"artifact":
            {{"path":"l-{classifier}.jar","sha1":"{SHA}","size":3,"url":"https://x"}}}},
            "rules":[{{"action":"allow","os":{{"name":"windows"}}}}]}}"#
        )
    }

    #[test]
    fn native_libraries_fit_the_processor() {
        let all = [
            "natives-windows",
            "natives-windows-arm64",
            "natives-windows-x86",
        ];
        let version = version(&format!("[{}]", all.map(modern).join(",")));
        let chosen = |arch| {
            let platform = Platform { arch, ..WINDOWS };
            let (files, _) = libraries(&version, platform, &HashSet::new()).unwrap();
            files.into_iter().map(|file| file.path).collect::<Vec<_>>()
        };
        assert_eq!(chosen(Arch::X64), ["libraries/l-natives-windows.jar"]);
        // The plain one has no processor in its name, so it is always included.
        assert!(chosen(Arch::Arm64).contains(&"libraries/l-natives-windows-arm64.jar".into()));
        assert!(!chosen(Arch::Arm64).contains(&"libraries/l-natives-windows-x86.jar".into()));
        assert!(chosen(Arch::X86).contains(&"libraries/l-natives-windows-x86.jar".into()));
    }

    #[test]
    fn old_versions_name_the_archive_to_unpack() {
        let version = version(&format!(
            r#"[{{"name":"org.lwjgl.lwjgl:lwjgl-platform:2.9.4","natives":{{"windows":"natives-windows-${{arch}}"}},
            "extract":{{"exclude":["META-INF/"]}},"downloads":{{"classifiers":{{"natives-windows-64":
            {{"path":"p-64.jar","sha1":"{SHA}","size":3,"url":"https://x"}}}}}}}}]"#
        ));
        let (files, archives) = libraries(&version, WINDOWS, &HashSet::new()).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(archives[0].path, "libraries/p-64.jar");
        assert_eq!(archives[0].exclude, ["META-INF/"]);
    }

    #[test]
    fn a_loader_replaces_the_same_library_in_another_version() {
        let version = version(&format!("[{}]", modern("natives-windows")));
        let replaced = HashSet::from([library_key("org.lwjgl:lwjgl:9.9:natives-windows")]);
        let (files, _) = libraries(&version, WINDOWS, &replaced).unwrap();
        assert!(files.is_empty());
        assert_eq!(library_key("org.ow2.asm:asm:9.10.1"), "org.ow2.asm:asm");
    }

    #[test]
    fn hostile_lists_are_refused() {
        let evil = modern("x").replace("l-x.jar", "../../../evil.jar");
        let result = libraries(&version(&format!("[{evil}]")), WINDOWS, &HashSet::new());
        assert!(matches!(result, Err(AppError::Unsafe(_))));
        let index = br#"{"objects":{"a":{"hash":"../../evil","size":1}}}"#;
        assert!(assets(index, "https://x").is_err());
        let java = format!(
            r#"{{"files":{{"../../evil.exe":{{"type":"file","downloads":{{"raw":
            {{"sha1":"{SHA}","size":1,"url":"https://x"}}}}}}}}}}"#
        );
        assert!(runtime_files(java.as_bytes(), "runtimes/x").is_err());
    }

    #[test]
    fn assets_with_the_same_content_are_downloaded_once() {
        let index = format!(
            r#"{{"objects":{{"a":{{"hash":"{SHA}","size":3}},"b":{{"hash":"{SHA}","size":3}}}}}}"#
        );
        let files = assets(index.as_bytes(), "https://x").unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, format!("assets/objects/a9/{SHA}"));
        assert_eq!(files[0].url, format!("https://x/a9/{SHA}"));
    }

    #[test]
    fn runtimes_come_from_the_list_except_oracles_java_8() {
        let entry = format!(
            r#"[{{"manifest":{{"sha1":"{SHA}","url":"https://x"}},"version":{{"name":"21.0.13.1-1"}}}}]"#
        );
        let list = format!(
            r#"{{"windows-x64":{{"java-runtime-delta":{entry},"jre-legacy":{entry},"empty":[]}}}}"#
        );
        let find = |component| runtime(list.as_bytes(), component, WINDOWS).unwrap();
        let found = find("java-runtime-delta").unwrap();
        assert_eq!(found.folder, "runtimes/java-runtime-delta-21.0.13.1-1");
        assert_eq!(find("jre-legacy"), None);
        assert_eq!(find("empty"), None);
        assert_eq!(find("other"), None);
    }
}
