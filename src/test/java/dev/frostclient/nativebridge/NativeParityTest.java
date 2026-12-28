package dev.frostclient.nativebridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;

import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.CleanupMode;
import org.junit.jupiter.api.io.TempDir;

/** The real library over JNI: same results as Java, and wrong use is an exception, not a crash. */
class NativeParityTest {
	private static NativeCore rust;

	@BeforeAll
	static void load(@TempDir(cleanup = CleanupMode.NEVER) Path dir) {
		NativeLoader.Result result = NativeLoader.load(new NativeLoader.Config(false, null, dir, NativePlatform.current()));
		if (!Boolean.getBoolean("frost.test.requireNative")) {
			assumeTrue(result.isNative(), "native library not bundled in this build; skipping");
		}
		assertTrue(result.isNative(), result.detail());
		rust = result.core();
	}

	@Test
	void analyticsAreBitIdentical() {
		Random random = new Random(42);
		for (int round = 0; round < 200; round++) {
			int capacity = 1 + random.nextInt(5000);
			long window = 1 + random.nextLong(60_000_000_000L);
			try (FrameAnalytics a = rust.newAnalytics(capacity, window);
					FrameAnalytics b = JavaFallbackCore.INSTANCE.newAnalytics(capacity, window)) {
				assertEquals(NativeCore.Kind.RUST, a.kind());
				for (int part = 0; part < 4; part++) {
					long[] frames = new long[random.nextInt(3000)];
					for (int i = 0; i < frames.length; i++) {
						frames[i] = Math.max(1, (long) (16e6 + random.nextGaussian() * 3e6));
						if (random.nextInt(200) == 0) {
							frames[i] += random.nextLong(300_000_000L);
						}
					}
					int count = frames.length == 0 ? 0 : random.nextInt(frames.length + 1);
					a.add(frames, count);
					b.add(frames, count);
					assertEquals(b.compute(), a.compute());
				}
				a.reset();
				assertEquals(0, a.compute().frames());
			}
		}
	}

	@Test
	void wrongUseIsAnExceptionNotACrash() {
		for (long handle : new long[] {0, 1, -1, Long.MIN_VALUE, Long.MAX_VALUE}) {
			assertThrows(RuntimeException.class, () -> FrostNative.analyticsAdd(handle, new long[] {1}, 1));
			assertThrows(RuntimeException.class, () -> FrostNative.analyticsCompute(handle, new double[FrameStats.FIELD_COUNT]));
			assertThrows(RuntimeException.class, () -> FrostNative.analyticsReset(handle));
			assertThrows(RuntimeException.class, () -> FrostNative.analyticsDestroy(handle));
		}
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsCreate(-1, 1));
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsCreate(Integer.MAX_VALUE, 1));
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsCreate(1, 0));

		long handle = FrostNative.analyticsCreate(16, 1_000);
		assertNotEquals(0, handle);
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsAdd(handle, null, 1));
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsAdd(handle, new long[2], 3));
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsAdd(handle, new long[2], -1));
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsAdd(handle, new long[] {0}, 1));
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsCompute(handle, null));
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsCompute(handle, new double[FrameStats.FIELD_COUNT - 1]));
		assertThrows(RuntimeException.class, () -> FrostNative.telemetryRead(new long[1]));
		// Still usable after all of that.
		FrostNative.analyticsAdd(handle, new long[] {7}, 1);
		double[] out = new double[FrameStats.FIELD_COUNT];
		FrostNative.analyticsCompute(handle, out);
		assertEquals(7, out[1]);
		FrostNative.analyticsDestroy(handle);
		assertThrows(RuntimeException.class, () -> FrostNative.analyticsDestroy(handle));
	}

	@Test
	void sessionsAreLimitedAndReleased() {
		for (int i = 0; i < 1_000; i++) {
			rust.newAnalytics(1 << 16, 1_000).close();
		}
		List<FrameAnalytics> open = new ArrayList<>();
		RuntimeException refused = assertThrows(RuntimeException.class, () -> {
			for (int i = 0; i < 100; i++) {
				open.add(rust.newAnalytics(16, 1_000));
			}
		});
		assertTrue(refused.getMessage().contains("sessions"), refused.getMessage());
		assertFalse(open.isEmpty());
		open.forEach(FrameAnalytics::close);
		open.forEach(FrameAnalytics::close);
		rust.newAnalytics(16, 1_000).close();
	}

	@Test
	void telemetryIsPlausible() {
		checkPlausible(rust.newTelemetry());
	}

	static void checkPlausible(SystemTelemetry telemetry) {
		telemetry.sample();
		long end = System.nanoTime() + 300_000_000L;
		long work = 1;
		while (System.nanoTime() < end) {
			work = work * 31 + 7;
		}
		SystemSample sample = telemetry.sample();
		assertTrue(sample.processCpuLoad() > 0 && sample.processCpuLoad() <= 1, sample + " " + (work & 1));
		assertTrue(Double.isNaN(sample.systemCpuLoad()) || sample.systemCpuLoad() >= 0 && sample.systemCpuLoad() <= 1,
				sample.toString());
		assertTrue(sample.processPrivateBytes() > 0, sample.toString());
		assertTrue(sample.availableMemory() > 0 && sample.availableMemory() <= sample.totalMemory(), sample.toString());
	}
}
