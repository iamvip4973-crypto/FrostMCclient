package dev.frostclient.engine.alloy;

import java.nio.ByteOrder;
import java.nio.ShortBuffer;
import java.util.Arrays;
import java.util.Locale;
import java.util.function.IntSupplier;

import dev.frostclient.engine.api.BlockChangedCallback;

/**
 * Java half of experiment 8, called by {@code alloy-bench}. JMH is not used because it starts its
 * own JVMs, and here the JVM lives inside the Rust process that owns the data.
 */
final class AlloyBench {
	private static final int SIZE = 16;
	private static final int BLOCKS = SIZE * SIZE * SIZE;
	private static final int WORLD = 32;
	private static final int SAMPLES = 15;
	private static final long WARMUP_NANOS = 1_000_000_000L;
	private static final long SAMPLE_NANOS = 60_000_000L;

	/** Consumes results, so the JIT cannot remove the work. */
	private static volatile int sink;
	private static int eventSum;

	private AlloyBench() {
	}

	/** Reads one 16x16x16 section in four ways. All must add up to the same sum. */
	static void reads() {
		int[] section = new int[BLOCKS];
		EngineNative.getBlocks(0, 0, 0, SIZE, SIZE, SIZE, section);
		ShortBuffer snapshot = EngineNative.blockSnapshot().order(ByteOrder.nativeOrder()).asShortBuffer();
		int[] copy = new int[BLOCKS];

		IntSupplier javaArray = () -> sum(section);
		IntSupplier each = () -> {
			int sum = 0;
			for (int y = 0; y < SIZE; y++) {
				for (int z = 0; z < SIZE; z++) {
					for (int x = 0; x < SIZE; x++) {
						sum += EngineNative.getBlock(x, y, z);
					}
				}
			}
			return sum;
		};
		IntSupplier batched = () -> {
			EngineNative.getBlocks(0, 0, 0, SIZE, SIZE, SIZE, copy);
			return sum(copy);
		};
		IntSupplier shared = () -> {
			int sum = 0;
			for (int y = 0; y < SIZE; y++) {
				for (int z = 0; z < SIZE; z++) {
					for (int x = 0; x < SIZE; x++) {
						sum += snapshot.get((y * WORLD + z) * WORLD + x) & 0xFFFF;
					}
				}
			}
			return sum;
		};

		int expected = javaArray.getAsInt();
		for (IntSupplier variant : new IntSupplier[] {each, batched, shared}) {
			if (expected == 0 || variant.getAsInt() != expected) {
				throw new AssertionError("The variants read different blocks");
			}
		}

		measure("read, Java array (baseline)", BLOCKS, javaArray);
		measure("read, one call per block", BLOCKS, each);
		measure("read, one call per section", BLOCKS, batched);
		measure("read, shared memory, no call", BLOCKS, shared);
		measure("empty call Java to Rust", 1000, () -> {
			int value = 0;
			for (int i = 0; i < 1000; i++) {
				value = EngineNative.nop(value + i);
			}
			return value;
		});
	}

	static void registerEventListener() {
		BlockChangedCallback.EVENT.register((x, y, z, oldId, newId) -> eventSum += newId);
	}

	static int eventSum() {
		return eventSum;
	}

	private static int sum(int[] values) {
		int sum = 0;
		for (int value : values) {
			sum += value;
		}
		return sum;
	}

	private static void measure(String name, int items, IntSupplier work) {
		long rounds = 0;
		long start = System.nanoTime();
		while (System.nanoTime() - start < WARMUP_NANOS) {
			sink = work.getAsInt();
			rounds++;
		}

		long perSample = Math.max(1, rounds * SAMPLE_NANOS / WARMUP_NANOS);
		double[] nanos = new double[SAMPLES];
		for (int s = 0; s < SAMPLES; s++) {
			start = System.nanoTime();
			for (long i = 0; i < perSample; i++) {
				sink = work.getAsInt();
			}
			nanos[s] = (System.nanoTime() - start) / (double) perSample / items;
		}

		Arrays.sort(nanos);
		System.out.println(String.format(Locale.ROOT, "%-34s %9.2f ns/item  (%.2f to %.2f)", name,
				nanos[SAMPLES / 2], nanos[0], nanos[SAMPLES - 1]));
	}
}
