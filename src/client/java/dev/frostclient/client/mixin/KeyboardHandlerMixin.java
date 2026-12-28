package dev.frostclient.client.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

import net.minecraft.client.KeyboardHandler;
import net.minecraft.client.input.KeyEvent;

import dev.frostclient.client.FrostInputHooks;

/**
 * Target: {@code KeyboardHandler#keyPress(long, int, KeyEvent)}, the GLFW key callback.
 *
 * <p>Why a mixin: Fabric API has no raw keyboard event, and polling key state per tick
 * misses short taps. Frost needs every press for module toggle keys. The injection only
 * observes (HEAD, never cancels), so vanilla and other mods see the same input as without
 * Frost.
 */
@Mixin(KeyboardHandler.class)
abstract class KeyboardHandlerMixin {
	@Inject(method = "keyPress", at = @At("HEAD"))
	private void frost$observeKey(long window, int action, KeyEvent event, CallbackInfo ci) {
		FrostInputHooks.onKey(event.key(), action);
	}
}
