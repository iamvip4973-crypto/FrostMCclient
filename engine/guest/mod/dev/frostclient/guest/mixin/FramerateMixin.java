package dev.frostclient.guest.mixin;

import com.mojang.blaze3d.platform.FramerateLimitTracker;
import dev.frostclient.guest.Guest;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** The guest only draws what mods draw, so it needs fewer pictures than Frost. */
@Mixin(FramerateLimitTracker.class)
abstract class FramerateMixin {
	@Inject(method = "getFramerateLimit", at = @At("HEAD"), cancellable = true)
	private void frost$limit(CallbackInfoReturnable<Integer> info) {
		info.setReturnValue(Guest.framerate());
	}
}
