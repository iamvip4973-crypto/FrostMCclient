package dev.frostclient.core.profile;

import java.io.IOException;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.regex.Pattern;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;

import dev.frostclient.core.config.AtomicFiles;
import dev.frostclient.core.config.ConfigMigrator;
import dev.frostclient.core.config.JsonFiles;
import dev.frostclient.core.module.Module;
import dev.frostclient.core.module.ModuleListener;
import dev.frostclient.core.module.ModuleManager;
import dev.frostclient.core.setting.Setting;

/**
 * Persists module states, settings and keybinds as profiles, and switches between them.
 *
 * <p>Layout under the Frost config directory ({@code .minecraft/config/frostclient}):
 * <pre>
 * frost.json             {"schema":1,"active_profile":"default"}
 * profiles/default.json  {"schema":1,"name":"Default","modules":{"fps":{"enabled":true,"settings":{...}}}}
 * profiles/&lt;id&gt;.json.bak   previous good version, used if the file is corrupt
 * </pre>
 *
 * <p>Rules that protect user data:
 * <ul>
 * <li>Writes are atomic and only happen when the serialized content actually changed.</li>
 * <li>An invalid single value falls back to its default; the rest of the file is kept.</li>
 * <li>Entries for unknown modules or settings are preserved, not dropped.</li>
 * <li>Corrupt files are quarantined, not deleted; the {@code .bak} is used if valid.</li>
 * <li>Files from a newer schema are backed up before the first overwrite.</li>
 * </ul>
 *
 * <p>Must be used on the client thread (it drives the {@link ModuleManager}).
 */
public final class ProfileManager {
	public static final String DEFAULT_ID = "default";
	public static final String DEFAULT_NAME = "Default";
	public static final int MAX_NAME_LENGTH = 32;

	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/Config");
	private static final Pattern ID = Pattern.compile("[a-z0-9][a-z0-9-]{0,39}");
	private static final Pattern NAME = Pattern.compile("[\\p{L}\\p{N} _.\\-]+");
	private static final Pattern WINDOWS_RESERVED = Pattern.compile("con|prn|aux|nul|com[0-9]|lpt[0-9]");
	private static final String INDEX_FILE = "frost.json";
	private static final String ACTIVE_KEY = "active_profile";

	private final Path root;
	private final Path profilesDir;
	private final ModuleManager modules;
	private final ConfigMigrator migrator;
	private final Map<String, Profile> profiles = new LinkedHashMap<>();
	private final List<String> notes = new ArrayList<>();
	private Profile active;
	private String indexWritten;
	private boolean applying;
	private boolean watching;
	private boolean dirty;
	private long lastChangeNanos;

	public ProfileManager(Path root, ModuleManager modules) {
		this(root, modules, ConfigMigrator.DEFAULT);
	}

	public ProfileManager(Path root, ModuleManager modules, ConfigMigrator migrator) {
		this.root = Objects.requireNonNull(root, "root");
		this.profilesDir = root.resolve("profiles");
		this.modules = Objects.requireNonNull(modules, "modules");
		this.migrator = Objects.requireNonNull(migrator, "migrator");
	}

	// ------------------------------------------------------------------ loading

