//! Notices that Frost did not end properly, and writes down why.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Is there while Frost runs.
const MARK: &str = "running";
const REPORT: &str = "crash.txt";

/// Keeps the mark while Frost runs.
pub struct Watch {
    file: File,
    path: PathBuf,
}

/// How the last Frost ended.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Ending {
    #[default]
    Proper,
    /// Closed from outside, or the computer went off.
    Cut,
    /// There is a report about it.
    Crashed,
}

impl Watch {
    pub fn begin(folder: &Path) -> (Option<Self>, Ending) {
        let path = folder.join(MARK);
        let time = |path: &Path| path.metadata().and_then(|m| m.modified()).ok();
        let (began, reported) = (time(&path), time(&folder.join(REPORT)));
        let _ = std::fs::create_dir_all(folder);
        // Without a mark the next start cannot tell, which is no reason not to play.
        let Ok(file) = OpenOptions::new().create(true).write(true).truncate(false).open(&path) else {
            return (None, Ending::Proper);
        };
        // A second Frost leaves the mark of the first alone.
        if file.try_lock().is_err() {
            return (None, Ending::Proper);
        }
        let _ = file.set_modified(SystemTime::now());
        let ending = match began {
            None => Ending::Proper,
            Some(_) if reported >= began => Ending::Crashed,
            Some(_) => Ending::Cut,
        };
        (Some(Self { file, path }), ending)
    }

    /// Frost ends as it should. Without this the mark stays.
    pub fn end(self) {
        // Windows removes only files that are closed.
        drop(self.file);
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Writes a report when something in Frost goes wrong for good. `tell` also says so in a window.
pub fn report_to(folder: &Path, tell: bool) {
    let (file, usual) = (folder.join(REPORT), std::panic::take_hook());
    std::panic::set_hook(Box::new(move |panic| {
        usual(panic);
        let [year, month, day, hour, minute, second] = crate::system::now();
        let version = env!("CARGO_PKG_VERSION");
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        let trace = std::backtrace::Backtrace::force_capture();
        let text = format!(
            "{panic}\n\nFrost Native {version}, Minecraft {}, {}, thread {thread}, \
             {year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}\n\n{trace}\n",
            frost_net::version().name,
            std::env::consts::OS,
        );
        let written = std::fs::write(&file, text);
        if tell && thread == "main" {
            let place = written.map_or_else(|e| e.to_string(), |()| format!("What happened is in {}.", file.display()));
            crate::system::tell(&format!("Frost has stopped because of a mistake in it. {place}"));
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_proper_end_takes_the_mark_away() {
        let folder = std::env::temp_dir().join(format!("frost-watch-{}", std::process::id()));
        let start = || {
            let (watch, ending) = Watch::begin(&folder);
            (watch.unwrap(), ending)
        };
        let (watch, ending) = start();
        assert_eq!(ending, Ending::Proper);
        let second = Watch::begin(&folder);
        assert!(second.0.is_none() && second.1 == Ending::Proper, "another Frost is running");
        watch.end();
        let (watch, ending) = start();
        assert_eq!(ending, Ending::Proper);
        drop(watch);
        let (watch, ending) = start();
        assert_eq!(ending, Ending::Cut);
        // Times of files are a little behind the clock.
        File::create(folder.join(REPORT)).unwrap().set_modified(SystemTime::now()).unwrap();
        drop(watch);
        assert_eq!(start().1, Ending::Crashed);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
