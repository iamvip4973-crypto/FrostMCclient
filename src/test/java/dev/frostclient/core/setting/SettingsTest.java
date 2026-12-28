package dev.frostclient.core.setting;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.List;

import org.junit.jupiter.api.Test;

import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;

class SettingsTest {
	enum Mode {
		FAST,
		FANCY
	}

	@Test
	void intSettingEnforcesBounds() {
		IntSetting s = new IntSetting("size", "Size", "Size.", 5, 1, 10);
		assertEquals(1, s.min());
		assertEquals(10, s.max());
		assertTrue(s.set(10));
		IllegalArgumentException e = assertThrows(IllegalArgumentException.class, () -> s.set(11));
		assertTrue(e.getMessage().contains("outside 1..10"));
		assertEquals(10, s.value(), "rejected value leaves the old one");
		assertThrows(IllegalArgumentException.class, () -> new IntSetting("bad", "Bad", "", 0, 1, 10));
		assertThrows(IllegalArgumentException.class, () -> new IntSetting("bad", "Bad", "", 5, 10, 1));
	}

	@Test
	void doubleSettingRejectsNonFiniteAndOutOfRange() {
		DoubleSetting s = new DoubleSetting("g", "G", "", 1.0, 0.0, 2.0);
		assertThrows(IllegalArgumentException.class, () -> s.set(Double.NaN));
		assertThrows(IllegalArgumentException.class, () -> s.set(Double.POSITIVE_INFINITY));
		assertThrows(IllegalArgumentException.class, () -> s.set(2.5));
		assertTrue(s.set(0.5));
		assertEquals(0.5, s.value());
	}

	@Test
	void stringSettingChecksLengthAndControlCharacters() {
		StringSetting s = new StringSetting("t", "T", "", "hi", 5);
		assertThrows(IllegalArgumentException.class, () -> s.set("toolong"));
		assertThrows(IllegalArgumentException.class, () -> s.set("a\nb"));
		assertTrue(s.set("ok"));
	}

	@Test
	void enumSettingParsesCaseInsensitively() {
		EnumSetting<Mode> s = new EnumSetting<>("mode", "Mode", "", Mode.class, Mode.FAST);
		assertEquals(Mode.FANCY, s.parseText("fancy"));
		assertThrows(IllegalArgumentException.class, () -> s.parseText("ugly"));
		s.set(Mode.FANCY);
		assertEquals(new JsonPrimitive("fancy"), s.toJson());
		assertEquals(List.of(Mode.FAST, Mode.FANCY), s.options());
	}

	@Test
	void colorSettingParsesAndFormats() {
		ColorSetting s = new ColorSetting("c", "C", "", 0xFF112233, false);
		assertEquals("#FF112233", s.format());
		assertEquals(0xFFAABBCC, s.parseText("#AABBCC"));
		assertEquals(0x80AABBCC, s.parseText("80AABBCC"));
		assertThrows(IllegalArgumentException.class, () -> s.parseText("#XYZ"));
		assertThrows(IllegalArgumentException.class, () -> s.set(0x80AABBCC), "alpha not allowed");
		ColorSetting alpha = new ColorSetting("a", "A", "", 0x80000000, true);
		assertTrue(alpha.set(0x10FFFFFF));
	}

	@Test
	void keybindParsesAndSerializes() {
		assertEquals(Keybind.key(71), Keybind.parse("keyboard:71"));
		assertEquals(Keybind.mouse(3), Keybind.parse("MOUSE:3"));
		assertEquals(Keybind.NONE, Keybind.parse("none"));
		assertEquals("keyboard:71", Keybind.key(71).serialize());
		assertEquals("none", Keybind.NONE.serialize());
		assertFalse(Keybind.NONE.isBound());
		assertThrows(IllegalArgumentException.class, () -> Keybind.parse("joystick:1"));
		assertThrows(IllegalArgumentException.class, () -> Keybind.parse("keyboard:abc"));
		assertThrows(IllegalArgumentException.class, () -> Keybind.parse("keyboard:-4"));
	}

