//! Finding Java runtimes and reading what they are.
//!
//! Java is never executed here. JDKs and JREs ship a small `release` text file next to
//! `bin`, which is enough to show the version. The processor is in the program's header.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::install::mojang::Arch;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JavaRuntime {
    pub path: String,
    /// For example "21.0.5". None when the runtime has no readable `release` file.
    pub version: Option<String>,
    /// The Java feature release: 8, 17, 21.
    pub major: Option<u32>,
    pub vendor: Option<String>,
    /// "64-bit", "32-bit" or "ARM64".
    pub arch: Option<&'static str>,
    /// Installed by Frost, not by the user.
    pub managed: bool,
}

/// Frost puts this file into a runtime folder once every file of it is there.
pub const COMPLETE: &str = ".frost-runtime";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// The release Minecraft asks for.
    Exact,
    /// Newer. Minecraft usually runs, but mods may not, so only the user may choose it.
    Newer,
}

impl JavaRuntime {
    /// Whether Minecraft can run on this Java. The error is a message for the user.
    pub fn fit(&self, required: u32) -> Result<Fit, String> {
        let expected = Arch::current().label();
        if let Some(arch) = self.arch
            && arch != expected
        {
            return Err(format!(
                "This Java is {arch}, but this PC needs a {expected} one."
            ));
        }
        match self.major {
            None => Err(format!(
                "Frost can't tell the version of this Java. Minecraft needs Java {required}."
            )),
            Some(major) if major == required => Ok(Fit::Exact),
            // Versions made for Java 8 rely on parts that later releases removed.
            Some(major) if major > required && required > 8 => Ok(Fit::Newer),
            Some(major) => Err(format!(
                "This is Java {major}, but this Minecraft version needs Java {required}."
            )),
        }
    }
}

const EXECUTABLES: &[&str] = if cfg!(windows) {
    &["javaw.exe", "java.exe"]
} else {
    &["java"]
};

/// Checks that a path looks like a Java executable. The error is a message for the user.
pub fn inspect(path: &Path) -> Result<JavaRuntime, String> {
    let expected = EXECUTABLES.join(" or ");
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !path.is_absolute() || !EXECUTABLES.contains(&name.as_str()) {
        return Err(format!(
            "Choose the {expected} file of a Java installation."
        ));
    }
    if !path.is_file() {
        return Err(format!("There is no Java at {}.", path.display()));
    }
    let home = path.parent().and_then(Path::parent);
    let release = home
        .and_then(|home| fs::read_to_string(home.join("release")).ok())
        .unwrap_or_default();
    let value = |key: &str| {
        release.lines().find_map(|line| {
            let text = line.strip_prefix(key)?.strip_prefix('=')?;
            Some(text.trim().trim_matches('"').to_owned()).filter(|text| !text.is_empty())
        })
    };
    let version = value("JAVA_VERSION");
    Ok(JavaRuntime {
        path: path.to_string_lossy().into_owned(),
        major: version.as_deref().and_then(major),
        version,
        vendor: value("IMPLEMENTOR"),
        arch: header_arch(path)
            .or_else(|| named_arch(&value("OS_ARCH")?))
            .map(Arch::label),
        managed: home.is_some_and(|home| home.join(COMPLETE).is_file()),
    })
}

/// Reads the processor type from the header of a Windows program.
fn header_arch(path: &Path) -> Option<Arch> {
    let mut file = File::open(path).ok()?;
    let mut start = [0; 64];
    file.read_exact(&mut start).ok()?;
    if &start[..2] != b"MZ" {
        return None;
    }
    let offset = u32::from_le_bytes(start[60..64].try_into().ok()?);
    file.seek(SeekFrom::Start(u64::from(offset))).ok()?;
    let mut header = [0; 6];
    file.read_exact(&mut header).ok()?;
    if &header[..4] != b"PE\0\0" {
        return None;
    }
    match u16::from_le_bytes([header[4], header[5]]) {
        0x8664 => Some(Arch::X64),
        0x014c => Some(Arch::X86),
        0xaa64 => Some(Arch::Arm64),
        _ => None,
    }
}

