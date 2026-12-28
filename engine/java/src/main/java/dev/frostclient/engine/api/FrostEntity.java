package dev.frostclient.engine.api;

import dev.frostclient.engine.alloy.EngineNative;

/**
 * Java view of a Rust-owned entity: only a handle. Every method throws
 * {@link IllegalStateException} once the engine has removed the entity.
 */
public final class FrostEntity {
	private final long handle;

	public FrostEntity(long handle) {
		this.handle = handle;
	}

	/** Position, velocity and ground flag read in one crossing, so they belong together. */
	public State state() {
		double[] v = new double[7];
		EngineNative.entityState(handle, v);
		return new State(v[0], v[1], v[2], v[3], v[4], v[5], v[6] != 0);
	}

	/** Asks the engine to add to the velocity on its next tick. */
	public void push(double x, double y, double z) {
		EngineNative.submitPush(handle, x, y, z);
	}

	public record State(double x, double y, double z, double velocityX, double velocityY, double velocityZ,
			boolean onGround) {
	}
}
