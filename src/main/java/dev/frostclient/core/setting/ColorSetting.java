package dev.frostclient.core.setting;

import java.util.Locale;

import com.google.gson.JsonElement;
import com.google.gson.JsonPrimitive;

/**
 * ARGB colour, persisted as {@code #AARRGGBB}. When {@code allowAlpha} is false the alpha
 * channel must be fully opaque.
 */
public final class ColorSetting extends Setting<Integer> {
	private final boolean allowAlpha;

	public ColorSetting(String id, String name, String description, int defaultArgb, boolean allowAlpha) {
		super(id, name, description, defaultArgb);
		this.allowAlpha = allowAlpha;
		checkDefault();
	}

	public int argb() {
		return get();
	}

	public boolean allowAlpha() {
		return allowAlpha;
	}

	@Override
	public String validate(Integer candidate) {
		if (!allowAlpha && (candidate >>> 24) != 0xFF) {
			return "colour must be opaque";
		}
		return null;
	}

	@Override
	public JsonElement toJson() {
		return new JsonPrimitive(format());
	}

	@Override
	protected Integer parse(JsonElement json) {
		if (!json.isJsonPrimitive() || !json.getAsJsonPrimitive().isString()) {
			throw new IllegalArgumentException("expected a colour string like #FFAABBCC");
		}
		return parseText(json.getAsString());
	}

	/** Accepts {@code #RRGGBB} (opaque) or {@code #AARRGGBB}. */
	@Override
	public Integer parseText(String text) {
		String s = text.trim();
		if (s.startsWith("#")) {
			s = s.substring(1);
		}
		if (s.length() != 6 && s.length() != 8) {
			throw new IllegalArgumentException("expected #RRGGBB or #AARRGGBB, got '" + text + "'");
		}
		long parsed;
		try {
			parsed = Long.parseLong(s, 16);
		} catch (NumberFormatException e) {
			throw new IllegalArgumentException("expected #RRGGBB or #AARRGGBB, got '" + text + "'", e);
		}
		if (s.length() == 6) {
			parsed |= 0xFF000000L;
		}
		return (int) parsed;
	}

	@Override
	public String format() {
		return String.format(Locale.ROOT, "#%08X", get());
	}
}
