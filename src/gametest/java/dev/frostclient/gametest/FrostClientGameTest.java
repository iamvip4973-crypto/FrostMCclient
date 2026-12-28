package dev.frostclient.gametest;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.List;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import com.mojang.blaze3d.platform.InputConstants;

import net.fabricmc.fabric.api.client.gametest.v1.FabricClientGameTest;
import net.fabricmc.fabric.api.client.gametest.v1.context.ClientGameTestContext;
import net.fabricmc.fabric.api.client.gametest.v1.context.TestSingleplayerContext;
import net.fabricmc.loader.api.FabricLoader;

import dev.frostclient.client.FrostRuntime;
import dev.frostclient.core.hud.HudCanvas;
import dev.frostclient.core.hud.HudModule;
import dev.frostclient.core.module.Module;
import dev.frostclient.core.module.ModuleCategory;
import dev.frostclient.core.module.ModuleInfo;
import dev.frostclient.core.module.ModuleState;
import dev.frostclient.core.perf.PerformanceMonitor;
import dev.frostclient.core.perf.PerformanceSnapshot;
import dev.frostclient.core.setting.Keybind;
import dev.frostclient.nativebridge.JavaFallbackCore;
import dev.frostclient.nativebridge.NativeBridge;

/**
 * End-to-end check that Frost Client boots inside the real Minecraft client.
 *
 * <p>Run with {@code ./gradlew runClientGameTest}. With {@code -PfrostNative=require}
 * the test also demands that the Rust core loaded; otherwise either core is accepted,
 * which is how the Java fallback path is verified in-game.
 *
 * <p>Milestone 2 adds: all built-in modules enable and render HUD frames without failures,
 * a toggle key pressed through Minecraft's real keyboard handler toggles a module (proving
 * the input mixin), a module that throws while rendering is isolated, profiles switch, and
 * the config is written.
 */
@SuppressWarnings("UnstableApiUsage")
public final class FrostClientGameTest implements FabricClientGameTest {
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/GameTest");
	private static final List<String> BUILT_IN = List.of("fps", "cps", "coordinates", "keystrokes", "fullbright");

	@Override
	public void runTest(ClientGameTestContext context) {
		check(FabricLoader.getInstance().isModLoaded("frostclient"), "frostclient mod is not loaded");

		NativeBridge bridge = NativeBridge.get();
		boolean nativeRequired = Boolean.getBoolean("frost.native.required");
		check(!nativeRequired || bridge.isNativeActive(),
				"native core required but not active: " + bridge.loadDetail());

		byte[] probe = "frost-gametest".getBytes(StandardCharsets.UTF_8);
		check(bridge.core().fnv1a64(probe) == JavaFallbackCore.INSTANCE.fnv1a64(probe),
				"native core result differs from the Java fallback");

		String phase = System.getProperty("frost.gametest.phase", "");
		if (!phase.isEmpty()) {
			FrostRestartGameTest.run(phase, context);
			return;
		}

		// Load a real singleplayer world and render it, proving the client still works normally.
		try (TestSingleplayerContext singleplayer = context.worldBuilder().create()) {
			singleplayer.getClientWorld().waitForChunksRender();
			context.takeScreenshot("frostclient-singleplayer");

			checkModulesRender(context);
			checkToggleKey(context);
			checkFailureIsolation(context);
			checkProfiles(context);
			checkPerformanceMonitor(context, bridge);
		}

		context.runOnClient(client -> {
			FrostRuntime frost = FrostRuntime.get();
			check(Files.isRegularFile(frost.profiles().root().resolve("profiles/default.json")),
					"default profile was not written");
			check(Files.isRegularFile(frost.profiles().root().resolve("frost.json")), "frost.json was not written");
		});
	}

