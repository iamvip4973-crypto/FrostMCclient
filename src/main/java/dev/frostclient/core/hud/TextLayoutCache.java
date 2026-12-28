package dev.frostclient.core.hud;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.function.Function;

/**
 * Remembers what the game derives from a HUD string, so a string that is drawn every frame is
 * prepared once instead of once per frame.
 *
 * <p>Why: Frost's modules keep the same {@code String} until the shown value changes, but
 * Minecraft's {@code GuiGraphics.drawString(Font, String, ...)} runs the whole bidirectional text
 * pass (ICU {@code Bidi} and Arabic shaping) on every call. In the M3D profile that pass was two
 * thirds of everything Frost allocated on the render thread (docs/PERFORMANCE.md section 7).
 *
 * <p>Entries are valid for one {@code generation}: anything the derived value depends on, such as
 * the active language. When {@link #get} sees a different generation (by identity), it forgets
 * everything. At most {@code capacity} strings are kept, least recently used first out, so a value
 * that changes every frame (coordinates while moving) cannot grow it.
 *
 * <p>A hit allocates nothing. Client thread only, like everything else in the HUD.
 *
 * @param <T> what is derived from a string
 */
public final class TextLayoutCache<T> {
	private final Function<String, T> derive;
	private final Map<String, T> entries;
	private Object generation;
	private long misses;

	public TextLayoutCache(int capacity, Function<String, T> derive) {
		if (capacity < 1) {
			throw new IllegalArgumentException("capacity must be positive");
		}
		this.derive = Objects.requireNonNull(derive, "derive");
		// Access order makes it least recently used; relinking on a hit does not allocate.
		this.entries = new LinkedHashMap<>(capacity * 2, 0.75f, true) {
			private static final long serialVersionUID = 1L;

			@Override
			protected boolean removeEldestEntry(Map.Entry<String, T> eldest) {
				return size() > capacity;
			}
		};
	}

	/** The value for {@code text}, derived now only if it is not known for this generation. */
	public T get(String text, Object currentGeneration) {
		if (currentGeneration != generation) {
			entries.clear();
			generation = currentGeneration;
		}
		T value = entries.get(text);
		if (value == null) {
			value = Objects.requireNonNull(derive.apply(text), "derived value");
			entries.put(text, value);
			misses++;
		}
		return value;
	}

	/** Strings currently remembered. */
	public int size() {
		return entries.size();
	}

	/** How often a value had to be derived; for tests and diagnostics. */
	public long misses() {
		return misses;
	}
}
