package dev.frostclient.core.perf;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import dev.frostclient.nativebridge.FrameAnalytics;
import dev.frostclient.nativebridge.FrameStats;
import dev.frostclient.nativebridge.NativeCore;
import dev.frostclient.nativebridge.SystemSample;
import dev.frostclient.nativebridge.SystemTelemetry;

/**
 * Frost Core's performance data for the rest of Frost. Features that show it call
 * {@link #acquire()} and read {@link #snapshot()}; a module does
 * {@code context.onCleanup(monitor.acquire())}.
 *
 * <p>It works only while somebody uses it: without users there is no thread, no buffer and no
 * sampling. With users, the render thread stores one number per frame and a single background
 * thread wakes up once per second to do everything else (ADR-0024).
 */
public final class PerformanceMonitor {
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/Perf");

	/** Timing and limits. Use {@link #DEFAULT}; tests use shorter intervals. */
	public record Config(long intervalNanos, long windowNanos, int windowFrames, int recorderFrames, int historyEntries) {
		/** One update per second over the last minute; enough buffer for 8000 FPS. */
		public static final Config DEFAULT = new Config(1_000_000_000L, 60_000_000_000L, 1 << 16, 1 << 13, 120);
	}

	private final NativeCore core;
	private final Config config;
	private int users;
	/** The running worker, or null. Written under the lock, read by the render thread. */
	private volatile Worker worker;
	private volatile PerformanceSnapshot snapshot;

	public PerformanceMonitor(NativeCore core, Config config) {
		this.core = core;
		this.config = config;
	}

	/**
	 * Starts measuring if nobody else did. Close the result to stop again; closing it twice is
	 * harmless. Any thread.
	 */
	public synchronized AutoCloseable acquire() {
		if (users++ == 0) {
			snapshot = null;
			worker = new Worker();
			worker.thread.start();
		}
		return new AutoCloseable() {
			private boolean closed;

			@Override
			public void close() {
				synchronized (PerformanceMonitor.this) {
					if (!closed) {
						closed = true;
						release();
					}
				}
			}
		};
	}

	private void release() {
		if (--users == 0 && worker != null) {
			// Does not wait: the worker ends by itself and frees its own memory.
			worker.stop.countDown();
			worker = null;
		}
	}

	/** Stops measuring for good and waits a moment for the background thread. Any thread. */
	public void shutdown() {
		Worker stopping;
		synchronized (this) {
			stopping = worker;
			worker = null;
		}
		if (stopping == null) {
			return;
		}
		stopping.stop.countDown();
		try {
			if (!stopping.thread.join(java.time.Duration.ofSeconds(2))) {
				LOGGER.warn("The performance monitor did not stop in time");
			}
		} catch (InterruptedException e) {
			Thread.currentThread().interrupt();
		}
	}

	public boolean isRunning() {
		return worker != null;
	}

	/** The newest result, or {@code null} during the first second. Any thread. */
	public PerformanceSnapshot snapshot() {
		return snapshot;
	}

	/** Render thread: a frame that should be measured has ended. */
	public void frameEnd() {
		Worker current = worker;
		if (current != null) {
			current.recorder.frameEnd(System.nanoTime());
		}
	}

	/** Render thread: the next frame time is not meaningful (menu, loading, minimized window). */
	public void interrupt() {
		Worker current = worker;
		if (current != null) {
			current.recorder.interrupt();
		}
	}

	/** Render thread: copies the newest frame times, see {@link FrameRecorder#copyRecent}. */
	public int copyRecentFrames(long[] out) {
		Worker current = worker;
		return current == null ? 0 : current.recorder.copyRecent(out);
	}

	/** Forgets all frames, for example when another world is opened. Takes effect with the next update. */
	public void reset() {
		Worker current = worker;
		if (current != null) {
			current.resetRequested = true;
		}
	}

	/** One measuring session. Has its own recorder, so an old worker never meets a new one. */
	private final class Worker implements Runnable {
		final FrameRecorder recorder = new FrameRecorder(config.recorderFrames());
		final CountDownLatch stop = new CountDownLatch(1);
		final Thread thread = new Thread(this, "Frost performance monitor");
		volatile boolean resetRequested;

		private final long[] batch = new long[1024];
		private FrameHistory history = FrameHistory.EMPTY;

		Worker() {
			thread.setDaemon(true);
			thread.setPriority(Thread.MIN_PRIORITY + 1);
		}

		@Override
		public void run() {
			try (FrameAnalytics analytics = core.newAnalytics(config.windowFrames(), config.windowNanos())) {
				SystemTelemetry telemetry = core.newTelemetry();
				telemetry.sample(); // starts the first CPU interval
				while (!stop.await(config.intervalNanos(), TimeUnit.NANOSECONDS)) {
					update(analytics, telemetry);
				}
			} catch (InterruptedException e) {
				LOGGER.debug("Performance monitor interrupted", e);
			} catch (RuntimeException | LinkageError | OutOfMemoryError e) {
				LOGGER.error("The performance monitor failed and is off until it is started again", e);
			} finally {
				synchronized (PerformanceMonitor.this) {
					if (worker == this) {
						worker = null; // nobody would empty the recorder any more
						snapshot = null;
					}
				}
			}
		}

		private void update(FrameAnalytics analytics, SystemTelemetry telemetry) {
			long start = System.nanoTime();
			boolean reset = resetRequested;
			if (reset) {
				resetRequested = false;
				analytics.reset();
				history = FrameHistory.EMPTY;
			}
			long sum = 0;
			long worst = 0;
			long total = 0;
			int count;
			// Bounded, so a writer that never pauses cannot keep this thread here.
			int rounds = config.recorderFrames() / batch.length + 1;
			while (rounds-- > 0 && (count = recorder.drain(batch)) > 0) {
				if (reset) {
					continue; // frames from before the reset
				}
				analytics.add(batch, count);
				for (int i = 0; i < count; i++) {
					sum += batch[i];
					worst = Math.max(worst, batch[i]);
				}
				total += count;
			}
			if (total > 0) {
				history = history.with((double) sum / total, worst, config.historyEntries());
			}
			FrameStats frames = analytics.compute();
			SystemSample system = telemetry.sample();
			PerformanceSnapshot result = new PerformanceSnapshot(frames, history, system, recorder.dropped(),
					analytics.kind(), telemetry.kind(), System.nanoTime() - start);
			synchronized (PerformanceMonitor.this) {
				if (worker == this) {
					snapshot = result;
				}
			}
		}
	}
}
