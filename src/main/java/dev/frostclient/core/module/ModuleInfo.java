package dev.frostclient.core.module;

import java.util.Objects;
import java.util.Set;
import java.util.regex.Pattern;

/**
 * Static description of a module.
 *
 * @param id               unique, stable identifier used in config files and commands
 *                         ({@code [a-z][a-z0-9_]*}); never rename once released
 * @param name             display name
 * @param description      one sentence for the future settings UI
 * @param category         grouping
 * @param dependencies     ids of modules that must be enabled while this one is
 * @param enabledByDefault initial state in a new profile
 */
public record ModuleInfo(String id, String name, String description, ModuleCategory category,
		Set<String> dependencies, boolean enabledByDefault) {
	private static final Pattern ID = Pattern.compile("[a-z][a-z0-9_]{0,47}");

	public ModuleInfo {
		if (id == null || !ID.matcher(id).matches()) {
			throw new IllegalArgumentException("module id must match " + ID.pattern() + ": " + id);
		}
		Objects.requireNonNull(name, "name");
		Objects.requireNonNull(description, "description");
		Objects.requireNonNull(category, "category");
		dependencies = Set.copyOf(dependencies);
		if (dependencies.contains(id)) {
			throw new IllegalArgumentException("module '" + id + "' depends on itself");
		}
	}

	public static ModuleInfo of(String id, String name, String description, ModuleCategory category,
			boolean enabledByDefault) {
		return new ModuleInfo(id, name, description, category, Set.of(), enabledByDefault);
	}
}
