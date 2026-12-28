package dev.frostclient.core.keybind;

import java.util.List;

import dev.frostclient.core.setting.Keybind;

/**
 * Two or more actions bound to the same key.
 *
 * @param key    the shared key
 * @param owners readable names of the actions, Frost ones as {@code module/setting},
 *               Minecraft ones by their key mapping name
 */
public record KeybindConflict(Keybind key, List<String> owners) {
	public KeybindConflict {
		owners = List.copyOf(owners);
	}
}
