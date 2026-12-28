//! Boxes against boxes.

use frost_world::{Aabb, Fluid};
use glam::DVec3;

use crate::{World, cells};

/// What striders walk on.
const CRUST: Aabb = [0.0, 0.0, 0.0, 1.0, 0.5, 1.0];

pub fn shifted(area: Aabb, by: DVec3) -> Aabb {
    std::array::from_fn(|i| area[i] + by[i % 3])
}

/// Everything solid that overlaps an area. What is not loaded is not solid, but nobody may walk there anyway.
pub fn boxes(world: &World, area: Aabb) -> Vec<Aabb> {
    let touches = |solid: &Aabb| (0..3).all(|i| solid[i] < area[i + 3] && solid[i + 3] > area[i]);
    let mut found: Vec<Aabb> = world.moving.iter().copied().filter(touches).collect();
    // Fences reach half a block into the block above them.
    let reach = [area[0], area[1] - 0.5, area[2], area[3], area[4], area[5]];
    for [x, y, z] in cells(reach) {
        let Some(state) = world.map.block([x, y, z]) else { continue };
        let lava =
            world.on_lava && world.table.state(state).fluid == Fluid::Lava && world.state([x, y + 1, z]).fluid != Fluid::Lava;
        for shape in world.table.collision(state).iter().chain(lava.then_some(&CRUST)) {
            let solid = shifted(*shape, DVec3::new(x.into(), y.into(), z.into()));
            if touches(&solid) {
                found.push(solid);
            }
        }
    }
    found
}

/// Farther than anything moves in one tick. Servers can ask for any speed, and every block on the way is looked at.
const FARTHEST: f64 = 64.0;

/// How far an area can move: up and down first, then along the longer way, then the shorter one.
pub fn sweep(world: &World, mut area: Aabb, wanted: DVec3) -> DVec3 {
    let wanted = wanted.clamp(DVec3::splat(-FARTHEST), DVec3::splat(FARTHEST));
    let around: Aabb =
        std::array::from_fn(|i| if i < 3 { area[i] + wanted[i].min(0.0) } else { area[i] + wanted[i - 3].max(0.0) });
    let solids = boxes(world, around);
    let mut moved = DVec3::ZERO;
    let axes = if wanted.x.abs() < wanted.z.abs() { [1, 2, 0] } else { [1, 0, 2] };
    for axis in axes {
        let mut step = wanted[axis];
        for solid in &solids {
            let beside = (0..3).any(|i| i != axis && (solid[i] >= area[i + 3] - 1e-7 || solid[i + 3] <= area[i] + 1e-7));
            if beside {
                continue;
            }
            if step > 0.0 && solid[axis] >= area[axis + 3] - 1e-7 {
                step = step.min(solid[axis] - area[axis + 3]);
            } else if step < 0.0 && solid[axis + 3] <= area[axis] + 1e-7 {
                step = step.max(solid[axis + 3] - area[axis]);
            }
        }
        if step.abs() < 1e-7 {
            step = 0.0;
        }
        moved[axis] = step;
        area[axis] += step;
        area[axis + 3] += step;
    }
    moved
}
