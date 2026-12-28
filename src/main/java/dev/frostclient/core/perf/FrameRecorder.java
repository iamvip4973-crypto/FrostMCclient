package dev.frostclient.core.perf;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;

import dev.frostclient.nativebridge.FrameAnalytics;

/**
 * Takes frame times from the render thread and hands them to one other thread in batches: a
 * bounded ring buffer for a single writer and a single reader, without locks or allocation.
 * When the reader falls behind, new frames are dropped and counted; the writer never waits.
 */
public final class FrameRecorder {
	private static final VarHandle HEAD;
	private static final VarHandle TAIL;

	static {
		try {
			MethodHandles.Lookup lookup = MethodHandles.lookup();
			HEAD = lookup.findVarHandle(FrameRecorder.class, "head", long.class);
			TAIL = lookup.findVarHandle(FrameRecorder.class, "tail", long.class);
		} catch (ReflectiveOperationException e) {
			throw new ExceptionInInitializerError(e);
		}
	}

	private final long[] ring;
	private final int mask;
	/** Frames ever written. Changed by the writer only. */
	private long head;
	/** Frames ever read. Changed by the reader only. */
	private long tail;
	/** The writer's last look at {@link #tail}, so most frames need no shared read. */
	private long knownTail;
	private long lastTime;
	private boolean hasLastTime;
	private volatile long dropped;

	/** @param capacity frames that fit between two {@link #drain} calls, a power of two */
	public FrameRecorder(int capacity) {
		if (Integer.bitCount(capacity) != 1) {
			throw new IllegalArgumentException("capacity must be a power of two");
		}
		this.ring = new long[capacity];
		this.mask = capacity - 1;
	}

	/** Writer: a frame ended at {@code now} ({@link System#nanoTime()}). */
	public void frameEnd(long now) {
		long duration = now - lastTime;
		boolean valid = hasLastTime && duration > 0 && duration <= FrameAnalytics.MAX_FRAME_NANOS;
		lastTime = now;
		hasLastTime = true;
		if (!valid) {
			return;
		}
		long position = head;
		if (position - knownTail >= ring.length) {
			knownTail = (long) TAIL.getAcquire(this);
			if (position - knownTail >= ring.length) {
				dropped++; // only this thread writes it
				return;
			}
		}
		ring[(int) position & mask] = duration;
		HEAD.setRelease(this, position + 1);
	}

	/** Writer: the time until the next frame is not a frame time, for example after a pause. */
	public void interrupt() {
		hasLastTime = false;
	}

	/** Reader: moves up to {@code out.length} waiting frames to {@code out}, oldest first. */
	public int drain(long[] out) {
		long from = tail;
		int count = (int) Math.min((long) HEAD.getAcquire(this) - from, out.length);
		for (int i = 0; i < count; i++) {
			out[i] = ring[(int) (from + i) & mask];
		}
		TAIL.setRelease(this, from + count);
		return count;
	}

	/**
	 * Writer thread only: copies the newest frame times to {@code out}, oldest first, and returns
	 * how many. For a live graph; does not take them away from the reader.
	 */
	public int copyRecent(long[] out) {
		int count = (int) Math.min(head, Math.min(out.length, ring.length));
		for (int i = 0; i < count; i++) {
			out[i] = ring[(int) (head - count + i) & mask];
		}
		return count;
	}

	/** Any thread: frames lost because the reader was too slow. */
	public long dropped() {
		return dropped;
	}
}
