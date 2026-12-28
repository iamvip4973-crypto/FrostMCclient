package dev.frostclient.core.config;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.List;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;

/**
 * Reads JSON config files with corruption recovery.
 *
 * <p>A file that cannot be parsed is never deleted or silently overwritten: it is renamed to
 * {@code <name>.corrupt-<millis>} so the user (or a bug report) still has it, and the
 * {@code .bak} copy of the last good version is used instead, if there is one.
 */
public final class JsonFiles {
	/** Pretty, stable output so config diffs stay readable. */
	public static final Gson GSON = new GsonBuilder().setPrettyPrinting().disableHtmlEscaping().create();

	public enum Status {
		/** No file. */
		MISSING,
		/** File read normally. */
		LOADED,
		/** File was unreadable; the backup was used. */
		RESTORED_FROM_BACKUP,
		/** File was unreadable and no usable backup existed. */
		RESET_CORRUPT
	}

	/**
	 * @param json  the object read, or {@code null} for {@link Status#MISSING} and
	 *              {@link Status#RESET_CORRUPT}
	 * @param notes human-readable notes for logs and diagnostics
	 */
	public record ReadResult(JsonObject json, Status status, List<String> notes) {
	}

	private JsonFiles() {
	}

	public static ReadResult read(Path file) {
		List<String> notes = new ArrayList<>();
		if (!Files.exists(file)) {
			Path backup = AtomicFiles.backupOf(file);
			if (Files.isRegularFile(backup)) {
				try {
					JsonObject restored = parse(backup);
					notes.add(file.getFileName() + " was missing; restored from " + backup.getFileName());
					return new ReadResult(restored, Status.RESTORED_FROM_BACKUP, notes);
				} catch (IOException | RuntimeException e) {
					notes.add(file.getFileName() + " was missing and " + backup.getFileName() + " is unreadable: "
							+ e.getMessage());
				}
			}
			return new ReadResult(null, Status.MISSING, notes);
		}
		String problem;
		try {
			return new ReadResult(parse(file), Status.LOADED, notes);
		} catch (IOException | RuntimeException e) {
			// First line only: Gson appends a troubleshooting link, and this is shown in chat.
			problem = e.getClass().getSimpleName() + ": " + String.valueOf(e.getMessage()).lines().findFirst().orElse("");
		}
		Path quarantined = file.resolveSibling(file.getFileName() + ".corrupt-" + System.currentTimeMillis());
		try {
			Files.move(file, quarantined, StandardCopyOption.REPLACE_EXISTING);
			notes.add(file.getFileName() + " was unreadable (" + problem + "); kept as " + quarantined.getFileName());
		} catch (IOException e) {
			notes.add(file.getFileName() + " was unreadable (" + problem + ") and could not be renamed: " + e.getMessage());
		}
		Path backup = AtomicFiles.backupOf(file);
		if (Files.isRegularFile(backup)) {
			try {
				JsonObject restored = parse(backup);
				notes.add("restored " + file.getFileName() + " from " + backup.getFileName());
				return new ReadResult(restored, Status.RESTORED_FROM_BACKUP, notes);
			} catch (IOException | RuntimeException e) {
				notes.add("backup " + backup.getFileName() + " is unreadable too: " + e.getMessage());
			}
		}
		notes.add("using defaults for " + file.getFileName());
		return new ReadResult(null, Status.RESET_CORRUPT, notes);
	}

	private static JsonObject parse(Path file) throws IOException {
		String text = Files.readString(file, StandardCharsets.UTF_8);
		JsonElement element = JsonParser.parseString(text);
		if (!element.isJsonObject()) {
			throw new IllegalStateException("top level is not a JSON object");
		}
		return element.getAsJsonObject();
	}

	public static String toJson(JsonObject json) {
		return GSON.toJson(json) + System.lineSeparator();
	}
}
