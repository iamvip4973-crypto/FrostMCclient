//! Finding out why the game ended.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

const MAX_REASON: usize = 300;

/// Problems that are common enough to say what to do about them.
const KNOWN: [(&str, &str); 7] = [
    (
        "java.lang.OutOfMemoryError",
        "Minecraft ran out of memory. Give this instance more.",
    ),
    (
        "Could not reserve enough space",
        "Windows didn't have this much memory free. Close other programs or give this instance \
         less.",
    ),
    (
        "There is insufficient memory",
        "Windows ran out of memory. Close other programs or give this instance less.",
    ),
    (
        "Unrecognized VM option",
        "Java doesn't know one of this instance's Java arguments.",
    ),
    (
        "Unrecognized option",
        "Java doesn't know one of this instance's Java arguments.",
    ),
    (
        "Incompatible mods found",
        "Some mods don't fit together or need another one. The log names them.",
    ),
    (
        "UnsupportedClassVersionError",
        "A mod needs a newer Java than this instance uses.",
    ),
];

/// Written by Frost Native.
const NATIVE: &str = "crash.txt";

/// What was written about a crash.
#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    /// Inside the instance.
    pub path: String,
    pub reason: Option<String>,
}

/// What Minecraft or Java wrote about a crash since the game was started.
pub fn report(directory: &Path, since: SystemTime, pid: u32) -> Option<Report> {
    // Written when Java itself crashes, for example in a graphics driver.
    let java = format!("hs_err_pid{pid}.log");
    let written = |path: &Path| fs::metadata(path).and_then(|data| data.modified()).ok();
    if written(&directory.join(&java)).is_some_and(|written| written >= since) {
        let text = read(&directory.join(&java));
        let frame = text
            .lines()
            .skip_while(|line| !line.starts_with("# Problematic frame:"))
            .nth(1)
            .map(|line| line.trim_start_matches('#').trim())
            .filter(|frame| !frame.is_empty());
        return Some(Report {
            path: java,
            reason: Some(match frame {
                Some(frame) => cut(&format!("Java itself crashed, in {frame}.")),
                None => "Java itself crashed.".to_owned(),
            }),
        });
    }
    if written(&directory.join(NATIVE)).is_some_and(|written| written >= since) {
        // "panicked at file:line:" and then what went wrong.
        let text = read(&directory.join(NATIVE));
        let reason = text.lines().nth(1).filter(|line| !line.is_empty());
        return Some(Report {
            path: NATIVE.to_owned(),
            reason: reason.map(|reason| cut(&format!("Frost Native crashed: {reason}"))),
        });
    }
    let (_, name) = fs::read_dir(directory.join("crash-reports"))
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let written = written(&entry.path())?;
            (name.ends_with(".txt") && written >= since).then_some((written, name))
        })
        .max()?;
    let path = format!("crash-reports/{name}");
    let reason = describe(&read(&directory.join(&path)));
    Some(Report { path, reason })
}

fn read(path: &Path) -> String {
    fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// "Description: Ticking entity" and the exception below it.
fn describe(report: &str) -> Option<String> {
    const TITLE: &str = "Description:";
    let mut lines = report.lines().skip_while(|line| !line.starts_with(TITLE));
    let description = lines.next()?.trim_start_matches(TITLE).trim();
    Some(cut(&match lines.find(|line| !line.trim().is_empty()) {
        Some(exception) => format!("{description} ({})", exception.trim()),
        None => description.to_owned(),
    }))
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_REASON) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// Looks for a known problem in the last lines of the log.
pub fn hint<'a>(newest: impl Iterator<Item = &'a str>) -> Option<&'static str> {
    let last: Vec<&str> = newest.take(200).collect();
    KNOWN
        .iter()
        .find(|(text, _)| last.iter().any(|line| line.contains(text)))
        .map(|(_, hint)| *hint)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const REPORT: &str = "---- Minecraft Crash Report ----\n// Oops.\n\nTime: now\n\
        Description: Manually triggered debug crash\n\njava.lang.Throwable: test\n\tat a.B.c\n";

    #[test]
    fn reads_the_newest_report_of_this_start_only() {
        let dir = tempfile::tempdir().unwrap();
        let start = SystemTime::now() - Duration::from_secs(5);
        assert_eq!(report(dir.path(), start, 1), None);
        let reports = dir.path().join("crash-reports");
        fs::create_dir(&reports).unwrap();
        fs::write(reports.join("crash-a-client.txt"), REPORT).unwrap();
        let found = report(dir.path(), start, 1).unwrap();
        assert_eq!(found.path, "crash-reports/crash-a-client.txt");
        assert_eq!(
            found.reason.as_deref(),
            Some("Manually triggered debug crash (java.lang.Throwable: test)")
        );
        let later = SystemTime::now() + Duration::from_secs(5);
        assert_eq!(report(dir.path(), later, 1), None, "from an earlier start");
    }

    #[test]
    fn reads_what_java_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let text = "#\n# Problematic frame:\n# C  [ig9icd64.dll+0x1]\n#\n";
        fs::write(dir.path().join("hs_err_pid42.log"), text).unwrap();
        let since = SystemTime::UNIX_EPOCH;
        assert_eq!(report(dir.path(), since, 41), None);
        let found = report(dir.path(), since, 42).unwrap();
        let reason = "Java itself crashed, in C  [ig9icd64.dll+0x1].";
        assert_eq!(found.reason.as_deref(), Some(reason));
    }

    #[test]
    fn reads_what_frost_native_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let text = "panicked at client\\src\\main.rs:1:2:\nno blocks\n\nFrost Native 0.0.1\n";
        fs::write(dir.path().join(NATIVE), text).unwrap();
        let found = report(dir.path(), SystemTime::UNIX_EPOCH, 1).unwrap();
        assert_eq!(found.path, "crash.txt");
        assert_eq!(
            found.reason.as_deref(),
            Some("Frost Native crashed: no blocks")
        );
    }

    #[test]
    fn knows_common_problems() {
        let lines = ["last", "Unrecognized VM option 'X'"];
        assert!(hint(lines.into_iter()).unwrap().contains("Java arguments"));
        assert_eq!(hint(["fine"].into_iter()), None);
    }
}
