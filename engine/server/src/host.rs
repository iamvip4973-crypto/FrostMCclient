//! Makes the land for Minecraft's own server, which runs as another program on this computer and asks for one chunk at a time.
//!
//! The other side is `FrostLand.java` in `engine/solo`. Numbers are little-endian. It sends 16 secret bytes and the seed, gets the
//! names of blocks, one in a line, and sends their numbers. Then for each chunk it sends `x`, `z` and a byte that says whether
//! the parts of [`Given`] follow, and gets the length of the answer, the blocks of each section as Minecraft packs them, and
//! the water that may flow.

use std::io::{Read, Result, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::land::maker::{Given, Land, Maker};
use crate::land::rules::Rules;

/// Blocks in a chunk.
const VOLUME: usize = 384 * 256;
const SECTION: usize = 4096;

pub struct Host {
    pub port: u16,
    /// Only who knows it is answered.
    pub secret: [u8; 16],
    /// Ends the waiting for others when the host is dropped.
    over: Arc<OnceLock<()>>,
}

type Shared = Arc<OnceLock<std::result::Result<Maker, String>>>;

impl Host {
    /// `jar` is Minecraft's client, `climate` the file of `engine/prepare`. `begin` runs first on each thread.
    pub fn start(jar: PathBuf, climate: PathBuf, secret: [u8; 16], begin: fn()) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let over = Arc::new(OnceLock::new());
        let ended = Arc::clone(&over);
        std::thread::Builder::new().name("land".into()).spawn(move || {
            let maker = Shared::default();
            for stream in listener.incoming().map_while(Result::ok) {
                if ended.get().is_some() {
                    return;
                }
                let (maker, jar, climate) = (Arc::clone(&maker), jar.clone(), climate.clone());
                // Minecraft has at most as many of them as threads that make land.
                let work = move || {
                    begin();
                    let make = |seed| {
                        let climate = std::fs::read_to_string(&climate).map_err(|e| e.to_string())?;
                        Maker::new(&Rules::open(&jar)?, &serde_json::from_str(&climate).map_err(|e| e.to_string())?, seed)
                    };
                    if let Err(e) = serve(stream, secret, &maker, make) {
                        eprintln!("land: {e}");
                    }
                };
                // Without an answer Minecraft makes its land itself.
                drop(std::thread::Builder::new().name("land".into()).spawn(work));
            }
        })?;
        Ok(Self { port, secret, over })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.over.set(());
        // Wakes the thread that waits for the next one.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn number(stream: &mut impl Read) -> Result<i32> {
    let mut bytes = [0; 4];
    stream.read_exact(&mut bytes)?;
    Ok(i32::from_le_bytes(bytes))
}

fn serve(
    mut stream: TcpStream,
    secret: [u8; 16],
    shared: &OnceLock<std::result::Result<Maker, String>>,
    make: impl FnOnce(i64) -> std::result::Result<Maker, String>,
) -> Result<()> {
    let wrong = |text: &str| std::io::Error::other(text.to_owned());
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut hello = [0; 24];
    stream.read_exact(&mut hello)?;
    if hello[..16] != secret {
        return Err(wrong("somebody else asked"));
    }
    let seed = i64::from_le_bytes(std::array::from_fn(|i| hello[16 + i]));
    let maker = shared.get_or_init(|| make(seed)).as_ref().map_err(|e| wrong(e))?;
    if maker.seed != seed {
        return Err(wrong("a second world"));
    }
    let names = maker.materials.blocks.join("\n");
    stream.write_all(&(names.len() as u32).to_le_bytes())?;
    stream.write_all(names.as_bytes())?;
    let states = maker.materials.blocks.iter().map(|_| number(&mut stream)).collect::<Result<Vec<_>>>()?;
    // From now on it asks whenever the player comes to new land.
    stream.set_read_timeout(None)?;
    let mut memory = maker.memory();
    loop {
        let mut place = [0; 9];
        if let Err(e) = stream.read_exact(&mut place) {
            let gone = [std::io::ErrorKind::UnexpectedEof, std::io::ErrorKind::ConnectionReset].contains(&e.kind());
            return if gone { Ok(()) } else { Err(e) };
        }
        let [x, z] = [0, 4].map(|i| i32::from_le_bytes(std::array::from_fn(|k| place[i + k])));
        let mut given = Given::default();
        if place[8] & 1 != 0 {
            let mut bytes = vec![0; VOLUME * 4];
            stream.read_exact(&mut bytes)?;
            given.bend = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        }
        if place[8] & 2 != 0 {
            given.dug = vec![0; VOLUME / 8];
            stream.read_exact(&mut given.dug)?;
        }
        let answer = packed(&maker.land([x, z], &given, &mut memory), &states);
        stream.write_all(&(answer.len() as u32).to_le_bytes())?;
        stream.write_all(&answer)?;
    }
}

fn var(out: &mut Vec<u8>, mut value: u32) {
    while value > 127 {
        out.push(value as u8 | 128);
        value >>= 7;
    }
    out.push(value as u8);
}

/// Each section as it is sent to players: bits for each block, palette, blocks. Then how many places may flow, and each as
/// its section and `z`, `y`, `x` in 12 bits.
fn packed(land: &Land, states: &[i32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 * 1024);
    let mut slots = vec![u16::MAX; states.len()];
    for blocks in land.blocks.chunks(SECTION) {
        let mut palette: Vec<u16> = Vec::new();
        for &block in blocks {
            let slot = &mut slots[usize::from(block)];
            if *slot == u16::MAX {
                *slot = palette.len() as u16;
                palette.push(block);
            }
        }
        // The rules know fewer than 256 blocks, so the palette always has room.
        let bits = if palette.len() == 1 { 0 } else { (usize::BITS - (palette.len() - 1).leading_zeros()).max(4) };
        out.push(bits as u8);
        if bits > 0 {
            var(&mut out, palette.len() as u32);
        }
        palette.iter().for_each(|b| var(&mut out, states[usize::from(*b)] as u32));
        if let Some(each) = u32::checked_div(64, bits) {
            for part in blocks.chunks(each as usize) {
                let long = part.iter().rev().fold(0, |long, b| long << bits | u64::from(slots[usize::from(*b)]));
                out.extend(long.to_be_bytes());
            }
        }
        palette.iter().for_each(|b| slots[usize::from(*b)] = u16::MAX);
    }
    out.extend((land.flowing.len() as u32).to_le_bytes());
    for place in &land.flowing {
        let (x, y, z) = (place & 15, place >> 8, place >> 4 & 15);
        out.extend(((y >> 4) << 12 | z << 8 | (y & 15) << 4 | x).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_blocks_are_read_as_from_a_server() {
        let mut land = Land { blocks: vec![0; VOLUME], biomes: Vec::new(), flowing: vec![256 * 17 + 3 * 16 + 2] };
        for (i, block) in land.blocks[SECTION..SECTION * 3].iter_mut().enumerate() {
            *block = if i < SECTION { (i % 40) as u16 } else { (i / 7 % 5) as u16 };
        }
        let states: Vec<i32> = (0..40).map(|i| i * 700).collect();
        let answer = packed(&land, &states);
        let end = answer.len() - 8;
        assert_eq!(answer[end..], [1, 0, 0, 0, 2 | 1 << 4, 3 | 1 << 4, 0, 0]);
        let sections = frost_net::containers(&answer[..end], 24).unwrap();
        for (i, block) in land.blocks.iter().enumerate() {
            assert_eq!(i32::from(sections[i / SECTION].get(i % SECTION)), states[usize::from(*block)]);
        }
    }
}
