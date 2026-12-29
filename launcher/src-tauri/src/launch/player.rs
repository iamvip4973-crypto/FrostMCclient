//! Who plays. Without a token, servers that check accounts refuse the player, and nothing here
//! tries to change that.

/// The player of an account that owns Minecraft. Only [`crate::account`] makes one.
pub struct Player {
    pub name: String,
    /// Without dashes, as the game wants it.
    pub id: String,
    /// Opens servers that check accounts. Never goes into a log. None when playing offline.
    pub token: Option<String>,
}

#[cfg(test)]
impl Player {
    pub fn for_tests() -> Self {
        Self {
            name: "Frosty".into(),
            id: "0123456789abcdef0123456789abcdef".into(),
            token: None,
        }
    }
}
