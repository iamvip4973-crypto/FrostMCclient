package dev.frostclient.nativebridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

class FailoverCoreTest {
	/** Pretends to be the Rust core but fails every call. */
	private static class BrokenCore implements NativeCore {
		int calls;
		int closed;

		@Override
		public Kind kind() {
			return Kind.RUST;
		}

		@Override
		public String version() {
			return "broken";
		}

		@Override
		public long fnv1a64(byte[] data) {
			calls++;
			throw new RuntimeException("simulated native failure");
		}

		@Override
		public FrameAnalytics newAnalytics(int capacity, long windowNanos) {
			return new BrokenAnalytics(this);
		}

		@Override
		public SystemTelemetry newTelemetry() {
			return new SystemTelemetry() {
				@Override
				public Kind kind() {
					return Kind.RUST;
				}

				@Override
				public SystemSample sample() {
					throw new UnsatisfiedLinkError("simulated missing export");
				}
			};
		}

		@Override
		public String cpuName() {
			throw new RuntimeException("simulated native failure");
		}
	}

	/** Accepts one batch, then fails, like a native panic in the middle of a session. */
	private static final class BrokenAnalytics implements FrameAnalytics {
		private final BrokenCore core;

		BrokenAnalytics(BrokenCore core) {
			this.core = core;
		}

		@Override
		public NativeCore.Kind kind() {
			return NativeCore.Kind.RUST;
		}

		@Override
		public void add(long[] frames, int count) {
			if (core.calls++ > 0) {
				throw new RuntimeException("simulated native panic");
			}
		}

		@Override
		public FrameStats compute() {
			throw new RuntimeException("simulated native panic");
		}

		@Override
		public void reset() {
		}

		@Override
		public void close() {
			core.closed++;
			throw new RuntimeException("closing fails too");
		}
	}

	@Test
	void analyticsContinueInJavaAfterANativeFailure() {
		BrokenCore broken = new BrokenCore();
		NativeBridge.FailoverCore core = new NativeBridge.FailoverCore(broken);
		FrameAnalytics analytics = core.newAnalytics(100, 1_000_000);
		assertEquals(NativeCore.Kind.RUST, analytics.kind());
		analytics.add(new long[] {1, 2}, 2);
		analytics.add(new long[] {3, 4, 5}, 3); // fails natively, counted in Java

		FrameStats stats = analytics.compute();
		assertEquals(3, stats.frames());
		assertEquals(12, stats.coveredNanos());
		assertEquals(NativeCore.Kind.JAVA_FALLBACK, analytics.kind());
		assertEquals(NativeCore.Kind.JAVA_FALLBACK, core.kind());
		assertEquals(1, broken.closed, "the native memory is given back");
		analytics.close();
	}

	@Test
	void telemetryAndCpuNameContinueInJava() {
		NativeBridge.FailoverCore core = new NativeBridge.FailoverCore(new BrokenCore());
		SystemTelemetry telemetry = core.newTelemetry();
		assertTrue(telemetry.sample().totalMemory() > 0);
		assertEquals(NativeCore.Kind.JAVA_FALLBACK, telemetry.kind());
		assertEquals(JavaFallbackCore.INSTANCE.cpuName(), new NativeBridge.FailoverCore(new BrokenCore()).cpuName());
	}

	@Test
	void nativeFailureDemotesToFallback() {
		BrokenCore broken = new BrokenCore();
		NativeBridge.FailoverCore core = new NativeBridge.FailoverCore(broken);
		byte[] data = {1, 2, 3};

		assertEquals(JavaFallbackCore.INSTANCE.fnv1a64(data), core.fnv1a64(data));
		assertEquals(NativeCore.Kind.JAVA_FALLBACK, core.kind());

		// After demotion the broken core is never called again.
		core.fnv1a64(data);
		assertEquals(1, broken.calls);
	}

	@Test
	void nullIsACallerErrorNotANativeFailure() {
		NativeBridge.FailoverCore core = new NativeBridge.FailoverCore(new BrokenCore() {
			@Override
			public long fnv1a64(byte[] data) {
				throw new NullPointerException("data");
			}
		});
		assertThrows(NullPointerException.class, () -> core.fnv1a64(null));
		assertEquals(NativeCore.Kind.RUST, core.kind());
	}
}
