package dev.frostclient.guest.mixin;

import net.minecraft.client.gui.screens.DeathScreen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Minecraft opens this page by itself when no other is open and the player is dead. Frost shows its own. */
@Mixin(DeathScreen.class)
abstract class DeathScreenMixin {
	@Inject(method = {"extractRenderState", "extractBackground"}, at = @At("HEAD"), cancellable = true)
	private void frost$hasItsOwn(CallbackInfo info) {
		info.cancel();
	}
}
