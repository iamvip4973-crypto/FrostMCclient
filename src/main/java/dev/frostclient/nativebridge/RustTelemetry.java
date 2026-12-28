package dev.frostclient.nativebridge;

/** {@link SystemTelemetry} from Windows, read in one native call. */
final class RustTelemetry implements SystemTelemetry {
	/** Must equal {@code telemetry::FIELD_COUNT}. */
	private static final int FIELD_COUNT = 7;

	private long[] last = new long[FIELD_COUNT];
	private long[] now = new long[FIELD_COUNT];

	/** Whether the loaded library can read the counters of this operating system. */
	static boolean isSupported() {
		return FrostNative.telemetryRead(new long[FIELD_COUNT]);
	}

	@Override
	public NativeCore.Kind kind() {
		return NativeCore.Kind.RUST;
	}

	@Override
	public SystemSample sample() {
		if (!FrostNative.telemetryRead(now)) {
			throw new IllegalStateException("telemetry is not supported on this platform");
		}
		// [0] process CPU time, [1] busy and [2] total CPU time of all processors.
		long total = now[2] - last[2];
		boolean known = last[2] != 0 && total > 0;
		SystemSample sample = new SystemSample(
				known ? JavaTelemetry.clamp((double) (now[0] - last[0]) / total) : Double.NaN,
				known ? JavaTelemetry.clamp((double) (now[1] - last[1]) / total) : Double.NaN,
				now[3], now[4], now[5], now[6]);
		long[] previous = last;
		last = now;
		now = previous;
		return sample;
	}
}
