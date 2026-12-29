package dev.frostclient.guest;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.Proxy;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.Camera;
import net.minecraft.client.Minecraft;
import net.minecraft.client.model.Model;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.builders.UVPair;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.block.dispatch.BlockStateModelPart;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderer;
import net.minecraft.client.renderer.rendertype.RenderType;
import net.minecraft.client.renderer.state.level.CameraRenderState;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.client.resources.model.geometry.BakedQuad;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import org.joml.Vector3f;

/**
 * The creatures and special blocks of mods in the shape that the mod's own code gives them at this moment. Only that code
 * knows it, so it draws here, into lists of corners instead of a picture. Frost draws those in its world.
 */
final class Shapes {
	/** How far away from the player, in blocks. */
	private static final double REACH = 48;
	/** The nearest ones. */
	private static final int MOST = 64;
	private static final int TRANSLUCENT = 1;
	private static final int BRIGHT = 2;

	/** What Frost already has, by number and kind. */
	private static final Map<Key, byte[]> KNOWN = new HashMap<>();
	private static final Map<RenderType, Look> LOOKS = new HashMap<>();
	/** The corners of the thing that is being drawn, by how they look. */
	private static final Map<Look, Corners> DRAWN = new LinkedHashMap<>();
	private static final Look NOTHING = new Look("", 0);
	private static final SubmitNodeCollector COLLECTOR = (SubmitNodeCollector) Proxy.newProxyInstance(Shapes.class.getClassLoader(),
			new Class<?>[] {SubmitNodeCollector.class}, Shapes::submitted);

	private record Key(long number, boolean block) {
	}

	/** The name of the texture, and the bits above. */
	private record Look(String texture, int flags) {
	}

	private record Thing(Key key, double distance, Object what) {
	}

	private Shapes() {
	}

	/** Another world begins. */
	static void forget() {
		KNOWN.clear();
	}

	/** All that are near now. Of those that look as before only the number. Null if there are none and Frost knows it. */
	static byte[] now(Minecraft game) throws IOException {
		List<Thing> things = near(game);
		if (things.isEmpty() && KNOWN.isEmpty()) {
			return null;
		}
		//? 26.2..
		Camera camera = game.gameRenderer.mainCamera();
		//? ..26.2
		//Camera camera = game.gameRenderer.getMainCamera();
		//? end
		CameraRenderState view = new CameraRenderState();
		view.pos = camera.position();
		view.blockPos = camera.blockPosition();
		view.xRot = camera.xRot();
		view.yRot = camera.yRot();
		view.orientation.set(camera.rotation());
		view.initialized = true;
		float partial = game.getDeltaTracker().getGameTimeDeltaPartialTick(false);
		KNOWN.keySet().retainAll(things.stream().map(Thing::key).toList());
		ByteArrayOutputStream bytes = new ByteArrayOutputStream();
		DataOutputStream out = new DataOutputStream(bytes);
		out.writeShort(things.size());
		for (Thing thing : things) {
			DRAWN.clear();
			try {
				if (thing.what instanceof Entity creature) {
					var all = game.getEntityRenderDispatcher();
					all.prepare(camera, creature);
					all.submit(all.extractEntity(creature, partial), view, 0, 0, 0, new PoseStack(), COLLECTOR);
				} else {
					draw(game, (BlockEntity) thing.what, partial, view);
				}
			} catch (RuntimeException | LinkageError e) {
				// The mod's own fault. What it has drawn until then is shown.
				if (!KNOWN.containsKey(thing.key)) {
					System.err.println("A mod could not draw " + thing.what + ": " + e);
				}
			}
			byte[] shape = shape();
			boolean same = Arrays.equals(KNOWN.put(thing.key, shape), shape);
			out.writeLong(thing.key.number);
			out.writeBoolean(thing.key.block);
			out.writeBoolean(!same);
			if (!same) {
				out.write(shape);
			}
		}
		return bytes.toByteArray();
	}

