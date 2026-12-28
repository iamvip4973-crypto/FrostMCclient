package dev.frostclient.client.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

import net.minecraft.client.Minecraft;

import dev.frostclient.client.FrostRuntime;

/**
 * Target: the end of {@code Minecraft#runTick(boolean)}, the body of the game loop.
 *
 * <p>Why a mixin: Frost Core measures the time from the end of one frame to the end of the next,
 * with everything a player waits for: ticks, rendering, the buffer swap and the frame limiter.
 * This is where vanilla measures its own frame time graph. Fabric API has no event for it; its
 * render events and the HUD callback run in the middle of a frame and only while a world is
 * shown. Observes only.
 */
@Mixin(Minecraft.class)
abstract class MinecraftMixin {
	@Inject(method = "runTick", at = @At("RETURN"))
	private void frost$frameEnd(boolean advanceGameTime, CallbackInfo ci) {
		FrostRuntime runtime = FrostRuntime.get();
		if (runtime != null) {
			runtime.onFrameEnd();
		}
	}
}
