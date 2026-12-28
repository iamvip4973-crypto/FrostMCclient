package dev.frostclient.guest.mixin;

import dev.frostclient.guest.Guest;
import net.minecraft.client.player.LocalPlayer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** The player is where Frost says. */
@Mixin(LocalPlayer.class)
abstract class LocalPlayerMixin {
	@Inject(method = "tick", at = @At("TAIL"))
	private void frost$follow(CallbackInfo info) {
		Guest.follow((LocalPlayer) (Object) this);
	}
}