	private static List<Thing> near(Minecraft game) {
		List<Thing> things = new ArrayList<>();
		for (Entity creature : game.level.entitiesForRendering()) {
			double distance = creature.distanceToSqr(game.player);
			if (distance < REACH * REACH && isOfMod(BuiltInRegistries.ENTITY_TYPE.getKey(creature.getType()))) {
				things.add(new Thing(new Key(creature.getId(), false), distance, creature));
			}
		}
		int reach = (int) REACH >> 4;
		var middle = game.player.chunkPosition();
		for (int x = -reach; x <= reach; x++) {
			for (int z = -reach; z <= reach; z++) {
				if (game.level.getChunkSource().getChunk(middle.x() + x, middle.z() + z, ChunkStatus.FULL, false) instanceof LevelChunk chunk) {
					for (BlockEntity block : chunk.getBlockEntities().values()) {
						if (isOfMod(BuiltInRegistries.BLOCK.getKey(block.getBlockState().getBlock())) && game.getBlockEntityRenderDispatcher().getRenderer(block) != null) {
							double distance = block.getBlockPos().distToCenterSqr(game.player.position());
							things.add(new Thing(new Key(block.getBlockPos().asLong(), true), distance, block));
						}
					}
				}
			}
		}
		things.sort(Comparator.comparingDouble(Thing::distance));
		return things.size() > MOST ? things.subList(0, MOST) : things;
	}

	private static boolean isOfMod(Identifier name) {
		return !name.getNamespace().equals("minecraft");
	}

	@SuppressWarnings({"rawtypes", "unchecked"})
	private static void draw(Minecraft game, BlockEntity block, float partial, CameraRenderState view) {
		BlockEntityRenderer renderer = game.getBlockEntityRenderDispatcher().getRenderer(block);
		var state = renderer.createRenderState();
		renderer.extractRenderState(block, state, partial, view.pos, null);
		renderer.submit(state, new PoseStack(), COLLECTOR, view);
	}

	/** What a renderer gives to the collector. Minecraft keeps it for later, but here it is drawn at once. */
	@SuppressWarnings({"rawtypes", "unchecked"})
	private static Object submitted(Object self, Method method, Object[] all) throws Throwable {
		if (!Modifier.isAbstract(method.getModifiers())) {
			return method.getDeclaringClass() == Object.class ? null : InvocationHandler.invokeDefault(self, method, all);
		}
		// shortcut: no names, leashes, moving blocks and text yet, if a mod turns up that needs them.
		switch (method.getName()) {
			case "order" -> {
				return self;
			}
			case "submitModel" -> {
				Model model = (Model) all[0];
				model.setupAnim(all[1]);
				model.renderToBuffer((PoseStack) all[2], corners((RenderType) all[3], all[7]), (int) all[4], (int) all[5], (int) all[6]);
			}
			case "submitModelPart" -> {
				PoseStack pose = (PoseStack) all[1];
				((ModelPart) all[0]).render(pose, corners((RenderType) all[2], all[5]), (int) all[3], (int) all[4], (int) all[8]);
			}
			case "submitCustomGeometry" ->
					((SubmitNodeCollector.CustomGeometryRenderer) all[2]).render(((PoseStack) all[0]).last(), corners((RenderType) all[1], null));
			case "submitItem" -> {
				Object quads = all[6];
				//? 26.3..
				quads = ((net.minecraft.client.resources.model.geometry.ItemQuads) quads).all();
				//? end
				((List<BakedQuad>) quads).forEach(quad -> draw((PoseStack) all[0], quad, (int[]) all[5]));
			}
			case "submitBlockModel" -> {
				for (BlockStateModelPart part : (List<BlockStateModelPart>) all[2]) {
					part.getQuads(null).forEach(quad -> draw((PoseStack) all[0], quad, (int[]) all[3]));
					for (Direction side : Direction.values()) {
						part.getQuads(side).forEach(quad -> draw((PoseStack) all[0], quad, (int[]) all[3]));
					}
				}
			}
			default -> {
			}
		}
		return null;
	}

	private static void draw(PoseStack pose, BakedQuad quad, int[] tints) {
		var material = quad.materialInfo();
		TextureAtlasSprite sprite = material.sprite();
		int tint = material.tintIndex();
		int color = tint >= 0 && tint < tints.length ? tints[tint] | 0xFF000000 : -1;
		Vector3f normal = pose.last().transformNormal(quad.direction().getStepX(), quad.direction().getStepY(), quad.direction().getStepZ(), new Vector3f());
		Corners to = DRAWN.computeIfAbsent(new Look(name(sprite.contents().name()), TRANSLUCENT), look -> new Corners());
		for (int i = 0; i < 4; i++) {
			long uv = quad.packedUV(i);
			float u = (UVPair.unpackU(uv) - sprite.getU0()) / (sprite.getU1() - sprite.getU0());
			float v = (UVPair.unpackV(uv) - sprite.getV0()) / (sprite.getV1() - sprite.getV0());
			to.addVertex(pose.last(), quad.position(i)).setColor(color).setUv(u, v).setNormal(normal.x, normal.y, normal.z);
		}
	}

