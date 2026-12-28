package dev.frostclient.nativebridge;

import java.io.IOException;
import java.io.InputStream;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.DirectoryIteratorException;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.attribute.FileTime;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.time.Duration;
import java.time.Instant;
import java.util.HexFormat;
import java.util.Objects;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * Finds, extracts and loads the Rust library, then verifies it with an ABI
 * handshake. Never throws: every failure becomes a {@link Result} that points
 * at {@link JavaFallbackCore}.
 *
 * <p>Lookup order:
 * <ol>
 *   <li>{@code frost.native.disable=true} skips loading entirely.</li>
 *   <li>{@code frost.native.path=<file>} loads that exact file (development override).</li>
 *   <li>Otherwise the library bundled in the mod jar at
 *       {@link NativePlatform#resourcePath()} is extracted to
 *       {@code <extractionDir>/<content hash>/<library file>} and loaded from there.</li>
 * </ol>
 *
 * <p>The extraction directory is content addressed, so a new build never overwrites a
 * library that another running game instance still holds open (Windows locks loaded DLLs).
 */
public final class NativeLoader {
	/** System property: set to {@code true} to force the Java fallback. */
	public static final String PROPERTY_DISABLE = "frost.native.disable";
	/** System property: absolute path of a library file to load instead of the bundled one. */
	public static final String PROPERTY_PATH = "frost.native.path";

	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/NativeBridge");
	private static final Duration STALE_AFTER = Duration.ofDays(7);
	private static final String STALE_FOLDERS = "[0-9a-f]".repeat(16);

	/** Outcome of the one attempt to use the bundled library, once it was loaded. */
	private static Result loadedBundled;

	private NativeLoader() {
	}

	/**
	 * Inputs to {@link #load(Config)}. Tests build these directly; the game builds them
	 * with {@link #fromSystemProperties(Path)}. {@code explicitLibrary} may be null.
	 */
	public record Config(boolean disabled, Path explicitLibrary, Path extractionDir, NativePlatform platform) {
		public Config {
			Objects.requireNonNull(extractionDir, "extractionDir");
			Objects.requireNonNull(platform, "platform");
		}

		public static Config fromSystemProperties(Path extractionDir) {
			String explicit = System.getProperty(PROPERTY_PATH);
			return new Config(
					Boolean.getBoolean(PROPERTY_DISABLE),
					explicit == null || explicit.isBlank() ? null : Path.of(explicit),
					extractionDir,
					NativePlatform.current());
		}
	}

	/** Outcome of a load attempt: the core to use and a one-line explanation for logs. */
	public record Result(NativeCore core, String detail) {
		public boolean isNative() {
			return core.kind() == NativeCore.Kind.RUST;
		}

		static Result fallback(String reason) {
			return new Result(JavaFallbackCore.INSTANCE, reason);
		}
	}

	/**
	 * Attempts to load the native core. Never throws.
	 *
	 * <p>The library keeps state (analytics windows), and the JVM binds each native method to any
	 * loaded library that has it. Two copies in one process would therefore mix their state, so
	 * the bundled library is loaded once and later calls get the same result.
	 */
	public static synchronized Result load(Config config) {
		if (config.disabled()) {
			return Result.fallback("disabled by -D" + PROPERTY_DISABLE + "=true");
		}

		Path library;
		try {
			library = config.explicitLibrary() != null
					? config.explicitLibrary().toAbsolutePath()
					: extractBundled(config);
		} catch (IOException | RuntimeException e) {
			return Result.fallback("could not prepare native library: " + describe(e));
		}
		if (library == null) {
			return Result.fallback("no native library bundled for " + config.platform().classifier());
		}

		if (loadedBundled != null && config.explicitLibrary() == null) {
			return loadedBundled;
		}
		try {
			System.load(library.toString());
		} catch (UnsatisfiedLinkError | SecurityException e) {
			return Result.fallback("could not load " + library + ": " + describe(e));
		}

		Result result = handshake(library);
		if (config.explicitLibrary() == null) {
			loadedBundled = result;
		}
		return result;
	}

	private static Result handshake(Path library) {
		try {
			int abi = FrostNative.abiVersion();
			if (abi != FrostNative.EXPECTED_ABI_VERSION) {
				return Result.fallback("ABI mismatch in " + library + ": library reports " + abi
						+ ", client expects " + FrostNative.EXPECTED_ABI_VERSION);
			}
			String version = FrostNative.coreVersion();
			NativeCore core = new RustNativeCore(version);
			if (!selfTest(core)) {
				return Result.fallback("self test of " + library + " failed: results differ from Java");
			}
			return new Result(core, "loaded " + library + " (core " + version + ", ABI " + abi + ")");
		} catch (UnsatisfiedLinkError | RuntimeException e) {
			// UnsatisfiedLinkError here means the file loaded but lacks our exports.
			return Result.fallback("handshake with " + library + " failed: " + describe(e));
		}
	}

	/**
	 * Runs every operation once and compares with Java. Proves that all exports exist and agree
	 * before anything depends on them, for example with a library from another build.
	 */
	static boolean selfTest(NativeCore core) {
		long[] frames = new long[1_100];
		for (int i = 0; i < frames.length; i++) {
			frames[i] = 4_000_000L + i * 7_919L % 1_000_000L + (i % 300 == 299 ? 40_000_000L : 0);
		}
		core.newTelemetry().sample();
		core.cpuName();
		// A window smaller than the data, so the ring buffer wraps around.
		return analyse(core, frames).equals(analyse(JavaFallbackCore.INSTANCE, frames));
	}

	private static FrameStats analyse(NativeCore core, long[] frames) {
		try (FrameAnalytics analytics = core.newAnalytics(1_024, FrameAnalytics.MAX_WINDOW_NANOS)) {
			analytics.add(frames, frames.length);
			return analytics.compute();
		}
	}

	/**
	 * Deletes libraries that older builds left beside {@code current}. Only folders with the
	 * name of a content hash that were not used for a week: another running game may be about
	 * to load a younger one. A file that is in use cannot be deleted on Windows and stays.
	 */
	static void deleteStale(Path extractionDir, Path current) {
		Instant now = Instant.now();
		Instant limit = now.minus(STALE_AFTER);
		try (DirectoryStream<Path> folders = Files.newDirectoryStream(extractionDir, STALE_FOLDERS)) {
			Files.setLastModifiedTime(current, FileTime.from(now)); // marks it as used
			for (Path folder : folders) {
				if (folder.equals(current) || !Files.isDirectory(folder, LinkOption.NOFOLLOW_LINKS)
						|| Files.getLastModifiedTime(folder).toInstant().isAfter(limit)) {
					continue;
				}
				try {
					try (DirectoryStream<Path> files = Files.newDirectoryStream(folder)) {
						for (Path file : files) {
							Files.delete(file);
						}
					}
					Files.delete(folder);
				} catch (IOException | DirectoryIteratorException e) {
					// Another running game may still hold this one; the other folders can go.
					LOGGER.debug("Could not delete old native library folder {}", folder, e);
				}
			}
		} catch (IOException | DirectoryIteratorException | SecurityException e) {
			// Only disk space is at stake; the next start tries again.
			LOGGER.debug("Could not delete old native libraries in {}", extractionDir, e);
		}
	}

	/** Returns the extracted library path, or {@code null} if none is bundled for this platform. */
	private static Path extractBundled(Config config) throws IOException {
		NativePlatform platform = config.platform();
		if (!platform.isKnown()) {
			return null;
		}

		byte[] bytes;
		try (InputStream in = NativeLoader.class.getResourceAsStream(platform.resourcePath())) {
			if (in == null) {
				return null;
			}
			bytes = in.readAllBytes();
		}

		String hash = sha256Prefix(bytes);
		Path dir = config.extractionDir().resolve(hash);
		Path target = dir.resolve(platform.libraryFileName());

		if (Files.isRegularFile(target) && Files.size(target) == bytes.length
				&& sha256Prefix(Files.readAllBytes(target)).equals(hash)) {
			deleteStale(config.extractionDir(), dir);
			return target;
		}

		Files.createDirectories(dir);
		Path temp = Files.createTempFile(dir, platform.libraryFileName(), ".tmp");
		try {
			Files.write(temp, bytes);
			try {
				Files.move(temp, target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
			} catch (AtomicMoveNotSupportedException e) {
				Files.move(temp, target, StandardCopyOption.REPLACE_EXISTING);
			}
		} finally {
			Files.deleteIfExists(temp);
		}
		deleteStale(config.extractionDir(), dir);
		return target;
	}

	private static String sha256Prefix(byte[] bytes) {
		try {
			byte[] digest = MessageDigest.getInstance("SHA-256").digest(bytes);
			return HexFormat.of().formatHex(digest, 0, 8);
		} catch (NoSuchAlgorithmException e) {
			// Every Java SE implementation is required to provide SHA-256.
			throw new IllegalStateException(e);
		}
	}

	private static String describe(Throwable t) {
		return t.getClass().getSimpleName() + ": " + t.getMessage();
	}
}
