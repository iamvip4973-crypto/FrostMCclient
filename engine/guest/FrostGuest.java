import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;
import java.util.jar.Manifest;
import java.util.stream.Stream;
import javax.tools.ToolProvider;

/**
 * Starts Minecraft's own client as a guest of Frost: no window of its own, no world drawn. The mods of one loader run in it,
 * and what they draw is sent to Frost.
 *
 * <p>Usage: {@code java -cp <loader, client jar and their libraries> FrostGuest.java <folder "mod"> <jar to make of it> <main class of the loader> <its arguments>}.
 * The loader finds the jar in the same way as the other mods. The input and the output belong to Frost: see {@code Guest.java}.
 */
public final class FrostGuest {
	private FrostGuest() {
	}

	public static void main(String[] args) throws Exception {
		// Orders of Frost and pictures for it. What mods print goes where errors go.
		System.getProperties().put("frost.in", System.in);
		System.getProperties().put("frost.out", System.out);
		System.setIn(InputStream.nullInputStream());
		System.setOut(System.err);
		Path jar = Path.of(args[1]).toAbsolutePath();
		if (!Files.exists(jar)) {
			build(Path.of(args[0]), jar);
		}
		Class.forName(args[2], true, ClassLoader.getSystemClassLoader()).getMethod("main", String[].class)
				.invoke(null, (Object) Arrays.copyOfRange(args, 3, args.length));
	}

	/** Frost's part inside Minecraft is built here, because it can only be compiled with the player's Minecraft at hand. */
	private static void build(Path sources, Path jar) throws Exception {
		Path classes = Files.createTempDirectory("frost-guest");
		List<String> options = new ArrayList<>(List.of("-d", classes.toString(), "-proc:none", "-nowarn", "-cp", System.getProperty("java.class.path")));
		try (Stream<Path> files = Files.walk(sources)) {
			files.map(Path::toString).filter(f -> f.endsWith(".java")).forEach(options::add);
		}
		if (ToolProvider.getSystemJavaCompiler().run(null, null, null, options.toArray(String[]::new)) != 0) {
			throw new IllegalStateException("Frost's guest does not fit this version of Minecraft");
		}
		Manifest manifest = new Manifest();
		manifest.getMainAttributes().putValue("Manifest-Version", "1.0");
		// Where Forge looks for them.
		manifest.getMainAttributes().putValue("MixinConfigs", "frost-guest.mixins.json");
		Path part = Path.of(jar + ".part");
		try (OutputStream out = Files.newOutputStream(part); JarOutputStream to = new JarOutputStream(out, manifest)) {
			for (Path from : List.of(classes, sources)) {
				List<Path> files;
				try (Stream<Path> all = Files.walk(from)) {
					files = all.filter(f -> f.toString().matches(".*\\.(class|json|toml)")).toList();
				}
				for (Path file : files) {
					to.putNextEntry(new JarEntry(from.relativize(file).toString().replace('\\', '/')));
					Files.copy(file, to);
					to.closeEntry();
				}
			}
		}
		Files.move(part, jar);
	}
}
