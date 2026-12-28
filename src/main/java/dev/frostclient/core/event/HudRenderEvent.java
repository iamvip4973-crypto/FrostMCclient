package dev.frostclient.core.event;

import dev.frostclient.core.hud.HudCanvas;

/**
 * Posted once per frame while the in-game HUD is drawn. Reused for every frame; listeners
 * must not keep a reference to it or to its canvas.
 */
public final class HudRenderEvent {
	private HudCanvas canvas;
	private float partialTick;

	public HudRenderEvent set(HudCanvas canvas, float partialTick) {
		this.canvas = canvas;
		this.partialTick = partialTick;
		return this;
	}

	public HudCanvas canvas() {
		return canvas;
	}

	public float partialTick() {
		return partialTick;
	}
}
