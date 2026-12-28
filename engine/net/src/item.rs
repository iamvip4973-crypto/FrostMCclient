//! Items, their components and other values whose form depends on their kind.
//!
//! The protocol gives no lengths, so skipping a value takes knowing its form. The forms are written down here as short
//! texts and read by one small interpreter.

use std::sync::LazyLock;

use crate::buf::{Bad, Reader, Result, Writer};
use crate::nbt::Nbt;
use crate::version::{self, V26_2, V26_3, V26_4, before};

/// Name and form of every item component, by id.
///
/// `v` a packed whole number, `b` a byte or flag, `i` 4 bytes, `f` and `d` fractions, `S` text, `n` NBT, `p` a block,
/// `u` 16 bytes, `B` a length and as many bytes, `[x]` a list, `?x` maybe, `{..}` a group, `<x|y>` a choice, `H<x>` an id or the thing itself, `h` a tag
/// or ids. Shared ones: `s` sound, `m` potion effect, `I` item, `e` what eating does, `P` particle, `R` profile, `C` component.
const COMPONENTS: &[(&str, &str)] = &[
    ("custom_data", "n"),
    ("max_stack_size", "v"),
    ("max_damage", "v"),
    ("damage", "v"),
    ("unbreakable", "{}"),
    ("use_effects", "{bbf}"),
    ("custom_name", "n"),
    ("minimum_attack_charge", "f"),
    ("damage_type", "v"),
    ("item_name", "n"),
    ("item_model", "S"),
    ("lore", "[n]"),
    ("rarity", "v"),
    ("enchantments", "[{vv}]"),
    ("can_place_on", "[{?h?[{S<{?S?S}|S>}]?n[C][<{vn}|{vn}>]}]"),
    ("can_break", "[{?h?[{S<{?S?S}|S>}]?n[C][<{vn}|{vn}>]}]"),
    ("attribute_modifiers", "[{vSdvv<{}|{}|n>}]"),
    ("custom_model_data", "{[f][b][S][i]}"),
    ("tooltip_display", "{bb[v]}"),
    ("repair_cost", "v"),
    ("creative_slot_lock", "{}"),
    ("enchantment_glint_override", "b"),
    ("intangible_projectile", "n"),
    ("food", "{vfb}"),
    ("consumable", "{fv?sb[e]}"),
    ("use_remainder", "I"),
    ("use_cooldown", "{f?S}"),
    ("damage_resistant", "h"),
    ("tool", "{[{h?f?b}]fvb}"),
    ("weapon", "{vf}"),
    ("attack_range", "{ffffff}"),
    ("enchantable", "v"),
    ("equippable", "{v?s?S?S?hbbbbb?s}"),
    ("repairable", "h"),
    ("glider", "{}"),
    ("tooltip_style", "S"),
    ("death_protection", "[e]"),
    ("blocks_attacks", "{ff[{f?hff}]fff?h?s?s}"),
    ("piercing_weapon", "{bb?s?s}"),
    ("kinetic_weapon", "{vv?{vff}?{vff}?{vff}ff?s?s}"),
    ("attack_animation", "{vv}"),
    ("interact_animation", "{vv}"),
    ("additional_trade_cost", "v"),
    ("block_transformer", "v"),
    ("villager_food", "v"),
    ("dispense_behavior", "n"),
    ("stored_enchantments", "[{vv}]"),
    ("dye", "v"),
    ("dyed_color", "i"),
    ("map_id", "v"),
    ("map_decorations", "n"),
    ("map_post_processing", "v"),
    ("charged_projectiles", "[I]"),
    ("bundle_contents", "[I]"),
    ("potion_contents", "{?v?i[m]?S}"),
    ("potion_duration_scale", "f"),
    ("suspicious_stew_effects", "[{vv}]"),
    ("writable_book_content", "[{S?S}]"),
    ("written_book_content", "{{S?S}Sv[{n?n}]b}"),
    ("trim", "{H{Sn}H{Snb}}"),
    ("debug_stick_state", "n"),
    ("entity_data", "{vn}"),
    ("bucket_entity_data", "n"),
    ("block_entity_data", "{vn}"),
    ("instrument", "H{sffvn}"),
    ("provides_trim_material", "H{Sn}"),
    ("ominous_bottle_amplifier", "v"),
    ("jukebox_playable", "H{snfv}"),
    ("provides_banner_patterns", "h"),
    ("recipes", "n"),
    ("lodestone_tracker", "{?{Sp}b}"),
    ("firework_explosion", "{v[i][i]bb}"),
    ("fireworks", "{v[{v[i][i]bb}]}"),
    ("profile", "R"),
    ("note_block_sound", "S"),
    ("banner_patterns", "[{H{SS}v}]"),
    ("base_color", "v"),
    ("pot_decorations", "{?I?I?I?I}"),
    ("container", "[?I]"),
    ("block_state", "[{SS}]"),
    ("bees", "[{{vn}vv}]"),
    ("sulfur_cube_content", "I"),
    ("lock", "n"),
    ("container_loot", "n"),
    ("break_sound", "s"),
    ("compostable", "<S|i>"),
    ("cooking_fuel", "{<S|i><S|f>}"),
    ("brewing_fuel", "{<S|i><S|f>}"),
    ("mob_visibility", "{hf}"),
    ("villager/variant", "v"),
    ("wolf/variant", "v"),
    ("wolf/sound_variant", "v"),
    ("wolf/collar", "v"),
    ("fox/variant", "v"),
    ("salmon/size", "v"),
    ("parrot/variant", "v"),
    ("tropical_fish/pattern", "v"),
    ("tropical_fish/base_color", "v"),
    ("tropical_fish/pattern_color", "v"),
    ("mooshroom/variant", "v"),
    ("rabbit/variant", "v"),
    ("pig/variant", "v"),
    ("pig/sound_variant", "v"),
    ("cow/variant", "v"),
    ("cow/sound_variant", "v"),
    ("chicken/variant", "v"),
    ("chicken/sound_variant", "v"),
    ("zombie_nautilus/variant", "v"),
    ("frog/variant", "v"),
    ("horse/variant", "v"),
    ("painting/variant", "H{vvS?n?n}"),
    ("llama/variant", "v"),
    ("axolotl/variant", "v"),
    ("cat/variant", "v"),
    ("cat/sound_variant", "v"),
    ("cat/collar", "v"),
    ("sheep/color", "v"),
    ("shulker/color", "v"),
    ("provides_pottery_pattern", "v"),
    ("sign_text_front", "{nnnn?{nnnn}vb}"),
    ("sign_text_back", "{nnnn?{nnnn}vb}"),
    ("waxed", "{}"),
    ("cushion/color", "v"),
];

