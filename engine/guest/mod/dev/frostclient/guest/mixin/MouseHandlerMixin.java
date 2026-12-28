package dev.frostclient.guest.mixin;

import net.minecraft.client.MouseHandler;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** The mouse belongs to Frost. */
@Mixin(MouseHandler.class)
abstract class MouseHandlerMixin {
	@Inject(method = {"grabMouse", "releaseMouse"}, at = @At("HEAD"), cancellable = true)
	private void frost$leaveTheMouse(CallbackInfo info) {
		info.cancel();
	}
}
