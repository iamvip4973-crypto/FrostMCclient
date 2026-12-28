//! The player's list of servers and what each one says about itself.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use frost_assets::Image;
use frost_net::Nbt;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::text::{Span, Words};

pub const FILE: &str = "servers.json";
const PORT: u16 = 25565;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Server {
    pub name: String,
    pub address: String,
    /// Whether its resource packs are used. `None` to ask.
    pub packs: Option<bool>,
    /// The rules of the server that the player has agreed to.
    pub rules: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Servers {
    pub list: Vec<Server>,
    /// Address of the server that was joined last.
    pub last: Option<String>,
    /// The world on this computer, if one was played after that.
    pub last_world: Option<String>,
}

pub enum State {
    Asking,
    Here(Answer),
    Away(String),
}

pub struct Answer {
    pub text: Vec<Span>,
    /// Those who play, and how many can.
    pub players: Option<[i64; 2]>,
    pub version: String,
    pub protocol: i64,
    pub ping: u128,
    pub picture: Option<Image>,
}

/// Host and port of `host`, `host:port`, `1.2.3.4:port` or `[::1]:port`.
pub fn split(address: &str) -> Option<(String, u16)> {
    let address = address.trim();
    let (host, port) = match address.strip_prefix('[') {
        Some(rest) => {
            let (host, port) = rest.split_once(']')?;
            (host, port.strip_prefix(':'))
        }
        None => match address.split_once(':') {
            Some((host, port)) if !port.contains(':') => (host, Some(port)),
            _ => (address, None),
        },
    };
    let port = port.map_or(Some(PORT), |p| p.parse().ok().filter(|p| *p > 0))?;
    let good = !host.is_empty() && host.len() <= 253 && host.chars().all(|c| c.is_alphanumeric() || "-._:".contains(c));
    good.then(|| (host.to_owned(), port))
}

/// Text from servers comes as JSON before joining and as NBT afterwards.
pub fn nbt(json: &Value) -> Nbt {
    match json {
        Value::Null => Nbt::End,
        Value::Bool(b) => Nbt::Int((*b).into()),
        Value::Number(n) => n.as_i64().map_or_else(|| Nbt::Float(n.as_f64().unwrap_or(0.0)), Nbt::Int),
        Value::String(s) => Nbt::String(s.clone()),
        Value::Array(list) => Nbt::List(list.iter().map(nbt).collect()),
        Value::Object(map) => Nbt::Compound(map.iter().map(|(k, v)| (k.clone(), nbt(v))).collect()),
    }
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0_u32, 0);
    for letter in text.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

/// A server's picture is 64 by 64. Anything else could be made to fill the memory.
fn picture(json: &Value) -> Option<Image> {
    let png = base64(json.as_str()?.strip_prefix("data:image/png;base64,")?)?;
    let size = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
    ([size(16)?, size(20)?] == [64, 64]).then(|| Image::decode(&png)).flatten()
}

fn read(status: &frost_net::Status, words: &Words) -> Result<Answer, String> {
    let json: Value = serde_json::from_str(&status.json).map_err(|_| "The answer makes no sense".to_owned())?;
    let players = &json["players"];
    Ok(Answer {
        text: words.spans(&nbt(&json["description"])),
        players: players["online"].as_i64().zip(players["max"].as_i64()).map(|(now, most)| [now, most]),
        version: json["version"]["name"].as_str().unwrap_or_default().chars().take(40).collect(),
        protocol: json["version"]["protocol"].as_i64().unwrap_or(0),
        ping: status.ping.as_millis(),
        picture: picture(&json["favicon"]),
    })
}

type Report = (String, Result<frost_net::Status, String>);

/// Asks servers how they are, each on a thread of its own.
pub struct Asker {
    pub states: HashMap<String, State>,
    reports: (Sender<Report>, Receiver<Report>),
}

impl Default for Asker {
    fn default() -> Self {
        Self { states: HashMap::new(), reports: channel() }
    }
}

impl Asker {
    pub fn ask(&mut self, address: &str) {
        if matches!(self.states.get(address), Some(State::Asking)) {
            return;
        }
        let Some((host, port)) = split(address) else {
            self.states.insert(address.to_owned(), State::Away("Not an address".into()));
            return;
        };
        self.states.insert(address.to_owned(), State::Asking);
        let (sender, address) = (self.reports.0.clone(), address.to_owned());
        std::thread::spawn(move || {
            let (host, port) = find((host, port));
            let answer = frost_net::status(&host, port).map_err(|e| match e.kind() {
                std::io::ErrorKind::ConnectionRefused => "No server there".to_owned(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => "No answer".to_owned(),
                _ => e.to_string(),
            });
            let _ = sender.send((address, answer));
        });
    }

    pub fn receive(&mut self, words: &Words) {
        while let Ok((address, answer)) = self.reports.1.try_recv() {
            let state = match answer.and_then(|status| read(&status, words)) {
                Ok(answer) => State::Here(answer),
                Err(reason) => State::Away(reason),
            };
            self.states.insert(address, state);
        }
    }
}

/// Where to connect to. An address without a port of its own may point elsewhere. This asks the network.
pub fn find((host, port): (String, u16)) -> (String, u16) {
    if port == PORT { crate::system::pointed_to(&host).unwrap_or((host, port)) } else { (host, port) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "asks the network"]
    fn a_public_server_points_elsewhere() {
        let found = find(("hypixel.net".into(), PORT));
        assert_eq!(found, ("mc.hypixel.net".into(), 25565));
        frost_net::status(&found.0, found.1).unwrap();
    }

    #[test]
    fn only_names_can_point_elsewhere() {
        for address in ["127.0.0.1", "::1", "localhost", "play.example.org:1"] {
            assert_eq!(find(split(address).unwrap()), split(address).unwrap());
        }
    }

    #[test]
    fn addresses_are_split_and_checked() {
        let is = |text: &str, host: &str, port| assert_eq!(split(text), Some((host.to_owned(), port)), "{text}");
        is("play.example.org", "play.example.org", 25565);
        is(" 127.0.0.1:25571 ", "127.0.0.1", 25571);
        is("[::1]:3", "::1", 3);
        is("::1", "::1", 25565);
        for bad in ["", ":25565", "host:", "host:0", "host:99999", "two words", "a/b", "[::1"] {
            assert_eq!(split(bad), None, "{bad}");
        }
    }

    #[test]
    fn pictures_are_read_only_at_their_size() {
        assert_eq!(base64("SGVsbG8=").unwrap(), b"Hello");
        assert!(base64("a*b").is_none());
        let huge = [&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &[0, 0, 0xff, 0xff, 0, 0, 0xff, 0xff]].concat();
        assert_eq!(huge.len(), 24);
        assert!(picture(&Value::String("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAA//8AAP//".into())).is_none());
    }
}
