//! The commands that a server knows. Read only to find what a player says in one, because that has to be signed.
//!
//! After <https://minecraft.wiki/w/Java_Edition_protocol/Command_data>. What differs since 26.4 was seen in what a server
//! sends: some kinds say more, and who suggests values is a number.

use crate::buf::{Reader, Result};
use crate::version::{V26_4, before};

/// The number of the suggestions that name their words.
const WORDS: i32 = 4;

#[derive(Clone, Debug)]
enum Kind {
    Root,
    Literal,
    /// How many words it takes.
    Argument(usize),
    /// Everything that follows, said by the player.
    Message,
    /// Everything that follows.
    Rest,
}

#[derive(Clone, Debug)]
struct Node {
    kind: Kind,
    name: String,
    children: Vec<usize>,
    /// Another name for that one, such as `tell` for `msg`.
    redirect: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Commands {
    nodes: Vec<Node>,
    root: usize,
}

impl Commands {
    /// `kinds` are the names of this Minecraft's kinds of arguments, by their numbers.
    pub fn read(data: &[u8], kinds: &[String]) -> Result<Self> {
        let mut r = Reader::new(data);
        let nodes = r.list(|r| node(r, kinds))?;
        let root = r.var()? as usize;
        let places = |node: &Node| node.children.iter().chain(&node.redirect).all(|i| *i < nodes.len());
        if !r.data.is_empty() || root >= nodes.len() || !nodes.iter().all(places) {
            return Err("commands in an unknown form".into());
        }
        Ok(Self { nodes, root })
    }

    /// Name and text of what is said in a command, which comes without its slash.
    pub fn said<'a>(&'a self, command: &'a str) -> Option<(&'a str, &'a str)> {
        self.below(self.nodes.get(self.root)?, command)
    }

    fn below<'a>(&'a self, node: &'a Node, text: &'a str) -> Option<(&'a str, &'a str)> {
        let from = match node.redirect {
            // As in `execute run`: the servers of Minecraft expect no signature behind it.
            Some(i) if i == self.root || !matches!(node.kind, Kind::Literal) => return None,
            Some(i) => &self.nodes[i],
            None => node,
        };
        let children = || from.children.iter().map(|i| &self.nodes[*i]);
        let word = text.split(' ').next()?;
        // A word of the command comes before a value that looks the same.
        let literal = children().find(|n| matches!(n.kind, Kind::Literal) && n.name == word);
        if let Some(literal) = literal {
            return self.below(literal, text[word.len()..].strip_prefix(' ')?);
        }
        children().find_map(|n| match n.kind {
            Kind::Message => (!text.is_empty()).then_some((n.name.as_str(), text)),
            Kind::Argument(words) => self.below(n, after(text, words)?),
            _ => None,
        })
    }
}

