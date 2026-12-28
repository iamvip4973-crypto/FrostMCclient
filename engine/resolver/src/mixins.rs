//! What a mod changes inside of Minecraft: reads the Mixins of a jar, without running anything of it.
//!
//! The names of the classes are Minecraft's own, which 26.1 and later have in every loader.

use std::io::{Read, Seek};

use serde::Serialize;
use serde_json::Value;
use zip::ZipArchive;

use crate::read::bytes;

/// A class that is larger is not read.
const CLASS_LIMIT: u64 = 4 << 20;

/// The ways of Mixin and MixinExtras to change a method.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
pub enum Kind {
    Inject,
    ModifyVariable,
    ModifyConstant,
    ModifyArg,
    /// Instead of one call inside of the method. Only one mod can have it.
    Redirect,
    /// The whole method. Only one mod can have it.
    Overwrite,
    Accessor,
    Invoker,
    /// MixinExtras: like a redirect or a constant, but several mods can share it.
    Wrap,
    /// One that this list does not know.
    Other,
}

impl Kind {
    /// The one in [`frost_core_poc::hooks`] that would do the same to a function of Frost, if there is one at that
    /// place. Changes inside of a function have none.
    pub fn as_hook(self) -> Option<&'static str> {
        match self {
            Self::Inject => Some("before or after, if it is at the head or the end"),
            Self::Overwrite => Some("replace"),
            Self::ModifyVariable => Some("before, if it is an argument"),
            Self::Wrap => Some("around, if it is the whole method"),
            Self::ModifyConstant | Self::ModifyArg | Self::Redirect | Self::Accessor | Self::Invoker | Self::Other => None,
        }
    }

    fn of(annotation: &str) -> Option<Self> {
        let name = annotation.trim_end_matches(';').rsplit(['/', '$']).next()?;
        let ours = ["Lorg/spongepowered/asm/mixin/", "Lcom/llamalad7/mixinextras/injector/"];
        if !ours.iter().any(|start| annotation.starts_with(start)) {
            return None;
        }
        Some(match name {
            "Inject" => Self::Inject,
            "ModifyVariable" => Self::ModifyVariable,
            "ModifyConstant" => Self::ModifyConstant,
            "ModifyArg" | "ModifyArgs" => Self::ModifyArg,
            "Redirect" => Self::Redirect,
            "Overwrite" => Self::Overwrite,
            "Accessor" => Self::Accessor,
            "Invoker" => Self::Invoker,
            "ModifyExpressionValue"
            | "ModifyReceiver"
            | "ModifyReturnValue"
            | "WrapOperation"
            | "WrapWithCondition"
            | "WrapMethod" => Self::Wrap,
            // These only describe something else.
            "Shadow" | "Unique" | "Final" | "Mutable" | "Implements" | "Intrinsic" | "SoftOverride" | "Debug" | "Dynamic"
            | "Pseudo" | "Group" | "Surrogate" | "Coerce" => return None,
            _ => Self::Other,
        })
    }
}

/// One change of one method.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Change {
    pub kind: Kind,
    /// With dots.
    pub class: String,
    /// As the mod writes it: a name, sometimes with its types.
    pub method: String,
    /// The call inside of the method that it is about.
    pub at: String,
}

impl Change {
    /// It changes how Minecraft draws the world, which Frost does itself.
    pub fn is_drawing(&self) -> bool {
        const DRAWING: [&str; 6] = [
            "net.minecraft.client.renderer.",
            "net.minecraft.client.model.",
            "net.minecraft.client.particle.",
            "net.minecraft.client.animation.",
            "net.minecraft.client.resources.model.",
            "com.mojang.blaze3d.",
        ];
        DRAWING.iter().any(|start| self.class.starts_with(start))
    }

    /// Two mods cannot both have this one: the later loses, or the game does not start.
    pub fn clashes(&self, other: &Self) -> bool {
        let name = |c: &Self| c.method.split('(').next().unwrap_or_default().to_owned();
        let same = |a: &str, b: &str| !(a.contains('(') && b.contains('(')) || a == b;
        self.kind == other.kind
            && matches!(self.kind, Kind::Redirect | Kind::Overwrite)
            && self.class == other.class
            && name(self) == name(other)
            && same(&self.method, &other.method)
            && self.at == other.at
    }
}

