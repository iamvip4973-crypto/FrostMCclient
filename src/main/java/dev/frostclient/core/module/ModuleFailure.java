package dev.frostclient.core.module;

import java.time.Instant;

/**
 * Structured record of a module failure, kept for diagnostics (the {@code /frost} command
 * and logs).
 *
 * @param moduleId  the module that failed
 * @param phase     what it was doing
 * @param detail    extra context, such as the event type
 * @param error     the exception
 * @param time      when it happened
 */
public record ModuleFailure(String moduleId, Phase phase, String detail, Throwable error, Instant time) {
	public enum Phase {
		ENABLE,
		DISABLE,
		EVENT,
		CLEANUP
	}

	/** One line for chat and logs: module, phase, exception type and message. */
	public String summary() {
		String message = error.getMessage();
		return moduleId + " failed during " + phase.name().toLowerCase(java.util.Locale.ROOT)
				+ (detail.isEmpty() ? "" : " (" + detail + ")")
				+ ": " + error.getClass().getSimpleName()
				+ (message == null ? "" : ": " + message);
	}
}
