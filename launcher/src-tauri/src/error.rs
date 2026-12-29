//! The one error type every command returns.

use serde::ser::{Serialize, SerializeStruct, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// The user's input was rejected. `field` names the form field it belongs to.
    #[error("{message}")]
    Invalid {
        field: &'static str,
        message: String,
    },
    #[error("{0}")]
    NotFound(String),
    /// A path did not pass the safety checks, so nothing was touched.
    #[error("{0}")]
    Unsafe(String),
    /// The feature belongs to a later milestone.
    #[error("{0}")]
    Unavailable(String),
    #[error("The launcher database reported a problem: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("{context}: {source}")]
    Io {
        context: String,
        source: std::io::Error,
    },
    /// A server could not be reached or gave an unusable answer.
    #[error("{0}")]
    Network(String),
    /// Installing or checking files failed for another reason than the network.
    #[error("{0}")]
    Install(String),
    /// Minecraft could not be started.
    #[error("{0}")]
    Launch(String),
    /// Microsoft, Xbox or Minecraft did not let the player in, or nobody is signed in.
    #[error("{0}")]
    SignIn(String),
    #[error(
        "This account doesn't own Minecraft: Java Edition. Sign in with the account that bought it."
    )]
    NotOwned,
    /// The instance is being installed or played, so it cannot be changed right now.
    #[error("{0}")]
    Busy(String),
    /// The user stopped the task.
    #[error("Stopped.")]
    Cancelled,
    /// The launcher could not open its own data at startup.
    #[error("{0}")]
    Startup(String),
}

pub type Result<T> = std::result::Result<T, AppError>;

impl AppError {
    pub fn invalid(field: &'static str, message: impl Into<String>) -> Self {
        Self::Invalid {
            field,
            message: message.into(),
        }
    }

    fn code(&self) -> &'static str {
        match self {
            Self::Invalid { .. } => "invalid",
            Self::NotFound(_) => "not_found",
            Self::Unsafe(_) => "unsafe",
            Self::Unavailable(_) => "unavailable",
            Self::Database(_) => "database",
            Self::Io { .. } => "io",
            Self::Network(_) => "network",
            Self::Install(_) => "install",
            Self::Launch(_) => "launch",
            Self::SignIn(_) | Self::NotOwned => "sign_in",
            Self::Busy(_) => "busy",
            Self::Cancelled => "cancelled",
            Self::Startup(_) => "startup",
        }
    }
}

/// Adds "what were we doing" to an I/O error.
pub trait IoContext<T> {
    fn context(self, context: impl Into<String>) -> Result<T>;
}

impl<T> IoContext<T> for std::io::Result<T> {
    fn context(self, context: impl Into<String>) -> Result<T> {
        self.map_err(|source| AppError::Io {
            context: context.into(),
            source,
        })
    }
}

/// Sent to the frontend as `{ code, message, field }`.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let field = match self {
            Self::Invalid { field, .. } => Some(*field),
            _ => None,
        };
        let mut out = serializer.serialize_struct("AppError", 3)?;
        out.serialize_field("code", self.code())?;
        out.serialize_field("message", &self.to_string())?;
        out.serialize_field("field", &field)?;
        out.end()
    }
}
