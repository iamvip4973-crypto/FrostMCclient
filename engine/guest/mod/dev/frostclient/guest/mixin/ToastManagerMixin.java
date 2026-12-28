package dev.frostclient.guest.mixin;

import net.minecraft.client.gui.components.toasts.SystemToast;
import net.minecraft.client.gui.components.toasts.Toast;
import net.minecraft.client.gui.components.toasts.ToastManager;
import net.minecraft.client.gui.components.toasts.TutorialToast;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Hints for Minecraft's own keys and pages would be wrong here. Advancements, recipes and what mods say are shown. */
@Mixin(ToastManager.class)
abstract class ToastManagerMixin {
	@Inject(method = "addToast", at = @At("HEAD"), cancellable = true)
	private void frost$notMinecraftsHints(Toast toast, CallbackInfo info) {
		if (toast instanceof SystemToast || toast instanceof TutorialToast) {
			info.cancel();
		}
	}
}
