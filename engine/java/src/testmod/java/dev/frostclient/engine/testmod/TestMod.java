package dev.frostclient.engine.testmod;

import net.fabricmc.api.ModInitializer;

import dev.frostclient.engine.api.BlockChangedCallback;
import dev.frostclient.engine.api.FrostWorld;

/**
 * Minimal mod in Fabric's format, written against Frost's own façade. It proves that Fabric Loader
 * runs on the engine. It says nothing about published mods, which need Minecraft's classes.
 *
 * <p>Every effect is a block in the Rust world, so the test checks it there.
 */
public final class TestMod implements ModInitializer {
	@Override
	public void onInitialize() {
		FrostWorld world = FrostWorld.INSTANCE;
		world.setBlock(1, 1, 1, 42);
		BlockChangedCallback.EVENT.register((x, y, z, oldId, newId) -> {
			if (newId == 50) {
				world.setBlock(x, y + 1, z, 51);
			}
		});
	}
}
