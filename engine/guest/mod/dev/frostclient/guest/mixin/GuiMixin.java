package dev.frostclient.guest.mixin;

import dev.frostclient.guest.Guest;
//? 26.2..
import net.minecraft.client.gui.Gui;
//? ..26.2
//import net.minecraft.client.Minecraft;
//? end
import net.minecraft.client.gui.screens.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.ModifyVariable;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Only pages of mods open here. Frost has its own of Minecraft's. */
//? 26.2..
@Mixin(Gui.class)
//? ..26.2
//@Mixin(Minecraft.class)
//? end
abstract class GuiMixin {
	@ModifyVariable(method = "setScreen", at = @At("HEAD"), argsOnly = true)
	private Screen frost$onlyOfMods(Screen screen) {
		return Guest.screen(screen);
	}

	//? 26.2..
	@Inject(method = "handleKeybinds", at = @At("HEAD"), cancellable = true)
	private void frost$doesIt(CallbackInfo info) {
		info.cancel();
	}
	//? end
}
