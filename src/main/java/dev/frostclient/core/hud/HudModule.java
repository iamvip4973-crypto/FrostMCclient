package dev.frostclient.core.hud;

import dev.frostclient.core.event.HudRenderEvent;
import dev.frostclient.core.module.Module;
import dev.frostclient.core.module.ModuleContext;
import dev.frostclient.core.module.ModuleInfo;
import dev.frostclient.core.setting.BooleanSetting;
import dev.frostclient.core.setting.ColorSetting;
import dev.frostclient.core.setting.IntSetting;

/**
 * A module that draws one element on the HUD at a configurable position.
 *
 * <p>This is deliberately minimal (milestone 2 validates modules, it is not the final HUD):
 * a top-left position in GUI pixels, a text colour, a shadow and an optional background.
 * The drag-and-drop editor and anchoring come with the HUD milestone.
 */
public abstract class HudModule extends Module {
	/** Frost palette: near-white with a cold tint, and a dark translucent panel. */
	public static final int FROST_TEXT = 0xFFE6F4FF;
	public static final int FROST_PANEL = 0x90101820;
	public static final int FROST_ACCENT = 0xFF7FD4FF;

	protected static final int PADDING = 2;

	protected final IntSetting x;
	protected final IntSetting y;
	protected final ColorSetting textColor;
	protected final BooleanSetting shadow;
	protected final BooleanSetting background;

	@SuppressWarnings("this-escape") // settings are declared in the constructor by design
	protected HudModule(ModuleInfo info, int defaultX, int defaultY) {
		super(info);
		this.x = add(new IntSetting("x", "X", "Distance from the left edge in GUI pixels.", defaultX, 0, 8192));
		this.y = add(new IntSetting("y", "Y", "Distance from the top edge in GUI pixels.", defaultY, 0, 8192));
		this.textColor = add(new ColorSetting("text_color", "Text colour", "Colour of the text.", FROST_TEXT, true));
		this.shadow = add(new BooleanSetting("shadow", "Text shadow", "Draw a shadow under the text.", true));
		this.background = add(new BooleanSetting("background", "Background", "Draw a dark panel behind the element.", true));
	}

	@Override
	protected void onEnable(ModuleContext context) throws Exception {
		context.subscribe(HudRenderEvent.class, event -> render(event.canvas()));
	}

	/** Draws the element. Called once per frame on the client thread. */
	protected abstract void render(HudCanvas canvas);

	/** Draws one line of text at the configured position with the configured style. */
	protected final void drawLabel(HudCanvas canvas, String text) {
		// Measured once: Minecraft's width calculation allocates on every call.
		int width = canvas.textWidth(text) + 2 * PADDING;
		int height = canvas.lineHeight() + 2 * PADDING;
		int left = clampX(canvas, width);
		int top = clampY(canvas, height);
		if (background.value()) {
			canvas.fill(left, top, left + width, top + height, FROST_PANEL);
		}
		canvas.text(text, left + PADDING, top + PADDING + 1, textColor.argb(), shadow.value());
	}

	/** Keeps an element of the given width on screen after a resize. */
	protected final int clampX(HudCanvas canvas, int elementWidth) {
		return Math.max(0, Math.min(x.value(), canvas.width() - elementWidth));
	}

	protected final int clampY(HudCanvas canvas, int elementHeight) {
		return Math.max(0, Math.min(y.value(), canvas.height() - elementHeight));
	}
}
