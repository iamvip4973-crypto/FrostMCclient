package dev.frostclient.nativebridge;

/**
 * Statistics over the most recent frames, bounded in frames and in time. Not thread safe:
 * one thread owns an instance and closes it.
 */
public interface FrameAnalytics extends AutoCloseable {
	/** Longest accepted frame time. Must equal {@code analytics::MAX_FRAME_NANOS}. */
	long MAX_FRAME_NANOS = 60_000_000_000L;
	/** Upper limits of a window. Must equal {@code analytics::MAX_CAPACITY} and {@code MAX_WINDOW_NANOS}. */
	int MAX_CAPACITY = 1 << 20;
	long MAX_WINDOW_NANOS = 3_600_000_000_000L;

	/** Which implementation is answering. */
	NativeCore.Kind kind();

	/**
	 * Adds the first {@code count} values of {@code frames}, oldest first. Each must be 1 to
	 * {@link #MAX_FRAME_NANOS}.
	 */
	void add(long[] frames, int count);

	FrameStats compute();

	/** Forgets all frames. */
	void reset();

	/** Frees the memory. Closing twice is harmless; using a closed instance is an error. */
	@Override
	void close();
}
