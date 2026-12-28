package dev.frostclient.core.setting;

import com.google.gson.JsonElement;
import com.google.gson.JsonPrimitive;

/**
 * A key or mouse button. Conflicts are allowed here (like vanilla's controls screen) and
 * reported by {@link dev.frostclient.core.keybind.KeybindManager#conflicts()}, because
 * rejecting them would make rebinding two keys onto each other impossible step by step.
 */
public final class KeybindSetting extends Setting<Keybind> {
	public KeybindSetting(String id, String name, String description, Keybind defaultValue) {
		super(id, name, description, defaultValue);
		checkDefault();
	}

	public Keybind value() {
		return get();
	}

	@Override
	public String validate(Keybind candidate) {
		return null;
	}

	@Override
	public JsonElement toJson() {
		return new JsonPrimitive(get().serialize());
	}

	@Override
	protected Keybind parse(JsonElement json) {
		if (!json.isJsonPrimitive() || !json.getAsJsonPrimitive().isString()) {
			throw new IllegalArgumentException("expected a string like keyboard:71");
		}
		return Keybind.parse(json.getAsString());
	}

	@Override
	public Keybind parseText(String text) {
		return Keybind.parse(text);
	}
}
