//! What lies over the whole picture: water, fire, frost, a pumpkin on the head. And how the head moves.

use frost_net::Nbt;
use frost_render::{Atlas, Rect};
use glam::{Mat4, Vec3};

use crate::facts::local;
use crate::game::Game;
use crate::ui::{Ui, WHITE};

/// Movements of the camera, one tick ago and now.
#[derive(Debug, Default)]
pub struct Head {
    /// How far the player has walked, and how much that shakes the view.
    walked: [f32; 2],
    bob: [f32; 2],
    /// Width of the view compared with the usual one.
    zoom: Option<[f32; 2]>,
    /// How far the view has gone over to a portal or nausea.
    pub portal: [f32; 2],
    /// Slow, for the shade at the edges.
    shade: f32,
}

fn between(v: [f32; 2], partial: f32) -> f32 {
    v[0] + (v[1] - v[0]) * partial
}

impl Game {
    pub(crate) fn tick_head(&mut self) {
        let p = &self.player;
        let way = p.body.position - p.before.0;
        let way = way.x.hypot(way.z) as f32;
        let speed = if p.body.on_ground && p.health > 0.0 { way.min(0.1) } else { 0.0 };
        let mut zoom = if p.flying { 1.1 } else { 1.0 };
        let walk = self.attribute("movement_speed", 0.1) * if p.body.sprinting { 1.3 } else { 1.0 };
        zoom *= ((walk / 0.1) as f32 + 1.0) / 2.0;
        if self.using {
            match self.held().map(|i| self.facts.item(i.id).name.as_str()) {
                Some("bow") => {
                    let drawn = (self.used as f32 / 20.0).min(1.0);
                    zoom *= 1.0 - drawn * drawn * 0.15;
                }
                Some("spyglass") if self.camera == 0 => zoom = 0.1,
                _ => {}
            }
        }
        let zoom = zoom.clamp(0.1, 1.5);
        let inside = self.block_at_eyes().is_some_and(|b| b == "nether_portal");
        let goes = inside || self.effect("nausea") > 0;
        let light = self.map.light(self.eyes(1.0).floor().as_ivec3().to_array());
        let bright = f32::from(light[0].max((f32::from(light[1]) * self.daylight()) as u8)) / 15.0;
        let h = &mut self.head;
        (h.walked[0], h.bob[0], h.portal[0]) = (h.walked[1], h.bob[1], h.portal[1]);
        h.walked[1] += way * 0.6;
        h.bob[1] += (speed - h.bob[1]) * 0.4;
        h.portal[1] = (h.portal[1] + if goes { 0.0125 } else { -0.05 }).clamp(0.0, 1.0);
        let old = h.zoom.map_or(zoom, |z| z[1]);
        h.zoom = Some([old, old + (zoom - old) * 0.5]);
        // Bright places have no shade.
        h.shade += ((1.0 - bright / (4.0 - 3.0 * bright)) - h.shade) * 0.01;
    }

    /// Share of the sunlight that is there, 0 to 1.
    fn daylight(&self) -> f32 {
        let time = (self.clock.rem_euclid(24000)) as f32 / 24000.0;
        ((time * std::f32::consts::TAU).sin() * 2.0 + 0.5).clamp(0.0, 1.0)
    }

    /// The name of the block around the eyes.
    fn block_at_eyes(&self) -> Option<&str> {
        let at = self.eyes(1.0).floor().as_ivec3().to_array();
        Some(local(&self.look.table.block(self.map.block(at)?).name))
    }

    pub fn fov(&self, wanted: f32, partial: f32) -> f32 {
        let zoom = self.head.zoom.map_or(1.0, |z| between(z, partial));
        let water = if self.player.body.eyes_in_water && self.camera == 0 { 6.0 / 7.0 } else { 1.0 };
        let dying = if self.player.health <= 0.0 { 0.85 } else { 1.0 };
        let zoom = match self.settings.modules.active("calm", "speed") {
            Some(much) => 1.0 + (zoom - 1.0) * much,
            None => zoom,
        };
        // Twice as large is half the angle only for small angles.
        let angle = (wanted * zoom * water * dying).clamp(1.0, 150.0).to_radians();
        ((angle / 2.0).tan() / between(self.zoom, partial)).atan().to_degrees() * 2.0
    }

