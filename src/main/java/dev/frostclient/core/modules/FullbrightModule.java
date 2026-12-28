package dev.frostclient.core.modules;

import dev.frostclient.core.module.ModuleCategory;
import dev.frostclient.core.module.ModuleContext;
import dev.frostclient.core.module.ModuleInfo;
import dev.frostclient.core.module.Module;
import dev.frostclient.core.setting.DoubleSetting;

/**
 * Raises the brightness (gamma) used to build the lightmap, so dark areas are visible.
 *
 * <p>It does not write the vanilla gamma option, so the user's {@code options.txt} value is
 * never changed: the client hook substitutes {@link #gammaOverride()} only while the lightmap
 * is computed (see {@code LightTextureMixin}). Purely visual and client-side, the same effect
 * as the vanilla brightness slider taken further; it reveals no hidden information.
 */
public final class FullbrightModule extends Module {
	public static final String ID = "fullbright";

	private final DoubleSetting gamma;
	/** Boxed once per change, so the per-frame hook does not allocate. */
	private Double boxedGamma;
	private volatile boolean active;

	@SuppressWarnings("this-escape") // settings are declared in the constructor by design
	public FullbrightModule() {
		super(ModuleInfo.of(ID, "Fullbright", "Makes dark areas bright without changing your brightness option.",
				ModuleCategory.RENDER, false));
		this.gamma = add(new DoubleSetting("gamma", "Brightness",
				"Gamma used while enabled. Vanilla's slider goes from 0.0 (Moody) to 1.0 (Bright).", 10.0, 1.0, 15.0));
		this.boxedGamma = gamma.value();
		gamma.addListener((setting, old, now) -> boxedGamma = now);
	}

	@Override
	protected void onEnable(ModuleContext context) {
		active = true;
	}

	@Override
	protected void onDisable() {
		active = false;
	}

	/** Gamma to use instead of the vanilla option, or {@code null} when inactive. */
	public Double gammaOverride() {
		return active ? boxedGamma : null;
	}
}
