package dev.frostclient.guest.mixin;

//? 26.2..
import net.minecraft.client.renderer.extract.LevelExtractor;
//? ..26.2
//import net.minecraft.client.renderer.LevelRenderer;
//? end
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Frost draws the world. */
//? 26.2..
@Mixin(LevelExtractor.class)
//? ..26.2
//@Mixin(LevelRenderer.class)
//? end
abstract class LevelExtractorMixin {
	//? 26.2..
	@Inject(method = "extract", at = @At("HEAD"), cancellable = true)
	//? ..26.2
	//@Inject(method = "extractLevel", at = @At("HEAD"), cancellable = true)
	//? end
	private void frost$noWorld(CallbackInfo info) {
		info.cancel();
	}
}