/// Those of an older version, as a difference to the newest.
static OLDER_COMPONENTS: LazyLock<Vec<(&str, &str)>> = LazyLock::new(|| older_components(version::version().protocol));

fn older_components(protocol: i32) -> Vec<(&'static str, &'static str)> {
    const SINCE_26_3: &[&str] = &[
        "interact_animation",
        "block_transformer",
        "villager_food",
        "compostable",
        "cooking_fuel",
        "brewing_fuel",
        "mob_visibility",
        "provides_pottery_pattern",
        "sign_text_front",
        "sign_text_back",
        "waxed",
        "cushion/color",
    ];
    let older = protocol < V26_3;
    let lacks = |name: &str| match name {
        "dispense_behavior" => true,
        "sulfur_cube_content" => protocol < V26_2,
        name => older && SINCE_26_3.contains(&name),
    };
    let mut all = Vec::new();
    for &(name, form) in COMPONENTS.iter().filter(|c| !lacks(c.0)) {
        all.push(match name {
            "tooltip_display" => (name, "{b[v]}"),
            "consumable" => (name, "{fvsb[e]}"),
            "equippable" => (name, "{vs?S?S?hbbbbbs}"),
            "attack_animation" if older => ("swing_animation", form),
            "trim" if older => (name, "{H{S[{SS}]n}H{Snb}}"),
            "instrument" if older => (name, "H{sffn}"),
            "provides_trim_material" if older => (name, "H{S[{SS}]n}"),
            "pot_decorations" if older => (name, "[v]"),
            _ => (name, form),
        });
        if older && name == "dyed_color" {
            all.push(("map_color", "i"));
        }
    }
    all
}

