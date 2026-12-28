//! What is said about an item below the mouse.

use frost_net::{Item, Nbt};
use serde_json::Value;

use crate::facts::local;
use crate::game::Game;
use crate::screen::name;
use crate::text::{Span, Style, colored, plain, split};
use crate::ui::Ui;

/// What the mods say about the item. Pages ask here, the shell brings the answers.
#[derive(Default)]
pub struct Hints {
    pub item: Option<Item>,
    pub number: i32,
    /// Of each loader that has answered.
    pub lines: Vec<Vec<Nbt>>,
}

impl Hints {
    fn of(&mut self, item: &Item) -> &[Vec<Nbt>] {
        if self.item.as_ref() != Some(item) {
            *self = Self { item: Some(item.clone()), number: self.number.wrapping_add(1), lines: Vec::new() };
        }
        &self.lines
    }
}

fn letters(line: &[Span]) -> String {
    line.iter().map(|s| s.text.as_str()).collect()
}

/// Everything there is to say about an item, by Minecraft and the mods if they run, else by Frost.
pub fn describe(ui: &Ui, item: &Item, game: &Game) -> Vec<Vec<Span>> {
    let mut hints = game.hints.borrow_mut();
    let mut lines: Vec<Vec<Span>> = Vec::new();
    for theirs in hints.of(item) {
        // The mods of every loader add their own lines to the same ones of Minecraft.
        let known: Vec<_> = lines.iter().map(|l| letters(l)).collect();
        lines.extend(theirs.iter().map(|line| ui.words.spans(line)).filter(|line| !known.contains(&letters(line))));
    }
    // Pictures that mods draw there have empty lines as their places. Frost has only the texts.
    while lines.last().is_some_and(|l| letters(l).is_empty()) {
        lines.pop();
    }
    if lines.is_empty() { describe_alone(ui, item, game) } else { lines }
}

const WHITE: [u8; 3] = split(0xffffff);
const GRAY: [u8; 3] = split(0xaaaaaa);
const BLUE: [u8; 3] = split(0x5555ff);
const RED: [u8; 3] = split(0xff5555);
/// Patterns of tropical fish by their numbers: the shape, and 256 times the pattern.
const FISH: [(i64, &str); 12] = [
    (0, "kob"),
    (256, "sunstreak"),
    (512, "snooper"),
    (768, "dasher"),
    (1024, "brinely"),
    (1280, "spotty"),
    (1, "flopper"),
    (257, "stripey"),
    (513, "glitter"),
    (769, "blockfish"),
    (1025, "betty"),
    (1281, "clayfish"),
];
/// How many of the things within an item are named.
const NAMED: usize = 5;

fn slanted(text: String, color: [u8; 3]) -> Vec<Span> {
    let mut line = colored(text, color);
    line.iter_mut().for_each(|s| s.style.italic = true);
    line
}

/// At most two digits after the point.
fn round(v: f64) -> String {
    format!("{}", (v * 100.0).round() / 100.0)
}

fn time(ticks: i64) -> String {
    let seconds = ticks / 20;
    let [hours, minutes, seconds] = [seconds / 3600, seconds / 60 % 60, seconds % 60];
    if hours > 0 { format!("{hours:02}:{minutes:02}:{seconds:02}") } else { format!("{minutes:02}:{seconds:02}") }
}

struct Lines<'a, 'b> {
    ui: &'a Ui<'b>,
    lines: Vec<Vec<Span>>,
}

impl Lines<'_, '_> {
    fn say(&mut self, key: &str, values: &[&str], color: [u8; 3]) {
        self.lines.push(colored(self.ui.words.fit(key, values), color));
    }

    /// How something changes an attribute, in the words of Minecraft.
    fn change(&mut self, attribute: &str, operation: i64, amount: f64) {
        let kind = self.ui.words.say(&format!("attribute.name.{}", local(attribute)));
        let scale = if operation != 0 {
            100.0
        } else if local(attribute) == "knockback_resistance" {
            10.0
        } else {
            1.0
        };
        let (sign, color) = if amount > 0.0 { ("plus", BLUE) } else { ("take", RED) };
        self.say(&format!("attribute.modifier.{sign}.{operation}"), &[&round(amount.abs() * scale), &kind], color);
    }

