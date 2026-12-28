package dev.frostclient.core.modules;

import java.util.function.LongSupplier;

import dev.frostclient.core.hud.HudCanvas;
import dev.frostclient.core.hud.HudModule;
import dev.frostclient.core.module.ModuleCategory;
import dev.frostclient.core.module.ModuleInfo;
import dev.frostclient.core.setting.BooleanSetting;

/** Shows mouse clicks per second over the last second. */
public final class CpsModule extends HudModule {
	public static final String ID = "cps";

	private final ClickTracker clicks;
	private final LongSupplier clock;
	private final BooleanSetting showRight;
	private int shownLeft = -1;
	private int shownRight = -1;
	private boolean shownWithRight;
	private String text = "";

	@SuppressWarnings("this-escape") // settings are declared in the constructor by design
	public CpsModule(ClickTracker clicks, LongSupplier nanoClock) {
		super(ModuleInfo.of(ID, "CPS Counter", "Shows mouse clicks per second.", ModuleCategory.HUD, false), 2, 16);
		this.clicks = clicks;
		this.clock = nanoClock;
		this.showRight = add(new BooleanSetting("show_right", "Show right clicks",
				"Also show right-click CPS, as 'left | right'.", true));
	}

	@Override
	protected void render(HudCanvas canvas) {
		long now = clock.getAsLong();
		int l = clicks.cps(ClickTracker.LEFT, now);
		int r = clicks.cps(ClickTracker.RIGHT, now);
		boolean withRight = showRight.value();
		if (l != shownLeft || r != shownRight || withRight != shownWithRight) {
			shownLeft = l;
			shownRight = r;
			shownWithRight = withRight;
			text = withRight ? l + " | " + r + " CPS" : l + " CPS";
		}
		drawLabel(canvas, text);
	}

	public String text() {
		return text;
	}
}