/// Every change of the Mixins in these configurations.
pub(crate) fn changes<R: Read + Seek>(zip: &mut ZipArchive<R>, configurations: &[String]) -> Vec<Change> {
    let mut found = Vec::new();
    for name in configurations {
        let Some(text) = bytes(zip, name, CLASS_LIMIT) else { continue };
        let text = String::from_utf8_lossy(&text).replace(char::is_control, " ");
        let Ok(facts) = serde_json::from_str::<Value>(&text) else { continue };
        let package = facts["package"].as_str().unwrap_or_default().replace('.', "/");
        let lists = ["mixins", "client", "server"].iter().filter_map(|key| facts[*key].as_array()).flatten();
        for class in lists.filter_map(Value::as_str) {
            let path = format!("{package}/{}.class", class.replace('.', "/"));
            if let Some(class) = bytes(zip, &path, CLASS_LIMIT) {
                read_class(&class, &mut found);
            }
        }
    }
    found
}

/// None at the end of the file, or where it makes no sense.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<usize> {
        self.take(2).map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])))
    }

    fn u32(&mut self) -> Option<usize> {
        self.take(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }
}

/// The texts of a class by their number.
type Texts<'a> = Vec<&'a str>;

/// Annotations may be inside of each other. Deeper ones than this are not from a compiler.
const DEPTH: usize = 8;

/// The texts and classes in an annotation, each with the names that lead to it.
type Inside<'a> = Vec<(String, &'a str)>;

/// Gives the class of the annotation.
fn annotation<'a>(b: &mut Bytes, texts: &Texts<'a>, way: &str, depth: usize, out: &mut Inside<'a>) -> Option<&'a str> {
    let kind = *texts.get(b.u16()?)?;
    for _ in 0..b.u16()? {
        let name = *texts.get(b.u16()?)?;
        element(b, texts, &format!("{way}/{name}"), depth, out)?;
    }
    Some(kind)
}

fn element<'a>(b: &mut Bytes, texts: &Texts<'a>, way: &str, depth: usize, out: &mut Inside<'a>) -> Option<()> {
    match b.u8()? {
        b's' | b'c' => out.push((way.to_owned(), texts.get(b.u16()?)?)),
        b'e' => {
            b.u32()?;
        }
        b'@' if depth < DEPTH => {
            annotation(b, texts, way, depth + 1, out)?;
        }
        b'[' if depth < DEPTH => {
            for _ in 0..b.u16()? {
                element(b, texts, way, depth + 1, out)?;
            }
        }
        b'@' | b'[' => return None,
        _ => {
            b.u16()?;
        }
    }
    Some(())
}

/// The annotations in the attributes that come next: their class, and what is in them.
fn annotations<'a>(b: &mut Bytes, texts: &Texts<'a>) -> Option<Vec<(&'a str, Inside<'a>)>> {
    let mut all = Vec::new();
    for _ in 0..b.u16()? {
        let name = *texts.get(b.u16()?)?;
        let length = b.u32()?;
        let mut body = Bytes(b.take(length)?);
        if matches!(name, "RuntimeVisibleAnnotations" | "RuntimeInvisibleAnnotations") {
            for _ in 0..body.u16()? {
                let mut inside = Vec::new();
                all.push((annotation(&mut body, texts, "", 0, &mut inside)?, inside));
            }
        }
    }
    Some(all)
}

