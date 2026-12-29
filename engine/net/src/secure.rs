//! What servers with accounts ask for: an encrypted connection, proof of who the player is, and signed chat.
//!
//! Up to 26.3 after <https://minecraft.wiki/w/Java_Edition_protocol/Encryption>, and the chat packets of the pages beside
//! it. 26.4 agrees on keys in another way, which no page describes yet. Its order of values, labels and numbers were
//! learned from the MIT-licensed Azalea project and tried with a running server.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use aes::Aes128;
use aes::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePublicKey};
use rsa::signature::{SignatureEncoding, Signer};
use rsa::{Pkcs1v15Encrypt, PrivateKey, PublicKey};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use x25519_dalek::{EphemeralSecret, PublicKey as Point};

use crate::buf::{Bad, Reader, Writer};
use crate::version::{V26_4, before, version};

/// Who the player is for servers that check accounts. Holds no token: only `join` knows it.
#[derive(Clone)]
pub struct Account {
    pub id: [u8; 16],
    /// Tells Mojang that the player joins the server with this mark.
    pub join: Arc<Announce>,
    /// Without it the chat is not signed, which many servers accept.
    pub key: Option<Arc<ChatKey>>,
}

pub type Announce = dyn Fn(&str) -> Result<(), String> + Send + Sync;

impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Account")
    }
}

/// Mojang's certificate for the chat of a player.
pub struct ChatKey {
    signer: SigningKey<Sha256>,
    public: Vec<u8>,
    /// Mojang's, for the key and the player.
    signature: Vec<u8>,
    expires_ms: i64,
}

impl ChatKey {
    /// `private` is the key as DER.
    pub fn new(private: &[u8], signature: Vec<u8>, expires_ms: i64) -> Option<Self> {
        let key = PrivateKey::from_pkcs8_der(private).ok().or_else(|| PrivateKey::from_pkcs1_der(private).ok())?;
        let public = PublicKey::from(&key).to_public_key_der().ok()?.into_vec();
        Some(Self { signer: SigningKey::new(key), public, signature, expires_ms })
    }
}

/// One direction of an encrypted connection.
pub(crate) type Lock = cfb8::Encryptor<Aes128>;
pub(crate) type Unlock = cfb8::Decryptor<Aes128>;

pub(crate) fn lock(cipher: &mut Lock, bytes: &mut [u8]) {
    bytes.iter_mut().for_each(|b| cipher.encrypt_block(std::slice::from_mut(b).try_into().expect("one byte")));
}

pub(crate) fn unlock(cipher: &mut Unlock, bytes: &mut [u8]) {
    bytes.iter_mut().for_each(|b| cipher.decrypt_block(std::slice::from_mut(b).try_into().expect("one byte")));
}

fn random<const N: usize>() -> Result<[u8; N], Bad> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| Bad(format!("no random numbers: {e}")))?;
    Ok(bytes)
}

/// Both directions of an encrypted connection, to the server and from it.
pub(crate) type Locks = (Lock, Unlock);

/// The answer to a server that wants to encrypt, and what to do so with.
pub(crate) fn agree(r: &mut Reader, name: &str, account: Option<&Account>) -> Result<(Writer, Locks), Bad> {
    if before(V26_4) { agree_with_rsa(r, account) } else { agree_on_curve(r, name, account) }
}

/// Mojang learns that the player joins this server, if the server wants to ask there.
fn prove(checks: bool, account: Option<&Account>, mark: impl FnOnce() -> String) -> Result<(), Bad> {
    if !checks {
        return Ok(());
    }
    let account = account.ok_or_else(|| {
        Bad::from("This server needs a Microsoft account. Sign in in the Frost Launcher, turn off \"Play offline\" there, and start Frost again.")
    })?;
    (account.join)(&mark()).map_err(Bad)
}

