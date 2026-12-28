package dev.frostclient.core.event;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Consumer;

/**
 * Small, type-safe event bus that fans Minecraft/Fabric callbacks out to Frost modules.
 *
 * <p>Why not register each module directly on Fabric events? Fabric's {@code Event} has no
 * unregistration, so a module that is disabled would keep a live callback forever. Frost
 * registers one Fabric callback per event kind at startup and routes it through this bus,
 * where modules can subscribe and unsubscribe at will (see ADR-0009).
 *
 * <p>Properties:
 * <ul>
 * <li><b>Exact-type dispatch.</b> Listeners for {@code E} receive events whose class is
 * exactly {@code E}. Event classes are final; there is no hierarchy walk.</li>
 * <li><b>Predictable order.</b> Higher {@link #subscribe priority} first, then registration
 * order.</li>
 * <li><b>No allocation in {@link #post}.</b> Listeners are kept in copy-on-write arrays, so
 * posting is an array loop. Hot events should be reused mutable instances.</li>
 * <li><b>No duplicates.</b> Subscribing the same listener instance to the same type again
 * returns the existing subscription.</li>
 * <li><b>Isolation.</b> A listener that throws is reported to the {@link ListenerErrorHandler}
 * and dispatch continues. {@link VirtualMachineError}s are rethrown.</li>
 * <li><b>Safe mutation during dispatch.</b> A listener removed mid-dispatch is not called
 * again, even in the dispatch already running.</li>
 * </ul>
 *
 * <p>Registration is thread safe. {@link #post} is meant to be called on the client thread.
 */
public final class EventBus {
	private static final Subscription[] EMPTY = new Subscription[0];
	private static final Comparator<Subscription> ORDER = Comparator
			.comparingInt((Subscription s) -> -s.priority)
			.thenComparingLong(s -> s.order);

	private final Map<Class<?>, Subscription[]> listeners = new ConcurrentHashMap<>();
	private final Object lock = new Object();
	private final ListenerErrorHandler errorHandler;
	private long nextOrder;

	public EventBus(ListenerErrorHandler errorHandler) {
		this.errorHandler = Objects.requireNonNull(errorHandler, "errorHandler");
	}

	/** Subscribes with priority 0. */
	public <E> Subscription subscribe(Class<E> type, Object owner, Consumer<? super E> listener) {
		return subscribe(type, owner, 0, listener);
	}

	/**
	 * Registers {@code listener} for events of exactly {@code type}.
	 *
	 * @param owner who to blame if the listener throws (usually a module); also the key for
	 *              {@link #unsubscribeAll(Object)}
	 * @return the subscription; the existing one if this listener is already registered for
	 *         this type
	 */
	public <E> Subscription subscribe(Class<E> type, Object owner, int priority, Consumer<? super E> listener) {
		Objects.requireNonNull(type, "type");
		Objects.requireNonNull(owner, "owner");
		Objects.requireNonNull(listener, "listener");
		synchronized (lock) {
			Subscription[] current = listeners.getOrDefault(type, EMPTY);
			for (Subscription existing : current) {
				if (existing.listener == listener) {
					return existing;
				}
			}
			Subscription created = new Subscription(this, type, owner, priority, nextOrder++, listener);
			Subscription[] next = Arrays.copyOf(current, current.length + 1);
			next[current.length] = created;
			Arrays.sort(next, ORDER);
			listeners.put(type, next);
			return created;
		}
	}

	/** Removes one subscription. Returns {@code false} if it was already removed. */
	public boolean unsubscribe(Subscription subscription) {
		if (subscription == null || subscription.bus != this) {
			return false;
		}
		synchronized (lock) {
			if (!subscription.active) {
				return false;
			}
			subscription.active = false;
			Subscription[] current = listeners.getOrDefault(subscription.type, EMPTY);
			List<Subscription> kept = new ArrayList<>(current.length);
			for (Subscription s : current) {
				if (s != subscription) {
					kept.add(s);
				}
			}
			store(subscription.type, kept);
			return true;
		}
	}

	/** Removes every subscription registered with {@code owner}. Returns how many were removed. */
	public int unsubscribeAll(Object owner) {
		int removed = 0;
		synchronized (lock) {
			for (Map.Entry<Class<?>, Subscription[]> entry : listeners.entrySet()) {
				List<Subscription> kept = new ArrayList<>(entry.getValue().length);
				for (Subscription s : entry.getValue()) {
					if (s.owner == owner) {
						s.active = false;
						removed++;
					} else {
						kept.add(s);
					}
				}
				if (kept.size() != entry.getValue().length) {
					store(entry.getKey(), kept);
				}
			}
		}
		return removed;
	}

	private void store(Class<?> type, List<Subscription> kept) {
		if (kept.isEmpty()) {
			listeners.remove(type);
		} else {
			listeners.put(type, kept.toArray(EMPTY));
		}
	}

	/** Dispatches {@code event} to the listeners of its exact class. */
	public void post(Object event) {
		Subscription[] targets = listeners.get(event.getClass());
		if (targets == null) {
			return;
		}
		for (Subscription s : targets) {
			if (!s.active) {
				continue;
			}
			try {
				s.listener.accept(event);
			} catch (VirtualMachineError fatal) {
				throw fatal;
			} catch (Throwable error) {
				errorHandler.onListenerError(s, event, error);
			}
		}
	}

	/** Cheap check so callers can skip building an event nobody listens to. */
	public boolean hasListeners(Class<?> type) {
		return listeners.containsKey(type);
	}

	public int listenerCount(Class<?> type) {
		return listeners.getOrDefault(type, EMPTY).length;
	}

	/** Total live subscriptions across all event types (diagnostics and tests). */
	public int totalListenerCount() {
		int total = 0;
		for (Subscription[] arr : listeners.values()) {
			total += arr.length;
		}
		return total;
	}
}
