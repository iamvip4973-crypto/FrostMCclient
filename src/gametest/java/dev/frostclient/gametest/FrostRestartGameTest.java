package dev.frostclient.gametest;

import java.awt.image.BufferedImage;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import javax.imageio.ImageIO;

import com.mojang.blaze3d.platform.InputConstants;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import net.fabricmc.fabric.api.client.gametest.v1.TestInput;
import net.fabricmc.fabric.api.client.gametest.v1.context.ClientGameTestContext;
import net.fabricmc.fabric.api.client.gametest.v1.context.TestSingleplayerContext;
import net.minecraft.client.gui.screens.ChatScreen;

import dev.frostclient.client.FrostRuntime;
import dev.frostclient.core.modules.CoordinatesModule;
import dev.frostclient.core.modules.CpsModule;
import dev.frostclient.core.profile.Profile;

/**
 * Runtime verification that needs several game launches sharing one run directory. Selected
 * with {@code -PfrostPhase=<phase>}:
 *
 * <ol>
 * <li>{@code write}: clean run directory; drives every module the way a player does (typed
 * {@code /frost} commands, real key and mouse callbacks), checks the visible effect, edits
 * settings and profiles, quits.</li>
 * <li>{@code read}: next launch; everything changed by {@code write} must still be there.</li>
 * <li>{@code corrupt}: after {@code profiles/default.json} was damaged by hand; the settings
 * must come back from the backup, which is the version before the last save.</li>
 * </ol>
 *
 * <p>Also {@code boot} (open a world, print diagnostics; used to try broken native libraries)
 * {@code perfworld} (create the world for {@link FrostPerfProbe} and {@code tools/perf}) and
 * {@code workloadworld} and {@code particleworld} (M3E: the worlds for the workload scenes of
 * {@code tools/perf}).
 */
@SuppressWarnings("UnstableApiUsage")
final class FrostRestartGameTest {
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/Verify");

	private FrostRestartGameTest() {
	}

	static void run(String phase, ClientGameTestContext context) {
		switch (phase) {
			case "write" -> write(context);
			case "read" -> read(context);
			case "corrupt" -> corrupt(context);
			case "boot" -> boot(context);
			case "perfworld" -> perfWorld(context);
			case "workloadworld" -> workloadWorld(context, false);
			case "particleworld" -> workloadWorld(context, true);
			default -> throw new AssertionError("unknown frost.gametest.phase: " + phase);
		}
		LOGGER.info("VERIFY phase '{}' finished", phase);
	}

	// ------------------------------------------------------------------ phase: write

	private static void write(ClientGameTestContext context) {
		try (TestSingleplayerContext world = context.worldBuilder().create()) {
			world.getClientWorld().waitForChunksRender();
			command(context, "frost modules");
			command(context, "frost enable cps");
			command(context, "frost enable coordinates");
			command(context, "frost enable keystrokes");
			for (String id : List.of("fps", "cps", "coordinates", "keystrokes")) {
				verify(enabled(context, id), id + " enabled through /frost");
			}
			verify(!enabled(context, "fullbright"), "fullbright is off by default");

			checkCps(context);
			checkKeystrokesAndCoordinates(context);
			checkHideGui(context);
			checkFullbright(context, world);
			checkKeybindRules(context);
			checkSettings(context);
			checkProfiles(context);
			command(context, "frost diagnostics");
			verify(context.computeOnClient(c -> FrostRuntime.get().modules().failures().isEmpty()), "no module failures");
		}
	}

	private static void checkCps(ClientGameTestContext context) {
		context.waitTicks(30);
		verify(cpsText(context).equals("0 | 0 CPS"), "CPS is zero when idle");
		for (int i = 0; i < 5; i++) {
			context.getInput().pressMouse(InputConstants.MOUSE_BUTTON_LEFT);
		}
		context.getInput().pressMouse(InputConstants.MOUSE_BUTTON_RIGHT);
		context.waitTick();
		String text = cpsText(context);
		verify(text.equals("5 | 1 CPS"), "CPS counts 5 left and 1 right click, shows '" + text + "'");
		context.waitTicks(30);
		verify(cpsText(context).equals("0 | 0 CPS"), "CPS returns to zero after a second");
	}

