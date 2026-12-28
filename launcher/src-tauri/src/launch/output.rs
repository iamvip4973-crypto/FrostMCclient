//! What the game prints, as lines the interface can show.
//!
//! Mojang's log configuration prints every message as a small piece of XML, with the plain
//! text version going to `logs/latest.log`. Java itself and early code print plain text.

use std::collections::VecDeque;

use serde::Serialize;

/// Enough for a start with many mods. The full log is in the instance's `logs` folder.
const MAX_LINES: usize = 5_000;
/// Longer messages are cut, so one broken mod can't fill the memory.
const MAX_TEXT: usize = 8_000;

const START: &str = "<log4j:Event";
const END: &str = "</log4j:Event>";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    /// Counts up from 1, also over lines that were dropped.
    pub id: u64,
    #[serde(flatten)]
    pub entry: Entry,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    /// Milliseconds since 1970, when the game said so.
    pub at: Option<i64>,
    pub level: Level,
    /// The game's thread, such as "Render thread".
    pub thread: Option<String>,
    pub text: String,
}

#[derive(Default)]
pub struct Log {
    lines: VecDeque<Line>,
    last: u64,
}

impl Log {
    pub fn push(&mut self, entry: Entry) {
        self.last += 1;
        if self.lines.len() == MAX_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(Line {
            id: self.last,
            entry,
        });
    }

    /// The lines after the one with this id.
    pub fn after(&self, id: u64) -> Vec<Line> {
        let first = self.lines.front().map_or(1, |line| line.id);
        let skip = id.saturating_add(1).saturating_sub(first) as usize;
        self.lines.iter().skip(skip).cloned().collect()
    }

    /// The text of each line, newest first.
    pub fn newest(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().rev().map(|line| line.entry.text.as_str())
    }
}

/// Puts the output of one stream together again.
pub struct Reader {
    /// The event that has started but not ended.
    event: Option<String>,
    /// For plain text that doesn't name a level.
    level: Level,
}

impl Reader {
    pub fn new(level: Level) -> Self {
        Self { event: None, level }
    }

    pub fn feed(&mut self, line: &str) -> Option<Entry> {
        let line = line.trim_end();
        let event = match &mut self.event {
            Some(event) => {
                if event.len() < 2 * MAX_TEXT {
                    event.push('\n');
                    event.push_str(line);
                }
                event
            }
            None if line.trim_start().starts_with(START) => self.event.insert(line.to_owned()),
            None => return self.plain(line),
        };
        if !line.ends_with(END) {
            return None;
        }
        let entry = parse(event);
        self.event = None;
        Some(entry)
    }

