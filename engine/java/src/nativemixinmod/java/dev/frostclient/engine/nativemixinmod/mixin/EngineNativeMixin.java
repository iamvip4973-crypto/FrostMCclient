package dev.frostclient.engine.nativemixinmod.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

import dev.frostclient.engine.alloy.EngineNative;

/** Injects into a method whose body is Rust. There is no bytecode to inject into. */
@Mixin(EngineNative.class)
abstract class EngineNativeMixin {
	@Inject(method = "getBlock", at = @At("HEAD"))
	private static void frostTest$inject(int x, int y, int z, CallbackInfoReturnable<Integer> info) {
	}
}