fn named_arch(name: &str) -> Option<Arch> {
    match name {
        "x86_64" | "amd64" | "x64" => Some(Arch::X64),
        "x86" | "i386" | "i586" | "i686" => Some(Arch::X86),
        "aarch64" | "arm64" => Some(Arch::Arm64),
        _ => None,
    }
}

/// The program of the runtime in this folder.
pub fn in_home(home: &Path) -> Option<JavaRuntime> {
    EXECUTABLES
        .iter()
        .find_map(|name| inspect(&home.join("bin").join(name)).ok())
}

/// "21.0.5" is 21 and "1.8.0_432" is 8.
fn major(version: &str) -> Option<u32> {
    let mut parts = version.split(['.', '_', '-', '+']);
    let first = parts.next()?.parse().ok()?;
    if first == 1 {
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

/// Looks in the places Java installers and the official launcher use, and in `managed`,
/// the folder with the runtimes Frost installed.
pub fn discover(managed: &Path) -> Vec<JavaRuntime> {
    let mut homes: Vec<PathBuf> = subfolders(managed)
        .into_iter()
        // Without the marker the download has not finished.
        .filter(|home| home.join(COMPLETE).is_file())
        .collect();
    homes.extend(std::env::var_os("JAVA_HOME").map(PathBuf::from));
    homes.extend(std::env::var_os("JDK_HOME").map(PathBuf::from));
    if let Some(path) = std::env::var_os("PATH") {
        homes.extend(
            std::env::split_paths(&path)
                .filter(|folder| folder.file_name().is_some_and(|name| name == "bin"))
                .filter_map(|folder| folder.parent().map(Path::to_owned)),
        );
    }
    for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
        let Some(root) = std::env::var_os(variable).map(PathBuf::from) else {
            continue;
        };
        for vendor in [
            "Java",
            "Eclipse Adoptium",
            "Microsoft",
            "Zulu",
            "BellSoft",
            "Amazon Corretto",
        ] {
            homes.extend(subfolders(&root.join(vendor)));
        }
        homes.extend(mojang_runtimes(
            &root.join("Minecraft Launcher").join("runtime"),
        ));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        homes.extend(mojang_runtimes(&local.join(
            "Packages/Microsoft.4297127D64EC6_8wekyb3d8bbwe/LocalCache/Local/runtime",
        )));
        homes.extend(subfolders(&local.join("Programs").join("Eclipse Adoptium")));
    }
    if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
        homes.extend(mojang_runtimes(&roaming.join(".minecraft").join("runtime")));
    }
    homes.extend(subfolders(Path::new("/usr/lib/jvm")));

    // Keyed by the real location, so links to the same Java show up once.
    let mut found = BTreeMap::new();
    for home in homes {
        if let (Some(runtime), Ok(real)) = (in_home(&home), fs::canonicalize(&home)) {
            found.entry(real).or_insert(runtime);
        }
    }
    let mut runtimes: Vec<_> = found.into_values().collect();
    runtimes.sort_by(|a, b| b.major.cmp(&a.major).then_with(|| a.path.cmp(&b.path)));
    runtimes
}

