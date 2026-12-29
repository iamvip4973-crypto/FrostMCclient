package dev.frostclient.guest.mixin;

import dev.frostclient.guest.Guest;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.block.Block;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Sounds and particles that blocks and creatures of mods make without the server. Frost makes those of Minecraft. */
@Mixin(ClientLevel.class)
abstract class ClientLevelMixin {
	private static final String ANIMATE = "Lnet/minecraft/world/level/block/Block;animateTick(Lnet/minecraft/world/level/block/state/BlockState;"
			+ "Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/util/RandomSource;)V";

	@Inject(method = "doAnimateTick", at = @At(value = "INVOKE", target = ANIMATE))
	private void frost$blockActs(int x, int y, int z, int reach, RandomSource random, Block marker, BlockPos.MutableBlockPos at, CallbackInfo info) {
		Guest.acts(BuiltInRegistries.BLOCK.getKey(((ClientLevel) (Object) this).getBlockState(at).getBlock()).toString());
	}

	@Inject(method = "doAnimateTick", at = @At(value = "INVOKE", target = ANIMATE, shift = At.Shift.AFTER))
	private void frost$blockRests(CallbackInfo info) {
		Guest.rests();
	}

	@Inject(method = "tickNonPassenger", at = @At("HEAD"))
	private void frost$creatureActs(Entity creature, CallbackInfo info) {
		Guest.acts(BuiltInRegistries.ENTITY_TYPE.getKey(creature.getType()).toString());
	}

	@Inject(method = "tickNonPassenger", at = @At("RETURN"))
	private void frost$creatureRests(CallbackInfo info) {
		Guest.rests();
	}

	@Inject(method = "doAddParticle", at = @At("HEAD"))
	private void frost$particle(ParticleOptions what, boolean far, boolean always, double x, double y, double z, double vx, double vy, double vz, CallbackInfo info) {
		Guest.particle(what, far, always, x, y, z, vx, vy, vz);
	}

	@Inject(method = "playSound", at = @At("HEAD"))
	private void frost$sound(double x, double y, double z, SoundEvent what, SoundSource source, float volume, float pitch, boolean late, long seed, CallbackInfo info) {
		Guest.sound(what, source, x, y, z, volume, pitch);
	}
}
