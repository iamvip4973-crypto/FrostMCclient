package dev.frostclient.core.keybind;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.function.Supplier;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import dev.frostclient.core.event.InputEvent;
import dev.frostclient.core.event.Subscription;
import dev.frostclient.core.module.Module;
import dev.frostclient.core.module.ModuleManager;
import dev.frostclient.core.setting.Keybind;
import dev.frostclient.core.setting.KeybindSetting;
import dev.frostclient.core.setting.Setting;

/**
 * Runs module toggle keys and reports keybind conflicts.
 *
 * <p>Frost keeps its own keybinds (persisted per profile) instead of registering a vanilla
 * {@code KeyMapping} per module: vanilla stores key mappings globally in {@code options.txt},
 * which cannot follow Frost profiles, and the set of mappings is fixed at startup (ADR-0012).
 * Frost only <em>observes</em> input; it never consumes or cancels a key, so vanilla and
 * other mods keep working even when a key is shared. Shared keys are reported as conflicts.
 *
 * <p>Toggle keys fire on key press only (not repeat), and only while no screen is open, so
 * typing in chat or a sign never toggles modules.
 */
public final class KeybindManager {
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/Keybinds");

	private final ModuleManager modules;
	private final Supplier<Map<Keybind, List<String>>> externalBindings;
	private Subscription subscription;

	/**
	 * @param externalBindings keys used by Minecraft and other mods (name list per key), for
	 *                         conflict reports; queried only when conflicts are requested
	 */
	public KeybindManager(ModuleManager modules, Supplier<Map<Keybind, List<String>>> externalBindings) {
		this.modules = Objects.requireNonNull(modules, "modules");
		this.externalBindings = Objects.requireNonNull(externalBindings, "externalBindings");
	}

	/** Starts listening to {@link InputEvent}s on the module bus. Idempotent. */
	public void install() {
		if (subscription == null || !subscription.isActive()) {
			subscription = modules.bus().subscribe(InputEvent.class, this, 0, this::onInput);
		}
	}

	public void uninstall() {
		if (subscription != null) {
			subscription.unsubscribe();
			subscription = null;
		}
	}

	/** Handles one input event; public for tests. */
	public void onInput(InputEvent event) {
		if (event.action() != InputEvent.PRESS || event.screenOpen()) {
			return;
		}
		// Collect first: toggling may enable/disable dependencies while we iterate.
		List<Module> matched = null;
		for (Module m : modules.all()) {
			if (event.matches(m.toggleKey().value())) {
				if (matched == null) {
					matched = new ArrayList<>(2);
				}
				matched.add(m);
			}
		}
		if (matched == null) {
			return;
		}
		for (Module m : matched) {
			boolean on = modules.toggle(m.id());
			LOGGER.debug("Toggled module '{}' by key {} -> {}", m.id(), event.code(), on ? "on" : "off");
		}
	}

	/** Every bound Frost keybind setting with its owner name, in module order. */
	public Map<String, KeybindSetting> frostBindings() {
		Map<String, KeybindSetting> result = new LinkedHashMap<>();
		for (Module m : modules.all()) {
			for (Setting<?> s : m.settings()) {
				if (s instanceof KeybindSetting k && k.value().isBound()) {
					result.put(m.id() + "/" + k.id(), k);
				}
			}
		}
		return result;
	}

	/** All keys used by more than one action, among Frost and the external bindings. */
	public List<KeybindConflict> conflicts() {
		Map<Keybind, List<String>> byKey = new LinkedHashMap<>();
		frostBindings().forEach((owner, setting) -> byKey.computeIfAbsent(setting.value(), k -> new ArrayList<>()).add(owner));
		externalBindings.get().forEach((key, names) -> {
			if (key.isBound()) {
				byKey.computeIfAbsent(key, k -> new ArrayList<>()).addAll(names);
			}
		});
		List<KeybindConflict> conflicts = new ArrayList<>();
		byKey.forEach((key, owners) -> {
			if (owners.size() > 1) {
				conflicts.add(new KeybindConflict(key, owners));
			}
		});
		return conflicts;
	}

	/** Actions other than {@code self} that already use {@code key}; for warnings when binding. */
	public List<String> usersOf(Keybind key, KeybindSetting self) {
		List<String> users = new ArrayList<>();
		if (!key.isBound()) {
			return users;
		}
		frostBindings().forEach((owner, setting) -> {
			if (setting != self && setting.value().equals(key)) {
				users.add(owner);
			}
		});
		List<String> external = externalBindings.get().get(key);
		if (external != null) {
			users.addAll(external);
		}
		return users;
	}
}
