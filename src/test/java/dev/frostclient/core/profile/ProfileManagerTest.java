package dev.frostclient.core.profile;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.FileTime;
import java.util.List;
import java.util.stream.Stream;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;

import dev.frostclient.core.TestModule;
import dev.frostclient.core.config.AtomicFiles;
import dev.frostclient.core.config.ConfigMigrator;
import dev.frostclient.core.module.ModuleManager;
import dev.frostclient.core.setting.Keybind;

class ProfileManagerTest {
	@TempDir
	Path dir;

	/** One simulated game session: fresh modules, load, return. */
	private final class Session {
		final ModuleManager modules = new ModuleManager(() -> true);
		final TestModule alpha = modules.register(new TestModule("alpha", true));
		final TestModule beta = modules.register(new TestModule("beta", false));
		final ProfileManager profiles;

		Session() {
			this(ConfigMigrator.DEFAULT);
		}

		Session(ConfigMigrator migrator) {
			profiles = new ProfileManager(dir, modules, migrator);
			profiles.load();
		}
	}

	private Path profileFile(String id) {
		return dir.resolve("profiles").resolve(id + ".json");
	}

	private JsonObject readJson(Path file) throws IOException {
		return JsonParser.parseString(Files.readString(file)).getAsJsonObject();
	}

	@Test
	void firstStartCreatesDefaultProfileWithDefaults() throws IOException {
		Session s = new Session();
		assertEquals(ProfileManager.DEFAULT_ID, s.profiles.active().id());
		assertTrue(s.alpha.isEnabled(), "enabled by default");
		assertFalse(s.beta.isEnabled());
		JsonObject json = readJson(profileFile("default"));
		assertEquals(1, json.get("schema").getAsInt());
		assertEquals("Default", json.get("name").getAsString());
		assertEquals(5, json.getAsJsonObject("modules").getAsJsonObject("alpha").getAsJsonObject("settings")
				.get("number").getAsInt());
		assertEquals("default", readJson(dir.resolve("frost.json")).get("active_profile").getAsString());
	}

	@Test
	void moduleStatesSettingsAndKeybindsPersist() {
		Session first = new Session();
		first.modules.disable("alpha");
		first.modules.enable("beta");
		first.beta.number.set(9);
		first.beta.toggleKey().set(Keybind.key(71));
		assertTrue(first.profiles.isDirty());
		first.profiles.saveNow();
		assertFalse(first.profiles.isDirty());

		Session second = new Session();
		assertFalse(second.alpha.isEnabled());
		assertTrue(second.beta.isEnabled());
		assertEquals(9, second.beta.number.value());
		assertEquals(Keybind.key(71), second.beta.toggleKey().value());
	}

	@Test
	void saveIfIdleWaitsForQuietPeriod() {
		Session s = new Session();
		s.alpha.number.set(1);
		s.profiles.saveIfIdle(System.nanoTime(), 60_000_000_000L);
		assertTrue(s.profiles.isDirty(), "too soon");
		s.profiles.saveIfIdle(System.nanoTime() + 120_000_000_000L, 60_000_000_000L);
		assertFalse(s.profiles.isDirty());
	}

	@Test
	void unchangedConfigIsNotRewritten() throws IOException {
		new Session();
		Path file = profileFile("default");
		FileTime old = FileTime.fromMillis(1_000_000L);
		Files.setLastModifiedTime(file, old);
		Session again = new Session();
		again.profiles.saveNow();
		assertEquals(old, Files.getLastModifiedTime(file));
	}

	@Test
	void invalidValueResetsOnlyThatValue() throws IOException {
		Session first = new Session();
		first.alpha.flag.set(true);
		first.alpha.number.set(7);
		first.profiles.saveNow();
		JsonObject json = readJson(profileFile("default"));
		json.getAsJsonObject("modules").getAsJsonObject("alpha").getAsJsonObject("settings").addProperty("number", 999);
		Files.writeString(profileFile("default"), json.toString());

		Session second = new Session();
		assertEquals(5, second.alpha.number.value(), "invalid value replaced by default");
		assertTrue(second.alpha.flag.value(), "other values kept");
		assertTrue(second.profiles.notes().stream().anyMatch(n -> n.contains("alpha/number reset to default")));
	}