	private static void checkKeystrokesAndCoordinates(ClientGameTestContext context) {
		TestInput input = context.getInput();
		String before = coordinates(context);
		input.holdKey(InputConstants.KEY_W);
		input.holdKey(InputConstants.KEY_A);
		input.holdKey(InputConstants.KEY_SPACE);
		input.holdMouse(InputConstants.MOUSE_BUTTON_LEFT);
		context.waitTicks(15);
		Path shot = context.takeScreenshot("verify-keystrokes-held");
		input.releaseKey(InputConstants.KEY_W);
		input.releaseKey(InputConstants.KEY_A);
		input.releaseKey(InputConstants.KEY_SPACE);
		input.releaseMouse(InputConstants.MOUSE_BUTTON_LEFT);
		context.waitTicks(15);
		String after = coordinates(context);
		verify(!before.equals(after), "coordinates follow the player: " + before + " -> " + after);
		LOGGER.info("VERIFY screenshot {}", shot);
	}

	private static void checkHideGui(ClientGameTestContext context) {
		context.getInput().pressKey(InputConstants.KEY_F1);
		context.waitTicks(2);
		verify(context.computeOnClient(c -> c.options.hideGui), "F1 hides the GUI");
		context.takeScreenshot("verify-f1-hidden");
		context.getInput().pressKey(InputConstants.KEY_F1);
		context.waitTicks(2);
	}

	private static void checkFullbright(ClientGameTestContext context, TestSingleplayerContext world) {
		// A sealed stone room has no block or sky light, so only gamma decides how bright it is.
		world.getServer().runCommand("execute at @p run fill ~-4 ~-1 ~-4 ~4 ~4 ~4 minecraft:stone hollow");
		context.waitTicks(40);
		double gamma = context.computeOnClient(c -> c.options.gamma().get());
		command(context, "frost bind fullbright g");
		context.waitTicks(5);
		double dark = brightness(context, "verify-fullbright-off");
		context.getInput().pressKey(InputConstants.KEY_G);
		context.waitTicks(5);
		verify(enabled(context, "fullbright"), "G turns fullbright on");
		double bright = brightness(context, "verify-fullbright-on");
		context.getInput().pressKey(InputConstants.KEY_G);
		context.waitTicks(5);
		verify(!enabled(context, "fullbright"), "G turns fullbright off");
		double darkAgain = brightness(context, "verify-fullbright-off-again");
		verify(bright > dark * 1.5 && Math.abs(darkAgain - dark) < Math.max(1, dark * 0.1),
				"fullbright brightens the picture (mean luma off/on/off: " + dark + " / " + bright + " / " + darkAgain + ")");
		verify(gamma == context.computeOnClient(c -> c.options.gamma().get()), "vanilla gamma option untouched: " + gamma);
	}

	private static void checkKeybindRules(ClientGameTestContext context) {
		TestInput input = context.getInput();
		input.pressKey(o -> o.keyChat);
		context.waitForScreen(ChatScreen.class);
		input.pressKey(InputConstants.KEY_G);
		context.waitTicks(2);
		verify(!enabled(context, "fullbright"), "toggle key is ignored while chat is open");
		input.pressKey(InputConstants.KEY_ESCAPE);
		context.waitForScreen(null);

		command(context, "frost bind fullbright w");
		command(context, "frost conflicts");
		verify(context.computeOnClient(c -> FrostRuntime.get().keybinds().conflicts().stream()
				.anyMatch(k -> k.owners().contains("fullbright/toggle_key")
						&& k.owners().stream().anyMatch(o -> o.startsWith("Minecraft: ")))),
				"a key shared with Minecraft is reported as a conflict");
		command(context, "frost bind fullbright g");
	}

	private static void checkSettings(ClientGameTestContext context) {
		command(context, "frost set fps x 100");
		verify(setting(context, "fps", "x").equals("100"), "fps/x changed to 100");
		command(context, "frost set fps x abc");
		command(context, "frost set fps x -5");
		verify(setting(context, "fps", "x").equals("100"), "invalid values are rejected");
		command(context, "frost set coordinates decimals 2");
		context.takeScreenshot("verify-settings");
	}

