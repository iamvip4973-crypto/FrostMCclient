package dev.frostclient.guest.mixin;

import net.minecraft.client.renderer.LevelRenderer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Frost draws the world. */
@Mixin(LevelRenderer.class)
abstract class LevelRendererMixin {
	@Inject(method = "blitEntityOutline", at = @At("HEAD"), cancellable = true)
	private void frost$noOutlines(CallbackInfo info) {
		info.cancel();
	}
}