fn agree_with_rsa(r: &mut Reader, account: Option<&Account>) -> Result<(Writer, Locks), Bad> {
    let (server, key, token, checks) = (r.string()?, r.bytes()?, r.bytes()?, r.bool()?);
    let public = PublicKey::from_public_key_der(key).map_err(|_| Bad::from("the server's key cannot be read"))?;
    let secret = random::<16>()?;
    prove(checks, account, || mark(&[server.as_bytes(), &secret, key]))?;
    let mut random = rsa::rand_core::UnwrapErr(getrandom::SysRng);
    let mut hide = |bytes: &[u8]| {
        public.encrypt(&mut random, Pkcs1v15Encrypt, bytes).map_err(|_| Bad::from("the server's key does not work"))
    };
    let answer = Writer::packet(1).bytes(&hide(&secret)?).bytes(&hide(token)?);
    Ok((answer, (Lock::new(&secret.into(), &secret.into()), Unlock::new(&secret.into(), &secret.into()))))
}

/// What comes before the 32 bytes of an X25519 key in its usual form (RFC 8410).
const CURVE: [u8; 12] = [0x30, 0x2A, 0x30, 0x05, 0x06, 0x03, 0x2B, 0x65, 0x6E, 0x03, 0x21, 0x00];
/// Follows the salt that the server sends. The same for everyone.
const MORE_SALT: [u8; 24] =
    [44, 87, 211, 17, 217, 218, 242, 135, 115, 56, 47, 137, 44, 10, 72, 252, 94, 74, 195, 85, 83, 60, 154, 144];

fn agree_on_curve(r: &mut Reader, name: &str, account: Option<&Account>) -> Result<(Writer, Locks), Bad> {
    let (salt, server, key, checks) = (r.take(8)?, r.string()?, r.bytes()?, r.bool()?);
    let theirs = key.strip_prefix(&CURVE).and_then(|k| <[u8; 32]>::try_from(k).ok());
    let theirs = Point::from(theirs.ok_or("the server's key cannot be read")?);
    let secret = EphemeralSecret::random();
    let own = [&CURVE[..], Point::from(&secret).as_bytes()].concat();
    let shared = secret.diffie_hellman(&theirs);
    if !shared.was_contributory() {
        return Err("the server's key does not work".into());
    }

    let keys = Hkdf::<Sha256>::new(Some(&[salt, &MORE_SALT].concat()), shared.as_bytes());
    let (who, protocol) = (format!("a={server};b={name}"), version().protocol);
    let from_server: [u8; 16] = derive(&keys, &format!("a_to_b;{who};protocol={protocol}"));
    let to_server: [u8; 16] = derive(&keys, &format!("b_to_a;{who};protocol={protocol}"));
    let (server, name) = (server.as_bytes(), name.as_bytes());
    prove(checks, account, || {
        let proof = seal(&derive(&keys, &format!("authenticate;{who}")), &[key, &own]);
        base32(&proof[..25])
    })?;
    let checks = [if checks { 1 } else { 2 }];
    let values = [&protocol.to_be_bytes()[..], salt, &checks, server, key, name, &own];
    let proof = seal(&derive(&keys, &format!("verify;{who}")), &values);

    // Both sides count the first blocks out of the proof, with Java's random numbers.
    let mut numbers = JavaRandom::new(java_hash(&proof).into());
    let (first_from, first_to) = (numbers.block(), numbers.block());
    let locks = (Lock::new(&to_server.into(), &first_to.into()), Unlock::new(&from_server.into(), &first_from.into()));
    Ok((Writer::packet(1).bytes(&own).raw(&proof), locks))
}

fn derive<const N: usize>(keys: &Hkdf<Sha256>, label: &str) -> [u8; N] {
    let mut key = [0; N];
    keys.expand(label.as_bytes(), &mut key).expect("short enough");
    key
}

/// A code over these values with a plus between them.
fn seal(key: &[u8; 32], values: &[&[u8]]) -> [u8; 32] {
    let mut code = Hmac::<Sha256>::new_from_slice(key).expect("any length works");
    code.update(&values.join(&b'+'));
    code.finalize().into_bytes().into()
}

/// With the digits 0 to 9 and A to V. Only for lengths that need no filling.
fn base32(bytes: &[u8]) -> String {
    debug_assert!(bytes.len().is_multiple_of(5));
    let groups = bytes.as_chunks::<5>().0.iter().map(|five| five.iter().fold(0_u64, |all, b| all << 8 | u64::from(*b)));
    let digits = groups.flat_map(|group| (0..8).rev().map(move |i| (group >> (5 * i) & 31) as u8));
    digits.map(|d| char::from(if d < 10 { b'0' + d } else { b'A' + d - 10 })).collect()
}

