package dev.frostclient.core.setting;

import java.util.List;
import java.util.Objects;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.regex.Pattern;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import com.google.gson.JsonElement;

/**
 * One typed, validated, persisted option of a module.
 *
 * <p>The settings API knows nothing about any UI. A future settings screen reads
 * {@link #id()}, {@link #name()}, {@link #description()} and the type-specific bounds, and
 * writes through {@link #set(Object)}, which validates.
 *
 * <p>Values are owned by the client thread. Listeners run synchronously after a change and
 * only when the value actually changed.
 */
public abstract sealed class Setting<T> permits BooleanSetting, IntSetting, DoubleSetting, EnumSetting,
		StringSetting, ColorSetting, KeybindSetting {
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/Settings");
	private static final Pattern ID = Pattern.compile("[a-z][a-z0-9_]{0,47}");

	private final String id;
	private final String name;
	private final String description;
	private final T defaultValue;
	private final List<SettingListener<T>> listeners = new CopyOnWriteArrayList<>();
	private T value;

	protected Setting(String id, String name, String description, T defaultValue) {
		if (id == null || !ID.matcher(id).matches()) {
			throw new IllegalArgumentException("setting id must match " + ID.pattern() + ": " + id);
		}
		this.id = id;
		this.name = Objects.requireNonNull(name, "name");
		this.description = Objects.requireNonNull(description, "description");
		this.defaultValue = Objects.requireNonNull(defaultValue, "defaultValue");
		this.value = defaultValue;
	}

	/** Subclasses call this at the end of their constructor once their bounds are set. */
	protected final void checkDefault() {
		String problem = validate(defaultValue);
		if (problem != null) {
			throw new IllegalArgumentException("default of setting '" + id + "' is invalid: " + problem);
		}
	}

	public final String id() {
		return id;
	}

	public final String name() {
		return name;
	}

	public final String description() {
		return description;
	}

	public final T defaultValue() {
		return defaultValue;
	}

	public final T get() {
		return value;
	}

	/** Returns {@code null} if {@code candidate} is acceptable, otherwise why it is not. */
	public abstract String validate(T candidate);

	public final boolean isValid(T candidate) {
		return candidate != null && validate(candidate) == null;
	}

	/**
	 * Sets a new value.
	 *
	 * @return {@code true} if the value changed
	 * @throws IllegalArgumentException if the value is invalid; the current value is kept
	 */
	public final boolean set(T newValue) {
		Objects.requireNonNull(newValue, "value");
		String problem = validate(newValue);
		if (problem != null) {
			throw new IllegalArgumentException("invalid value for setting '" + id + "': " + problem);
		}
		T old = value;
		if (old.equals(newValue)) {
			return false;
		}
		value = newValue;
		for (SettingListener<T> listener : listeners) {
			try {
				listener.onChanged(this, old, newValue);
			} catch (RuntimeException e) {
				// A faulty listener must not leave other listeners (such as the config's dirty
				// tracking) un-notified or make the caller think the value was rejected.
				LOGGER.error("Listener of setting '{}' failed", id, e);
			}
		}
		return true;
	}

	/** Restores the default value. Returns {@code true} if the value changed. */
	public final boolean reset() {
		return set(defaultValue);
	}

	public final boolean isDefault() {
		return value.equals(defaultValue);
	}

	public final void addListener(SettingListener<T> listener) {
		listeners.add(Objects.requireNonNull(listener, "listener"));
	}

	public final void removeListener(SettingListener<T> listener) {
		listeners.remove(listener);
	}

	/** JSON form of the current value. */
	public abstract JsonElement toJson();

	/**
	 * Parses a JSON value without applying it.
	 *
	 * @throws IllegalArgumentException if the JSON has the wrong shape
	 */
	protected abstract T parse(JsonElement json);

	/**
	 * Applies a persisted value. Malformed or invalid input leaves the setting at its default
	 * and returns the reason, so the config loader can log it; it never throws.
	 *
	 * @return {@code null} on success, otherwise a description of the problem
	 */
	public final String loadJson(JsonElement json) {
		T parsed;
		try {
			parsed = parse(json);
		} catch (RuntimeException e) {
			reset();
			return "unreadable value " + json + " (" + e.getMessage() + ")";
		}
		String problem = parsed == null ? "missing value" : validate(parsed);
		if (problem != null) {
			reset();
			return problem;
		}
		set(parsed);
		return null;
	}

	/** Text form used by commands and diagnostics. */
	public String format() {
		return String.valueOf(value);
	}

	/**
	 * Parses user-typed text (for example from a command) into a value.
	 *
	 * @throws IllegalArgumentException if the text cannot be parsed
	 */
	public abstract T parseText(String text);
}
