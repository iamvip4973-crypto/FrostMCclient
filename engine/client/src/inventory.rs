//! What the player carries, and the container that is open.

use frost_net::{Item, Nbt};

/// Places in the player's own window.
pub const HOTBAR: usize = 36;
pub const OFF_HAND: usize = 45;
const OWN_SLOTS: usize = 46;
/// Main part and hotbar, which every container shows at its end.
const SHARED: usize = 36;

#[derive(Debug, Default)]
pub struct Window {
    pub id: i32,
    /// In the `menu` registry.
    pub kind: i32,
    pub title: Option<Nbt>,
    /// The mount whose bags these are, and how many columns they have.
    pub mount: Option<(i32, i32)>,
    pub state: i32,
    pub slots: Vec<Option<Item>>,
    /// Progress of a furnace and the like, by key.
    pub values: Vec<i16>,
}

#[derive(Debug)]
pub struct Inventory {
    pub own: Window,
    pub open: Option<Window>,
    pub carried: Option<Item>,
}

impl Default for Inventory {
    fn default() -> Self {
        let own = Window { slots: vec![None; OWN_SLOTS], ..Window::default() };
        Self { own, open: None, carried: None }
    }
}

impl Inventory {
    fn window(&mut self, id: i32) -> Option<&mut Window> {
        if id == 0 { Some(&mut self.own) } else { self.open.as_mut().filter(|w| w.id == id) }
    }

    pub fn fill(&mut self, id: i32, state: i32, items: Vec<Option<Item>>, carried: Option<Item>) {
        let Some(window) = self.window(id) else { return };
        window.state = state;
        window.slots = items;
        if id == 0 {
            window.slots.resize(OWN_SLOTS, None);
        }
        self.carried = carried;
        self.share();
    }

    pub fn set(&mut self, id: i32, state: i32, slot: i16, item: Option<Item>) {
        if let Some(window) = self.window(id) {
            window.state = state;
            if let Some(place) = usize::try_from(slot).ok().and_then(|s| window.slots.get_mut(s)) {
                *place = item;
                self.share();
            }
        }
    }

    /// By the numbers of the player's inventory rather than those of its window.
    pub fn set_own(&mut self, slot: i32, item: Option<Item>) {
        let place = match slot {
            0..=8 => HOTBAR as i32 + slot,
            9..=35 => slot,
            // From the feet up, while the window starts with the head.
            36..=39 => 44 - slot,
            40 => OFF_HAND as i32,
            _ => return,
        };
        self.own.slots[place as usize] = item;
    }

    pub fn value(&mut self, id: i32, key: i16, value: i16) {
        if let (Some(window), Ok(key @ 0..64)) = (self.window(id), usize::try_from(key)) {
            window.values.resize(window.values.len().max(key + 1), 0);
            window.values[key] = value;
        }
    }

    /// The open container also shows the player's items, and only its numbers are sent.
    fn share(&mut self) {
        if let Some(window) = &self.open
            && let Some(start) = window.slots.len().checked_sub(SHARED)
        {
            self.own.slots[9..9 + SHARED].clone_from_slice(&window.slots[start..]);
        }
    }

    pub fn hotbar(&self, slot: usize) -> Option<&Item> {
        self.own.slots[HOTBAR + slot.min(8)].as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chest_shows_the_same_items_as_the_inventory() {
        let item = |id| Some(Item { id, count: 1, ..Item::default() });
        let mut inventory = Inventory { open: Some(Window { id: 3, ..Window::default() }), ..Inventory::default() };
        inventory.fill(3, 1, vec![None; 27 + 36], None);
        inventory.set(3, 2, 27 + 27, item(5));
        assert_eq!(inventory.hotbar(0), item(5).as_ref());
        inventory.set_own(39, item(7));
        assert_eq!(inventory.own.slots[5], item(7), "helmet");
        inventory.set(4, 2, 0, item(9));
        inventory.set(3, 2, -1, item(9));
        inventory.set(3, 2, 900, item(9));
        assert!(!inventory.open.unwrap().slots.contains(&item(9)));
    }
}
