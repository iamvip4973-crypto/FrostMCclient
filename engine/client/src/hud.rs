//! What lies over the picture while playing: hotbar, hearts, chat, titles.

use frost_assets::View;
use frost_net::Item;
use frost_render::{BRIGHT, Batch, NO_FOG};
use glam::{Mat4, Vec3};

use crate::entities::Entity;
use crate::game::Game;
use crate::screen;
use crate::text::{Span, plain};
use crate::ui::{Ui, WHITE};

#[derive(Debug)]
pub struct Titles {
    pub title: Vec<Span>,
    pub subtitle: Vec<Span>,
    /// Ticks to appear, to stay and to go.
    pub times: [i32; 3],
    pub since: u64,
    /// The line above the hotbar, and when it came.
    pub bar: (Vec<Span>, u64),
}

impl Default for Titles {
    fn default() -> Self {
        Self { title: Vec::new(), subtitle: Vec::new(), times: [10, 70, 20], since: 0, bar: (Vec::new(), 0) }
    }
}

impl Titles {
    /// How visible the title is, 0 to 1.
    fn strength(&self, tick: u64) -> f32 {
        let [appear, stay, go] = self.times.map(|t| t.max(0) as f32);
        let age = tick.saturating_sub(self.since) as f32;
        if age < appear { age / appear } else { ((appear + stay + go - age) / go.max(1.0)).clamp(0.0, 1.0) }
    }
}

/// Of ten symbols the one at `i`: 0 empty, 1 half, 2 full.
fn filling(value: i32, i: i32) -> usize {
    (value - i * 2).clamp(0, 2) as usize
}

/// The parts of a crosshair, measured from the upper left corner of its middle, which is `width` large.
fn crosshair(shape: usize, dot: bool, [size, gap, width]: [f32; 3]) -> Vec<[f32; 4]> {
    let far = gap + size;
    let mut parts = match shape {
        0 | 1 => vec![[-far, 0.0, size, width], [width + gap, 0.0, size, width], [0.0, width + gap, width, size]],
        2 => vec![
            [-far, -far, 2.0 * far + width, width],
            [-far, far, 2.0 * far + width, width],
            [-far, width - far, width, 2.0 * far - width],
            [far, width - far, width, 2.0 * far - width],
        ],
        _ => Vec::new(),
    };
    if shape == 0 {
        parts.push([0.0, -far, width, size]);
    }
    if dot || shape > 2 || (shape < 2 && gap == 0.0) {
        parts.push([0.0, 0.0, width, width]);
    }
    parts
}

impl Game {
    pub fn draw_hud(&self, ui: &mut Ui, inverted: &mut Batch) {
        let [width, height] = ui.size;
        let middle = (width / 2.0).floor();
        let modules = &self.settings.modules;
        let shows = |part| modules.has("minecraft_hud", part);
        if !self.player.spectator() {
            if shows("crosshair") {
                self.draw_crosshair(ui, inverted);
            }
            if shows("hotbar") {
                self.draw_hotbar(ui, middle, height);
            }
            if shows("state") {
                self.draw_mount(ui, middle, height);
            }
            if !self.ways.is_empty() && self.jump_bar().is_none() && shows("state") {
                self.draw_ways(ui, middle, height);
            }
            if !self.player.creative() && shows("state") {
                self.draw_state(ui, middle, height);
            }
        }
        self.draw_spectating(ui, middle, height);
        ui.above();
        if shows("scoreboard") {
            self.draw_scores(ui);
        }
        if shows("bars") {
            self.draw_bars(ui);
        }
        if shows("effects") && !modules.has("effects", "instead") {
            self.draw_effects(ui);
        }
        if shows("titles") {
            self.draw_titles(ui, middle, height);
        }
        self.draw_chat(ui);
        if shows("advancements") {
            self.draw_notes(ui);
        }
        if self.show_list {
            self.draw_list(ui);
        }
    }

