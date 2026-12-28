package dev.frostclient.nativebridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

import java.nio.charset.StandardCharsets;

import org.junit.jupiter.api.Test;

class JavaFallbackCoreTest {
	private static long hash(String s) {
		return JavaFallbackCore.INSTANCE.fnv1a64(s.getBytes(StandardCharsets.US_ASCII));
	}

	// Same reference vectors as native/src/core.rs, from the FNV specification test suite.
	@Test
	void fnv1a64MatchesReferenceVectors() {
		assertEquals(0xcbf29ce484222325L, hash(""));
		assertEquals(0xaf63dc4c8601ec8cL, hash("a"));
		assertEquals(0x85944171f73967e8L, hash("foobar"));
	}

	@Test
	void fnv1a64TreatsBytesAsUnsigned() {
		// 0xff must be mixed in as 255, not as -1 sign-extended to 64 bits.
		long expected = (0xcbf29ce484222325L ^ 0xffL) * 0x00000100000001b3L;
		assertEquals(expected, JavaFallbackCore.INSTANCE.fnv1a64(new byte[] {(byte) 0xff}));
	}

	@Test
	void rejectsNull() {
		assertThrows(NullPointerException.class, () -> JavaFallbackCore.INSTANCE.fnv1a64(null));
	}
}