	/**
	 * Reads all profiles and applies the active one to the modules. Call once, after every
	 * module is registered. Never throws for bad files; problems end up in {@link #notes()}.
	 */
	public void load() {
		if (!watching) {
			watchChanges();
			watching = true;
		}
		profiles.clear();
		boolean defaultSeen = false;
		if (Files.isDirectory(profilesDir)) {
			try (DirectoryStream<Path> files = Files.newDirectoryStream(profilesDir, "*.json")) {
				for (Path file : files) {
					String fileName = file.getFileName().toString();
					String id = fileName.substring(0, fileName.length() - ".json".length());
					if (!ID.matcher(id).matches()) {
						note("ignored profile file with invalid name: " + fileName);
						continue;
					}
					defaultSeen |= id.equals(DEFAULT_ID);
					readProfile(id);
				}
			} catch (IOException e) {
				note("could not list " + profilesDir + ": " + e.getMessage());
			}
		}
		// default.json missing (not corrupt): its .bak may still exist.
		if (!defaultSeen) {
			readProfile(DEFAULT_ID);
		}
		if (!profiles.containsKey(DEFAULT_ID)) {
			profiles.put(DEFAULT_ID, newProfile(DEFAULT_ID, DEFAULT_NAME));
		}
		sortProfiles();

		String activeId = DEFAULT_ID;
		JsonFiles.ReadResult index = JsonFiles.read(root.resolve(INDEX_FILE));
		index.notes().forEach(this::note);
		if (index.json() != null) {
			JsonElement a = index.json().get(ACTIVE_KEY);
			if (a != null && a.isJsonPrimitive() && profiles.containsKey(a.getAsString())) {
				activeId = a.getAsString();
			} else if (a != null) {
				note("active profile " + a + " not found; using " + DEFAULT_NAME);
			}
			if (index.status() == JsonFiles.Status.LOADED) {
				indexWritten = JsonFiles.toJson(index.json());
			}
		}
		active = profiles.get(activeId);
		apply(active);
		saveNow();
	}

	private void readProfile(String id) {
		Path file = profileFile(id);
		JsonFiles.ReadResult read = JsonFiles.read(file);
		read.notes().forEach(this::note);
		if (read.json() == null) {
			return;
		}
		JsonObject json = read.json();
		ConfigMigrator.Result migrated;
		try {
			migrated = migrator.migrate(json);
		} catch (RuntimeException e) {
			note("profile " + id + " could not be migrated (" + e.getMessage() + "); using defaults");
			quarantine(file);
			return;
		}
		JsonElement nameEl = json.get("name");
		String name = nameEl != null && nameEl.isJsonPrimitive() ? nameEl.getAsString().trim() : "";
		if (!isValidName(name) || nameTaken(name, null)) {
			name = id.equals(DEFAULT_ID) ? DEFAULT_NAME : uniqueName(id);
		}
		if (!json.has("modules") || !json.get("modules").isJsonObject()) {
			json.add("modules", new JsonObject());
		}
		Profile profile = new Profile(id, name, json);
		if (migrated.newer()) {
			profile.originalSchema = migrated.fromVersion();
			note("profile " + id + " was written by a newer Frost (schema " + migrated.fromVersion()
					+ "); loaded best-effort, a backup is made before it is overwritten");
		} else if (migrated.migrated()) {
			profile.originalSchema = migrated.fromVersion();
			note("profile " + id + " migrated from schema " + migrated.fromVersion() + " to " + migrator.current()
					+ "; the original is kept as a backup when it is first saved");
		} else if (read.status() == JsonFiles.Status.LOADED) {
			profile.lastWritten = JsonFiles.toJson(json);
		}
		profile.data.addProperty("name", name);
		profiles.put(id, profile);
	}

	private void quarantine(Path file) {
		try {
			Files.move(file, file.resolveSibling(file.getFileName() + ".unsupported-" + System.currentTimeMillis()),
					StandardCopyOption.REPLACE_EXISTING);
		} catch (IOException e) {
			note("could not rename " + file.getFileName() + ": " + e.getMessage());
		}
	}

