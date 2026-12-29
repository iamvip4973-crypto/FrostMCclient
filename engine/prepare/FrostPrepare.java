import com.google.gson.Gson;
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.io.IOException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import net.minecraft.SharedConstants;
import net.minecraft.client.animation.AnimationChannel;
import net.minecraft.client.animation.AnimationDefinition;
import net.minecraft.client.animation.Keyframe;
import net.minecraft.client.color.block.BlockColors;
import net.minecraft.client.color.block.BlockTintSource;
import net.minecraft.client.model.geom.LayerDefinitions;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.renderer.BiomeColors;
import net.minecraft.client.renderer.block.BlockAndTintGetter;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.RegistryLayer;
import net.minecraft.tags.TagLoader;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectCategory;
import net.minecraft.world.entity.EntityAttachment;
import net.minecraft.world.entity.EntityAttachments;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTabs;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.item.alchemy.Potion;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.level.material.MapColor;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * Asks the player's own Minecraft for the facts that Frost needs and that Minecraft does not ship as data: ids,
 * collision boxes, light values and the geometry of entity models. Runs once per installation. The output stays on the
 * player's computer and is never part of Frost.
 *
 * <p>Usage: {@code java -cp <client jar and its libraries> FrostPrepare.java <output directory>}
 */
public final class FrostPrepare {
	private static final Map<String, Integer> SHAPES = new LinkedHashMap<>();
	private static final List<String> BIOME_TINTS = List.of("grass", "foliage", "dry_foliage", "water");
	private static final List<String> ANIMATED = List.of("Armadillo", "BabyArmadillo", "BabyAxolotl", "BabyRabbit", "Bat", "Breeze", "Camel", "CamelBaby",
			"CopperGolem", "Creaking", "FoxBaby", "Frog", "Nautilus", "Rabbit", "Sniffer", "Warden");
	private static BlockColors colors;
	/** Adds the blocks and items of mods. Set by FrostPrepareMods. */
	public static Runnable mods = () -> { };
	/** Where the files of those mods are, each as in a jar. */
	public static List<Path> modFiles = List.of();
	/** What comes from data packs, with the kinds that mods add. Null if there are only Minecraft's. */
	public static List<RegistryDataLoader.RegistryData<?>> kinds;

	private FrostPrepare() {
	}

	/** The files of these jars, and of the ones within them, as `modFiles` wants them. */
	public static List<Path> jars(List<String> jars) throws IOException {
		List<Path> roots = new java.util.ArrayList<>();
		for (String jar : jars) {
			open(Path.of(jar), roots);
		}
		return roots;
	}

	private static void open(Path jar, List<Path> roots) throws IOException {
		// Stays open until the program ends.
		Path root = java.nio.file.FileSystems.newFileSystem(jar).getPath("/");
		roots.add(root);
		// NeoForge and Forge keep them there.
		Path within = root.resolve("META-INF/jarjar");
		if (Files.isDirectory(within)) {
			try (var files = Files.list(within)) {
				for (Path file : files.filter(f -> f.toString().endsWith(".jar")).toList()) {
					open(file, roots);
				}
			}
		}
	}

	public static void main(String[] args) throws IOException {
		Path out = Files.createDirectories(Path.of(args[0]));
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		mods.run();
		measure();
		colors = BlockColors.createDefault();
		write(out.resolve("blocks.json"), blocks());
		write(out.resolve("registries.json"), registries());
		RegistryAccess access = serverRegistries();
		write(out.resolve("items.json"), items(access));
		write(out.resolve("tabs.json"), tabs(access));
		write(out.resolve("entities.json"), entities());
		write(out.resolve("life.json"), life());
		write(out.resolve("models.json"), models());
		write(out.resolve("animations.json"), animations());
		write(out.resolve("maps.json"), mapColors());
		write(out.resolve("effects.json"), effects());
		write(out.resolve("climate.json"), climate());
	}

