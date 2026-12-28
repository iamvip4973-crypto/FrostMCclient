package dev.frostclient.nativebridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.Arrays;

import org.junit.jupiter.api.Test;

/** The Java implementation, with the same cases as {@code native/src/analytics.rs}. */
class FrameAnalyticsTest {
	private static final long MS = 1_000_000;

	private static FrameStats stats(long... frames) {
		JavaFrameAnalytics analytics = new JavaFrameAnalytics(10_000, FrameAnalytics.MAX_WINDOW_NANOS);
		analytics.add(frames, frames.length);
		return analytics.compute();
	}

	private static long[] repeat(long value, int count) {
		long[] frames = new long[count];
		Arrays.fill(frames, value);
		return frames;
	}

	@Test
	void emptyWindowHasNoNumbers() {
		FrameStats stats = stats();
		assertEquals(0, stats.frames());
		assertEquals(0, stats.stutters());
		assertTrue(Double.isNaN(stats.averageFps()));
		assertTrue(Double.isNaN(stats.p50Nanos()));
		assertTrue(Double.isNaN(stats.stuttersPerMinute()));
	}

	@Test
	void knownValues() {
		long[] frames = new long[100];
		for (int i = 0; i < 100; i++) {
			frames[i] = i * 37 % 100 + 1;
		}
		FrameStats stats = stats(frames);
		assertEquals(5050, stats.coveredNanos());
		assertEquals(50.5, stats.averageNanos());
		assertEquals(1, stats.minNanos());
		assertEquals(100, stats.maxNanos());
		assertEquals(50, stats.p50Nanos());
		assertEquals(95, stats.p95Nanos());
		assertEquals(99, stats.p99Nanos());
		assertEquals(100, stats.p999Nanos());
		assertEquals(100, stats.low1Nanos());
		assertTrue(Double.isNaN(stats.low01Nanos()), "needs 1000 frames");
		assertEquals(833.25, stats.varianceNanos2(), 1e-9);
	}

	@Test
	void averageFpsIsFramesPerTimeNotTheMeanOfRates() {
		// 10 ms and 30 ms: 2 frames in 40 ms are 50 FPS; the mean of 100 and 33.3 would be 66.7.
		assertEquals(50, stats(10 * MS, 30 * MS).averageFps(), 1e-9);
	}

	@Test
	void lowsAverageTheSlowestFrames() {
		long[] frames = repeat(10 * MS, 2000);
		Arrays.fill(frames, 100, 118, 20 * MS);
		frames[500] = 50 * MS;
		frames[900] = 70 * MS;
		FrameStats stats = stats(frames);
		assertEquals(24 * MS, stats.low1Nanos());
		assertEquals(60 * MS, stats.low01Nanos());
	}

	@Test
	void stuttersAreCountedAsEvents() {
		long[] frames = repeat(10 * MS, 100);
		frames[20] = 60 * MS;
		frames[60] = 60 * MS;
		frames[61] = 60 * MS;
		frames[90] = 17 * MS;
		FrameStats stats = stats(frames);
		assertEquals(2, stats.stutters());
		assertEquals(180 * MS, stats.stutterNanos());

		long[] change = repeat(2 * MS, 1000);
		Arrays.fill(change, 500, 1000, 17 * MS);
		assertEquals(1, stats(change).stutters());
	}

	@Test
	void windowIsBoundedAndChecksItsInput() {
		JavaFrameAnalytics analytics = new JavaFrameAnalytics(4, FrameAnalytics.MAX_WINDOW_NANOS);
		analytics.add(new long[] {1, 2, 3, 4, 5, 6}, 6);
		assertEquals(4, analytics.compute().frames());
		assertEquals(18, analytics.compute().coveredNanos());
		for (long bad : new long[] {0, -1, Long.MIN_VALUE, Long.MAX_VALUE, FrameAnalytics.MAX_FRAME_NANOS + 1}) {
			assertThrows(IllegalArgumentException.class, () -> analytics.add(new long[] {5, bad}, 2));
		}
		assertThrows(IndexOutOfBoundsException.class, () -> analytics.add(new long[1], 2));
		assertEquals(18, analytics.compute().coveredNanos());
		analytics.reset();
		assertEquals(0, analytics.compute().frames());

		JavaFrameAnalytics timed = new JavaFrameAnalytics(100, 10);
		timed.add(new long[] {4, 4, 4, 50}, 4);
		assertEquals(1, timed.compute().frames());

		assertThrows(IllegalArgumentException.class, () -> new JavaFrameAnalytics(0, 1));
		assertThrows(IllegalArgumentException.class, () -> new JavaFrameAnalytics(1, 0));
		timed.close();
		timed.close();
		assertThrows(IllegalStateException.class, timed::compute);
	}

	@Test
	void telemetryIsPlausible() {
		JavaTelemetry telemetry = new JavaTelemetry();
		assertTrue(Double.isNaN(telemetry.sample().processCpuLoad()), "no interval yet");
		NativeParityTest.checkPlausible(telemetry);
	}
}