	private static void checkProfiles(ClientGameTestContext context) {
		command(context, "frost profile create PvP");
		command(context, "frost profile switch PvP");
		verify(active(context).equals("pvp"), "switched to PvP");
		verify(enabled(context, "fps") && !enabled(context, "keystrokes") && setting(context, "fps", "x").equals("2"),
				"a new profile starts from defaults");
		command(context, "frost enable cps");
		command(context, "frost set cps x 200");
		command(context, "frost profile switch Default");
		verify(enabled(context, "keystrokes") && setting(context, "fps", "x").equals("100"), "Default restored after switching back");

		command(context, "frost profile create CON");
		command(context, "frost profile duplicate Default Copy");
		command(context, "frost profile rename Copy \"My Copy\"");
		command(context, "frost profile create Temp");
		command(context, "frost profile delete Temp");
		command(context, "frost profile delete Default");
		command(context, "frost profile list");
		List<String> ids = context.computeOnClient(c -> FrostRuntime.get().profiles().list().stream().map(Profile::id).toList());
		verify(ids.equals(List.of("default", "con-2", "copy", "pvp")), "profiles after create/duplicate/rename/delete: " + ids);
		Path dir = context.computeOnClient(c -> FrostRuntime.get().profiles().root().resolve("profiles"));
		verify(Files.isRegularFile(dir.resolve("con-2.json")) && !Files.exists(dir.resolve("temp.json")),
				"profile files match on disk");
		command(context, "frost profile switch PvP");
	}

	// ------------------------------------------------------------------ phase: read

	private static void read(ClientGameTestContext context) {
		verify(active(context).equals("pvp"), "active profile survived the restart");
		verify(enabled(context, "cps") && setting(context, "cps", "x").equals("200"), "PvP settings survived the restart");
		verify(context.computeOnClient(c -> FrostRuntime.get().profiles().notes().isEmpty()), "config loaded without warnings");
		verify(context.computeOnClient(c -> FrostRuntime.get().profiles().find("My Copy") != null), "renamed profile survived");
		try (TestSingleplayerContext world = context.worldBuilder().create()) {
			world.getClientWorld().waitForChunksRender();
			command(context, "frost profile switch Default");
			checkDefaultSettings(context);
			context.waitTicks(5);
			context.takeScreenshot("verify-after-restart");
			context.getInput().pressKey(InputConstants.KEY_G);
			context.waitTick();
			verify(enabled(context, "fullbright"), "persisted keybind works after the restart");
			context.getInput().pressKey(InputConstants.KEY_G);
			// Long enough for the debounced autosave, so quitting is not what writes the file.
			context.waitTicks(60);
			verify(!context.computeOnClient(c -> FrostRuntime.get().profiles().isDirty()), "autosave wrote the change");
			// One more save, so the .bak (the previous version) has every edit the corrupt phase checks.
			command(context, "frost set fps y 4");
			context.waitTicks(60);
			verify(!context.computeOnClient(c -> FrostRuntime.get().profiles().isDirty()), "second autosave");
		}
	}

	// ------------------------------------------------------------------ phase: corrupt

	private static void corrupt(ClientGameTestContext context) {
		List<String> notes = context.computeOnClient(c -> FrostRuntime.get().profiles().notes());
		verify(!notes.isEmpty(), "recovery was reported: " + notes);
		verify(active(context).equals("default"), "active profile is Default");
		checkDefaultSettings(context);
		try (TestSingleplayerContext world = context.worldBuilder().create()) {
			world.getClientWorld().waitForChunksRender();
			command(context, "frost diagnostics");
		}
	}

	// ------------------------------------------------------------------ other phases

	private static void boot(ClientGameTestContext context) {
		try (TestSingleplayerContext world = context.worldBuilder().create()) {
			world.getClientWorld().waitForChunksRender();
			command(context, "frost diagnostics");
			command(context, "frost enable cps");
			context.waitTicks(20);
			verify(enabled(context, "fps") && enabled(context, "cps"), "modules run with this native core");
			verify(context.computeOnClient(c -> FrostRuntime.get().modules().failures().isEmpty()), "no module failures");
		}
	}

	private static void perfWorld(ClientGameTestContext context) {
		try (TestSingleplayerContext world = context.worldBuilder().setUseConsistentSettings(false)
				.adjustSettings(settings -> settings.setSeed("frost")).create()) {
			world.getClientWorld().waitForChunksRender();
			// For tools/perf: stand high above the landscape, and nothing may change by itself.
			for (String command : List.of("gamemode creative @a", "time set noon", "weather clear",
					"gamerule advance_time false", "gamerule advance_weather false", "gamerule spawn_mobs false",
					"gamerule random_tick_speed 0", "difficulty peaceful", "kill @e[type=!player]",
					"execute at @p run setblock ~ 150 ~ minecraft:glass", "execute at @p run tp @p ~ 151 ~ 0 20")) {
				world.getServer().runCommand(command);
			}
			// Generate 14 chunks in every direction; the comparison shows 12.
			List<String> quarters = List.of("~-224 ~-224 ~ ~", "~ ~-224 ~224 ~", "~-224 ~ ~ ~224", "~ ~ ~224 ~224");
			quarters.forEach(area -> world.getServer().runCommand("execute at @p run forceload add " + area));
			context.waitTicks(1800);
			world.getServer().runCommand("forceload remove all");
			for (String rule : List.of("advance_time", "advance_weather", "spawn_mobs", "random_tick_speed")) {
				world.getServer().runCommand("gamerule " + rule); // prints the value or an error
			}
			context.takeScreenshot("perfworld");
			LOGGER.info("VERIFY perf world saved in {}", world.getWorldSave().getSaveDirectory());
		}
	}

