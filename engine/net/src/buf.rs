//! Reading and writing the protocol's basic types. Every length is checked: servers are not trusted.

use crate::nbt::Nbt;

#[derive(Debug, PartialEq)]
pub struct Bad(pub String);

impl<T: Into<String>> From<T> for Bad {
    fn from(message: T) -> Self {
        Self(message.into())
    }
}

pub type Result<T> = std::result::Result<T, Bad>;

#[derive(Clone, Debug)]
pub struct Reader<'a> {
    pub data: &'a [u8],
}

macro_rules! numbers {
    ($($name:ident $type:ty),*) => {$(
        pub fn $name(&mut self) -> Result<$type> {
            let (bytes, rest) = self.data.split_first_chunk().ok_or("packet too short")?;
            self.data = rest;
            Ok(<$type>::from_be_bytes(*bytes))
        }
    )*};
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    numbers!(u8 u8, u32 u32, i8 i8, u16 u16, i16 i16, i32 i32, i64 i64, u64 u64, u128 u128);

    /// Never "not a number", which would spread to all that is worked out with it.
    pub fn f32(&mut self) -> Result<f32> {
        let v = f32::from_bits(self.u32()?);
        Ok(if v.is_nan() { 0.0 } else { v })
    }

    pub fn f64(&mut self) -> Result<f64> {
        let v = f64::from_bits(self.u64()?);
        Ok(if v.is_nan() { 0.0 } else { v })
    }

    pub fn bool(&mut self) -> Result<bool> {
        Ok(self.u8()? != 0)
    }

    pub fn var(&mut self) -> Result<i32> {
        Ok(self.var_bits(5)? as u32 as i32)
    }

    pub fn var_long(&mut self) -> Result<i64> {
        Ok(self.var_bits(10)? as i64)
    }

    fn var_bits(&mut self, max_bytes: u32) -> Result<u64> {
        let mut value = 0;
        for i in 0..max_bytes {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7F) << (7 * i);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("number too long".into())
    }

    /// A count of things that take at least one byte each, so it can be trusted for an allocation.
    pub fn count(&mut self) -> Result<usize> {
        let len = usize::try_from(self.var()?).map_err(|_| "negative length")?;
        if len > self.data.len() { Err("length beyond the packet".into()) } else { Ok(len) }
    }

    pub fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let (bytes, rest) = self.data.split_at_checked(len).ok_or("packet too short")?;
        self.data = rest;
        Ok(bytes)
    }

    pub fn bytes(&mut self) -> Result<&'a [u8]> {
        let len = self.count()?;
        self.take(len)
    }

    pub fn string(&mut self) -> Result<String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| "text is not UTF-8".into())
    }

    pub fn list<T>(&mut self, mut read: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        (0..self.count()?).map(|_| read(self)).collect()
    }

    pub fn option<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<Option<T>> {
        if self.bool()? { read(self).map(Some) } else { Ok(None) }
    }

    pub fn vec3(&mut self) -> Result<[f64; 3]> {
        Ok([self.f64()?, self.f64()?, self.f64()?])
    }

    pub fn block_pos(&mut self) -> Result<[i32; 3]> {
        let v = self.i64()?;
        Ok([(v >> 38) as i32, (v << 52 >> 52) as i32, (v << 26 >> 38) as i32])
    }

    /// A direction vector in 6 bytes or more: three 15-bit fractions and their common scale.
    pub fn packed_vec3(&mut self) -> Result<[f64; 3]> {
        let first = self.u8()?;
        if first == 0 {
            return Ok([0.0; 3]);
        }
        let packed = u64::from(first) | u64::from(self.u8()?) << 8 | u64::from(self.i32()? as u32) << 16;
        let mut scale = u64::from(first & 3);
        if first & 4 != 0 {
            scale |= u64::from(self.var()? as u32) << 2;
        }
        let part = |shift: u32| (((packed >> shift) & 0x7FFF).min(32766) as f64 * 2.0 / 32766.0 - 1.0) * scale as f64;
        Ok([part(3), part(18), part(33)])
    }

    /// A rotation in 256ths of a turn, in degrees.
    pub fn angle(&mut self) -> Result<f32> {
        Ok(f32::from(self.i8()?) * 360.0 / 256.0)
    }

    /// Text and other unnamed data.
    pub fn nbt(&mut self) -> Result<Nbt> {
        Nbt::read_network(self)
    }
}

