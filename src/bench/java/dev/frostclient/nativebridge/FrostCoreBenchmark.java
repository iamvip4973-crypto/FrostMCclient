package dev.frostclient.nativebridge;

import java.nio.file.Path;
import java.util.Random;
import java.util.concurrent.TimeUnit;

import org.openjdk.jmh.annotations.Benchmark;
import org.openjdk.jmh.annotations.BenchmarkMode;
import org.openjdk.jmh.annotations.Fork;
import org.openjdk.jmh.annotations.Level;
import org.openjdk.jmh.annotations.Measurement;
import org.openjdk.jmh.annotations.Mode;
import org.openjdk.jmh.annotations.OutputTimeUnit;
import org.openjdk.jmh.annotations.Param;
import org.openjdk.jmh.annotations.Scope;
import org.openjdk.jmh.annotations.Setup;
import org.openjdk.jmh.annotations.State;
import org.openjdk.jmh.annotations.TearDown;
import org.openjdk.jmh.annotations.Warmup;

import dev.frostclient.core.perf.FrameRecorder;

/**
 * Java against Rust for every workload Frost Core has, and the cost of crossing JNI.
 * Run with {@code ./gradlew frostBench}; see docs/PERFORMANCE.md. In this package because the
 * native methods are package-private.
 */
@BenchmarkMode(Mode.AverageTime)
@OutputTimeUnit(TimeUnit.NANOSECONDS)
@Warmup(iterations = 5, time = 1)
@Measurement(iterations = 5, time = 1)
@Fork(3)
public class FrostCoreBenchmark {
	/** Loads the real library, or fails: a silent fallback would compare Java with Java. */
	static NativeCore core(String engine) {
		if (engine.equals("java")) {
			return JavaFallbackCore.INSTANCE;
		}
		NativeLoader.Result result = NativeLoader.load(new NativeLoader.Config(false, null,
				Path.of(System.getProperty("java.io.tmpdir"), "frost-bench"), NativePlatform.current()));
		if (!result.isNative()) {
			throw new IllegalStateException(result.detail());
		}
		return result.core();
	}

	/** Frame times around 8 ms with noise and a spike in every 200 frames on average. */
	static long[] frames(int count) {
		Random random = new Random(7);
		long[] frames = new long[count];
		for (int i = 0; i < count; i++) {
			frames[i] = Math.max(1, (long) (8e6 + random.nextGaussian() * 1.5e6
					+ (random.nextInt(200) == 0 ? random.nextDouble() * 60e6 : 0)));
		}
		return frames;
	}

	/** A full window of {@code frames}; 1 shows the fixed cost of a call. */
	@State(Scope.Thread)
	public static class Window {
		@Param({"java", "rust"})
		String engine;
		@Param({"1", "3600", "14400", "65536"})
		int frames;
		FrameAnalytics analytics;

		@Setup
		public void setup() {
			analytics = core(engine).newAnalytics(frames, FrameAnalytics.MAX_WINDOW_NANOS);
			analytics.add(frames(frames), frames);
		}

		@TearDown
		public void close() {
			analytics.close();
		}
	}

	@Benchmark
	public FrameStats compute(Window window) {
		return window.analytics.compute();
	}

	/** Frames handed over at once: 1 is what a call per frame would cost. */
	@State(Scope.Thread)
	public static class Batch {
		@Param({"java", "rust"})
		String engine;
		@Param({"1", "120", "1024"})
		int batch;
		FrameAnalytics analytics;
		long[] data;

		@Setup
		public void setup() {
			analytics = core(engine).newAnalytics(1 << 16, 60_000_000_000L);
			data = frames(batch);
		}

		@TearDown
		public void close() {
			analytics.close();
		}
	}

	@Benchmark
	public void add(Batch batch) {
		batch.analytics.add(batch.data, batch.batch);
	}

	@State(Scope.Thread)
	public static class Telemetry {
		@Param({"java", "rust"})
		String engine;
		SystemTelemetry telemetry;

		@Setup
		public void setup() {
			telemetry = core(engine).newTelemetry();
		}
	}

	@Benchmark
	public SystemSample telemetry(Telemetry state) {
		return state.telemetry.sample();
	}

	@State(Scope.Thread)
	public static class Loaded {
		@Setup
		public void setup() {
			core("rust");
		}
	}

	/** A native call that does nothing: the pure cost of JNI and of the panic guard. */
	@Benchmark
	public int emptyNativeCall(Loaded loaded) {
		return FrostNative.abiVersion();
	}

	@State(Scope.Thread)
	public static class Recorder {
		final FrameRecorder recorder = new FrameRecorder(1 << 13);
		final long[] out = new long[1 << 13];
		int calls;

		@Setup(Level.Iteration)
		public void empty() {
			recorder.drain(out);
		}
	}

	/** What the render thread does per frame, with reading the clock. Includes 1/8192 drain. */
	@Benchmark
	public void recordFrame(Recorder state) {
		state.recorder.frameEnd(System.nanoTime());
		if ((++state.calls & 8191) == 0) {
			state.recorder.drain(state.out);
		}
	}
}