    /// Steps, blows and nausea.
    pub fn tilt(&self, partial: f32) -> Mat4 {
        let mut tilt = Mat4::IDENTITY;
        if self.me.dying > 0 {
            let done = (self.me.dying as f32 + partial).min(20.0);
            tilt *= Mat4::from_rotation_z((40.0 - 8000.0 / (done + 200.0)).to_radians());
        }
        let left = self.me.hurt as f32 - partial;
        if left > 0.0 {
            let strength = (left / 10.0).clamp(0.0, 1.0).powi(4);
            let strength = strength * self.settings.modules.active("calm", "shake").unwrap_or(1.0);
            let turn = Mat4::from_rotation_y(-self.hurt_from.to_radians());
            tilt *= turn * Mat4::from_rotation_z((-(strength * std::f32::consts::PI).sin() * 14.0).to_radians()) * turn.inverse();
        }
        tilt *= self.steps(partial);
        let portal = between(self.head.portal, partial);
        if portal > 0.0 {
            let slow = if self.effect("nausea") > 0 { 7.0 } else { 20.0 };
            let squeeze = 5.0 / (portal * portal + 5.0) - portal * 0.04;
            let turn = ((self.ticks % 100_000) as f32 + partial) * slow;
            let turn = Mat4::from_axis_angle(Vec3::new(0.0, 1.0, 1.0).normalize(), turn.to_radians());
            tilt *= turn * Mat4::from_scale(Vec3::new(1.0 / (squeeze * squeeze), 1.0, 1.0)) * turn.inverse();
        }
        tilt
    }

    /// How walking moves the view and the hands.
    pub fn steps(&self, partial: f32) -> Mat4 {
        if !self.settings.bobbing || self.player.flying {
            return Mat4::IDENTITY;
        }
        let way = between(self.head.walked, partial) * std::f32::consts::PI;
        let bob = between(self.head.bob, partial);
        Mat4::from_translation(Vec3::new(way.sin() * bob * 0.5, -(way.cos() * bob).abs(), 0.0))
            * Mat4::from_rotation_z((way.sin() * bob * 3.0).to_radians())
            * Mat4::from_rotation_x((((way - 0.2).cos() * bob).abs() * 5.0).to_radians())
    }

    /// Behind the interface.
    pub fn draw_overlays(&self, ui: &mut Ui, partial: f32) {
        let [width, height] = ui.size;
        let whole = [0.0, 0.0, width, height];
        if self.camera == 0 && !self.player.spectator() {
            self.draw_surroundings(ui);
        }
        let hat = self.me.equipment[5].as_ref();
        let hat = hat.and_then(|i| self.facts.component(i, "equippable")["camera_overlay"].as_str());
        if let Some(texture) = hat.filter(|_| self.camera == 0).and_then(|t| ui.art.texture(ui.atlas, local(t))) {
            ui.picture(whole, texture, WHITE);
        }
        let frozen = (self.me.number(7) as f32 / 140.0).clamp(0.0, 1.0);
        if frozen > 0.0
            && let Some(texture) = ui.art.texture(ui.atlas, "misc/powder_snow_outline")
        {
            ui.picture(whole, texture, [255, 255, 255, (frozen * 255.0) as u8]);
        }
        let looks = self.using && self.camera == 0 && self.held().is_some_and(|i| self.facts.item(i.id).name == "spyglass");
        if looks && let Some(texture) = ui.art.texture(ui.atlas, "misc/spyglass_scope") {
            let size = width.min(height) * 1.125 * (0.5 + 0.5 * (self.used as f32 / 4.0).min(1.0));
            let (left, top) = (((width - size) / 2.0).floor(), ((height - size) / 2.0).floor());
            ui.picture([left, top, size, size], texture, WHITE);
            for area in [
                [0.0, 0.0, width, top],
                [0.0, top + size, width, height - top - size],
                [0.0, top, left, size],
                [left + size, top, width - left - size, size],
            ] {
                if area[2] > 0.0 && area[3] > 0.0 {
                    ui.fill(area, [0, 0, 0, 255]);
                }
            }
        }
        let portal = between(self.head.portal, partial);
        if portal > 0.0 && self.effect("nausea") == 0 {
            let strength = portal * portal * 0.8 + 0.2 * portal;
            self.moving(ui, "block/nether_portal", whole, [255, 255, 255, (strength * 255.0) as u8], 2);
        }
        self.draw_shade(ui, whole);
        self.draw_totem(ui, partial);
        if self.sleep > 0 {
            let dark = (self.sleep.min(100) as f32 / 100.0 * 220.0) as u8;
            ui.fill(whole, [16, 16, 32, dark]);
        }
        ui.above();
    }

    /// One picture of a texture whose pictures lie below each other.
    fn moving(&self, ui: &mut Ui, name: &str, area: [f32; 4], color: [u8; 4], ticks: u64) {
        if let Some(all) = ui.art.texture(ui.atlas, name) {
            let count = (all.height / all.width).floor().max(1.0) as u64;
            let which = (self.ticks / ticks % count) as f32;
            ui.picture(area, all.part(0.0, which * all.width, all.width, all.width), color);
        }
    }

