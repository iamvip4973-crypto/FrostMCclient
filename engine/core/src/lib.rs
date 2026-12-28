//! N0 proof of concept: the authoritative game state and its loop, with no JVM and no dependencies.
//!
//! Everything outside the engine asks for a change with [`Engine::submit`] and learns about changes
//! from [`Engine::take_events`]. Only [`Engine::tick`] mutates the world.

pub mod clock;
pub mod hooks;
pub mod world;

use hooks::Hooks;
use world::{EntityHandle, SetBlockError, World};

pub const TICKS_PER_SECOND: u32 = 20;

/// A requested change. Applied at the start of the next tick, in submission order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    SetBlock { pos: [i32; 3], id: u16 },
    Push { entity: EntityHandle, velocity: [f64; 3] },
}

/// Something that did happen during a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    BlockChanged { pos: [i32; 3], old: u16, new: u16 },
    EntityLanded { entity: EntityHandle },
}

/// The arguments of the operation that changes a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetBlock {
    pub pos: [i32; 3],
    pub id: u16,
}

/// What came out of it: the block that was there, or none if nothing was changed.
pub type WasBlock = Result<Option<u16>, SetBlockError>;

#[derive(Default)]
pub struct Engine {
    /// Who takes part in every change of a block.
    pub on_set_block: Hooks<SetBlock, WasBlock>,
    pub world: World,
    tick: u64,
    commands: Vec<Command>,
    events: Vec<Event>,
    rejected: u64,
}

impl Engine {
    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    /// Commands that named a dead entity or a position outside the world.
    pub fn rejected_commands(&self) -> u64 {
        self.rejected
    }

    pub fn submit(&mut self, command: Command) {
        self.commands.push(command);
    }

    pub fn tick(&mut self) {
        for command in std::mem::take(&mut self.commands) {
            match command {
                Command::SetBlock { pos, id } => {
                    let (world, events) = (&mut self.world, &mut self.events);
                    let result = self.on_set_block.call(&mut SetBlock { pos, id }, |SetBlock { pos, id }| {
                        let old = world.set_block(*pos, *id)?;
                        if old != *id {
                            events.push(Event::BlockChanged { pos: *pos, old, new: *id });
                        }
                        Ok(Some(old))
                    });
                    self.rejected += u64::from(result.is_err());
                }
                Command::Push { entity, velocity } => match self.world.entity_mut(entity) {
                    Some(e) => {
                        for (v, add) in e.velocity.iter_mut().zip(velocity) {
                            *v += add;
                        }
                        e.on_ground = false;
                    }
                    None => self.rejected += 1,
                },
            }
        }
        for entity in self.world.step_entities() {
            self.events.push(Event::EntityLanded { entity });
        }
        self.tick += 1;
    }

    /// The changes of blocks that the next tick will make, for those who may change them before it.
    pub fn waiting_blocks(&mut self) -> impl Iterator<Item = &mut Command> {
        self.commands.iter_mut().filter(|c| matches!(c, Command::SetBlock { .. }))
    }

    /// Takes away the waiting changes of blocks for which this says no.
    pub fn keep_waiting_blocks(&mut self, mut keep: impl FnMut([i32; 3], u16) -> bool) {
        self.commands.retain(|c| !matches!(c, Command::SetBlock { pos, id } if !keep(*pos, *id)));
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_take_part_in_changes_of_blocks() {
        let mut engine = Engine::default();
        engine.on_set_block.before("protected", 10, |change| (change.pos[1] == 0).then_some(Ok(None)));
        engine.on_set_block.before("gold", 0, |change| {
            change.id = if change.id == 5 { 6 } else { change.id };
            None
        });
        for y in [0, 1] {
            engine.submit(Command::SetBlock { pos: [1, y, 1], id: 5 });
        }
        engine.submit(Command::SetBlock { pos: [99, 1, 1], id: 5 });
        engine.tick();
        assert_eq!([0, 1].map(|y| engine.world.block([1, y, 1])), [Some(0), Some(6)]);
        assert_eq!(engine.take_events(), [Event::BlockChanged { pos: [1, 1, 1], old: 0, new: 6 }]);
        assert_eq!(engine.rejected_commands(), 1);
    }
}
