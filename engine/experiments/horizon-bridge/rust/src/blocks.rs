//! Frost's 16-bit block ids for Horizon's block states, given out on first use.
//!
//! Horizon's own numeric ids are not in its mod API, so the experiment keys on the canonical text
//! (`minecraft:oak_stairs[facing=north,...]`).

use std::collections::HashMap;

use mod_api::{BlockState, HostBlockStates, ServerHost};

#[derive(Default)]
pub struct Blocks {
    names: Vec<String>,
    by_name: HashMap<String, u16>,
    by_state: HashMap<BlockState, u16>,
    states: HashMap<u16, BlockState>,
}

impl Blocks {
    pub fn id_of_name(&mut self, name: &str) -> u16 {
        if let Some(&id) = self.by_name.get(name) {
            return id;
        }
        let id = u16::try_from(self.names.len()).expect("more than 65,536 block states");
        self.names.push(name.to_owned());
        self.by_name.insert(name.to_owned(), id);
        id
    }

    pub fn id_of_state(&mut self, host: &dyn ServerHost, state: BlockState) -> Option<u16> {
        if let Some(&id) = self.by_state.get(&state) {
            return Some(id);
        }
        let metadata = host.block_states();
        let mut properties = String::new();
        state
            .visit_properties(&metadata, |key, value| {
                let comma = if properties.is_empty() { "" } else { "," };
                properties += &format!("{comma}{key}={value}");
            })
            .ok()?;
        let mut name = state.block().id(host).to_string();
        if !properties.is_empty() {
            name += &format!("[{properties}]");
        }
        let id = self.id_of_name(&name);
        self.by_state.insert(state, id);
        self.states.insert(id, state);
        Some(id)
    }

    pub fn name(&self, id: u16) -> Option<&str> {
        self.names.get(usize::from(id)).map(String::as_str)
    }

    /// Only for states that were read from the world: the mod can ask for what it has seen.
    pub fn state(&self, id: u16) -> Option<BlockState> {
        self.states.get(&id).copied()
    }
}
