import java.io.FilterInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.Arrays;
import java.util.UUID;

/**
 * Runs a Minecraft server for as long as Frost lives. When Frost ends, even by a crash, the server's input ends too.
 * Then this ends the server in the way that saves the world.
 *
 * <p>Most of a server's start does not depend on the world, so it is done before the player has chosen one. The first
 * line of the input has the player's name, whether they may use commands and the server's arguments, with tabs between them.
 *
 * <p>NeoForge and Forge start in their own way: then the arguments are the loader's class and what it wants to be told.
 * They read the server's arguments at once, so everything waits for the player.
 */
public final class FrostServer {
	private FrostServer() {
	}

	public static void main(String[] args) throws Exception {
		InputStream in = new Watched(System.in);
		System.setIn(in);
		ClassLoader game = args.length > 0 ? null : fabric();
		if (game != null) {
			try {
				call(game, "net.minecraft.SharedConstants", "tryDetectVersion");
				call(game, "net.minecraft.server.Bootstrap", "bootStrap");
			} catch (ReflectiveOperationException e) {
				// The server does the same itself. It only takes longer.
				System.err.println("No early start: " + e);
			}
		}
		byte[] line = new byte[4096];
		int length = 0;
		for (int next = in.read(); next != '\n'; next = in.read()) {
			if (next < 0 || length == line.length) {
				return;
			}
			line[length++] = (byte) next;
		}
		String[] all = new String(line, 0, length, StandardCharsets.UTF_8).split("\t");
		admit(all[0], Boolean.parseBoolean(all[1]));
		String[] rest = Arrays.copyOfRange(all, 2, all.length);
		follow(all[0], Path.of(after(rest, "--universe"), after(rest, "--world")));
		if (game != null) {
			game.loadClass("net.minecraft.server.Main").getMethod("main", String[].class).invoke(null, (Object) rest);
		} else {
			String[] both = Arrays.copyOfRange(args, 1, args.length + rest.length);
			System.arraycopy(rest, 0, both, args.length - 1, rest.length);
			ClassLoader.getSystemClassLoader().loadClass(args[0]).getMethod("main", String[].class).invoke(null, (Object) both);
			game = server();
		}
		// The mods are there now, and Frost joins only later.
		measure(game);
	}

	/**
	 * Puts the length in front of the item data and the kinds of recipes that mods add, whenever they are sent. Only the mod
	 * knows their form, and without the length Frost could not find what comes after them. FrostPrepare.java and Guest.java do
	 * the same.
	 */
	private static void measure(ClassLoader game) throws ReflectiveOperationException {
		Class<?> registries = game.loadClass("net.minecraft.core.registries.BuiltInRegistries");
		Method name = game.loadClass("net.minecraft.core.Registry").getMethod("getKey", Object.class);
		Class<?> codec = game.loadClass("net.minecraft.network.codec.StreamCodec");
		Method apply = codec.getMethod("apply", game.loadClass("net.minecraft.network.codec.StreamCodec$CodecOperation"));
		Object prefix = game.loadClass("net.minecraft.network.codec.ByteBufCodecs").getMethod("registryFriendlyLengthPrefixed", int.class).invoke(null, Integer.MAX_VALUE);
		for (String registry : new String[] {"DATA_COMPONENT_TYPE", "RECIPE_DISPLAY", "SLOT_DISPLAY"}) {
			Object types = registries.getField(registry).get(null);
			for (Object type : (Iterable<?>) types) {
				if (!name.invoke(types, type).toString().startsWith("minecraft:")) {
					Field form = type.getClass().getDeclaredField("streamCodec");
					form.setAccessible(true);
					replace(type, form, apply.invoke(form.get(type), prefix));
				}
			}
		}
	}

	/** Has the same places in memory as a record of two objects. */
	private static final class Pair {
		Object first;
		Object second;
	}

