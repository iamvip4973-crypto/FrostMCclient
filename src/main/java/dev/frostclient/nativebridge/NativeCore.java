package dev.frostclient.nativebridge;

/**
 * Operations offered by the native core. Every operation has a Rust
 * implementation ({@link RustNativeCore}) and a Java one ({@link JavaFallbackCore})
 * that must return identical results; parity is enforced by tests.
 */
public interface NativeCore {
	/** Which implementation is answering. */
	Kind kind();

	/** Human readable version of the implementation, for logs and diagnostics. */
	String version();

	/**
	 * 64-bit FNV-1a hash of {@code data}. Used in Milestone 1 as the JNI round-trip
	 * probe; not a cryptographic hash.
	 */
	long fnv1a64(byte[] data);

	/**
	 * New frame statistics over at most {@code capacity} frames and {@code windowNanos} of time.
	 * The caller closes them.
	 */
	FrameAnalytics newAnalytics(int capacity, long windowNanos);

	/** New reader for CPU and memory use. */
	SystemTelemetry newTelemetry();

	/** Processor name, or an empty string if it is not known. */
	String cpuName();

	enum Kind {
		/** The Rust library is loaded and answering. */
		RUST,
		/** Pure Java implementation, used when the Rust library is unavailable. */
		JAVA_FALLBACK
	}
}
