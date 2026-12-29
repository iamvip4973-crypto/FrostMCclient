//! Plays from a list of orders instead of keyboard and mouse. The way to check in a real game what no unit test can.
//!
//! One order in each line: `wait <ticks>`, `keys <forward|back|left|right|jump|sneak|sprint|list|attack|use>... <ticks>`,
//! `look <yaw> <pitch>`, `slot <1-9>`, `say <text>`, `key <name>`, `type <text>`, `mouse <x> <y>` in pixels of the interface,
//! `click <left|right|middle>`, `press <button>` and `release <button>`, `wheel <up>`, `shift <on|off>`, `picture <file>`, `where`, `sounds`,
//! `enter` (waits until the player is in a world), `mods` (waits until Minecraft's client with the mods is there too).

use std::path::PathBuf;

use crate::game::Controls;
use crate::input::KEYS;
use crate::screen::Press;

#[derive(Debug, PartialEq)]
enum Order {
    Keys(Controls, u32),
    Look(f32, f32),
    Slot(usize),
    Say(String),
    Press(Vec<Press>),
    Mouse([f32; 2]),
    Shift(bool),
    Picture(PathBuf),
    Where,
    Sounds,
    Crash,
    Enter,
    Mods,
}

#[derive(Debug)]
pub struct Script {
    orders: std::vec::IntoIter<Order>,
    /// Keys that are down, and for how many ticks more.
    held: (Controls, u32),
    pub started: bool,
}

/// What the script wants besides keys.
pub enum Wish {
    Picture(PathBuf),
    Where,
    /// To go on in a world.
    Enter,
    /// To go on when the mods can be seen.
    Mods,
    /// What was played since the last time.
    Sounds,
    Crash,
    Say(String),
    Press(Vec<Press>),
    /// In pixels of the interface.
    Mouse([f32; 2]),
    Shift(bool),
    Done,
}

fn button(name: &str) -> Option<u8> {
    ["left", "right", "middle"].iter().position(|b| *b == name).map(|b| b as u8)
}

fn parse(line: &str) -> Option<Order> {
    let (order, rest) = line.split_once(' ').unwrap_or((line, ""));
    let mut words: Vec<&str> = rest.split_whitespace().collect();
    Some(match order {
        "wait" => Order::Keys(Controls::default(), rest.parse().ok()?),
        "keys" => {
            let ticks = words.pop()?.parse().ok()?;
            let mut keys = Controls::default();
            for word in words {
                match word {
                    "forward" => keys.forward = 1.0,
                    "back" => keys.forward = -1.0,
                    "left" => keys.left = 1.0,
                    "right" => keys.left = -1.0,
                    "jump" => keys.jump = true,
                    "sneak" => keys.sneak = true,
                    "sprint" => keys.sprint = true,
                    "zoom" => keys.zoom = true,
                    "freelook" => keys.freelook = true,
                    "list" => keys.list = true,
                    "attack" => (keys.attack, keys.attack_pressed) = (true, true),
                    "use" => (keys.use_item, keys.use_pressed) = (true, true),
                    _ => return None,
                }
            }
            Order::Keys(keys, ticks)
        }
        "look" => Order::Look(words.first()?.parse().ok()?, words.get(1)?.parse().ok()?),
        "slot" => Order::Slot(rest.parse::<usize>().ok()?.checked_sub(1).filter(|s| *s < 9)?),
        "say" => Order::Say(rest.to_owned()),
        // Several are held together.
        "key" => {
            let key = |name: &str| Some(Press::Key(KEYS.iter().find(|k| k.0 == name)?.1));
            Order::Press(rest.split(' ').map(key).collect::<Option<_>>()?)
        }
        "type" => Order::Press(vec![Press::Text(rest.to_owned())]),
        "wheel" => Order::Press(vec![Press::Wheel(rest.parse().ok()?)]),
        "click" => Order::Press(vec![Press::Down(button(rest)?), Press::Up(button(rest)?)]),
        "press" => Order::Press(vec![Press::Down(button(rest)?)]),
        "release" => Order::Press(vec![Press::Up(button(rest)?)]),
        "mouse" => Order::Mouse([words.first()?.parse().ok()?, words.get(1)?.parse().ok()?]),
        "shift" => Order::Shift(rest == "on"),
        "picture" => Order::Picture(rest.into()),
        "where" => Order::Where,
        "sounds" => Order::Sounds,
        "crash" => Order::Crash,
        "enter" => Order::Enter,
        "mods" => Order::Mods,
        _ => return None,
    })
}

impl Script {
    pub fn new(text: &str) -> Result<Self, String> {
        let lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
        let orders = lines.map(|l| parse(l).ok_or_else(|| format!("not an order: {l}"))).collect::<Result<Vec<_>, _>>()?;
        Ok(Self { orders: orders.into_iter(), held: (Controls::default(), 0), started: false })
    }

    /// The keys for the next tick. Ends early for a wish, which has to be fulfilled before asking again.
    pub fn tick(&mut self, look: &mut [f32; 2], slot: &mut usize) -> Result<Controls, Wish> {
        self.started = true;
        loop {
            if self.held.1 > 0 {
                self.held.1 -= 1;
                let keys = self.held.0.clone();
                (self.held.0.attack_pressed, self.held.0.use_pressed) = (false, false);
                return Ok(keys);
            }
            match self.orders.next().ok_or(Wish::Done)? {
                Order::Keys(keys, ticks) => self.held = (keys, ticks),
                Order::Look(yaw, pitch) => *look = [yaw, pitch],
                Order::Slot(new) => *slot = new,
                Order::Say(text) => return Err(Wish::Say(text)),
                Order::Press(presses) => return Err(Wish::Press(presses)),
                Order::Mouse(place) => return Err(Wish::Mouse(place)),
                Order::Shift(down) => return Err(Wish::Shift(down)),
                Order::Picture(file) => return Err(Wish::Picture(file)),
                Order::Sounds => return Err(Wish::Sounds),
                Order::Crash => return Err(Wish::Crash),
                Order::Enter => return Err(Wish::Enter),
                Order::Mods => return Err(Wish::Mods),
                Order::Where => return Err(Wish::Where),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_become_keys_for_as_long_as_they_say() {
        let mut script = Script::new("# comment\nlook 90 10\nkeys forward attack 2\nslot 3\nwait 1").unwrap();
        let (mut look, mut slot) = ([0.0; 2], 0);
        let ticks: Vec<_> = std::iter::from_fn(|| script.tick(&mut look, &mut slot).ok()).collect();
        assert_eq!((look, slot, ticks.len()), ([90.0, 10.0], 2, 3));
        assert!(ticks[0].attack_pressed && ticks[1].attack && !ticks[1].attack_pressed && !ticks[2].attack);
        assert!(Script::new("dance 3").is_err());
    }
}
