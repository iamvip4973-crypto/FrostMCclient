package dev.frostclient.core.event;

/**
 * Receives exceptions thrown by event listeners, so one faulty listener cannot break
 * dispatch for the others or crash the client. The module manager uses this to disable
 * the module that owns the listener.
 */
@FunctionalInterface
public interface ListenerErrorHandler {
	void onListenerError(Subscription subscription, Object event, Throwable error);
}
