package dev.frostclient.nativebridge;

import java.util.Objects;

/** Pure Java implementation of {@link NativeCore}. Always available. */
public final class JavaFallbackCore implements NativeCore {
	public static final JavaFallbackCore INSTANCE = new JavaFallbackCore();

	private static final long FNV_OFFSET_BASIS = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x00000100000001b3L;

	private JavaFallbackCore() {
	}

	@Override
	public Kind kind() {
		return Kind.JAVA_FALLBACK;
	}

	@Override
	public String version() {
		return "java-fallback";
	}

	@Override
	public long fnv1a64(byte[] data) {
		Objects.requireNonNull(data, "data");
		long hash = FNV_OFFSET_BASIS;
		for (byte b : data) {
			hash ^= b & 0xffL;
			hash *= FNV_PRIME;
		}
		return hash;
	}

	@Override
	public FrameAnalytics newAnalytics(int capacity, long windowNanos) {
		return new JavaFrameAnalytics(capacity, windowNanos);
	}

	@Override
	public SystemTelemetry newTelemetry() {
		return new JavaTelemetry();
	}

	/** Windows tells the family and model this way, but not the marketing name. */
	@Override
	public String cpuName() {
		return Objects.requireNonNullElse(System.getenv("PROCESSOR_IDENTIFIER"), "");
	}
}
