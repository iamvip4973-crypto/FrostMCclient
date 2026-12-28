//! The player in offline mode: a name, and the id Minecraft itself derives from it.
//!
//! There is no account behind it. Servers that check accounts refuse such a player, and
//! nothing here tries to change that.

use md5::{Digest, Md5};
use uuid::{Builder, Uuid};

use crate::error::{AppError, Result};

/// The rules Minecraft has for names.
pub fn check_name(name: &str) -> Result<()> {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    if (3..=16).contains(&name.len()) && name.bytes().all(allowed) {
        return Ok(());
    }
    Err(AppError::invalid(
        "player_name",
        "Use 3 to 16 letters (A to Z), digits or underscores.",
    ))
}

/// The same id a server in offline mode gives this name, so worlds and servers recognise
/// the player. Java: `UUID.nameUUIDFromBytes("OfflinePlayer:" + name)`.
pub fn offline_id(name: &str) -> Uuid {
    let hash = Md5::digest(format!("OfflinePlayer:{name}").as_bytes());
    Builder::from_md5_bytes(hash.into()).into_uuid()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_the_ones_minecraft_uses() {
        // Computed with Java's UUID.nameUUIDFromBytes.
        for (name, id) in [
            ("Notch", "b50ad385-829d-3141-a216-7e7d7539ba7f"),
            ("jeb_", "a762f560-4fce-3236-812a-b80efff0b62b"),
        ] {
            assert_eq!(offline_id(name).to_string(), id);
        }
        assert_ne!(offline_id("Frosty"), offline_id("frosty"));
    }

    #[test]
    fn names_follow_minecrafts_rules() {
        for name in ["abc", "Frost_Player_016", "___"] {
            assert!(check_name(name).is_ok(), "{name}");
        }
        for name in [
            "",
            "ab",
            "Frost_Player_0017",
            "a b c",
            "Jos\u{e9}",
            "a-b",
            "abc\n",
            "${x}",
        ] {
            assert!(check_name(name).is_err(), "{name}");
        }
    }
}
