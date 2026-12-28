package dev.frostclient.client.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

import net.minecraft.client.MouseHandler;
import net.minecraft.client.input.MouseButtonInfo;

import dev.frostclient.client.FrostInputHooks;

/**
 * Target: {@code MouseHandler#onButton(long, MouseButtonInfo, int)}, the GLFW mouse button
 * callback.
 *
 * <p>Why a mixin: Fabric API has no in-world mouse click event, and sampling button state
 * per tick or per frame undercounts fast clicking. The CPS counter needs every press. The
 * injection only observes (HEAD, never cancels).
 */
@Mixin(MouseHandler.class)
abstract class MouseHandlerMixin {
	@Inject(method = "onButton", at = @At("HEAD"))
	private void frost$observeButton(long window, MouseButtonInfo info, int action, CallbackInfo ci) {
		FrostInputHooks.onMouseButton(info.button(), action);
	}
}
