package dev.frostclient.engine.api;

import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

/** Called after the engine changed a block, whoever asked for the change. */
@FunctionalInterface
public interface BlockChangedCallback {
	Event EVENT = new Event();

	void onBlockChanged(int x, int y, int z, int oldId, int newId);

	/** Listeners run in registration order. One that throws does not stop the others. */
	final class Event {
		private final List<BlockChangedCallback> listeners = new CopyOnWriteArrayList<>();
		private int failures;

		private Event() {
		}

		public void register(BlockChangedCallback listener) {
			listeners.add(listener);
		}

		public int failures() {
			return failures;
		}

		public void fire(int x, int y, int z, int oldId, int newId) {
			for (BlockChangedCallback listener : listeners) {
				try {
					listener.onBlockChanged(x, y, z, oldId, newId);
				} catch (RuntimeException e) {
					failures++;
					System.err.println("Listener failed: " + e);
				}
			}
		}
	}
}
