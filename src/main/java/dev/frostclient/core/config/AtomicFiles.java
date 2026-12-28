package dev.frostclient.core.config;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;

/**
 * Crash-safe file replacement: write a temp file in the same directory, flush it to disk,
 * then rename it over the target. A crash or power loss leaves either the old file or the
 * new one, never a half-written file.
 */
public final class AtomicFiles {
	private AtomicFiles() {
	}

	/** Backup kept next to {@code file}, holding the previous good version. */
	public static Path backupOf(Path file) {
		return file.resolveSibling(file.getFileName() + ".bak");
	}

	/**
	 * Atomically replaces {@code target} with {@code content} (UTF-8).
	 *
	 * @param keepBackup copy the current file to {@link #backupOf(Path)} first; only pass
	 *                   {@code true} when the current file is known to be valid, so a good
	 *                   backup is never replaced by a bad one
	 */
	public static void write(Path target, String content, boolean keepBackup) throws IOException {
		Path dir = target.toAbsolutePath().getParent();
		Files.createDirectories(dir);
		Path tmp = Files.createTempFile(dir, target.getFileName().toString(), ".tmp");
		try {
			try (FileChannel channel = FileChannel.open(tmp, StandardOpenOption.WRITE, StandardOpenOption.TRUNCATE_EXISTING)) {
				ByteBuffer bytes = ByteBuffer.wrap(content.getBytes(StandardCharsets.UTF_8));
				while (bytes.hasRemaining()) {
					channel.write(bytes);
				}
				channel.force(true);
			}
			if (keepBackup && Files.isRegularFile(target)) {
				Files.copy(target, backupOf(target), StandardCopyOption.REPLACE_EXISTING);
			}
			try {
				Files.move(tmp, target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
			} catch (AtomicMoveNotSupportedException e) {
				// Some file systems (rare on Windows/Linux local disks) cannot rename atomically.
				Files.move(tmp, target, StandardCopyOption.REPLACE_EXISTING);
			}
		} finally {
			Files.deleteIfExists(tmp);
		}
	}
}