	/** Pushes a profile's values into the modules, then enables/disables to match. */
	private void apply(Profile profile) {
		applying = true;
		try {
			JsonObject moduleData = profile.data.getAsJsonObject("modules");
			for (Module m : modules.all()) {
				JsonElement entry = moduleData.get(m.id());
				JsonObject obj = entry != null && entry.isJsonObject() ? entry.getAsJsonObject() : null;
				boolean wanted = m.info().enabledByDefault();
				if (obj != null && obj.get("enabled") != null && obj.get("enabled").isJsonPrimitive()
						&& obj.getAsJsonPrimitive("enabled").isBoolean()) {
					wanted = obj.get("enabled").getAsBoolean();
				}
				modules.setWanted(m, wanted);
				JsonElement settingsEl = obj == null ? null : obj.get("settings");
				JsonObject settings = settingsEl != null && settingsEl.isJsonObject() ? settingsEl.getAsJsonObject() : null;
				for (Setting<?> s : m.settings()) {
					JsonElement value = settings == null ? null : settings.get(s.id());
					if (value == null) {
						s.reset();
						continue;
					}
					String problem = s.loadJson(value);
					if (problem != null) {
						note("profile " + profile.id() + ": " + m.id() + "/" + s.id() + " reset to default: " + problem);
					}
				}
			}
		} finally {
			applying = false;
		}
		modules.sync();
	}

	/** Writes the current module values into the active profile's document. */
	private void capture() {
		JsonObject moduleData = active.data.getAsJsonObject("modules");
		for (Module m : modules.all()) {
			JsonElement existing = moduleData.get(m.id());
			JsonObject obj = existing != null && existing.isJsonObject() ? existing.getAsJsonObject() : new JsonObject();
			obj.addProperty("enabled", m.isWanted());
			JsonElement existingSettings = obj.get("settings");
			JsonObject settings = existingSettings != null && existingSettings.isJsonObject()
					? existingSettings.getAsJsonObject() : new JsonObject();
			for (Setting<?> s : m.settings()) {
				settings.add(s.id(), s.toJson());
			}
			obj.add("settings", settings);
			moduleData.add(m.id(), obj);
		}
	}

	private void watchChanges() {
		modules.addListener(new ModuleListener() {
			@Override
			public void onWantedChanged(Module module, boolean wanted) {
				markDirty();
			}
		});
		for (Module m : modules.all()) {
			for (Setting<?> s : m.settings()) {
				s.addListener((setting, old, now) -> markDirty());
			}
		}
	}

	// ------------------------------------------------------------------ saving

	private void markDirty() {
		if (!applying) {
			dirty = true;
			lastChangeNanos = System.nanoTime();
		}
	}

	public boolean isDirty() {
		return dirty;
	}

	/**
	 * Saves if something changed and nothing else changed for {@code quietNanos}, so dragging
	 * a slider does not write the file every frame. Call from the client tick.
	 */
	public void saveIfIdle(long nowNanos, long quietNanos) {
		if (dirty && nowNanos - lastChangeNanos >= quietNanos) {
			saveNow();
		}
	}

	/** Captures and writes the active profile and the index if their content changed. */
	public boolean saveNow() {
		if (active == null) {
			return false;
		}
		capture();
		boolean ok = write(active);
		ok &= writeIndex();
		if (ok) {
			dirty = false;
		}
		return ok;
	}

	private boolean write(Profile profile) {
		profile.data.addProperty(ConfigMigrator.SCHEMA_KEY, migrator.current());
		profile.data.addProperty("name", profile.name());
		String content = JsonFiles.toJson(orderedProfileJson(profile.data));
		if (content.equals(profile.lastWritten)) {
			return true;
		}
		Path file = profileFile(profile.id());
		try {
			if (profile.originalSchema > 0 && Files.isRegularFile(file)) {
				Path keep = file.resolveSibling(file.getFileName() + ".schema-" + profile.originalSchema + ".bak");
				if (!Files.exists(keep)) {
					Files.copy(file, keep);
					note("kept schema-" + profile.originalSchema + " " + file.getFileName() + " as " + keep.getFileName());
				}
			}
			// Back up the old file only if it was valid when we last saw it.
			AtomicFiles.write(file, content, profile.lastWritten != null);
			profile.lastWritten = content;
			profile.originalSchema = 0;
			return true;
		} catch (IOException e) {
			LOGGER.error("Could not save profile {} to {}", profile.id(), file, e);
			return false;
		}
	}

