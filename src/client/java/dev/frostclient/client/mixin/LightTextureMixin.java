package dev.frostclient.client.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;

import com.llamalad7.mixinextras.injector.wrapoperation.Operation;
import com.llamalad7.mixinextras.injector.wrapoperation.WrapOperation;

import net.minecraft.client.Minecraft;
import net.minecraft.client.OptionInstance;
import net.minecraft.client.renderer.LightTexture;

import dev.frostclient.client.FrostRuntime;

/**
 * Target: {@code OptionInstance#get()} calls inside {@code LightTexture#updateLightTexture(float)}.
 *
 * <p>Why a mixin: Fullbright needs a gamma above the vanilla slider's 1.0 maximum. Writing it
 * into the gamma option would be rejected by its validator and could end up in
 * {@code options.txt}, overwriting the user's brightness. Instead, while Fullbright is on,
 * the value read for the lightmap is substituted; the option itself is never touched.
 * Only the read of the gamma option is affected (the receiver is compared), other options
 * read in the same method pass through. MixinExtras ships with Fabric Loader.
 */
@Mixin(LightTexture.class)
abstract class LightTextureMixin {
	@WrapOperation(method = "updateLightTexture",
			at = @At(value = "INVOKE", target = "Lnet/minecraft/client/OptionInstance;get()Ljava/lang/Object;"))
	private Object frost$fullbrightGamma(OptionInstance<?> option, Operation<Object> original) {
		Object value = original.call(option);
		FrostRuntime runtime = FrostRuntime.get();
		if (runtime != null && option == Minecraft.getInstance().options.gamma()) {
			Double override = runtime.fullbrightGamma();
			if (override != null) {
				return override;
			}
		}
		return value;
	}
}