/// `Arrays.hashCode` as Java's documentation defines it.
fn java_hash(bytes: &[u8]) -> i32 {
    bytes.iter().fold(1, |hash: i32, b| hash.wrapping_mul(31).wrapping_add((*b as i8).into()))
}

/// `java.util.Random` as Java's documentation defines it.
struct JavaRandom(u64);

impl JavaRandom {
    fn new(seed: i64) -> Self {
        Self((seed as u64 ^ 0x5_DEEC_E66D) & ((1 << 48) - 1))
    }

    fn block(&mut self) -> [u8; 16] {
        let mut block = [0; 16];
        for four in block.as_chunks_mut::<4>().0 {
            self.0 = self.0.wrapping_mul(0x5_DEEC_E66D).wrapping_add(0xB) & ((1 << 48) - 1);
            *four = ((self.0 >> 16) as u32).to_le_bytes();
        }
        block
    }
}

/// Minecraft writes this hash as a number that can be negative.
fn mark(parts: &[&[u8]]) -> String {
    let mut hash = Sha1::new();
    parts.iter().for_each(|part| hash.update(part));
    let mut digest: [u8; 20] = hash.finalize().into();
    let negative = digest[0] & 0x80 != 0;
    if negative {
        let mut carry = true;
        for byte in digest.iter_mut().rev() {
            (*byte, carry) = (!*byte).overflowing_add(carry.into());
        }
    }
    let text: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}{}", if negative { "-" } else { "" }, text.trim_start_matches('0'))
}

/// What has been said since the player came into the world.
#[derive(Default)]
pub(crate) struct Chat {
    signing: Option<Signing>,
    /// Signed messages that the server does not know yet to have arrived.
    unseen: i32,
    /// The signature of the newest one.
    newest: Vec<u8>,
}

struct Signing {
    key: Arc<ChatKey>,
    player: [u8; 16],
    session: [u8; 16],
    said: i32,
}

/// The server throws a player out who leaves thousands of messages unanswered.
const ANSWER_AFTER: i32 = 64;

impl Chat {
    /// The player has come into a world. Gives the packet that shows the key.
    pub fn begin(&mut self, account: Option<&Account>) -> Result<Option<Writer>, Bad> {
        *self = Self::default();
        let Some((key, player)) = account.and_then(|a| Some((a.key.clone()?, a.id))) else { return Ok(None) };
        let session = random()?;
        let packet = Writer::packet(10).raw(&session).i64(key.expires_ms).bytes(&key.public).bytes(&key.signature);
        self.signing = Some(Signing { key, player, session, said: 0 });
        Ok(Some(packet))
    }

    /// Somebody said this. Sometimes that needs an answer.
    pub fn heard(&mut self, r: &mut Reader) -> Result<Option<Writer>, Bad> {
        let (_index, _sender, _own_index) = (r.var()?, r.take(16)?, r.var()?);
        // Who whispers to themselves gets the same message twice, and the server counts it once.
        if let Some(signature) = r.option(|r| r.take(256))?.filter(|s| *s != self.newest) {
            self.newest = signature.to_vec();
            self.unseen += 1;
        }
        Ok((self.unseen >= ANSWER_AFTER).then(|| Writer::packet(6).var(std::mem::take(&mut self.unseen))))
    }

    pub fn say(&mut self, text: &str, unix_ms: i64) -> Writer {
        let packet = Writer::packet(9).string(text).i64(unix_ms);
        let packet = match self.sign(text, unix_ms) {
            Some((salt, signature)) => packet.i64(salt).bool(true).raw(&signature),
            None => packet.i64(0).bool(false),
        };
        self.end(packet)
    }

    /// `said` is what [`crate::Commands::said`] finds in the command.
    pub fn command(&mut self, text: &str, said: Option<(&str, &str)>, unix_ms: i64) -> Writer {
        let signed = said.and_then(|(name, said)| Some((name, self.sign(said, unix_ms)?)));
        let Some((name, (salt, signature))) = signed else { return crate::send::command(text) };
        self.end(Writer::packet(8).string(text).i64(unix_ms).i64(salt).var(1).string(name).raw(&signature))
    }

