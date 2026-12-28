package dev.frostclient.core.setting;

import java.util.List;
import java.util.Locale;

import com.google.gson.JsonElement;
import com.google.gson.JsonPrimitive;

/** One constant of an enum. Persisted by lower-case constant name. */
public final class EnumSetting<E extends Enum<E>> extends Setting<E> {
	private final Class<E> type;

	public EnumSetting(String id, String name, String description, Class<E> type, E defaultValue) {
		super(id, name, description, defaultValue);
		this.type = type;
		checkDefault();
	}

	public E value() {
		return get();
	}

	public List<E> options() {
		return List.of(type.getEnumConstants());
	}

	@Override
	public String validate(E candidate) {
		return type.isInstance(candidate) ? null : "not a " + type.getSimpleName();
	}

	@Override
	public JsonElement toJson() {
		return new JsonPrimitive(get().name().toLowerCase(Locale.ROOT));
	}

	@Override
	protected E parse(JsonElement json) {
		if (!json.isJsonPrimitive() || !json.getAsJsonPrimitive().isString()) {
			throw new IllegalArgumentException("expected a string");
		}
		return parseText(json.getAsString());
	}

	@Override
	public E parseText(String text) {
		String wanted = text.trim();
		for (E constant : type.getEnumConstants()) {
			if (constant.name().equalsIgnoreCase(wanted)) {
				return constant;
			}
		}
		throw new IllegalArgumentException("'" + text + "' is not one of " + options());
	}

	@Override
	public String format() {
		return get().name().toLowerCase(Locale.ROOT);
	}
}
