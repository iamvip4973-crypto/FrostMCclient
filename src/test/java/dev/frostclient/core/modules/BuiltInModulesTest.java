package dev.frostclient.core.modules;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.List;

import org.junit.jupiter.api.Test;

import dev.frostclient.core.event.HudRenderEvent;
import dev.frostclient.core.event.InputEvent;
import dev.frostclient.core.module.ModuleManager;
import dev.frostclient.core.module.ModuleState;
import dev.frostclient.core.setting.Keybind;

class BuiltInModulesTest {
	private static final long SECOND = 1_000_000_000L;

	private final ModuleManager modules = new ModuleManager(() -> true);
	private final FakeGame game = new FakeGame();
	private final RecordingCanvas canvas = new RecordingCanvas();
	private final HudRenderEvent frame = new HudRenderEvent();
	private long now = 10 * SECOND;

	private void renderFrame() {
		canvas.texts.clear();
		canvas.fills.clear();
		modules.bus().post(frame.set(canvas, 0f));
	}

	@Test
	void fpsCounterShowsGameFpsAndReusesText() {
		FpsModule fps = modules.register(new FpsModule(game));
		modules.enable(FpsModule.ID);
		renderFrame();
		assertEquals(List.of("60 FPS"), canvas.texts);
		String first = fps.text();
		renderFrame();
		assertSame(first, fps.text(), "no new string while the value is unchanged");
		game.fps = 144;
		renderFrame();
		assertEquals(List.of("144 FPS"), canvas.texts);
	}

	@Test
	void disabledHudModuleDrawsNothing() {
		modules.register(new FpsModule(game));
		renderFrame();
		assertTrue(canvas.texts.isEmpty());
	}

	@Test
	void clickTrackerCountsLastSecondOnly() {
		ClickTracker clicks = new ClickTracker();
		for (int i = 0; i < 5; i++) {
			clicks.click(ClickTracker.LEFT, now + i * 100_000_000L);
		}
		clicks.click(ClickTracker.RIGHT, now);
		assertEquals(5, clicks.cps(ClickTracker.LEFT, now + 500_000_000L));
		assertEquals(1, clicks.cps(ClickTracker.RIGHT, now + 500_000_000L));
		assertEquals(2, clicks.cps(ClickTracker.LEFT, now + SECOND + 250_000_000L));
		assertEquals(0, clicks.cps(ClickTracker.LEFT, now + 3 * SECOND));
		assertEquals(0, clicks.cps(7, now));
	}

	@Test
	void clickTrackerHandlesMoreClicksThanCapacity() {
		ClickTracker clicks = new ClickTracker();
		for (int i = 0; i < 100; i++) {
			clicks.click(ClickTracker.LEFT, now + i);
		}
		assertEquals(64, clicks.cps(ClickTracker.LEFT, now + 100));
	}

	@Test
	void clickTrackerIgnoresClicksIntoScreensAndReleases() {
		ClickTracker clicks = new ClickTracker();
		clicks.install(modules.bus());
		InputEvent e = new InputEvent();
		modules.bus().post(e.set(Keybind.Type.MOUSE, 0, InputEvent.PRESS, false, now));
		modules.bus().post(e.set(Keybind.Type.MOUSE, 0, InputEvent.RELEASE, false, now));
		modules.bus().post(e.set(Keybind.Type.MOUSE, 0, InputEvent.PRESS, true, now));
		modules.bus().post(e.set(Keybind.Type.KEYBOARD, 0, InputEvent.PRESS, false, now));
		assertEquals(1, clicks.cps(ClickTracker.LEFT, now));
	}

	@Test
	void cpsCounterRendersLeftAndRight() {
		ClickTracker clicks = new ClickTracker();
		CpsModule cps = modules.register(new CpsModule(clicks, () -> now));
		modules.enable(CpsModule.ID);
		clicks.click(ClickTracker.LEFT, now - 1);
		clicks.click(ClickTracker.LEFT, now - 2);
		clicks.click(ClickTracker.RIGHT, now - 3);
		renderFrame();
		assertEquals(List.of("2 | 1 CPS"), canvas.texts);
		((dev.frostclient.core.setting.BooleanSetting) cps.setting("show_right")).set(false);
		renderFrame();
		assertEquals(List.of("2 CPS"), canvas.texts);
	}

