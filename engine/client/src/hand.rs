//! What the player holds, seen with the player's own eyes.

use std::f32::consts::PI;

use frost_net::Item;
use glam::{Mat3, Mat4, Vec3};

use crate::art::{Paint, Situation};
use crate::bodies::{Stage, own_arm};
use crate::hud::in_hand;

/// The item that is seen, which goes down before another one comes up.
#[derive(Debug, Default)]
pub struct Raised {
    pub item: Option<Item>,
    /// The last tick and this one, 0 to 1.
    pub height: [f32; 2],
}

impl Raised {
    pub fn tick(&mut self, held: Option<&Item>, most: f32) {
        self.height[0] = self.height[1];
        let same = match (&self.item, held) {
            // Wear and number may change without a new item coming up.
            (Some(a), Some(b)) => a.id == b.id,
            (a, b) => a.is_none() && b.is_none(),
        };
        if same {
            self.item = held.cloned();
        }
        let goal = if same { most } else { 0.0 };
        self.height[1] += (goal - self.height[1]).clamp(-0.4, 0.4);
        if self.height[1] < 0.1 {
            self.item = held.cloned();
        }
    }
}

impl Stage<'_> {
    pub fn hands(&mut self) {
        let game = self.game;
        let light = self.light(self.eyes);
        let swing = game.player.swing.map_or(0.0, |t| ((t as f32 + self.partial) / 6.0).min(1.0));
        for (left, raised) in game.raised.iter().enumerate().map(|(i, r)| (i == 1, r)) {
            let down = 1.0 - (raised.height[0] + (raised.height[1] - raised.height[0]) * self.partial);
            let swing = if left { 0.0 } else { swing };
            let arc = (swing * PI).sin();
            // Moves in quickly and comes back slowly.
            let quick = (swing.sqrt() * PI).sin();
            let side = if left { -1.0 } else { 1.0 };
            let paint = Paint::new(light);
            let Some(item) = &raised.item else {
                if !left && !game.me.flag(5) {
                    self.empty_hand(down, arc, quick, paint);
                }
                continue;
            };
            let used = (game.using && !left).then_some(game.used as f32 + self.partial);
            let mut place = Mat4::from_translation(Vec3::new(
                side * (0.56 - 0.35 * quick),
                -0.52 - 0.6 * down + 0.2 * (swing.sqrt() * 2.0 * PI).sin(),
                -0.72 - 0.2 * arc,
            ));
            if let Some(used) = used {
                let name = game.facts.item(item.id).name.as_str();
                if game.facts.component(item, "consumable").is_object() {
                    // To the mouth, and biting after a moment.
                    let near = (used / 6.0).min(1.0);
                    let bite = if used > 6.0 { (used * PI / 4.0).cos().abs() * 0.06 } else { 0.0 };
                    place *= Mat4::from_translation(Vec3::new(-0.45 * near * side, 0.12 * near + bite, 0.05 * near))
                        * Mat4::from_rotation_y(-side * near * 0.7)
                        * Mat4::from_rotation_x(near * 0.2);
                } else if matches!(name, "bow" | "trident" | "crossbow") {
                    let drawn = (used / 20.0).min(1.0);
                    let tremble = if drawn >= 1.0 { (used * 1.3).sin() * 0.004 } else { 0.0 };
                    place *= Mat4::from_translation(Vec3::new(-0.28 * side, 0.18 + tremble, 0.15 - 0.1 * drawn))
                        * Mat4::from_rotation_y(side * 0.6)
                        * Mat4::from_rotation_x(-0.24);
                }
            }
            place *= Mat4::from_rotation_z(side * 0.35 * quick)
                * Mat4::from_rotation_x(-1.3 * quick)
                * Mat4::from_rotation_y(-side * 0.3 * arc);
            if let Some(id) = crate::maps::map_id(item).filter(|id| game.knows_map(*id)) {
                self.held_map(id, left, down, arc, quick, paint);
                continue;
            }
            let how = Situation { used, ..Situation::default() };
            self.art.item(self.atlas, &game.facts, item, in_hand(left), how, place, paint, &mut self.scene.hand);
        }
    }

    /// A map: in both hands if the other one is free, and nearer the more the player looks down.
    fn held_map(&mut self, id: i32, left: bool, down: f32, arc: f32, quick: f32, paint: Paint) {
        let both = !left && self.game.raised[1].item.is_none();
        let looks = ((self.game.player.pitch / 45.0 - 0.1).clamp(0.0, 1.0) * PI).cos() * -0.5 + 0.5;
        let place = if both {
            let place = Mat4::from_translation(Vec3::new(0.0, 0.04 - 1.2 * down - 0.5 + 0.5 * looks, -0.72 - 0.2 * arc))
                * Mat4::from_rotation_x((looks - 1.0) * 85.0_f32.to_radians());
            for side in [-1.0, 1.0] {
                let fist = place.transform_point3(Vec3::new(side * 0.36, -0.24, 0.02));
                let shoulder = Vec3::new(side * 0.55, fist.y - 0.75, 0.15);
                let along = (fist - shoulder).normalize();
                let across = along.cross(Vec3::Z).normalize();
                let turn = Mat3::from_cols(across, along, across.cross(along));
                own_arm(self, Mat4::from_translation(fist - along * 0.55) * Mat4::from_mat3(turn), paint);
            }
            place * Mat4::from_scale(Vec3::splat(0.76))
        } else {
            let side = if left { -1.0 } else { 1.0 };
            Mat4::from_translation(Vec3::new(side * (0.51 - 0.4 * quick), -0.18 - 1.2 * down + 0.2 * arc, -0.75))
                * Mat4::from_rotation_x(-quick * 0.7)
                * Mat4::from_scale(Vec3::splat(0.38))
        };
        let place =
            place * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0) / 142.0) * Mat4::from_translation(Vec3::new(-64.0, -64.0, 0.0));
        let paint = Paint { lamps: None, ..paint };
        if let Some(texture) = self.art.texture(self.atlas, "map/map_background") {
            let uv = texture.corners();
            let corners = [[-7.0, -7.0], [-7.0, 135.0], [135.0, 135.0], [135.0, -7.0]];
            self.scene.hand.quad(std::array::from_fn(|i| frost_render::Point {
                position: place.transform_point3(Vec3::new(corners[i][0], corners[i][1], 0.0)),
                uv: uv[i],
                color: paint.color,
                light: paint.light,
                ..Default::default()
            }));
        }
        self.map(id, place * Mat4::from_translation(Vec3::Z * -0.1), paint, true);
    }

    /// The bare arm, from below the right edge towards the middle of the picture. Where it rests was measured in a
    /// picture of Minecraft: with these numbers its corners are there within a pixel.
    fn empty_hand(&mut self, down: f32, arc: f32, quick: f32, paint: Paint) {
        let (rest, along) = (Vec3::new(0.734, -0.481, -1.136), Vec3::new(0.3698, 0.5399, -0.7562));
        let shift = Vec3::new(-0.45 * quick, -0.7 * down + 0.2 * arc, -0.3 * arc);
        let (shoulder, fist) = (rest - along * 0.625 + shift * 0.3, rest + shift);
        // The arm's own y goes from the shoulder to the fist.
        let along = (fist - shoulder).normalize();
        let deep = Vec3::new(-0.3345, -0.6819, -0.6505).cross(along).normalize();
        let turn = Mat3::from_cols(along.cross(deep), along, deep);
        let place = Mat4::from_translation(fist - along * 0.625) * Mat4::from_mat3(turn);
        own_arm(self, place, paint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_item_comes_up_after_the_old_one_went_down() {
        let item = |id| Item { id, count: 1, ..Item::default() };
        let mut raised = Raised::default();
        (0..5).for_each(|_| raised.tick(Some(&item(1)), 1.0));
        assert_eq!((raised.item.as_ref().unwrap().id, raised.height[1]), (1, 1.0));
        raised.tick(Some(&item(2)), 1.0);
        assert_eq!(raised.item.as_ref().unwrap().id, 1);
        (0..6).for_each(|_| raised.tick(Some(&item(2)), 1.0));
        assert_eq!((raised.item.as_ref().unwrap().id, raised.height[1]), (2, 1.0));
    }
}
