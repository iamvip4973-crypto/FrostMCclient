package dev.frostclient.core.setting;

import com.google.gson.JsonElement;
import com.google.gson.JsonPrimitive;

/** Free text with a maximum length. Control characters are rejected. */
public final class StringSetting extends Setting<String> {
	private final int maxLength;

	public StringSetting(String id, String name, String description, String defaultValue, int maxLength) {
		super(id, name, description, defaultValue);
		if (maxLength < 0) {
			throw new IllegalArgumentException("maxLength < 0 for setting '" + id + "'");
		}
		this.maxLength = maxLength;
		checkDefault();
	}

	public String value() {
		return get();
	}

	public int maxLength() {
		return maxLength;
	}

	@Override
	public String validate(String candidate) {
		if (candidate.length() > maxLength) {
			return "longer than " + maxLength + " characters";
		}
		for (int i = 0; i < candidate.length(); i++) {
			if (Character.isISOControl(candidate.charAt(i))) {
				return "contains control characters";
			}
		}
		return null;
	}

	@Override
	public JsonElement toJson() {
		return new JsonPrimitive(get());
	}

	@Override
	protected String parse(JsonElement json) {
		if (!json.isJsonPrimitive() || !json.getAsJsonPrimitive().isString()) {
			throw new IllegalArgumentException("expected a string");
		}
		return json.getAsString();
	}

	@Override
	public String parseText(String text) {
		return text;
	}
}
