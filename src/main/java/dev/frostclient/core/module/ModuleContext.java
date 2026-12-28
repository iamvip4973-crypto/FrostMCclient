package dev.frostclient.core.module;

import java.util.function.Consumer;

import org.slf4j.Logger;

import dev.frostclient.core.event.Subscription;

/**
 * What a module gets while it is enabled. Everything registered through it is released
 * automatically when the module is disabled or fails, in reverse order of registration,
 * so modules cannot leak listeners or resources.
 */
public interface ModuleContext {
	/** Subscribes to an event for as long as the module stays enabled (priority 0). */
	<E> Subscription subscribe(Class<E> type, Consumer<? super E> listener);

	/** Subscribes with an explicit priority (higher runs first). */
	<E> Subscription subscribe(Class<E> type, int priority, Consumer<? super E> listener);

	/** Registers a resource to close when the module is disabled or fails. */
	void onCleanup(AutoCloseable resource);

	/** Logger named after the module. */
	Logger logger();
}
