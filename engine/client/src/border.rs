//! The border of the world: a wall that is seen when it is near and that nobody walks through.

use frost_net::Border as Change;
use frost_render::{BRIGHT, NO_FOG, Point};
use glam::{DVec3, Vec3};

use crate::bodies::Stage;

#[derive(Debug)]
pub struct Border {
    center: [f64; 2],
    /// Widths at the start and the end of a move, how long it takes and how long it has.
    from: f64,
    to: f64,
    ticks: i64,
    done: i64,
    pub warning_blocks: i32,
    pub warning_time: i32,
}

impl Default for Border {
    fn default() -> Self {
        let far = 5.999_996_8e7;
        Self { center: [0.0; 2], from: far, to: far, ticks: 0, done: 0, warning_blocks: 5, warning_time: 300 }
    }
}

impl Border {
    pub fn change(&mut self, change: Change) {
        match change {
            Change::Center(center) => self.center = center,
            Change::Size(size) => (self.from, self.to, self.ticks) = (size, size, 0),
            Change::Moves { from, to, ticks } => (self.from, self.to, self.ticks, self.done) = (from, to, ticks, 0),
            Change::WarningTime(time) => self.warning_time = time,
            Change::WarningBlocks(blocks) => self.warning_blocks = blocks,
            Change::All { center, from, to, ticks, blocks, time } => {
                *self = Self { center, from, to, ticks, done: 0, warning_blocks: blocks, warning_time: time };
            }
        }
    }

    pub fn tick(&mut self) {
        self.done = (self.done + 1).min(self.ticks);
    }

    pub fn size(&self) -> f64 {
        if self.ticks <= 0 { self.to } else { self.from + (self.to - self.from) * self.done as f64 / self.ticks as f64 }
    }

    /// West, north, east and south.
    fn sides(&self) -> [f64; 4] {
        let half = self.size() / 2.0;
        [self.center[0] - half, self.center[1] - half, self.center[0] + half, self.center[1] + half]
    }

    /// How far it is to the next wall. Negative outside.
    pub fn distance(&self, at: DVec3) -> f64 {
        let [west, north, east, south] = self.sides();
        (at.x - west).min(east - at.x).min(at.z - north).min(south - at.z)
    }

    /// Holds back who was inside. `half` is half the width of the body.
    pub fn hold(&self, before: DVec3, at: &mut DVec3, half: f64) -> [bool; 2] {
        let [west, north, east, south] = self.sides();
        if self.distance(before) < 0.0 {
            return [false; 2];
        }
        let wanted = *at;
        at.x = at.x.max((west + half).min(before.x)).min((east - half).max(before.x));
        at.z = at.z.max((north + half).min(before.z)).min((south - half).max(before.z));
        [wanted.x != at.x, wanted.z != at.z]
    }

    /// How red the edge of the screen is, 0 to 1.
    pub fn warning(&self, at: DVec3) -> f32 {
        let speed = if self.ticks > self.done { (self.from - self.to).max(0.0) / self.ticks as f64 } else { 0.0 };
        let soon = (speed * f64::from(self.warning_time)).min((self.to - self.size()).abs());
        let near = f64::from(self.warning_blocks).max(soon);
        if near <= 0.0 { 0.0 } else { (1.0 - self.distance(at) / near).clamp(0.0, 1.0) as f32 }
    }
}

impl Stage<'_> {
    pub fn border(&mut self, view: f64) {
        let border = &self.game.border;
        let view = view.min(128.0);
        let distance = border.distance(self.eyes);
        if distance > view {
            return;
        }
        let Some(texture) = self.art.texture(self.atlas, "misc/forcefield") else { return };
        let strength = (1.0 - (distance / view).max(0.0)).powi(4).clamp(0.0, 1.0);
        let moves = border.ticks > border.done && border.from != border.to;
        let color: [u8; 3] = match (moves, border.to < border.from) {
            (false, _) => [32, 160, 255],
            (true, true) => [255, 48, 48],
            (true, false) => [64, 255, 128],
        };
        let color = [color[0], color[1], color[2], (strength * 255.0) as u8];
        let [west, north, east, south] = border.sides();
        let shift = f64::from((self.game.ticks % 60) as f32 + self.partial) / 60.0;
        // One picture covers two blocks. Squares of that size keep the picture inside its place in the atlas.
        let step = 2.0;
        let mut wall = |fixed: f64, along_x: bool, from: f64, to: f64| {
            let own = if along_x { self.eyes.z } else { self.eyes.x };
            if (fixed - own).abs() > view {
                return;
            }
            let (middle, high) = (if along_x { self.eyes.x } else { self.eyes.z }, self.eyes.y);
            let reach = 32.0_f64.min(view);
            let mut a = ((middle - reach) / step).floor() * step;
            while a < middle + reach {
                let (start, end) = (a.max(from), (a + step).min(to));
                let mut y = ((high - reach) / step).floor() * step + shift * step - step;
                while start < end && y < high + reach {
                    let corner = |along: f64, y: f64| {
                        let at = if along_x { DVec3::new(along, y, fixed) } else { DVec3::new(fixed, y, along) };
                        (at - self.eyes).as_vec3()
                    };
                    let u = |along: f64| texture.x + ((along - a) / step) as f32 * texture.width;
                    let (top, bottom) = (texture.y, texture.y + texture.height);
                    let points: [(Vec3, [f32; 2]); 4] = [
                        (corner(start, y + step), [u(start), top]),
                        (corner(start, y), [u(start), bottom]),
                        (corner(end, y), [u(end), bottom]),
                        (corner(end, y + step), [u(end), top]),
                    ];
                    self.scene.translucent.quad(points.map(|(position, uv)| Point {
                        position,
                        uv,
                        color,
                        flags: BRIGHT | NO_FOG,
                        ..Point::default()
                    }));
                    y += step;
                }
                a += step;
            }
        };
        wall(north, true, west, east);
        wall(south, true, west, east);
        wall(west, false, north, south);
        wall(east, false, north, south);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_border_shrinks_and_holds() {
        let mut border = Border::default();
        border.change(Change::Moves { from: 100.0, to: 50.0, ticks: 10 });
        (0..5).for_each(|_| border.tick());
        assert_eq!(border.size(), 75.0);
        let before = DVec3::new(37.0, 0.0, 0.0);
        let mut at = DVec3::new(38.0, 0.0, 3.0);
        assert_eq!(border.hold(before, &mut at, 0.3), [true, false]);
        assert_eq!((at.x, at.z), (37.2, 3.0));
        // Who is outside may walk.
        let mut at = DVec3::new(41.0, 0.0, 0.0);
        assert_eq!(border.hold(DVec3::new(40.0, 0.0, 0.0), &mut at, 0.3), [false; 2]);
    }
}
