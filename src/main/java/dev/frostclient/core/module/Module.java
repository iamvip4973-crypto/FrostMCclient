package dev.frostclient.core.module;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

import dev.frostclient.core.setting.Keybind;
import dev.frostclient.core.setting.KeybindSetting;
import dev.frostclient.core.setting.Setting;

/**
 * Base class of every Frost feature.
 *
 * <p>A module declares its settings in its constructor with {@link #add(Setting)}, does its
 * work in {@link #onEnable(ModuleContext)} by subscribing to events through the context, and
 * undoes anything the context does not track in {@link #onDisable()}. It must not touch
 * Minecraft directly in the {@code core} source set; it receives what it needs (for example a
 * {@link dev.frostclient.core.modules.GameView}) through its constructor, which keeps it unit
 * testable.
 *
 * <p>Every module gets a {@code toggle_key} keybind setting, unbound unless the module says
 * otherwise.
 */
public abstract class Module {
	public static final String TOGGLE_KEY = "toggle_key";

	private final ModuleInfo info;
	private final Map<String, Setting<?>> settings = new LinkedHashMap<>();
	private final KeybindSetting toggleKey;

	ModuleState state = ModuleState.DISABLED;
	/** The user's preference, persisted in the profile. Failures do not change it. */
	boolean wanted;

	protected Module(ModuleInfo info) {
		this(info, Keybind.NONE);
	}

	@SuppressWarnings("this-escape") // settings are declared in the constructor by design
	protected Module(ModuleInfo info, Keybind defaultToggleKey) {
		this.info = Objects.requireNonNull(info, "info");
		this.wanted = info.enabledByDefault();
		this.toggleKey = add(new KeybindSetting(TOGGLE_KEY, "Toggle key",
				"Key that turns " + info.name() + " on and off while no screen is open.", defaultToggleKey));
	}

	/** Declares a setting. Call from the constructor only. */
	protected final <S extends Setting<?>> S add(S setting) {
		if (settings.putIfAbsent(setting.id(), setting) != null) {
			throw new IllegalArgumentException("module '" + info.id() + "' already has a setting '" + setting.id() + "'");
		}
		return setting;
	}

	/** Called on the client thread when the module turns on. Throwing marks it failed. */
	protected void onEnable(ModuleContext context) throws Exception {
	}

	/**
	 * Called on the client thread when the module turns off, after its event subscriptions
	 * were removed and before its registered resources are closed. Also called after a
	 * failure, so it must tolerate a partially enabled state.
	 */
	protected void onDisable() throws Exception {
	}

	public final ModuleInfo info() {
		return info;
	}

	public final String id() {
		return info.id();
	}

	public final ModuleState state() {
		return state;
	}

	public final boolean isEnabled() {
		return state == ModuleState.ENABLED;
	}

	/** Whether the active profile wants this module on. */
	public final boolean isWanted() {
		return wanted;
	}

	public final KeybindSetting toggleKey() {
		return toggleKey;
	}

	/** Settings in declaration order. */
	public final List<Setting<?>> settings() {
		return Collections.unmodifiableList(new ArrayList<>(settings.values()));
	}

	public final Setting<?> setting(String id) {
		return settings.get(id);
	}

	@Override
	public String toString() {
		return info.id() + "[" + state + "]";
	}
}
