//! `#if` and its like. The graphics driver does this for the shaders themselves. Here it decides which settings of a pack
//! count, and it is all there is for its `.properties` files.

use std::collections::HashMap;

use crate::expression::{Expression, Memory};

pub type Macros = HashMap<String, String>;

/// Names may stand for others, but not forever.
const DEEPEST: u32 = 16;

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Without what is behind `//` and between `/*` and `*/`, as far as that is in this line.
fn without_comments(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find("/*").filter(|&i| rest.find("//").is_none_or(|j| i < j)) {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..].split_once("*/").map_or("", |(_, after)| after);
        out.push(' ');
    }
    out.push_str(rest.split_once("//").map_or(rest, |(before, _)| before));
    out
}

/// Puts in what the names stand for. A name without a meaning is 0.
fn expand(text: &str, macros: &Macros, depth: u32, out: &mut String) {
    let mut rest = text;
    while let Some(start) = rest.find(is_word) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
        let word = &rest[..end];
        rest = &rest[end..];
        if word.starts_with(|c: char| c.is_ascii_digit()) {
            out.push_str(word);
        } else if word == "defined" {
            let after = rest.trim_start().trim_start_matches(['(', ' ', '\t']);
            let end = after.find(|c| !is_word(c)).unwrap_or(after.len());
            out.push(if macros.contains_key(&after[..end]) { '1' } else { '0' });
            let closes = rest.trim_start().starts_with('(');
            rest = &after[end..];
            if closes {
                rest = rest.trim_start();
                rest = rest.strip_prefix(')').unwrap_or(rest);
            }
        } else if let Some(meaning) = macros.get(word).filter(|_| depth < DEEPEST && out.len() < 1 << 16) {
            out.push('(');
            expand(if meaning.is_empty() { "0" } else { meaning }, macros, depth + 1, out);
            out.push(')');
        } else {
            out.push_str(if matches!(word, "true" | "false") { word } else { "0" });
        }
    }
    out.push_str(rest);
}

fn holds(condition: &str, macros: &Macros) -> bool {
    let mut text = String::new();
    expand(&without_comments(condition), macros, 0, &mut text);
    let value = Expression::parse(&text, &mut 0).and_then(|e| e.value(&|_| None, &mut Memory::default()));
    value.is_some_and(|v| v.parts[0] != 0.0)
}

/// One `#if` that is not closed yet.
struct Open {
    /// Whether what is around it counts.
    outside: bool,
    /// One of its parts has counted already.
    done: bool,
    counts: bool,
}

/// The lines that count. `macros` learns what the text defines. Comments stay, because packs keep settings in them.
pub fn resolve(text: &str, macros: &mut Macros) -> String {
    let mut out = String::with_capacity(text.len());
    let mut open: Vec<Open> = Vec::new();
    let mut in_comment = false;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let mut line = line.to_owned();
        while line.ends_with('\\')
            && let Some(next) = lines.next()
        {
            line.pop();
            line.push_str(next.trim_start());
        }
        let command = line.trim_start().strip_prefix('#').filter(|_| !in_comment).map(str::trim_start);
        // A comment that goes on in the next line.
        let last = if in_comment { Some(0) } else { line.rfind("/*").filter(|&i| line.find("//").is_none_or(|j| i <= j)) };
        in_comment = last.is_some_and(|i| !line[i..].contains("*/"));
        let counts = open.last().is_none_or(|o| o.counts);
        let word = command.map(|c| c.split(|c: char| !is_word(c)).next().unwrap_or_default());
        let after = command.zip(word).map_or("", |(c, w)| c[w.len()..].trim());
        let name = || after.split(|c| !is_word(c)).next().unwrap_or_default();
        match word {
            Some(word @ ("if" | "ifdef" | "ifndef")) => {
                let holds = counts
                    && match word {
                        "if" => holds(after, macros),
                        "ifdef" => macros.contains_key(name()),
                        _ => !macros.contains_key(name()),
                    };
                open.push(Open { outside: counts, done: holds, counts: holds });
            }
            Some("elif") => {
                if let Some(o) = open.last_mut() {
                    o.counts = o.outside && !o.done && holds(after, macros);
                    o.done |= o.counts;
                }
            }
            Some("else") => {
                if let Some(o) = open.last_mut() {
                    o.counts = o.outside && !o.done;
                    o.done = true;
                }
            }
            Some("endif") => {
                open.pop();
            }
            _ if !counts => {}
            Some("define") => {
                let name = name().to_owned();
                let meaning = without_comments(&after[name.len()..]).trim().to_owned();
                macros.insert(name, meaning);
            }
            Some("undef") => {
                macros.remove(name());
            }
            _ => {
                out.push_str(&line);
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_counts_is_left() {
        let text = "#define A 2 // two\n#define B (A * 2)\n#if B == 4 && defined(A) && !defined C\none\n#ifdef C\ntwo\n#else\n\
            three\n#endif\n#elif 1\nfour\n#else\nfive\n#endif\n/* #if 0\n#define D\n*/\nsix = \\\n   seven\n#undef A\n#ifndef A\n\
            eight\n#endif\n#if D\nnine\n#endif";
        let mut macros = Macros::new();
        assert_eq!(resolve(text, &mut macros), "one\nthree\n/* #if 0\n#define D\n*/\nsix = seven\neight\n");
        assert_eq!(macros, Macros::from([("B".into(), "(A * 2)".into())]));
    }

    #[test]
    fn names_that_mean_each_other_come_to_an_end() {
        let mut macros = Macros::from([("A".into(), "B+B".into()), ("B".into(), "A+A".into())]);
        assert_eq!(resolve("#if A\nx\n#endif\ny", &mut macros), "y\n");
    }
}
