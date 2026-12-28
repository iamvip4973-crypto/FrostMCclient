//! Keys and mouse: what they do while playing, and passing them on to an open window.

use winit::keyboard::KeyCode;

use frost_net::send;

use crate::chat::Writing;
use crate::game::{Controls, Game};
use crate::keys::{Act, Bind};
use crate::screen::{Held, Press, Screen, Wish};
use crate::settings::Settings;
use crate::ui;

/// Names for scripts.
pub const KEYS: [(&str, KeyCode); 31] = [
    ("tab", KeyCode::Tab),
    ("down", KeyCode::ArrowDown),
    ("left", KeyCode::ArrowLeft),
    ("right", KeyCode::ArrowRight),
    ("pagedown", KeyCode::PageDown),
    ("e", KeyCode::KeyE),
    ("q", KeyCode::KeyQ),
    ("f", KeyCode::KeyF),
    ("t", KeyCode::KeyT),
    ("r", KeyCode::KeyR),
    ("o", KeyCode::KeyO),
    ("k", KeyCode::KeyK),
    ("l", KeyCode::KeyL),
    ("slash", KeyCode::Slash),
    ("escape", KeyCode::Escape),
    ("enter", KeyCode::Enter),
    ("up", KeyCode::ArrowUp),
    ("backspace", KeyCode::Backspace),
    ("f1", KeyCode::F1),
    ("f2", KeyCode::F2),
    ("f5", KeyCode::F5),
    ("shift", KeyCode::ShiftLeft),
    ("control", KeyCode::ControlLeft),
    ("rightshift", KeyCode::ShiftRight),
    ("1", KeyCode::Digit1),
    ("2", KeyCode::Digit2),
    ("3", KeyCode::Digit3),
    ("v", KeyCode::KeyV),
    ("x", KeyCode::KeyX),
    ("b", KeyCode::KeyB),
    ("y", KeyCode::KeyY),
];

#[derive(Debug, Default)]
pub struct Input {
    /// In pixels of the screen.
    pub mouse: [f32; 2],
    pub held: Held,
    pub screen_size: [u32; 2],
    /// Everything that is down.
    pub down: Vec<Bind>,
    /// Attacking and using since the last tick.
    pressed: [bool; 2],
}

impl Input {
    /// The keys for one tick of the game.
    pub fn controls(&mut self, settings: &Settings) -> Controls {
        let down = |act| settings.keys.of(act).is_some_and(|b| self.down.contains(&b));
        let axis = |plus, minus| f64::from(i8::from(down(plus)) - i8::from(down(minus)));
        let [attack_pressed, use_pressed] = self.pressed;
        let controls = Controls {
            forward: axis(Act::Forward, Act::Back),
            left: axis(Act::Left, Act::Right),
            jump: down(Act::Jump),
            sneak: down(Act::Sneak),
            sprint: down(Act::Sprint),
            zoom: down(Act::Zoom),
            freelook: down(Act::Freelook),
            list: down(Act::List),
            // A tap can be over before the tick comes.
            attack: down(Act::Attack) || attack_pressed,
            attack_pressed,
            use_item: down(Act::Use) || use_pressed,
            use_pressed,
        };
        self.pressed = [false; 2];
        controls
    }

    /// For when the keyboard belongs to something else.
    pub fn release_all(&mut self) {
        self.down.clear();
        self.pressed = [false; 2];
    }

    pub fn press(&mut self, game: &mut Game, press: &Press) -> Wish {
        let scale = ui::scale(self.screen_size, game.settings.interface_scale);
        if game.has_screen() {
            return game.press(press, self.held, self.screen_size.map(|s| s as f32 / scale), self.mouse.map(|m| m / scale));
        }
        let slot = game.player.slot;
        let bind = match press {
            Press::Wheel(up) if game.zoom[1] > 1.01 && game.settings.modules.has("zoom", "wheel") => {
                game.zoom_by = (game.zoom_by * if *up > 0.0 { 1.25 } else { 0.8 }).clamp(0.2, 8.0);
                return Wish::Nothing;
            }
            Press::Wheel(up) if game.player.spectator() => {
                game.spectate_wheel(*up > 0.0);
                return Wish::Nothing;
            }
            Press::Wheel(up) => {
                game.player.slot = (slot + if *up > 0.0 { 8 } else { 1 }) % 9;
                return Wish::Nothing;
            }
            Press::Key(KeyCode::Escape) if game.spectating.is_some() => {
                game.spectating = None;
                return Wish::Nothing;
            }
            Press::Key(KeyCode::Escape) => return Wish::Menu,
            Press::Key(key) => Bind::Key(*key),
            Press::Down(button) => Bind::Mouse(*button),
            _ => return Wish::Nothing,
        };
        let acts: Vec<Act> = game.settings.keys.on(bind).collect();
        let [keeps, loads] = [Act::SaveHotbar, Act::LoadHotbar]
            .map(|act| game.player.creative() && game.settings.keys.of(act).is_some_and(|b| self.down.contains(&b)));
        for act in acts {
            match act {
                Act::Sprint if game.settings.modules.on("toggle_sprint") => game.toggles[0] ^= true,
                Act::Sneak if game.settings.modules.on("toggle_sneak") => game.toggles[1] ^= true,
                Act::Freelook if game.settings.modules.has("freelook", "toggle") => game.toggles[2] ^= true,
                Act::Modules => return Wish::Modules,
                Act::ReloadShaders | Act::SwitchShaders | Act::ShaderPacks => return Wish::Shaders(act),
                Act::Attack => self.pressed[0] = true,
                Act::Use => self.pressed[1] = true,
                Act::Pick if game.player.spectator() => game.spectate_chosen(),
                Act::Pick => game.pick_block(self.held.control),
                Act::Inventory if game.open_bags() => {}
                Act::Inventory => game.open_inventory(),
                Act::Advancements => game.screen = Screen::Advancements(Default::default()),
                Act::QuickActions => {
                    if let Some(shown) = game.extra_dialog(false) {
                        game.show_dialog(&shown, true);
                    }
                }
                Act::Chat => game.screen = Screen::Chat(Writing::default()),
                Act::Command => game.screen = Screen::Chat(Writing::new("/")),
                Act::Drop => {
                    game.send(&send::drop_item(self.held.control));
                    game.swing();
                }
                Act::Swap => game.send(&send::swap_hands()),
                Act::HideInterface => game.hide_interface ^= true,
                Act::Camera => game.camera = (game.camera + 1) % 3,
                Act::Slot(slot) if game.player.spectator() => game.spectate(slot.into()),
                Act::Slot(slot) if keeps => game.keep_hotbar(slot),
                Act::Slot(slot) if loads => game.load_hotbar(slot),
                Act::Slot(slot) => game.player.slot = slot.into(),
                _ => {}
            }
        }
        Wish::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_between_two_ticks_counts() {
        let mut input = Input { pressed: [false, true], ..Input::default() };
        let settings = Settings::default();
        assert!(input.controls(&settings).use_item);
        assert!(!input.controls(&settings).use_item);
    }
}
