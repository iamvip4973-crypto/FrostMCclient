//! File hashes, as published by Mojang (SHA-1), Fabric (SHA-256) and Modrinth (SHA-512), and
//! used for Frost's own files (SHA-256).

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};

use crate::error::{AppError, Result};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hash {
    Sha1(String),
    Sha256(String),
    Sha512(String),
}

impl Hash {
    pub fn sha1(hex: &str) -> Result<Self> {
        checked(hex, 40).map(Self::Sha1)
    }

    pub fn sha256(hex: &str) -> Result<Self> {
        checked(hex, 64).map(Self::Sha256)
    }

    pub fn sha512(hex: &str) -> Result<Self> {
        checked(hex, 128).map(Self::Sha512)
    }

    /// The SHA-256 of something in memory.
    pub fn of(bytes: &[u8]) -> Self {
        let mut hasher = Hasher::Sha256(Sha256::new());
        hasher.update(bytes);
        Self::Sha256(hasher.finish())
    }

    pub fn hex(&self) -> &str {
        match self {
            Self::Sha1(hex) | Self::Sha256(hex) | Self::Sha512(hex) => hex,
        }
    }

    pub fn hasher(&self) -> Hasher {
        match self {
            Self::Sha1(_) => Hasher::Sha1(Sha1::new()),
            Self::Sha256(_) => Hasher::Sha256(Sha256::new()),
            Self::Sha512(_) => Hasher::Sha512(Sha512::new()),
        }
    }

    pub fn matches(&self, bytes: &[u8]) -> bool {
        let mut hasher = self.hasher();
        hasher.update(bytes);
        hasher.finish() == self.hex()
    }

    /// Reads the whole file. A missing file is an error, a different one is `false`.
    pub fn matches_file(&self, path: &Path) -> io::Result<bool> {
        let mut hasher = self.hasher();
        hasher.read(&mut File::open(path)?)?;
        Ok(hasher.finish() == self.hex())
    }
}

/// Hashes become part of URLs and file names, so anything but plain hex is refused.
fn checked(hex: &str, length: usize) -> Result<String> {
    let hex = hex.trim().to_ascii_lowercase();
    if hex.len() == length && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(hex)
    } else {
        Err(AppError::Install(
            "A download list contains an invalid checksum.".to_owned(),
        ))
    }
}

pub enum Hasher {
    Sha1(Sha1),
    Sha256(Sha256),
    Sha512(Sha512),
}

impl Hasher {
    pub fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Sha1(hasher) => hasher.update(bytes),
            Self::Sha256(hasher) => hasher.update(bytes),
            Self::Sha512(hasher) => hasher.update(bytes),
        }
    }

    /// Feeds everything left in `reader` and returns how many bytes that was.
    pub fn read(&mut self, reader: &mut impl Read) -> io::Result<u64> {
        let mut buffer = vec![0; 128 * 1024];
        let mut total = 0;
        loop {
            match reader.read(&mut buffer)? {
                0 => return Ok(total),
                count => {
                    self.update(&buffer[..count]);
                    total += count as u64;
                }
            }
        }
    }

    pub fn finish(self) -> String {
        let hex = |bytes: &[u8]| bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        match self {
            Self::Sha1(hasher) => hex(&hasher.finalize()),
            Self::Sha256(hasher) => hex(&hasher.finalize()),
            Self::Sha512(hasher) => hex(&hasher.finalize()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_hashes() {
        let sha1 = Hash::sha1("A9993E364706816ABA3E25717850C26C9CD0D89D").unwrap();
        let sha256 =
            Hash::sha256("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
                .unwrap();
        assert!(sha1.matches(b"abc") && sha256.matches(b"abc"));
        let sha512 = Hash::sha512(concat!(
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a",
            "2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        ));
        assert!(sha512.unwrap().matches(b"abc"));
        assert!(!sha1.matches(b"abd") && !sha256.matches(b""));
    }

    #[test]
    fn refuses_hashes_that_are_not_hex() {
        assert!(Hash::sha1("../../../../../../../../../../../../evil").is_err());
        assert!(Hash::sha1("abc").is_err());
        assert!(Hash::sha256("a9993e364706816aba3e25717850c26c9cd0d89d").is_err());
    }
}
