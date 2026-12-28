package dev.frostclient.core.keybind;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.HashMap;
import java.util.List;
import java.util.Map;

import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import dev.frostclient.core.TestModule;
import dev.frostclient.core.event.InputEvent;
import dev.frostclient.core.module.ModuleManager;
import dev.frostclient.core.setting.Keybind;

class KeybindManagerTest {
	private static final int KEY_G = 71;
	private static final int KEY_H = 72;
	private static final int KEY_W = 87;

	private final ModuleManager modules = new ModuleManager(() -> true);
	private final Map<Keybind, List<String>> vanilla = new HashMap<>();
	private final KeybindManager keybinds = new KeybindManager(modules, () -> vanilla);
	private final InputEvent event = new InputEvent();
	private TestModule alpha;
	private TestModule beta;

	@BeforeEach
	void setUp() {
		alpha = modules.register(new TestModule("alpha"));
		beta = modules.register(new TestModule("beta"));
		alpha.toggleKey().set(Keybind.key(KEY_G));
		keybinds.install();
	}

	private void press(Keybind.Type type, int code, int action, boolean screenOpen) {
		modules.bus().post(event.set(type, code, action, screenOpen, 0));
	}

	@Test
	void pressTogglesModule() {
		press(Keybind.Type.KEYBOARD, KEY_G, InputEvent.PRESS, false);
		assertTrue(alpha.isEnabled());
		press(Keybind.Type.KEYBOARD, KEY_G, InputEvent.RELEASE, false);
		assertTrue(alpha.isEnabled(), "release does nothing");
		press(Keybind.Type.KEYBOARD, KEY_G, InputEvent.REPEAT, false);
		assertTrue(alpha.isEnabled(), "holding the key does not flip it repeatedly");
		press(Keybind.Type.KEYBOARD, KEY_G, InputEvent.PRESS, false);
		assertFalse(alpha.isEnabled());
		assertFalse(beta.isEnabled());
	}

	@Test
	void ignoredWhileAScreenIsOpen() {
		press(Keybind.Type.KEYBOARD, KEY_G, InputEvent.PRESS, true);
		assertFalse(alpha.isEnabled(), "typing G in chat must not toggle");
	}

	@Test
	void mouseButtonsAreDistinctFromKeys() {
		beta.toggleKey().set(Keybind.mouse(3));
		press(Keybind.Type.KEYBOARD, 3, InputEvent.PRESS, false);
		assertFalse(beta.isEnabled());
		press(Keybind.Type.MOUSE, 3, InputEvent.PRESS, false);
		assertTrue(beta.isEnabled());
	}

	@Test
	void unboundModulesNeverToggle() {
		press(Keybind.Type.KEYBOARD, -1, InputEvent.PRESS, false);
		assertFalse(beta.isEnabled());
	}

	@Test
	void detectsConflictsBetweenFrostBindings() {
		beta.toggleKey().set(Keybind.key(KEY_G));
		List<KeybindConflict> conflicts = keybinds.conflicts();
		assertEquals(1, conflicts.size());
		assertEquals(Keybind.key(KEY_G), conflicts.get(0).key());
		assertEquals(List.of("alpha/toggle_key", "beta/toggle_key"), conflicts.get(0).owners());
	}

	@Test
	void detectsConflictsWithMinecraftBindings() {
		vanilla.put(Keybind.key(KEY_W), List.of("key.forward"));
		vanilla.put(Keybind.key(KEY_H), List.of("key.unused"));
		beta.toggleKey().set(Keybind.key(KEY_W));
		List<KeybindConflict> conflicts = keybinds.conflicts();
		assertEquals(1, conflicts.size());
		assertEquals(List.of("beta/toggle_key", "key.forward"), conflicts.get(0).owners());
		assertEquals(List.of("beta/toggle_key", "key.forward"), keybinds.usersOf(Keybind.key(KEY_W), alpha.toggleKey()));
		assertEquals(List.of("key.forward"), keybinds.usersOf(Keybind.key(KEY_W), beta.toggleKey()));
	}

	@Test
	void noConflictsWhenKeysDiffer() {
		beta.toggleKey().set(Keybind.key(KEY_H));
		assertTrue(keybinds.conflicts().isEmpty());
	}

	@Test
	void uninstallStopsHandlingAndInstallIsIdempotent() {
		keybinds.install();
		assertEquals(1, modules.bus().listenerCount(InputEvent.class));
		keybinds.uninstall();
		press(Keybind.Type.KEYBOARD, KEY_G, InputEvent.PRESS, false);
		assertFalse(alpha.isEnabled());
	}
}
