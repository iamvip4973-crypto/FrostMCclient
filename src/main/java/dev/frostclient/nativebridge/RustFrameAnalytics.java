package dev.frostclient.nativebridge;

import java.util.Objects;

/**
 * {@link FrameAnalytics} in native memory. The handle is checked on the Rust side, so a wrong
 * one is an exception, never a crash.
 */
final class RustFrameAnalytics implements FrameAnalytics {
	private final double[] out = new double[FrameStats.FIELD_COUNT];
	/** 0 when closed; Rust never hands out 0. */
	private long handle;

	RustFrameAnalytics(int capacity, long windowNanos) {
		this.handle = FrostNative.analyticsCreate(capacity, windowNanos);
	}

	@Override
	public NativeCore.Kind kind() {
		return NativeCore.Kind.RUST;
	}

	@Override
	public void add(long[] frames, int count) {
		Objects.checkFromIndexSize(0, count, frames.length);
		if (count > 0) {
			FrostNative.analyticsAdd(handle, frames, count);
		}
	}

	@Override
	public FrameStats compute() {
		FrostNative.analyticsCompute(handle, out);
		return FrameStats.of(out);
	}

	@Override
	public void reset() {
		FrostNative.analyticsReset(handle);
	}

	@Override
	public void close() {
		long closing = handle;
		handle = 0;
		if (closing != 0) {
			FrostNative.analyticsDestroy(closing);
		}
	}
}
