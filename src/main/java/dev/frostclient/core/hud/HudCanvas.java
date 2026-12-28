package dev.frostclient.core.hud;

/**
 * The few drawing operations Frost's HUD modules need, in GUI-scaled pixels.
 *
 * <p>The client implements it on top of Minecraft's {@code GuiGraphics}, so Frost draws
 * through Minecraft's own GUI pipeline (compatible with Sodium/Iris) and the modules stay
 * testable with a recording canvas. Colours are ARGB.
 */
public interface HudCanvas {
	void text(String text, int x, int y, int argb, boolean shadow);

	void fill(int x1, int y1, int x2, int y2, int argb);

	int textWidth(String text);

	int lineHeight();

	int width();

	int height();
}