	@Test
	void listenersFireOnlyOnRealChanges() {
		BooleanSetting s = new BooleanSetting("b", "B", "", false);
		List<String> events = new ArrayList<>();
		s.addListener((setting, old, now) -> events.add(old + "->" + now));
		s.set(false);
		s.set(true);
		s.set(true);
		s.reset();
		assertEquals(List.of("false->true", "true->false"), events);
	}

	@Test
	void throwingListenerDoesNotBlockOthersOrTheChange() {
		IntSetting s = new IntSetting("n", "N", "", 1, 0, 9);
		List<Integer> seen = new ArrayList<>();
		s.addListener((setting, old, now) -> {
			throw new IllegalStateException("listener bug");
		});
		s.addListener((setting, old, now) -> seen.add(now));
		assertTrue(s.set(4));
		assertEquals(4, s.value());
		assertEquals(List.of(4), seen);
	}

	@Test
	void resetRestoresDefault() {
		IntSetting s = new IntSetting("n", "N", "", 3, 0, 9);
		s.set(7);
		assertFalse(s.isDefault());
		assertTrue(s.reset());
		assertTrue(s.isDefault());
		assertEquals(3, s.value());
	}

	@Test
	void jsonRoundTripForEveryType() {
		List<Setting<?>> settings = List.of(
				new BooleanSetting("b", "B", "", true),
				new IntSetting("i", "I", "", 4, 0, 9),
				new DoubleSetting("d", "D", "", 0.25, 0, 1),
				new EnumSetting<>("e", "E", "", Mode.class, Mode.FANCY),
				new StringSetting("s", "S", "", "text \"quoted\"", 32),
				new ColorSetting("c", "C", "", 0x7F00FF00, true),
				new KeybindSetting("k", "K", "", Keybind.mouse(4)));
		for (Setting<?> s : settings) {
			String json = s.toJson().toString();
			assertNull(s.loadJson(JsonParser.parseString(json)), s.id());
			assertTrue(s.isDefault(), s.id());
		}
	}

	@Test
	void invalidJsonFallsBackToDefaultWithReason() {
		IntSetting s = new IntSetting("n", "N", "", 3, 0, 9);
		s.set(5);
		assertNotNull(s.loadJson(new JsonPrimitive(99)));
		assertEquals(3, s.value());
		s.set(5);
		assertNotNull(s.loadJson(new JsonPrimitive("five")));
		assertEquals(3, s.value());
		assertNotNull(s.loadJson(new JsonPrimitive(2.5)));
		assertNull(s.loadJson(new JsonPrimitive(8)));
		assertEquals(8, s.value());

		BooleanSetting b = new BooleanSetting("b", "B", "", true);
		assertNotNull(b.loadJson(new JsonPrimitive("yes")));
		ColorSetting c = new ColorSetting("c", "C", "", 0xFF000000, false);
		assertNotNull(c.loadJson(new JsonPrimitive("#80FFFFFF")), "alpha rejected on load too");
		KeybindSetting k = new KeybindSetting("k", "K", "", Keybind.NONE);
		assertNotNull(k.loadJson(JsonParser.parseString("{\"a\":1}")));
	}

	@Test
	void settingIdsAreValidated() {
		assertThrows(IllegalArgumentException.class, () -> new BooleanSetting("Bad Id", "B", "", true));
		assertThrows(IllegalArgumentException.class, () -> new BooleanSetting("", "B", "", true));
	}

	@Test
	void textParsing() {
		assertEquals(true, new BooleanSetting("b", "B", "", false).parseText("on"));
		assertThrows(IllegalArgumentException.class, () -> new BooleanSetting("b", "B", "", false).parseText("maybe"));
		assertEquals(42, new IntSetting("i", "I", "", 0, 0, 100).parseText(" 42 "));
		assertThrows(IllegalArgumentException.class, () -> new IntSetting("i", "I", "", 0, 0, 100).parseText("4.2"));
	}
}
