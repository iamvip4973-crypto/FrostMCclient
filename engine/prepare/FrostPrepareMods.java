import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Comparator;
import javax.tools.ToolProvider;
import net.fabricmc.api.DedicatedServerModInitializer;
import net.fabricmc.api.EnvType;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.loader.impl.FabricLoaderImpl;
import net.fabricmc.loader.impl.launch.knot.Knot;

/**
 * Runs FrostPrepare with Fabric mods, so that their blocks and items are among the facts. The mods are named by
 * {@code -Dfabric.addMods}. FrostPrepare.java must lie next to this file.
 *
 * <p>If it fails, the reason is in {@code error.txt}. Usage: {@code java -cp <Fabric Loader, client jar and their libraries> FrostPrepareMods.java <FrostPrepare.java> <output directory>}
 */
public final class FrostPrepareMods {
	private FrostPrepareMods() {
	}

	public static void main(String[] args) throws Exception {
		try {
			prepare(args);
		} catch (Throwable wrong) {
			wrong.printStackTrace();
			Throwable cause = wrong;
			while (cause.getCause() != null) {
				cause = cause.getCause();
			}
			// For Frost, which shows it to the player.
			Files.writeString(Path.of("error.txt"), cause.toString());
			System.exit(1);
		}
		// Mods may have started threads that never end.
		System.exit(0);
	}

	private static void prepare(String[] args) throws Exception {
		// Fabric changes Minecraft's classes as it loads them, so FrostPrepare has to be loaded by Fabric as well.
		Path classes = Files.createTempDirectory("frost-prepare-classes");
		try {
			int result = ToolProvider.getSystemJavaCompiler().run(null, null, null, "-d", classes.toString(), "-proc:none", "-nowarn",
					"-cp", System.getProperty("java.class.path"), args[0]);
			if (result != 0) {
				throw new IllegalStateException("FrostPrepare does not fit this version of Minecraft");
			}
			Knot knot = new Knot(EnvType.CLIENT);
			ClassLoader game = knot.init(new String[0]);
			knot.addToClassPath(classes);
			Class<?> prepare = game.loadClass("FrostPrepare");
			prepare.getField("mods").set(null, (Runnable) () -> {
				FabricLoaderImpl loader = FabricLoaderImpl.INSTANCE;
				// Minecraft's own files are one of these "mods".
				var files = loader.getAllMods().stream().filter(m -> !m.getMetadata().getId().equals("minecraft")).flatMap(m -> m.getRootPaths().stream()).toList();
				try {
					prepare.getField("modFiles").set(null, files);
				} catch (ReflectiveOperationException e) {
					throw new IllegalStateException(e);
				}
				loader.prepareModInit(Path.of("."), null);
				loader.invokeEntrypoints("main", ModInitializer.class, ModInitializer::onInitialize);
				// The world's server also starts these, and some mods register things there.
				try {
					loader.invokeEntrypoints("server", DedicatedServerModInitializer.class, DedicatedServerModInitializer::onInitializeServer);
				} catch (RuntimeException wrong) {
					// One that needs a server. Joining the world tells if something is missing.
					wrong.printStackTrace();
				}
				if (loader.isModLoaded("fabric-registry-sync-v0")) {
					// Fabric API keeps the registries open for mods and closes them here.
					try {
						game.loadClass("net.minecraft.core.registries.BuiltInRegistries").getMethod("bootStrap").invoke(null);
						prepare.getField("kinds").set(null, game.loadClass("net.fabricmc.fabric.api.event.registry.DynamicRegistries").getMethod("getWorldRegistries").invoke(null));
					} catch (ReflectiveOperationException e) {
						throw new IllegalStateException(e);
					}
				}
			});
			prepare.getMethod("main", String[].class).invoke(null, (Object) new String[] {args[1]});
		} finally {
			try (var files = Files.walk(classes)) {
				for (Path file : files.sorted(Comparator.reverseOrder()).toList()) {
					// The loader may still hold a class file. The system clears its folder for temporary files.
					file.toFile().delete();
				}
			}
		}
	}
}
