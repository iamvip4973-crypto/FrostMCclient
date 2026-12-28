package dev.frostclient.gametest;

import java.lang.management.ManagementFactory;
import java.util.Arrays;
import java.util.Locale;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElementRegistry;
import net.fabricmc.loader.api.FabricLoader;
import net.minecraft.client.InactivityFpsLimit;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Screenshot;
import net.minecraft.resources.Identifier;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.phys.Vec3;

import dev.frostclient.client.FrostRuntime;

/**
 * Frame time probe for {@code ./gradlew runFrostPerf}. Inactive unless {@code -Dfrost.perf=true}.
 *
 * <p>Uncaps the frame rate, waits for the world to settle, then cycles through module
 * configurations several times (interleaved, so slow drifts hit all of them alike) and logs
 * frame time percentiles and render thread allocation for each window. Without Frost
 * ({@code -PfrostPerfBaseline=true}) it measures the same windows as a baseline.
 *
 * <p>The world is made static first (noon, no mobs, server ticks frozen), so runs are comparable.
 * Start every run from the same copy of the save. A window in which the player moved, a screen
 * opened or the game was minimized (somebody used the PC) is discarded and repeated.
 */
public final class FrostPerfProbe implements ClientModInitializer {
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/Perf");
	/** Label, then the modules to enable. */
	private static final String[][] CONFIGS = {
			{"off"},
			{"fps", "fps"},
			{"hud", "fps", "cps", "coordinates", "keystrokes"},
			{"all", "fps", "cps", "coordinates", "keystrokes", "fullbright"},
	};
	private static final int ROUNDS = 2;
	private static final long WARMUP = 45_000_000_000L;
	private static final long SETTLE = 2_000_000_000L;
	private static final long WINDOW = 10_000_000_000L;
	private static final long GIVE_UP = 480_000_000_000L;