fn subfolders(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

/// Mojang nests runtimes as `<component>/<platform>/<component>`.
fn mojang_runtimes(root: &Path) -> Vec<PathBuf> {
    subfolders(root)
        .iter()
        .flat_map(|component| subfolders(component))
        .flat_map(|platform| subfolders(&platform))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_java(release: Option<&str>) -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("bin")).unwrap();
        let executable = home.path().join("bin").join(EXECUTABLES[0]);
        fs::write(&executable, "").unwrap();
        if let Some(text) = release {
            fs::write(home.path().join("release"), text).unwrap();
        }
        (home, executable)
    }

    #[test]
    fn reads_version_and_vendor_without_running_java() {
        let (_home, path) = fake_java(Some(
            "IMPLEMENTOR=\"Eclipse Adoptium\"\nJAVA_VERSION=\"21.0.5\"\n",
        ));
        let runtime = inspect(&path).unwrap();
        assert_eq!(runtime.major, Some(21));
        assert_eq!(runtime.version.as_deref(), Some("21.0.5"));
        assert_eq!(runtime.vendor.as_deref(), Some("Eclipse Adoptium"));
    }

    /// The smallest file that has the header of a Windows program.
    fn program(machine: u16) -> Vec<u8> {
        let mut bytes = vec![0; 70];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 64;
        bytes[64..68].copy_from_slice(b"PE\0\0");
        bytes[68..].copy_from_slice(&machine.to_le_bytes());
        bytes
    }

    #[test]
    fn reads_the_processor_from_the_program_or_the_release_file() {
        let (_home, path) = fake_java(Some("JAVA_VERSION=\"21\"\nOS_ARCH=\"aarch64\"\n"));
        assert_eq!(inspect(&path).unwrap().arch, Some("ARM64"));
        // The program itself is more reliable than the text next to it.
        fs::write(&path, program(0x8664)).unwrap();
        assert_eq!(inspect(&path).unwrap().arch, Some("64-bit"));
        fs::write(&path, program(0x014c)).unwrap();
        assert_eq!(inspect(&path).unwrap().arch, Some("32-bit"));
    }

    #[test]
    fn compatibility_depends_on_release_and_processor() {
        let java = |major, arch| JavaRuntime {
            path: String::new(),
            version: None,
            major,
            vendor: None,
            arch: Some(arch),
            managed: false,
        };
        let here = Arch::current().label();
        assert_eq!(java(Some(21), here).fit(21), Ok(Fit::Exact));
        assert_eq!(java(Some(25), here).fit(21), Ok(Fit::Newer));
        assert!(java(Some(17), here).fit(21).is_err());
        assert!(java(Some(21), here).fit(8).is_err());
        assert!(java(None, here).fit(21).is_err());
        assert!(java(Some(21), "32-bit").fit(21).is_err());
    }

    #[test]
    fn frosts_own_runtimes_count_only_when_complete() {
        let managed = tempfile::tempdir().unwrap();
        let home = managed.path().join("java-runtime-delta-21");
        fs::create_dir_all(home.join("bin")).unwrap();
        fs::write(home.join("bin").join(EXECUTABLES[0]), program(0x8664)).unwrap();
        fs::write(home.join("release"), "JAVA_VERSION=\"21.0.13\"").unwrap();
        let ours = || {
            let all = discover(managed.path());
            all.into_iter().filter(|java| java.managed).count()
        };
        assert_eq!(ours(), 0);
        fs::write(home.join(COMPLETE), "").unwrap();
        assert_eq!(ours(), 1);
    }

    #[test]
    fn understands_old_version_numbers() {
        assert_eq!(major("1.8.0_432"), Some(8));
        assert_eq!(major("17"), Some(17));
        assert_eq!(major("25-ea"), Some(25));
        assert_eq!(major("unknown"), None);
    }

    #[test]
    fn a_missing_release_file_means_unknown_not_wrong() {
        let (_home, path) = fake_java(None);
        assert_eq!(inspect(&path).unwrap().version, None);
    }

    #[test]
    fn rejects_other_programs_and_missing_files() {
        let (home, path) = fake_java(None);
        let other = home.path().join("bin").join("cmd.exe");
        fs::write(&other, "").unwrap();
        assert!(inspect(&other).is_err());
        assert!(inspect(Path::new(EXECUTABLES[0])).is_err());
        fs::remove_file(&path).unwrap();
        assert!(inspect(&path).is_err());
    }
}
