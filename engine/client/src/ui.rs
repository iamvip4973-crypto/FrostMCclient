//! Drawing the interface: pictures, text and items at places given in its own, enlarged pixels.

use frost_assets::View;
use frost_net::Item;
use frost_render::{Atlas, BRIGHT, Batch, NO_FOG, Point, Rect};
use glam::{Mat4, Vec3};

use crate::art::{Art, ICON_LAMPS, Paint, Situation};
use crate::facts::Facts;
use crate::text::{Span, Words, part, plain};

/// How deep one item is, between its nearest and farthest corner.
const ITEM_DEPTH: f32 = 0.02;

pub struct Ui<'a> {
    pub art: &'a mut Art,
    pub atlas: &'a mut Atlas,
    pub batch: &'a mut Batch,
    pub words: &'a Words,
    pub facts: &'a Facts,
    /// Pixels of the screen for each of the interface.
    pub scale: f32,
    /// In pixels of the interface.
    pub size: [f32; 2],
    pub mouse: [f32; 2],
    pub depth: f32,
    pub tick: u64,
    /// Frost's pages look like Minecraft's.
    pub minecraft: bool,
}

pub const WHITE: [u8; 4] = [255; 4];

/// The largest whole enlargement that leaves room for the largest windows.
pub fn scale(size: [u32; 2], wanted: u32) -> f32 {
    let fits = (size[0] / 320).min(size[1] / 240).max(1);
    if wanted == 0 { fits as f32 } else { wanted.min(fits) as f32 }
}

