package dev.frostclient.nativebridge;

/**
 * Reads {@link SystemSample}s. CPU loads are averages since the previous call, so the first
 * sample has none. Not thread safe. Holds no resources.
 */
public interface SystemTelemetry {
	NativeCore.Kind kind();

	SystemSample sample();
}
