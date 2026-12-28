package dev.frostclient.core.setting;

import java.util.Locale;
import java.util.Objects;

/**
 * A keyboard key or mouse button, stored by its GLFW code.
 *
 * <p>Serialized as {@code keyboard:<code>} or {@code mouse:<button>}, or {@code none}. GLFW
 * codes are stable across platforms and versions; human-readable names are produced by
 * the client layer from Minecraft's own key names.
 */
public record Keybind(Type type, int code) {
	/** No key. */
	public static final Keybind NONE = new Keybind(Type.KEYBOARD, -1);

	public enum Type {
		KEYBOARD,
		MOUSE
	}

	public Keybind {
		Objects.requireNonNull(type, "type");
		if (code < -1) {
			throw new IllegalArgumentException("invalid key code " + code);
		}
		if (code == -1) {
			type = Type.KEYBOARD;
		}
	}

	public static Keybind key(int glfwKey) {
		return new Keybind(Type.KEYBOARD, glfwKey);
	}

	public static Keybind mouse(int glfwButton) {
		return new Keybind(Type.MOUSE, glfwButton);
	}

	public boolean isBound() {
		return code >= 0;
	}

	public String serialize() {
		return isBound() ? type.name().toLowerCase(Locale.ROOT) + ":" + code : "none";
	}

	/** Parses {@link #serialize()} output. Throws {@link IllegalArgumentException} if malformed. */
	public static Keybind parse(String text) {
		Objects.requireNonNull(text, "text");
		String s = text.trim().toLowerCase(Locale.ROOT);
		if (s.equals("none") || s.isEmpty()) {
			return NONE;
		}
		int colon = s.indexOf(':');
		if (colon <= 0) {
			throw new IllegalArgumentException("malformed keybind '" + text + "'");
		}
		Type type = switch (s.substring(0, colon)) {
			case "keyboard" -> Type.KEYBOARD;
			case "mouse" -> Type.MOUSE;
			default -> throw new IllegalArgumentException("unknown keybind type in '" + text + "'");
		};
		int code;
		try {
			code = Integer.parseInt(s.substring(colon + 1));
		} catch (NumberFormatException e) {
			throw new IllegalArgumentException("malformed keybind '" + text + "'", e);
		}
		if (code < 0) {
			throw new IllegalArgumentException("negative key code in '" + text + "'");
		}
		return new Keybind(type, code);
	}

	@Override
	public String toString() {
		return serialize();
	}
}
