//! Where things are that the player looks for: needles of compasses, clocks, and the bar that shows other players.

use std::collections::HashMap;

use frost_net::{Item, Nbt, WayPlace, Waypoint};
use glam::{DVec3, Vec4};

use crate::entities::turn;
use crate::game::Game;
use crate::ui::Ui;

/// How far to each side of the middle the bar shows something, in degrees.
const SEEN: f32 = 60.0;

/// What compasses and clocks need to know for a frame.
#[derive(Clone, Debug, Default)]
pub struct Needles {
    pub dimension: String,
    eyes: DVec3,
    yaw: f32,
    spawn: Option<[i32; 3]>,
    death: Option<[i32; 3]>,
    /// Time of day from noon, 0 to 1.
    pub time: f32,
    /// What a needle shows that has nothing to point at.
    pub lost: f32,
}

impl Needles {
    /// 0 to 1 clockwise from straight ahead.
    // shortcut: needles do not swing, and those of compasses in frames and on the ground point as the player's would.
    pub fn compass(&self, target: &str, item: &Item) -> f32 {
        let lodestone = || {
            let place = item.component("lodestone_tracker")?.list().first()?.list();
            let [dimension, pos] = place else { return None };
            let at: Vec<_> = pos.list().iter().filter_map(Nbt::int).map(|v| v as i32).collect();
            at.try_into().ok().filter(|_| dimension.str() == Some(&self.dimension))
        };
        let to = match target {
            "spawn" => self.spawn,
            "recovery" => self.death,
            "lodestone" => lodestone(),
            _ => None,
        };
        to.map_or(self.lost, |to| toward(self.eyes, middle(to), self.yaw).rem_euclid(360.0) / 360.0)
    }
}

fn middle(block: [i32; 3]) -> DVec3 {
    glam::IVec3::from_array(block).as_dvec3() + 0.5
}

/// Degrees to turn clockwise from `yaw` to look at `to`.
fn toward(from: DVec3, to: DVec3, yaw: f32) -> f32 {
    let way = to - from;
    turn(yaw, (-way.x).atan2(way.z).to_degrees() as f32)
}

#[derive(Debug, Default)]
pub struct Ways {
    /// Where new players begin, with its dimension.
    pub spawn: Option<(String, [i32; 3])>,
    points: HashMap<Vec<u8>, Waypoint>,
}

impl Ways {
    pub fn change(&mut self, id: Vec<u8>, point: Option<Waypoint>) {
        match point {
            Some(point) => drop(self.points.insert(id, point)),
            None => drop(self.points.remove(&id)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}

impl Game {
    pub fn needles(&self, partial: f32) -> Needles {
        let eyes = self.eyes(partial);
        let here = |place: &Option<(String, [i32; 3])>| place.as_ref().filter(|p| p.0 == self.spawn.dimension).map(|p| p.1);
        let time = (self.ticks as f32 + partial) / 20.0;
        Needles {
            dimension: self.spawn.dimension.clone(),
            eyes,
            yaw: self.turned(partial)[0],
            spawn: here(&self.ways.spawn),
            death: here(&self.spawn.death),
            time: (self.visual("visual/sun_angle", eyes, Vec4::ZERO, partial).x / 360.0).rem_euclid(1.0),
            lost: (time * 0.13 + 0.3 * (time * 0.9).sin()).rem_euclid(1.0),
        }
    }

    /// The bar with the directions of other players. It takes the place of the experience.
    pub fn draw_ways(&self, ui: &mut Ui, middle_of_screen: f32, height: f32) {
        ui.sprite("hud/locator_bar_background", [middle_of_screen - 91.0, height - 29.0, 182.0, 5.0]);
        let (eyes, [yaw, _]) = (self.eyes(1.0), self.turned(1.0));
        let mut shown: Vec<_> = self
            .ways
            .points
            .iter()
            .filter_map(|(id, point)| {
                // One that is near is known better than the server says.
                let near = self.crowd.all.values().find(|e| e.uuid[..] == id[..]).map(|e| e.place(1.0));
                let at = near.or(match point.place {
                    WayPlace::At(at) => Some(middle(at)),
                    WayPlace::Chunk([x, z]) => Some(DVec3::new(f64::from(x) * 16.0 + 8.0, eyes.y, f64::from(z) * 16.0 + 8.0)),
                    WayPlace::Angle(_) | WayPlace::Unknown => None,
                });
                let (angle, distance) = match (at, point.place) {
                    (Some(at), _) => (toward(eyes, at, yaw), at.distance(eyes) as f32),
                    (None, WayPlace::Angle(angle)) => (turn(yaw, angle.to_degrees()), f32::INFINITY),
                    _ => return None,
                };
                Some((id, point, angle, distance, at.map_or(0.0, |at| (at.y - eyes.y) as f32)))
            })
            .collect();
        // The nearest in front.
        shown.sort_by(|a, b| b.3.total_cmp(&a.3));
        for (id, point, angle, distance, above) in shown {
            if angle.abs() > SEEN {
                continue;
            }
            let x = (middle_of_screen - 4.5 + angle / SEEN * 86.0).floor();
            let [r, g, b] = point.color.unwrap_or_else(|| own_color(id));
            // shortcut: Minecraft's two styles. Those of resource packs need their files read here.
            let picture = if point.style == "minecraft:bowtie" && distance < 64.0 {
                "bowtie".into()
            } else {
                format!("default_{}", size(distance))
            };
            ui.tinted_sprite(&format!("hud/locator_bar_dot/{picture}"), [x, height - 31.0, 9.0, 9.0], [r, g, b, 255]);
            // Too high or low to be seen while looking straight ahead.
            if above.abs() > distance * 0.7 && distance.is_finite() {
                let (name, y) = if above > 0.0 { ("up", height - 36.0) } else { ("down", height - 22.0) };
                ui.image(&format!("gui/sprites/hud/locator_bar_arrow_{name}"), [x + 1.0, y], [0.0, 0.0, 7.0, 5.0]);
            }
        }
    }
}

/// Which of the four dots, from large to small.
fn size(distance: f32) -> usize {
    match distance {
        ..128.0 => 0,
        128.0..230.0 => 1,
        230.0..332.0 => 2,
        _ => 3,
    }
}

/// A bright colour that belongs to an id.
fn own_color(id: &[u8]) -> [u8; 3] {
    let hue = id.iter().fold(7_u32, |sum, b| sum.wrapping_mul(31).wrapping_add((*b).into())) % 360;
    [0.0, 240.0, 120.0].map(|shift| {
        let part = ((hue as f32 + shift) % 360.0 / 60.0 - 3.0).abs() - 1.0;
        (110.0 + 120.0 * part.clamp(0.0, 1.0)) as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_needle_points_to_its_place() {
        // Yaw 0 looks along +z, 90 along -x.
        let needles = Needles { spawn: Some([0, 0, 100]), eyes: DVec3::splat(0.5), ..Needles::default() };
        assert_eq!(needles.compass("spawn", &Item::default()), 0.0);
        let needles = Needles { yaw: 90.0, ..needles };
        assert!((needles.compass("spawn", &Item::default()) - 0.75).abs() < 1e-4);
        let nowhere = Needles { lost: 0.3, ..needles };
        assert_eq!(nowhere.compass("recovery", &Item::default()), 0.3);
        assert_eq!(nowhere.compass("lodestone", &Item::default()), 0.3);
    }
}
