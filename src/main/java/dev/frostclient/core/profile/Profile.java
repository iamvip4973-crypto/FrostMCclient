package dev.frostclient.core.profile;

import com.google.gson.JsonObject;

/**
 * One named set of module states, settings and keybinds, stored in
 * {@code profiles/<id>.json}. The id is fixed at creation (renaming changes only the name),
 * so files never move.
 */
public final class Profile {
	private final String id;
	private String name;
	/** Raw document; unknown entries (from removed or newer modules) are preserved. */
	JsonObject data;
	/**
	 * Schema of the file on disk when it was loaded, if it differs from the schema this build
	 * writes (a newer Frost, or an older format that was migrated); 0 otherwise. Such a file
	 * is copied to {@code <file>.schema-<n>.bak} before Frost first overwrites it.
	 */
	int originalSchema;
	/** Exact text last read from or written to disk, to skip writes that change nothing. */
	String lastWritten;

	Profile(String id, String name, JsonObject data) {
		this.id = id;
		this.name = name;
		this.data = data;
	}

	public String id() {
		return id;
	}

	public String name() {
		return name;
	}

	void setName(String name) {
		this.name = name;
		data.addProperty("name", name);
	}

	@Override
	public String toString() {
		return name + " (" + id + ")";
	}
}
