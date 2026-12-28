package dev.frostclient.guest.mixin;

import net.minecraft.client.gui.contextualbar.ExperienceBar;
import net.minecraft.client.gui.contextualbar.JumpableVehicleBar;
import net.minecraft.client.gui.contextualbar.LocatorBar;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Frost draws the bar above the hotbar. */
@Mixin({ExperienceBar.class, JumpableVehicleBar.class, LocatorBar.class})
abstract class BarsMixin {
	@Inject(method = {"extractBackground", "extractRenderState"}, at = @At("HEAD"), cancellable = true)
	private void frost$hasItsOwn(CallbackInfo info) {
		info.cancel();
	}
}
