package dev.frostclient.core.event;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

import org.junit.jupiter.api.Test;

class EventBusTest {
	static final class Ping {
	}

	static final class Pong {
	}

	private final List<Throwable> errors = new ArrayList<>();
	private final EventBus bus = new EventBus((sub, event, error) -> errors.add(error));

	@Test
	void dispatchesByPriorityThenRegistrationOrder() {
		List<String> order = new ArrayList<>();
		bus.subscribe(Ping.class, "a", 0, e -> order.add("a0"));
		bus.subscribe(Ping.class, "b", 10, e -> order.add("b10"));
		bus.subscribe(Ping.class, "c", 0, e -> order.add("c0"));
		bus.subscribe(Ping.class, "d", -5, e -> order.add("d-5"));
		bus.post(new Ping());
		assertEquals(List.of("b10", "a0", "c0", "d-5"), order);
	}

	@Test
	void onlyExactTypeReceivesEvent() {
		int[] count = new int[2];
		bus.subscribe(Ping.class, "x", e -> count[0]++);
		bus.subscribe(Pong.class, "x", e -> count[1]++);
		bus.post(new Ping());
		assertEquals(1, count[0]);
		assertEquals(0, count[1]);
	}

	@Test
	void duplicateSubscriptionIsIgnored() {
		int[] count = new int[1];
		Consumer<Ping> listener = e -> count[0]++;
		Subscription first = bus.subscribe(Ping.class, "x", listener);
		Subscription second = bus.subscribe(Ping.class, "x", listener);
		assertSame(first, second);
		assertEquals(1, bus.listenerCount(Ping.class));
		bus.post(new Ping());
		assertEquals(1, count[0]);
	}

	@Test
	void unsubscribeRemovesListenerAndIsIdempotent() {
		int[] count = new int[1];
		Subscription s = bus.subscribe(Ping.class, "x", e -> count[0]++);
		assertTrue(bus.unsubscribe(s));
		assertFalse(bus.unsubscribe(s));
		s.unsubscribe();
		bus.post(new Ping());
		assertEquals(0, count[0]);
		assertFalse(s.isActive());
		assertFalse(bus.hasListeners(Ping.class));
	}

	@Test
	void unsubscribeAllRemovesEverythingOfOwner() {
		Object owner = new Object();
		bus.subscribe(Ping.class, owner, e -> { });
		bus.subscribe(Pong.class, owner, e -> { });
		bus.subscribe(Ping.class, "other", e -> { });
		assertEquals(2, bus.unsubscribeAll(owner));
		assertEquals(1, bus.totalListenerCount());
		assertFalse(bus.hasListeners(Pong.class));
	}

	@Test
	void listenerRemovedDuringDispatchIsNotCalled() {
		List<String> calls = new ArrayList<>();
		Subscription[] later = new Subscription[1];
		bus.subscribe(Ping.class, "a", 10, e -> {
			calls.add("a");
			later[0].unsubscribe();
		});
		later[0] = bus.subscribe(Ping.class, "b", 0, e -> calls.add("b"));
		bus.post(new Ping());
		assertEquals(List.of("a"), calls);
	}

	@Test
	void throwingListenerIsIsolated() {
		List<String> calls = new ArrayList<>();
		bus.subscribe(Ping.class, "bad", 10, e -> {
			throw new IllegalStateException("boom");
		});
		bus.subscribe(Ping.class, "good", 0, e -> calls.add("good"));
		bus.post(new Ping());
		assertEquals(List.of("good"), calls);
		assertEquals(1, errors.size());
		assertEquals("boom", errors.get(0).getMessage());
	}

	@Test
	void fatalErrorsAreNotSwallowed() {
		bus.subscribe(Ping.class, "bad", e -> {
			throw new StackOverflowError();
		});
		assertThrows(StackOverflowError.class, () -> bus.post(new Ping()));
	}

	@Test
	void postWithoutListenersIsHarmless() {
		bus.post(new Pong());
		assertTrue(errors.isEmpty());
	}
}
