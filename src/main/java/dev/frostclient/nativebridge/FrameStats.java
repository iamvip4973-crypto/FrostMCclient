package dev.frostclient.nativebridge;

/**
 * Frame time statistics of one window. Times are nanoseconds. A value that cannot be given
 * honestly yet is {@code NaN}: everything with no frames, the 1% low below 100 frames and the
 * 0.1% low below 1000. The method is documented in {@code docs/PERFORMANCE.md}.
 *
 * @param frames          number of frames in the window
 * @param coveredNanos    sum of their frame times
 * @param averageNanos    mean frame time
 * @param p50Nanos        median, nearest rank like the other percentiles
 * @param low1Nanos       mean frame time of the slowest 1% of the frames
 * @param low01Nanos      mean frame time of the slowest 0.1% of the frames
 * @param varianceNanos2  population variance, in nanoseconds squared
 * @param stutters        runs of frames that were much slower than the frames before them
 * @param stutterNanos    total time of the frames in those runs
 */
public record FrameStats(long frames, long coveredNanos, double averageNanos, double minNanos, double maxNanos,
		double p50Nanos, double p95Nanos, double p99Nanos, double p999Nanos, double low1Nanos, double low01Nanos,
		double varianceNanos2, long stutters, long stutterNanos) {
	/** Values in the array form used by both implementations. Must equal {@code analytics::FIELD_COUNT}. */
	static final int FIELD_COUNT = 14;

	static FrameStats of(double[] v) {
		return new FrameStats((long) v[0], (long) v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], v[10], v[11],
				(long) v[12], (long) v[13]);
	}

	/** Frames divided by the time they took, which is not the average of momentary FPS values. */
	public double averageFps() {
		return fps(averageNanos);
	}

	/** "1% low": the frame rate of the slowest 1% of the frames. */
	public double low1Fps() {
		return fps(low1Nanos);
	}

	/** "0.1% low": the frame rate of the slowest 0.1% of the frames. */
	public double low01Fps() {
		return fps(low01Nanos);
	}

	public double standardDeviationNanos() {
		return Math.sqrt(varianceNanos2);
	}

	public double stuttersPerMinute() {
		return coveredNanos == 0 ? Double.NaN : stutters * 60e9 / coveredNanos;
	}

	private static double fps(double nanos) {
		return 1e9 / nanos;
	}
}