    /// Kind, strength and ticks of each. `scale` makes them shorter.
    fn effects(&mut self, effects: &[[i64; 3]], scale: f64) {
        let ui = self.ui;
        if effects.is_empty() {
            return self.say("effect.none", &[], GRAY);
        }
        let mut changes = Vec::new();
        for &[kind, strength, ticks] in effects {
            let name = ui.facts.name("mob_effect", kind);
            let about = &ui.facts.effects["effects"][name];
            let mut text = ui.words.say(&format!("effect.minecraft.{name}"));
            if strength > 0 {
                let strong = ui.words.say(&format!("potion.potency.{strength}"));
                text = ui.words.fit("potion.withAmplifier", &[&text, &strong]);
            }
            let ticks = if ticks < 0 { ticks } else { (ticks as f64 * scale) as i64 };
            if !(0..=20).contains(&ticks) {
                let time = if ticks < 0 { ui.words.say("effect.duration.infinite") } else { time(ticks) };
                text = ui.words.fit("potion.withDuration", &[&text, &time]);
            }
            self.lines.push(colored(text, if about["bad"] == true { RED } else { BLUE }));
            for change in about["changes"].as_array().into_iter().flatten() {
                if let (Some(attribute), Some(operation), Some(amount)) =
                    (change[0].as_str(), change[1].as_i64(), change[2].as_f64())
                {
                    changes.push((attribute, operation, amount * (strength + 1) as f64));
                }
            }
        }
        if !changes.is_empty() {
            self.lines.push(Vec::new());
            self.say("potion.whenDrank", &[], split(0xaa00aa));
            changes.into_iter().for_each(|(attribute, operation, amount)| self.change(attribute, operation, amount));
        }
    }

    /// Shape, colours, colours at the end, trail and twinkling.
    fn explosion(&mut self, parts: &[Nbt], indent: &str) {
        let words = self.ui.words;
        let star = |key: &str| words.say(&format!("item.minecraft.firework_star.{key}"));
        let [shape, colors, fades, trail, twinkle] = std::array::from_fn(|i| parts.get(i).unwrap_or(&Nbt::End));
        let shape = ["small_ball", "large_ball", "star", "creeper", "burst"].get(shape.int().unwrap_or(0) as usize);
        self.lines.push(colored(star(&format!("shape.{}", shape.unwrap_or(&"small_ball"))), GRAY));
        let named = self.ui.facts.effects["fireworks"].as_object();
        let names = |list: &Nbt| {
            let name = |color: &Nbt| {
                let known = named.into_iter().flatten().find(|(_, v)| v.as_i64() == color.int());
                star(known.map_or("custom_color", |(name, _)| name))
            };
            list.list().iter().map(name).collect::<Vec<_>>().join(", ")
        };
        let mut more = Vec::new();
        if !colors.list().is_empty() {
            more.push(names(colors));
        }
        if !fades.list().is_empty() {
            more.push(format!("{} {}", star("fade_to"), names(fades)));
        }
        more.extend(
            [(trail, "trail"), (twinkle, "flicker")].iter().filter(|(v, _)| v.int() == Some(1)).map(|(_, key)| star(key)),
        );
        self.lines.extend(more.into_iter().map(|text| colored(format!("{indent}{text}"), GRAY)));
    }
}

/// Numbers in a list of Minecraft's facts.
fn three(json: &Value) -> [i64; 3] {
    std::array::from_fn(|i| json[i].as_i64().unwrap_or(0))
}

/// The places where an attribute counts, by the numbers of the protocol.
const SLOTS: [&str; 11] = ["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body", "saddle"];