    fn plain(&self, line: &str) -> Option<Entry> {
        if line.is_empty() {
            return None;
        }
        // "[12:00:00] [main/WARN]: text" and Fabric's "[12:00:00] [WARN] [Mod/]: text"
        let head: String = line.chars().take(80).collect();
        let names = |level: &str| {
            head.contains(&format!("/{level}]")) || head.contains(&format!("[{level}]"))
        };
        let level = if names("ERROR") || names("FATAL") {
            Level::Error
        } else if names("WARN") {
            Level::Warn
        } else if names("INFO") {
            Level::Info
        } else {
            self.level
        };
        Some(Entry {
            at: None,
            level,
            thread: None,
            text: cut(line),
        })
    }
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_TEXT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn parse(event: &str) -> Entry {
    let head = event.split('>').next().unwrap_or_default();
    let attribute = |name: &str| {
        let start = head.find(&format!(" {name}=\""))? + name.len() + 3;
        let value = head[start..].split('"').next()?;
        Some(unescape(value))
    };
    let part = |name: &str| {
        let open = format!("<log4j:{name}>");
        let start = event.find(&open)? + open.len();
        // Without an end the event was too long.
        let end = event[start..].rfind(&format!("</log4j:{name}>"));
        Some(content(
            &event[start..end.map_or(event.len(), |end| start + end)],
        ))
    };
    let mut text = part("Message").unwrap_or_default();
    if let Some(thrown) = part("Throwable") {
        text = format!("{text}\n{thrown}");
    }
    Entry {
        at: attribute("timestamp").and_then(|text| text.parse().ok()),
        level: match attribute("level").as_deref() {
            Some("ERROR" | "FATAL") => Level::Error,
            Some("WARN") => Level::Warn,
            Some("DEBUG" | "TRACE") => Level::Debug,
            _ => Level::Info,
        },
        thread: attribute("thread"),
        text: cut(text.trim_end()),
    }
}

/// The text of `<![CDATA[...]]>` blocks and escaped text.
fn content(text: &str) -> String {
    const OPEN: &str = "<![CDATA[";
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(OPEN) {
        out.push_str(&unescape(&rest[..start]));
        rest = &rest[start + OPEN.len()..];
        let end = rest.find("]]>");
        out.push_str(&rest[..end.unwrap_or(rest.len())]);
        rest = end.map_or("", |end| &rest[end + 3..]);
    }
    out + &unescape(rest)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<Entry> {
        let mut reader = Reader::new(Level::Info);
        text.lines().filter_map(|line| reader.feed(line)).collect()
    }

    #[test]
    fn reads_the_games_xml() {
        let entries = read(
            r#"<log4j:Event logger="net.minecraft.client.Minecraft" timestamp="1765500000123" level="INFO" thread="Render thread">
  <log4j:Message><![CDATA[Setting user: Frosty]]></log4j:Message>
</log4j:Event>

<log4j:Event logger="x" timestamp="1765500000124" level="ERROR" thread="Worker &quot;1&quot;">
  <log4j:Message><![CDATA[two
lines]]></log4j:Message>
  <log4j:Throwable><![CDATA[java.lang.Error: no
	at a.B.c(B.java:1)
]]></log4j:Throwable>
</log4j:Event>"#,
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "Setting user: Frosty");
        assert_eq!(entries[0].at, Some(1_765_500_000_123));
        assert_eq!(entries[0].thread.as_deref(), Some("Render thread"));
        assert_eq!(entries[1].level, Level::Error);
        assert_eq!(entries[1].thread.as_deref(), Some("Worker \"1\""));
        assert_eq!(
            entries[1].text,
            "two\nlines\njava.lang.Error: no\n\tat a.B.c(B.java:1)"
        );
    }

    #[test]
    fn text_inside_a_message_stays_text() {
        let event = |message: &str| {
            let message = format!("<log4j:Message>{message}</log4j:Message>");
            let entries = read(&format!("{START} level=\"INFO\">{message}{END}"));
            entries[0].text.clone()
        };
        assert_eq!(event("<![CDATA[a </b> &lt;]]>"), "a </b> &lt;");
        assert_eq!(event("<![CDATA[a]]>]]&gt;<![CDATA[b]]>"), "a]]>b");
    }

    #[test]
    fn plain_lines_get_a_level() {
        let entries = read("[12:00:00] [WARN] [FabricLoader/]: odd\nhello\n\n[1] [main/ERROR]: no");
        let levels: Vec<_> = entries.iter().map(|entry| entry.level).collect();
        assert_eq!(levels, [Level::Warn, Level::Info, Level::Error]);
    }

    #[test]
    fn only_new_lines_are_sent_and_old_ones_dropped() {
        let mut log = Log::default();
        assert!(log.after(0).is_empty());
        let mut reader = Reader::new(Level::Info);
        let last = MAX_LINES as u64 + 10;
        for number in 1..=last {
            log.push(reader.feed(&format!("line {number}")).unwrap());
        }
        assert_eq!(log.after(0).len(), MAX_LINES);
        assert_eq!(log.after(last - 2).len(), 2);
        assert!(log.after(last).is_empty());
        assert!(log.after(u64::MAX).is_empty());
        assert_eq!(log.newest().next().unwrap(), format!("line {last}"));
    }

    #[test]
    fn an_endless_message_is_cut() {
        let mut reader = Reader::new(Level::Info);
        reader.feed("<log4j:Event level=\"INFO\"><log4j:Message><![CDATA[a");
        for _ in 0..10_000 {
            assert!(reader.feed("more text of the same message").is_none());
        }
        let entry = reader.feed("]]></log4j:Message></log4j:Event>").unwrap();
        assert!(entry.text.chars().count() <= MAX_TEXT + 1);
        assert!(reader.feed("next").is_some());
    }
}
