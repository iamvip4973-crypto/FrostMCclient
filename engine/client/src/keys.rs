//! Which key or mouse button does what.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Bind {
    Key(KeyCode),
    /// 0 is left, 1 right, 2 the middle, then the ones at the side.
    Mouse(u8),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Act {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    Sneak,
    Sprint,
    Attack,
    Use,
    Pick,
    Drop,
    Swap,
    Inventory,
    Chat,
    Command,
    List,
    Camera,
    HideInterface,
    Advancements,
    QuickActions,
    SaveHotbar,
    LoadHotbar,
    Fullscreen,
    Screenshot,
    Zoom,
    Freelook,
    Modules,
    ReloadShaders,
    SwitchShaders,
    ShaderPacks,
    /// A place of the hotbar.
    Slot(u8),
}

/// The id is what the file keeps: never change one.
pub const ACTS: [(Act, &str, &str, Bind); 39] = [
    (Act::Forward, "forward", "Walk forward", Bind::Key(KeyCode::KeyW)),
    (Act::Back, "back", "Walk backward", Bind::Key(KeyCode::KeyS)),
    (Act::Left, "left", "Walk left", Bind::Key(KeyCode::KeyA)),
    (Act::Right, "right", "Walk right", Bind::Key(KeyCode::KeyD)),
    (Act::Jump, "jump", "Jump", Bind::Key(KeyCode::Space)),
    (Act::Sneak, "sneak", "Sneak", Bind::Key(KeyCode::ShiftLeft)),
    (Act::Sprint, "sprint", "Sprint", Bind::Key(KeyCode::ControlLeft)),
    (Act::Attack, "attack", "Attack and mine", Bind::Mouse(0)),
    (Act::Use, "use", "Use and place", Bind::Mouse(1)),
    (Act::Pick, "pick", "Pick block", Bind::Mouse(2)),
    (Act::Drop, "drop", "Drop item", Bind::Key(KeyCode::KeyQ)),
    (Act::Swap, "swap", "Swap hands", Bind::Key(KeyCode::KeyF)),
    (Act::Inventory, "inventory", "Inventory", Bind::Key(KeyCode::KeyE)),
    (Act::Chat, "chat", "Chat", Bind::Key(KeyCode::KeyT)),
    (Act::Command, "command", "Command", Bind::Key(KeyCode::Slash)),
    (Act::List, "list", "Player list", Bind::Key(KeyCode::Tab)),
    (Act::Advancements, "advancements", "Advancements", Bind::Key(KeyCode::KeyL)),
    (Act::QuickActions, "quick_actions", "Quick actions of the server", Bind::Key(KeyCode::KeyG)),
    (Act::SaveHotbar, "save_hotbar", "Save hotbar, with a number", Bind::Key(KeyCode::KeyV)),
    (Act::LoadHotbar, "load_hotbar", "Load hotbar, with a number", Bind::Key(KeyCode::KeyX)),
    (Act::Camera, "camera", "Change camera", Bind::Key(KeyCode::F5)),
    (Act::HideInterface, "hide_interface", "Hide interface", Bind::Key(KeyCode::F1)),
    (Act::Screenshot, "screenshot", "Screenshot", Bind::Key(KeyCode::F2)),
    (Act::Fullscreen, "fullscreen", "Full screen", Bind::Key(KeyCode::F11)),
    (Act::Zoom, "zoom", "Zoom", Bind::Key(KeyCode::KeyC)),
    (Act::Freelook, "freelook", "Freelook", Bind::Key(KeyCode::AltLeft)),
    (Act::Modules, "modules", "Modules", Bind::Key(KeyCode::ShiftRight)),
    // The same keys as in Iris.
    (Act::ReloadShaders, "reload_shaders", "Reload shaders", Bind::Key(KeyCode::KeyR)),
    (Act::SwitchShaders, "switch_shaders", "Shaders on or off", Bind::Key(KeyCode::KeyK)),
    (Act::ShaderPacks, "shader_packs", "Shader packs and their settings", Bind::Key(KeyCode::KeyO)),
    (Act::Slot(0), "slot_1", "Hotbar 1", Bind::Key(KeyCode::Digit1)),
    (Act::Slot(1), "slot_2", "Hotbar 2", Bind::Key(KeyCode::Digit2)),
    (Act::Slot(2), "slot_3", "Hotbar 3", Bind::Key(KeyCode::Digit3)),
    (Act::Slot(3), "slot_4", "Hotbar 4", Bind::Key(KeyCode::Digit4)),
    (Act::Slot(4), "slot_5", "Hotbar 5", Bind::Key(KeyCode::Digit5)),
    (Act::Slot(5), "slot_6", "Hotbar 6", Bind::Key(KeyCode::Digit6)),
    (Act::Slot(6), "slot_7", "Hotbar 7", Bind::Key(KeyCode::Digit7)),
    (Act::Slot(7), "slot_8", "Hotbar 8", Bind::Key(KeyCode::Digit8)),
    (Act::Slot(8), "slot_9", "Hotbar 9", Bind::Key(KeyCode::Digit9)),
];

