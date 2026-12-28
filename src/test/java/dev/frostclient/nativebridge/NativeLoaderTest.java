package dev.frostclient.nativebridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.FileTime;
import java.time.Duration;
import java.time.Instant;
import java.util.List;
import java.util.Random;
import java.util.stream.Stream;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.CleanupMode;
import org.junit.jupiter.api.io.TempDir;

/**
 * Covers every fallback path, plus the real Rust library when the build bundled one.
 *
 * <p>With {@code -PfrostNative=require} (as in CI) the build sets
 * {@code frost.test.requireNative=true} and the native tests fail instead of skipping
 * when the library is missing.
 */
class NativeLoaderTest {
	private static final boolean NATIVE_REQUIRED = Boolean.getBoolean("frost.test.requireNative");

	@TempDir
	Path tempDir;

	private NativeLoader.Config config(boolean disabled, Path explicit, NativePlatform platform) {
		return new NativeLoader.Config(disabled, explicit, tempDir, platform);
	}

	@Test
	void disabledUsesFallback() {
		NativeLoader.Result result = NativeLoader.load(config(true, null, NativePlatform.current()));
		assertFalse(result.isNative());
		assertTrue(result.detail().contains("disabled"), result.detail());
	}

	@Test
	void unknownPlatformUsesFallback() {
		NativeLoader.Result result = NativeLoader.load(config(false, null, NativePlatform.of("SunOS", "sparcv9")));
		assertFalse(result.isNative());
		assertTrue(result.detail().contains("no native library bundled"), result.detail());
	}

	@Test
	void missingExplicitLibraryUsesFallback() {
		Path missing = tempDir.resolve("does-not-exist").resolve(NativePlatform.current().libraryFileName());
		NativeLoader.Result result = NativeLoader.load(config(false, missing, NativePlatform.current()));
		assertFalse(result.isNative());
		assertTrue(result.detail().startsWith("could not load"), result.detail());
	}

	@Test
	void corruptLibraryUsesFallback() throws IOException {
		Path corrupt = tempDir.resolve(NativePlatform.current().libraryFileName());
		Files.writeString(corrupt, "this is not a shared library");
		NativeLoader.Result result = NativeLoader.load(config(false, corrupt, NativePlatform.current()));
		assertFalse(result.isNative());
		assertEquals(NativeCore.Kind.JAVA_FALLBACK, result.core().kind());
	}

	@Test
	void selfTestRefusesWrongResults() {
		assertTrue(NativeLoader.selfTest(JavaFallbackCore.INSTANCE));
		assertFalse(NativeLoader.selfTest(new NativeCore() {
			@Override
			public Kind kind() {
				return Kind.RUST;
			}

			@Override
			public String version() {
				return "wrong";
			}

			@Override
			public long fnv1a64(byte[] data) {
				return 0;
			}

			@Override
			public FrameAnalytics newAnalytics(int capacity, long windowNanos) {
				return JavaFallbackCore.INSTANCE.newAnalytics(capacity - 1, windowNanos);
			}

			@Override
			public SystemTelemetry newTelemetry() {
				return JavaFallbackCore.INSTANCE.newTelemetry();
			}

			@Override
			public String cpuName() {
				return "";
			}
		}));
	}

	@Test
	void oldLibrariesAreDeletedAndNothingElse() throws IOException {
		Path current = library("0123456789abcdef", 30);
		Path old = library("aaaaaaaaaaaaaaaa", 30);
		Path recent = library("bbbbbbbbbbbbbbbb", 1);
		Path other = library("my-own-folder", 30);
		NativeLoader.deleteStale(tempDir, current);
		assertTrue(Files.exists(current) && Files.exists(recent) && Files.exists(other));
		assertFalse(Files.exists(old));
	}

	private Path library(String folder, int ageDays) throws IOException {
		Path dir = Files.createDirectory(tempDir.resolve(folder));
		Files.writeString(dir.resolve("library"), "x");
		Files.setLastModifiedTime(dir, FileTime.from(Instant.now().minus(Duration.ofDays(ageDays))));
		return dir;
	}

	/**
	 * Uses its own extraction directory that JUnit does not delete: Windows keeps a loaded
	 * DLL locked until the JVM exits, so cleanup would fail (observed on the CI runner).
	 */
	@Test
	void bundledLibraryLoadsAndMatchesFallback(@TempDir(cleanup = CleanupMode.NEVER) Path extractionDir) throws IOException {
		boolean bundled = NativeLoader.class.getResource(NativePlatform.current().resourcePath()) != null;
		if (NATIVE_REQUIRED) {
			assertTrue(bundled, "native library required but not bundled at " + NativePlatform.current().resourcePath());
		} else {
			assumeTrue(bundled, "native library not bundled in this build; skipping");
		}

		NativeLoader.Result result = NativeLoader.load(new NativeLoader.Config(false, null, extractionDir, NativePlatform.current()));
		assertTrue(result.isNative(), result.detail());
		assertFalse(result.core().version().isBlank());

		// Extracted into a content-addressed directory: <extractionDir>/<hash>/<library>.
		try (Stream<Path> files = Files.walk(extractionDir)) {
			List<Path> libs = files.filter(p -> p.getFileName().toString().equals(NativePlatform.current().libraryFileName())).toList();
			assertEquals(1, libs.size(), libs.toString());
			assertEquals(extractionDir, libs.get(0).getParent().getParent());
		}

		// Loading again reuses the extracted file and still succeeds.
		assertTrue(NativeLoader.load(new NativeLoader.Config(false, null, extractionDir, NativePlatform.current())).isNative());

		Random random = new Random(1234);
		for (int size : new int[] {0, 1, 7, 64, 4096, 1 << 20}) {
			byte[] data = new byte[size];
			random.nextBytes(data);
			assertEquals(JavaFallbackCore.INSTANCE.fnv1a64(data), result.core().fnv1a64(data), "size " + size);
		}
	}
}
