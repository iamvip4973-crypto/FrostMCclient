package dev.frostclient.core.modules;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.lang.management.ManagementFactory;

import org.junit.jupiter.api.Test;

import dev.frostclient.core.event.HudRenderEvent;
import dev.frostclient.core.hud.HudCanvas;
import dev.frostclient.core.module.ModuleManager;
import dev.frostclient.core.setting.BooleanSetting;

/**
 * Frost's own part of a HUD frame must not allocate while nothing shown changes (AGENTS.md:
 * per-frame code must not allocate). Guards module dispatch and the four HUD modules; what
 * Minecraft allocates when it draws is measured in the game (docs/PERFORMANCE.md section 7).
 */
class HudAllocationTest {
	private static final int FRAMES = 20_000;
	/** Room for the measuring calls themselves; a single allocating frame would exceed it. */
	private static final long ALLOWED_BYTES = 1024;

	private final com.sun.management.ThreadMXBean threads =
			(com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();

	@Test
	void steadyHudFramesDoNotAllocate() {
		assertTrue(threads.isThreadAllocatedMemorySupported() && threads.isThreadAllocatedMemoryEnabled(),
				"this JVM cannot count allocated bytes");
		ModuleManager modules = new ModuleManager(() -> true);
		FakeGame game = new FakeGame();
		game.down.add(GameView.Control.FORWARD);
		ClickTracker clicks = new ClickTracker();
		long now = 10_000_000_000L;
		clicks.click(ClickTracker.LEFT, now - 1);
		modules.register(new FpsModule(game));
		modules.register(new CpsModule(clicks, () -> now));
		modules.register(new CoordinatesModule(game));
		KeystrokesModule keys = modules.register(new KeystrokesModule(game, clicks, () -> now));
		((BooleanSetting) keys.setting("show_cps")).set(true); // the most work per frame
		for (String id : new String[] {FpsModule.ID, CpsModule.ID, CoordinatesModule.ID, KeystrokesModule.ID}) {
			modules.enable(id);
		}
		CountingCanvas canvas = new CountingCanvas();
		HudRenderEvent frame = new HudRenderEvent();

		for (int i = 0; i < FRAMES; i++) { // warm up: first frames build the strings
			modules.bus().post(frame.set(canvas, 0f));
		}
		canvas.texts = 0;
		long before = threads.getCurrentThreadAllocatedBytes();
		for (int i = 0; i < FRAMES; i++) {
			modules.bus().post(frame.set(canvas, 0f));
		}
		long allocated = threads.getCurrentThreadAllocatedBytes() - before;

		// FPS 1, CPS 1, coordinates 2, keystrokes 6 keys and 2 CPS lines.
		assertEquals(FRAMES * 12L, canvas.texts, "every module drew in every frame");
		assertTrue(allocated < ALLOWED_BYTES, allocated + " bytes allocated in " + FRAMES + " frames");
	}

	/** Draws nothing; counts text calls so the test knows the modules really ran. */
	private static final class CountingCanvas implements HudCanvas {
		long texts;

		@Override
		public void text(String text, int x, int y, int argb, boolean shadow) {
			texts++;
		}

		@Override
		public void fill(int x1, int y1, int x2, int y2, int argb) {
		}

		@Override
		public int textWidth(String text) {
			return text.length() * 6;
		}

		@Override
		public int lineHeight() {
			return 9;
		}

		@Override
		public int width() {
			return 1280;
		}

		@Override
		public int height() {
			return 720;
		}
	}
}
