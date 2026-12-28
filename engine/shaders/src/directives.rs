//! What a program says about how it wants to be used, in comments and constants.

use std::collections::BTreeMap;

use crate::expression::{Expression, Memory, Value};
use crate::preprocess::{Macros, resolve};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Directives {
    /// The buffers that the program writes, in the order of its outputs.
    pub targets: Vec<usize>,
    pub constants: BTreeMap<String, String>,
    /// What the text defines at its end.
    pub macros: Macros,
}

/// A number or several, with names for others.
pub fn evaluate(text: &str, macros: &Macros) -> Option<Value> {
    fn inner(text: &str, macros: &Macros, depth: u32) -> Option<Value> {
        let names = |name: &str| (depth < 16).then(|| inner(macros.get(name)?, macros, depth + 1)).flatten();
        Expression::parse(text, &mut 0)?.value(&names, &mut Memory::default())
    }
    inner(text, macros, 0)
}

/// The largest number behind `before`.
fn highest(text: &str, before: &str) -> Option<usize> {
    let numbers = text.split(before).skip(1).filter_map(|rest| {
        let rest = rest.trim_start_matches([' ', '=']);
        rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())].parse().ok()
    });
    numbers.filter(|n| *n < 16).max()
}

impl Directives {
    pub fn read(program: &str) -> Self {
        let mut macros = Macros::new();
        let text = resolve(program, &mut macros);
        let mut found = Self::default();
        let after = |name: &str| {
            // The last one that counts wins.
            let (_, rest) = text.rsplit_once(name)?;
            rest.split_once("*/").map(|(list, _)| list.trim())
        };
        let place = |name: &str| text.rfind(name);
        found.targets = if place("RENDERTARGETS:") > place("DRAWBUFFERS:") {
            after("RENDERTARGETS:").into_iter().flat_map(|l| l.split(',')).filter_map(|n| n.trim().parse().ok()).collect()
        } else {
            after("DRAWBUFFERS:").into_iter().flat_map(str::chars).filter_map(|c| Some(c.to_digit(10)? as usize)).collect()
        };
        found.targets.retain(|t| *t < 16);
        found.targets.truncate(8);
        if found.targets.is_empty() {
            let last = highest(&text, "gl_FragData[").max(highest(&text, "location")).unwrap_or(0);
            found.targets = (0..=last.min(7)).collect();
        }
        for line in text.lines() {
            let Some((set, _)) = line.trim().strip_prefix("const ").and_then(|l| l.split_once(';')) else { continue };
            let Some((name, value)) = set.split_once('=') else { continue };
            let Some((_, name)) = name.trim().rsplit_once(' ') else { continue };
            found.constants.insert(name.to_owned(), value.trim().to_owned());
        }
        found.macros = macros;
        found
    }

    pub fn number(&self, name: &str) -> Option<f32> {
        Some(evaluate(self.constants.get(name)?, &self.macros)?.parts[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_say_what_they_want() {
        let program = "#version 120\n#define FAR 96.0\n/*\nconst int colortex1Format = RGBA16F;\n*/\n\
            const float shadowDistance = FAR * 2; // [1 2]\nconst vec4 colortex2ClearColor = vec4(0.0, 1.0, 0.0, 1.0);\n\
            #if 1\n/* DRAWBUFFERS:06 */\n#else\n/* DRAWBUFFERS:3 */\n#endif\nvoid main() {}";
        let found = Directives::read(program);
        assert_eq!(found.targets, [0, 6]);
        assert_eq!(found.constants["colortex1Format"], "RGBA16F");
        assert_eq!(found.number("shadowDistance"), Some(192.0));
        let green = evaluate(&found.constants["colortex2ClearColor"], &found.macros).unwrap();
        assert_eq!(green.parts, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(Directives::read("/* DRAWBUFFERS:1 */\n/* RENDERTARGETS: 0, 11 */").targets, [0, 11]);
        assert_eq!(Directives::read("layout(location = 0) out vec4 a;\nlayout(location = 1) out vec4 b;").targets, [0, 1]);
        assert_eq!(Directives::read("gl_FragColor = vec4(1.0);").targets, [0]);
    }
}