/// Builds one packet: the id, then the fields.
#[derive(Debug, PartialEq)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn packet(id: i32) -> Self {
        Self(Vec::new()).var(id)
    }

    pub fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    pub fn var(mut self, value: i32) -> Self {
        let mut rest = value as u32;
        while rest > 0x7F {
            self.0.push(rest as u8 | 0x80);
            rest >>= 7;
        }
        self.0.push(rest as u8);
        self
    }

    pub fn var_long(mut self, value: i64) -> Self {
        let mut rest = value as u64;
        while rest > 0x7F {
            self.0.push(rest as u8 | 0x80);
            rest >>= 7;
        }
        self.0.push(rest as u8);
        self
    }

    pub fn bytes(self, v: &[u8]) -> Self {
        self.var(v.len() as i32).raw(v)
    }

    pub fn nbt(mut self, v: &Nbt) -> Self {
        v.write_network(&mut self.0);
        self
    }

    pub fn u8(self, v: u8) -> Self {
        self.raw(&[v])
    }

    pub fn bool(self, v: bool) -> Self {
        self.u8(v.into())
    }

    pub fn i16(self, v: i16) -> Self {
        self.raw(&v.to_be_bytes())
    }

    pub fn i64(self, v: i64) -> Self {
        self.raw(&v.to_be_bytes())
    }

    pub fn f32(self, v: f32) -> Self {
        self.raw(&v.to_be_bytes())
    }

    pub fn f64(self, v: f64) -> Self {
        self.raw(&v.to_be_bytes())
    }

    pub fn vec3(self, [x, y, z]: [f64; 3]) -> Self {
        self.f64(x).f64(y).f64(z)
    }

    /// See [`Reader::packed_vec3`].
    pub fn packed_vec3(self, v: [f64; 3]) -> Self {
        let largest = v.iter().fold(0.0_f64, |max, v| max.max(v.abs()));
        if largest < 1.0 / 32766.0 {
            return self.u8(0);
        }
        let scale = largest.ceil() as u64;
        let more = scale > 3;
        let part = |v: f64| ((v / scale as f64 * 0.5 + 0.5) * 32766.0).round() as u64;
        let packed = scale & 3 | u64::from(more) << 2 | part(v[0]) << 3 | part(v[1]) << 18 | part(v[2]) << 33;
        let packet = self.u8(packed as u8).u8((packed >> 8) as u8).raw(&((packed >> 16) as u32).to_be_bytes());
        if more { packet.var((scale >> 2) as i32) } else { packet }
    }

    pub fn string(self, v: &str) -> Self {
        self.var(v.len() as i32).raw(v.as_bytes())
    }

    pub fn block_pos(self, [x, y, z]: [i32; 3]) -> Self {
        let bits = |v: i32, n: u32| i64::from(v) & ((1 << n) - 1);
        self.i64(bits(x, 26) << 38 | bits(z, 26) << 12 | bits(y, 12))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_positions_survive_a_round_trip() {
        for v in [0, 1, 127, 128, 25565, i32::MAX, -1, i32::MIN] {
            assert_eq!(Reader::new(&Writer::packet(v).0).var(), Ok(v));
        }
        for pos in [[0, 0, 0], [-1, -64, 29_999_999], [30_000_000, 319, -30_000_000]] {
            assert_eq!(Reader::new(&Writer(vec![]).block_pos(pos).0).block_pos(), Ok(pos));
        }
    }

    #[test]
    fn lengths_beyond_the_packet_are_refused() {
        assert!(Reader::new(&Writer::packet(i32::MAX).0).bytes().is_err());
        assert!(Reader::new(&Writer::packet(-1).0).string().is_err());
        assert!(Reader::new(&[0xFF; 9]).var().is_err());
    }
}

#[cfg(test)]
mod packing {
    use super::*;

    #[test]
    fn packed_vectors_survive() {
        for v in [[0.0; 3], [0.5, -0.25, 1.0], [12.0, -3.5, 0.0], [-0.01, 0.02, 2.9]] {
            let bytes = Writer(Vec::new()).packed_vec3(v).0;
            let mut r = Reader::new(&bytes);
            let read = r.packed_vec3().unwrap();
            assert!(r.data.is_empty());
            assert!((0..3).all(|i| (read[i] - v[i]).abs() < 1e-3), "{v:?} became {read:?}");
        }
    }
}
