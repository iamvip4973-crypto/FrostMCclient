package dev.frostclient.engine.alloy;

import dev.frostclient.engine.api.BlockChangeHook;
import dev.frostclient.engine.api.BlockChangedCallback;
import dev.frostclient.engine.api.FrostEntity;
import dev.frostclient.engine.api.FrostWorld;

/** Java halves of the Rust integration tests in {@code engine/alloy/tests}. */
final class AlloySelfTest {
	private AlloySelfTest() {
	}

	/** Rust calls this, and it calls Rust back twice before returning. */
	static int roundTrip(int value) {
		return EngineNative.nop(EngineNative.nop(value) + 1) * 2;
	}

	static void throwForTest() {
		throw new IllegalStateException("thrown in Java");
	}

	static String catchPanic() {
		try {
			EngineNative.panicForTest();
			return "no exception";
		} catch (RuntimeException e) {
			return String.valueOf(e.getMessage());
		}
	}

	static int readBlock(int x, int y, int z) {
		return FrostWorld.INSTANCE.getBlock(x, y, z);
	}

	static double entityY(long handle) {
		return new FrostEntity(handle).state().y();
	}

	static void pushEntity(long handle, double y) {
		new FrostEntity(handle).push(0, y, 0);
	}

	static void setBlock(int x, int y, int z, int id) {
		FrostWorld.INSTANCE.setBlock(x, y, z, id);
	}

	static void fillColumn(int x, int z, int top, int id) {
		FrostWorld.INSTANCE.fillColumn(x, z, top, id);
	}

	/** The first listener always fails; the second answers each change to {@code from} above it. */
	static void registerListeners(int from, int to) {
		BlockChangedCallback.EVENT.register((x, y, z, oldId, newId) -> {
			throw new IllegalStateException("broken listener");
		});
		BlockChangedCallback.EVENT.register((x, y, z, oldId, newId) -> {
			if (newId == from) {
				FrostWorld.INSTANCE.setBlock(x, y + 1, z, to);
			}
		});
	}

	/** Registered in the wrong order on purpose. Nothing is ever set at y 0, and gold (6) comes instead of 5. */
	static void registerHooks() {
		BlockChangeHook.EVENT.register("broken", 5, (x, y, z, id) -> {
			throw new IllegalStateException("broken hook");
		});
		BlockChangeHook.EVENT.register("gold", 0, (x, y, z, id) -> id == 5 ? 6 : id);
		BlockChangeHook.EVENT.register("protected", 10, (x, y, z, id) -> y == 0 ? BlockChangeHook.CANCEL : id);
	}

	static int hookFailures() {
		return BlockChangeHook.EVENT.failures();
	}

	static int listenerFailures() {
		return BlockChangedCallback.EVENT.failures();
	}
}
