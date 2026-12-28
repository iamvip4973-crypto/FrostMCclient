package dev.frostclient.core.perf;

/** How the frame time developed: one entry per update of the monitor, oldest first. Immutable. */
public final class FrameHistory {
	static final FrameHistory EMPTY = new FrameHistory(new double[0], new double[0]);

	private final double[] average;
	private final double[] worst;

	private FrameHistory(double[] average, double[] worst) {
		this.average = average;
		this.worst = worst;
	}

	/** A copy with one more entry, without the oldest one if there are more than {@code limit}. */
	FrameHistory with(double averageNanos, double worstNanos, int limit) {
		return new FrameHistory(append(average, averageNanos, limit), append(worst, worstNanos, limit));
	}

	private static double[] append(double[] values, double value, int limit) {
		int kept = Math.min(values.length, limit - 1);
		double[] result = new double[kept + 1];
		System.arraycopy(values, values.length - kept, result, 0, kept);
		result[kept] = value;
		return result;
	}

	public int size() {
		return average.length;
	}

	/** Mean frame time of entry {@code index} in nanoseconds. */
	public double averageNanos(int index) {
		return average[index];
	}

	/** Longest frame of entry {@code index} in nanoseconds. */
	public double worstNanos(int index) {
		return worst[index];
	}
}