/// Name and form of every item component of this version, by id.
pub fn components() -> &'static [(&'static str, &'static str)] {
    if before(V26_4) { &OLDER_COMPONENTS } else { COMPONENTS }
}

/// Those of mods come after Minecraft's own. Frost makes the server of its worlds put their length in front of them.
fn form(kind: u16) -> &'static str {
    components().get(usize::from(kind)).map_or("B", |c| c.1)
}

fn name(kind: u16) -> Option<&'static str> {
    components().get(usize::from(kind)).map(|c| c.0)
}

/// Forms of the kinds of entity data, by id.
const ENTITY_DATA: &[&str] = &[
    "b", "v", "V", "f", "S", "n", "?n", "O", "b", "{fff}", "p", "?p", "v", "?u", "v", "v", "P", "[P]", "{vvv}", "v", "v", "v",
    "v", "v", "v", "v", "v", "v", "v", "v", "v", "v", "v", "?{Sp}", "v", "v", "v", "v", "v", "{fff}", "{ffff}", "R", "v", "v",
];

/// The particles that carry more than their kind.
const PARTICLES: &[(&[i32], &str)] = &[
    (&[1, 2, 37, 121, 125], "v"),
    (&[7, 10], "i"),
    (&[8, 9, 21, 23, 57], "{if}"),
    (&[15, 49, 83, 84], "f"),
    (&[22], "{iif}"),
    (&[28, 47, 53], "i"),
    (&[58], "I"),
    (&[59], "{<p|{vf}>v}"),
    (&[60], "{dddiv}"),
    (&[115], "v"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: u16,
    pub count: i32,
    /// What differs from the usual item of this kind: the component's id, its value and its bytes.
    pub components: Vec<(u16, Nbt, Box<[u8]>)>,
    pub removed: Vec<u16>,
}

impl Item {
    /// An empty slot is `None`.
    pub fn read(r: &mut Reader) -> Result<Option<Self>> {
        let count = r.var()?;
        if count <= 0 {
            return Ok(None);
        }
        let id = id16(r)?;
        Self::patch(r, id, count).map(Some)
    }

    /// An item that is never empty, as recipes have it.
    pub(crate) fn template(r: &mut Reader) -> Result<Self> {
        let (id, count) = (id16(r)?, r.var()?);
        Self::patch(r, id, count)
    }

    fn patch(r: &mut Reader, id: u16, count: i32) -> Result<Self> {
        let (added, removed) = (r.count()?, r.count()?);
        let mut components = Vec::with_capacity(added);
        for _ in 0..added {
            let kind = id16(r)?;
            let start = r.data;
            let value = component(r, kind)?;
            components.push((kind, value, start[..start.len() - r.data.len()].into()));
        }
        let removed = (0..removed).map(|_| id16(r)).collect::<Result<_>>()?;
        Ok(Self { id, count, components, removed })
    }

    /// An item within the data of another. For showing it, because its bytes are not kept.
    pub fn of(data: &Nbt) -> Option<Self> {
        let [id, count, components] = data.list() else { return None };
        let component = |c: &Nbt| match c.list() {
            [kind, value] => Some((u16::try_from(kind.int()?).ok()?, value.clone(), Box::default())),
            _ => None,
        };
        Some(Self {
            id: u16::try_from(id.int()?).ok()?,
            count: count.int()? as i32,
            components: components.list().iter().filter_map(component).collect(),
            removed: Vec::new(),
        })
    }

    pub fn component(&self, name: &str) -> Option<&Nbt> {
        self.components.iter().find(|c| self::name(c.0) == Some(name)).map(|c| &c.1)
    }

    /// Names and bytes of the components, without those of mods.
    pub fn parts(&self) -> impl Iterator<Item = (&'static str, &[u8])> {
        self.components.iter().filter_map(|(kind, _, bytes)| Some((name(*kind)?, &**bytes)))
    }

    /// Names of the usual components that it does not have.
    pub fn lacks(&self) -> impl Iterator<Item = &'static str> {
        self.removed.iter().filter_map(|kind| name(*kind))
    }

    /// The opposite of [`Self::parts`] and [`Self::lacks`]. `None` if something in it cannot be read.
    pub fn from_parts(id: u16, count: i32, parts: &[(&str, Vec<u8>)], lacks: &[String]) -> Option<Self> {
        let kind = |name: &str| components().iter().position(|c| c.0 == name).and_then(|i| u16::try_from(i).ok());
        let part = |(name, bytes): &(&str, Vec<u8>)| {
            let (kind, mut r) = (kind(name)?, Reader { data: bytes });
            let value = component(&mut r, kind).ok().filter(|_| r.data.is_empty())?;
            Some((kind, value, bytes.as_slice().into()))
        };
        let components = parts.iter().map(part).collect::<Option<_>>()?;
        Some(Self { id, count, components, removed: lacks.iter().map(|l| kind(l)).collect::<Option<_>>()? })
    }

    pub fn damage(&self) -> i32 {
        self.component("damage").and_then(Nbt::int).unwrap_or(0) as i32
    }

    pub fn set_damage(&mut self, damage: i32) {
        self.set("damage", if damage > 0 { Writer(Vec::new()).var(damage).0 } else { Vec::new() });
    }

    /// Changes a component to what these bytes mean, or takes it away if they mean nothing.
    pub fn set(&mut self, component: &str, bytes: Vec<u8>) {
        self.components.retain(|c| name(c.0) != Some(component));
        let new = Self::from_parts(self.id, 1, &[(component, bytes)], &[]);
        self.components.extend(new.into_iter().flat_map(|n| n.components));
    }

    /// Same kind with the same components, so they fit on one stack.
    pub fn stacks_with(&self, other: &Self) -> bool {
        self.id == other.id && self.components == other.components && self.removed == other.removed
    }

    /// What [`Self::write`] writes, from a player who is not trusted.
    pub fn read_sized(r: &mut Reader) -> Result<Option<Self>> {
        let count = r.var()?;
        if count <= 0 {
            return Ok(None);
        }
        let id = id16(r)?;
        let (added, removed) = (r.count()?, r.count()?);
        let mut components = Vec::with_capacity(added);
        for _ in 0..added {
            let kind = id16(r)?;
            let bytes = r.bytes()?;
            let value = component(&mut Reader::new(bytes), kind)?;
            components.push((kind, value, bytes.into()));
        }
        let removed = (0..removed).map(|_| id16(r)).collect::<Result<_>>()?;
        Ok(Some(Self { id, count, components, removed }))
    }

    /// What [`Self::read`] reads.
    pub fn show(item: Option<&Self>, packet: Writer) -> Writer {
        let Some(item) = item else { return packet.var(0) };
        let packet = packet.var(item.count).var(item.id.into());
        let packet = packet.var(item.components.len() as i32).var(item.removed.len() as i32);
        let packet = item.components.iter().fold(packet, |p, (kind, _, bytes)| p.var((*kind).into()).raw(bytes));
        item.removed.iter().fold(packet, |p, &kind| p.var(kind.into()))
    }

    /// The form in which components come with their lengths.
    pub fn write(&self, packet: Writer) -> Writer {
        let packet = packet.var(self.count).var(self.id.into());
        let packet = packet.var(self.components.len() as i32).var(self.removed.len() as i32);
        let packet =
            self.components.iter().fold(packet, |p, (kind, _, bytes)| p.var((*kind).into()).var(bytes.len() as i32).raw(bytes));
        self.removed.iter().fold(packet, |p, &kind| p.var(kind.into()))
    }
}

