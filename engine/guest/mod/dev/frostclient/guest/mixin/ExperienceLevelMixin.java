package dev.frostclient.guest.mixin;

import net.minecraft.client.gui.contextualbar.ContextualBar;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Frost draws the number of the level. */
@Mixin(ContextualBar.class)
interface ExperienceLevelMixin {
	@Inject(method = "extractExperienceLevel", at = @At("HEAD"), cancellable = true)
	private static void frost$hasItsOwn(CallbackInfo info) {
		info.cancel();
	}
}
