package dev.frostclient.core.modules;

import dev.frostclient.core.hud.HudCanvas;
import dev.frostclient.core.hud.HudModule;
import dev.frostclient.core.module.ModuleCategory;
import dev.frostclient.core.module.ModuleInfo;

/** Shows Minecraft's own frames-per-second counter. Adds no measurement of its own. */
public final class FpsModule extends HudModule {
	public static final String ID = "fps";

	private final GameView game;
	private int shownFps = Integer.MIN_VALUE;
	private String text = "";

	public FpsModule(GameView game) {
		super(ModuleInfo.of(ID, "FPS Counter", "Shows frames per second.", ModuleCategory.HUD, true), 2, 2);
		this.game = game;
	}

	@Override
	protected void render(HudCanvas canvas) {
		int fps = game.fps();
		if (fps != shownFps) {
			// Rebuild the string only when the number changes (about once a second).
			shownFps = fps;
			text = fps + " FPS";
		}
		drawLabel(canvas, text);
	}

	/** Current label; for tests. */
	public String text() {
		return text;
	}
}
