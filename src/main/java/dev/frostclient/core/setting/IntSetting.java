package dev.frostclient.core.setting;

import com.google.gson.JsonElement;
import com.google.gson.JsonPrimitive;

/** Whole number with inclusive bounds. */
public final class IntSetting extends Setting<Integer> {
	private final int min;
	private final int max;

	public IntSetting(String id, String name, String description, int defaultValue, int min, int max) {
		super(id, name, description, defaultValue);
		if (min > max) {
			throw new IllegalArgumentException("min > max for setting '" + id + "'");
		}
		this.min = min;
		this.max = max;
		checkDefault();
	}

	public int value() {
		return get();
	}

	public int min() {
		return min;
	}

	public int max() {
		return max;
	}

	@Override
	public String validate(Integer candidate) {
		if (candidate < min || candidate > max) {
			return candidate + " is outside " + min + ".." + max;
		}
		return null;
	}

	@Override
	public JsonElement toJson() {
		return new JsonPrimitive(get());
	}

	@Override
	protected Integer parse(JsonElement json) {
		if (!json.isJsonPrimitive() || !json.getAsJsonPrimitive().isNumber()) {
			throw new IllegalArgumentException("expected a number");
		}
		double d = json.getAsDouble();
		if (d != Math.rint(d) || d < Integer.MIN_VALUE || d > Integer.MAX_VALUE) {
			throw new IllegalArgumentException("expected a whole number");
		}
		return (int) d;
	}

	@Override
	public Integer parseText(String text) {
		try {
			return Integer.parseInt(text.trim());
		} catch (NumberFormatException e) {
			throw new IllegalArgumentException("expected a whole number, got '" + text + "'", e);
		}
	}
}
