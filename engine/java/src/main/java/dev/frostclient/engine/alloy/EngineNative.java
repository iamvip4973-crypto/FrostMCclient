package dev.frostclient.engine.alloy;

import java.nio.ByteBuffer;

/**
 * Raw entry points into the Rust engine, bound with {@code RegisterNatives} by
 * {@code engine/alloy/src/natives.rs}. Mods use the classes in {@code api} instead.
 *
 * <p>Reads answer from the engine's current state. Writes are requests that the engine applies on
 * its next tick; no method here changes the game directly.
 */
public final class EngineNative {
	private EngineNative() {
	}

	/** Does nothing. Measures the cost of one crossing. */
	public static native int nop(int value);

	public static native long tickCount();

	public static native int getBlock(int x, int y, int z);

	/** Fills {@code out} with a box of block ids, x fastest, then z, then y. */
	public static native void getBlocks(int x, int y, int z, int sizeX, int sizeY, int sizeZ, int[] out);

	public static native void submitSetBlock(int x, int y, int z, int id);

	/** From now on the engine asks {@code EventDispatcher.blocksChanging} before it changes blocks. */
	public static native void askBeforeBlocks();

	/** Fills {@code out} with x, y, z of the position, x, y, z of the velocity and 1 if on ground. */
	public static native void entityState(long handle, double[] out);

	public static native void submitPush(long handle, double x, double y, double z);

	/**
	 * Memory of the engine holding a copy of all block ids (unsigned 16 bit, native byte order) as
	 * of the last tick. Only valid to read on the engine thread.
	 */
	public static native ByteBuffer blockSnapshot();

	/** Panics in Rust, to prove that a panic arrives as an exception. */
	public static native void panicForTest();
}
