package dev.frostclient.core.setting;

import java.util.Locale;

import com.google.gson.JsonElement;
import com.google.gson.JsonPrimitive;

/** On/off option. */
public final class BooleanSetting extends Setting<Boolean> {
	public BooleanSetting(String id, String name, String description, boolean defaultValue) {
		super(id, name, description, defaultValue);
		checkDefault();
	}

	public boolean value() {
		return get();
	}

	@Override
	public String validate(Boolean candidate) {
		return null;
	}

	@Override
	public JsonElement toJson() {
		return new JsonPrimitive(get());
	}

	@Override
	protected Boolean parse(JsonElement json) {
		if (json.isJsonPrimitive() && json.getAsJsonPrimitive().isBoolean()) {
			return json.getAsBoolean();
		}
		throw new IllegalArgumentException("expected true or false");
	}

	@Override
	public Boolean parseText(String text) {
		return switch (text.trim().toLowerCase(Locale.ROOT)) {
			case "true", "on", "yes", "1" -> true;
			case "false", "off", "no", "0" -> false;
			default -> throw new IllegalArgumentException("expected true or false, got '" + text + "'");
		};
	}
}
