package dev.frostclient.nativebridge;

import java.util.Arrays;
import java.util.Objects;

/**
 * Java twin of {@code native/src/analytics.rs}. Both return bit-identical results, so keep the
 * order of the floating point operations the same when you change one of them.
 */
final class JavaFrameAnalytics implements FrameAnalytics {
	private static final double STUTTER_FACTOR = 2.0;
	private static final double STUTTER_MIN_EXTRA_NANOS = 8_000_000.0;
	private static final double REFERENCE_WEIGHT = 1.0 / 16.0;
	private static final double REFERENCE_CLAMP = 4.0;

	private final long windowNanos;
	/** Ring buffer; {@code start} is the oldest frame. */
	private long[] ring;
	private long[] sorted;
	private int start;
	private int length;
	private long covered;

	JavaFrameAnalytics(int capacity, long windowNanos) {
		if (capacity < 1 || capacity > MAX_CAPACITY) {
			throw new IllegalArgumentException("window capacity must be 1 to " + MAX_CAPACITY + " frames");
		}
		if (windowNanos < 1 || windowNanos > MAX_WINDOW_NANOS) {
			throw new IllegalArgumentException("window length must be 1 to " + MAX_WINDOW_NANOS + " ns");
		}
		this.windowNanos = windowNanos;
		this.ring = new long[capacity];
		this.sorted = new long[capacity];
	}

	@Override
	public NativeCore.Kind kind() {
		return NativeCore.Kind.JAVA_FALLBACK;
	}

	@Override
	public void add(long[] frames, int count) {
		Objects.checkFromIndexSize(0, count, frames.length);
		checkOpen();
		for (int i = 0; i < count; i++) {
			if (frames[i] < 1 || frames[i] > MAX_FRAME_NANOS) {
				throw new IllegalArgumentException("frame time " + frames[i] + " ns is out of range");
			}
		}
		for (int i = 0; i < count; i++) {
			if (length == ring.length) {
				dropOldest();
			}
			ring[(start + length) % ring.length] = frames[i];
			length++;
			covered += frames[i];
			while (covered > windowNanos && length > 1) {
				dropOldest();
			}
		}
	}

	private void dropOldest() {
		covered -= ring[start];
		start = (start + 1) % ring.length;
		length--;
	}

	@Override
	public FrameStats compute() {
		checkOpen();
		double[] out = new double[FrameStats.FIELD_COUNT];
		Arrays.fill(out, Double.NaN);
		int n = length;
		out[0] = n;
		out[1] = covered;
		out[12] = 0;
		out[13] = 0;
		if (n == 0) {
			return FrameStats.of(out);
		}

		int first = Math.min(ring.length - start, n);
		System.arraycopy(ring, start, sorted, 0, first);
		System.arraycopy(ring, 0, sorted, first, n - first);
		Arrays.sort(sorted, 0, n);

		double mean = (double) covered / n;
		double median = percentile(n, 500);
		out[2] = mean;
		out[3] = sorted[0];
		out[4] = sorted[n - 1];
		out[5] = median;
		out[6] = percentile(n, 950);
		out[7] = percentile(n, 990);
		out[8] = percentile(n, 999);
		out[9] = slowestMean(n, 100);
		out[10] = slowestMean(n, 1000);

		double squares = 0;
		double reference = median;
		int stutters = 0;
		long stutterNanos = 0;
		boolean inStutter = false;
		int index = start;
		for (int i = 0; i < n; i++) {
			long frame = ring[index];
			if (++index == ring.length) {
				index = 0;
			}
			double difference = frame - mean;
			squares += difference * difference;

			boolean slow = frame > reference * STUTTER_FACTOR && frame > reference + STUTTER_MIN_EXTRA_NANOS;
			if (slow) {
				stutterNanos += frame;
				if (!inStutter) {
					stutters++;
				}
			}
			inStutter = slow;
			reference += (Math.min(frame, reference * REFERENCE_CLAMP) - reference) * REFERENCE_WEIGHT;
		}
		out[11] = squares / n;
		out[12] = stutters;
		out[13] = stutterNanos;
		return FrameStats.of(out);
	}

	/** Nearest rank: the smallest value that at least permille/1000 of all values do not exceed. */
	private double percentile(int n, int permille) {
		return sorted[(int) (((long) n * permille + 999) / 1000) - 1];
	}

	private double slowestMean(int n, int part) {
		if (n < part) {
			return Double.NaN;
		}
		int count = (n + part - 1) / part;
		long sum = 0;
		for (int i = n - count; i < n; i++) {
			sum += sorted[i];
		}
		return (double) sum / count;
	}

	@Override
	public void reset() {
		checkOpen();
		start = 0;
		length = 0;
		covered = 0;
	}

	@Override
	public void close() {
		ring = null;
		sorted = null;
	}

	private void checkOpen() {
		if (ring == null) {
			throw new IllegalStateException("analytics are closed");
		}
	}
}
