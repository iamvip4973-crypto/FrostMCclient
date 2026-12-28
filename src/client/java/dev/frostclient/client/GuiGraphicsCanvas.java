package dev.frostclient.client;

import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.locale.Language;
import net.minecraft.network.chat.FormattedText;
import net.minecraft.util.FormattedCharSequence;

import dev.frostclient.core.hud.HudCanvas;
import dev.frostclient.core.hud.TextLayoutCache;

/**
 * {@link HudCanvas} backed by Minecraft's {@link GuiGraphics}, so Frost's HUD goes through
 * the vanilla GUI pipeline like every other HUD element. One instance is rebound every frame.
 *
 * <p>Text is drawn through the {@link FormattedCharSequence} overload with a cached visual order.
 * {@code drawString(Font, String, ...)} would compute the same sequence again for every call
 * ({@link Language#getVisualOrder}), which was most of Frost's render-thread allocation (M3D). The
 * cache is cleared when the language changes, because the visual order depends on it.
 */
final class GuiGraphicsCanvas implements HudCanvas {
	/** More distinct strings than the HUD shows at once; a changing value only replaces its own. */
	private static final int CACHED_STRINGS = 64;

	private final TextLayoutCache<FormattedCharSequence> visualOrder = new TextLayoutCache<>(CACHED_STRINGS,
			text -> Language.getInstance().getVisualOrder(FormattedText.of(text)));
	private GuiGraphics graphics;
	private Font font;

	GuiGraphicsCanvas bind(GuiGraphics graphics, Font font) {
		this.graphics = graphics;
		this.font = font;
		return this;
	}

	@Override
	public void text(String text, int x, int y, int argb, boolean shadow) {
		if (text == null) {
			return; // as vanilla does
		}
		graphics.drawString(font, visualOrder.get(text, Language.getInstance()), x, y, argb, shadow);
	}

	@Override
	public void fill(int x1, int y1, int x2, int y2, int argb) {
		graphics.fill(x1, y1, x2, y2, argb);
	}

	@Override
	public int textWidth(String text) {
		return font.width(text);
	}

	@Override
	public int lineHeight() {
		return font.lineHeight;
	}

	@Override
	public int width() {
		return graphics.guiWidth();
	}

	@Override
	public int height() {
		return graphics.guiHeight();
	}
}
