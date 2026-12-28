package dev.frostclient.core.modules;

import dev.frostclient.core.event.EventBus;
import dev.frostclient.core.event.InputEvent;
import dev.frostclient.core.event.Subscription;
import dev.frostclient.core.setting.Keybind;

/**
 * Counts left and right mouse clicks over the last second.
 *
 * <p>Shared by the CPS Counter and Keystrokes modules. It records presses that reach the
 * game world (no screen open) from Frost's mouse hook, so the count is exact rather than
 * sampled per tick or per frame. Fixed ring buffers: no allocation per click.
 */
public final class ClickTracker {
	/** GLFW_MOUSE_BUTTON_LEFT / RIGHT. */
	public static final int LEFT = 0;
	public static final int RIGHT = 1;

	private static final long WINDOW_NANOS = 1_000_000_000L;
	/** More clicks than this per second are not humanly possible; older ones are dropped. */
	private static final int CAPACITY = 64;

	private final Ring left = new Ring();
	private final Ring right = new Ring();
	private Subscription subscription;

	/** Starts counting from {@link InputEvent}s on {@code bus}. Idempotent. */
	public void install(EventBus bus) {
		if (subscription == null || !subscription.isActive()) {
			subscription = bus.subscribe(InputEvent.class, this, 100, this::onInput);
		}
	}

	private void onInput(InputEvent event) {
		if (event.type() == Keybind.Type.MOUSE && event.action() == InputEvent.PRESS && !event.screenOpen()) {
			click(event.code(), event.timeNanos());
		}
	}

	/** Records a press of {@code button} at {@code nowNanos} ({@link System#nanoTime()}). */
	public void click(int button, long nowNanos) {
		if (button == LEFT) {
			left.add(nowNanos);
		} else if (button == RIGHT) {
			right.add(nowNanos);
		}
	}

	/** Clicks of {@code button} in the second before {@code nowNanos}. */
	public int cps(int button, long nowNanos) {
		return button == LEFT ? left.countSince(nowNanos - WINDOW_NANOS)
				: button == RIGHT ? right.countSince(nowNanos - WINDOW_NANOS) : 0;
	}

	private static final class Ring {
		private final long[] times = new long[CAPACITY];
		private int next;
		private int size;

		void add(long t) {
			times[next] = t;
			next = (next + 1) % CAPACITY;
			if (size < CAPACITY) {
				size++;
			}
		}

		int countSince(long cutoff) {
			int count = 0;
			for (int i = 1; i <= size; i++) {
				long t = times[(next - i + CAPACITY) % CAPACITY];
				if (t - cutoff <= 0) {
					break;
				}
				count++;
			}
			return count;
		}
	}
}
