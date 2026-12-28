package dev.frostclient.guest.mixin;

import net.minecraft.client.gui.components.spectator.SpectatorGui;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Frost draws the menu of spectators. Fabric lets mods draw around these parts. */
@Mixin(SpectatorGui.class)
abstract class SpectatorGuiMixin {
	@Inject(method = {"extractPage", "extractAction"}, at = @At("HEAD"), cancellable = true)
	private void frost$hasItsOwn(CallbackInfo info) {
		info.cancel();
	}
}
