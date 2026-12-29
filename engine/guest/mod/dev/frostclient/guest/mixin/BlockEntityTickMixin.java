package dev.frostclient.guest.mixin;

import dev.frostclient.guest.Guest;
import net.minecraft.world.level.block.entity.TickingBlockEntity;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Tells whose sounds and particles come next: those of a block that remembers things, such as a cooking pot. */
@Mixin(targets = "net.minecraft.world.level.chunk.LevelChunk$BoundTickingBlockEntity")
abstract class BlockEntityTickMixin {
	@Inject(method = "tick", at = @At("HEAD"))
	private void frost$acts(CallbackInfo info) {
		Guest.acts(((TickingBlockEntity) this).getType());
	}

	@Inject(method = "tick", at = @At("RETURN"))
	private void frost$rests(CallbackInfo info) {
		Guest.rests();
	}
}
