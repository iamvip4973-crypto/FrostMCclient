package dev.frostclient.core.config;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.stream.Stream;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import com.google.gson.JsonObject;

class ConfigFilesTest {
	@TempDir
	Path dir;

	@Test
	void atomicWriteReplacesContentAndLeavesNoTempFiles() throws IOException {
		Path file = dir.resolve("sub/a.json");
		AtomicFiles.write(file, "{\"v\":1}", false);
		AtomicFiles.write(file, "{\"v\":2}", true);
		assertEquals("{\"v\":2}", Files.readString(file));
		assertEquals("{\"v\":1}", Files.readString(AtomicFiles.backupOf(file)));
		try (Stream<Path> files = Files.list(file.getParent())) {
			assertEquals(2, files.count(), "only the file and its backup");
		}
	}

	@Test
	void readsValidFile() throws IOException {
		Path file = dir.resolve("ok.json");
		Files.writeString(file, "{\"a\": true}");
		JsonFiles.ReadResult r = JsonFiles.read(file);
		assertEquals(JsonFiles.Status.LOADED, r.status());
		assertTrue(r.json().get("a").getAsBoolean());
	}

	@Test
	void missingFileIsReportedAsMissing() {
		JsonFiles.ReadResult r = JsonFiles.read(dir.resolve("none.json"));
		assertEquals(JsonFiles.Status.MISSING, r.status());
		assertNull(r.json());
	}

	@Test
	void corruptFileIsQuarantinedAndBackupUsed() throws IOException {
		Path file = dir.resolve("c.json");
		Files.writeString(AtomicFiles.backupOf(file), "{\"good\": 1}");
		Files.writeString(file, "{\"truncated\": ");
		JsonFiles.ReadResult r = JsonFiles.read(file);
		assertEquals(JsonFiles.Status.RESTORED_FROM_BACKUP, r.status());
		assertEquals(1, r.json().get("good").getAsInt());
		assertFalse(Files.exists(file));
		assertEquals(1, corruptCopies("c.json.corrupt-").size(), "the corrupt file is kept, not deleted");
		assertTrue(r.notes().stream().noneMatch(n -> n.contains("\n")), "notes are shown in chat: " + r.notes());
	}

	@Test
	void corruptFileWithoutBackupResets() throws IOException {
		Path file = dir.resolve("c.json");
		Files.writeString(file, "[1, 2, 3]");
		JsonFiles.ReadResult r = JsonFiles.read(file);
		assertEquals(JsonFiles.Status.RESET_CORRUPT, r.status());
		assertNull(r.json());
		assertEquals(1, corruptCopies("c.json.corrupt-").size());
	}

	@Test
	void emptyFileCountsAsCorrupt() throws IOException {
		Path file = dir.resolve("e.json");
		Files.writeString(file, "");
		assertEquals(JsonFiles.Status.RESET_CORRUPT, JsonFiles.read(file).status());
	}

	@Test
	void missingFileWithBackupIsRestored() throws IOException {
		Path file = dir.resolve("m.json");
		Files.writeString(AtomicFiles.backupOf(file), "{\"x\": 2}");
		JsonFiles.ReadResult r = JsonFiles.read(file);
		assertEquals(JsonFiles.Status.RESTORED_FROM_BACKUP, r.status());
	}

	@Test
	void migratorAppliesStepsInOrder() {
		ConfigMigrator migrator = new ConfigMigrator(3, List.of(
				new ConfigMigrator.Step(1, json -> {
					json.addProperty("renamed", json.remove("old").getAsInt());
					return json;
				}),
				new ConfigMigrator.Step(2, json -> {
					json.addProperty("added", true);
					return json;
				})));
		JsonObject json = new JsonObject();
		json.addProperty("schema", 1);
		json.addProperty("old", 7);
		ConfigMigrator.Result r = migrator.migrate(json);
		assertTrue(r.migrated());
		assertEquals(1, r.fromVersion());
		assertEquals(3, r.json().get("schema").getAsInt());
		assertEquals(7, r.json().get("renamed").getAsInt());
		assertTrue(r.json().get("added").getAsBoolean());
		assertFalse(r.json().has("old"));
	}

	@Test
	void migratorFlagsNewerFilesAndMissingSteps() {
		JsonObject newer = new JsonObject();
		newer.addProperty("schema", 9);
		ConfigMigrator.Result r = ConfigMigrator.DEFAULT.migrate(newer);
		assertTrue(r.newer());
		assertEquals(9, r.json().get("schema").getAsInt(), "a newer file is not rewritten in memory");

		JsonObject old = new JsonObject();
		old.addProperty("schema", 1);
		assertThrows(IllegalStateException.class, () -> new ConfigMigrator(2, List.of()).migrate(old));

		JsonObject unversioned = new JsonObject();
		assertEquals(1, ConfigMigrator.versionOf(unversioned));
	}

	private List<Path> corruptCopies(String prefix) throws IOException {
		try (Stream<Path> files = Files.list(dir)) {
			return files.filter(p -> p.getFileName().toString().startsWith(prefix)).toList();
		}
	}
}