	/**
	 * Puts the length in front of the item data that mods add, whenever it is written. {@code FrostServer.java} says why.
	 */
	private static void measure() {
		for (DataComponentType<?> type : BuiltInRegistries.DATA_COMPONENT_TYPE) {
			if (!BuiltInRegistries.DATA_COMPONENT_TYPE.getKey(type).getNamespace().equals("minecraft")) {
				try {
					measure(type);
				} catch (ReflectiveOperationException e) {
					throw new IllegalStateException(e);
				}
			}
		}
	}

	private static <T> void measure(DataComponentType<T> type) throws ReflectiveOperationException {
		StreamCodec<? super RegistryFriendlyByteBuf, T> plain = type.streamCodec();
		StreamCodec<RegistryFriendlyByteBuf, T> form = StreamCodec.of(plain::encode, plain::decode);
		var field = type.getClass().getDeclaredField("streamCodec");
		field.setAccessible(true);
		field.set(type, form.apply(ByteBufCodecs.registryFriendlyLengthPrefixed(Integer.MAX_VALUE)));
	}

	/** Names of Minecraft's own things are written without the namespace. */
	private static String name(Identifier id) {
		return id.getNamespace().equals("minecraft") ? id.getPath() : id.toString();
	}

	private static void write(Path file, JsonObject json) throws IOException {
		Files.writeString(file, new Gson().toJson(json));
	}

	/** What effects change and what potions hold, by name, and the colours of fireworks that have names. */
	private static JsonObject effects() {
		JsonObject effects = new JsonObject();
		for (MobEffect effect : BuiltInRegistries.MOB_EFFECT) {
			JsonArray changes = new JsonArray();
			effect.createModifiers(0, (attribute, modifier) -> {
				JsonArray change = new JsonArray();
				change.add(name(attribute.unwrapKey().orElseThrow().identifier()));
				change.add(modifier.operation().ordinal());
				change.add(modifier.amount());
				changes.add(change);
			});
			JsonObject row = new JsonObject();
			row.addProperty("bad", effect.getCategory() == MobEffectCategory.HARMFUL);
			row.add("changes", changes);
			effects.add(name(BuiltInRegistries.MOB_EFFECT.getKey(effect)), row);
		}
		JsonObject potions = new JsonObject();
		for (Potion potion : BuiltInRegistries.POTION) {
			JsonArray held = new JsonArray();
			for (var effect : potion.getEffects()) {
				JsonArray row = new JsonArray();
				row.add(BuiltInRegistries.MOB_EFFECT.getId(effect.getEffect().value()));
				row.add(effect.getAmplifier());
				row.add(effect.getDuration());
				held.add(row);
			}
			potions.add(name(BuiltInRegistries.POTION.getKey(potion)), held);
		}
		JsonObject fireworks = new JsonObject();
		for (DyeColor color : DyeColor.VALUES) {
			fireworks.addProperty(color.getName(), Versions.firework(color));
		}
		JsonObject json = new JsonObject();
		json.add("effects", effects);
		json.add("potions", potions);
		json.add("fireworks", fireworks);
		return json;
	}

	/** The 256 colours of maps as they are drawn. */
	private static JsonObject mapColors() {
		JsonArray colors = new JsonArray();
		for (int color = 0; color < 256; color++) {
			colors.add(MapColor.getColorFromPackedId(color));
		}
		JsonObject json = new JsonObject();
		json.add("colors", colors);
		return json;
	}

	private static int shape(VoxelShape shape) {
		JsonArray boxes = new JsonArray();
		for (var box : shape.toAabbs()) {
			for (double edge : new double[] {box.minX, box.minY, box.minZ, box.maxX, box.maxY, box.maxZ}) {
				boxes.add(edge);
			}
		}
		return SHAPES.computeIfAbsent(boxes.toString(), key -> SHAPES.size());
	}

	/** Whether a click with any item can do something with this block, such as opening it. */
	private static boolean answersClicks(Block block) {
		for (Class<?> type = block.getClass(); type != BlockBehaviour.class; type = type.getSuperclass()) {
			for (var method : type.getDeclaredMethods()) {
				if (method.getName().equals("useWithoutItem")) {
					return true;
				}
			}
		}
		return false;
	}

