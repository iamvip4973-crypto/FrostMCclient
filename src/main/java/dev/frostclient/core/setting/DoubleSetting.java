package dev.frostclient.core.setting;

import com.google.gson.JsonElement;
import com.google.gson.JsonPrimitive;

/** Finite floating-point number with inclusive bounds. */
public final class DoubleSetting extends Setting<Double> {
	private final double min;
	private final double max;

	public DoubleSetting(String id, String name, String description, double defaultValue, double min, double max) {
		super(id, name, description, defaultValue);
		if (!Double.isFinite(min) || !Double.isFinite(max) || min > max) {
			throw new IllegalArgumentException("invalid bounds for setting '" + id + "'");
		}
		this.min = min;
		this.max = max;
		checkDefault();
	}

	public double value() {
		return get();
	}

	public double min() {
		return min;
	}

	public double max() {
		return max;
	}

	@Override
	public String validate(Double candidate) {
		if (!Double.isFinite(candidate)) {
			return "value must be a finite number";
		}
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
	protected Double parse(JsonElement json) {
		if (!json.isJsonPrimitive() || !json.getAsJsonPrimitive().isNumber()) {
			throw new IllegalArgumentException("expected a number");
		}
		return json.getAsDouble();
	}

	@Override
	public Double parseText(String text) {
		try {
			return Double.parseDouble(text.trim());
		} catch (NumberFormatException e) {
			throw new IllegalArgumentException("expected a number, got '" + text + "'", e);
		}
	}
}