/// What follows so many words. Spaces in quotes and brackets do not end one, as in `@e[name="a b"]`.
fn after(text: &str, words: usize) -> Option<&str> {
    let (mut left, mut depth, mut quote, mut escaped) = (words, 0, None, false);
    for (i, c) in text.char_indices() {
        match (quote, c) {
            _ if escaped => escaped = false,
            (Some(_), '\\') => escaped = true,
            (Some(q), _) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[' | '{') => depth += 1,
            (None, ']' | '}') => depth -= 1,
            (None, ' ') if depth <= 0 => {
                left -= 1;
                if left == 0 {
                    return Some(&text[i + 1..]);
                }
            }
            _ => {}
        }
    }
    None
}

fn node(r: &mut Reader, kinds: &[String]) -> Result<Node> {
    let flags = r.u8()?;
    let children = r.list(|r| Ok(r.var()? as usize))?;
    let redirect = if flags & 8 != 0 { Some(r.var()? as usize) } else { None };
    let (kind, name) = match flags & 3 {
        0 => (Kind::Root, String::new()),
        1 => (Kind::Literal, r.string()?),
        _ => {
            let name = r.string()?;
            let id = r.var()?;
            let kind = usize::try_from(id).ok().and_then(|id| kinds.get(id)).ok_or("an unknown kind of argument")?;
            let kind = argument(r, kind.trim_start_matches("minecraft:"))?;
            // Who suggests values for it.
            if flags & 16 != 0 {
                if before(V26_4) {
                    r.string()?;
                } else if r.var()? == WORDS {
                    r.list(Reader::string)?;
                }
            }
            (kind, name)
        }
    };
    Ok(Node { kind, name, children, redirect })
}

fn argument(r: &mut Reader, kind: &str) -> Result<Kind> {
    let new = !before(V26_4);
    let mut limits = |size: usize| -> Result<()> {
        let flags = r.u8()?;
        r.take(size * (flags & 3).count_ones() as usize)?;
        Ok(())
    };
    match kind {
        "brigadier:float" | "float" | "brigadier:integer" | "integer" => limits(4)?,
        "brigadier:double" | "double" | "brigadier:long" | "long" => limits(8)?,
        "entity" | "score_holder" => _ = r.u8()?,
        "time" if new => limits(4)?,
        "time" => _ = r.i32()?,
        "resource" | "resource_key" | "resource_or_tag" | "resource_or_tag_key" | "resource_selector" => _ = r.string()?,
        "vec2" | "vec3" if new => _ = r.u8()?,
        _ if new && (kind.starts_with("context_") || kind.starts_with("loot_") || kind == "slot_source") => _ = r.var()?,
        "brigadier:string" if r.var()? == 2 => return Ok(Kind::Rest),
        _ => {}
    }
    Ok(match kind {
        "message" => Kind::Message,
        "greedy_string" => Kind::Rest,
        "vec3" | "block_pos" => Kind::Argument(3),
        "vec2" | "column_pos" | "rotation" => Kind::Argument(2),
        _ => Kind::Argument(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buf::Writer;

    #[test]
    fn what_is_said_is_found() {
        let kinds = ["entity", "message", "block_pos", "greedy_string"].map(|k| format!("minecraft:{k}"));
        let node = |w: Writer, flags: u8, children: &[i32]| {
            children.iter().fold(w.u8(flags).var(children.len() as i32), |w, c| w.var(*c))
        };
        let mut w = Writer(Vec::new()).var(10);
        w = node(w, 0, &[1, 4, 5, 7, 9]);
        w = node(w, 1, &[2]).string("msg");
        w = node(w, 2, &[3]).string("targets").var(0).u8(2);
        w = node(w, 6, &[]).string("message").var(1);
        w = node(w, 9, &[]).var(1).string("tell");
        w = node(w, 1, &[6]).string("at");
        w = node(w, 2, &[3]).string("place").var(2);
        w = node(w, 1, &[8]).string("plugin");
        w = node(w, 2, &[]).string("text").var(3);
        w = node(w, 9, &[]).var(0).string("run");
        let data = w.var(0).0;
        let commands = Commands::read(&data, &kinds).unwrap();
        let said = |text| commands.said(text);
        assert_eq!(said("msg Frost hello  you"), Some(("message", "hello  you")));
        assert_eq!(said(r#"tell @e[name="a ] b", limit=1] hi"#), Some(("message", "hi")));
        assert_eq!(said("at ~ ~1 ~ hi"), Some(("message", "hi")));
        for none in
            ["", "msg", "msg Frost", "msg Frost ", "plugin msg Frost hi", "unknown msg Frost hi", "run msg Frost hi", "at ~ ~"]
        {
            assert_eq!(said(none), None, "{none}");
        }
        assert!(Commands::read(&data[..data.len() - 1], &kinds).is_err());
        assert!(Commands::read(&data, &kinds[..2]).is_err());
        assert_eq!(Commands::default().said("msg Frost hi"), None);
    }
}
