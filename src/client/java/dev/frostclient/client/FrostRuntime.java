package dev.frostclient.client;

import java.nio.file.Path;
import java.util.List;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientLifecycleEvents;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElementRegistry;
import net.fabricmc.fabric.api.client.rendering.v1.hud.VanillaHudElements;
import net.minecraft.ChatFormatting;
import net.minecraft.client.DeltaTracker;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;

import dev.frostclient.core.event.ClientTickEvent;
import dev.frostclient.core.event.EventBus;
import dev.frostclient.core.event.HudRenderEvent;
import dev.frostclient.core.event.InputEvent;
import dev.frostclient.core.keybind.KeybindManager;
import dev.frostclient.core.module.ModuleFailure;
import dev.frostclient.core.module.ModuleListener;
import dev.frostclient.core.module.ModuleManager;
import dev.frostclient.core.modules.ClickTracker;
import dev.frostclient.core.modules.CoordinatesModule;
import dev.frostclient.core.modules.CpsModule;
import dev.frostclient.core.modules.FpsModule;
import dev.frostclient.core.modules.FullbrightModule;
import dev.frostclient.core.modules.KeystrokesModule;
import dev.frostclient.core.perf.PerformanceMonitor;
import dev.frostclient.core.perf.PerformanceSnapshot;
import dev.frostclient.core.profile.ProfileManager;
import dev.frostclient.core.setting.Keybind;
import dev.frostclient.nativebridge.JavaFallbackCore;
import dev.frostclient.nativebridge.NativeBridge;
import dev.frostclient.nativebridge.NativeCore;

/**
 * Wires Frost's platform layer to Minecraft and Fabric. Created once on the client thread
 * by {@link FrostClient}.
 *
 * <p>Fabric callbacks are registered exactly once here and fanned out through the module
 * {@link EventBus}; modules never register Fabric callbacks themselves (ADR-0009). Event
 * objects for per-frame and per-input events are reused, so the hot paths do not allocate.
 */
public final class FrostRuntime {
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost");
	/** Save at most this long after the last change, so sliders do not write every frame. */
	private static final long SAVE_QUIET_NANOS = 2_000_000_000L;

	private static volatile FrostRuntime instance;

	private final Minecraft minecraft;
	private final ModuleManager modules;
	private final ProfileManager profiles;
	private final KeybindManager keybinds;
	private final ClickTracker clicks = new ClickTracker();
	private final FullbrightModule fullbright;
	private final GuiGraphicsCanvas canvas = new GuiGraphicsCanvas();
	private final HudRenderEvent hudEvent = new HudRenderEvent();
	private final InputEvent inputEvent = new InputEvent();
	private final PerformanceMonitor performance;
	/** Held while `/frost perf start` or {@code frost.perf.log} keeps the monitor running. */
	private AutoCloseable performanceUser;
	private ClientLevel measuredLevel;
	private final int performanceLogTicks = Math.max(0, Integer.getInteger("frost.perf.log", 0)) * 20;
	private int ticksUntilLog = performanceLogTicks;

	private FrostRuntime(Minecraft minecraft, Path configDir) {
		this.minecraft = minecraft;
		Thread clientThread = Thread.currentThread();
		this.modules = new ModuleManager(() -> Thread.currentThread() == clientThread);

		this.performance = createPerformanceMonitor();

		MinecraftGameView game = new MinecraftGameView(minecraft);
		modules.register(new FpsModule(game));
		modules.register(new CpsModule(clicks, System::nanoTime));
		modules.register(new CoordinatesModule(game));
		modules.register(new KeystrokesModule(game, clicks, System::nanoTime));
		this.fullbright = modules.register(new FullbrightModule());
		for (String problem : modules.validateDependencies()) {
			LOGGER.error("Module setup problem: {}", problem);
		}

		clicks.install(modules.bus());
		this.keybinds = new KeybindManager(modules, () -> MinecraftKeys.vanillaBindings(minecraft));
		keybinds.install();
		modules.addListener(new ModuleListener() {
			@Override
			public void onFailure(ModuleFailure failure) {
				notifyPlayer(failure);
			}
		});

		this.profiles = new ProfileManager(configDir, modules);
		profiles.load();
	}

	/**
	 * Registers Frost's Fabric callbacks. Called once from the mod initializer, which runs
	 * while Minecraft is still being constructed; the runtime itself is created later, on
	 * {@code CLIENT_STARTED}, when options, fonts and the window exist. Callbacks do nothing
	 * until then (and forever, if startup fails).
	 */
	static void install(Path configDir) {
		ClientLifecycleEvents.CLIENT_STARTED.register(client -> start(client, configDir));
		ClientLifecycleEvents.CLIENT_STOPPING.register(client -> {
			FrostRuntime runtime = instance;
			if (runtime != null) {
				runtime.shutdown();
			}
		});
		ClientTickEvents.END_CLIENT_TICK.register(client -> {
			FrostRuntime runtime = instance;
			if (runtime != null) {
				runtime.modules.bus().post(ClientTickEvent.INSTANCE);
				runtime.profiles.saveIfIdle(System.nanoTime(), SAVE_QUIET_NANOS);
				runtime.logPerformance();
			}
		});
		HudElementRegistry.attachElementBefore(VanillaHudElements.CHAT,
				Identifier.fromNamespaceAndPath(FrostClient.MOD_ID, "hud"), (graphics, deltaTracker) -> {
					FrostRuntime runtime = instance;
					if (runtime != null) {
						runtime.renderHud(graphics, deltaTracker);
					}
				});
		FrostCommands.register();
	}

