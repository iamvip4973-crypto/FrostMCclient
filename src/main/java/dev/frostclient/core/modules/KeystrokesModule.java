package dev.frostclient.core.modules;

import java.util.function.LongSupplier;

import dev.frostclient.core.hud.HudCanvas;
import dev.frostclient.core.hud.HudModule;
import dev.frostclient.core.module.ModuleCategory;
import dev.frostclient.core.module.ModuleInfo;
import dev.frostclient.core.modules.GameView.Control;
import dev.frostclient.core.setting.BooleanSetting;
import dev.frostclient.core.setting.ColorSetting;
import dev.frostclient.core.setting.IntSetting;

/**
 * Shows which movement keys and mouse buttons are held. Reads the player's own key
 * mappings, so rebinding (for example to ESDF) is reflected automatically.
 */
public final class KeystrokesModule extends HudModule {
	public static final String ID = "keystrokes";

	private final GameView game;
	private final ClickTracker clicks;
	private final LongSupplier clock;
	private final IntSetting size;
	private final BooleanSetting showMouse;
	private final BooleanSetting showSpace;
	private final BooleanSetting showCps;
	private final ColorSetting pressedColor;
	private int cachedLeft = -1;
	private int cachedRight = -1;
	private String leftCps = "";
	private String rightCps = "";

	@SuppressWarnings("this-escape") // settings are declared in the constructor by design
	public KeystrokesModule(GameView game, ClickTracker clicks, LongSupplier nanoClock) {
		super(ModuleInfo.of(ID, "Keystrokes", "Shows movement keys and mouse buttons as you press them.",
				ModuleCategory.HUD, false), 2, 54);
		this.game = game;
		this.clicks = clicks;
		this.clock = nanoClock;
		this.size = add(new IntSetting("key_size", "Key size", "Width and height of one key box in GUI pixels.", 20, 12, 48));
		this.showMouse = add(new BooleanSetting("show_mouse", "Show mouse buttons", "Show left and right mouse buttons.", true));
		this.showSpace = add(new BooleanSetting("show_space", "Show jump key", "Show the jump key as a bar.", true));
		this.showCps = add(new BooleanSetting("show_cps", "Show CPS", "Show clicks per second on the mouse buttons.", false));
		this.pressedColor = add(new ColorSetting("pressed_color", "Pressed colour",
				"Background of a key while it is held.", 0xC07FD4FF, true));
	}

	@Override
	protected void render(HudCanvas canvas) {
		if (!game.inWorld()) {
			return;
		}
		int s = size.value();
		int gap = 2;
		int total = 3 * s + 2 * gap;
		int rows = 2 + (showMouse.value() ? 1 : 0);
		int height = rows * s + (rows - 1) * gap + (showSpace.value() ? gap + s / 2 : 0);
		int left = clampX(canvas, total);
		int top = clampY(canvas, height);

		key(canvas, Control.FORWARD, left + s + gap, top, s, s, null);
		int row2 = top + s + gap;
		key(canvas, Control.LEFT, left, row2, s, s, null);
		key(canvas, Control.BACK, left + s + gap, row2, s, s, null);
		key(canvas, Control.RIGHT, left + 2 * (s + gap), row2, s, s, null);
		int next = row2 + s + gap;
		if (showMouse.value()) {
			int half = (total - gap) / 2;
			String lc = null;
			String rc = null;
			if (showCps.value()) {
				updateCps();
				lc = leftCps;
				rc = rightCps;
			}
			key(canvas, Control.ATTACK, left, next, half, s, lc);
			key(canvas, Control.USE, left + half + gap, next, total - half - gap, s, rc);
			next += s + gap;
		}
		if (showSpace.value()) {
			int barHeight = s / 2;
			boolean down = game.isDown(Control.JUMP);
			canvas.fill(left, next, left + total, next + barHeight, down ? pressedColor.argb() : FROST_PANEL);
			int barWidth = Math.max(4, total / 3);
			int bx = left + (total - barWidth) / 2;
			int by = next + barHeight / 2;
			canvas.fill(bx, by, bx + barWidth, by + 1, textColor.argb());
		}
	}

	private void updateCps() {
		long now = clock.getAsLong();
		int l = clicks.cps(ClickTracker.LEFT, now);
		int r = clicks.cps(ClickTracker.RIGHT, now);
		if (l != cachedLeft) {
			cachedLeft = l;
			leftCps = l + " CPS";
		}
		if (r != cachedRight) {
			cachedRight = r;
			rightCps = r + " CPS";
		}
	}

	private void key(HudCanvas canvas, Control control, int x, int y, int w, int h, String subtitle) {
		boolean down = game.isDown(control);
		if (background.value() || down) {
			canvas.fill(x, y, x + w, y + h, down ? pressedColor.argb() : FROST_PANEL);
		}
		String label = game.label(control);
		int lh = canvas.lineHeight();
		int textY = subtitle == null ? y + (h - lh) / 2 + 1 : y + 2;
		canvas.text(label, x + (w - canvas.textWidth(label)) / 2, textY, textColor.argb(), shadow.value());
		if (subtitle != null) {
			canvas.text(subtitle, x + (w - canvas.textWidth(subtitle)) / 2, y + h - lh, textColor.argb(), shadow.value());
		}
	}
}
