package dev.frostclient.guest.mixin;

import net.minecraft.client.multiplayer.LevelLoadTracker;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** Minecraft waits until the ground around the player is drawn, which never happens here. */
@Mixin(LevelLoadTracker.class)
abstract class LevelLoadTrackerMixin {
	@Inject(method = "isLevelReady", at = @At("HEAD"), cancellable = true)
	private void frost$ready(CallbackInfoReturnable<Boolean> info) {
		info.setReturnValue(true);
	}
}
