package dev.frostclient.engine.api;

import java.util.Comparator;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

import dev.frostclient.engine.alloy.EngineNative;

/**
 * Asked before the engine changes a block. It may choose another block or stop the change. {@link BlockChangedCallback}
 * tells afterwards what really happened: the engine can still refuse.
 */
@FunctionalInterface
public interface BlockChangeHook {
	Event EVENT = new Event();

	/** Instead of a block: the change does not take place, and hooks of a lower priority are not asked. */
	int CANCEL = -1;

	/** @return the id of the block to set, usually {@code newId}, or {@link #CANCEL} */
	int onBlockChange(int x, int y, int z, int newId);

	/** Hooks run from the highest priority to the lowest, and by the name of their owner if it is equal. */
	final class Event {
		private record Entry(String owner, int priority, BlockChangeHook hook) {
		}

		private final List<Entry> entries = new CopyOnWriteArrayList<>();
		private int failures;

		private Event() {
		}

		public synchronized void register(String owner, int priority, BlockChangeHook hook) {
			List<Entry> sorted = new java.util.ArrayList<>(entries);
			sorted.add(new Entry(owner, priority, hook));
			sorted.sort(Comparator.comparingInt(Entry::priority).reversed().thenComparing(Entry::owner));
			entries.clear();
			entries.addAll(sorted);
			// Until somebody is there, the engine does not ask.
			EngineNative.askBeforeBlocks();
		}

		public int failures() {
			return failures;
		}

		/** One that throws, or that gives something that is no block, is skipped. */
		public int ask(int x, int y, int z, int newId) {
			int id = newId;

			for (Entry entry : entries) {
				try {
					int wanted = entry.hook.onBlockChange(x, y, z, id);

					if (wanted == CANCEL) {
						return CANCEL;
					}

					if (wanted < 0 || wanted > 0xFFFF) {
						throw new IllegalArgumentException("Block id " + wanted);
					}

					id = wanted;
				} catch (RuntimeException e) {
					failures++;
					System.err.println("Hook of " + entry.owner + " failed: " + e);
				}
			}

			return id;
		}
	}
}
