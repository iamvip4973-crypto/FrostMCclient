package dev.frostclient.client;

import java.util.EnumMap;
import java.util.Locale;
import java.util.Map;

import com.mojang.blaze3d.platform.InputConstants;

import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Options;
import net.minecraft.client.player.LocalPlayer;

import dev.frostclient.core.modules.GameView;

/**
 * {@link GameView} on top of the running Minecraft client. Reads vanilla state only; it never
 * changes anything. Key labels are cached and rebuilt only when the binding changes.
 */
final class MinecraftGameView implements GameView {
	private static final int MAX_LABEL = 5;

	private final Minecraft minecraft;
	private final Map<Control, String> labelKeys = new EnumMap<>(Control.class);
	private final Map<Control, String> labels = new EnumMap<>(Control.class);

	MinecraftGameView(Minecraft minecraft) {
		this.minecraft = minecraft;
	}

	@Override
	public int fps() {
		return minecraft.getFps();
	}

	@Override
	public boolean inWorld() {
		return minecraft.player != null && minecraft.level != null;
	}

	@Override
	public double playerX() {
		LocalPlayer p = minecraft.player;
		return p == null ? 0 : p.getX();
	}

	@Override
	public double playerY() {
		LocalPlayer p = minecraft.player;
		return p == null ? 0 : p.getY();
	}

	@Override
	public double playerZ() {
		LocalPlayer p = minecraft.player;
		return p == null ? 0 : p.getZ();
	}

	@Override
	public float playerYaw() {
		LocalPlayer p = minecraft.player;
		return p == null ? 0 : p.getYRot();
	}

	@Override
	public boolean reducedDebugInfo() {
		return minecraft.showOnlyReducedInfo();
	}

	@Override
	public boolean isDown(Control control) {
		return mapping(control).isDown();
	}

	@Override
	public String label(Control control) {
		KeyMapping mapping = mapping(control);
		String bound = mapping.saveString();
		if (!bound.equals(labelKeys.get(control))) {
			labelKeys.put(control, bound);
			labels.put(control, shortLabel(mapping, bound));
		}
		return labels.get(control);
	}

	private static String shortLabel(KeyMapping mapping, String bound) {
		InputConstants.Key key = InputConstants.getKey(bound);
		if (key.getType() == InputConstants.Type.MOUSE) {
			switch (key.getValue()) {
				case 0:
					return "LMB";
				case 1:
					return "RMB";
				case 2:
					return "MMB";
				default:
					break;
			}
		}
		String text = mapping.getTranslatedKeyMessage().getString();
		if (text.length() > MAX_LABEL) {
			text = text.substring(0, MAX_LABEL);
		}
		return text.length() == 1 ? text.toUpperCase(Locale.ROOT) : text;
	}

	private KeyMapping mapping(Control control) {
		Options o = minecraft.options;
		return switch (control) {
			case FORWARD -> o.keyUp;
			case LEFT -> o.keyLeft;
			case BACK -> o.keyDown;
			case RIGHT -> o.keyRight;
			case JUMP -> o.keyJump;
			case ATTACK -> o.keyAttack;
			case USE -> o.keyUse;
		};
	}
}
