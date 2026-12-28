//! Maps: their colours, the signs on them, and where they are shown.

use std::cell::Cell;
use std::collections::HashMap;

use frost_assets::Image;
use frost_net::board::{MapChange, MapSign};
use frost_net::{Item, Nbt};
use frost_render::{BRIGHT, Batch, Point, Rect};
use glam::{Mat4, Vec3};

use crate::art::Paint;
use crate::bodies::Stage;
use crate::facts::local;
use crate::game::Game;
use crate::ui::{Ui, WHITE};

const SIZE: usize = 128;

pub struct Map {
    colors: Vec<u8>,
    signs: Vec<MapSign>,
    /// The picture is older than the colours.
    changed: Cell<bool>,
}

pub fn map_id(item: &Item) -> Option<i32> {
    item.component("map_id").and_then(Nbt::int).map(|id| id as i32)
}

#[derive(Default)]
pub struct Maps(HashMap<i32, Map>);

impl Maps {
    pub fn change(&mut self, change: MapChange) {
        let map = self.0.entry(change.id).or_insert_with(|| Map {
            colors: vec![0; SIZE * SIZE],
            signs: Vec::new(),
            changed: Cell::new(true),
        });
        if let Some(signs) = change.signs {
            map.signs = signs;
        }
        if let Some(([left, top, width], colors)) = change.part {
            for (row, line) in colors.chunks(width).enumerate() {
                let start = (top + row) * SIZE + left;
                map.colors[start..start + width].copy_from_slice(line);
            }
            map.changed.set(true);
        }
    }
}

impl Map {
    fn image(&self, palette: &[[u8; 4]]) -> Image {
        let color = |c: &u8| palette.get(usize::from(*c)).copied().unwrap_or_default();
        Image { width: SIZE, height: SIZE, rgba: self.colors.iter().map(color).collect() }
    }
}

/// Name of the picture of a sign below `textures/map/decorations/`.
fn sign_picture(kind: &str) -> String {
    if let Some(color) = kind.strip_prefix("banner_") {
        return format!("{color}_banner");
    }
    if let Some(place) = kind.strip_prefix("village_") {
        return format!("{place}_village");
    }
    match kind {
        "mansion" => "woodland_mansion",
        "monument" => "ocean_monument",
        "ocean_ruin_warm" => "warm_ocean_ruins",
        other => other,
    }
    .to_owned()
}

/// Everything on a map as pictures: corners in its 128 pixels, and the layer.
fn pictures(game: &Game, art: &mut crate::art::Art, atlas: &mut frost_render::Atlas, id: i32) -> Vec<([[f32; 2]; 4], Rect)> {
    let Some(map) = game.maps.0.get(&id) else { return Vec::new() };
    let mut out = Vec::new();
    let mut fresh = false;
    let whole = atlas.get(&format!("map/{id}"), || {
        fresh = true;
        Some(map.image(&game.facts.map_colors))
    });
    if let Some(whole) = whole {
        if map.changed.take() && !fresh {
            atlas.replace(whole, &map.image(&game.facts.map_colors));
        }
        let end = SIZE as f32;
        out.push(([[0.0, 0.0], [0.0, end], [end, end], [end, 0.0]], whole));
    }
    for sign in &map.signs {
        let kind = game.facts.name("map_decoration_type", sign.kind);
        let Some(picture) = art.texture(atlas, &format!("map/decorations/{}", sign_picture(local(kind)))) else { continue };
        let [x, y] = sign.at.map(|v| f32::from(v) / 2.0 + 64.0);
        let (sin, cos) = (f32::from(sign.turn) * std::f32::consts::TAU / 16.0).sin_cos();
        let corner = |u: f32, v: f32| [x + (u * cos - v * sin) * 4.0, y + (u * sin + v * cos) * 4.0];
        out.push(([corner(-1.0, -1.0), corner(-1.0, 1.0), corner(1.0, 1.0), corner(1.0, -1.0)], picture));
    }
    out
}

impl Game {
    pub fn knows_map(&self, id: i32) -> bool {
        self.maps.0.contains_key(&id)
    }

    /// A map in a window, `size` pixels of the interface for each of its own.
    pub fn draw_map_flat(&self, ui: &mut Ui, id: i32, [x, y]: [f32; 2], size: f32) {
        for (corners, texture) in pictures(self, ui.art, ui.atlas, id) {
            let uv = texture.corners();
            let (scale, depth) = (ui.scale, ui.depth);
            ui.batch.quad(std::array::from_fn(|i| Point {
                position: Vec3::new((x + corners[i][0] * size) * scale, (y + corners[i][1] * size) * scale, depth),
                uv: uv[i],
                color: WHITE,
                flags: BRIGHT | frost_render::NO_FOG,
                ..Point::default()
            }));
        }
    }
}

impl Stage<'_> {
    /// A map whose 128 pixels `place` puts into the world, x to the right and y down.
    pub fn map(&mut self, id: i32, place: Mat4, paint: Paint, hand: bool) {
        let all = pictures(self.game, self.art, self.atlas, id);
        let batch: &mut Batch = if hand { &mut self.scene.hand } else { &mut self.scene.solid };
        for (i, (corners, texture)) in all.into_iter().enumerate() {
            let uv = texture.corners();
            let near = i as f32 * -0.02;
            batch.quad(std::array::from_fn(|i| Point {
                position: place.transform_point3(Vec3::new(corners[i][0], corners[i][1], near)),
                uv: uv[i],
                color: paint.color,
                light: paint.light,
                flags: paint.flags,
                ..Point::default()
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_land_in_their_place() {
        let mut maps = Maps::default();
        maps.change(MapChange { id: 3, signs: None, part: Some(([126, 1, 2], vec![1, 2, 3, 4])) });
        let map = &maps.0[&3];
        assert_eq!((map.colors[128 + 126], map.colors[128 + 127], map.colors[2 * 128 + 126]), (1, 2, 3));
        assert_eq!(map.colors.iter().filter(|c| **c != 0).count(), 4);
        assert_eq!(sign_picture("banner_light_blue"), "light_blue_banner");
    }
}
