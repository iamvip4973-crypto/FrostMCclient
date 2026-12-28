package dev.frostclient.core.hud;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotSame;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.lang.management.ManagementFactory;

import org.junit.jupiter.api.Test;

class TextLayoutCacheTest {
	private final Object language = new Object();

	/** Derives a new object for every call, so tests can see whether it was called. */
	private static TextLayoutCache<StringBuilder> cache(int capacity) {
		return new TextLayoutCache<>(capacity, StringBuilder::new);
	}

	@Test
	void derivesEachStringOnceAndReturnsTheSameValue() {
		TextLayoutCache<StringBuilder> cache = cache(4);
		StringBuilder first = cache.get("60 FPS", language);
		assertSame(first, cache.get("60 FPS", language));
		assertSame(first, cache.get(new String("60 FPS"), language), "equal strings share the entry");
		assertEquals("60 FPS", first.toString());
		assertEquals(1, cache.misses());
	}

	@Test
	void anotherGenerationForgetsEverything() {
		TextLayoutCache<StringBuilder> cache = cache(4);
		StringBuilder first = cache.get("Facing: North (-Z)", language);
		cache.get("XYZ", language);
		Object otherLanguage = new Object();
		assertNotSame(first, cache.get("Facing: North (-Z)", otherLanguage));
		assertEquals(1, cache.size());
		assertEquals(3, cache.misses());
	}

	@Test
	void keepsTheMostRecentlyUsedWithinCapacity() {
		TextLayoutCache<StringBuilder> cache = cache(2);
		StringBuilder w = cache.get("W", language);
		cache.get("A", language);
		cache.get("W", language); // W is now newer than A
		cache.get("S", language); // pushes out A
		assertEquals(2, cache.size());
		assertSame(w, cache.get("W", language));
		long misses = cache.misses();
		cache.get("A", language);
		assertEquals(misses + 1, cache.misses(), "A had been dropped");
	}

	@Test
	void aValueThatChangesEveryFrameCannotGrowIt() {
		TextLayoutCache<StringBuilder> cache = cache(8);
		for (int i = 0; i < 10_000; i++) {
			cache.get("XYZ: " + i, language);
		}
		assertEquals(8, cache.size());
	}

	@Test
	void hitsDoNotAllocate() {
		com.sun.management.ThreadMXBean threads = (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
		TextLayoutCache<StringBuilder> cache = cache(16);
		String[] texts = {"W", "A", "S", "D", "LMB", "RMB", "60 FPS", "0 | 0 CPS"};
		for (int round = 0; round < 20_000; round++) {
			for (String text : texts) {
				cache.get(text, language);
			}
		}
		long before = threads.getCurrentThreadAllocatedBytes();
		for (int round = 0; round < 20_000; round++) {
			for (String text : texts) {
				cache.get(text, language);
			}
		}
		long allocated = threads.getCurrentThreadAllocatedBytes() - before;
		assertTrue(allocated < 1024, allocated + " bytes allocated by 160,000 hits");
	}

	@Test
	void rejectsNonsense() {
		assertThrows(IllegalArgumentException.class, () -> cache(0));
		TextLayoutCache<StringBuilder> nulls = new TextLayoutCache<>(2, text -> null);
		assertThrows(NullPointerException.class, () -> nulls.get("x", language));
	}
}
