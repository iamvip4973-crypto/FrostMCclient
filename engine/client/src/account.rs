//! The account that the launcher signed in. Frost gets its token once at the start and never writes it anywhere.

use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use frost_net::{Account, ChatKey};
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::Agent;
use ureq::http::StatusCode;

use crate::server_packs::agent;
use crate::system::now_ms;

const JOIN: &str = "https://sessionserver.mojang.com/session/minecraft/join";
const KEY: &str = "https://api.minecraftservices.com/player/certificates";

/// What the launcher writes as one line, see `launch/mod.rs` there.
#[derive(Deserialize)]
struct Handed {
    name: String,
    /// Without dashes.
    id: String,
    /// None when the player wants to be offline.
    token: Option<String>,
}

/// The key for the chat, and when Mojang wants it to be replaced.
type Key = Option<(Arc<ChatKey>, i64)>;

#[derive(Clone)]
pub struct Login {
    pub name: String,
    id: [u8; 16],
    token: Option<String>,
    key: Arc<Mutex<Key>>,
    places: [String; 2],
}

impl Login {
    /// Waits for the line of the launcher.
    pub fn read() -> Result<Self, String> {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
        // Without the reason, which could show a part of the line.
        Self::new(&line, [JOIN, KEY].map(str::to_owned)).ok_or_else(|| "The launcher did not say who plays.".into())
    }

    fn new(line: &str, places: [String; 2]) -> Option<Self> {
        let Handed { name, id, token } = serde_json::from_str(line).ok()?;
        // The name becomes a part of orders to the server of an own world.
        if name.is_empty() || name.len() > 25 || !name.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        let id = u128::from_str_radix(&id, 16).ok().filter(|_| id.len() == 32)?.to_be_bytes();
        Some(Self { name, id, token, key: Arc::default(), places })
    }

    /// For one connection, unless the player is offline. Asks Mojang for a key for the chat, so not for the thread that draws.
    pub fn account(&self) -> Option<Account> {
        self.token.as_ref()?;
        let mut kept = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.as_ref().is_none_or(|(_, until)| *until < now_ms()) {
            match self.new_key() {
                Ok(key) => *kept = Some(key),
                Err(e) => eprintln!("the chat is not signed: {e}"),
            }
        }
        let login = self.clone();
        Some(Account {
            id: self.id,
            join: Arc::new(move |mark| login.join(mark)),
            key: kept.as_ref().map(|(key, _)| Arc::clone(key)),
        })
    }

    fn post(&self, place: &str, token: Option<&str>, body: &str) -> Result<(StatusCode, Value), String> {
        let request = Agent::post(&agent(20), place).config().http_status_as_error(false).max_redirects(0).build();
        let request = request.header("Content-Type", "application/json");
        let request = match token {
            Some(token) => request.header("Authorization", format!("Bearer {token}")),
            None => request,
        };
        let mut answer = request.send(body).map_err(|e| format!("Mojang's servers can't be reached: {e}"))?;
        // Not every answer has something in it.
        let value = answer.body_mut().read_to_string().ok().and_then(|text| serde_json::from_str(&text).ok());
        Ok((answer.status(), value.unwrap_or_default()))
    }

    fn join(&self, mark: &str) -> Result<(), String> {
        let id = format!("{:032x}", u128::from_be_bytes(self.id));
        let body = json!({ "accessToken": self.token, "selectedProfile": id, "serverId": mark });
        let (status, reason) = self.post(&self.places[0], None, &body.to_string())?;
        if status.is_success() {
            return Ok(());
        }
        Err(match reason["error"].as_str() {
            Some("InsufficientPrivilegesException") => {
                "Multiplayer is off for this account. It can be allowed in its Xbox settings.".into()
            }
            Some("UserBannedException") => "This account is banned from multiplayer.".into(),
            _ if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => {
                "Your sign-in has run out. Close Frost and start it from the launcher again.".into()
            }
            _ => format!("Mojang's servers have a problem now (error {}). Try again later.", status.as_u16()),
        })
    }