    fn draw_crosshair(&self, ui: &mut Ui, inverted: &mut Batch) {
        if self.camera != 0 || self.has_screen() {
            return;
        }
        let place = |ui: &Ui, x: f32, y: f32, w: f32, h: f32| {
            let start = [((ui.size[0] - 15.0) / 2.0 + x).floor(), ((ui.size[1] - 15.0) / 2.0 + y).floor()];
            [start[0], start[1], w, h].map(|v| v * ui.scale)
        };
        let mut show = |ui: &mut Ui, name: &str, x: f32, y: f32, part: f32| {
            if let Some(picture) = ui.art.texture(ui.atlas, &format!("gui/sprites/hud/{name}")) {
                let shown = (picture.width * part).floor();
                let area = place(ui, x, y, shown, picture.height);
                inverted.rect(area, 0.0, picture.part(0.0, 0.0, shown, picture.height), WHITE);
            }
        };
        if self.settings.modules.on("crosshair") {
            self.own_crosshair(ui);
        } else {
            show(ui, "crosshair", 0.0, 0.0, 1.0);
        }
        let strength = self.attack_strength();
        if strength < 1.0 {
            show(ui, "crosshair_attack_indicator_background", 0.0, 16.0, 1.0);
            show(ui, "crosshair_attack_indicator_progress", 0.0, 16.0, strength);
        }
    }

    fn own_crosshair(&self, ui: &mut Ui) {
        let scale = ui.scale;
        let value = |knob| self.settings.modules.value("crosshair", knob);
        // Whole pixels, or it is blurred on one side.
        let pixels = |knob| (value(knob) * scale).round();
        let (size, gap, width) = (pixels("size").max(1.0), pixels("gap"), pixels("width").max(1.0));
        let middle = ui.size.map(|s| ((s * scale - width) / 2.0).floor());
        let parts = crosshair(value("shape") as usize, value("dot") > 0.5, [size, gap, width]);
        let strength = (value("strength") * 255.0) as u8;
        let [r, g, b] = self.settings.modules.color("crosshair");
        let edge = if value("edge") > 0.5 { (scale / 2.0).round().max(1.0) } else { 0.0 };
        for (edge, color) in [(edge, [0, 0, 0, strength]), (0.0, [r, g, b, strength])].into_iter().skip(usize::from(edge == 0.0))
        {
            for [x, y, w, h] in &parts {
                let area = [middle[0] + x - edge, middle[1] + y - edge, w + 2.0 * edge, h + 2.0 * edge];
                ui.batch.fill(area, ui.depth, color);
            }
            ui.above();
        }
    }

    fn draw_hotbar(&self, ui: &mut Ui, middle: f32, height: f32) {
        let (x, y) = (middle - 91.0, height - 22.0);
        ui.sprite("hud/hotbar", [x, y, 182.0, 22.0]);
        ui.sprite("hud/hotbar_selection", [x - 1.0 + 20.0 * self.player.slot as f32, y - 1.0, 24.0, 23.0]);
        let off = self.inventory.own.slots[crate::inventory::OFF_HAND].as_ref();
        if off.is_some() {
            ui.sprite("hud/hotbar_offhand_left", [x - 29.0, y - 1.0, 29.0, 24.0]);
        }
        let hotbar = (0..9).map(|i| (self.inventory.hotbar(i), x + 3.0 + 20.0 * i as f32));
        let items: Vec<(&Item, f32)> = hotbar.chain([(off, x - 26.0)]).filter_map(|(i, x)| Some((i?, x))).collect();
        items.iter().for_each(|(item, x)| ui.item(item, *x, y + 3.0));
        ui.above();
        items.iter().for_each(|(item, x)| ui.item_marks(item, *x, y + 3.0, self.waiting(item)));
        let shown = self.ticks.saturating_sub(self.chosen_at);
        if let Some(item) = self.held().filter(|_| shown < 40) {
            let alpha = ((40 - shown) as f32 / 10.0).min(1.0) * 255.0;
            let up = if self.player.creative() { 45.0 } else { 59.0 };
            let name = screen::name(ui.words, ui.facts, item);
            ui.centered(&name, middle, height - up, [255, 255, 255, alpha as u8]);
        }
    }

