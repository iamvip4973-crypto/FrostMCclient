package dev.frostclient.guest.mixin;

import com.mojang.blaze3d.platform.Window;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** The guest has no window that anyone sees, but Minecraft must believe that it is looked at. */
@Mixin(Window.class)
abstract class WindowMixin {
	//? 26.4..
	@Inject(method = "show", at = @At("HEAD"), cancellable = true)
	private void frost$stayHidden(CallbackInfo info) {
		info.cancel();
	}
	//? end

	@Inject(method = "isFocused", at = @At("HEAD"), cancellable = true)
	private void frost$focused(CallbackInfoReturnable<Boolean> info) {
		info.setReturnValue(true);
	}
}
