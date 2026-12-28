package dev.frostclient.core.modules;

import java.util.ArrayList;
import java.util.List;

import dev.frostclient.core.hud.HudCanvas;

/** {@link HudCanvas} that records what was drawn. Every character is 6 pixels wide. */
final class RecordingCanvas implements HudCanvas {
	final List<String> texts = new ArrayList<>();
	final List<int[]> fills = new ArrayList<>();
	int width = 320;
	int height = 240;

	@Override
	public void text(String text, int x, int y, int argb, boolean shadow) {
		texts.add(text);
	}

	@Override
	public void fill(int x1, int y1, int x2, int y2, int argb) {
		fills.add(new int[] {x1, y1, x2, y2, argb});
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
		return width;
	}

	@Override
	public int height() {
		return height;
	}
}
