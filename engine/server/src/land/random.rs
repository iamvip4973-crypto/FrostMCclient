//! Random numbers that are the same as Minecraft's: Xoroshiro128++ by Blackman and Vigna, seeds mixed with Stafford's
//! variant 13, and MD5 for names.

const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;
const SILVER: u64 = 0x6A09_E667_F3BC_C909;

fn mixed(z: u64) -> u64 {
    let z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ z >> 31
}

#[derive(Clone, Debug)]
pub struct Random([u64; 2]);

impl Random {
    fn of([low, high]: [u64; 2]) -> Self {
        Self(if low | high == 0 { [GOLDEN, SILVER] } else { [low, high] })
    }

    pub fn new(seed: i64) -> Self {
        let low = seed as u64 ^ SILVER;
        Self::of([mixed(low), mixed(low.wrapping_add(GOLDEN))])
    }

    pub fn long(&mut self) -> i64 {
        let [a, mut b] = self.0;
        let out = a.wrapping_add(b).rotate_left(17).wrapping_add(a);
        b ^= a;
        self.0 = [a.rotate_left(49) ^ b ^ b << 21, b.rotate_left(28)];
        out as i64
    }

    fn bits(&mut self, count: u32) -> u64 {
        self.long() as u64 >> (64 - count)
    }

    /// From 0 up to `bound`, which does not belong to it.
    pub fn below(&mut self, bound: u32) -> u32 {
        let mut product = u64::from(self.long() as u32) * u64::from(bound);
        if (product as u32) < bound {
            let least = bound.wrapping_neg() % bound;
            while (product as u32) < least {
                product = u64::from(self.long() as u32) * u64::from(bound);
            }
        }
        (product >> 32) as u32
    }

    pub fn float(&mut self) -> f32 {
        self.bits(24) as f32 / (1u32 << 24) as f32
    }

    pub fn double(&mut self) -> f64 {
        self.bits(53) as f64 / (1u64 << 53) as f64
    }

    pub fn fork(&mut self) -> Family {
        Family([self.long() as u64, self.long() as u64])
    }
}

/// Makes a source of random numbers for each name or place.
#[derive(Clone, Copy, Debug)]
pub struct Family([u64; 2]);

impl Family {
    pub fn named(&self, name: &str) -> Random {
        let hash = md5(name.as_bytes());
        let [low, high] = [0, 8].map(|i| u64::from_be_bytes(std::array::from_fn(|k| hash[i + k])));
        Random::of([low ^ self.0[0], high ^ self.0[1]])
    }

    pub fn at(&self, [x, y, z]: [i32; 3]) -> Random {
        Random::of([place(x, y, z) as u64 ^ self.0[0], self.0[1]])
    }
}

fn place(x: i32, y: i32, z: i32) -> i64 {
    let seed = i64::from(x.wrapping_mul(3_129_871)) ^ i64::from(z).wrapping_mul(116_129_781) ^ i64::from(y);
    seed.wrapping_mul(seed).wrapping_mul(42_317_861).wrapping_add(seed.wrapping_mul(11)) >> 16
}

/// RFC 1321.
fn md5(data: &[u8]) -> [u8; 16] {
    const TURNS: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let mut state = [0x6745_2301u32, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476];
    let mut text = data.to_vec();
    text.push(0x80);
    text.resize((text.len() + 8).next_multiple_of(64) - 8, 0);
    text.extend((data.len() as u64 * 8).to_le_bytes());
    for block in text.as_chunks::<64>().0 {
        let word = |i: usize| u32::from_le_bytes(std::array::from_fn(|k| block[4 * i + k]));
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => (b & c | !b & d, i),
                1 => (d & b | !d & c, 5 * i + 1),
                2 => (b ^ c ^ d, 3 * i + 5),
                _ => (c ^ (b | !d), 7 * i),
            };
            let constant = (((i + 1) as f64).sin().abs() * 4_294_967_296.0) as u32;
            let sum = a.wrapping_add(f).wrapping_add(constant).wrapping_add(word(g % 16));
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(sum.rotate_left(TURNS[i / 16][i % 4]));
        }
        for (all, new) in state.iter_mut().zip([a, b, c, d]) {
            *all = all.wrapping_add(new);
        }
    }
    let mut out = [0; 16];
    for (part, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        part.copy_from_slice(&word.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_of_the_rfc() {
        let hex = |t: &str| md5(t.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex("message digest"), "f96b697d7cb7938d525a2f31aaf161d0");
        assert_eq!(hex(&"1234567890".repeat(8)), "57edf4a22be3c955ac49da2e2107b67a");
    }

    #[test]
    fn numbers_stay_in_their_range() {
        let mut random = Random::new(0);
        assert!((0..1000).all(|_| random.below(7) < 7 && random.double() < 1.0 && random.float() < 1.0));
    }
}