	@Test
	void unknownModulesAndSettingsArePreserved() throws IOException {
		new Session();
		JsonObject json = readJson(profileFile("default"));
		JsonObject removed = new JsonObject();
		removed.addProperty("enabled", true);
		json.getAsJsonObject("modules").add("removed_module", removed);
		json.getAsJsonObject("modules").getAsJsonObject("alpha").getAsJsonObject("settings").addProperty("future", 3);
		json.addProperty("future_top_level", "keep me");
		Files.writeString(profileFile("default"), json.toString());

		Session second = new Session();
		second.alpha.number.set(2);
		second.profiles.saveNow();
		JsonObject saved = readJson(profileFile("default"));
		assertTrue(saved.getAsJsonObject("modules").has("removed_module"));
		assertEquals(3, saved.getAsJsonObject("modules").getAsJsonObject("alpha").getAsJsonObject("settings")
				.get("future").getAsInt());
		assertEquals("keep me", saved.get("future_top_level").getAsString());
	}

	@Test
	void corruptProfileIsRecoveredFromBackup() throws IOException {
		Session first = new Session();
		first.beta.number.set(8);
		first.profiles.saveNow();
		first.beta.number.set(9);
		first.profiles.saveNow(); // .bak now holds number=8
		Files.writeString(profileFile("default"), "{ \"schema\": 1, \"modules\": {");

		Session second = new Session();
		assertEquals(8, second.beta.number.value());
		assertTrue(second.profiles.notes().stream().anyMatch(n -> n.contains("restored")));
		assertEquals(1, filesStartingWith(dir.resolve("profiles"), "default.json.corrupt-").size());
		assertNotNull(readJson(profileFile("default")), "a valid file is written again");
	}

	@Test
	void corruptProfileWithoutBackupFallsBackToDefaults() throws IOException {
		Files.createDirectories(dir.resolve("profiles"));
		Files.writeString(profileFile("default"), "not json at all {{{");
		Session s = new Session();
		assertTrue(s.alpha.isEnabled());
		assertEquals(5, s.alpha.number.value());
		assertEquals(1, filesStartingWith(dir.resolve("profiles"), "default.json.corrupt-").size());
	}

	@Test
	void corruptIndexFallsBackToDefaultProfile() throws IOException {
		Session first = new Session();
		first.profiles.create("PvP");
		first.profiles.switchTo("PvP");
		Files.writeString(dir.resolve("frost.json"), "garbage");
		Session second = new Session();
		assertEquals("default", second.profiles.active().id());
		assertEquals(2, second.profiles.list().size(), "profiles themselves are intact");
	}

	@Test
	void createRenameDuplicateDeleteAndSwitch() {
		Session s = new Session();
		Profile pvp = s.profiles.create("PvP");
		assertEquals("pvp", pvp.id());
		assertThrows(IllegalArgumentException.class, () -> s.profiles.create("pvp"), "names are case-insensitive");
		assertThrows(IllegalArgumentException.class, () -> s.profiles.create("bad/name"));
		assertThrows(IllegalArgumentException.class, () -> s.profiles.create(" "));

		s.profiles.switchTo("PvP");
		assertEquals(pvp, s.profiles.active());
		assertTrue(s.alpha.isEnabled(), "a new profile starts from defaults");
		s.modules.disable("alpha");
		s.beta.number.set(1);

		s.profiles.switchTo("Default");
		assertTrue(s.alpha.isEnabled(), "default profile state restored");
		assertEquals(5, s.beta.number.value());

		s.profiles.switchTo("pvp");
		assertFalse(s.alpha.isEnabled());
		assertEquals(1, s.beta.number.value());

		Profile copy = s.profiles.duplicate("PvP", "PvP copy");
		assertEquals("pvp-copy", copy.id());
		s.profiles.rename("PvP copy", "Bedwars");
		assertEquals("Bedwars", copy.name());
		assertEquals("pvp-copy", copy.id(), "rename keeps the id and file");
		assertThrows(IllegalArgumentException.class, () -> s.profiles.rename("Bedwars", "Default"));

		s.profiles.switchTo("Bedwars");
		assertFalse(s.alpha.isEnabled(), "duplicate carries the source's state");
		assertEquals(1, s.beta.number.value());

		s.profiles.delete("Bedwars");
		assertEquals("default", s.profiles.active().id(), "deleting the active profile switches to default");
		assertNull(s.profiles.find("Bedwars"));
		assertFalse(Files.exists(profileFile("pvp-copy")));
		assertThrows(IllegalArgumentException.class, () -> s.profiles.delete("Default"));
	}