    /// Half hearts and hearts of a living mount.
    fn mount_hearts(&self) -> Option<(i32, i32)> {
        let mount = self.vehicle().filter(|v| v.is_living())?;
        let id = self.facts.id("attribute", "max_health").map(|id| id as u16);
        let most = id.and_then(|id| mount.attributes.get(&id)).map_or(20.0, |a| a.value(""));
        let health = mount.value(9).and_then(frost_net::Nbt::float).unwrap_or(0.0).ceil() as i32;
        Some((health, ((most + 0.5) as i32 / 2).clamp(1, 30)))
    }

    /// The jump bar instead of the experience, and the health of the mount instead of the food.
    fn draw_mount(&self, ui: &mut Ui, middle: f32, height: f32) {
        let (left, right, y) = (middle - 91.0, middle + 91.0, height - 39.0);
        if let Some(jump) = self.jump_bar() {
            ui.sprite("hud/jump_bar_background", [left, height - 29.0, 182.0, 5.0]);
            if self.ride.cooldown > 0 {
                ui.sprite("hud/jump_bar_cooldown", [left, height - 29.0, 182.0, 5.0]);
            } else {
                let done = (jump * 183.0).floor().min(182.0);
                ui.image("gui/sprites/hud/jump_bar_progress", [left, height - 29.0], [0.0, 0.0, done, 5.0]);
            }
        }
        let (health, hearts) = self.mount_hearts().unwrap_or_default();
        for i in 0..hearts {
            let area = [right - 8.0 * (i % 10) as f32 - 9.0, y - 10.0 * (i / 10) as f32, 9.0, 9.0];
            ui.sprite("hud/heart/vehicle_container", area);
            let amount = filling(health, i);
            if amount > 0 {
                ui.sprite(&format!("hud/heart/vehicle_{}", ["", "half", "full"][amount]), area);
            }
        }
    }

