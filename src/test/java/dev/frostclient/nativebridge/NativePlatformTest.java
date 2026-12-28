package dev.frostclient.nativebridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

class NativePlatformTest {
	@Test
	void mapsWindowsX64() {
		NativePlatform p = NativePlatform.of("Windows 11", "amd64");
		assertEquals("windows-x86_64", p.classifier());
		assertEquals("frost_native.dll", p.libraryFileName());
		assertEquals("/natives/windows-x86_64/frost_native.dll", p.resourcePath());
		assertTrue(p.isKnown());
	}

	@Test
	void mapsLinuxAndMac() {
		assertEquals("linux-x86_64", NativePlatform.of("Linux", "x86_64").classifier());
		assertEquals("libfrost_native.so", NativePlatform.of("Linux", "x86_64").libraryFileName());
		assertEquals("macos-aarch64", NativePlatform.of("Mac OS X", "aarch64").classifier());
		assertEquals("libfrost_native.dylib", NativePlatform.of("Mac OS X", "aarch64").libraryFileName());
	}

	@Test
	void unknownPlatformsAreFlagged() {
		assertFalse(NativePlatform.of("SunOS", "sparcv9").isKnown());
		assertFalse(NativePlatform.of("Linux", "riscv64").isKnown());
	}
}