impl Ui<'_> {
    /// What follows covers everything before, items as well.
    pub fn above(&mut self) {
        self.depth += ITEM_DEPTH * 1.5;
    }

    pub fn fill(&mut self, area: [f32; 4], color: [u8; 4]) {
        self.batch.fill(area.map(|v| v * self.scale), self.depth, color);
    }

    pub fn is_over(&self, [x, y, width, height]: [f32; 4]) -> bool {
        let [mx, my] = self.mouse;
        mx >= x && mx < x + width && my >= y && my < y + height
    }

    pub fn picture(&mut self, area: [f32; 4], texture: Rect, color: [u8; 4]) {
        self.batch.rect(area.map(|v| v * self.scale), self.depth, texture, color);
    }

    /// A part of a picture below `textures/`, as large as it is.
    pub fn image(&mut self, name: &str, [x, y]: [f32; 2], [u, v, width, height]: [f32; 4]) {
        if let Some(whole) = self.art.texture(self.atlas, name) {
            self.picture([x, y, width, height], whole.part(u, v, width, height), WHITE);
        }
    }

    /// A player's face with what is worn above it.
    pub fn face(&mut self, textures: Option<&str>, uuid: &[u8; 16], [x, y, size]: [f32; 3], color: [u8; 4]) {
        let skin = self.art.skins.of(textures, uuid);
        if let Some(whole) = self.art.texture(self.atlas, &skin.texture) {
            for u in [8.0, 40.0] {
                self.picture([x, y, size, size], whole.part(u, 8.0, 8.0, 8.0), color);
            }
        }
    }

    /// A picture below `textures/gui/sprites/`. Frames and buttons keep the size of their borders.
    pub fn sprite(&mut self, name: &str, area: [f32; 4]) {
        self.tinted_sprite(name, area, WHITE);
    }

    pub fn tinted_sprite(&mut self, name: &str, [x, y, width, height]: [f32; 4], color: [u8; 4]) {
        let name = format!("gui/sprites/{name}");
        let Some(whole) = self.art.texture(self.atlas, &name) else { return };
        let Some(border) = self.art.border(&name).filter(|_| [width, height] != [whole.width, whole.height]) else {
            // Moving pictures have their images below each other.
            let first = if whole.height > whole.width * 2.0 && height <= width {
                whole.part(0.0, 0.0, whole.width, whole.width)
            } else {
                whole
            };
            return self.picture([x, y, width, height], first, color);
        };
        // Start and length of the three rows and columns, on the screen and in the picture.
        let cuts = |size: f32, full: f32| {
            let b = border.min(size / 2.0);
            [(0.0, b, 0.0, b), (b, size - 2.0 * b, b, full - 2.0 * b), (size - b, b, full - b, b)]
        };
        for (top, tall, v, v_size) in cuts(height, whole.height) {
            for (left, wide, u, u_size) in cuts(width, whole.width) {
                if wide > 0.0 && tall > 0.0 {
                    self.picture([x + left, y + top, wide, tall], whole.part(u, v, u_size, v_size), color);
                }
            }
        }
    }

    pub fn text(&mut self, spans: &[Span], x: f32, y: f32, color: [u8; 4], shadow: bool) {
        let Self { art, atlas, batch, words, .. } = self;
        let (scale, depth) = (self.scale, self.depth);
        let mut pass = |shift: f32, dark: bool| {
            words.draw(spans, color, self.tick, |corners, picture, [r, g, b, a]| {
                let texture = match picture {
                    Some((sheet, place)) => match art.letters(atlas, sheet) {
                        Some(sheet) => part(sheet, place),
                        None => return,
                    },
                    None => Atlas::WHITE,
                };
                let uv = texture.corners();
                let color = if dark { [r / 4, g / 4, b / 4, a] } else { [r, g, b, a] };
                batch.quad(std::array::from_fn(|i| Point {
                    position: Vec3::new((x + shift + corners[i][0]) * scale, (y + shift + corners[i][1]) * scale, depth),
                    uv: uv[i],
                    color,
                    flags: BRIGHT | NO_FOG,
                    ..Point::default()
                }));
            });
        };
        if shadow {
            pass(1.0, true);
        }
        pass(0.0, false);
    }

    pub fn write(&mut self, text: &str, x: f32, y: f32, color: [u8; 4]) {
        self.text(&plain(text), x, y, color, true);
    }

    pub fn centered(&mut self, spans: &[Span], x: f32, y: f32, color: [u8; 4]) {
        let left = x - (self.words.width(spans) / 2.0).floor();
        self.text(spans, left, y, color, true);
    }

    /// An item in a place of 16 by 16.
    pub fn item(&mut self, item: &Item, x: f32, y: f32) {
        self.item_as(item, x, y, Situation::default());
    }

    pub fn item_as(&mut self, item: &Item, x: f32, y: f32, how: Situation) {
        let start = self.batch.0.len();
        let size = 16.0 * self.scale;
        let place = Mat4::from_translation(Vec3::new((x + 8.0) * self.scale, (y + 8.0) * self.scale, 0.0))
            * Mat4::from_scale(Vec3::new(size, -size, size));
        let paint = Paint { flags: BRIGHT | NO_FOG, lamps: Some(ICON_LAMPS), ..Paint::new([15, 15]) };
        self.art.item(self.atlas, self.facts, item, View::Interface, how, place, paint, self.batch);
        self.flatten(start, size);
    }

    /// Squeezes solid things that were drawn since `start` into the depth of one item.
    pub fn flatten(&mut self, start: usize, size: f32) {
        for point in &mut self.batch.0[start..] {
            point.position.z = self.depth + (0.5 + point.position.z / size * 0.4).clamp(0.0, 1.0) * ITEM_DEPTH;
        }
    }

    /// Number, wear and waiting time of an item.
    pub fn item_marks(&mut self, item: &Item, x: f32, y: f32, waiting: f32) {
        let damage = item.component("damage").and_then(frost_net::Nbt::int).unwrap_or(0) as f32;
        let most = item.component("max_damage").and_then(frost_net::Nbt::int);
        let most = most.or_else(|| self.facts.component(item, "max_damage").as_i64()).unwrap_or(0) as f32;
        if damage > 0.0 && most > 0.0 {
            let left = (1.0 - damage / most).clamp(0.0, 1.0);
            let color = [(255.0 * (2.0 - 2.0 * left).min(1.0)) as u8, (255.0 * (2.0 * left).min(1.0)) as u8, 0, 255];
            self.fill([x + 2.0, y + 13.0, 13.0, 2.0], [0, 0, 0, 255]);
            self.fill([x + 2.0, y + 13.0, (13.0 * left).round(), 1.0], color);
        }
        let full = self.facts.fullness(item);
        if full > 0.0 {
            self.fill([x + 2.0, y + 13.0, 13.0, 2.0], [0, 0, 0, 255]);
            let color = if full < 1.0 { [102, 102, 255, 255] } else { [255, 85, 85, 255] };
            self.fill([x + 2.0, y + 13.0, (13.0 * full).ceil().min(13.0), 1.0], color);
        }
        if waiting > 0.0 {
            let top = (16.0 * (1.0 - waiting)).floor();
            self.fill([x, y + top, 16.0, 16.0 - top], [255, 255, 255, 127]);
        }
        if item.count != 1 {
            let text = plain(item.count.to_string());
            self.text(&text, x + 17.0 - self.words.width(&text), y + 9.0, WHITE, true);
        }
    }

    /// A box with lines of text next to the mouse, kept on the screen.
    pub fn tooltip(&mut self, lines: &[Vec<Span>]) {
        self.tooltip_above(lines, [0.0; 2]);
    }

    /// The same with room for something else below the lines. Returns where that is.
    pub fn tooltip_above(&mut self, lines: &[Vec<Span>], room: [f32; 2]) -> [f32; 2] {
        let width = lines.iter().map(|l| self.words.width(l)).fold(room[0], f32::max);
        let text = if lines.len() == 1 { 8.0 } else { 10.0 * lines.len() as f32 };
        let height = text + room[1];
        let [mut x, mut y] = [self.mouse[0] + 12.0, self.mouse[1] - 12.0];
        if x + width + 4.0 > self.size[0] {
            x = (self.mouse[0] - 16.0 - width).max(4.0);
        }
        y = y.min(self.size[1] - height - 6.0).max(4.0);
        self.above();
        for layer in ["tooltip/background", "tooltip/frame"] {
            self.sprite(layer, [x - 12.0, y - 12.0, width + 24.0, height + 24.0]);
        }
        for (i, line) in lines.iter().enumerate() {
            let gap = if i > 0 { 2.0 } else { 0.0 };
            self.text(line, x, y + 10.0 * i as f32 + gap, WHITE, true);
        }
        [x, y + text]
    }
}