/// Chapter 4 of the Java Virtual Machine Specification. A damaged class gives what was found until there.
fn read_class(class: &[u8], found: &mut Vec<Change>) -> Option<()> {
    let mut b = Bytes(class);
    b.take(8).filter(|b| b.starts_with(&[0xca, 0xfe, 0xba, 0xbe]))?;
    let count = b.u16()?;
    let mut texts = vec![""; count.max(1)];
    let mut i = 1;
    while i < count {
        match b.u8()? {
            1 => {
                let length = b.u16()?;
                texts[i] = std::str::from_utf8(b.take(length)?).unwrap_or_default();
            }
            7 | 8 | 16 | 19 | 20 => _ = b.take(2)?,
            15 => _ = b.take(3)?,
            3 | 4 | 9..=12 | 17 | 18 => _ = b.take(4)?,
            5 | 6 => {
                b.take(8)?;
                // These count twice.
                i += 1;
            }
            _ => return None,
        }
        i += 1;
    }
    // Flags, the class and what it extends.
    b.take(6)?;
    let interfaces = b.u16()?;
    b.take(interfaces * 2)?;
    for _ in 0..b.u16()? {
        b.take(6)?;
        annotations(&mut b, &texts)?;
    }
    let mut changes = Vec::new();
    for _ in 0..b.u16()? {
        b.take(2)?;
        let (name, types) = (*texts.get(b.u16()?)?, *texts.get(b.u16()?)?);
        for (annotation, inside) in annotations(&mut b, &texts)? {
            let Some(kind) = Kind::of(annotation) else { continue };
            let all = |way: &str| inside.iter().filter(|(w, _)| w == way).map(|(_, text)| *text).collect::<Vec<_>>();
            let mut methods: Vec<String> = all("/method").into_iter().map(str::to_owned).collect();
            if methods.is_empty() {
                // An overwrite has the name of its method, and so have accessors that do not say another.
                methods.push(match (kind, all("/value").first()) {
                    (Kind::Overwrite, _) => format!("{name}{types}"),
                    (_, Some(value)) => (*value).to_owned(),
                    _ => name.to_owned(),
                });
            }
            let at = [all("/at/target"), all("/at/value")].concat().first().copied().unwrap_or_default().to_owned();
            changes.extend(methods.into_iter().map(|method| (kind, method, at.clone())));
        }
    }
    let targets: Vec<String> = annotations(&mut b, &texts)?
        .into_iter()
        .filter(|(kind, _)| *kind == "Lorg/spongepowered/asm/mixin/Mixin;")
        .flat_map(|(_, inside)| inside)
        .filter(|(way, _)| way == "/value" || way == "/targets")
        .map(|(_, class)| class.trim_start_matches('L').trim_end_matches(';').replace('/', "."))
        .collect();
    for class in &targets {
        found.extend(changes.iter().map(|(kind, method, at)| Change {
            kind: *kind,
            class: class.clone(),
            method: method.clone(),
            at: at.clone(),
        }));
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A class with one method, as small as it can be.
    fn class(kind: &str, inside: &[(&str, &str)]) -> Vec<u8> {
        let mut texts = vec!["RuntimeVisibleAnnotations", "tick", "()V", kind];
        texts.extend(inside.iter().flat_map(|(name, value)| [*name, *value]));
        texts.extend(["RuntimeInvisibleAnnotations", "Lorg/spongepowered/asm/mixin/Mixin;", "value", "Lnet/minecraft/A$B;"]);
        let mixin = texts.len() as u16 - 3;
        let mut out = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 69];
        let two = |out: &mut Vec<u8>, n: u16| out.extend(n.to_be_bytes());
        two(&mut out, texts.len() as u16 + 1);
        for text in &texts {
            out.push(1);
            two(&mut out, text.len() as u16);
            out.extend(text.as_bytes());
        }
        // No interfaces, no fields, one method with one attribute.
        [0, 0, 0, 0, 0, 1, 0, 2, 3, 1, 1].iter().for_each(|n| two(&mut out, *n));
        let mut body = Vec::new();
        [1, 4, inside.len() as u16].iter().for_each(|n| two(&mut body, *n));
        for i in 0..inside.len() as u16 {
            two(&mut body, 5 + 2 * i);
            body.push(b's');
            two(&mut body, 6 + 2 * i);
        }
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        [1, mixin, 0, 14, 1, mixin + 1, 1, mixin + 2].iter().for_each(|n| two(&mut out, *n));
        out.extend([b'[', 0, 1, b'c']);
        two(&mut out, mixin + 3);
        out
    }

    fn read(class: &[u8]) -> Vec<Change> {
        let mut found = Vec::new();
        read_class(class, &mut found);
        found
    }

    #[test]
    fn reads_what_a_mixin_changes() {
        let redirect = read(&class("Lorg/spongepowered/asm/mixin/injection/Redirect;", &[("method", "tick"), ("other", "x")]));
        let wanted = |kind, method: &str| Change {
            kind,
            class: "net.minecraft.A$B".to_owned(),
            method: method.to_owned(),
            at: String::new(),
        };
        assert_eq!(redirect, [wanted(Kind::Redirect, "tick")]);
        assert_eq!(read(&class("Lorg/spongepowered/asm/mixin/Overwrite;", &[])), [wanted(Kind::Overwrite, "tick()V")]);
        assert_eq!(read(&class("Lorg/spongepowered/asm/mixin/Shadow;", &[])), []);
        assert_eq!(read(&class("Lorg/spongepowered/asm/mixin/gen/Accessor;", &[("value", "age")]))[0].method, "age");
        let long = wanted(Kind::Redirect, "tick()V");
        assert!(redirect[0].clashes(&long) && !long.clashes(&wanted(Kind::Redirect, "tick(I)V")));
        assert!(!wanted(Kind::Inject, "tick").clashes(&wanted(Kind::Inject, "tick")));
    }

    #[test]
    fn damaged_classes_do_no_harm() {
        let whole = class("Lorg/spongepowered/asm/mixin/Overwrite;", &[]);
        for end in 0..whole.len() {
            assert!(read(&whole[..end]).is_empty(), "{end}");
        }
        for at in 0..whole.len() {
            let mut bad = whole.clone();
            bad[at] = 0xff;
            read(&bad);
        }
    }
}