	/**
	 * M3E: the worlds for the heavier workloads of docs/PERFORMANCE.md section 8. The player floats
	 * 12 blocks above a dark forest (the densest vegetation), flying, so a scene may also move.
	 * Without {@code particles}, 400 animals and villagers without AI (so they keep their places)
	 * stand north of the player (yaw 180); with it, 289 campfires burn south of the player (yaw 0)
	 * instead, whose smoke is a steady stream of particles. They are separate worlds because smoke
	 * is ticked wherever the player looks and would dominate every other scene. West (yaw 90) is
	 * forest only. Everything within 20 chunks is generated in advance.
	 */
	private static void workloadWorld(ClientGameTestContext context, boolean particles) {
		try (TestSingleplayerContext world = context.worldBuilder().setUseConsistentSettings(false)
				.adjustSettings(settings -> settings.setSeed("frost")).create()) {
			world.getClientWorld().waitForChunksRender();
			net.minecraft.core.BlockPos forest = world.getServer().computeOnServer(server -> {
				var found = server.overworld().findClosestBiome3d(
						biome -> biome.is(net.minecraft.world.level.biome.Biomes.DARK_FOREST),
						net.minecraft.core.BlockPos.ZERO, 6400, 32, 64);
				return found == null ? null : found.getFirst();
			});
			verify(forest != null, "a dark forest exists within 6400 blocks");
			LOGGER.info("VERIFY dark forest at {}", forest);
			for (String command : List.of("gamemode creative @a", "time set noon", "weather clear",
					"gamerule advance_time false", "gamerule advance_weather false", "gamerule spawn_mobs false",
					"gamerule random_tick_speed 0", "difficulty peaceful", "kill @e[type=!player]",
					"tp @p " + forest.getX() + " 200 " + forest.getZ())) {
				world.getServer().runCommand(command);
			}
			// 20 chunks in every direction, in squares of 8 x 8 chunks (forceload allows 256 at once).
			for (int x = -320; x < 320; x += 128) {
				for (int z = -320; z < 320; z += 128) {
					world.getServer().runCommand(String.format("forceload add %d %d %d %d", forest.getX() + x,
							forest.getZ() + z, forest.getX() + x + 127, forest.getZ() + z + 127));
				}
			}
			context.waitTicks(6000);
			// New chunks come with their own animals; only the placed ones may stay.
			world.getServer().runCommand("kill @e[type=!player]");
			world.getServer().runCommand(String.format("execute positioned %d 0 %d positioned over world_surface run tp @p ~ ~12 ~ 0 20",
					forest.getX(), forest.getZ()));
			context.waitTicks(20);
			world.getServer().runCommand("execute at @p run setblock ~ ~-1 ~ minecraft:glass");
			world.getServer().runCommand("execute at @p run fill ~-20 ~-4 ~-50 ~20 ~-4 ~-2 minecraft:stone");
			world.getServer().runCommand("execute at @p run fill ~-20 ~-3 ~-50 ~20 ~12 ~-2 minecraft:air");
			world.getServer().runCommand("execute at @p run fill ~-17 ~-4 ~2 ~17 ~-4 ~44 minecraft:stone");
			world.getServer().runCommand("execute at @p run fill ~-17 ~-3 ~2 ~17 ~12 ~44 minecraft:air");
			List<String> kinds = List.of("cow", "sheep", "pig", "chicken", "villager");
			for (int i = 0; i < (particles ? 0 : 20); i++) {
				for (int j = 0; j < 20; j++) {
					world.getServer().runCommand(String.format(
							"execute at @p run summon minecraft:%s ~%d ~-3 ~%d {NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:[\"frost\"]}",
							kinds.get((i * 20 + j) % kinds.size()), -19 + 2 * i, -49 + 2 * j));
				}
			}
			for (int i = 0; i < (particles ? 17 : 0); i++) {
				for (int j = 0; j < 17; j++) {
					world.getServer().runCommand(String.format("execute at @p run setblock ~%d ~-3 ~%d minecraft:campfire",
							-16 + 2 * i, 12 + 2 * j));
				}
			}
			world.getServer().runOnServer(server -> {
				var player = server.getPlayerList().getPlayers().get(0);
				player.getAbilities().flying = true;
				player.onUpdateAbilities();
			});
			context.waitTicks(100);
			world.getServer().runCommand("forceload remove all");
			// Chunks that finished generating late bring their own animals: keep only the placed ones.
			world.getServer().runCommand("kill @e[type=!player,tag=!frost]");
			context.waitTicks(5);
			world.getServer().runCommand("kill @e[type=item]"); // what the killed animals dropped
			context.waitTicks(20);
			int entities = world.getServer().computeOnServer(server -> {
				int count = 0;
				for (var entity : server.overworld().getAllEntities()) {
					count += entity instanceof net.minecraft.world.entity.player.Player ? 0 : 1;
				}
				return count;
			});
			verify(entities == (particles ? 0 : 400), "entities placed, found " + entities);
			context.takeScreenshot(particles ? "particleworld" : "workloadworld");
			LOGGER.info("VERIFY {} world saved in {}", particles ? "particle" : "workload", world.getWorldSave().getSaveDirectory());
		}
	}