	/** Frost Core measures real frames with the implementation that should be active, then stops. */
	private static void checkPerformanceMonitor(ClientGameTestContext context, NativeBridge bridge) {
		PerformanceMonitor monitor = context.computeOnClient(client -> FrostRuntime.get().performance());
		check(!monitor.isRunning(), "the performance monitor runs although nothing uses it");
		AutoCloseable user = monitor.acquire();
		context.waitTicks(80);
		PerformanceSnapshot snapshot = monitor.snapshot();
		check(snapshot != null, "no performance snapshot after 4 seconds");
		snapshot.describe().forEach(line -> LOGGER.info("[perf] {}", line));
		check(snapshot.frames().frames() > 10, "too few frames: " + snapshot);
		check(snapshot.droppedFrames() == 0, "frames were dropped: " + snapshot);
		check(snapshot.system().processPrivateBytes() > 0, "no memory reading: " + snapshot);
		check(snapshot.analytics() == bridge.core().kind(), "unexpected analytics: " + snapshot);
		try {
			user.close();
		} catch (Exception e) {
			throw new AssertionError(e);
		}
		check(!monitor.isRunning(), "the performance monitor did not stop");
	}

	private static void checkModulesRender(ClientGameTestContext context) {
		context.runOnClient(client -> {
			FrostRuntime frost = FrostRuntime.get();
			check(frost != null, "Frost module system did not start");
			check(frost.modules().all().stream().map(Module::id).toList().equals(BUILT_IN),
					"unexpected modules: " + frost.modules().all());
			for (String id : BUILT_IN) {
				check(frost.modules().enable(id), "could not enable " + id);
			}
		});
		context.waitTicks(40);
		context.runOnClient(client -> {
			FrostRuntime frost = FrostRuntime.get();
			for (String id : BUILT_IN) {
				check(frost.modules().get(id).state() == ModuleState.ENABLED, id + " is " + frost.modules().get(id).state());
			}
			check(frost.modules().failures().isEmpty(), "module failures: " + frost.modules().failures());
			check(frost.fullbrightGamma() != null, "fullbright gamma override inactive");
		});
		context.takeScreenshot("frostclient-hud");
	}

	private static void checkToggleKey(ClientGameTestContext context) {
		context.runOnClient(client -> {
			FrostRuntime frost = FrostRuntime.get();
			frost.modules().disable("fullbright");
			frost.modules().get("fullbright").toggleKey().set(Keybind.key(InputConstants.KEY_G));
		});
		context.getInput().pressKey(InputConstants.KEY_G);
		context.waitTick();
		context.runOnClient(client -> {
			FrostRuntime frost = FrostRuntime.get();
			check(frost.modules().get("fullbright").isEnabled(), "toggle key did not enable fullbright");
			frost.modules().get("fullbright").toggleKey().reset();
		});
	}

	private static void checkFailureIsolation(ClientGameTestContext context) {
		context.runOnClient(client -> {
			FrostRuntime frost = FrostRuntime.get();
			frost.modules().register(new CrashingHudModule());
			check(frost.modules().enable("gametest_crash"), "crash module did not enable");
		});
		context.waitTicks(5);
		context.runOnClient(client -> {
			FrostRuntime frost = FrostRuntime.get();
			check(frost.modules().get("gametest_crash").state() == ModuleState.FAILED, "crashing module not isolated");
			check(frost.modules().get("fps").isEnabled(), "other modules were affected by the failure");
			check(frost.modules().failures().size() == 1, "expected exactly one failure: " + frost.modules().failures());
			frost.modules().disable("gametest_crash");
		});
	}

	private static void checkProfiles(ClientGameTestContext context) {
		context.runOnClient(client -> {
			FrostRuntime frost = FrostRuntime.get();
			frost.profiles().create("Game Test");
			frost.profiles().switchTo("Game Test");
			// A new profile starts from defaults: only the FPS counter is on.
			check(frost.modules().get("fps").isEnabled(), "fps should be on by default");
			check(!frost.modules().get("keystrokes").isEnabled(), "keystrokes should be off by default");
			frost.profiles().switchTo("Default");
			check(frost.modules().get("keystrokes").isEnabled(), "default profile state not restored");
			frost.profiles().delete("Game Test");
		});
	}

	/** Throws on its first frame, to prove one broken module cannot take the client down. */
	private static final class CrashingHudModule extends HudModule {
		CrashingHudModule() {
			super(ModuleInfo.of("gametest_crash", "Crash test", "Throws while rendering.", ModuleCategory.HUD, false), 0, 0);
		}

		@Override
		protected void render(HudCanvas canvas) {
			throw new IllegalStateException("intentional game test failure");
		}
	}

	private static void check(boolean condition, String message) {
		if (!condition) {
			throw new AssertionError(message);
		}
	}
}
