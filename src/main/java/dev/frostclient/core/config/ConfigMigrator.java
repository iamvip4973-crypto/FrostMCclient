package dev.frostclient.core.config;

import java.util.List;
import java.util.Objects;
import java.util.function.UnaryOperator;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;

/**
 * Upgrades config JSON from older schema versions, one step at a time.
 *
 * <p>Every Frost config file carries {@code "schema": <int>}. When the format changes,
 * bump {@link #CURRENT} and add a {@link Step} from the previous version; never edit an
 * existing step. Files from a <em>newer</em> Frost are loaded best-effort and backed up
 * before Frost first writes them (see {@code ProfileManager}), so a downgrade cannot destroy
 * them.
 */
public final class ConfigMigrator {
	/** Schema version this build writes. */
	public static final int CURRENT = 1;
	public static final String SCHEMA_KEY = "schema";

	/**
	 * Converts a document from version {@code from} to {@code from + 1}.
	 */
	public record Step(int from, UnaryOperator<JsonObject> apply) {
		public Step {
			Objects.requireNonNull(apply, "apply");
		}
	}

	/**
	 * @param json        upgraded document (the input object, modified in place)
	 * @param fromVersion version found in the file
	 * @param newer       the file was written by a newer Frost than this one
	 * @param migrated    at least one migration step ran
	 */
	public record Result(JsonObject json, int fromVersion, boolean newer, boolean migrated) {
	}

	/** No migrations exist yet: schema 1 is the first released format. */
	public static final ConfigMigrator DEFAULT = new ConfigMigrator(CURRENT, List.of());

	private final int current;
	private final List<Step> steps;

	/** Visible for tests, which exercise the mechanism with their own steps. */
	public ConfigMigrator(int current, List<Step> steps) {
		this.current = current;
		this.steps = List.copyOf(steps);
	}

	public int current() {
		return current;
	}

	public static int versionOf(JsonObject json) {
		JsonElement v = json.get(SCHEMA_KEY);
		if (v != null && v.isJsonPrimitive() && v.getAsJsonPrimitive().isNumber()) {
			return v.getAsInt();
		}
		// No schema field: treat as the first format rather than rejecting the user's file.
		return 1;
	}

	public Result migrate(JsonObject json) {
		int version = versionOf(json);
		int found = version;
		if (version > current) {
			return new Result(json, found, true, false);
		}
		while (version < current) {
			Step step = null;
			for (Step s : steps) {
				if (s.from() == version) {
					step = s;
					break;
				}
			}
			if (step == null) {
				throw new IllegalStateException("no config migration from schema " + version);
			}
			json = step.apply().apply(json);
			version++;
			json.addProperty(SCHEMA_KEY, version);
		}
		json.addProperty(SCHEMA_KEY, current);
		return new Result(json, found, false, found < current);
	}
}
