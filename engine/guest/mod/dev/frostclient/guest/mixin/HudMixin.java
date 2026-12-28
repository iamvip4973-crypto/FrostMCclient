package dev.frostclient.guest.mixin;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.GuiPipeline;
import net.minecraft.client.gui.Hud;
import net.minecraft.resources.Identifier;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.Redirect;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Frost has its own of all these. Only the innermost parts are left out, because Fabric lets mods draw around each of them.
 * Of the bars and the hotbar only the drawing itself, because mods add to them from within, before and after.
 */
@Mixin(value = Hud.class, priority = 2000)
abstract class HudMixin {
	private static final String BEGIN = "Lnet/minecraft/client/gui/GuiGraphicsExtractor;blitSprite(Lnet/minecraft/client/gui/GuiPipeline;Lnet/minecraft/resources/Identifier;";
	private static final String SPRITE = BEGIN + "IIII)V";
	private static final String PART = BEGIN + "IIIIIIII)V";

	@Inject(method = {"extractBossOverlay", "extractDebugOverlay", "extractCameraOverlays", "extractSleepOverlay", "extractOverlayMessage",
			"extractTitle", "extractChat", "extractScoreboardSidebar", "extractCrosshair", "extractEffects", "extractSlot", "extractSelectedItemName",
			"extractHeart", "extractDemoOverlay", "extractSavingIndicator"}, at = @At("HEAD"), cancellable = true)
	private void frost$hasItsOwn(CallbackInfo info) {
		info.cancel();
	}

	@Redirect(method = {"extractItemHotbar", "extractVehicleHealth", "extractFood", "extractAirBubbles"}, at = @At(value = "INVOKE", target = SPRITE))
	private void frost$hasThePicture(GuiGraphicsExtractor to, GuiPipeline pipeline, Identifier picture, int x, int y, int width, int height) {
	}

	@Redirect(method = "extractItemHotbar", at = @At(value = "INVOKE", target = PART))
	private void frost$hasThePart(GuiGraphicsExtractor to, GuiPipeline pipeline, Identifier picture, int wholeWidth, int wholeHeight, int u, int v, int x, int y,
			int width, int height) {
	}

	@Redirect(method = "extractArmor", at = @At(value = "INVOKE", target = SPRITE))
	private static void frost$hasTheArmor(GuiGraphicsExtractor to, GuiPipeline pipeline, Identifier picture, int x, int y, int width, int height) {
	}
}
