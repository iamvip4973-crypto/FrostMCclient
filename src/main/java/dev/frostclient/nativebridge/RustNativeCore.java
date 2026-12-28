package dev.frostclient.nativebridge;

import java.util.Objects;

/**
 * {@link NativeCore} backed by the Rust library. Only {@link NativeLoader} creates
 * instances, and only after the library loaded and passed the ABI handshake.
 */
final class RustNativeCore implements NativeCore {
	private final String version;

	RustNativeCore(String version) {
		this.version = version;
	}

	@Override
	public Kind kind() {
		return Kind.RUST;
	}

	@Override
	public String version() {
		return version;
	}

	@Override
	public long fnv1a64(byte[] data) {
		// Null would reach Rust as a null jbyteArray; reject it on the Java side instead.
		Objects.requireNonNull(data, "data");
		return FrostNative.fnv1a64(data);
	}

	@Override
	public FrameAnalytics newAnalytics(int capacity, long windowNanos) {
		return new RustFrameAnalytics(capacity, windowNanos);
	}

	@Override
	public SystemTelemetry newTelemetry() {
		return RustTelemetry.isSupported() ? new RustTelemetry() : JavaFallbackCore.INSTANCE.newTelemetry();
	}

	@Override
	public String cpuName() {
		return FrostNative.cpuName();
	}
}
