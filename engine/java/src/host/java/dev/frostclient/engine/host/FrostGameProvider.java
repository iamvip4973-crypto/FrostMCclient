package dev.frostclient.engine.host;

import java.nio.file.Path;
import java.util.Collection;
import java.util.List;
import java.util.Set;

import net.fabricmc.loader.impl.game.GameProvider;
import net.fabricmc.loader.impl.game.patch.GameTransformer;
import net.fabricmc.loader.impl.launch.FabricLauncher;
import net.fabricmc.loader.impl.metadata.BuiltinModMetadata;
import net.fabricmc.loader.impl.util.Arguments;

/**
 * Tells the unmodified Fabric Loader that the "game" is Frost's façade jar.
 *
 * <p>It deliberately does not claim to be Minecraft: a mod that depends on {@code minecraft} is
 * rejected by the loader with a clear message instead of failing later.
 *
 * <p>{@code net.fabricmc.loader.impl} is Fabric's internal API and may change in any release.
 */
public final class FrostGameProvider implements GameProvider {
	static final String GAME_JAR = "frost.game.jar";
	static final String RUN_DIR = "frost.run.dir";
	private static final String VERSION = "0.0.1";

	private final Arguments arguments = new Arguments();
	private final GameTransformer transformer = new GameTransformer();

	private static Path gameJar() {
		return Path.of(System.getProperty(GAME_JAR));
	}

	@Override
	public String getGameId() {
		return "frost-engine";
	}

	@Override
	public String getGameName() {
		return "Frost Engine";
	}

	@Override
	public String getRawGameVersion() {
		return VERSION;
	}

	@Override
	public String getNormalizedGameVersion() {
		return VERSION;
	}

	@Override
	public Collection<BuiltinMod> getBuiltinMods() {
		return List.of(new BuiltinMod(List.of(gameJar()),
				new BuiltinModMetadata.Builder(getGameId(), VERSION).setName(getGameName()).build()));
	}

	@Override
	public String getEntrypoint() {
		return "";
	}

	@Override
	public Path getLaunchDirectory() {
		return Path.of(System.getProperty(RUN_DIR));
	}

	@Override
	public boolean requiresUrlClassLoader() {
		return false;
	}

	@Override
	public Set<BuiltinTransform> getBuiltinTransforms(String className) {
		return Set.of(BuiltinTransform.CLASS_TWEAKS);
	}

	@Override
	public boolean isEnabled() {
		return System.getProperty(GAME_JAR) != null;
	}

	@Override
	public boolean locateGame(FabricLauncher launcher, String[] args) {
		arguments.parse(args);
		return true;
	}

	@Override
	public void initialize(FabricLauncher launcher) {
		// There is nothing to patch, but the transformer only works after this call.
		transformer.locateEntrypoints(launcher, List.of(gameJar()));
	}

	@Override
	public GameTransformer getEntrypointTransformer() {
		return transformer;
	}

	@Override
	public void unlockClassPath(FabricLauncher launcher) {
		launcher.addToClassPath(gameJar());
	}

	@Override
	public void launch(ClassLoader loader) {
		throw new UnsupportedOperationException("The Rust engine owns the main loop");
	}

	@Override
	public Arguments getArguments() {
		return arguments;
	}

	@Override
	public String[] getLaunchArguments(boolean sanitize) {
		return new String[0];
	}

	@Override
	public boolean canOpenErrorGui() {
		return false;
	}
}
