//! Minecraft's tagged data.

use crate::buf::{Reader, Result};

#[derive(Clone, Debug, PartialEq)]
pub enum Nbt {
    /// The network's form of "nothing".
    End,
    Int(i64),
    Float(f64),
    String(String),
    List(Vec<Nbt>),
    Compound(Vec<(String, Nbt)>),
    Bytes(Vec<u8>),
    Ints(Vec<i32>),
    Longs(Vec<i64>),
}

/// shortcut: Minecraft allows 512, which needs more stack than our threads have. Raise it if a real server sends deeper data.
const MAX_DEPTH: u32 = 128;

impl Nbt {
    pub fn read_network(r: &mut Reader) -> Result<Self> {
        let kind = r.u8()?;
        Self::read(r, kind, 0)
    }

    /// As in files, where the outermost entry has a name.
    pub fn read_file(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes);
        let kind = r.u8()?;
        string(&mut r)?;
        Self::read(&mut r, kind, 0)
    }

    fn read(r: &mut Reader, kind: u8, depth: u32) -> Result<Self> {
        if depth > MAX_DEPTH {
            return Err("data nested too deeply".into());
        }
        let count = |r: &mut Reader, size: usize| -> Result<usize> {
            let n = usize::try_from(r.i32()?).map_err(|_| "negative length")?;
            if n > r.data.len() / size { Err("length beyond the packet".into()) } else { Ok(n) }
        };
        Ok(match kind {
            0 => Self::End,
            1 => Self::Int(r.i8()?.into()),
            2 => Self::Int(r.i16()?.into()),
            3 => Self::Int(r.i32()?.into()),
            4 => Self::Int(r.i64()?),
            5 => Self::Float(r.f32()?.into()),
            6 => Self::Float(r.f64()?),
            7 => {
                let n = count(r, 1)?;
                Self::Bytes(r.take(n)?.to_vec())
            }
            8 => Self::String(string(r)?),
            9 => {
                let kind = r.u8()?;
                let n = count(r, 1)?;
                if kind == 0 {
                    return Ok(Self::List(Vec::new()));
                }
                Self::List((0..n).map(|_| Self::read(r, kind, depth + 1)).collect::<Result<_>>()?)
            }
            10 => {
                let mut entries = Vec::new();
                loop {
                    let kind = r.u8()?;
                    if kind == 0 {
                        break Self::Compound(entries);
                    }
                    entries.push((string(r)?, Self::read(r, kind, depth + 1)?));
                }
            }
            11 => {
                let n = count(r, 4)?;
                Self::Ints((0..n).map(|_| r.i32()).collect::<Result<_>>()?)
            }
            12 => {
                let n = count(r, 8)?;
                Self::Longs((0..n).map(|_| r.i64()).collect::<Result<_>>()?)
            }
            _ => return Err("unknown kind of data".into()),
        })
    }

    fn kind(&self) -> u8 {
        match self {
            Self::End => 0,
            Self::Int(v) => {
                if i32::try_from(*v).is_ok() {
                    3
                } else {
                    4
                }
            }
            Self::Float(_) => 6,
            Self::Bytes(_) => 7,
            Self::String(_) => 8,
            Self::List(_) => 9,
            Self::Compound(_) => 10,
            Self::Ints(_) => 11,
            Self::Longs(_) => 12,
        }
    }

    /// What [`Self::read_file`] reads.
    pub fn write_file(&self, out: &mut Vec<u8>) {
        out.push(self.kind());
        write_string("", out);
        self.write(out);
    }

    /// What [`Self::read_network`] reads. Small numbers become usual ones, which Minecraft takes for them.
    pub fn write_network(&self, out: &mut Vec<u8>) {
        out.push(self.kind());
        self.write(out);
    }

    fn write(&self, out: &mut Vec<u8>) {
        let count = |out: &mut Vec<u8>, n: usize| out.extend((n as i32).to_be_bytes());
        match self {
            Self::End => {}
            Self::Int(v) => match i32::try_from(*v) {
                Ok(v) => out.extend(v.to_be_bytes()),
                Err(_) => out.extend(v.to_be_bytes()),
            },
            Self::Float(v) => out.extend(v.to_be_bytes()),
            Self::Bytes(v) => {
                count(out, v.len());
                out.extend(v);
            }
            Self::String(v) => write_string(v, out),
            Self::List(v) => {
                let kind = v.first().map_or(0, Self::kind);
                // Different kinds are only allowed inside of compounds.
                let mixed = v.iter().any(|e| e.kind() != kind);
                out.push(if mixed { 10 } else { kind });
                count(out, v.len());
                for entry in v {
                    if mixed && entry.kind() != 10 {
                        Self::Compound(vec![(String::new(), entry.clone())]).write(out);
                    } else {
                        entry.write(out);
                    }
                }
            }
            Self::Compound(v) => {
                for (key, entry) in v.iter().filter(|e| e.1 != Self::End) {
                    out.push(entry.kind());
                    write_string(key, out);
                    entry.write(out);
                }
                out.push(0);
            }
            Self::Ints(v) => {
                count(out, v.len());
                v.iter().for_each(|v| out.extend(v.to_be_bytes()));
            }
            Self::Longs(v) => {
                count(out, v.len());
                v.iter().for_each(|v| out.extend(v.to_be_bytes()));
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&Nbt> {
        match self {
            Self::Compound(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn int(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Float(v) => Some(*v as i64),
            _ => None,
        }
    }

    pub fn float(&self) -> Option<f64> {
        match self {
            Self::Int(v) => Some(*v as f64),
            Self::Float(v) => Some(*v),
            _ => None,
        }
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Self::String(v) => Some(v),
            _ => None,
        }
    }

    pub fn list(&self) -> &[Nbt] {
        match self {
            Self::List(v) => v,
            _ => &[],
        }
    }
}

/// Java's own form of UTF-8. It differs only for the zero character and for characters beyond 16 bits.
fn string(r: &mut Reader) -> Result<String> {
    let len = r.u16()?;
    let bytes = r.take(len.into())?;
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    let mut units = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let [first, tail @ ..] = rest {
        let (extra, bits) = match first {
            0x00..0x80 => (0, u16::from(*first)),
            0xC0..0xE0 => (1, u16::from(first & 0x1F)),
            _ => (2, u16::from(first & 0x0F)),
        };
        let (more, tail) = tail.split_at_checked(extra).ok_or("broken text")?;
        units.push(more.iter().fold(bits, |v, b| v << 6 | u16::from(b & 0x3F)));
        rest = tail;
    }
    Ok(String::from_utf16_lossy(&units))
}

/// Longer texts than Java's form allows are cut.
fn write_string(text: &str, out: &mut Vec<u8>) {
    let mut bytes = Vec::new();
    for unit in text.encode_utf16() {
        let last = 0x80 | (unit & 0x3F) as u8;
        match unit {
            1..0x80 => bytes.push(unit as u8),
            0 | 0x80..0x800 => bytes.extend([0xC0 | (unit >> 6) as u8, last]),
            _ => bytes.extend([0xE0 | (unit >> 12) as u8, 0x80 | (unit >> 6 & 0x3F) as u8, last]),
        }
        if bytes.len() > 65000 {
            break;
        }
    }
    out.extend((bytes.len() as u16).to_be_bytes());
    out.extend(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_data_and_javas_text() {
        let bytes = [
            10, 9, 0, 1, b'a', 3, 0, 0, 0, 2, 0, 0, 0, 7, 255, 255, 255, 255, 8, 0, 1, b'b', 0, 6, 0xED, 0xA0, 0xBD, 0xED, 0xB8,
            0x80, 0,
        ];
        let nbt = Nbt::read_network(&mut Reader::new(&bytes)).unwrap();
        assert_eq!(nbt.get("a").unwrap().list(), [Nbt::Int(7), Nbt::Int(-1)]);
        assert_eq!(nbt.get("b").unwrap().str(), Some("\u{1F600}"));
    }

    #[test]
    fn what_is_written_can_be_read() {
        let list = |v: &[i64]| Nbt::List(v.iter().map(|v| Nbt::Int(*v)).collect());
        let nbt = Nbt::Compound(vec![
            ("numbers".into(), list(&[1, -7])),
            ("large".into(), Nbt::Int(1 << 40)),
            ("text".into(), Nbt::String("a\0é\u{1F600}".into())),
            ("more".into(), Nbt::Compound(vec![("x".into(), Nbt::Float(0.5)), ("l".into(), Nbt::Longs(vec![3]))])),
        ]);
        let mut bytes = Vec::new();
        nbt.write_network(&mut bytes);
        assert_eq!(Nbt::read_network(&mut Reader::new(&bytes)).unwrap(), nbt);
    }

    #[test]
    fn hostile_data_is_an_error() {
        let deep: Vec<u8> = [9u8].into_iter().chain([9, 0, 0, 0, 1].into_iter().cycle().take(5000)).collect();
        assert!(Nbt::read_network(&mut Reader::new(&deep)).is_err());
        assert!(Nbt::read_network(&mut Reader::new(&[12, 127, 255, 255, 255])).is_err());
    }
}
