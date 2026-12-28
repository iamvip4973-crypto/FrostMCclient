package dev.frostclient.client;

import java.nio.file.Path;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.loader.api.FabricLoader;

import dev.frostclient.nativebridge.NativeBridge;
import dev.frostclient.nativebridge.NativeLoader;

/**
 * Fabric client entrypoint, declared in {@code fabric.mod.json}.
 *
 * <p>Keep this class small: it wires subsystems together and must not change
 * vanilla behaviour on its own.
 */
public final class FrostClient implements ClientModInitializer {
	public static final String MOD_ID = "frostclient";
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost");

	@Override
	public void onInitializeClient() {
		Path nativesDir = FabricLoader.getInstance().getGameDir().resolve(MOD_ID).resolve("natives");
		NativeBridge bridge = NativeBridge.initialize(NativeLoader.Config.fromSystemProperties(nativesDir));

		String version = FabricLoader.getInstance().getModContainer(MOD_ID)
				.map(mod -> mod.getMetadata().getVersion().getFriendlyString())
				.orElse("unknown");
		LOGGER.info("Frost Client {} initialized (native core: {})", version,
				bridge.isNativeActive() ? "rust " + bridge.core().version() : "java fallback");

		// Module system: pure Java on the client thread, no native calls (see ADR-0010).
		FrostRuntime.install(FabricLoader.getInstance().getConfigDir().resolve(MOD_ID));
	}
}
