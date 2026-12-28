package dev.frostclient.engine.testmod.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.ModifyVariable;
import org.spongepowered.asm.mixin.injection.Redirect;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

import dev.frostclient.engine.api.FrostWorld;

/** Uses the common kinds of injection on methods of the façade that have a Java body. */
@Mixin(FrostWorld.class)
abstract class FrostWorldMixin {
	/** Cancels a call: blocks with id 666 are never placed. */
	@Inject(method = "setBlock", at = @At("HEAD"), cancellable = true)
	private void frostTest$cancel(int x, int y, int z, int id, CallbackInfo info) {
		if (id == 666) {
			info.cancel();
		}
	}

	/** Changes an argument: id 100 becomes 101. */
	@ModifyVariable(method = "setBlock", at = @At("HEAD"), argsOnly = true, ordinal = 3)
	private int frostTest$changeId(int id) {
		return id == 100 ? 101 : id;
	}

	/** Changes a result: a block with id 200 reads as 201. */
	@Inject(method = "getBlock", at = @At("RETURN"), cancellable = true)
	private void frostTest$changeResult(int x, int y, int z, CallbackInfoReturnable<Integer> info) {
		if (info.getReturnValue() == 200) {
			info.setReturnValue(201);
		}
	}

	/** Replaces one call inside a body: columns are built from id + 1. */
	@Redirect(method = "fillColumn", at = @At(value = "INVOKE",
			target = "Ldev/frostclient/engine/api/FrostWorld;setBlock(IIII)V"))
	private void frostTest$redirect(FrostWorld world, int x, int y, int z, int id) {
		world.setBlock(x, y, z, id + 1);
	}
}
