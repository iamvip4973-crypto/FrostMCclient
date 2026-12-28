package dev.frostclient.engine.host;

import java.nio.file.Path;

import net.fabricmc.api.EnvType;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.loader.impl.FabricLoaderImpl;
import net.fabricmc.loader.impl.launch.knot.Knot;

/** Boots Fabric Loader inside the JVM that the Rust engine created. All methods are called by Rust. */
public final class FabricHost {
	private static ClassLoader gameLoader;

	private FabricHost() {
	}

	/** Finds mods, resolves them and sets up Mixin. No game class is loaded yet. */
	static void boot() {
		gameLoader = new Knot(EnvType.CLIENT).init(new String[0]);
	}

	/** Loads and initialises a class the way a mod would see it, with Mixins applied. */
	static Class<?> loadGameClass(String name) throws ClassNotFoundException {
		return Class.forName(name, true, gameLoader);
	}

	/** Runs the {@code main} entrypoint of every mod. The natives must be bound before. */
	static void initMods() {
		FabricLoaderImpl loader = FabricLoaderImpl.INSTANCE;
		loader.prepareModInit(Path.of(System.getProperty(FrostGameProvider.RUN_DIR)), null);
		loader.invokeEntrypoints("main", ModInitializer.class, ModInitializer::onInitialize);
	}

	static boolean isModLoaded(String id) {
		return FabricLoaderImpl.INSTANCE.isModLoaded(id);
	}
}