	/** Puts schema and name first so files read naturally. */
	private static JsonObject orderedProfileJson(JsonObject data) {
		JsonObject ordered = new JsonObject();
		ordered.add(ConfigMigrator.SCHEMA_KEY, data.get(ConfigMigrator.SCHEMA_KEY));
		ordered.add("name", data.get("name"));
		for (Map.Entry<String, JsonElement> e : data.entrySet()) {
			if (!ordered.has(e.getKey())) {
				ordered.add(e.getKey(), e.getValue());
			}
		}
		return ordered;
	}

	private boolean writeIndex() {
		JsonObject index = new JsonObject();
		index.addProperty(ConfigMigrator.SCHEMA_KEY, migrator.current());
		index.addProperty(ACTIVE_KEY, active.id());
		String content = JsonFiles.toJson(index);
		if (content.equals(indexWritten)) {
			return true;
		}
		try {
			AtomicFiles.write(root.resolve(INDEX_FILE), content, indexWritten != null);
			indexWritten = content;
			return true;
		} catch (IOException e) {
			LOGGER.error("Could not save {}", root.resolve(INDEX_FILE), e);
			return false;
		}
	}

	// ------------------------------------------------------------------ profile operations

	public Profile active() {
		return active;
	}

	/** Profiles, default first, then by name. */
	public List<Profile> list() {
		return Collections.unmodifiableList(new ArrayList<>(profiles.values()));
	}

	/** Finds a profile by id or by name (case-insensitive). */
	public Profile find(String idOrName) {
		Profile byId = profiles.get(idOrName);
		if (byId != null) {
			return byId;
		}
		for (Profile p : profiles.values()) {
			if (p.name().equalsIgnoreCase(idOrName.trim())) {
				return p;
			}
		}
		return null;
	}

	/** Creates a profile with default settings. Does not switch to it. */
	public Profile create(String name) {
		String clean = checkNewName(name, null);
		Profile p = newProfile(uniqueId(clean), clean);
		saveNew(p);
		return p;
	}

	/** Copies {@code source} (including unsaved changes if it is active) under a new name. */
	public Profile duplicate(String sourceIdOrName, String newName) {
		Profile source = require(sourceIdOrName);
		String clean = checkNewName(newName, null);
		if (source == active) {
			capture();
		}
		JsonObject copy = source.data.deepCopy();
		Profile p = new Profile(uniqueId(clean), clean, copy);
		p.setName(clean);
		saveNew(p);
		return p;
	}

	/** Changes a profile's display name. Its id and file stay the same. */
	public void rename(String idOrName, String newName) {
		Profile p = require(idOrName);
		String clean = checkNewName(newName, p);
		p.setName(clean);
		if (p == active) {
			capture();
		}
		if (!write(p)) {
			throw new IllegalStateException("could not save profile " + p.id());
		}
		sortProfiles();
	}

	/**
	 * Deletes a profile and its backup. The default profile cannot be deleted. Deleting the
	 * active profile switches to the default first.
	 */
	public void delete(String idOrName) {
		Profile p = require(idOrName);
		if (p.id().equals(DEFAULT_ID)) {
			throw new IllegalArgumentException("the default profile cannot be deleted");
		}
		if (p == active) {
			switchTo(DEFAULT_ID);
		}
		Path file = profileFile(p.id());
		try {
			Files.deleteIfExists(file);
			Files.deleteIfExists(AtomicFiles.backupOf(file));
		} catch (IOException e) {
			throw new IllegalStateException("could not delete " + file + ": " + e.getMessage(), e);
		}
		profiles.remove(p.id());
	}

	/**
	 * Saves the current profile, then applies {@code idOrName} to all modules and remembers it
	 * as the active profile.
	 */
	public void switchTo(String idOrName) {
		Profile target = require(idOrName);
		if (target == active) {
			return;
		}
		saveNow();
		active = target;
		apply(target);
		saveNow();
		LOGGER.info("Switched to profile {}", target);
	}

