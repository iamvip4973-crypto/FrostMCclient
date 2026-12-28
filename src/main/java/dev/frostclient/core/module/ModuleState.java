package dev.frostclient.core.module;

/** Runtime state of a module. */
public enum ModuleState {
	DISABLED,
	ENABLED,
	/**
	 * Disabled because it threw. Its listeners and resources were cleaned up. The user can
	 * try to enable it again; the persisted preference is not changed by a failure.
	 */
	FAILED
}
