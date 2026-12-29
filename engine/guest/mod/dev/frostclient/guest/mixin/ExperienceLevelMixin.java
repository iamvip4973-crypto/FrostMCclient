package dev.frostclient.guest.mixin;

//? 26.2..
import net.minecraft.client.gui.contextualbar.ContextualBar;
//? ..26.2
//import net.minecraft.client.gui.contextualbar.ContextualBarRenderer;
//? end
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Frost draws the number of the level. */
//? 26.2..
@Mixin(ContextualBar.class)
//? ..26.2
//@Mixin(ContextualBarRenderer.class)
//? end
interface ExperienceLevelMixin {
	@Inject(method = "extractExperienceLevel", at = @At("HEAD"), cancellable = true)
	private static void frost$hasItsOwn(CallbackInfo info) {
		info.cancel();
	}
}