fn describe_alone(ui: &Ui, item: &Item, game: &Game) -> Vec<Vec<Span>> {
    let words = ui.words;
    let hidden = item.component("tooltip_display").and_then(|d| d.list().last()).map_or(&[][..], Nbt::list);
    let part = |name: &str| {
        let id = frost_net::components().iter().position(|c| c.0 == name).map(|id| Nbt::Int(id as i64));
        item.component(name).filter(|_| !id.is_some_and(|id| hidden.contains(&id)))
    };
    let usual = |name: &str| if item.component(name).is_some() { &Value::Null } else { ui.facts.component(item, name) };
    // What a registry of the server says about it, or the thing itself.
    let entry = |registry: &str, name: &str| {
        let entries = game.registry(registry);
        match part(name) {
            Some(Nbt::Int(id)) => entries.get(usize::try_from(*id).ok()?).map(|e| e.1.clone()),
            Some(_) => None,
            None => usual(name).as_str().and_then(|n| entries.iter().find(|e| local(&e.0) == local(n))).map(|e| e.1.clone()),
        }
    };
    let described = |entry: &Nbt| {
        let mut spans = entry.get("description").map_or_else(Vec::new, |d| words.spans(d));
        spans.iter_mut().for_each(|s| s.style.color = s.style.color.or(Some(GRAY)));
        spans
    };
    let mut all = Lines { ui, lines: vec![name(words, ui.facts, item)] };
    let kind = ui.facts.item(item.id).name.as_str();
    if kind == "disc_fragment_5" {
        all.say("item.minecraft.disc_fragment_5.desc", &[], GRAY);
    }
    if kind.ends_with("_smithing_template") {
        let use_of = if kind.starts_with("netherite") { "netherite_upgrade" } else { "armor_trim" };
        all.say("item.minecraft.smithing_template", &[], GRAY);
        all.lines.push(Vec::new());
        for part in ["applies_to", "ingredients"] {
            all.say(&format!("item.minecraft.smithing_template.{part}"), &[], GRAY);
            let text = words.say(&format!("item.minecraft.smithing_template.{use_of}.{part}"));
            all.lines.push(colored(format!(" {text}"), BLUE));
        }
    }
    if matches!(kind, "spawner" | "trial_spawner") && part("block_entity_data").is_none() {
        all.lines.push(Vec::new());
        all.say("block.minecraft.spawner.desc1", &[], GRAY);
        all.lines.push(colored(format!(" {}", words.say("block.minecraft.spawner.desc2")), BLUE));
    }
    if let Some(picture) = entry("painting_variant", "painting/variant") {
        for (key, color) in [("title", split(0xffff55)), ("author", GRAY)] {
            let mut text = picture.get(key).map_or_else(Vec::new, |t| words.spans(t));
            text.iter_mut().for_each(|s| s.style.color = s.style.color.or(Some(color)));
            all.lines.push(text);
        }
        let [width, height] = ["width", "height"].map(|k| picture.get(k).and_then(Nbt::int).unwrap_or(1).to_string());
        all.say("painting.dimensions", &[&width, &height], WHITE);
    }
    all.lines.extend(entry("instrument", "instrument").map(|e| described(&e)));
    let within: Vec<Item> = part("container").map_or(&[][..], Nbt::list).iter().filter_map(Item::of).collect();
    for inner in within.iter().take(NAMED) {
        let name = letters(&name(words, ui.facts, inner));
        all.say("item.container.item_count", &[&inner.count.to_string(), &name], WHITE);
    }
    if within.len() > NAMED {
        all.lines.push(slanted(words.fit("item.container.more_items", &[&(within.len() - NAMED).to_string()]), WHITE));
    }
    for (pattern, color) in game.named.patterns(item) {
        all.say(&format!("block.minecraft.banner.{pattern}.{}", crate::art::DYES[color]), &[], GRAY);
    }
    if let Some([_, author, copy, ..]) = part("written_book_content").map(Nbt::list) {
        all.say("book.byAuthor", &[author.str().unwrap_or_default()], GRAY);
        all.say(&format!("book.generation.{}", copy.int().unwrap_or(0)), &[], GRAY);
    }
    if kind == "decorated_pot" {
        let sides = part("pot_decorations").map_or(&[][..], Nbt::list);
        all.lines.push(Vec::new());
        for side in 0..4 {
            let side = sides.get(side).and_then(Item::of).map(|i| letters(&name(words, ui.facts, &i)));
            all.lines.push(colored(side.unwrap_or_else(|| words.say("item.minecraft.brick")), GRAY));
        }
    }
    if matches!(kind, "beehive" | "bee_nest") {
        let bees = part("bees").map_or(0, |b| b.list().len());
        let state = part("block_state").map_or(&[][..], Nbt::list);
        let honey = state.iter().find(|s| s.list().first().and_then(Nbt::str) == Some("honey_level"));
        let honey = honey.and_then(|s| s.list().get(1)?.str()).unwrap_or("0");
        all.say("container.beehive.bees", &[&bees.to_string(), "3"], GRAY);
        all.say("container.beehive.honey", &[honey, "5"], GRAY);
    }
    if let Some(number) = part("map_id").and_then(Nbt::int) {
        all.say("filled_map.id", &[&number.to_string()], GRAY);
    }
    if let Some(pattern) = part("tropical_fish/pattern").and_then(Nbt::int) {
        // shortcut: the usual kinds have names of their own in Minecraft.
        let color = |name: &str| {
            let color = item.component(name).and_then(Nbt::int).and_then(|c| crate::art::DYES.get(c as usize));
            words.say(&format!("color.minecraft.{}", color.unwrap_or(&"white")))
        };
        let [base, other] = ["tropical_fish/base_color", "tropical_fish/pattern_color"].map(color);
        let kind = FISH.iter().find(|f| f.0 == pattern).map_or("kob", |f| f.1);
        let colors = if base == other { base } else { format!("{base}, {other}") };
        for text in [words.say(&format!("entity.minecraft.tropical_fish.type.{kind}")), colors] {
            all.lines.push(slanted(text, GRAY));
        }
    }
    if let Some(shot) = part("charged_projectiles").map(Nbt::list).filter(|s| !s.is_empty()) {
        let shot: Vec<Item> = shot.iter().filter_map(Item::of).collect();
        if let Some(first) = shot.first() {
            let name = format!("[{}]", letters(&name(words, ui.facts, first)));
            match shot.len() {
                1 => all.say("item.minecraft.crossbow.projectile.single", &[&name], WHITE),
                n => all.say("item.minecraft.crossbow.projectile.multiple", &[&n.to_string(), &name], WHITE),
            }
        }
    }
    if let Some(flight) = usual("fireworks")["flight_duration"].as_i64() {
        all.say("item.minecraft.firework_rocket.flight_duration", &[&flight.to_string()], GRAY);
    }
    if let Some([flight, explosions]) = part("fireworks").map(Nbt::list) {
        if let Some(flight @ 1..) = flight.int() {
            all.say("item.minecraft.firework_rocket.flight_duration", &[&flight.to_string()], GRAY);
        }
        explosions.list().iter().for_each(|e| all.explosion(e.list(), "  "));
    }
    if let Some(explosion) = part("firework_explosion") {
        all.explosion(explosion.list(), "");
    }
    if usual("potion_contents").is_object() || part("potion_contents").is_some() {
        let contents = part("potion_contents").map_or(&[][..], Nbt::list);
        let potion = contents.first().and_then(Nbt::int).map_or("", |id| ui.facts.name("potion", id));
        let known = ui.facts.effects["potions"][potion].as_array().into_iter().flatten().map(three);
        let own = contents.get(2).map_or(&[][..], Nbt::list).iter().map(|effect| {
            let [kind, how] = std::array::from_fn(|i| effect.list().get(i).unwrap_or(&Nbt::End));
            let [strength, ticks] = [0, 1].map(|i| how.list().get(i).and_then(Nbt::int).unwrap_or(0));
            [kind.int().unwrap_or(0), strength, ticks]
        });
        let scale = match item.component("potion_duration_scale") {
            Some(Nbt::Float(scale)) => *scale,
            _ => usual("potion_duration_scale").as_f64().unwrap_or(1.0),
        };
        all.effects(&known.chain(own).collect::<Vec<_>>(), scale);
    }
    all.lines.extend(entry("jukebox_song", "jukebox_playable").map(|e| described(&e)));
    if let Some([metal, pattern]) = part("trim").map(Nbt::list) {
        let said = |registry, id: &Nbt| {
            let (_, entry) = game.registry(registry).get(usize::try_from(id.int()?).ok()?)?;
            Some(words.spans(entry.get("description")?))
        };
        if let (Some(metal), Some(mut pattern)) = (said("trim_material", metal), said("trim_pattern", pattern)) {
            all.say("item.minecraft.smithing_template.upgrade", &[], GRAY);
            // The pattern has the colour of its material.
            let color = metal.first().and_then(|s| s.style.color);
            pattern.iter_mut().for_each(|s| s.style.color = color);
            all.lines.extend([pattern, metal].map(|text| [plain(" "), text].concat()));
        }
    }
    for key in ["stored_enchantments", "enchantments"] {
        for entry in part(key).map_or(&[][..], Nbt::list) {
            let [Some(id), Some(strength)] = [0, 1].map(|i| entry.list().get(i).and_then(Nbt::int)) else { continue };
            let Some((name, value)) = game.registry("enchantment").get(id as usize) else { continue };
            let mut spans = value.get("description").map_or_else(|| plain(name), |d| words.spans(d));
            let single = value.get("max_level").and_then(Nbt::int) == Some(1) && strength == 1;
            if !single {
                let level = words.translated(&format!("enchantment.level.{strength}"));
                spans.extend(plain(format!(" {}", level.map_or_else(|| strength.to_string(), str::to_owned))));
            }
            let color = if name.contains("curse") { RED } else { GRAY };
            spans.iter_mut().for_each(|s| s.style.color = Some(color));
            all.lines.push(spans);
        }
    }
    if part("dyed_color").is_some() {
        all.lines.push(slanted(words.say("item.dyed"), GRAY));
    }
    for line in part("lore").map_or(&[][..], Nbt::list) {
        let mut spans = words.spans(line);
        for span in &mut spans {
            span.style = Style { italic: true, color: span.style.color.or(Some(split(0xaa00aa))), ..span.style };
        }
        all.lines.push(spans);
    }
    let own = part("attribute_modifiers").map_or(&[][..], Nbt::list).iter().filter_map(|m| {
        let [kind, id, Nbt::Float(amount), operation, slot, shown] = m.list() else { return None };
        let slot = SLOTS.get(usize::try_from(slot.int()?).ok()?)?;
        // 1 hides it. shortcut: a text instead of it is not shown.
        (*shown != Nbt::Int(1)).then_some(())?;
        Some((ui.facts.name("attribute", kind.int()?), id.str()?, *amount, operation.int()?, *slot))
    });
    let usual_ones = usual("attribute_modifiers").as_array().into_iter().flatten().filter_map(|m| {
        (m["display"]["type"] != "hidden").then_some(())?;
        let operation =
            ["add_value", "add_multiplied_base", "add_multiplied_total"].iter().position(|o| m["operation"] == **o)?;
        Some((
            m["type"].as_str()?,
            m["id"].as_str()?,
            m["amount"].as_f64()?,
            operation as i64,
            m["slot"].as_str().unwrap_or("any"),
        ))
    });
    // Damage and speed of a weapon are shown with what every player has.
    let base = |id: &str| match local(id) {
        "base_attack_damage" => Some(1.0),
        "base_attack_speed" => Some(4.0),
        _ => None,
    };
    let mut changes: Vec<_> = own.chain(usual_ones).filter(|c| c.2 != 0.0 || base(c.1).is_some()).collect();
    changes.sort_by_key(|c| SLOTS.iter().position(|s| *s == c.4));
    let mut slot = "";
    for (kind, id, amount, operation, place) in changes {
        if slot != place {
            slot = place;
            all.lines.push(Vec::new());
            all.say(&format!("item.modifiers.{place}"), &[], GRAY);
        }
        if let Some(base) = base(id) {
            let kind = words.say(&format!("attribute.name.{}", local(kind)));
            let text = words.fit("attribute.modifier.equals.0", &[&round(base + amount), &kind]);
            all.lines.push(colored(format!(" {text}"), split(0x00aa00)));
        } else {
            all.change(kind, operation, amount);
        }
    }
    if part("unbreakable").is_some() {
        all.say("item.unbreakable", &[], BLUE);
    }
    if let Some(strength) = part("ominous_bottle_amplifier").and_then(Nbt::int).or(usual("ominous_bottle_amplifier").as_i64())
        && let Some(kind) = ui.facts.id("mob_effect", "bad_omen")
    {
        all.effects(&[[kind as i64, strength, 120_000]], 1.0);
    }
    all.lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_as_in_minecraft() {
        assert_eq!([time(9600), time(120_000), time(30)], ["08:00", "01:40:00", "00:01"]);
        assert_eq!([round(1.6), round(7.0), round(0.249)], ["1.6", "7", "0.25"]);
    }
}