	private final long[] frames = new long[200_000];
	private final com.sun.management.ThreadMXBean threads =
			(com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
	private final boolean frost = FabricLoader.getInstance().isModLoaded("frostclient");
	private int count;
	private int window = -1;
	private long phaseStart;
	private long lastFrame;
	private long allocatedAtStart;
	private long cpuAtStart;
	private long startedAt;
	private Vec3 startPosition;
	private boolean recording;
	private boolean minimized;

	@Override
	public void onInitializeClient() {
		if (!Boolean.getBoolean("frost.perf")) {
			return;
		}
		HudElementRegistry.addLast(Identifier.fromNamespaceAndPath("frostclient-gametest", "perf"),
				(graphics, delta) -> onFrame());
		ClientTickEvents.END_CLIENT_TICK.register(this::onTick);
	}

	private void onFrame() {
		long now = System.nanoTime();
		if (recording && count < frames.length) {
			frames[count++] = now - lastFrame;
		}
		lastFrame = now;
	}

	private void onTick(Minecraft client) {
		long now = System.nanoTime();
		if (startedAt != 0 && now - startedAt > GIVE_UP) {
			LOGGER.warn("PERF gave up: too many disturbed windows");
			startedAt = 0;
			client.stop();
			return;
		}
		if (client.level == null) {
			return;
		}
		if (client.screen != null) {
			if (startedAt != 0) {
				LOGGER.warn("PERF screen opened ({}); closing it and repeating window {}",
						client.screen.getClass().getSimpleName(), window);
				client.setScreen(null);
				client.mouseHandler.releaseMouse();
				restartWindow(now);
			}
			return;
		}
		if (phaseStart == 0) {
			client.options.enableVsync().set(false);
			client.options.framerateLimit().set(260);
			client.options.inactivityFpsLimit().set(InactivityFpsLimit.MINIMIZED);
			client.options.pauseOnLostFocus = false;
			client.mouseHandler.releaseMouse();
			serverCommands(client, "gamemode creative @a", "time set noon", "weather clear", "kill @e[type=!player]");
			phaseStart = now;
			startedAt = now;
			LOGGER.info("PERF start: frost={} java={} window={}x{} renderDistance={}", frost, Runtime.version(),
					client.getWindow().getWidth(), client.getWindow().getHeight(), client.options.renderDistance().get());
			return;
		}
		minimized |= client.getWindow().isMinimized() || client.getWindow().isIconified();
		// Fixed camera: what is in view changes the frame time far more than anything Frost does.
		client.player.setYRot(0);
		client.player.setXRot(0);
		long elapsed = now - phaseStart;
		if (window < 0) {
			if (elapsed >= WARMUP) {
				serverCommands(client, "kill @e[type=!player]", "time set noon", "tick freeze");
				Screenshot.grab(client.gameDirectory, client.getMainRenderTarget(), message -> { });
				LOGGER.info("PERF scene: position={} yaw={} pitch={}", client.player.position(), client.player.getYRot(),
						client.player.getXRot());
				next(client, now);
			}
		} else if (!recording && elapsed >= SETTLE) {
			count = 0;
			minimized = false;
			startPosition = client.player.position();
			cpuAtStart = threads.getCurrentThreadCpuTime();
			allocatedAtStart = threads.getCurrentThreadAllocatedBytes();
			lastFrame = System.nanoTime();
			recording = true;
		} else if (recording && elapsed >= SETTLE + WINDOW) {
			long allocated = threads.getCurrentThreadAllocatedBytes() - allocatedAtStart;
			long cpu = threads.getCurrentThreadCpuTime() - cpuAtStart;
			recording = false;
			if (minimized) {
				LOGGER.warn("PERF window was minimized; repeating window {}", window);
				restartWindow(now);
				return;
			}
			if (startPosition.distanceTo(client.player.position()) > 0.01) {
				LOGGER.warn("PERF player moved; repeating window {}", window);
				client.mouseHandler.releaseMouse();
				restartWindow(now);
				return;
			}
			report(allocated, cpu);
			next(client, now);
		}
	}

	private static void serverCommands(Minecraft client, String... commands) {
		MinecraftServer server = client.getSingleplayerServer();
		server.execute(() -> {
			for (String command : commands) {
				server.getCommands().performPrefixedCommand(server.createCommandSourceStack(), command);
			}
		});
	}

	private void restartWindow(long now) {
		recording = false;
		phaseStart = now;
	}

	private void next(Minecraft client, long now) {
		window++;
		phaseStart = now;
		if (window == CONFIGS.length * ROUNDS) {
			LOGGER.info("PERF done");
			client.stop();
		} else if (frost) {
			FrostModules.apply(CONFIGS[window % CONFIGS.length]);
		}
	}

	private void report(long allocated, long cpu) {
		if (count == 0) {
			LOGGER.warn("PERF no frames recorded in window {}", window);
			return;
		}
		long[] sorted = Arrays.copyOf(frames, count);
		Arrays.sort(sorted);
		long total = Arrays.stream(sorted).sum();
		LOGGER.info(String.format(Locale.ROOT,
				"PERF round=%d config=%s frames=%d avgFps=%.1f medianMs=%.3f p99Ms=%.3f maxMs=%.1f cpuPerFrameMs=%.3f allocPerFrameBytes=%d",
				window / CONFIGS.length + 1, frost ? CONFIGS[window % CONFIGS.length][0] : "no-frost", count,
				count * 1e9 / total, sorted[count / 2] / 1e6, sorted[(int) (count * 0.99)] / 1e6, sorted[count - 1] / 1e6,
				cpu / 1e6 / count, allocated / count));
	}

	/** Separate class, so Frost classes are only touched when Frost is loaded. */
	private static final class FrostModules {
		static void apply(String[] config) {
			FrostRuntime frost = FrostRuntime.get();
			frost.modules().all().forEach(m -> frost.modules().disable(m.id()));
			for (int i = 1; i < config.length; i++) {
				frost.modules().enable(config[i]);
			}
		}
	}
}