	/** By name: the block that the item places, or null, and its components as Minecraft's own report writes them. */
	private static JsonObject items(RegistryAccess access) {
		var ops = access.createSerializationContext(com.mojang.serialization.JsonOps.INSTANCE);
		JsonObject json = new JsonObject();
		for (var item : BuiltInRegistries.ITEM) {
			JsonObject row = new JsonObject();
			row.add("components", net.minecraft.core.component.DataComponentMap.CODEC.encodeStart(ops, item.components()).getOrThrow());
			if (item instanceof BlockItem placing) {
				row.addProperty("block", name(BuiltInRegistries.BLOCK.getKey(placing.getBlock())));
			}
			json.add(name(BuiltInRegistries.ITEM.getKey(item)), row);
		}
		return json;
	}

	/** What a server without data packs of its own has in its registries, with the same ids. */
	private static RegistryAccess serverRegistries() {
		List<net.minecraft.server.packs.PackResources> packs = new java.util.ArrayList<>();
		packs.add(Versions.files());
		for (Path files : modFiles) {
			var about = new net.minecraft.server.packs.PackLocationInfo(files.toUri().toString(), net.minecraft.network.chat.Component.empty(),
					net.minecraft.server.packs.repository.PackSource.BUILT_IN, java.util.Optional.empty());
			packs.add(new net.minecraft.server.packs.PathPackResources(about, files));
		}
		try (var files = new net.minecraft.server.packs.resources.MultiPackResourceManager(net.minecraft.server.packs.PackType.SERVER_DATA, packs)) {
			var layers = RegistryLayer.createRegistryAccess();
			var tags = TagLoader.loadTagsForExistingRegistries(files, layers.getLayer(RegistryLayer.STATIC));
			// Its name and that of the list have changed, but not its place.
			var layer = RegistryLayer.values()[1];
			var known = TagLoader.buildUpdatedLookups(layers.getAccessForLoading(layer), tags);
			var world = RegistryDataLoader.load(files, known, kinds == null ? Versions.registries() : kinds, Runnable::run).join();
			tags.forEach(pending -> pending.apply());
			RegistryAccess access = layers.replaceFrom(layer, world).compositeAccess();
			BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(access).forEach(pending -> pending.apply());
			return access;
		}
	}

	/** The tabs of the creative inventory. Things with components come as the bytes that go over the network. */
	private static JsonObject tabs(RegistryAccess access) {
		CreativeModeTabs.tryRebuildTabContents(net.minecraft.world.flag.FeatureFlags.DEFAULT_FLAGS, false, access);
		JsonObject json = new JsonObject();
		for (var tab : CreativeModeTabs.tabs()) {
			JsonArray items = new JsonArray();
			for (var stack : tab.getDisplayItems()) {
				if (stack.getComponentsPatch().isEmpty()) {
					items.add(name(BuiltInRegistries.ITEM.getKey(stack.getItem())));
					continue;
				}
				var buffer = new RegistryFriendlyByteBuf(io.netty.buffer.Unpooled.buffer(), access);
				net.minecraft.world.item.ItemStack.OPTIONAL_STREAM_CODEC.encode(buffer, stack);
				items.add("#" + io.netty.buffer.ByteBufUtil.hexDump(buffer));
			}
			JsonObject row = new JsonObject();
			row.addProperty("title", tab.getDisplayName().getContents() instanceof net.minecraft.network.chat.contents.TranslatableContents text ? text.getKey() : "");
			row.addProperty("icon", name(BuiltInRegistries.ITEM.getKey(tab.getIconItem().getItem())));
			row.addProperty("top", tab.row() == net.minecraft.world.item.CreativeModeTab.Row.TOP);
			row.addProperty("column", tab.column());
			row.addProperty("right", tab.isAlignedRight());
			row.addProperty("kind", tab.getType().name().toLowerCase(java.util.Locale.ROOT));
			row.add("items", items);
			json.add(name(BuiltInRegistries.CREATIVE_MODE_TAB.getKey(tab)), row);
		}
		return json;
	}

