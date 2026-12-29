package dev.frostclient.guest;

import com.mojang.blaze3d.pipeline.RenderTarget;
import com.mojang.blaze3d.systems.RenderSystem;
//? 26.3..
import com.mojang.renderpearl.api.buffers.GpuBuffer;
import com.mojang.renderpearl.api.commands.CommandEncoder;
import com.mojang.renderpearl.api.commands.GpuFence;
//? ..26.3
//import com.mojang.blaze3d.buffers.GpuBuffer;
//import com.mojang.blaze3d.buffers.GpuFence;
//import com.mojang.blaze3d.systems.CommandEncoder;
//? end
import io.netty.buffer.Unpooled;
import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.UncheckedIOException;
import java.lang.reflect.Field;
import java.nio.ByteBuffer;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.ConnectScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.PauseScreen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.gui.screens.options.OptionsScreen;
//? ..26.3
//import net.minecraft.client.input.CharacterEvent;
//? end
import net.minecraft.client.input.KeyEvent;
import net.minecraft.client.input.MouseButtonInfo;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.multiplayer.resolver.ServerAddress;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.core.Registry;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.locale.Language;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.ComponentSerialization;
import net.minecraft.network.chat.MutableComponent;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.game.ClientboundLevelParticlesPacket;
import net.minecraft.network.protocol.game.ClientboundSoundPacket;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;
//? 26.3..
import org.lwjgl.sdl.SDLKeyboard;
//? end

/**
 * Frost's part inside Minecraft. It takes orders from Frost and sends back what mods have drawn. The other end is
 * {@code engine/client/src/guest.rs}: the numbers of the messages must be the same there.
 *
 * <p>Lines after {@code //? 26.2..26.3} are for 26.2 up to 26.3 without 26.3 itself, until the next such line. Frost takes
 * the slashes away or leaves the lines out, as the player's Minecraft needs it.
 */
public final class Guest {
	private static final int PICTURE = 1;
	private static final int SCREEN = 2;
	private static final int HINT = 3;
	private static final int HERE = 4;
	private static final int LEAVE = 5;
	private static final int OPTIONS = 6;
	private static final int SHAPES = 7;
	private static final int EFFECT = 8;
	/** Rows of a picture that are compared and sent together. */
	private static final int BAND = 16;

	private static DataOutputStream out;
	private static volatile Place place;
	private static boolean measured;
	/** The page of a mod that Frost shows. */
	private static Screen shown;
	/** Minecraft's pause menu was opened, or a page from there. */
	private static boolean paused;
	/** Frost knows that this client is in the world. */
	private static boolean here;
	/** A block or a creature of a mod is doing something of its own. What the server says reaches Frost without this client. */
	private static boolean acting;

	/** The picture that the graphics card is copying, and the last one that Frost has. */
	private static GpuBuffer copy;
	private static GpuFence copied;
	private static int width;
	private static int height;
	private static byte[] before = {};

	private record Place(double x, double y, double z, float yaw, float pitch, boolean onGround, boolean sneaking, boolean sprinting, int slot) {
	}

	private interface Order {
		void run(Minecraft game) throws IOException;
	}

	private Guest() {
	}

	public static void start() {
		// Put there by FrostGuest.java, which another class loader has loaded.
		out = new DataOutputStream(new BufferedOutputStream((OutputStream) System.getProperties().get("frost.out"), 1 << 16));
		DataInputStream in = new DataInputStream(new BufferedInputStream((InputStream) System.getProperties().get("frost.in")));
		String facts = System.getProperty("frost.facts");
		Thread listener = new Thread(facts == null ? () -> listen(in) : () -> prepare(facts), "Frost");
		listener.setDaemon(true);
		listener.start();
	}

