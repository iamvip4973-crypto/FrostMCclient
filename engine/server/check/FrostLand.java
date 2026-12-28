import java.io.DataInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.Label;
import java.lang.classfile.MethodModel;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandles;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.net.InetAddress;
import java.net.Socket;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.BitSet;
import java.util.EnumSet;
import java.util.HexFormat;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentLinkedDeque;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Function;

import io.netty.buffer.Unpooled;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.resources.Identifier;
import net.minecraft.util.Util;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.CarvingMask;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.VerticalAnchor;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.DensityBuffer;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;

/**
 * Runs Minecraft's server with the land that Frost's Rust code makes, to compare the two. Not part of what players get. Caves
 * are dug where Minecraft digs them, and trees, villages and creatures come from Minecraft. Whenever something is not as
 * expected, Minecraft makes the land itself.
 *
 * <p>In the folder of a server: `java -cp <Minecraft's server and its libraries> FrostLand.java --nogui`, with
 * `FROST_LAND` as `examples/land_host.rs` prints it. With `-Dfrost.land.check=true` Minecraft makes every chunk as well,
 * and the differences are printed. The other side is `src/host.rs`, which also describes what is sent.
 */
final class FrostLand {
	private static final String GENERATOR = "net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator";
	private static final String FIELD = "frostLand";
	private static final int HEIGHT = 384;
	private static final int LOWEST = -64;
	/** The port and the secret, if Frost makes land. */
	private static final String WHERE = System.getenv("FROST_LAND");
	private static boolean ready;

	private FrostLand() {
	}

	public static void main(String[] args) throws Exception {
		prepare();
		net.minecraft.SharedConstants.tryDetectVersion();
		net.minecraft.server.Bootstrap.bootStrap();
		begin(Path.of("world"));
		net.minecraft.server.Main.main(args);
	}

	/** Puts a question to Frost in front of Minecraft's own method. To be called before Minecraft loads that class. */
	static void prepare() {
		if (WHERE == null) {
			return;
		}
		try {
			ClassLoader loader = ClassLoader.getSystemClassLoader();
			byte[] bytes;
			try (InputStream in = loader.getResourceAsStream(GENERATOR.replace('.', '/') + ".class")) {
				bytes = in.readAllBytes();
			}
			Class<?> neighbour = Class.forName("net.minecraft.world.level.levelgen.Heightmap", false, loader);
			MethodHandles.privateLookupIn(neighbour, MethodHandles.lookup()).defineClass(changed(bytes));
			ready = true;
		} catch (ReflectiveOperationException | IOException | LinkageError | RuntimeException e) {
			System.err.println("Minecraft makes the land itself: " + e);
		}
	}

	/** To be called once Minecraft has its blocks. Data packs may change the rules of the land, and Frost knows only Minecraft's. */
	static void begin(Path world) {
		String[] packs = world.resolve("datapacks").toFile().list();
		if (!ready || packs != null && packs.length > 0) {
			return;
		}
		try {
			String[] parts = WHERE.split(" ");
			NoiseBasedChunkGenerator.class.getField(FIELD).set(null, new Work(Integer.parseInt(parts[0]), HexFormat.of().parseHex(parts[1])));
		} catch (ReflectiveOperationException | LinkageError | RuntimeException e) {
			System.err.println("Minecraft makes the land itself: " + e);
		}
	}

	/** {@code if (frostLand != null && (answer = frostLand.apply(arguments)) != null) return answer;} */
	private static byte[] changed(byte[] bytes) {
		ClassDesc self = ClassDesc.of(GENERATOR);
		ClassDesc function = ClassDesc.of(Function.class.getName());
		ClassDesc future = ClassDesc.of(CompletableFuture.class.getName());
		int[] found = {0};
		CodeTransform question = CodeTransform.ofStateful(() -> new CodeTransform() {
			@Override
			public void atStart(CodeBuilder code) {
				Label none = code.newLabel();
				Label go = code.newLabel();
				code.getstatic(self, FIELD, function).ifnull(go);
				code.getstatic(self, FIELD, function).loadConstant(7).anewarray(ConstantDescs.CD_Object);
				for (int i = 0; i < 7; i++) {
					code.dup().loadConstant(i).aload(i).aastore();
				}
				code.invokeinterface(function, "apply", MethodTypeDesc.of(ConstantDescs.CD_Object, ConstantDescs.CD_Object));
				code.dup().ifnull(none).checkcast(future).areturn();
				code.labelBinding(none).pop().labelBinding(go);
			}

			@Override
			public void accept(CodeBuilder code, java.lang.classfile.CodeElement element) {
				code.with(element);
			}
		});
		ClassFile file = ClassFile.of();
		byte[] result = file.transformClass(file.parse(bytes), ClassTransform.transformingMethodBodies(method -> wanted(method, found), question)
			.andThen(ClassTransform.endHandler(type -> type.withField(FIELD, function, ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC))));
		if (found[0] != 1) {
			throw new IllegalStateException("another form of Minecraft");
		}
		return result;
	}

