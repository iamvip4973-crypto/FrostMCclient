package dev.frostclient.client;

import dev.frostclient.core.setting.Keybind;

/**
 * Static entry points for the input mixins, kept tiny so mixin code stays trivial.
 * Frost only observes input here; it never cancels it.
 */
public final class FrostInputHooks {
	private FrostInputHooks() {
	}

	public static void onKey(int key, int action) {
		FrostRuntime runtime = FrostRuntime.get();
		if (runtime != null) {
			runtime.onInput(Keybind.Type.KEYBOARD, key, action);
		}
	}

	public static void onMouseButton(int button, int action) {
		FrostRuntime runtime = FrostRuntime.get();
		if (runtime != null) {
			runtime.onInput(Keybind.Type.MOUSE, button, action);
		}
	}
}