	/** Only starts to write down what blocks and items there are, with the loader and the mods, and ends then. */
	private static void prepare(String facts) {
		try {
			awaitGame();
			Files.createDirectories(Path.of(facts));
			// Where Minecraft may ask for its registries.
			Minecraft.getInstance().submit(() -> {
				try {
					FrostPrepare.modFiles = FrostPrepare.jars(List.of(System.getProperty("frost.jars").split(File.pathSeparator)));
					FrostPrepare.main(new String[] {facts});
				} catch (IOException e) {
					throw new UncheckedIOException(e);
				}
			}).join();
			Runtime.getRuntime().halt(0);
		} catch (Throwable wrong) {
			wrong.printStackTrace();
			try {
				Throwable cause = wrong;
				while (cause.getCause() != null) {
					cause = cause.getCause();
				}
				// For Frost, which shows it to the player.
				Files.writeString(Path.of("error.txt"), cause.toString());
			} catch (IOException e) {
				// The log has it.
			}
			Runtime.getRuntime().halt(1);
		}
	}

	private static void awaitGame() throws IOException {
		while (!Minecraft.getInstance().isGameLoadFinished()) {
			try {
				Thread.sleep(20);
			} catch (InterruptedException e) {
				throw new IOException(e);
			}
		}
	}

	private static void listen(DataInputStream in) {
		try {
			while (true) {
				Order order = read(in);
				if (order != null) {
					Minecraft game = Minecraft.getInstance();
					game.execute(() -> {
						try {
							order.run(game);
						} catch (IOException e) {
							// Frost has ended, and the listener hears that too.
						}
					});
				}
			}
		} catch (IOException e) {
			// Frost has ended. There is nothing to save, and Minecraft's own way out could wait for something.
			Runtime.getRuntime().halt(0);
		}
	}

	/**
	 * Puts the length in front of the item data and the kinds of recipes that mods add, whenever they are read. The server
	 * does the same, and {@code FrostServer.java} says why.
	 */
	private static void measure() {
		try {
			for (Registry<?> types : List.of(BuiltInRegistries.DATA_COMPONENT_TYPE, BuiltInRegistries.RECIPE_DISPLAY, BuiltInRegistries.SLOT_DISPLAY)) {
				measure(types);
			}
		} catch (ReflectiveOperationException e) {
			throw new IllegalStateException(e);
		}
	}