	private static void checkDefaultSettings(ClientGameTestContext context) {
		for (String id : List.of("fps", "cps", "coordinates", "keystrokes")) {
			verify(enabled(context, id), id + " still enabled");
		}
		verify(setting(context, "fps", "x").equals("100"), "fps/x is still 100");
		verify(setting(context, "coordinates", "decimals").equals("2"), "coordinates/decimals is still 2");
		verify(context.computeOnClient(c -> FrostRuntime.get().modules().get("fullbright").toggleKey().value().code())
				== InputConstants.KEY_G, "fullbright is still bound to G");
	}

	// ------------------------------------------------------------------ helpers

	/** Opens chat with its key, types the command and presses Enter, as a player would. */
	private static void command(ClientGameTestContext context, String command) {
		TestInput input = context.getInput();
		input.pressKey(o -> o.keyChat);
		context.waitForScreen(ChatScreen.class);
		input.typeChars("/" + command);
		context.waitTick();
		input.pressKey(InputConstants.KEY_RETURN);
		context.waitForScreen(null);
		context.waitTick();
	}

	private static boolean enabled(ClientGameTestContext context, String id) {
		return context.computeOnClient(c -> FrostRuntime.get().modules().get(id).isEnabled());
	}

	private static String setting(ClientGameTestContext context, String module, String setting) {
		return context.computeOnClient(c -> FrostRuntime.get().modules().get(module).setting(setting).format());
	}

	private static String active(ClientGameTestContext context) {
		return context.computeOnClient(c -> FrostRuntime.get().profiles().active().id());
	}

	private static String cpsText(ClientGameTestContext context) {
		return context.computeOnClient(c -> ((CpsModule) FrostRuntime.get().modules().get("cps")).text());
	}

	private static String coordinates(ClientGameTestContext context) {
		return context.computeOnClient(c -> ((CoordinatesModule) FrostRuntime.get().modules().get("coordinates")).line1());
	}

	/** Mean luma (0-255) of the right half of the screen, away from Frost's HUD and the hand. */
	private static double brightness(ClientGameTestContext context, String name) {
		Path file = context.takeScreenshot(name);
		try {
			BufferedImage image = ImageIO.read(file.toFile());
			long sum = 0;
			int count = 0;
			for (int y = image.getHeight() / 8; y < image.getHeight() / 2; y++) {
				for (int x = image.getWidth() / 2; x < image.getWidth(); x++) {
					int rgb = image.getRGB(x, y);
					sum += (299 * (rgb >> 16 & 255) + 587 * (rgb >> 8 & 255) + 114 * (rgb & 255)) / 1000;
					count++;
				}
			}
			return Math.round(100.0 * sum / count) / 100.0;
		} catch (IOException e) {
			throw new UncheckedIOException(e);
		}
	}

	private static void verify(boolean ok, String what) {
		if (!ok) {
			throw new AssertionError("FAILED: " + what);
		}
		LOGGER.info("VERIFY ok: {}", what);
	}
}