	private void saveNew(Profile p) {
		profiles.put(p.id(), p);
		sortProfiles();
		if (!write(p)) {
			profiles.remove(p.id());
			throw new IllegalStateException("could not save profile " + p.id());
		}
	}

	private Profile newProfile(String id, String name) {
		JsonObject data = new JsonObject();
		data.addProperty(ConfigMigrator.SCHEMA_KEY, migrator.current());
		data.addProperty("name", name);
		data.add("modules", new JsonObject());
		return new Profile(id, name, data);
	}

	private Profile require(String idOrName) {
		Profile p = find(idOrName);
		if (p == null) {
			throw new IllegalArgumentException("no profile named '" + idOrName + "'");
		}
		return p;
	}

	private void sortProfiles() {
		List<Profile> sorted = new ArrayList<>(profiles.values());
		sorted.sort((a, b) -> a.id().equals(DEFAULT_ID) ? -1 : b.id().equals(DEFAULT_ID) ? 1
				: a.name().compareToIgnoreCase(b.name()));
		profiles.clear();
		sorted.forEach(p -> profiles.put(p.id(), p));
	}

	// ------------------------------------------------------------------ names

	public static boolean isValidName(String name) {
		return name != null && !name.isBlank() && name.length() <= MAX_NAME_LENGTH && NAME.matcher(name).matches();
	}

	private String checkNewName(String name, Profile self) {
		String clean = name == null ? "" : name.trim();
		if (!isValidName(clean)) {
			throw new IllegalArgumentException("profile names are 1-" + MAX_NAME_LENGTH
					+ " letters, digits, spaces, '.', '-' or '_'");
		}
		if (nameTaken(clean, self)) {
			throw new IllegalArgumentException("a profile named '" + clean + "' already exists");
		}
		return clean;
	}

	private boolean nameTaken(String name, Profile self) {
		for (Profile p : profiles.values()) {
			if (p != self && p.name().equalsIgnoreCase(name)) {
				return true;
			}
		}
		return false;
	}

	private String uniqueName(String base) {
		String name = base.length() > MAX_NAME_LENGTH ? base.substring(0, MAX_NAME_LENGTH) : base;
		for (int i = 2; nameTaken(name, null); i++) {
			String suffix = " " + i;
			name = base.substring(0, Math.min(base.length(), MAX_NAME_LENGTH - suffix.length())) + suffix;
		}
		return name;
	}

	private String uniqueId(String name) {
		String slug = name.toLowerCase(Locale.ROOT).replaceAll("[^a-z0-9]+", "-").replaceAll("^-+|-+$", "");
		if (slug.isEmpty()) {
			slug = "profile";
		}
		if (slug.length() > 32) {
			slug = slug.substring(0, 32);
		}
		String id = slug;
		for (int i = 2; profiles.containsKey(id) || Files.exists(profileFile(id)) || id.equals(DEFAULT_ID)
				|| isWindowsReservedName(id); i++) {
			id = slug + "-" + i;
		}
		return id;
	}

	/**
	 * Windows treats these names as devices even with an extension ({@code con.json}), so a
	 * profile called "CON" or "aux" could not be saved there. Ids are lower case already.
	 */
	static boolean isWindowsReservedName(String id) {
		return WINDOWS_RESERVED.matcher(id).matches();
	}

	private Path profileFile(String id) {
		return profilesDir.resolve(id + ".json");
	}

	// ------------------------------------------------------------------ diagnostics

	/** Problems and recoveries seen while loading, for logs and {@code /frost diagnostics}. */
	public List<String> notes() {
		return List.copyOf(notes);
	}

	private void note(String message) {
		notes.add(message);
		LOGGER.warn("Config: {}", message);
	}

	public Path root() {
		return root;
	}
}