    /// The block around the head, water and fire.
    fn draw_surroundings(&self, ui: &mut Ui) {
        let [width, height] = ui.size;
        let table = &self.look.table;
        let eyes = self.eyes(1.0);
        let state = self.map.block(eyes.floor().as_ivec3().to_array()).unwrap_or(0);
        let inside = table.collision(state).iter().any(|b| b[..3] == [0.0; 3] && b[3..] == [1.0; 3]);
        if inside {
            let name = local(&table.block(state).name).to_owned();
            let texture = ["", "_side", "_top"].iter().find_map(|end| ui.art.texture(ui.atlas, &format!("block/{name}{end}")));
            let color = if texture.is_some() { [26, 26, 26, 255] } else { [0, 0, 0, 255] };
            let texture = texture.map_or(Atlas::WHITE, |t| t.part(0.0, 0.0, t.width, t.width.min(t.height)));
            tiled(ui, texture, [width, height], [0.0; 2], height / 2.0, color);
        } else if self.player.body.eyes_in_water {
            let light = self.map.light(eyes.floor().as_ivec3().to_array());
            let bright = 0.2 + 0.8 * f32::from(light[0].max((f32::from(light[1]) * self.daylight()) as u8)) / 15.0;
            let gray = (bright * 255.0) as u8;
            if let Some(texture) = ui.art.texture(ui.atlas, "misc/underwater") {
                let shift = [-self.player.yaw / 64.0, self.player.pitch / 64.0].map(|v| v.rem_euclid(1.0));
                tiled(ui, texture, [width, height], shift, height / 4.0, [gray, gray, gray, 26]);
            }
        }
        if self.me.flag(0) && self.effect("fire_resistance") == 0 {
            // From both sides, up to above the middle, where the flames get thin.
            let size = height * 1.43;
            let top = height * (1.0 - 0.79 * self.settings.modules.active("low_fire", "height").unwrap_or(1.0));
            for left in [width / 2.0 - size * 0.74, width / 2.0 - size * 0.26] {
                self.moving(ui, "block/fire_1", [left, top, size, size], [255, 255, 255, 230], 1);
            }
        }
    }

    /// Darker edges in dark places, red ones near the border.
    fn draw_shade(&self, ui: &mut Ui, area: [f32; 4]) {
        let red = self.border.warning(self.player.body.position);
        let texture = ui.art.shade(ui.atlas);
        let Some(texture) = texture else { return };
        let (color, strength) = if red > 0.0 { ([255, 0, 0], red) } else { ([0, 0, 0], self.head.shade.clamp(0.0, 1.0)) };
        ui.picture(area, texture, [color[0], color[1], color[2], (strength * 255.0) as u8]);
    }

    /// The totem that saved the player flies into the picture.
    fn draw_totem(&self, ui: &mut Ui, partial: f32) {
        let Some(age) = self.totem.map(|t| (self.ticks - t) as f32 + partial).filter(|a| *a < 40.0) else { return };
        let Some(id) = self.facts.id("item", "totem_of_undying") else { return };
        let done = age / 40.0;
        let (square, cube) = (done * done, done * done * done);
        let way = 10.25 * cube * square - 24.95 * square * square + 25.5 * cube - 13.8 * square + 4.0 * done;
        let turn = (way * std::f32::consts::PI).sin();
        let size = 50.0 + 175.0 * turn;
        let start = ui.batch.0.len();
        let whole = ui.scale;
        ui.scale *= size / 16.0;
        let item = frost_net::Item { id: id as u16, count: 1, ..Default::default() };
        let middle = [ui.size[0] / 2.0 / (size / 16.0), ui.size[1] / 2.0 / (size / 16.0)];
        ui.item(&item, middle[0] - 8.0, middle[1] - 8.0);
        ui.scale = whole;
        let center = Vec3::new(ui.size[0] / 2.0 * whole, ui.size[1] / 2.0 * whole, 0.0);
        let lean = Mat4::from_rotation_z((6.0 * (age / 8.0).cos()).to_radians());
        for point in &mut ui.batch.0[start..] {
            let turned = lean.transform_point3((point.position - center) * Vec3::new(1.0, 1.0, 0.0)) + center;
            (point.position.x, point.position.y) = (turned.x, turned.y);
        }
        ui.above();
    }

    /// Whether the player lies in a bed.
    pub fn asleep(&self) -> bool {
        self.me.value(6).and_then(Nbt::int) == Some(2)
    }
}

/// Fills the screen with a small picture, again and again. `shift` moves it by parts of its size.
fn tiled(ui: &mut Ui, texture: Rect, [width, height]: [f32; 2], shift: [f32; 2], size: f32, color: [u8; 4]) {
    let mut y = -shift[1] * size;
    while y < height {
        let mut x = -shift[0] * size;
        while x < width {
            ui.picture([x, y, size, size], texture, color);
            x += size;
        }
        y += size;
    }
}