	private static boolean wanted(MethodModel method, int[] found) {
		boolean yes = method.methodName().equalsString("buildTerrain") && method.methodTypeSymbol().parameterCount() == 6
			&& method.methodTypeSymbol().returnType().displayName().equals("CompletableFuture");
		found[0] += yes ? 1 : 0;
		return yes;
	}

	/** Uses Minecraft's classes, so it is only loaded with the first chunk. */
	private static final class Work implements Function<Object[], Object> {
		/** Compares with what Minecraft makes and keeps that. Only for tests. */
		private static final boolean CHECK = Boolean.getBoolean("frost.land.check");
		private final int port;
		private final byte[] secret;
		private final Method dig = own("generateCarvingMask", 7);
		private final Field dug = bits();
		private final Method original = own("buildTerrain", 7);
		private final ConcurrentLinkedDeque<Line> free = new ConcurrentLinkedDeque<>();
		private final AtomicInteger failures = new AtomicInteger();

		Work(int port, byte[] secret) {
			this.port = port;
			this.secret = secret;
		}

		private static Method own(String name, int parameters) {
			for (Method method : NoiseBasedChunkGenerator.class.getDeclaredMethods()) {
				if (method.getName().equals(name) && method.getParameterCount() == parameters && !method.isSynthetic()) {
					method.setAccessible(true);
					return method;
				}
			}
			throw new IllegalStateException("another form of Minecraft");
		}

		/** Minecraft's own covers only the heights where caves are dug. */
		private BitSet whole(CarvingMask mask) throws IllegalAccessException {
			BitSet to = new BitSet(HEIGHT * 256);
			if (mask == null) {
				return to;
			}
			BitSet from = (BitSet) dug.get(mask);
			int tall = mask.maxY() - mask.minY() + 1;
			for (int start = from.nextSetBit(0); start >= 0;) {
				// Never past the end of a column.
				int end = Math.min(from.nextClearBit(start), (start / tall + 1) * tall);
				int at = start / tall * HEIGHT + start % tall + mask.minY() - LOWEST;
				to.set(at, at + end - start);
				start = from.nextSetBit(end);
			}
			return to;
		}

		private static Field bits() {
			for (Field field : CarvingMask.class.getDeclaredFields()) {
				if (field.getType() == BitSet.class) {
					field.setAccessible(true);
					return field;
				}
			}
			throw new IllegalStateException("another form of Minecraft");
		}

		@Override
		@SuppressWarnings("unchecked")
		public Object apply(Object[] all) {
			NoiseBasedChunkGenerator generator = (NoiseBasedChunkGenerator) all[0];
			ChunkAccess chunk = (ChunkAccess) all[1];
			// Next to land of an older Minecraft the new one has to fit. The biomes named here get shapes that Frost does not make.
			boolean known = failures.get() < 3 && ((Blender) all[2]).isEmpty() && chunk.getMinY() == LOWEST && chunk.getHeight() == HEIGHT
				&& generator.stable(NoiseGeneratorSettings.OVERWORLD)
				&& generator.getBiomeSource() instanceof MultiNoiseBiomeSource source && source.stable(MultiNoiseBiomeSourceParameterLists.OVERWORLD)
				&& ((Set<Holder<Biome>>) all[6]).stream().noneMatch(b -> b.is(Biomes.BADLANDS) || b.is(Biomes.ERODED_BADLANDS)
					|| b.is(Biomes.WOODED_BADLANDS) || b.is(Biomes.FROZEN_OCEAN) || b.is(Biomes.DEEP_FROZEN_OCEAN));
			return known ? CompletableFuture.supplyAsync(() -> make(all), Util.backgroundExecutor()) : null;
		}

		private Object make(Object[] all) {
			ChunkAccess chunk = (ChunkAccess) all[1];
			byte[] answer = null;
			try {
				answer = ask(all);
			} catch (IOException | ReflectiveOperationException | RuntimeException e) {
				failures.incrementAndGet();
				System.err.println("Minecraft makes this land itself: " + e + " at " + e.getStackTrace()[0]);
			}
			if (answer != null && !CHECK) {
				put(chunk, answer);
				return chunk;
			}
			try {
				Object made = original.invoke(all[0], chunk, all[2], all[3], all[4], all[5], all[6],
					((NoiseBasedChunkGenerator) all[0]).generatorSettings().value().noiseSettings());
				if (answer != null) {
					compare(chunk, answer);
				}
				return made;
			} catch (InvocationTargetException e) {
				throw new IllegalStateException(e.getCause());
			} catch (IllegalAccessException e) {
				throw new IllegalStateException(e);
			}
		}