	/** One row per block state, in the order of the ids on the network. {@code flags} are documented in frost-world. */
	private static JsonObject blocks() {
		JsonArray names = new JsonArray();
		JsonArray states = new JsonArray();
		Map<Block, Integer> indices = new LinkedHashMap<>();
		BlockPos pos = BlockPos.ZERO;
		var level = EmptyBlockGetter.INSTANCE;
		for (BlockState state : Block.BLOCK_STATE_REGISTRY) {
			Block block = state.getBlock();
			int index = indices.computeIfAbsent(block, key -> {
				JsonArray row = new JsonArray();
				row.add(name(BuiltInRegistries.BLOCK.getKey(key)));
				row.add(key.getFriction());
				row.add(key.getSpeedFactor());
				row.add(key.getJumpFactor());
				row.add(Versions.bounce(key));
				row.add(answersClicks(key));
				row.add(Versions.sounds(key.defaultBlockState()));
				row.add(Block.getId(key.defaultBlockState()));
				names.add(row);
				return names.size() - 1;
			});
			int sameCulls = 0;
			for (Direction direction : Direction.values()) {
				sameCulls |= state.skipRendering(state, direction) ? 1 << direction.get3DDataValue() : 0;
			}
			var fluid = state.getFluidState();
			int flags = (state.isAir() ? 1 : 0)
					| (state.canOcclude() ? 2 : 0)
					| (state.isSolidRender() ? 4 : 0)
					| (state.useShapeForLightOcclusion() ? 8 : 0)
					| (Versions.glows(state) ? 16 : 0)
					| (state.canBeReplaced() ? 32 : 0)
					| (state.requiresCorrectToolForDrops() ? 64 : 0)
					| (state.hasOffsetFunction() ? 128 : 0)
					| (state.hasBlockEntity() ? 256 : 0)
					| (state.isRedstoneConductor(level, pos) ? 512 : 0)
					| switch (state.getPistonPushReaction().name()) {
						case "POPPED", "DESTROY" -> 1024;
						case "PUSH", "PUSH_ONLY" -> 2048;
						case "IMMOVEABLE", "BLOCK" -> 4096;
						default -> 0;
					};
			JsonArray row = new JsonArray();
			row.add(index);
			row.add(properties(state));
			row.add(flags);
			row.add(state.getLightEmission());
			row.add(state.getLightDampening());
			row.add(shape(state.getCollisionShape(level, pos)));
			row.add(shape(state.getShape(level, pos)));
			row.add(shape(state.getOcclusionShape()));
			row.add(sameCulls);
			row.add(state.getShadeBrightness(level, pos));
			row.add(state.getDestroySpeed(level, pos));
			row.add(state.getRenderShape().name());
			row.add(fluid.isEmpty() ? "" : name(BuiltInRegistries.FLUID.getKey(fluid.getType())));
			row.add(fluid.getAmount());
			row.add(tints(state));
			states.add(row);
		}
		JsonArray shapes = new JsonArray();
		SHAPES.keySet().forEach(boxes -> shapes.add(new Gson().fromJson(boxes, JsonArray.class)));
		JsonObject json = new JsonObject();
		json.addProperty("version", SharedConstants.getCurrentVersion().id());
		json.addProperty("protocol", SharedConstants.getProtocolVersion());
		json.add("blocks", names);
		json.add("states", states);
		json.add("shapes", shapes);
		return json;
	}

	/** Per tint index a colour, or the name of the biome colour it follows. */
	private static JsonArray tints(BlockState state) {
		JsonArray tints = new JsonArray();
		for (BlockTintSource source : colors.getTintSources(state)) {
			int color = source.colorInWorld(state, tintProbe(state), BlockPos.ZERO) & 0xFFFFFF;
			if (color >= 1 && color <= BIOME_TINTS.size()) {
				tints.add(BIOME_TINTS.get(color - 1));
			} else {
				tints.add(color);
			}
		}
		return tints;
	}