	/** Java lets nobody change a record, so for those it goes past Java, to the place where the old one was found. */
	@SuppressWarnings("removal")
	private static void replace(Object in, Field field, Object with) throws ReflectiveOperationException {
		if (!in.getClass().isRecord()) {
			field.set(in, with);
			return;
		}
		Field own = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
		own.setAccessible(true);
		sun.misc.Unsafe memory = (sun.misc.Unsafe) own.get(null);
		long place = memory.objectFieldOffset(Pair.class.getDeclaredField("second"));
		if (in.getClass().getRecordComponents().length != 2 || memory.getObject(in, place) != field.get(in)) {
			throw new NoSuchFieldException(field.toString());
		}
		memory.putObject(in, place, with);
	}

	/** Where Minecraft's classes come from once a loader has started it: the server's own thread knows. */
	private static ClassLoader server() throws InterruptedException {
		while (true) {
			for (Thread thread : Thread.getAllStackTraces().keySet()) {
				if (thread.getName().equals("Server thread")) {
					return thread.getContextClassLoader();
				}
			}
			Thread.sleep(50);
		}
	}

	/** Where Minecraft's classes come from: Fabric with its mods if Frost put it on the class path. */
	private static ClassLoader fabric() throws ReflectiveOperationException {
		ClassLoader plain = ClassLoader.getSystemClassLoader();
		Class<?> knot;
		try {
			knot = plain.loadClass("net.fabricmc.loader.impl.launch.knot.Knot");
		} catch (ClassNotFoundException e) {
			return plain;
		}
		Object server = plain.loadClass("net.fabricmc.api.EnvType").getField("SERVER").get(null);
		String[] args = {"--nogui"};
		return (ClassLoader) knot.getMethod("init", String[].class).invoke(knot.getConstructor(server.getClass()).newInstance(server), (Object) args);
	}

	private static UUID id(String player) {
		return UUID.nameUUIDFromBytes(("OfflinePlayer:" + player).getBytes(StandardCharsets.UTF_8));
	}

	private static String after(String[] args, String key) {
		return args[Arrays.asList(args).indexOf(key) + 1];
	}

	/**
	 * A world on this computer has one player, whatever the name. What belonged to the id in `player.txt` belongs to this
	 * one now: after a change of the name, and in worlds that were copied from Minecraft.
	 */
	private static void follow(String player, Path world) throws IOException {
		Path note = world.resolve("player.txt");
		String now = id(player).toString();
		String before = Files.exists(note) ? Files.readString(note).strip() : now;
		if (!before.equals(now)) {
			// The later ones are those of worlds from before 26.1. Minecraft moves them itself.
			for (String folder : new String[] {"players/data", "players/stats", "players/advancements", "playerdata", "stats", "advancements"}) {
				for (String ending : new String[] {".dat", ".json"}) {
					Path old = world.resolve(folder).resolve(before + ending);
					if (Files.exists(old)) {
						Files.move(old, old.resolveSibling(now + ending), StandardCopyOption.REPLACE_EXISTING);
					}
				}
			}
		}
		Files.createDirectories(world);
		Files.writeString(note, now);
	}

	/**
	 * Only this player may come in. Not with the server's own commands, because they ask Mojang for the name and so get
	 * the id of an account, while a player without one has an id made from the name.
	 */
	private static void admit(String player, boolean commands) throws IOException {
		String who = "\"uuid\": \"" + id(player) + "\", \"name\": \"" + player + "\"";
		Files.writeString(Path.of("whitelist.json"), "[{" + who + "}]");
		String operator = "[{" + who + ", \"level\": 4, \"bypassesPlayerLimit\": false}]";
		Files.writeString(Path.of("ops.json"), commands ? operator : "[]");
	}

	private static void call(ClassLoader game, String type, String method) throws ReflectiveOperationException {
		try {
			game.loadClass(type).getMethod(method).invoke(null);
		} catch (InvocationTargetException e) {
			throw new ReflectiveOperationException(e.getCause());
		}
	}

	private static final class Watched extends FilterInputStream {
		Watched(InputStream in) {
			super(in);
		}

		@Override
		public int read() throws IOException {
			return watch(super.read());
		}

		@Override
		public int read(byte[] bytes, int offset, int length) throws IOException {
			return watch(super.read(bytes, offset, length));
		}

		private static int watch(int result) {
			if (result < 0) {
				// Minecraft saves in its shutdown hook. Not on this thread, because the hook may wait for it.
				new Thread(() -> System.exit(0), "Frost has ended").start();
			}
			return result;
		}
	}
}
