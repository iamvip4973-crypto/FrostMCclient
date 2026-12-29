//! The command line of the game, built from the official version file, the mod loader's
//! entry point and the files on disk. Needs no network.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::player::Player;
use crate::error::{AppError, IoContext, Result};
use crate::install::engine::Fetch;
use crate::install::mojang::{self, Platform, Version};
use crate::install::paths::Root;
use crate::install::{Java, NATIVES, Problems, Recipe, library_of};
use crate::java;

const BRAND: &str = "frost-launcher";
/// Minecraft wants a token. This one is not an account's, so it opens nothing.
const NO_TOKEN: &str = "0";

/// What the user chose for this start.
pub struct Choices<'a> {
    pub player: &'a Player,
    pub memory_mb: u32,
    pub jvm_args: &'a str,
    /// Frost Native shows it behind its menu.
    pub banner: Option<&'a str>,
}

/// Tells Frost Native that its input says who plays. Command lines can be read by every program.
pub const ACCOUNT: &str = "--account";

/// A program start, ready to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    pub directory: PathBuf,
}

#[derive(Debug)]
pub enum Prepared {
    Ready(Invocation),
    /// Files are gone, so the instance has to be repaired first.
    Incomplete(Problems),
}

impl Invocation {
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.arguments).current_dir(&self.directory);
        // Java reads these too. The instance's own settings must be the whole truth.
        for name in ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS"] {
            command.env_remove(name);
        }
        command
    }
}

/// Splits the Java arguments of an instance like a shell would, with "double quotes" around
/// spaces. The error is a message for the user.
pub fn user_arguments(text: &str) -> std::result::Result<Vec<String>, String> {
    let mut arguments = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    for letter in text.chars() {
        match letter {
            '"' => {
                quoted = !quoted;
                current.get_or_insert_default();
            }
            ' ' | '\t' if !quoted => arguments.extend(current.take()),
            _ => current.get_or_insert_default().push(letter),
        }
    }
    if quoted {
        return Err("A quotation mark is missing.".to_owned());
    }
    arguments.extend(current);
    let mut takes_value = false;
    for argument in &arguments {
        if takes_value {
            takes_value = false;
            continue;
        }
        let is = |names: &[&str]| names.contains(&argument.as_str());
        let starts = |names: &[&str]| names.iter().any(|name| argument.starts_with(name));
        if starts(&["-Xmx", "-Xms"]) {
            return Err("Set memory with the memory control, not with -Xmx or -Xms.".to_owned());
        }
        // Java takes the first plain word for the program to start.
        if !argument.starts_with('-') {
            return Err(format!(
                "Java arguments start with a dash, such as -XX:+UseZGC. \"{argument}\" doesn't."
            ));
        }
        if is(&[
            "-cp",
            "-classpath",
            "--class-path",
            "-jar",
            "-m",
            "--module",
        ]) || starts(&["--class-path=", "--module="])
        {
            return Err(format!("Frost sets {argument} itself."));
        }
        if starts(&["-XX:OnError", "-XX:OnOutOfMemoryError"]) {
            return Err("Frost doesn't allow arguments that run other programs.".to_owned());
        }
        takes_value = is(&[
            "--add-opens",
            "--add-exports",
            "--add-reads",
            "--add-modules",
        ]);
    }
    if takes_value {
        return Err("The last argument needs a value.".to_owned());
    }
    Ok(arguments)
}

/// Replaces every `${name}`. Values are not searched again, so a folder with such a name
/// changes nothing.
fn fill(template: &str, value: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        let Some(length) = rest[start..].find('}') else {
            break;
        };
        let name = &rest[start + 2..start + length];
        out.push_str(&rest[..start]);
        match value(name) {
            Some(value) => out.push_str(&value),
            None => {
                log::warn!("unknown placeholder {name} in the version file");
                out.push_str(&rest[start..=start + length]);
            }
        }
        rest = &rest[start + length + 1..];
    }
    out + rest
}

/// Whether a file is there with the size it should have. Comparing hashes is what "Check
/// files" does. Here it would delay every start.
fn present(root: &Root, file: &Fetch) -> Result<bool> {
    let path = root.join(&file.path)?;
    Ok(fs::metadata(path)
        .is_ok_and(|data| data.is_file() && file.size.is_none_or(|size| size == data.len())))
}

/// javaw.exe reports a failed start in a message box and keeps running until somebody closes
/// it. java.exe from the same folder prints the reason, so the launcher can show it.
fn without_boxes(java: &Path) -> PathBuf {
    let console = java.with_file_name("java.exe");
    if cfg!(windows) && console.is_file() {
        console
    } else {
        java.to_owned()
    }
}

fn missing(files: usize) -> Result<Prepared> {
    Ok(Prepared::Incomplete(Problems {
        missing: files,
        ..Problems::default()
    }))
}

fn unknown(minecraft: &str) -> AppError {
    AppError::Launch(format!(
        "Frost doesn't know how to start Minecraft {minecraft}."
    ))
}

