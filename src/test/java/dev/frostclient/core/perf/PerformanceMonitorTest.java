package dev.frostclient.core.perf;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.Arrays;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.BooleanSupplier;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

import dev.frostclient.nativebridge.FrameAnalytics;
import dev.frostclient.nativebridge.FrameStats;
import dev.frostclient.nativebridge.JavaFallbackCore;
import dev.frostclient.nativebridge.NativeCore;
import dev.frostclient.nativebridge.SystemTelemetry;

@Timeout(30)
class PerformanceMonitorTest {
	private static final PerformanceMonitor.Config FAST =
			new PerformanceMonitor.Config(5_000_000L, 60_000_000_000L, 4096, 1024, 10);

	/** Java core that counts open analytics and can be told to fail. */
	private static final class CountingCore implements NativeCore {
		final AtomicInteger open = new AtomicInteger();
		volatile boolean fail;

		@Override
		public Kind kind() {
			return Kind.JAVA_FALLBACK;
		}

		@Override
		public String version() {
			return "test";
		}

		@Override
		public long fnv1a64(byte[] data) {
			return 0;
		}

		@Override
		public SystemTelemetry newTelemetry() {
			return JavaFallbackCore.INSTANCE.newTelemetry();
		}

		@Override
		public String cpuName() {
			return "";
		}

		@Override
		public FrameAnalytics newAnalytics(int capacity, long windowNanos) {
			FrameAnalytics java = JavaFallbackCore.INSTANCE.newAnalytics(capacity, windowNanos);
			open.incrementAndGet();
			return new FrameAnalytics() {
				@Override
				public Kind kind() {
					return java.kind();
				}

				@Override
				public void add(long[] frames, int count) {
					java.add(frames, count);
				}

				@Override
				public FrameStats compute() {
					if (fail) {
						throw new IllegalStateException("simulated failure");
					}
					return java.compute();
				}

				@Override
				public void reset() {
					java.reset();
				}

				@Override
				public void close() {
					java.close();
					open.decrementAndGet();
				}
			};
		}
	}

	private static void until(BooleanSupplier condition) throws InterruptedException {
		while (!condition.getAsBoolean()) {
			Thread.sleep(1);
		}
	}

	private static long threads() {
		return Thread.getAllStackTraces().keySet().stream().filter(t -> t.getName().startsWith("Frost perf")).count();
	}

	@Test
	void recorderKeepsOrderAndSkipsInterruptions() {
		FrameRecorder recorder = new FrameRecorder(8);
		long[] out = new long[8];
		recorder.frameEnd(1_000); // no frame yet, only a start
		recorder.frameEnd(1_010);
		recorder.frameEnd(1_030);
		recorder.interrupt();
		recorder.frameEnd(9_000);
		recorder.frameEnd(9_005);
		recorder.frameEnd(9_005); // a clock that stands still is not a frame
		assertEquals(3, recorder.drain(out));
		assertArrayEquals(new long[] {10, 20, 5}, Arrays.copyOf(out, 3));
		assertEquals(0, recorder.drain(out));

		long[] recent = new long[2];
		assertEquals(2, recorder.copyRecent(recent));
		assertArrayEquals(new long[] {20, 5}, recent);
	}

	@Test
	void fullRecorderDropsAndCounts() {
		FrameRecorder recorder = new FrameRecorder(8);
		for (int i = 0; i <= 20; i++) {
			recorder.frameEnd(100 + i);
		}
		assertEquals(12, recorder.dropped());
		assertEquals(8, recorder.drain(new long[100]));
		recorder.frameEnd(200);
		assertEquals(1, recorder.drain(new long[100]), "works again after the reader caught up");
	}

	@Test
	void recorderLosesNothingBetweenThreads() throws InterruptedException {
		FrameRecorder recorder = new FrameRecorder(1024);
		int frames = 2_000_000;
		Thread writer = new Thread(() -> {
			long time = 1;
			recorder.frameEnd(time);
			for (int i = 1; i <= frames; i++) {
				time += 1 + i % 1000;
				recorder.frameEnd(time);
			}
		});
		writer.start();
		long[] out = new long[300];
		long received = 0;
		long previous = -1;
		boolean finished;
		do {
			finished = !writer.isAlive();
			int count;
			while ((count = recorder.drain(out)) > 0) {
				for (int i = 0; i < count; i++) {
					assertTrue(out[i] >= 1 && out[i] <= 1000, "torn or stale value " + out[i]);
					if (recorder.dropped() == 0 && previous > 0) {
						assertEquals(previous % 1000 + 1, out[i]);
					}
					previous = out[i];
				}
				received += count;
			}
		} while (!finished);
		assertEquals(frames, received + recorder.dropped());
	}

	@Test
	void runsOnlyWhileUsedAndFreesEverything() throws Exception {
		CountingCore core = new CountingCore();
		PerformanceMonitor monitor = new PerformanceMonitor(core, FAST);
		monitor.frameEnd(); // harmless while off
		assertFalse(monitor.isRunning());
		assertNull(monitor.snapshot());

		AutoCloseable first = monitor.acquire();
		AutoCloseable second = monitor.acquire();
		assertEquals(1, threads());
		until(() -> {
			monitor.frameEnd();
			PerformanceSnapshot snapshot = monitor.snapshot();
			return snapshot != null && snapshot.frames().frames() > 100;
		});
		PerformanceSnapshot snapshot = monitor.snapshot();
		assertTrue(snapshot.history().size() >= 1 && snapshot.history().size() <= 10);
		assertTrue(snapshot.history().worstNanos(0) >= snapshot.history().averageNanos(0));
		assertTrue(snapshot.describe().size() >= 5, snapshot.describe().toString());
		assertTrue(monitor.copyRecentFrames(new long[16]) == 16);

		first.close();
		first.close(); // twice counts once
		assertTrue(monitor.isRunning());
		second.close();
		assertFalse(monitor.isRunning());
		until(() -> core.open.get() == 0 && threads() == 0);
	}

	@Test
	void resetStartsAgain() throws Exception {
		CountingCore core = new CountingCore();
		PerformanceMonitor monitor = new PerformanceMonitor(core, FAST);
		monitor.acquire();
		until(() -> {
			monitor.frameEnd();
			return monitor.snapshot() != null && monitor.snapshot().frames().frames() > 50;
		});
		monitor.reset();
		until(() -> monitor.snapshot().frames().frames() == 0);
		assertEquals(0, monitor.snapshot().history().size());
		monitor.shutdown();
		assertEquals(0, core.open.get(), "shutdown waits for the worker");
		assertFalse(monitor.isRunning());
	}

	@Test
	void quickRestartsDoNotLeak() throws Exception {
		CountingCore core = new CountingCore();
		PerformanceMonitor monitor = new PerformanceMonitor(core, FAST);
		for (int i = 0; i < 200; i++) {
			monitor.acquire().close();
		}
		until(() -> core.open.get() == 0 && threads() == 0);
	}

	@Test
	void failureTurnsTheMonitorOffCleanly() throws Exception {
		CountingCore core = new CountingCore();
		core.fail = true;
		PerformanceMonitor monitor = new PerformanceMonitor(core, FAST);
		AutoCloseable user = monitor.acquire();
		until(() -> !monitor.isRunning());
		monitor.frameEnd();
		until(() -> core.open.get() == 0);
		user.close();

		core.fail = false;
		monitor.acquire();
		until(() -> monitor.snapshot() != null);
		assertNotNull(monitor.snapshot().system());
		monitor.shutdown();
	}
}
