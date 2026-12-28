//! A tiny world: one 32x32x32 region of block ids and some falling entities.
//!
//! The movement numbers are placeholders. They are not Minecraft's physics.

pub const SIZE: i32 = 32;
pub const VOLUME: usize = (SIZE * SIZE * SIZE) as usize;
pub const AIR: u16 = 0;

const GRAVITY_PER_TICK: f64 = 0.08;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetBlockError {
    OutsideWorld,
}

/// Names one entity for its whole life. A handle to a removed entity never resolves again, even
/// when its slot is reused, because the generation differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityHandle(u64);

impl EntityHandle {
    fn new(index: u32, generation: u32) -> Self {
        Self(u64::from(generation) << 32 | u64::from(index))
    }

    /// For crossing a language boundary. Any value is safe to turn back with [`Self::from_bits`]:
    /// a made-up one just does not resolve.
    pub fn to_bits(self) -> u64 {
        self.0
    }

    pub fn from_bits(bits: u64) -> Self {
        Self(bits)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entity {
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub on_ground: bool,
}

struct Slot {
    generation: u32,
    entity: Option<Entity>,
}

pub struct World {
    blocks: Box<[u16]>,
    slots: Vec<Slot>,
}

impl Default for World {
    fn default() -> Self {
        Self { blocks: vec![AIR; VOLUME].into_boxed_slice(), slots: Vec::new() }
    }
}

/// Index into [`World::blocks`], x fastest, then z, then y.
pub fn block_index([x, y, z]: [i32; 3]) -> Option<usize> {
    let inside = [x, y, z].iter().all(|c| (0..SIZE).contains(c));
    inside.then(|| ((y * SIZE + z) * SIZE + x) as usize)
}

impl World {
    pub fn blocks(&self) -> &[u16] {
        &self.blocks
    }

    pub fn block(&self, pos: [i32; 3]) -> Option<u16> {
        block_index(pos).map(|i| self.blocks[i])
    }

    pub(crate) fn set_block(&mut self, pos: [i32; 3], id: u16) -> Result<u16, SetBlockError> {
        let index = block_index(pos).ok_or(SetBlockError::OutsideWorld)?;
        Ok(std::mem::replace(&mut self.blocks[index], id))
    }

    pub fn spawn(&mut self, position: [f64; 3]) -> EntityHandle {
        let entity = Some(Entity { position, velocity: [0.0; 3], on_ground: false });
        let index = match self.slots.iter().position(|s| s.entity.is_none()) {
            Some(free) => {
                self.slots[free].generation += 1;
                self.slots[free].entity = entity;
                free
            }
            None => {
                self.slots.push(Slot { generation: 1, entity });
                self.slots.len() - 1
            }
        };
        EntityHandle::new(index as u32, self.slots[index].generation)
    }

    pub fn remove(&mut self, handle: EntityHandle) -> Option<Entity> {
        self.slot_mut(handle)?.entity.take()
    }

    pub fn entity(&self, handle: EntityHandle) -> Option<&Entity> {
        let slot = self.slots.get(handle.0 as u32 as usize)?;
        (slot.generation == (handle.0 >> 32) as u32).then_some(slot.entity.as_ref()).flatten()
    }

    pub(crate) fn entity_mut(&mut self, handle: EntityHandle) -> Option<&mut Entity> {
        self.slot_mut(handle)?.entity.as_mut()
    }

    fn slot_mut(&mut self, handle: EntityHandle) -> Option<&mut Slot> {
        self.slots.get_mut(handle.0 as u32 as usize).filter(|s| s.generation == (handle.0 >> 32) as u32)
    }

    /// Moves every entity by one tick and returns those that touched ground in it.
    pub(crate) fn step_entities(&mut self) -> Vec<EntityHandle> {
        let mut landed = Vec::new();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let Some(e) = slot.entity.as_mut() else {
                continue;
            };
            if e.on_ground {
                continue;
            }
            e.velocity[1] -= GRAVITY_PER_TICK;
            e.position[0] += e.velocity[0];
            e.position[2] += e.velocity[2];
            // Walk down block by block, so a fast fall cannot pass through a floor.
            let target = e.position[1] + e.velocity[1];
            let (x, z) = (e.position[0].floor() as i32, e.position[2].floor() as i32);
            let mut floor = e.position[1].ceil() as i32 - 1;
            let mut ground = None;
            while floor >= 0 && f64::from(floor + 1) >= target {
                let solid = block_index([x, floor, z]).is_some_and(|i| self.blocks[i] != AIR);
                if solid {
                    ground = Some(f64::from(floor + 1));
                    break;
                }
                floor -= 1;
            }
            match ground {
                Some(top) if e.velocity[1] <= 0.0 => {
                    e.position[1] = top;
                    e.velocity = [0.0; 3];
                    e.on_ground = true;
                    landed.push(EntityHandle::new(index as u32, slot.generation));
                }
                _ => e.position[1] = target,
            }
        }
        landed
    }
}
