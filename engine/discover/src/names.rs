//! Names that come from strangers.

use std::path::PathBuf;

/// Turns `a/b/c.jar` into a path below a folder. None for everything that could mean another place.
pub fn relative(text: &str) -> Option<PathBuf> {
    let ok = !text.is_empty() && text.len() <= 400 && text.split('/').all(is_plain);
    ok.then(|| text.split('/').collect())
}

/// One file or folder name that means the same thing on every system.
pub fn is_plain(name: &str) -> bool {
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_lowercase();
    let numbered_device = (stem.starts_with("com") || stem.starts_with("lpt"))
        && stem.chars().count() == 4
        && !stem.ends_with('0')
        && !stem.ends_with(|last: char| last.is_ascii_alphabetic());
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*' | '/'))
        && !DEVICES.contains(&stem.as_str())
        && !numbered_device
}

/// An id that a marketplace gave. It becomes a part of addresses.
pub fn is_id(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// For a value within an address.
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_pass() {
        for good in ["mods/a.jar", "config/x y.json", "lib/com", "1.14 Pre-Release 1"] {
            assert!(relative(good).is_some(), "{good}");
        }
        for bad in ["", "..", "a/../b", "/etc", "C:/x", "a\\b", "a/CON", "nul.txt", "com1.dll", "dot.", "a//b", "x:y"] {
            assert!(relative(bad).is_none(), "{bad:?}");
        }
        assert!(is_id("nvQzSEkH") && is_id("fabric-api") && !is_id("a/b") && !is_id("") && !is_id("a?b"));
        assert_eq!(escape("a b&[\"é\"]"), "a%20b%26%5B%22%C3%A9%22%5D");
    }
}