	/** A world of one block whose biome colours are 1, 2, 3 and 4, so that they can be recognised in the answer. */
	private static BlockAndTintGetter tintProbe(BlockState state) {
		return (BlockAndTintGetter) Proxy.newProxyInstance(FrostPrepare.class.getClassLoader(), new Class<?>[] {BlockAndTintGetter.class},
				(proxy, method, args) -> switch (method.getName()) {
					case "getBlockTint" -> 0xFF000001 + List.of(BiomeColors.GRASS_COLOR_RESOLVER, BiomeColors.FOLIAGE_COLOR_RESOLVER,
							BiomeColors.DRY_FOLIAGE_COLOR_RESOLVER, BiomeColors.WATER_COLOR_RESOLVER).indexOf(args[1]);
					case "getBlockState" -> state;
					case "getFluidState" -> state.getFluidState();
					default -> InvocationHandler.invokeDefault(proxy, method, args);
				});
	}

	private static String properties(BlockState state) {
		TreeMap<String, String> values = new TreeMap<>();
		for (Property<?> property : state.getProperties()) {
			values.put(property.getName(), value(state, property));
		}
		StringBuilder text = new StringBuilder();
		values.forEach((key, value) -> text.append(text.isEmpty() ? "" : ",").append(key).append('=').append(value));
		return text.toString();
	}

	private static <T extends Comparable<T>> String value(BlockState state, Property<T> property) {
		return property.getName(state.getValue(property));
	}

	/** Which biome is where: for each its climate, as six ranges and an offset. */
	private static JsonObject climate() {
		JsonObject json = new JsonObject();
		MultiNoiseBiomeSourceParameterList.knownPresets().forEach((preset, list) -> {
			JsonArray points = new JsonArray();
			list.values().forEach(entry -> {
				Climate.ParameterPoint climate = entry.getFirst();
				JsonArray point = new JsonArray();
				point.add(name(entry.getSecond().identifier()));
				for (Climate.Parameter range : List.of(climate.temperature(), climate.humidity(), climate.continentalness(), climate.erosion(),
						climate.depth(), climate.weirdness())) {
					point.add(range.min());
					point.add(range.max());
				}
				point.add(climate.offset());
				points.add(point);
			});
			json.add(name(preset.id()), points);
		});
		return json;
	}

	private static JsonObject registries() {
		JsonObject json = new JsonObject();
		for (Registry<?> registry : BuiltInRegistries.REGISTRY) {
			json.add(name(registry.key().identifier()), names(registry));
		}
		return json;
	}

	private static <T> JsonArray names(Registry<T> registry) {
		JsonArray names = new JsonArray();
		for (T entry : registry) {
			names.add(name(registry.getKey(entry)));
		}
		return names;
	}

	private static JsonArray point(Vec3 point) {
		JsonArray json = new JsonArray();
		json.add(point.x);
		json.add(point.y);
		json.add(point.z);
		return json;
	}

