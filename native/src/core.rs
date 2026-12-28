//! Pure-Rust implementation of the native core. No JNI types allowed here.

/// Version of the JNI contract between this library and the Java client.
///
/// Bump this whenever an exported function is added, removed, renamed or
/// changes signature, and update `FrostNative.EXPECTED_ABI_VERSION` in the
/// same commit. The Java side refuses to use a library whose ABI differs and
/// falls back to Java implementations instead.
pub const ABI_VERSION: i32 = 2;
const _: () = assert!(ABI_VERSION > 0);

/// Crate version, reported to the Java side for logging and diagnostics.
pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// 64-bit FNV-1a hash.
///
/// Milestone 1 uses this as the JNI round-trip probe: it moves a byte array
/// across the boundary and returns a value that the Java fallback can
/// reproduce bit for bit, so parity tests prove that both paths agree.
/// It is not a cryptographic hash.
#[must_use]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(FNV_OFFSET_BASIS, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reference values from the FNV specification test suite
    // (http://www.isthe.com/chongo/tech/comp/fnv/), also asserted by the Java
    // fallback tests in JavaFallbackCoreTest.
    #[test]
    fn fnv1a64_matches_reference_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn fnv1a64_handles_all_byte_values() {
        let all: Vec<u8> = (0..=255).collect();
        // Must not panic and must be order sensitive.
        let mut reversed = all.clone();
        reversed.reverse();
        assert_ne!(fnv1a64(&all), fnv1a64(&reversed));
    }
}
