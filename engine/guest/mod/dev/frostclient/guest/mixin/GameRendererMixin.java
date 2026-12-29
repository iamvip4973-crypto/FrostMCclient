package dev.frostclient.guest.mixin;

import com.mojang.blaze3d.pipeline.RenderTarget;
import com.mojang.blaze3d.systems.RenderSystem;
import dev.frostclient.guest.Guest;
//? ..26.2
//import net.minecraft.client.Minecraft;
//? end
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
	//? 26.2..
	@Shadow
	@Final
	private RenderTarget mainRenderTarget;
	//? end

	@Inject(method = "renderLevel", at = @At("HEAD"), cancellable = true)
	private void frost$emptyInsteadOfTheWorld(CallbackInfo info) {
		//? 26.2..
		RenderSystem.getDevice().createCommandEncoder().clearColorTexture(mainRenderTarget.getColorTexture(), new Vector4f(0, 0, 0, 0));
		//? ..26.2
		//RenderSystem.getDevice().createCommandEncoder().clearColorTexture(Minecraft.getInstance().getMainRenderTarget().getColorTexture(), 0);
		//? end
		info.cancel();
	}

	//? 26.3..
	@Inject(method = {"tryTakeScreenshotIfNeeded", "applyPostEffects", "processBlurEffect"}, at = @At("HEAD"), cancellable = true)
	//? ..26.3
	//@Inject(method = {"tryTakeScreenshotIfNeeded", "processBlurEffect"}, at = @At("HEAD"), cancellable = true)
	//? end
	private void frost$notNeeded(CallbackInfo info) {
		info.cancel();
	}

	@Inject(method = "render", at = @At("TAIL"))
	private void frost$send(CallbackInfo info) {
		//? 26.2..
		Guest.drawn(mainRenderTarget);
		//? ..26.2
		//Guest.drawn(Minecraft.getInstance().getMainRenderTarget());
		//? end
	}
}
