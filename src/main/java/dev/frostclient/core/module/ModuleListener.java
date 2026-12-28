package dev.frostclient.core.module;

/** Observes the module manager. Called on the client thread. */
public interface ModuleListener {
	/** A module's runtime state or wanted state changed. */
	default void onStateChanged(Module module, ModuleState oldState, ModuleState newState) {
	}

	/** The persisted preference ({@link Module#isWanted()}) changed. */
	default void onWantedChanged(Module module, boolean wanted) {
	}

	/** A module failed and was deactivated. */
	default void onFailure(ModuleFailure failure) {
	}
}