/// Only what differs from [`ACTS`]. `None` is on no key.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Keys(BTreeMap<String, Option<Bind>>);

impl Keys {
    pub fn of(&self, act: Act) -> Option<Bind> {
        let (_, id, _, usual) = ACTS.iter().find(|a| a.0 == act)?;
        self.0.get(*id).copied().unwrap_or(Some(*usual))
    }

    pub fn set(&mut self, act: Act, bind: Option<Bind>) {
        let Some((_, id, _, usual)) = ACTS.iter().find(|a| a.0 == act) else { return };
        if bind == Some(*usual) {
            self.0.remove(*id);
        } else {
            self.0.insert((*id).to_owned(), bind);
        }
    }

    /// Everything on this key. More than one thing may be.
    pub fn on(&self, bind: Bind) -> impl Iterator<Item = Act> {
        ACTS.iter().map(|a| a.0).filter(move |a| self.of(*a) == Some(bind))
    }

    pub fn is(&self, key: KeyCode, act: Act) -> bool {
        self.of(act) == Some(Bind::Key(key))
    }

    pub fn reset(&mut self) {
        self.0.clear();
    }
}

/// For the player to read.
pub fn name(bind: Option<Bind>) -> String {
    match bind {
        None => "None".into(),
        Some(Bind::Mouse(0)) => "Left button".into(),
        Some(Bind::Mouse(1)) => "Right button".into(),
        Some(Bind::Mouse(2)) => "Middle button".into(),
        Some(Bind::Mouse(n)) => format!("Button {}", n + 1),
        Some(Bind::Key(key)) => {
            let name = format!("{key:?}");
            let short = name.strip_prefix("Key").or(name.strip_prefix("Digit")).or(name.strip_prefix("Arrow"));
            let name = short.unwrap_or(&name);
            for side in ["Left", "Right"] {
                if let Some(key) = name.strip_suffix(side).filter(|k| !k.is_empty()) {
                    return format!("{side} {}", key.to_lowercase());
                }
            }
            name.to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_can_be_moved_taken_away_and_reset() {
        let mut keys = Keys::default();
        assert_eq!(keys.of(Act::Drop), Some(Bind::Key(KeyCode::KeyQ)));
        keys.set(Act::Drop, Some(Bind::Key(KeyCode::KeyF)));
        assert_eq!(keys.on(Bind::Key(KeyCode::KeyF)).collect::<Vec<_>>(), [Act::Drop, Act::Swap]);
        keys.set(Act::Swap, None);
        let text = serde_json::to_string(&keys).unwrap();
        assert_eq!(text, r#"{"drop":{"Key":"KeyF"},"swap":null}"#);
        assert_eq!(serde_json::from_str::<Keys>(&text).unwrap(), keys);
        keys.set(Act::Drop, Some(Bind::Key(KeyCode::KeyQ)));
        keys.set(Act::Swap, Some(Bind::Key(KeyCode::KeyF)));
        assert_eq!(keys, Keys::default());
        assert_eq!(name(Some(Bind::Key(KeyCode::ShiftLeft))), "Left shift");
        assert_eq!(name(Some(Bind::Key(KeyCode::ArrowLeft))), "Left");
    }

    #[test]
    fn every_act_has_its_own_id_and_key() {
        for (i, a) in ACTS.iter().enumerate() {
            assert!(ACTS[..i].iter().all(|b| a.0 != b.0 && a.1 != b.1 && a.3 != b.3), "{}", a.1);
        }
    }
}