	/**
	 * Starts Frost's module system. Never throws: if startup fails, Frost logs the error and
	 * stays inactive while Minecraft keeps running normally.
	 */
	private static void start(Minecraft minecraft, Path configDir) {
		try {
			FrostRuntime runtime = new FrostRuntime(minecraft, configDir);
			instance = runtime;
			if (runtime.performanceLogTicks > 0) {
				runtime.setPerformanceDiagnostics(true);
			}
			LOGGER.info("Frost modules ready: {} registered, {} enabled, profile '{}'",
					runtime.modules.all().size(),
					runtime.modules.all().stream().filter(m -> m.isEnabled()).count(),
					runtime.profiles.active().name());
		} catch (RuntimeException | LinkageError e) {
			LOGGER.error("Frost module system failed to start; continuing without Frost features", e);
		}
	}

	/** The running instance, or {@code null} if Frost has not started (or failed to). */
	public static FrostRuntime get() {
		return instance;
	}

	private void renderHud(GuiGraphics graphics, DeltaTracker deltaTracker) {
		EventBus bus = modules.bus();
		if (minecraft.options.hideGui || !bus.hasListeners(HudRenderEvent.class)) {
			return;
		}
		bus.post(hudEvent.set(canvas.bind(graphics, minecraft.font), deltaTracker.getGameTimeDeltaPartialTick(false)));
	}

	/** Called by the input mixins, on the client thread, before Minecraft handles the input. */
	void onInput(Keybind.Type type, int code, int action) {
		EventBus bus = modules.bus();
		if (bus.hasListeners(InputEvent.class)) {
			bus.post(inputEvent.set(type, code, action, minecraft.screen != null, System.nanoTime()));
		}
	}

	/**
	 * Rust where it is available, because it was measured to be faster here (ADR-0025).
	 * {@code -Dfrost.perf.engine=java} measures with Java although Rust is loaded, for comparisons.
	 */
	private static PerformanceMonitor createPerformanceMonitor() {
		boolean java = "java".equals(System.getProperty("frost.perf.engine"));
		NativeCore core = java ? JavaFallbackCore.INSTANCE : NativeBridge.get().core();
		return new PerformanceMonitor(core, PerformanceMonitor.Config.DEFAULT);
	}

	/** Called by the mixin at the end of every frame. Must stay cheap. */
	public void onFrameEnd() {
		if (!performance.isRunning()) {
			return;
		}
		ClientLevel level = minecraft.level;
		if (level != measuredLevel) {
			if (measuredLevel == null) {
				performance.reset(); // a new world, not another dimension
			}
			measuredLevel = level;
			performance.interrupt();
		} else if (level == null || minecraft.getWindow().isMinimized()) {
			performance.interrupt();
		} else {
			performance.frameEnd();
		}
	}

	/** Performance data for modules and diagnostics. */
	public PerformanceMonitor performance() {
		return performance;
	}

	/** Keeps the monitor running without a module, for {@code /frost perf}. */
	void setPerformanceDiagnostics(boolean on) {
		if (on == (performanceUser != null)) {
			return;
		}
		if (on) {
			performanceUser = performance.acquire();
		} else {
			try {
				performanceUser.close();
			} catch (Exception e) {
				LOGGER.error("Could not stop the performance diagnostics", e);
			}
			performanceUser = null;
		}
	}

	/** Developer logging: {@code -Dfrost.perf.log=<seconds>}. */
	private void logPerformance() {
		if (performanceLogTicks > 0 && minecraft.level != null && --ticksUntilLog <= 0) {
			ticksUntilLog = performanceLogTicks;
			PerformanceSnapshot snapshot = performance.snapshot();
			if (snapshot != null) {
				snapshot.describe().forEach(line -> LOGGER.info("[perf] {}", line));
			}
		}
	}

	private void shutdown() {
		// Save first so the modules' final state is captured, but always stop the modules,
		// even if saving fails, so their resources are released.
		boolean saved = false;
		try {
			saved = profiles.saveNow();
		} catch (RuntimeException e) {
			LOGGER.error("Could not save Frost configuration on shutdown", e);
		} finally {
			modules.shutdown();
			performance.shutdown();
		}
		LOGGER.info(saved ? "Frost modules stopped and configuration saved"
				: "Frost modules stopped; configuration was NOT saved (see errors above)");
	}

	private void notifyPlayer(ModuleFailure failure) {
		if (minecraft.player != null) {
			minecraft.gui.getChat().addMessage(Component.literal("[Frost] " + failure.summary()
					+ ". The module was turned off; see /frost diagnostics.").withStyle(ChatFormatting.RED));
		}
	}

	/** Gamma to use for the lightmap instead of the vanilla option, or {@code null}. */
	public Double fullbrightGamma() {
		return fullbright.gammaOverride();
	}

	public ModuleManager modules() {
		return modules;
	}

	public ProfileManager profiles() {
		return profiles;
	}

	public KeybindManager keybinds() {
		return keybinds;
	}

	List<String> configNotes() {
		return profiles.notes();
	}
}
