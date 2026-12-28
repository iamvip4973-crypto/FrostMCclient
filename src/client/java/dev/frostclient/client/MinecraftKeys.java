package dev.frostclient.client;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

import com.mojang.blaze3d.platform.InputConstants;

import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.network.chat.Component;

import dev.frostclient.core.setting.Keybind;

/** Converts between Frost {@link Keybind}s and Minecraft's key names and mappings. */
final class MinecraftKeys {
	private MinecraftKeys() {
	}

	/** Every vanilla and modded key mapping, grouped by key, for conflict detection. */
	static Map<Keybind, List<String>> vanillaBindings(Minecraft minecraft) {
		Map<Keybind, List<String>> result = new LinkedHashMap<>();
		for (KeyMapping mapping : minecraft.options.keyMappings) {
			Keybind key = toKeybind(InputConstants.getKey(mapping.saveString()));
			if (key.isBound()) {
				result.computeIfAbsent(key, k -> new ArrayList<>())
						.add("Minecraft: " + Component.translatable(mapping.getName()).getString());
			}
		}
		return result;
	}

	static Keybind toKeybind(InputConstants.Key key) {
		if (key == null || key.getValue() < 0) {
			return Keybind.NONE;
		}
		if (key.getType() == InputConstants.Type.KEYSYM) {
			return Keybind.key(key.getValue());
		}
		if (key.getType() == InputConstants.Type.MOUSE) {
			return Keybind.mouse(key.getValue());
		}
		return Keybind.NONE; // scancodes are not used by Frost
	}

	/**
	 * Parses a key typed by the user: {@code none}, a Minecraft key name such as
	 * {@code key.keyboard.g} or {@code key.mouse.4}, or a short form such as {@code g} or
	 * {@code f6}.
	 */
	static Keybind parse(String text) {
		String s = text.trim().toLowerCase(Locale.ROOT);
		if (s.equals("none") || s.isEmpty()) {
			return Keybind.NONE;
		}
		String name = s.startsWith("key.") ? s : "key.keyboard." + s;
		InputConstants.Key key;
		try {
			key = InputConstants.getKey(name);
		} catch (RuntimeException e) {
			throw new IllegalArgumentException("unknown key '" + text + "'", e);
		}
		Keybind bind = toKeybind(key);
		if (!bind.isBound()) {
			throw new IllegalArgumentException("unknown key '" + text + "'");
		}
		return bind;
	}

	/** Readable name, such as "G" or "Button 4". */
	static String describe(Keybind bind) {
		if (!bind.isBound()) {
			return "none";
		}
		InputConstants.Key key = bind.type() == Keybind.Type.MOUSE
				? InputConstants.Type.MOUSE.getOrCreate(bind.code())
				: InputConstants.Type.KEYSYM.getOrCreate(bind.code());
		return key.getDisplayName().getString();
	}
}
