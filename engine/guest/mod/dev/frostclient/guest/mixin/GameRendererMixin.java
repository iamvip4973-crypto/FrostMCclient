package dev.frostclient.guest.mixin;

import com.mojang.blaze3d.pipeline.RenderTarget;
import com.mojang.blaze3d.systems.RenderSystem;
import dev.frostclient.guest.Guest;
import net.minecraft.client.renderer.GameRenderer;
import org.joml.Vector4f;
import org.spongepowered.asm.mixin.Final;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Instead of the world there is nothing, so that only what mods draw is left. Then the picture goes to Frost. */
@Mixin(GameRenderer.class)
abstract class GameRendererMixin {
	@Shadow
	@Final
	private RenderTarget mainRenderTarget;

	@Inject(method = "renderLevel", at = @At("HEAD"), cancellable = true)
	private void frost$emptyInsteadOfTheWorld(CallbackInfo info) {
		RenderSystem.getDevice().createCommandEncoder().clearColorTexture(mainRenderTarget.getColorTexture(), new Vector4f(0, 0, 0, 0));
		info.cancel();
	}

	@Inject(method = {"tryTakeScreenshotIfNeeded", "applyPostEffects", "processBlurEffect"}, at = @At("HEAD"), cancellable = true)
	private void frost$notNeeded(CallbackInfo info) {
		info.cancel();
	}

	@Inject(method = "render", at = @At("TAIL"))
	private void frost$send(CallbackInfo info) {
		Guest.drawn(mainRenderTarget);
	}
}
