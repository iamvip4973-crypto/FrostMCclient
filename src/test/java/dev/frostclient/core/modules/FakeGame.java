package dev.frostclient.core.modules;

import java.util.Arrays;
import java.util.EnumSet;
import java.util.Set;

/** Scriptable {@link GameView} for tests. */
final class FakeGame implements GameView {
	/** First letter of each control, made once so that labels do not allocate (like the real view). */
	private static final String[] LABELS = Arrays.stream(Control.values())
			.map(c -> c.name().substring(0, 1)).toArray(String[]::new);

	int fps = 60;
	boolean inWorld = true;
	boolean reduced;
	double x = 1.25;
	double y = 64;
	double z = -3.75;
	float yaw;
	final Set<Control> down = EnumSet.noneOf(Control.class);

	@Override
	public int fps() {
		return fps;
	}

	@Override
	public boolean inWorld() {
		return inWorld;
	}

	@Override
	public double playerX() {
		return x;
	}

	@Override
	public double playerY() {
		return y;
	}

	@Override
	public double playerZ() {
		return z;
	}

	@Override
	public float playerYaw() {
		return yaw;
	}

	@Override
	public boolean reducedDebugInfo() {
		return reduced;
	}

	@Override
	public boolean isDown(Control control) {
		return down.contains(control);
	}

	@Override
	public String label(Control control) {
		return LABELS[control.ordinal()];
	}
}
