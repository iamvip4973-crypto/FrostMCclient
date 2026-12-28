package dev.frostclient.core.event;

import java.util.function.Consumer;

/**
 * Handle for one listener registered on an {@link EventBus}. Unsubscribing is idempotent.
 */
public final class Subscription {
	final EventBus bus;
	final Class<?> type;
	final Object owner;
	final int priority;
	final long order;
	final Consumer<Object> listener;
	volatile boolean active = true;

	@SuppressWarnings("unchecked")
	Subscription(EventBus bus, Class<?> type, Object owner, int priority, long order, Consumer<?> listener) {
		this.bus = bus;
		this.type = type;
		this.owner = owner;
		this.priority = priority;
		this.order = order;
		this.listener = (Consumer<Object>) listener;
	}

	/** Removes the listener. Safe to call more than once and from inside a dispatch. */
	public void unsubscribe() {
		bus.unsubscribe(this);
	}

	public boolean isActive() {
		return active;
	}

	public Class<?> eventType() {
		return type;
	}

	public Object owner() {
		return owner;
	}

	public int priority() {
		return priority;
	}
}