    /// Hearts, armour, food, air and experience.
    fn draw_state(&self, ui: &mut Ui, middle: f32, height: f32) {
        let p = &self.player;
        let (left, right, y) = (middle - 91.0, middle + 91.0, height - 39.0);
        let bar = self.jump_bar();
        if bar.is_none() && self.ways.is_empty() {
            ui.sprite("hud/experience_bar_background", [left, height - 29.0, 182.0, 5.0]);
            let done = (p.experience.0.clamp(0.0, 1.0) * 183.0).floor().min(182.0);
            ui.image("gui/sprites/hud/experience_bar_progress", [left, height - 29.0], [0.0, 0.0, done, 5.0]);
        }
        if p.experience.1 > 0 && bar.is_none() {
            let text = plain(p.experience.1.to_string());
            let x = middle - (ui.words.width(&text) / 2.0).floor();
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                ui.text(&text, x + dx, height - 35.0 + dy, [0, 0, 0, 255], false);
            }
            ui.text(&text, x, height - 35.0, [128, 255, 32, 255], false);
        }
        let health = p.health.ceil().max(0.0) as i32;
        let most = (self.attribute("max_health", 20.0).ceil() as i32).max(health);
        let extra = self.me.value(17).and_then(frost_net::Nbt::float).unwrap_or(0.0).ceil() as i32;
        let blinking = self.ticks < self.hurt_at + 20 && (self.ticks - self.hurt_at) / 3 % 2 == 1;
        let blink = if blinking { "_blinking" } else { "" };
        let hard = if self.hardcore { "hardcore_" } else { "" };
        let kind = if self.effect("poison") > 0 {
            "poisoned_"
        } else if self.effect("wither") > 0 {
            "withered_"
        } else if self.me.number(7) >= 140 {
            "frozen_"
        } else {
            ""
        };
        let (hearts, golden) = ((most + 1) / 2, (extra + 1) / 2);
        let rows = (hearts + golden + 9) / 10;
        let gap = (12 - rows).clamp(3, 10);
        for i in (0..hearts + golden).rev() {
            let shake = if health <= 4 { (self.ticks.wrapping_mul(31).wrapping_add(i as u64 * 17) >> 1 & 1) as f32 } else { 0.0 };
            let area = [left + 8.0 * (i % 10) as f32, y - (i / 10 * gap) as f32 + shake, 9.0, 9.0];
            ui.sprite(
                &format!("hud/heart/container{}{blink}", hard.strip_suffix('_').map_or(String::new(), |h| format!("_{h}"))),
                area,
            );
            let (kind, amount) = if i < hearts { (kind, filling(health, i)) } else { ("absorbing_", filling(extra, i - hearts)) };
            if amount > 0 {
                ui.sprite(&format!("hud/heart/{kind}{hard}{}{blink}", ["", "half", "full"][amount]), area);
            }
        }
        let armor = self.attribute("armor", 0.0) as i32;
        if armor > 0 {
            let y = y - ((rows - 1) * gap) as f32 - 10.0;
            for i in 0..10 {
                ui.sprite(
                    &format!("hud/armor_{}", ["empty", "half", "full"][filling(armor, i)]),
                    [left + 8.0 * i as f32, y, 9.0, 9.0],
                );
            }
        }
        let hunger = if self.effect("hunger") > 0 { "_hunger" } else { "" };
        let hearts = self.mount_hearts();
        let up = 10.0 * hearts.map_or(1, |h| (h.1 + 9) / 10) as f32;
        for i in (0..10).filter(|_| hearts.is_none()) {
            let area = [right - 8.0 * i as f32 - 9.0, y, 9.0, 9.0];
            ui.sprite(&format!("hud/food_empty{hunger}"), area);
            let amount = filling(p.food, i);
            if amount > 0 {
                ui.sprite(&format!("hud/food_{}{hunger}", ["", "half", "full"][amount]), area);
            }
        }
        let air = self.me.value(1).and_then(frost_net::Nbt::int).unwrap_or(300).clamp(0, 300) as i32;
        if air < 300 || p.body.eyes_in_water {
            let full = ((air - 2) * 10 + 299).div_euclid(300);
            let bursting = (air * 10 + 299) / 300;
            for i in 0..bursting {
                let name = if i < full { "air" } else { "air_bursting" };
                ui.sprite(&format!("hud/{name}"), [right - 8.0 * i as f32 - 9.0, y - up, 9.0, 9.0]);
            }
        }
    }

    fn draw_effects(&self, ui: &mut Ui) {
        const BAD: [&str; 15] = [
            "slowness",
            "mining_fatigue",
            "instant_damage",
            "nausea",
            "blindness",
            "hunger",
            "weakness",
            "poison",
            "wither",
            "levitation",
            "unluck",
            "darkness",
            "wind_charged",
            "weaving",
            "oozing",
        ];
        let mut counts = [0.0; 2];
        let mut names: Vec<&str> = self.potion_names().collect();
        names.sort_unstable();
        for name in names {
            let row = usize::from(BAD.contains(&name) || name == "infested");
            counts[row] += 25.0;
            let (x, y) = (ui.size[0] - counts[row], 1.0 + 26.0 * row as f32);
            ui.sprite("hud/effect_background", [x, y, 24.0, 24.0]);
            ui.image(&format!("mob_effect/{name}"), [x + 3.0, y + 3.0], [0.0, 0.0, 18.0, 18.0]);
        }
    }

    fn draw_titles(&self, ui: &mut Ui, middle: f32, height: f32) {
        let titles = &self.titles;
        let strength = titles.strength(self.ticks);
        let color = [255, 255, 255, (strength * 255.0) as u8];
        if color[3] > 8 && !titles.title.is_empty() {
            for (spans, size, up) in [(&titles.title, 4.0, 10.0), (&titles.subtitle, 2.0, -5.0)] {
                let whole = ui.scale;
                ui.scale *= size;
                ui.centered(spans, middle / size, height / 2.0 / size - up, color);
                ui.scale = whole;
            }
        }
        let age = self.ticks.saturating_sub(titles.bar.1);
        if age < 60 && !titles.bar.0.is_empty() {
            let alpha = ((60 - age) as f32 / 20.0).min(1.0) * 255.0;
            ui.centered(&titles.bar.0, middle, height - 72.0, [255, 255, 255, alpha as u8]);
        }
    }
}

