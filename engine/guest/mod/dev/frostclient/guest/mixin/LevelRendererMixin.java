package dev.frostclient.guest.mixin;

import net.minecraft.client.renderer.LevelRenderer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Frost draws the world. */
@Mixin(LevelRenderer.class)
abstract class LevelRendererMixin {
	//? 26.3..
	@Inject(method = "blitEntityOutline", at = @At("HEAD"), cancellable = true)
	//? ..26.3
	//@Inject(method = "doEntityOutline", at = @At("HEAD"), cancellable = true)
	//? end
	private void frost$noOutlines(CallbackInfo info) {
		info.cancel();
	}
}
