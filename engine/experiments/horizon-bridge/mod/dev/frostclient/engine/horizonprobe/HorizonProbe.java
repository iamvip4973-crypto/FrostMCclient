package dev.frostclient.engine.horizonprobe;

import java.nio.ByteOrder;
import java.nio.ShortBuffer;

import net.fabricmc.api.ModInitializer;

import dev.frostclient.engine.api.BlockChangedCallback;
import dev.frostclient.engine.api.FrostWorld;
import dev.frostclient.engine.bridge.EngineNative;

/**
 * Test mod for the Horizon experiment, written against Frost's own façade. It is not a published
 * Fabric mod and says nothing about them.
 *
 * <p>When a gold block appears, it copies the block below the gold to the place above it. Nobody
 * tells it what is below, so a correct copy proves that it read the running world.
 */
public final class HorizonProbe implements ModInitializer {
	/** Lowest block of the overworld and its height, in blocks. */
	private static final int MIN_Y = -64;
	private static final int HEIGHT = 384;

	/** The text of a block id, or null for an id that was never given out. */
	private static native String blockName(int id);

	@Override
	public void onInitialize() {
		BlockChangedCallback.EVENT.register(HorizonProbe::onBlockChanged);
	}

	private static void onBlockChanged(int x, int y, int z, int oldId, int newId) {
		if (!"minecraft:gold_block".equals(blockName(newId))) {
			return;
		}

		FrostWorld world = FrostWorld.INSTANCE;
		int below = world.getBlock(x, y - 1, z);
		System.err.printf("probe: tick %d, %s became gold at %d %d %d, below is %s%n",
				world.tickCount(), blockName(oldId), x, y, z, blockName(below));
		compareColumn(world, x >> 4 << 4, z >> 4 << 4);

		world.setBlock(x, y + 1, z, below);
		// Each of these must be refused.
		world.setBlock(x, 5000, z, below);
		world.setBlock(x + 1000, y, z, below);
		world.setBlock(x, y + 2, z, 0xFFFF);

		try {
			world.getBlock(x, 5000, z);
			System.err.println("probe: FAILED, a read outside the world gave a block");
		} catch (IndexOutOfBoundsException e) {
			System.err.println("probe: read outside the world refused");
		}
	}

	/** Reads all blocks of the chunk column one by one and from shared memory, and compares. */
	private static void compareColumn(FrostWorld world, int startX, int startZ) {
		int[] called = new int[HEIGHT * 256];
		int[] shared = new int[called.length];

		for (int round = 1; round <= 5; round++) {
			long start = System.nanoTime();
			for (int i = 0; i < called.length; i++) {
				called[i] = world.getBlock(startX + (i & 15), MIN_Y + (i >> 8), startZ + (i >> 4 & 15));
			}

			long middle = System.nanoTime();
			ShortBuffer blocks = EngineNative.blockSnapshot().order(ByteOrder.nativeOrder()).asShortBuffer();
			for (int i = 0; i < shared.length; i++) {
				shared[i] = blocks.get(i) & 0xFFFF;
			}

			long end = System.nanoTime();
			int different = 0;
			int air = 0;
			for (int i = 0; i < called.length; i++) {
				different += called[i] == shared[i] ? 0 : 1;
				air += "minecraft:air".equals(blockName(called[i])) ? 1 : 0;
			}

			System.err.printf("probe: round %d, %d blocks, %d different, %d air, one call each %.1f ns, shared %.2f ns%n",
					round, called.length, different, air,
					(middle - start) / (double) called.length, (end - middle) / (double) called.length);
		}
	}
}