		private byte[] ask(Object[] all) throws IOException, ReflectiveOperationException {
			NoiseBasedChunkGenerator generator = (NoiseBasedChunkGenerator) all[0];
			ChunkAccess chunk = (ChunkAccess) all[1];
			RandomState random = (RandomState) all[3];
			NoiseBiomeResolver biomes = ((MultiNoiseBiomeSource) generator.getBiomeSource())
				.createResolver(random.createClimateSampler(SamplerContext.EMPTY_UNCACHED));
			Object mask = dig.invoke(generator, chunk, all[2], random, all[5], biomes, chunk, VerticalAnchor.Context.from(generator, chunk));
			BitSet dug = whole((CarvingMask) mask);
			Beardifier beard = Beardifier.forStructuresInChunk((StructureManager) all[4], chunk.getPos());
			boolean bent = beard != Beardifier.EMPTY;
			ByteBuffer question = ByteBuffer.allocate(9 + (bent ? HEIGHT * 1024 : 0) + (dug.isEmpty() ? 0 : HEIGHT * 32)).order(ByteOrder.LITTLE_ENDIAN);
			question.putInt(chunk.getPos().x()).putInt(chunk.getPos().z()).put((byte) ((bent ? 1 : 0) | (dug.isEmpty() ? 0 : 2)));
			if (bent) {
				DensityVolume volume = new DensityVolume(16, HEIGHT, 16, chunk.getPos().getMinBlockX(), LOWEST, chunk.getPos().getMinBlockZ());
				DensityBuffer more = DensityBuffer.createUnpooled(volume.size());
				beard.sampleVolume(SamplerContext.EMPTY_UNCACHED, more, volume);
				for (int i = 0; i < HEIGHT * 256; i++) {
					question.putFloat(more.get((i & 15) * volume.strideX() + (i >> 8) * volume.strideY() + (i >> 4 & 15) * volume.strideZ()));
				}
			}
			if (!dug.isEmpty()) {
				question.put(dug.toByteArray());
			}
			Line line = free.poll();
			if (line == null) {
				line = new Line(port, secret, random.seed());
			}
			byte[] answer;
			try {
				answer = line.ask(question.array());
			} catch (IOException e) {
				line.socket.close();
				throw e;
			}
			free.push(line);
			return answer;
		}

		private static void put(ChunkAccess chunk, byte[] answer) {
			FriendlyByteBuf in = new FriendlyByteBuf(Unpooled.wrappedBuffer(answer));
			for (LevelChunkSection section : chunk.getSections()) {
				// Two zeros: no bits for each block, and all of them are air.
				if (in.getShort(in.readerIndex()) == 0) {
					in.skipBytes(2);
				} else {
					section.getStates().read(in);
					section.recalcBlockCounts();
				}
			}
			for (int left = in.readIntLE(); left > 0; left--) {
				int place = in.readIntLE();
				chunk.markPosForPostProcessing(chunk.getPos().getBlockAt(place & 15, LOWEST + (place >> 12) * 16 + (place >> 4 & 15), place >> 8 & 15));
			}
			Heightmap.primeHeightmaps(chunk, EnumSet.of(Heightmap.Types.OCEAN_FLOOR_WG, Heightmap.Types.WORLD_SURFACE_WG));
		}

		private static void compare(ChunkAccess chunk, byte[] answer) {
			FriendlyByteBuf in = new FriendlyByteBuf(Unpooled.wrappedBuffer(answer));
			Map<String, Integer> different = new TreeMap<>();
			for (LevelChunkSection section : chunk.getSections()) {
				PalettedContainer<BlockState> states = section.getStates().recreate();
				states.read(in);
				for (int i = 0; i < 4096; i++) {
					BlockState theirs = section.getBlockState(i & 15, i >> 8, i >> 4 & 15);
					BlockState ours = states.get(i & 15, i >> 8, i >> 4 & 15);
					if (theirs != ours) {
						different.merge(ours + " instead of " + theirs, 1, Integer::sum);
					}
				}
			}
			System.err.println("LAND " + chunk.getPos() + " " + different + " heights " + chunk.getHeightmaps().stream().map(Map.Entry::getKey).toList());
		}
	}

	/** A connection to Frost, for one chunk at a time. */
	private static final class Line {
		final Socket socket;
		private final DataInputStream in;

		Line(int port, byte[] secret, long seed) throws IOException {
			socket = new Socket(InetAddress.getByAddress(new byte[] {127, 0, 0, 1}), port);
			socket.setTcpNoDelay(true);
			socket.setSoTimeout(20_000);
			in = new DataInputStream(socket.getInputStream());
			byte[] names = ask(ByteBuffer.allocate(24).order(ByteOrder.LITTLE_ENDIAN).put(secret).putLong(seed).array());
			String[] all = new String(names, StandardCharsets.UTF_8).split("\n");
			ByteBuffer states = ByteBuffer.allocate(all.length * 4).order(ByteOrder.LITTLE_ENDIAN);
			for (String name : all) {
				Block block = BuiltInRegistries.BLOCK.getOptional(Identifier.parse(name)).orElseThrow(() -> new IOException("no block " + name));
				states.putInt(Block.getId(block.defaultBlockState()));
			}
			socket.getOutputStream().write(states.array());
		}

		byte[] ask(byte[] question) throws IOException {
			socket.getOutputStream().write(question);
			byte[] answer = new byte[Integer.reverseBytes(in.readInt())];
			in.readFully(answer);
			return answer;
		}
	}
}