	private static JsonObject entities() {
		JsonObject json = new JsonObject();
		for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
			JsonArray row = new JsonArray();
			row.add(type.getDimensions().width());
			row.add(type.getDimensions().height());
			row.add(type.getDimensions().eyeHeight());
			// Where riders sit, and where this one sits on others.
			EntityAttachments points = type.getDimensions().attachments();
			JsonArray seats = new JsonArray();
			for (int i = 0; points.getNullable(EntityAttachment.PASSENGER, i, 0) != null; i++) {
				seats.add(point(points.get(EntityAttachment.PASSENGER, i, 0)));
			}
			row.add(seats);
			row.add(point(points.get(EntityAttachment.VEHICLE, 0, 0)));
			json.add(name(BuiltInRegistries.ENTITY_TYPE.getKey(type)), row);
		}
		return json;
	}

	/** What only a server needs: what creatures are like, and how well blocks stand explosions. */
	private static JsonObject life() {
		JsonObject json = new JsonObject();
		json.add("creatures", creatures());
		JsonObject resistance = new JsonObject();
		BuiltInRegistries.BLOCK.forEach(b -> resistance.addProperty(name(BuiltInRegistries.BLOCK.getKey(b)), b.getExplosionResistance()));
		json.add("resistance", resistance);
		return json;
	}

	/** Whatever lives: its kind of life, and its health, speed, strength and so on. */
	private static JsonObject creatures() {
		JsonObject json = new JsonObject();
		for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
			if (!DefaultAttributes.hasSupplier(type)) {
				continue;
			}
			@SuppressWarnings("unchecked")
			AttributeSupplier values = DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) type);
			JsonObject row = new JsonObject();
			row.addProperty("category", type.getCategory().getName());
			BuiltInRegistries.ATTRIBUTE.listElements().filter(values::hasAttribute)
					.forEach(a -> row.addProperty(name(a.key().identifier()), values.getBaseValue(a)));
			json.add(name(BuiltInRegistries.ENTITY_TYPE.getKey(type)), row);
		}
		return json;
	}

	private static JsonObject models() {
		JsonObject json = new JsonObject();
		LayerDefinitions.createRoots().forEach((location, layer) ->
				json.add(name(location.model()) + "#" + location.layer(), part(layer.bakeRoot())));
		return json;
	}

	/** {@code quads}: per quad 4 vertices of x, y, z, u, v and then the normal. */
	private static JsonObject part(ModelPart part) {
		JsonObject json = new JsonObject();
		JsonArray pose = new JsonArray();
		for (float value : new float[] {part.x, part.y, part.z, part.xRot, part.yRot, part.zRot, part.xScale, part.yScale, part.zScale}) {
			pose.add(value);
		}
		json.add("pose", pose);
		JsonArray quads = new JsonArray();
		for (ModelPart.Cube cube : Fields.cubes(part)) {
			for (ModelPart.Polygon polygon : cube.polygons) {
				for (ModelPart.Vertex vertex : polygon.vertices()) {
					for (float value : new float[] {vertex.x(), vertex.y(), vertex.z(), vertex.u(), vertex.v()}) {
						// Faces without an area have no place in the texture.
						quads.add(Float.isNaN(value) ? 0 : value);
					}
				}
				quads.add(polygon.normal().x());
				quads.add(polygon.normal().y());
				quads.add(polygon.normal().z());
			}
		}
		json.add("quads", quads);
		JsonObject children = new JsonObject();
		new TreeMap<>(Fields.children(part)).forEach((name, child) -> children.add(name, part(child)));
		json.add("children", children);
		return json;
	}

	/**
	 * How the parts of some creatures move, by {@code creature/NAME}. Of each part a list of channels: what moves (0 place, 1 turn, 2 size), and per
	 * moment the time, three numbers, and whether the way to it is a curve (1).
	 */
	private static JsonObject animations() {
		JsonObject json = new JsonObject();
		for (String creature : ANIMATED) {
			try {
				Class<?> type = Class.forName("net.minecraft.client.animation.definitions." + creature + "Animation");
				for (var field : type.getFields()) {
					if (field.get(null) instanceof AnimationDefinition animation) {
						json.add(creature + "/" + field.getName().toUpperCase(java.util.Locale.ROOT), animation(animation));
					}
				}
			} catch (ReflectiveOperationException e) {
				throw new IllegalStateException("Minecraft has no animations of " + creature, e);
			}
		}
		return json;
	}

	private static JsonObject animation(AnimationDefinition animation) {
		JsonObject json = new JsonObject();
		json.addProperty("length", animation.lengthInSeconds());
		json.addProperty("loops", animation.looping());
		JsonObject parts = new JsonObject();
		animation.boneAnimations().forEach((part, channels) -> {
			JsonArray all = new JsonArray();
			for (AnimationChannel channel : channels) {
				JsonArray frames = new JsonArray();
				var target = channel.target();
				frames.add(target == AnimationChannel.Targets.POSITION ? 0 : target == AnimationChannel.Targets.ROTATION ? 1 : 2);
				for (Keyframe frame : channel.keyframes()) {
					// Minecraft could jump at a moment. None of its animations does.
					var there = frame.postTarget();
					for (float value : new float[] {frame.timestamp(), there.x(), there.y(), there.z()}) {
						frames.add(value);
					}
					frames.add(frame.interpolation() == AnimationChannel.Interpolations.CATMULLROM ? 1 : 0);
				}
				all.add(frames);
			}
			parts.add(part, all);
		});
		json.add("parts", parts);
		return json;
	}

	/** What is called differently in different versions of Minecraft. The newest one comes first. */
	private static final class Versions {
		/** What this method answers. Null if this Minecraft does not have it. */
		private static Object ask(Object whom, String method, Object... words) {
			for (var known : whom.getClass().getMethods()) {
				if (known.getName().equals(method) && known.getParameterCount() == words.length) {
					try {
						return known.invoke(whom, words);
					} catch (ReflectiveOperationException e) {
						throw new IllegalStateException(method, e);
					}
				}
			}
			return null;
		}

		@SuppressWarnings("unchecked")
		static List<RegistryDataLoader.RegistryData<?>> registries() {
			for (String name : List.of("WORLD_REGISTRIES", "WORLDGEN_REGISTRIES")) {
				try {
					return (List<RegistryDataLoader.RegistryData<?>>) RegistryDataLoader.class.getField(name).get(null);
				} catch (ReflectiveOperationException e) {
					// The next one.
				}
			}
			throw new IllegalStateException("Minecraft has no list of registries");
		}

		static net.minecraft.server.packs.PackResources files() {
			Object pack = net.minecraft.server.packs.repository.ServerPacksSource.createVanillaPackSource();
			return (net.minecraft.server.packs.PackResources) (pack instanceof net.minecraft.server.packs.PackResources ? pack : ask(pack, "fullResources"));
		}

		static int firework(DyeColor color) {
			if (ask(color, "getFireworkColor") instanceof Integer tint) {
				return tint;
			}
			try {
				return (int) net.minecraft.world.item.component.FireworkExplosion.class.getMethod("defaultFireworkTint", DyeColor.class).invoke(null, color);
			} catch (ReflectiveOperationException e) {
				throw new IllegalStateException(e);
			}
		}

		static float bounce(Block block) {
			if (ask(block, "getBounceRestitution") instanceof Float bounce) {
				return bounce;
			}
			String name = BuiltInRegistries.BLOCK.getKey(block).getPath();
			return name.equals("slime_block") ? 1 : name.endsWith("_bed") ? 0.75F : 0;
		}

		/** The name of a set. Before there were sets: volume, pitch, and the sounds of breaking, steps, placing, hitting and falling. */
		static String sounds(BlockState state) {
			if (ask(state, "getSounds") instanceof java.util.Optional<?> set) {
				return set.map(s -> name(((net.minecraft.resources.ResourceKey<?>) s).identifier())).orElse("");
			}
			Object type = ask(state, "getSoundType");
			StringBuilder text = new StringBuilder(ask(type, "getVolume") + " " + ask(type, "getPitch"));
			for (String touch : List.of("Break", "Step", "Place", "Hit", "Fall")) {
				text.append(' ').append(name(((net.minecraft.sounds.SoundEvent) ask(type, "get" + touch + "Sound")).location()));
			}
			return text.toString();
		}

		static boolean glows(BlockState state) {
			Object glows = ask(state, "emissiveRendering");
			return (boolean) (glows != null ? glows : ask(state, "emissiveRendering", EmptyBlockGetter.INSTANCE, BlockPos.ZERO));
		}
	}

	/** The two lists of a model part that have no accessor. */
	private static final class Fields {
		@SuppressWarnings("unchecked")
		static java.util.List<ModelPart.Cube> cubes(ModelPart part) {
			return (java.util.List<ModelPart.Cube>) get(part, "cubes");
		}

		@SuppressWarnings("unchecked")
		static Map<String, ModelPart> children(ModelPart part) {
			return (Map<String, ModelPart>) get(part, "children");
		}

		private static Object get(ModelPart part, String name) {
			try {
				var field = ModelPart.class.getDeclaredField(name);
				field.setAccessible(true);
				return field.get(part);
			} catch (ReflectiveOperationException e) {
				throw new IllegalStateException("Minecraft's ModelPart has no " + name, e);
			}
		}
	}
}
