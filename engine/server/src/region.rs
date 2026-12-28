//! Minecraft's files of 32 by 32 chunks.

use std::io::{Read, Write};
use std::path::Path;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use frost_net::Nbt;

const SECTOR: usize = 4096;

pub struct Region(Vec<u8>);

impl Region {
    /// `folder` has the files `r.<x>.<z>.mca`. `None` if there is no file for these chunks.
    pub fn open(folder: &Path, [x, z]: [i32; 2]) -> Option<Self> {
        std::fs::read(folder.join(format!("r.{}.{}.mca", x >> 5, z >> 5))).ok().map(Self)
    }

    /// `Ok(None)` for a chunk that was never saved.
    pub fn chunk(&self, [x, z]: [i32; 2]) -> Result<Option<Nbt>, String> {
        let entry = 4 * ((z & 31) << 5 | x & 31) as usize;
        let Some(&[a, b, c, _]) = self.0.get(entry..entry + 4) else { return Ok(None) };
        let start = u32::from_be_bytes([0, a, b, c]) as usize * SECTOR;
        if start == 0 {
            return Ok(None);
        }
        let head = self.0.get(start..start + 5).ok_or("a chunk is missing in its file")?;
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let packed = length.checked_sub(1).and_then(|n| self.0.get(start + 5..start + 5 + n)).ok_or("a chunk is cut off")?;
        let mut data = Vec::new();
        let failed = |e: std::io::Error| e.to_string();
        match head[4] {
            1 => drop(flate2::read::GzDecoder::new(packed).read_to_end(&mut data).map_err(failed)?),
            2 => drop(flate2::read::ZlibDecoder::new(packed).read_to_end(&mut data).map_err(failed)?),
            3 => data.extend(packed),
            kind => return Err(format!("a chunk is packed in the unknown way {kind}")),
        }
        Nbt::read_file(&data).map(Some).map_err(|e| format!("{e:?}"))
    }
}

/// Puts chunks into the file they belong to, which is the same for all of them. The others in it stay as they are.
pub fn store(folder: &Path, chunks: &[([i32; 2], Nbt)]) -> std::io::Result<()> {
    let Some(([x, z], _)) = chunks.first() else { return Ok(()) };
    let path = folder.join(format!("r.{}.{}.mca", x >> 5, z >> 5));
    let old = match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        // Writing now would lose what is in it.
        other => other?,
    };
    let mut new: Vec<Option<Vec<u8>>> = vec![None; 1024];
    for ([x, z], chunk) in chunks {
        let mut data = Vec::new();
        chunk.write_file(&mut data);
        let mut packed = ZlibEncoder::new(vec![0; 5], Compression::fast());
        packed.write_all(&data)?;
        let mut packed = packed.finish()?;
        let length = (packed.len() - 4) as u32;
        packed[..4].copy_from_slice(&length.to_be_bytes());
        packed[4] = 2;
        new[((z & 31) << 5 | x & 31) as usize] = Some(packed);
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32);
    let mut out = vec![0; SECTOR * 2];
    for (i, new) in new.iter().enumerate() {
        let entry = old.get(i * 4..i * 4 + 4).map_or([0; 4], |e| [e[0], e[1], e[2], e[3]]);
        let start = u32::from_be_bytes([0, entry[0], entry[1], entry[2]]) as usize * SECTOR;
        let kept = (start != 0).then(|| {
            let length = old.get(start..start + 4).map_or(0, |l| u32::from_be_bytes([l[0], l[1], l[2], l[3]]) as usize);
            old.get(start..start + 4 + length).ok_or_else(|| std::io::Error::other(format!("{} is damaged", path.display())))
        });
        let Some(data) = new.as_deref().map(Ok).or(kept).transpose()? else { continue };
        let (at, sectors) = ((out.len() / SECTOR) as u32, data.len().div_ceil(SECTOR));
        // Minecraft keeps larger ones in files of their own. None of ours comes near it.
        let sectors = u8::try_from(sectors).map_err(|_| std::io::Error::other("a chunk is too large"))?;
        out[i * 4..i * 4 + 4].copy_from_slice(&(at << 8 | u32::from(sectors)).to_be_bytes());
        let time = if new.is_some() { now.to_be_bytes() } else { std::array::from_fn(|k| old[SECTOR + i * 4 + k]) };
        out[SECTOR + i * 4..SECTOR + i * 4 + 4].copy_from_slice(&time);
        out.extend(data);
        out.resize(out.len().next_multiple_of(SECTOR), 0);
    }
    replace(&path, &out)
}

/// Writes a file so that either the old or the new one is there, whatever happens meanwhile.
pub fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let half = path.with_extension("new");
    let mut file = std::fs::File::create(&half)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&half, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_are_kept_next_to_each_other() {
        let folder = std::env::temp_dir().join(format!("frost-region-{}", std::process::id()));
        let chunk = |n: i64, size: usize| {
            let noise = (0..size).map(|i| (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(31) as i64).collect();
            Nbt::Compound(vec![("n".into(), Nbt::Int(n)), ("d".into(), Nbt::Longs(noise))])
        };
        store(&folder, &[([-1, -32], chunk(1, 10)), ([-32, -1], chunk(2, 3000))]).unwrap();
        store(&folder, &[([-1, -32], chunk(3, 2000)), ([-2, -2], chunk(4, 1))]).unwrap();
        let region = Region::open(&folder, [-5, -5]).unwrap();
        assert_eq!(region.chunk([-1, -32]).unwrap(), Some(chunk(3, 2000)));
        assert_eq!(region.chunk([-32, -1]).unwrap(), Some(chunk(2, 3000)));
        assert_eq!(region.chunk([-2, -2]).unwrap(), Some(chunk(4, 1)));
        assert_eq!(region.chunk([-3, -2]).unwrap(), None);
        // A damaged file is not written over.
        std::fs::write(folder.join("r.-1.-1.mca"), [1; 9000]).unwrap();
        assert!(store(&folder, &[([-1, -1], chunk(5, 1))]).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
