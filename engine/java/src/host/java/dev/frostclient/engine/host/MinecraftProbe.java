package dev.frostclient.engine.host;

import java.lang.reflect.Field;
import java.util.Locale;

import org.spongepowered.asm.mixin.MixinEnvironment;

/**
 * Extra experiment 9: initialises Minecraft 1.21.11's own classes, from the user's installation,
 * as a library. The game's main method never runs, so there is no window, loop or world.
 *
 * <p>Names are Fabric's intermediary names, because that is what mods see at run time.
 */
final class MinecraftProbe {
	private MinecraftProbe() {
	}

	/** Describes what was initialised, or throws what stopped it. */
	static String run() throws ReflectiveOperationException {
		long start = System.nanoTime();
		// SharedConstants.tryDetectVersion, then Bootstrap.bootStrap.
		FabricHost.loadGameClass("net.minecraft.class_155").getMethod("method_36208").invoke(null);
		FabricHost.loadGameClass("net.minecraft.class_2966").getMethod("method_12851").invoke(null);
		double seconds = (System.nanoTime() - start) / 1e9;

		// BuiltInRegistries.BLOCK
		Field registry = FabricHost.loadGameClass("net.minecraft.class_7923").getField("field_41175");
		int blocks = 0;
		for (Object ignored : (Iterable<?>) registry.get(null)) {
			blocks++;
		}

		// Mixins apply when their target loads. The audit loads every target, so all of them must apply.
		start = System.nanoTime();
		MixinEnvironment.getCurrentEnvironment().audit();
		double auditSeconds = (System.nanoTime() - start) / 1e9;

		System.gc();
		Runtime runtime = Runtime.getRuntime();
		return String.format(Locale.ROOT, "%d blocks registered in %.1f s, Mixin audit in %.1f s, %d MiB heap in use",
				blocks, seconds, auditSeconds,
				(runtime.totalMemory() - runtime.freeMemory()) >> 20);
	}
}
