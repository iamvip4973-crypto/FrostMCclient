package dev.frostclient.core.event;

import dev.frostclient.core.setting.Keybind;

/**
 * A raw keyboard key or mouse button change, posted before Minecraft handles it.
 * Frost only observes input; it never cancels or alters it.
 *
 * <p>One instance is reused for every post (input arrives on the client thread), so
 * listeners must not keep a reference to it.
 */
public final class InputEvent {
	public static final int RELEASE = 0;
	public static final int PRESS = 1;
	public static final int REPEAT = 2;

	private Keybind.Type type = Keybind.Type.KEYBOARD;
	private int code;
	private int action;
	private boolean screenOpen;
	private long timeNanos;

	/** Refills this instance; used by the input hooks only. */
	public InputEvent set(Keybind.Type type, int code, int action, boolean screenOpen, long timeNanos) {
		this.type = type;
		this.code = code;
		this.action = action;
		this.screenOpen = screenOpen;
		this.timeNanos = timeNanos;
		return this;
	}

	public Keybind.Type type() {
		return type;
	}

	/** GLFW key code for keyboard input, GLFW button index for mouse input. */
	public int code() {
		return code;
	}

	/** {@link #RELEASE}, {@link #PRESS} or {@link #REPEAT}. */
	public int action() {
		return action;
	}

	/** Whether a Minecraft screen (menu, inventory, chat) is open and receives the input. */
	public boolean screenOpen() {
		return screenOpen;
	}

	public long timeNanos() {
		return timeNanos;
	}

	public boolean matches(Keybind bind) {
		return bind.isBound() && bind.type() == type && bind.code() == code;
	}
}
