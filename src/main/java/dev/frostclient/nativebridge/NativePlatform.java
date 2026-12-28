package dev.frostclient.nativebridge;

import java.util.Locale;

/**
 * Identifies the current operating system and CPU architecture in the form used
 * for bundled native libraries: {@code natives/<classifier>/<library file>}.
 *
 * <p>The classifier logic must stay identical to {@code hostClassifier()} in
 * {@code build.gradle}, which decides where the build places the library.
 */
public record NativePlatform(String os, String arch) {
	/** Base name of the native library; the platform adds prefix and suffix. */
	public static final String LIBRARY_NAME = "frost_native";

	/** Detects the platform of the running JVM. */
	public static NativePlatform current() {
		return of(System.getProperty("os.name", ""), System.getProperty("os.arch", ""));
	}

	/** Maps raw {@code os.name} and {@code os.arch} values to a normalized platform. */
	public static NativePlatform of(String osName, String osArch) {
		String os = osName.toLowerCase(Locale.ROOT);
		String arch = osArch.toLowerCase(Locale.ROOT);

		String osPart;
		if (os.startsWith("windows")) {
			osPart = "windows";
		} else if (os.startsWith("mac") || os.startsWith("darwin")) {
			osPart = "macos";
		} else if (os.startsWith("linux")) {
			osPart = "linux";
		} else {
			osPart = "unknown";
		}

		String archPart = switch (arch) {
			case "amd64", "x86_64", "x64" -> "x86_64";
			case "aarch64", "arm64" -> "aarch64";
			default -> "unknown";
		};
		return new NativePlatform(osPart, archPart);
	}

	/** For example {@code windows-x86_64}. */
	public String classifier() {
		return os + "-" + arch;
	}

	/** Platform file name, for example {@code frost_native.dll} or {@code libfrost_native.so}. */
	public String libraryFileName() {
		return switch (os) {
			case "windows" -> LIBRARY_NAME + ".dll";
			case "macos" -> "lib" + LIBRARY_NAME + ".dylib";
			default -> "lib" + LIBRARY_NAME + ".so";
		};
	}

	/** Class path resource where the build bundles the library for this platform. */
	public String resourcePath() {
		return "/natives/" + classifier() + "/" + libraryFileName();
	}

	/** Whether this is a platform we know how to name a library for. */
	public boolean isKnown() {
		return !os.equals("unknown") && !arch.equals("unknown");
	}
}
