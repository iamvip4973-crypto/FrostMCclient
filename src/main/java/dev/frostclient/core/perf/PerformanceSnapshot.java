package dev.frostclient.core.perf;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

import dev.frostclient.nativebridge.FrameStats;
import dev.frostclient.nativebridge.NativeCore;
import dev.frostclient.nativebridge.SystemSample;

/**
 * One published result of the {@link PerformanceMonitor}. Immutable, so any thread may keep it.
 *
 * @param frames          frame statistics of the window, about the last minute
 * @param history         one entry per second
 * @param system          CPU and memory at the time of the snapshot
 * @param droppedFrames   frames that could not be recorded since the monitor started
 * @param analytics       which implementation calculated {@code frames}
 * @param telemetry       which implementation read {@code system}
 * @param updateNanos     how long the background thread worked for this snapshot
 */
public record PerformanceSnapshot(FrameStats frames, FrameHistory history, SystemSample system, long droppedFrames,
		NativeCore.Kind analytics, NativeCore.Kind telemetry, long updateNanos) {

	/** Plain text for logs and {@code /frost perf}. */
	public List<String> describe() {
		List<String> lines = new ArrayList<>();
		if (frames.frames() == 0) {
			lines.add("No frames recorded yet");
		} else {
			lines.add(String.format(Locale.ROOT, "FPS %.1f average, 1%% low %s, 0.1%% low %s (%d frames in %.1f s)",
					frames.averageFps(), number("%.1f", frames.low1Fps()), number("%.1f", frames.low01Fps()),
					frames.frames(), frames.coveredNanos() / 1e9));
			lines.add(String.format(Locale.ROOT,
					"Frame time ms: average %.2f, median %.2f, p95 %.2f, p99 %.2f, p99.9 %.2f, worst %.2f, deviation %.2f",
					frames.averageNanos() / 1e6, frames.p50Nanos() / 1e6, frames.p95Nanos() / 1e6,
					frames.p99Nanos() / 1e6, frames.p999Nanos() / 1e6, frames.maxNanos() / 1e6,
					frames.standardDeviationNanos() / 1e6));
			lines.add(String.format(Locale.ROOT, "Stutters: %d (%.1f per minute), %.0f ms in total; dropped samples: %d",
					frames.stutters(), frames.stuttersPerMinute(), frames.stutterNanos() / 1e6, droppedFrames));
		}
		lines.add("CPU: game " + number("%.1f%%", system.processCpuLoad() * 100) + ", whole PC "
				+ number("%.1f%%", system.systemCpuLoad() * 100) + " (of all processors)");
		lines.add("Memory: game " + megabytes(system.processWorkingSet()) + " in use, "
				+ megabytes(system.processPrivateBytes()) + " private; PC " + megabytes(system.availableMemory())
				+ " free of " + megabytes(system.totalMemory()));
		lines.add(String.format(Locale.ROOT, "Frost Core: analytics %s, telemetry %s, last update took %.2f ms",
				name(analytics), name(telemetry), updateNanos / 1e6));
		return lines;
	}

	private static String name(NativeCore.Kind kind) {
		return kind == NativeCore.Kind.RUST ? "rust" : "java";
	}

	private static String number(String format, double value) {
		return Double.isNaN(value) ? "n/a" : String.format(Locale.ROOT, format, value);
	}

	private static String megabytes(long bytes) {
		return bytes < 0 ? "n/a" : (bytes >> 20) + " MB";
	}
}
