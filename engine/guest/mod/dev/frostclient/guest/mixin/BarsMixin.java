package dev.frostclient.guest.mixin;

//? 26.2..
import net.minecraft.client.gui.contextualbar.ExperienceBar;
import net.minecraft.client.gui.contextualbar.JumpableVehicleBar;
import net.minecraft.client.gui.contextualbar.LocatorBar;
//? ..26.2
//import net.minecraft.client.gui.contextualbar.ExperienceBarRenderer;
//import net.minecraft.client.gui.contextualbar.JumpableVehicleBarRenderer;
//import net.minecraft.client.gui.contextualbar.LocatorBarRenderer;
//? end
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Frost draws the bar above the hotbar. */
//? 26.2..
@Mixin({ExperienceBar.class, JumpableVehicleBar.class, LocatorBar.class})
//? ..26.2
//@Mixin({ExperienceBarRenderer.class, JumpableVehicleBarRenderer.class, LocatorBarRenderer.class})
//? end
abstract class BarsMixin {
	@Inject(method = {"extractBackground", "extractRenderState"}, at = @At("HEAD"), cancellable = true)
	private void frost$hasItsOwn(CallbackInfo info) {
		info.cancel();
	}
}