pub(crate) fn id16(r: &mut Reader) -> Result<u16> {
    Ok(u16::try_from(r.var()?).map_err(|_| "id out of range")?)
}

pub(crate) fn component(r: &mut Reader, kind: u16) -> Result<Nbt> {
    value(r, form(kind))
}

/// Pairs of index and value until 255.
pub(crate) fn entity_data(r: &mut Reader) -> Result<Vec<(u8, Data)>> {
    let mut found = Vec::new();
    loop {
        let index = r.u8()?;
        if index == 255 {
            return Ok(found);
        }
        let kind = usize::try_from(r.var()?).map_err(|_| "id out of range")?;
        let form = ENTITY_DATA.get(kind).ok_or("unknown entity data")?;
        found.push((index, if *form == "O" { Data::Item(Item::read(r)?) } else { Data::Value(value(r, form)?) }));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Value(Nbt),
    Item(Option<Item>),
}

/// A particle as a list of its kind and details.
pub(crate) fn particle(r: &mut Reader) -> Result<(u16, Nbt)> {
    let kind = id16(r)?;
    let newest = version::particle(kind.into());
    // Bubbles in columns say nothing more before 26.4.
    let newest = newest.filter(|n| !(before(V26_4) && matches!(n, 83 | 84)));
    let form = PARTICLES.iter().find(|(kinds, _)| newest.is_some_and(|n| kinds.contains(&n))).map_or("{}", |p| p.1);
    Ok((kind, value(r, form)?))
}

/// The name of a sound that comes with it, or its id.
pub(crate) fn sound(r: &mut Reader) -> Result<(Option<u16>, Option<String>)> {
    let id = r.var()?;
    if id > 0 {
        return Ok((Some(u16::try_from(id - 1).map_err(|_| "id out of range")?), None));
    }
    let name = r.string()?;
    r.option(Reader::f32)?;
    Ok((None, Some(name)))
}

fn value(r: &mut Reader, form: &str) -> Result<Nbt> {
    Form { rest: form.as_bytes(), depth: 0 }.read(r)
}

/// Longest nesting: items within items within items.
const MAX_DEPTH: u32 = 24;

struct Form<'a> {
    rest: &'a [u8],
    depth: u32,
}