	@SuppressWarnings("unchecked")
	private static <T> void measure(Registry<T> types) throws ReflectiveOperationException {
		for (T type : types) {
			if (!types.getKey(type).getNamespace().equals("minecraft")) {
				Field field = type.getClass().getDeclaredField("streamCodec");
				field.setAccessible(true);
				var plain = (StreamCodec<RegistryFriendlyByteBuf, Object>) field.get(type);
				replace(type, field, plain.apply(ByteBufCodecs.registryFriendlyLengthPrefixed(Integer.MAX_VALUE)));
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

	private static Order read(DataInputStream in) throws IOException {
		int kind = in.readUnsignedByte();
		switch (kind) {
			case 1 -> {
				String address = "127.0.0.1:" + in.readUnsignedShort();
				awaitGame();
				// Only once, and when the mods are there.
				if (!measured) {
					measured = true;
					measure();
				}
				return game -> connect(game, address);
			}
			case 2 -> {
				place = new Place(in.readDouble(), in.readDouble(), in.readDouble(), in.readFloat(), in.readFloat(),
						in.readBoolean(), in.readBoolean(), in.readBoolean(), in.readUnsignedByte());
				return null;
			}
			case 3 -> {
				int key = in.readInt();
				int action = in.readByte();
				int modifiers = in.readInt();
				//? 26.4..
				return game -> game.keyboardHandler.keyPress(game.getWindow().handle(), action,
						new KeyEvent(key, SDLKeyboard.SDL_GetKeyFromScancode(key, (short) 0, false), modifiers, action < 0));
				//? 26.3..26.4
				//return game -> game.keyboardHandler.keyPress(game.getWindow().handle(), action,
				//		new KeyEvent(key, SDLKeyboard.SDL_GetKeyFromScancode(key, (short) 0, false), modifiers));
				//? ..26.3
				//return game -> call(game.keyboardHandler, "keyPress", game.getWindow().handle(), action, new KeyEvent(key, 0, modifiers));
				//? end
			}
			case 4 -> {
				float x = in.readFloat();
				float y = in.readFloat();
				//? 26.3..
				return game -> game.mouseHandler.onMove(game.getWindow().handle(), x, y, 0, 0);
				//? ..26.3
				//return game -> call(game.mouseHandler, "onMove", game.getWindow().handle(), (double) x, (double) y);
				//? end
			}
			case 5 -> {
				int button = in.readUnsignedByte();
				int action = in.readByte();
				int modifiers = in.readInt();
				//? 26.3..
				return game -> game.mouseHandler.onButton(game.getWindow().handle(), new MouseButtonInfo(button, modifiers), action);
				//? ..26.3
				//return game -> call(game.mouseHandler, "onButton", game.getWindow().handle(), new MouseButtonInfo(button, modifiers), action);
				//? end
			}
			case 6 -> {
				float up = in.readFloat();
				//? 26.3..
				return game -> game.mouseHandler.onScroll(game.getWindow().handle(), 0, up);
				//? ..26.3
				//return game -> call(game.mouseHandler, "onScroll", game.getWindow().handle(), 0.0, (double) up);
				//? end
			}
			case 7 -> {
				String text = in.readUTF();
				//? 26.3..
				return game -> game.keyboardHandler.textInput(game.getWindow().handle(), text);
				//? ..26.3
				//return game -> text.codePoints().forEach(c -> call(game.keyboardHandler, "charTyped", game.getWindow().handle(), new CharacterEvent(c)));
				//? end
			}
			case 8 -> {
				int w = in.readUnsignedShort();
				int h = in.readUnsignedShort();
				int scale = in.readUnsignedByte();
				return game -> {
					game.getWindow().setWindowed(w, h);
					game.options.guiScale().set(scale);
					game.resizeGui();
				};
			}
			case 9 -> {
				int number = in.readInt();
				byte[] item = in.readNBytes(in.readInt());
				return game -> explain(game, number, item);
			}
			case 10 -> {
				return game -> {
					if (game.level != null && shown == null) {
						paused = true;
						game.setScreenAndShow(new PauseScreen(true));
					}
				};
			}
			default -> throw new IOException("unknown order " + kind);
		}
	}

	//? ..26.3
	///** Only Minecraft's own window calls these there, so they are private. */
	//private static void call(Object on, String name, Object... values) {
	//	for (var method : on.getClass().getDeclaredMethods()) {
	//		if (method.getName().equals(name) && method.getParameterCount() == values.length) {
	//			try {
	//				method.setAccessible(true);
	//				method.invoke(on, values);
	//			} catch (ReflectiveOperationException e) {
	//				throw new IllegalStateException(e);
	//			}
	//			return;
	//		}
	//	}
	//	throw new IllegalStateException(name);
	//}
	//
	//? end
	private static void connect(Minecraft game, String address) {
		ConnectScreen.startConnecting(new TitleScreen(), game, ServerAddress.parseString(address),
				new ServerData("Frost", address, ServerData.Type.OTHER), false, null);
	}

	/** The same with this client's own words for whatever Frost has none for: those of mods and of their loaders. */
	private static Component withWords(Component text) {
		MutableComponent copy = switch (text.getContents()) {
			case TranslatableContents said -> {
				Object[] values = said.getArgs().clone();
				for (int i = 0; i < values.length; i++) {
					values[i] = values[i] instanceof Component value ? withWords(value) : values[i];
				}
				Language words = Language.getInstance();
				String usual = words.has(said.getKey()) || said.getFallback() == null ? words.getOrDefault(said.getKey()) : said.getFallback();
				yield Component.translatableWithFallback(said.getKey(), usual, values);
			}
			default -> text.plainCopy();
		};
		copy.setStyle(text.getStyle());
		text.getSiblings().forEach(part -> copy.append(withWords(part)));
		return copy;
	}

	/** What Minecraft and the mods say about an item. */
	private static void explain(Minecraft game, int number, byte[] item) throws IOException {
		if (game.level == null || game.player == null) {
			return;
		}
		RegistryFriendlyByteBuf lines = new RegistryFriendlyByteBuf(Unpooled.buffer(), game.level.registryAccess());
		try {
			ItemStack stack = ItemStack.OPTIONAL_UNTRUSTED_STREAM_CODEC
					.decode(new RegistryFriendlyByteBuf(Unpooled.wrappedBuffer(item), game.level.registryAccess()));
			List<Component> all = stack.getTooltipLines(Item.TooltipContext.of(game.level), game.player, TooltipFlag.NORMAL);
			lines.writeVarInt(all.size());
			all.forEach(line -> ComponentSerialization.TRUSTED_STREAM_CODEC.encode(lines, withWords(line)));
		} catch (RuntimeException e) {
			// Of a mod, or an item that Minecraft does not take. Frost has lines of its own.
			System.err.println("No hint: " + e);
			return;
		}
		out.writeByte(HINT);
		out.writeInt(number);
		out.writeInt(lines.readableBytes());
		lines.readBytes(out, lines.readableBytes());
		out.flush();
	}

	public static int framerate() {
		Minecraft game = Minecraft.getInstance();
		return game.level == null ? game.isGameLoadFinished() ? 10 : 60 : shown == null ? 30 : 60;
	}

	public static void follow(LocalPlayer player) {
		if (!here) {
			here = true;
			tell(HERE);
		}
		Place to = place;
		if (to == null) {
			return;
		}
		player.setDeltaMovement(to.x - player.xo, to.y - player.yo, to.z - player.zo);
		player.setPos(to.x, to.y, to.z);
		player.setYRot(to.yaw);
		player.setXRot(to.pitch);
		player.setYHeadRot(to.yaw);
		player.setOnGround(to.onGround);
		player.setShiftKeyDown(to.sneaking);
		player.setSprinting(to.sprinting);
		player.getInventory().setSelectedSlot(to.slot);
	}

	/** Which page opens instead of {@code wanted}. */
	public static Screen screen(Screen wanted) {
		if (Minecraft.getInstance().level == null) {
			// Of NeoForge and Forge. No mod would run.
			if (wanted != null && wanted.getClass().getSimpleName().equals("LoadingErrorScreen")) {
				System.err.println("Error: the mods could not be loaded");
				Runtime.getRuntime().halt(1);
			}
			if (paused) {
				paused = false;
				tell(LEAVE);
			}
			return wanted;
		}
		if (paused && wanted instanceof OptionsScreen) {
			// Those of Frost are the ones that count.
			tell(OPTIONS);
			wanted = null;
		}
		// A mod's own page may open one of Minecraft's, for example a question.
		Screen next = wanted != null && shown == null && !paused && isMinecrafts(wanted) ? null : wanted;
		paused &= next != null;
		show(next);
		return next;
	}

	private static void tell(int what) {
		try {
			out.writeByte(what);
			out.flush();
		} catch (IOException e) {
			// The listener hears it too.
		}
	}

	private static void show(Screen next) {
		if ((next == null) != (shown == null)) {
			try {
				out.writeByte(SCREEN);
				out.writeBoolean(next != null);
				out.flush();
			} catch (IOException e) {
				// The listener hears it too.
			}
		}
		shown = next;
	}

	private static boolean isMinecrafts(Screen screen) {
		String name = screen.getClass().getName();
		return name.startsWith("net.minecraft.") || name.startsWith("com.mojang.");
	}

	/** Minecraft has drawn a picture into {@code target}. */
	public static void drawn(RenderTarget target) {
		if (Minecraft.getInstance().level == null) {
			// The next world begins with an empty picture on both sides.
			before = new byte[before.length];
			Shapes.forget();
			here = false;
			show(null);
			return;
		}
		//? 26.2..
		if (Minecraft.getInstance().gui.overlay() != null) {
		//? ..26.2
		//if (Minecraft.getInstance().getOverlay() != null) {
		//? end
			// Minecraft's picture for loading.
			return;
		}
		sendShapes();
		if (copied != null) {
			if (!copied.awaitCompletion(0)) {
				return;
			}
			copied.close();
			copied = null;
			send();
		}
		if (copy == null || width != target.width || height != target.height) {
			if (copy != null) {
				copy.close();
			}
			width = target.width;
			height = target.height;
			before = new byte[width * height * 4];
			copy = RenderSystem.getDevice().createBuffer(() -> "Frost", GpuBuffer.USAGE_MAP_READ | GpuBuffer.USAGE_COPY_DST, before.length);
		}
		CommandEncoder encoder = RenderSystem.getDevice().createCommandEncoder();
		//? 26.4..
		encoder.copyTextureToBuffer(target.getColorTexture(), copy, 0, 0);
		//? ..26.4
		//encoder.copyTextureToBuffer(target.getColorTexture(), copy, 0, () -> { }, 0);
		//? end
		copied = encoder.createFence();
	}

	/** The block or the creature with this name begins to act. */
	public static void acts(String name) {
		acting = !name.startsWith("minecraft:");
	}

	public static void rests() {
		acting = false;
	}

	public static void particle(ParticleOptions what, boolean far, boolean always, double x, double y, double z, double vx, double vy, double vz) {
		if (acting) {
			// With a count of 0 the spread is the way it flies.
			effect(false, ClientboundLevelParticlesPacket.STREAM_CODEC, new ClientboundLevelParticlesPacket(
					what, far, always, x, y, z, (float) vx, (float) vy, (float) vz, 1, 0));
		}
	}

	public static void sound(SoundEvent what, SoundSource source, double x, double y, double z, float volume, float pitch) {
		if (acting) {
			effect(true, ClientboundSoundPacket.STREAM_CODEC, new ClientboundSoundPacket(
					BuiltInRegistries.SOUND_EVENT.wrapAsHolder(what), source, x, y, z, volume, pitch, 0));
		}
	}

	private static <T> void effect(boolean sound, StreamCodec<RegistryFriendlyByteBuf, T> form, T what) {
		RegistryFriendlyByteBuf bytes = new RegistryFriendlyByteBuf(Unpooled.buffer(), Minecraft.getInstance().level.registryAccess());
		try {
			form.encode(bytes, what);
		} catch (RuntimeException e) {
			// The mod has not registered it, so Frost does not know it either.
			return;
		}
		try {
			out.writeByte(EFFECT);
			out.writeInt(1 + bytes.readableBytes());
			out.writeBoolean(sound);
			bytes.readBytes(out, bytes.readableBytes());
			out.flush();
		} catch (IOException e) {
			// The listener hears it too.
		}
	}

	private static void sendShapes() {
		try {
			byte[] shapes = Shapes.now(Minecraft.getInstance());
			if (shapes != null) {
				out.writeByte(SHAPES);
				out.writeInt(shapes.length);
				out.write(shapes);
				out.flush();
			}
		} catch (IOException e) {
			// The listener hears it too.
		}
	}

	/** Only what is different from the last picture. */
	private static void send() {
		//? 26.2..
		try (var view = copy.map(true, false)) {
		//? ..26.2
		//try (var view = RenderSystem.getDevice().createCommandEncoder().mapBuffer(copy, true, false)) {
		//? end
			ByteBuffer now = view.data();
			ByteBuffer old = ByteBuffer.wrap(before);
			int row = width * 4;
			// Minecraft's pictures begin at the bottom.
			int start = -1;
			boolean any = false;
			for (int y = 0; y <= height; y += BAND) {
				int rows = Math.min(BAND, height - y);
				int from = (height - y - rows) * row;
				boolean same = rows <= 0 || now.slice(from, rows * row).mismatch(old.slice(from, rows * row)) < 0;
				if (!same && start < 0) {
					start = y;
				} else if (same && start >= 0) {
					send(now, start, Math.min(y, height) - start);
					start = -1;
					any = true;
				}
			}
			if (start >= 0) {
				send(now, start, height - start);
				any = true;
			}
			if (any) {
				out.flush();
			}
		} catch (IOException e) {
			// The listener hears it too.
		}
	}

	private static void send(ByteBuffer now, int y, int rows) throws IOException {
		int row = width * 4;
		int from = (height - y - rows) * row;
		now.get(from, before, from, rows * row);
		out.writeByte(PICTURE);
		out.writeShort(width);
		out.writeShort(height);
		out.writeShort(y);
		out.writeShort(rows);
		for (int i = rows - 1; i >= 0; i--) {
			out.write(before, from + i * row, row);
		}
	}
}
