package dev.frostclient.engine.api;

import dev.frostclient.engine.alloy.EngineNative;

/** Java view of the Rust-owned world. Holds no game state. */
public final class FrostWorld {
	public static final FrostWorld INSTANCE = new FrostWorld();

	private FrostWorld() {
	}

	public long tickCount() {
		return EngineNative.tickCount();
	}

	/** @throws IndexOutOfBoundsException outside the world */
	public int getBlock(int x, int y, int z) {
		return EngineNative.getBlock(x, y, z);
	}

	/** Asks the engine to change a block. {@link #getBlock} shows it after the next tick. */
	public void setBlock(int x, int y, int z, int id) {
		if (id < 0 || id > 0xFFFF) {
			throw new IllegalArgumentException("Block id " + id);
		}

		EngineNative.submitSetBlock(x, y, z, id);
	}

	/** Fills a column up to {@code top} through {@link #setBlock}. */
	public void fillColumn(int x, int z, int top, int id) {
		for (int y = 0; y <= top; y++) {
			setBlock(x, y, z, id);
		}
	}
}
