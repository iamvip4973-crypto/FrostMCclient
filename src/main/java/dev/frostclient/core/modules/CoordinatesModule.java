package dev.frostclient.core.modules;

import java.util.Locale;

import dev.frostclient.core.hud.HudCanvas;
import dev.frostclient.core.hud.HudModule;
import dev.frostclient.core.module.ModuleCategory;
import dev.frostclient.core.module.ModuleInfo;
import dev.frostclient.core.setting.BooleanSetting;
import dev.frostclient.core.setting.IntSetting;

/**
 * Shows the player's position and facing, the same information as the vanilla debug
 * screen. Hidden whenever vanilla would hide it ({@code reducedDebugInfo}), so it never
 * reveals more than the server allows.
 */
public final class CoordinatesModule extends HudModule {
	public static final String ID = "coordinates";

	private static final String[] FACING = {"South (+Z)", "West (-X)", "North (-Z)", "East (+X)"};

	private final GameView game;
	private final IntSetting decimals;
	private final BooleanSetting showFacing;
	private String line1 = "";
	private String line2 = "";
	private long cachedX = Long.MIN_VALUE;
	private long cachedY;
	private long cachedZ;
	private int cachedDecimals = -1;
	private int cachedFacing = -1;

	@SuppressWarnings("this-escape") // settings are declared in the constructor by design
	public CoordinatesModule(GameView game) {
		super(ModuleInfo.of(ID, "Coordinates", "Shows your position and facing direction.", ModuleCategory.HUD, false),
				2, 30);
		this.game = game;
		this.decimals = add(new IntSetting("decimals", "Decimals", "Digits after the decimal point.", 1, 0, 3));
		this.showFacing = add(new BooleanSetting("show_facing", "Show facing", "Show the direction you are looking.", true));
	}

	@Override
	protected void render(HudCanvas canvas) {
		if (!game.inWorld() || game.reducedDebugInfo()) {
			return;
		}
		updateText();
		boolean facing = showFacing.value();

		int lh = canvas.lineHeight();
		int width = Math.max(canvas.textWidth(line1), facing ? canvas.textWidth(line2) : 0) + 2 * PADDING;
		int height = (facing ? 2 * lh + 1 : lh) + 2 * PADDING;
		int left = clampX(canvas, width);
		int top = clampY(canvas, height);
		if (background.value()) {
			canvas.fill(left, top, left + width, top + height, FROST_PANEL);
		}
		canvas.text(line1, left + PADDING, top + PADDING + 1, textColor.argb(), shadow.value());
		if (facing) {
			canvas.text(line2, left + PADDING, top + PADDING + lh + 2, textColor.argb(), shadow.value());
		}
	}

	/** Rebuilds the strings only when the displayed (rounded) values change. */
	private void updateText() {
		int d = decimals.value();
		double scale = Math.pow(10, d);
		long sx = Math.round(game.playerX() * scale);
		long sy = Math.round(game.playerY() * scale);
		long sz = Math.round(game.playerZ() * scale);
		if (sx != cachedX || sy != cachedY || sz != cachedZ || d != cachedDecimals) {
			cachedX = sx;
			cachedY = sy;
			cachedZ = sz;
			cachedDecimals = d;
			String fmt = "%." + d + "f";
			line1 = String.format(Locale.ROOT, "XYZ: " + fmt + " / " + fmt + " / " + fmt,
					game.playerX(), game.playerY(), game.playerZ());
		}
		int f = facingIndex(game.playerYaw());
		if (f != cachedFacing) {
			cachedFacing = f;
			line2 = "Facing: " + FACING[f];
		}
	}

	private static int facingIndex(float yaw) {
		return Math.floorMod(Math.round(yaw / 90f), 4);
	}

	/** Cardinal direction for a Minecraft yaw (0 = south, 90 = west, 180 = north, 270 = east). */
	public static String facing(float yaw) {
		return FACING[facingIndex(yaw)];
	}

	public String line1() {
		return line1;
	}
}