	/** With a {@code sprite}, the texture is a part of a larger one, and the corners have their places in that part. */
	private static Corners corners(RenderType type, Object sprite) {
		Look look = LOOKS.computeIfAbsent(type, Shapes::look);
		if (sprite instanceof TextureAtlasSprite part) {
			look = new Look(name(part.contents().name()), look.flags);
		}
		return look.texture.isEmpty() ? new Corners() : DRAWN.computeIfAbsent(look, l -> new Corners());
	}

	/** Which texture a render type has, which Minecraft tells nobody. */
	private static Look look(RenderType type) {
		try {
			Object setup = field(RenderType.class, "state").get(type);
			Object texture = ((Map<?, ?>) field(setup.getClass(), "textures").get(setup)).get("Sampler0");
			if (texture == null) {
				return NOTHING;
			}
			Identifier place = (Identifier) field(texture.getClass(), "location").get(texture);
			String path = place.getPath();
			// shortcut: own drawing from one of the large textures is left out, as its parts would have to be looked up.
			if (!path.startsWith("textures/") || !path.endsWith(".png") || path.startsWith("textures/atlas/") || path.contains("glint")) {
				return NOTHING;
			}
			String name = type.toString();
			boolean bright = name.contains("eyes") || name.contains("emissive");
			return new Look(name(place.withPath(path.substring(9, path.length() - 4))), (type.hasBlending() ? TRANSLUCENT : 0) | (bright ? BRIGHT : 0));
		} catch (ReflectiveOperationException e) {
			throw new IllegalStateException(e);
		}
	}

	private static Field field(Class<?> of, String name) throws ReflectiveOperationException {
		Field field = of.getDeclaredField(name);
		field.setAccessible(true);
		return field;
	}

	/** Names of Minecraft's own things are written without the namespace. */
	private static String name(Identifier id) {
		return isOfMod(id) ? id.toString() : id.getPath();
	}

	private static byte[] shape() throws IOException {
		ByteArrayOutputStream bytes = new ByteArrayOutputStream();
		DataOutputStream out = new DataOutputStream(bytes);
		DRAWN.values().removeIf(corners -> corners.count < 4);
		out.writeShort(DRAWN.size());
		for (var layer : DRAWN.entrySet()) {
			Corners corners = layer.getValue();
			out.writeUTF(layer.getKey().texture);
			out.writeByte(layer.getKey().flags);
			int count = corners.count / 4 * 4;
			out.writeInt(count);
			out.write(corners.bytes.array(), 0, count * Corners.SIZE);
		}
		return bytes.toByteArray();
	}

	/** Of each corner: where it is, its place in the texture, its colour, and which way its side looks. */
	private static final class Corners implements VertexConsumer {
		static final int SIZE = 27;
		private ByteBuffer bytes = ByteBuffer.allocate(SIZE * 24);
		private int count;

		private Corners set(int at, float... values) {
			for (int i = 0; i < values.length; i++) {
				// Frost takes nothing else.
				bytes.putFloat((count - 1) * SIZE + at + i * 4, Float.isFinite(values[i]) ? values[i] : 0);
			}
			return this;
		}

		@Override
		public VertexConsumer addVertex(float x, float y, float z) {
			count++;
			if (count * SIZE > bytes.capacity()) {
				bytes = ByteBuffer.wrap(Arrays.copyOf(bytes.array(), bytes.capacity() * 2));
			}
			return set(0, x, y, z).setColor(-1);
		}

		@Override
		public VertexConsumer setColor(int red, int green, int blue, int alpha) {
			bytes.putInt((count - 1) * SIZE + 20, red << 24 | (green & 255) << 16 | (blue & 255) << 8 | alpha & 255);
			return this;
		}

		@Override
		public VertexConsumer setColor(int argb) {
			bytes.putInt((count - 1) * SIZE + 20, argb << 8 | argb >>> 24);
			return this;
		}

		@Override
		public VertexConsumer setUv(float u, float v) {
			return set(12, u, v);
		}

		@Override
		public VertexConsumer setNormal(float x, float y, float z) {
			float[] normal = {x, y, z};
			for (int i = 0; i < 3; i++) {
				bytes.put((count - 1) * SIZE + 24 + i, (byte) Math.round(Math.clamp(normal[i], -1, 1) * 127));
			}
			return this;
		}

		@Override
		public VertexConsumer setUv1(int u, int v) {
			return this;
		}

		@Override
		public VertexConsumer setUv2(int u, int v) {
			return this;
		}

		//? 26.3..
		@Override
		public VertexConsumer setUv3(float u, float v) {
			return this;
		}

		//? end
		@Override
		public VertexConsumer setLineWidth(float width) {
			return this;
		}
	}
}