/// `directory` must have passed `folders::verify`.
pub fn prepare(directory: &Path, recipe: &Recipe, choices: &Choices) -> Result<Prepared> {
    let user = user_arguments(choices.jvm_args)
        .map_err(|message| AppError::Launch(format!("Java arguments: {message}")))?;
    let platform = Platform::current();
    let library = Root::open(&library_of(directory)?)?;
    let instance = Root::open(directory)?;

    // The version file decides what is run, so this one is always compared completely.
    let id = &recipe.minecraft;
    let Ok(bytes) = fs::read(library.join(&format!("versions/{id}/{id}.json"))?) else {
        return missing(1);
    };
    if !recipe.version_hash.matches(&bytes) {
        return Ok(Prepared::Incomplete(Problems {
            damaged: 1,
            ..Problems::default()
        }));
    }
    let version: Version = mojang::parse(&bytes, "version file")?;
    if version.main_class.is_empty() {
        return Err(unknown(id));
    }

    let index = &version.asset_index;
    let index = library.join(&format!("assets/indexes/{}.json", index.id))?;
    let Ok(assets) = fs::read(index) else {
        return missing(1);
    };
    let (libraries, archives) = recipe.libraries(&version, platform)?;
    // The loader's libraries come first, so its versions win.
    let mut classpath: Vec<Fetch> = recipe
        .loader_files
        .iter()
        .map(|(_, file)| file.clone())
        .collect();
    classpath.extend(
        libraries
            .into_iter()
            // Already unpacked into the instance.
            .filter(|file| !archives.iter().any(|archive| archive.path == file.path)),
    );
    let client = format!("versions/{id}/{id}.jar");
    classpath.push(version.downloads.client.fetch(client)?);
    let logging = version.logging.as_ref().and_then(|all| all.client.as_ref());
    let log_config = logging
        .map(|logging| {
            let path = format!("assets/log_configs/{}", logging.file.id);
            logging.file.file.fetch(path)
        })
        .transpose()?;

    let mut gone = 0;
    let shared = mojang::assets(&assets, "")?;
    for file in classpath.iter().chain(&log_config).chain(&shared) {
        gone += usize::from(!present(&library, file)?);
    }
    for placed in recipe.mods.iter().chain(&recipe.natives) {
        gone += usize::from(!instance.join(&placed.path)?.is_file());
    }
    if gone > 0 {
        return missing(gone);
    }
    let java = match &recipe.java {
        None => {
            return Err(AppError::Launch(format!(
                "Minecraft {id} needs Java {}, which Frost can't download. Install it and choose \
                 it for this instance.",
                recipe.java_major
            )));
        }
        Some(Java::Found { path, .. }) => java::inspect(Path::new(path))
            .ok()
            .filter(|java| java.fit(recipe.java_major).is_ok()),
        Some(Java::Provided { folder, .. }) => java::in_home(&library.join(folder)?),
    };
    let Some(java) = java else {
        return Ok(Prepared::Incomplete(Problems {
            java: true,
            ..Problems::default()
        }));
    };

    let text = |path: &Path| path.to_string_lossy().into_owned();
    if let Some(native) = recipe.native() {
        let program = instance.join(&native.path)?;
        // It is run as it is, so it has to be the one from this launcher.
        if !native.hash.matches_file(&program).unwrap_or(false) {
            return Ok(Prepared::Incomplete(Problems {
                damaged: 1,
                ..Problems::default()
            }));
        }
        let banner = choices.banner.map(|banner| ("--banner", banner.to_owned()));
        let kept = crate::content::fixed(Some(recipe));
        let kept = kept.into_iter().map(|file| ("--keeps", file));
        let arguments = [
            ("--minecraft", text(library.path())),
            ("--version", recipe.minecraft.clone()),
            ("--java", java.path),
            ("--folder", text(instance.path())),
            ("--memory", choices.memory_mb.to_string()),
        ];
        return Ok(Prepared::Ready(Invocation {
            program,
            arguments: arguments
                .into_iter()
                .chain(banner)
                .chain(kept)
                .flat_map(|(key, value)| [key.to_owned(), value])
                .chain([ACCOUNT.to_owned()])
                .collect(),
            directory: instance.path().to_owned(),
        }));
    }
    let natives = instance.path().join(NATIVES);
    // New versions unpack their native libraries there themselves.
    fs::create_dir_all(&natives).context("Could not create the folder for native libraries")?;
    let separator = if cfg!(windows) { ";" } else { ":" };
    let classpath = classpath
        .iter()
        .map(|file| library.join(&file.path).map(|path| text(&path)))
        .collect::<Result<Vec<_>>>()?
        .join(separator);
    let assets_root = text(&library.path().join("assets"));
    let value = |name: &str| {
        Some(match name {
            "auth_player_name" => choices.player.name.clone(),
            "auth_uuid" => choices.player.id.clone(),
            "auth_access_token" | "auth_session" => choices
                .player
                .token
                .as_deref()
                .unwrap_or(NO_TOKEN)
                .to_owned(),
            "clientid" | "auth_xuid" => String::new(),
            "user_type" => if choices.player.token.is_some() {
                "msa"
            } else {
                "legacy"
            }
            .to_owned(),
            "user_properties" => "{}".to_owned(),
            "version_name" => id.clone(),
            "version_type" => version.kind.clone(),
            "game_directory" => text(instance.path()),
            "assets_root" | "game_assets" => assets_root.clone(),
            "assets_index_name" => version.asset_index.id.clone(),
            "natives_directory" => text(&natives),
            "library_directory" => text(&library.path().join("libraries")),
            "launcher_name" => BRAND.to_owned(),
            "launcher_version" => env!("CARGO_PKG_VERSION").to_owned(),
            "classpath" => classpath.clone(),
            "classpath_separator" => separator.to_owned(),
            _ => return None,
        })
    };
    let (jvm, game) = match (&version.arguments, &version.minecraft_arguments) {
        (Some(arguments), _) => (
            mojang::arguments(&arguments.jvm, platform),
            mojang::arguments(&arguments.game, platform),
        ),
        (None, Some(text)) => (
            // Versions before 1.13 leave these to the launcher.
            [
                "-Djava.library.path=${natives_directory}",
                "-Dminecraft.launcher.brand=${launcher_name}",
                "-Dminecraft.launcher.version=${launcher_version}",
                "-cp",
                "${classpath}",
            ]
            .map(str::to_owned)
            .to_vec(),
            text.split_whitespace().map(str::to_owned).collect(),
        ),
        (None, None) => return Err(unknown(id)),
    };

    let mut arguments = vec![
        format!("-Xmx{}M", choices.memory_mb),
        // What the launcher reads. Without it Java uses the old code page of Windows.
        "-Dstdout.encoding=UTF-8".to_owned(),
        "-Dstderr.encoding=UTF-8".to_owned(),
    ];
    arguments.extend(jvm.iter().map(|argument| fill(argument, &value)));
    if let (Some(logging), Some(file)) = (logging, &log_config)
        && !logging.argument.is_empty()
    {
        // Also what protects older versions from the Log4j hole (CVE-2021-44228).
        let path = text(&library.join(&file.path)?);
        let path = |name: &str| (name == "path").then(|| path.clone());
        arguments.push(fill(&logging.argument, &path));
    }
    let (main_class, loader_game) = if recipe.loader_version.is_some() {
        let entrypoint = recipe.entrypoint.clone().unwrap_or_default();
        arguments.extend(entrypoint.jvm);
        (entrypoint.main_class, entrypoint.game)
    } else {
        (version.main_class.clone(), Vec::new())
    };
    // After the others, so the user has the last word.
    arguments.extend(user);
    arguments.push(main_class);
    arguments.extend(game.iter().map(|argument| fill(argument, &value)));
    arguments.extend(loader_game);
    Ok(Prepared::Ready(Invocation {
        program: without_boxes(Path::new(&java.path)),
        arguments,
        directory: instance.path().to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_users_arguments() {
        let split = |text| user_arguments(text).unwrap();
        assert_eq!(split(""), Vec::<String>::new());
        assert_eq!(split("  -XX:+UseZGC   -Da=b "), ["-XX:+UseZGC", "-Da=b"]);
        assert_eq!(split(r#"-Da="x y" "-Db=z w""#), ["-Da=x y", "-Db=z w"]);
        let opens = split("--add-opens java.base/java.lang=ALL-UNNAMED -Da=b");
        assert_eq!(opens.len(), 3);
    }

    #[test]
    fn refuses_arguments_that_break_or_replace_the_start() {
        for text in [
            "-Xmx8G",
            "-Da=b other.Main",
            "other.Main",
            "@file",
            "-cp x",
            "-jar x.jar",
            "--class-path=x",
            "-XX:OnError=calc.exe",
            "\"-XX:OnOutOfMemoryError=calc.exe\"",
            "-Da=\"b",
            "--add-opens",
        ] {
            assert!(user_arguments(text).is_err(), "{text}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn prefers_the_java_that_prints_its_errors() {
        let dir = tempfile::tempdir().unwrap();
        let window = dir.path().join("javaw.exe");
        assert_eq!(without_boxes(&window), window);
        let console = dir.path().join("java.exe");
        fs::write(&console, "").unwrap();
        assert_eq!(without_boxes(&window), console);
    }

    #[test]
    fn placeholders_are_filled_once() {
        let value = |name: &str| match name {
            "a" => Some("${b}".to_owned()),
            "b" => Some("wrong".to_owned()),
            _ => None,
        };
        assert_eq!(fill("x=${a}/${a}!", &value), "x=${b}/${b}!");
        assert_eq!(fill("${new} ${", &value), "${new} ${");
    }
}