    fn new_key(&self) -> Result<(Arc<ChatKey>, i64), String> {
        let (status, answer) = self.post(&self.places[1], self.token.as_deref(), "")?;
        if !status.is_success() {
            return Err(format!("error {}", status.as_u16()));
        }
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let binary = |text: String| {
            let lines = text.lines().filter(|l| !l.starts_with("-----")).collect::<String>();
            BASE64_STANDARD.decode(lines).unwrap_or_default()
        };
        let private = binary(text(&answer["keyPair"]["privateKey"]));
        let signature = binary(text(&answer["publicKeySignatureV2"]));
        let expires = millis(&text(&answer["expiresAt"])).ok_or("no end of the key")?;
        let until = millis(&text(&answer["refreshedAfter"])).unwrap_or(expires);
        let key = ChatKey::new(&private, signature, expires).ok_or("a key that cannot be read")?;
        Ok((Arc::new(key), until))
    }
}

/// Reads a time such as 2026-12-29T05:44:13.123456Z as milliseconds since 1970.
fn millis(text: &str) -> Option<i64> {
    let (date, time) = text.strip_suffix('Z')?.split_once('T')?;
    let numbers = |text: &str, between: char| -> Option<[i64; 3]> {
        text.split(between).map(|n| n.parse().ok()).collect::<Option<Vec<_>>>()?.try_into().ok()
    };
    let (time, part) = time.split_once('.').unwrap_or((time, ""));
    let ([year, month, day], [hour, minute, second]) = (numbers(date, '-')?, numbers(time, ':')?);
    let part: i64 = format!("{part:0<3}").get(..3)?.parse().ok()?;
    // Years that begin in March end with the leap day.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1 - 719_468;
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000 + part)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn times_are_read() {
        assert_eq!(millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(millis("2024-02-29T23:59:59.9Z"), Some(1_709_251_199_900));
        assert_eq!(millis("2022-04-30T00:11:32.174783069Z"), Some(1_651_277_492_174));
        assert_eq!(millis("tomorrow"), None);
    }

    #[test]
    fn joining_says_who_and_explains_refusals() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let place = format!("http://{}/join", server.local_addr().unwrap());
        let refused = r#"{"error":"InsufficientPrivilegesException"}"#;
        let answers = [("204 No Content", ""), ("403 Forbidden", refused), ("401 Unauthorized", "")];
        let heard = std::thread::spawn(move || {
            answers.map(|(status, answer)| {
                let mut stream = server.accept().unwrap().0;
                let (mut heard, mut piece) = (Vec::new(), [0; 4096]);
                while !heard.ends_with(b"}") {
                    let read = stream.read(&mut piece).unwrap();
                    heard.extend_from_slice(&piece[..read]);
                }
                write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{answer}", answer.len())
                    .unwrap();
                String::from_utf8(heard).unwrap()
            })
        });
        let line = r#"{"name":"Frosty","id":"0123456789abcdef0123456789abcdef","token":"secret"}"#;
        let login = Login::new(line, [place, String::new()]).unwrap();
        assert_eq!(login.join("-1f"), Ok(()));
        assert!(login.join("2").unwrap_err().contains("Multiplayer is off"));
        assert!(login.join("3").unwrap_err().contains("run out"));
        let heard = heard.join().unwrap();
        let body: Value = serde_json::from_str(heard[0].split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"accessToken": "secret", "selectedProfile": "0123456789abcdef0123456789abcdef", "serverId": "-1f"})
        );
        let read = |line: &str| Login::new(line, Default::default());
        assert!(read("{}").is_none());
        assert!(read(&line.replace("Frosty", "a\\tb")).is_none());
        assert!(read(&line.replace(r#""secret""#, "null")).unwrap().account().is_none());
    }
}
