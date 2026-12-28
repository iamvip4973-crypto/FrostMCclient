package dev.frostclient.guest.mixin;

import dev.frostclient.guest.Guest;
import net.minecraft.client.gui.Gui;
import net.minecraft.client.gui.screens.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.ModifyVariable;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Only pages of mods open here. Frost has its own of Minecraft's. */
@Mixin(Gui.class)
abstract class GuiMixin {
	@ModifyVariable(method = "setScreen", at = @At("HEAD"), argsOnly = true)
	private Screen frost$onlyOfMods(Screen screen) {
		return Guest.screen(screen);
	}

	@Inject(method = "handleKeybinds", at = @At("HEAD"), cancellable = true)
	private void frost$doesIt(CallbackInfo info) {
		info.cancel();
	}
}
