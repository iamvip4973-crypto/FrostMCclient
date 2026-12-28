package dev.frostclient.engine.alloy;

import dev.frostclient.engine.api.BlockChangeHook;
import dev.frostclient.engine.api.BlockChangedCallback;

/** Receives native events from Rust and turns them into Java events. Called on the engine thread. */
public final class EventDispatcher {
	/** Ints per event: x, y, z, old id, new id. */
	public static final int STRIDE = 5;

	private EventDispatcher() {
	}

	/** Ints per change that is still to come: x, y, z, new id. */
	public static final int WAITING_STRIDE = 4;

	/** One crossing for all block changes of the next tick. Writes the wanted ids into {@code changes}, or -1. */
	static void blocksChanging(int[] changes) {
		for (int i = 0; i < changes.length; i += WAITING_STRIDE) {
			changes[i + 3] = BlockChangeHook.EVENT.ask(changes[i], changes[i + 1], changes[i + 2], changes[i + 3]);
		}
	}

	/** One crossing for all block changes of a tick. */
	static void blocksChanged(int[] events, int count) {
		for (int i = 0; i < count * STRIDE; i += STRIDE) {
			blockChanged(events[i], events[i + 1], events[i + 2], events[i + 3], events[i + 4]);
		}
	}

	/** One crossing per block change. Exists to be measured against {@link #blocksChanged}. */
	static void blockChanged(int x, int y, int z, int oldId, int newId) {
		BlockChangedCallback.EVENT.fire(x, y, z, oldId, newId);
	}
}
