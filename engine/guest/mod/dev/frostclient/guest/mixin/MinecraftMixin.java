package dev.frostclient.guest.mixin;

import dev.frostclient.guest.Guest;
import net.minecraft.client.Minecraft;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** What the keys of Minecraft itself do is done by Frost. Those of mods are read by the mods. */
@Mixin(Minecraft.class)
abstract class MinecraftMixin {
	/** Every loader has its own way to start a mod. This one is the same in all. */
	@Inject(method = "<init>", at = @At("RETURN"))
	private void frost$begins(CallbackInfo info) {
		Guest.start();
	}

	@Inject(method = "handleKeybinds", at = @At("HEAD"), cancellable = true)
	private void frost$doesIt(CallbackInfo info) {
		info.cancel();
	}
}