	@Test
	void coordinatesFormatAndFacing() {
		modules.register(new CoordinatesModule(game));
		modules.enable(CoordinatesModule.ID);
		game.yaw = 180;
		renderFrame();
		assertEquals(List.of("XYZ: 1.3 / 64.0 / -3.8", "Facing: North (-Z)"), canvas.texts);
		assertEquals("South (+Z)", CoordinatesModule.facing(0));
		assertEquals("West (-X)", CoordinatesModule.facing(90));
		assertEquals("East (+X)", CoordinatesModule.facing(-90));
		assertEquals("South (+Z)", CoordinatesModule.facing(359));
	}

	@Test
	void coordinatesRespectReducedDebugInfo() {
		modules.register(new CoordinatesModule(game));
		modules.enable(CoordinatesModule.ID);
		game.reduced = true;
		renderFrame();
		assertTrue(canvas.texts.isEmpty(), "never shows more than vanilla F3 would");
		game.reduced = false;
		game.inWorld = false;
		renderFrame();
		assertTrue(canvas.texts.isEmpty());
	}

	@Test
	void keystrokesShowsPressedKeys() {
		ClickTracker clicks = new ClickTracker();
		KeystrokesModule keys = modules.register(new KeystrokesModule(game, clicks, () -> now));
		modules.enable(KeystrokesModule.ID);
		game.down.add(GameView.Control.FORWARD);
		renderFrame();
		assertEquals(List.of("F", "L", "B", "R", "A", "U"), canvas.texts);
		int pressed = ((dev.frostclient.core.setting.ColorSetting) keys.setting("pressed_color")).argb();
		long pressedFills = canvas.fills.stream().filter(f -> f[4] == pressed).count();
		assertEquals(1, pressedFills, "only W is highlighted");
		assertEquals(ModuleState.ENABLED, keys.state());
	}

	@Test
	void hudElementsStayOnScreen() {
		FpsModule fps = modules.register(new FpsModule(game));
		((dev.frostclient.core.setting.IntSetting) fps.setting("x")).set(5000);
		modules.enable(FpsModule.ID);
		renderFrame();
		int[] panel = canvas.fills.get(0);
		assertTrue(panel[2] <= canvas.width, "clamped to the right edge");
	}

	@Test
	void defaultPositionsDoNotOverlap() {
		ClickTracker clicks = new ClickTracker();
		modules.register(new FpsModule(game));
		modules.register(new CpsModule(clicks, () -> now));
		modules.register(new CoordinatesModule(game));
		modules.register(new KeystrokesModule(game, clicks, () -> now));
		int bottom = 0;
		for (String id : List.of(FpsModule.ID, CpsModule.ID, CoordinatesModule.ID, KeystrokesModule.ID)) {
			modules.enable(id);
			renderFrame();
			modules.disable(id);
			int top = canvas.fills.stream().mapToInt(f -> f[1]).min().orElseThrow();
			assertTrue(top >= bottom, id + " starts at y=" + top + " but the element above ends at y=" + bottom);
			bottom = canvas.fills.stream().mapToInt(f -> f[3]).max().orElseThrow();
		}
	}

	@Test
	void fullbrightOnlyOverridesWhileEnabled() {
		FullbrightModule fb = modules.register(new FullbrightModule());
		assertNull(fb.gammaOverride());
		modules.enable(FullbrightModule.ID);
		assertEquals(10.0, fb.gammaOverride());
		((dev.frostclient.core.setting.DoubleSetting) fb.setting("gamma")).set(4.0);
		assertEquals(4.0, fb.gammaOverride());
		assertSame(fb.gammaOverride(), fb.gammaOverride(), "boxed once, no per-frame allocation");
		modules.disable(FullbrightModule.ID);
		assertNull(fb.gammaOverride());
	}
}