/// Draws the player in a window, as large as fits into `area` and looking at the mouse.
pub fn draw_player(ui: &mut Ui, game: &Game, [x, y, width, height]: [f32; 4]) {
    draw_figure(ui, game, &game.me, [x, y, width, height], height / 2.1);
}

/// The same for anybody else. `size` is how large one block is.
pub fn draw_figure(ui: &mut Ui, game: &Game, who: &Entity, [x, y, width, height]: [f32; 4], size: f32) {
    let mut me = who.clone();
    let aside = ((x + width / 2.0 - ui.mouse[0]) / 40.0).atan();
    let down = ((ui.mouse[1] - y - height * 0.25) / 40.0).atan();
    (me.position, me.before) = Default::default();
    me.body = [aside * 20.0; 2];
    me.yaw = [aside * 40.0; 2];
    me.head = me.yaw;
    me.pitch = [down * 20.0; 2];
    me.data.first_mut().into_iter().for_each(|flags| *flags = None);
    (me.hurt, me.dying) = (0, 0);
    let mut scene = frost_render::Scene::default();
    let mut stage = crate::bodies::Stage {
        art: ui.art,
        atlas: ui.atlas,
        scene: &mut scene,
        game,
        eyes: glam::DVec3::ZERO,
        turn: [0.0; 2],
        partial: 1.0,
    };
    stage.entity(&me);
    let size = size * ui.scale;
    let place = Mat4::from_translation(Vec3::new((x + width / 2.0) * ui.scale, (y + height * 0.96) * ui.scale, 0.0))
        * Mat4::from_scale(Vec3::new(size, -size, size));
    let start = ui.batch.0.len();
    ui.above();
    ui.batch.0.extend(scene.solid.0.iter().map(|p| frost_render::Point {
        position: place.transform_point3(p.position),
        flags: BRIGHT | NO_FOG,
        ..*p
    }));
    ui.flatten(start, size);
    ui.above();
}

/// Which hand an item is drawn in.
pub fn in_hand(left: bool) -> View {
    if left { View::FirstPersonLeft } else { View::FirstPersonRight }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_appear_and_go() {
        let titles = Titles { since: 100, ..Titles::default() };
        let at = |tick| titles.strength(tick);
        assert_eq!([at(100), at(105), at(110), at(180), at(190), at(200), at(900)], [0.0, 0.5, 1.0, 1.0, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn half_hearts() {
        assert_eq!([filling(7, 0), filling(7, 3), filling(7, 4)], [2, 1, 0]);
    }
}

#[cfg(test)]
mod crosshair_tests {
    use super::crosshair;

    #[test]
    fn a_crosshair_is_the_same_on_both_sides() {
        let width = 3.0;
        for shape in 0..4 {
            let parts = crosshair(shape, true, [8.0, 4.0, width]);
            let mirrored = |axis: usize| {
                let turned = |p: &[f32; 4]| {
                    let mut p = *p;
                    p[axis] = width - p[axis] - p[axis + 2];
                    p
                };
                parts.iter().map(turned).all(|p| parts.contains(&p))
            };
            assert!(mirrored(0) && (shape == 1 || mirrored(1)), "{shape}");
        }
    }
}