	@Test
	void activeProfileSelectionPersists() {
		Session first = new Session();
		first.profiles.create("Survival");
		first.profiles.switchTo("Survival");
		first.beta.flag.set(true);
		first.profiles.saveNow();

		Session second = new Session();
		assertEquals("Survival", second.profiles.active().name());
		assertTrue(second.beta.flag.value());
		assertEquals(List.of("Default", "Survival"), second.profiles.list().stream().map(Profile::name).toList());
	}

	@Test
	void renamedProfileKeepsNameAcrossRestart() {
		Session first = new Session();
		first.profiles.rename("Default", "Main");
		Session second = new Session();
		assertEquals("Main", second.profiles.active().name());
		assertEquals("default", second.profiles.active().id());
	}

	@Test
	void olderSchemaIsMigratedOnLoad() throws IOException {
		Files.createDirectories(dir.resolve("profiles"));
		// A "schema 1" file in which alpha's setting was called "count" (test-only format change).
		Files.writeString(profileFile("default"), """
				{"schema": 1, "name": "Default", "modules": {"alpha": {"enabled": false, "settings": {"count": 4}}}}
				""");
		ConfigMigrator migrator = new ConfigMigrator(2, List.of(new ConfigMigrator.Step(1, json -> {
			JsonObject settings = json.getAsJsonObject("modules").getAsJsonObject("alpha").getAsJsonObject("settings");
			settings.add("number", settings.remove("count"));
			return json;
		})));
		Session s = new Session(migrator);
		assertEquals(4, s.alpha.number.value());
		assertFalse(s.alpha.isEnabled());
		assertEquals(2, readJson(profileFile("default")).get("schema").getAsInt());
	}

	@Test
	void migratedFileIsBackedUpBeforeOverwrite() throws IOException {
		Files.createDirectories(dir.resolve("profiles"));
		String original = "{\"schema\": 1, \"name\": \"Default\", \"modules\": {}}";
		Files.writeString(profileFile("default"), original);
		ConfigMigrator migrator = new ConfigMigrator(2, List.of(new ConfigMigrator.Step(1, json -> json)));
		new Session(migrator);
		assertEquals(2, readJson(profileFile("default")).get("schema").getAsInt());
		Path kept = dir.resolve("profiles/default.json.schema-1.bak");
		assertTrue(Files.exists(kept), "the pre-migration file must survive the first save");
		assertEquals(original, Files.readString(kept));
	}

	@Test
	void windowsReservedNamesGetASafeFileName() {
		Session s = new Session();
		for (String reserved : List.of("CON", "aux", "Nul", "com1", "LPT9", "prn")) {
			Profile p = s.profiles.create(reserved);
			assertFalse(ProfileManager.isWindowsReservedName(p.id()), p.id());
			assertEquals(reserved, p.name(), "the display name is kept");
		}
		assertFalse(ProfileManager.isWindowsReservedName("console"));
		assertFalse(ProfileManager.isWindowsReservedName("pvp"));
	}

	@Test
	void newerSchemaFileIsBackedUpBeforeOverwrite() throws IOException {
		Files.createDirectories(dir.resolve("profiles"));
		String newer = "{\"schema\": 7, \"name\": \"Default\", \"modules\": {\"alpha\": {\"enabled\": false}}}";
		Files.writeString(profileFile("default"), newer);
		Session s = new Session();
		assertFalse(s.alpha.isEnabled(), "known parts are still read");
		Path kept = dir.resolve("profiles/default.json.schema-7.bak");
		assertTrue(Files.exists(kept));
		assertEquals(newer, Files.readString(kept));
	}

	@Test
	void missingIndexOrUnknownActiveProfileUsesDefault() throws IOException {
		Files.createDirectories(dir);
		Files.writeString(dir.resolve("frost.json"), "{\"schema\":1,\"active_profile\":\"ghost\"}");
		Session s = new Session();
		assertEquals("default", s.profiles.active().id());
		assertTrue(s.profiles.notes().stream().anyMatch(n -> n.contains("not found")));
	}

	@Test
	void backupIsWrittenOnlyFromAValidPreviousFile() throws IOException {
		Session s = new Session();
		s.alpha.number.set(1);
		s.profiles.saveNow();
		Path bak = AtomicFiles.backupOf(profileFile("default"));
		assertTrue(Files.exists(bak));
		assertEquals(5, readJson(bak).getAsJsonObject("modules").getAsJsonObject("alpha")
				.getAsJsonObject("settings").get("number").getAsInt());
	}

	private static List<Path> filesStartingWith(Path dir, String prefix) throws IOException {
		try (Stream<Path> files = Files.list(dir)) {
			return files.filter(p -> p.getFileName().toString().startsWith(prefix)).toList();
		}
	}
}