impl Form<'_> {
    fn take(&mut self) -> u8 {
        let (first, rest) = self.rest.split_first().unwrap_or((&b'}', &[]));
        self.rest = rest;
        *first
    }

    fn peek(&self) -> u8 {
        self.rest.first().copied().unwrap_or(b'}')
    }

    /// Moves past one form without reading.
    fn skip(&mut self) {
        match self.take() {
            b'?' | b'H' => self.skip(),
            open @ (b'[' | b'{' | b'<') => {
                let close = open + 2; // As ASCII has them.
                while self.peek() != close {
                    if self.peek() == b'|' {
                        self.take();
                    } else {
                        self.skip();
                    }
                }
                self.take();
            }
            _ => {}
        }
    }

    fn within(&self, r: &mut Reader, form: &str) -> Result<Nbt> {
        if self.depth > MAX_DEPTH {
            return Err("nested too deeply".into());
        }
        Form { rest: form.as_bytes(), depth: self.depth + 1 }.read(r)
    }

    fn read(&mut self, r: &mut Reader) -> Result<Nbt> {
        Ok(match self.take() {
            b'v' => Nbt::Int(r.var()?.into()),
            b'V' => Nbt::Int(r.var_long()?),
            b'b' => Nbt::Int((r.u8()? as i8).into()),
            b'i' => Nbt::Int(r.i32()?.into()),
            b'f' => Nbt::Float(r.f32()?.into()),
            b'd' => Nbt::Float(r.f64()?),
            b'S' => Nbt::String(r.string()?),
            b'n' => r.nbt()?,
            b'p' => Nbt::List(r.block_pos()?.map(|v| Nbt::Int(v.into())).to_vec()),
            b'u' => Nbt::List(r.take(16)?.iter().map(|&b| Nbt::Int(b.into())).collect()),
            b'?' => {
                if r.bool()? {
                    self.read(r)?
                } else {
                    self.skip();
                    Nbt::End
                }
            }
            b'[' => {
                let start = self.rest;
                let mut values = Vec::new();
                for _ in 0..r.count()? {
                    self.rest = start;
                    values.push(self.read(r)?);
                }
                self.rest = start;
                while self.peek() != b']' {
                    self.skip();
                }
                self.take();
                Nbt::List(values)
            }
            b'{' => {
                let mut values = Vec::new();
                while self.peek() != b'}' {
                    values.push(self.read(r)?);
                }
                self.take();
                Nbt::List(values)
            }
            b'<' => {
                let choice = r.var()?;
                let mut found = None;
                for i in 0.. {
                    if i == choice {
                        found = Some(self.read(r)?);
                    } else {
                        self.skip();
                    }
                    if self.take() != b'|' {
                        break;
                    }
                }
                found.ok_or("unknown choice")?
            }
            b'H' => match r.var()? {
                0 => self.read(r)?,
                id => {
                    self.skip();
                    Nbt::Int((id - 1).into())
                }
            },
            b'h' => match r.var()? {
                0 => Nbt::String(r.string()?),
                more => Nbt::List((1..more).map(|_| Ok(Nbt::Int(r.var()?.into()))).collect::<Result<_>>()?),
            },
            b'B' => {
                r.bytes()?;
                Nbt::Int(0)
            }
            b's' => self.within(r, "H{S?f}")?,
            b'm' => self.within(r, "{vE}")?,
            b'E' => self.within(r, "{vvbbb?E}")?,
            b'e' => self.within(r, "<{[m]f}|h|{}|{fb}|s>")?,
            b'R' => self.within(r, "{<{?S?u[{SS?S}]}|{uS[{SS?S}]}>?S?S?S?b}")?,
            b'P' => {
                let (kind, details) = particle(r)?;
                Nbt::List(vec![Nbt::Int(kind.into()), details])
            }
            b'C' => {
                let kind = id16(r)?;
                Nbt::List(vec![Nbt::Int(kind.into()), self.within(r, form(kind))?])
            }
            b'I' => {
                if self.depth > MAX_DEPTH {
                    return Err("nested too deeply".into());
                }
                let (id, count) = (id16(r)?, r.var()?);
                let (added, removed) = (r.count()?, r.count()?);
                let mut components = Vec::new();
                for _ in 0..added {
                    components.push(self.within(r, "C")?);
                }
                for _ in 0..removed {
                    r.var()?;
                }
                Nbt::List(vec![Nbt::Int(id.into()), Nbt::Int(count.into()), Nbt::List(components)])
            }
            other => return Err(Bad(format!("bad form {}", char::from(other)))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_can_be_kept_by_name() {
        let kept = |parts: &[(&str, Vec<u8>)], lacks: &[&str]| {
            Item::from_parts(7, 3, parts, &lacks.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>())
        };
        let item = kept(&[("damage", vec![5])], &["lore"]).unwrap();
        assert_eq!((item.id, item.count, item.component("damage").and_then(Nbt::int)), (7, 3, Some(5)));
        let parts: Vec<_> = item.parts().map(|(name, bytes)| (name, bytes.to_vec())).collect();
        assert_eq!(kept(&parts, &item.lacks().collect::<Vec<_>>()), Some(item));
        assert_eq!(kept(&[("damage", vec![5, 1])], &[]), None, "too long");
        assert_eq!(kept(&[("damage", vec![])], &[]), None, "too short");
        assert_eq!(kept(&[("nonsense", vec![5])], &[]), None);
    }

    #[test]
    fn every_form_is_complete() {
        let forms = COMPONENTS
            .iter()
            .copied()
            .chain([crate::V26_1, V26_2, V26_3].into_iter().flat_map(older_components))
            .map(|c| c.1)
            .chain(ENTITY_DATA.iter().copied())
            .chain(PARTICLES.iter().map(|p| p.1));
        for form in forms {
            let mut walk = Form { rest: form.as_bytes(), depth: 0 };
            walk.skip();
            assert!(walk.rest.is_empty(), "{form}");
            assert!(form.bytes().all(|b| b"vVbBifdSnpuhHsmEeRPCIO?[]{}<|>".contains(&b)), "{form}");
        }
    }

    #[test]
    fn items_keep_their_components() {
        // Three of item 5: damage 7, one enchantment (2, level 4), a name; without lore.
        let bytes = [3, 5, 3, 1, 3, 7, 13, 1, 2, 4, 6, 8, 0, 2, b'h', b'i', 11, 99];
        let mut r = Reader::new(&bytes);
        let item = Item::read(&mut r).unwrap().unwrap();
        assert_eq!(r.data, [99]);
        assert_eq!((item.id, item.count, &item.removed[..]), (5, 3, &[11][..]));
        assert_eq!(item.component("damage"), Some(&Nbt::Int(7)));
        assert_eq!(item.component("custom_name").and_then(Nbt::str), Some("hi"));
        let level = Nbt::List(vec![Nbt::List(vec![Nbt::Int(2), Nbt::Int(4)])]);
        assert_eq!(item.component("enchantments"), Some(&level));
        let sent = item.write(Writer(Vec::new())).0;
        assert_eq!(sent, [3, 5, 3, 1, 3, 1, 7, 13, 3, 1, 2, 4, 6, 5, 8, 0, 2, b'h', b'i', 11]);
        assert_eq!(Item::read(&mut Reader::new(&[0])).unwrap(), None);
    }

    #[test]
    fn data_of_mods_is_kept_and_sent_back() {
        let kind = COMPONENTS.len() as i32 + 2;
        let packet = |start: &[u8], end: &[u8]| Writer(start.to_vec()).var(kind).raw(end).0;
        // Two bytes that mean nothing to Frost, then damage 7.
        let bytes = packet(&[1, 5, 2, 0], &[2, 88, 89, 3, 7, 99]);
        let mut r = Reader::new(&bytes);
        let item = Item::read(&mut r).unwrap().unwrap();
        assert_eq!((r.data, item.component("damage")), (&[99][..], Some(&Nbt::Int(7))));
        assert_eq!(item.parts().map(|p| p.0).collect::<Vec<_>>(), ["damage"]);
        assert_eq!(item.write(Writer(Vec::new())).0, packet(&[1, 5, 2, 0], &[3, 2, 88, 89, 3, 1, 7]));
        assert!(Item::read(&mut Reader::new(&packet(&[1, 5, 1, 0], &[200, 1, 0]))).is_err());
    }

    #[test]
    fn a_bundle_tells_what_is_in_it() {
        // One of item 9 with two of item 5 that have damage 7.
        let bundle = COMPONENTS.iter().position(|c| c.0 == "bundle_contents").unwrap() as u8;
        let bytes = [1, 9, 1, 0, bundle, 1, 5, 2, 1, 0, 3, 7];
        let item = Item::read(&mut Reader::new(&bytes)).unwrap().unwrap();
        let within = Item::of(&item.component("bundle_contents").unwrap().list()[0]).unwrap();
        assert_eq!((within.id, within.count, within.component("damage")), (5, 2, Some(&Nbt::Int(7))));
    }

    #[test]
    fn hostile_items_end_with_an_error() {
        // A bundle in a bundle in a bundle, and so on.
        let bytes: Vec<u8> = [1, 1, 1, 0, 53].into_iter().chain([1, 1, 1, 1, 0, 53].into_iter().cycle().take(60_000)).collect();
        assert!(Item::read(&mut Reader::new(&bytes)).is_err());
        assert!(Item::read(&mut Reader::new(&[1, 1, 0xFF, 0xFF, 0xFF, 0xFF, 7, 0])).is_err());
    }
}