    fn sign(&mut self, text: &str, unix_ms: i64) -> Option<(i64, Vec<u8>)> {
        let s = self.signing.as_mut()?;
        let salt = i64::from_be_bytes(random().ok()?);
        let bytes = signed_bytes(&s.player, &s.session, s.said, salt, unix_ms, text);
        s.said += 1;
        Some((salt, s.key.signer.sign(&bytes).to_vec()))
    }

    /// shortcut: says of no message that it was seen, which servers allow. Needed once Frost reports messages.
    fn end(&mut self, packet: Writer) -> Writer {
        packet.var(std::mem::take(&mut self.unseen)).raw(&[0; 3]).u8(0)
    }
}

fn signed_bytes(player: &[u8; 16], session: &[u8; 16], said: i32, salt: i64, unix_ms: i64, text: &str) -> Vec<u8> {
    let int = |v: i32| v.to_be_bytes();
    // The first 1 is the version of this form, the last 0 the number of messages that were seen.
    [
        &int(1)[..],
        player,
        session,
        &int(said),
        &salt.to_be_bytes(),
        &(unix_ms / 1000).to_be_bytes(),
        &int(text.len() as i32),
        text.as_bytes(),
        &int(0),
    ]
    .concat()
}

pub(crate) fn hold(chat: &Mutex<Chat>) -> std::sync::MutexGuard<'_, Chat> {
    chat.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_those_of_minecraft() {
        // The examples of the page above.
        assert_eq!(mark(&[b"Notch"]), "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48");
        assert_eq!(mark(&[b"je", b"b_"]), "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1");
        assert_eq!(mark(&[b"simon"]), "88e16a1019277b15d58faf0541e11910eb756f6");
    }

    #[test]
    fn both_directions_go_on_over_packets() {
        // AES-128 CFB8 of NIST SP 800-38A, F.3.7.
        let hex = |s: &str| -> [u8; 16] { std::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()) };
        let (key, iv) = (hex("2b7e151628aed2a6abf7158809cf4f3c"), hex("000102030405060708090a0b0c0d0e0f"));
        let plain = hex("6bc1bee22e409f96e93d7e117393172a");
        let mut bytes = plain;
        let mut cipher = Lock::new(&key.into(), &iv.into());
        lock(&mut cipher, &mut bytes[..5]);
        lock(&mut cipher, &mut bytes[5..]);
        assert_eq!(bytes, hex("3b79424c9c0dd436bace9e0ed4586a4f"));
        let mut cipher = Unlock::new(&key.into(), &iv.into());
        unlock(&mut cipher, &mut bytes[..1]);
        unlock(&mut cipher, &mut bytes[1..]);
        assert_eq!(bytes, plain);
    }

    #[test]
    fn numbers_are_those_of_java() {
        // Printed by Java 25: new Random(42).nextBytes(..), Arrays.hashCode(new byte[] {1, -2, 3}).
        assert_eq!(JavaRandom::new(42).block(), [53, 157, 65, 186, 247, 138, 254, 13, 225, 187, 231, 174, 40, 192, 69, 12]);
        assert_eq!(java_hash(&[1, 254, 3]), 30693);
        // RFC 4648, "foobar" without its last letter.
        assert_eq!(base32(b"fooba"), "CPNMUOJ1");
    }

    #[test]
    fn many_messages_are_answered() {
        let mut chat = Chat::default();
        // Each comes twice in a row and counts once.
        let packet = |i: u8| Writer::packet(0).raw(&[0; 16]).var(0).bool(true).raw(&[i / 2; 256]).0;
        let answers = (0..=255).chain(0..4).filter_map(|i| chat.heard(&mut Reader::new(&packet(i))).unwrap());
        let answers = answers.collect::<Vec<_>>();
        assert_eq!(answers.iter().map(|a| a.0.clone()).collect::<Vec<_>>(), [vec![6, 64], vec![6, 64]]);
        assert_eq!(chat.unseen, 2);
        chat.say("hello", 5);
        assert_eq!(chat.unseen, 0);
    }
}
