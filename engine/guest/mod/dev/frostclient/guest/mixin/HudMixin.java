package dev.frostclient.guest.mixin;

import net.minecraft.client.gui.GuiGraphicsExtractor;
//? 26.4..
import net.minecraft.client.gui.GuiPipeline;
//? 26.3..26.4
//import com.mojang.renderpearl.api.pipeline.RenderPipeline;
//? ..26.3
//import com.mojang.blaze3d.pipeline.RenderPipeline;
//? 26.2..
import net.minecraft.client.gui.Hud;
//? ..26.2
//import net.minecraft.client.gui.Gui;
//? end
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
//? 26.2..
@Mixin(value = Hud.class, priority = 2000)
//? ..26.2
//@Mixin(value = Gui.class, priority = 2000)
//? end
abstract class HudMixin {
	//? 26.4..
	private static final String BEGIN = "Lnet/minecraft/client/gui/GuiGraphicsExtractor;blitSprite(Lnet/minecraft/client/gui/GuiPipeline;Lnet/minecraft/resources/Identifier;";
	//? 26.3..26.4
	//private static final String BEGIN = "Lnet/minecraft/client/gui/GuiGraphicsExtractor;blitSprite(Lcom/mojang/renderpearl/api/pipeline/RenderPipeline;Lnet/minecraft/resources/Identifier;";
	//? ..26.3
	//private static final String BEGIN = "Lnet/minecraft/client/gui/GuiGraphicsExtractor;blitSprite(Lcom/mojang/blaze3d/pipeline/RenderPipeline;Lnet/minecraft/resources/Identifier;";
	//? end
	private static final String SPRITE = BEGIN + "IIII)V";
	private static final String PART = BEGIN + "IIIIIIII)V";

	@Inject(method = {"extractBossOverlay", "extractDebugOverlay", "extractCameraOverlays", "extractSleepOverlay", "extractOverlayMessage",
			"extractTitle", "extractChat", "extractScoreboardSidebar", "extractCrosshair", "extractEffects", "extractSlot", "extractSelectedItemName",
			"extractHeart", "extractDemoOverlay", "extractSavingIndicator"}, at = @At("HEAD"), cancellable = true)
	private void frost$hasItsOwn(CallbackInfo info) {
		info.cancel();
	}

	@Redirect(method = {"extractItemHotbar", "extractVehicleHealth", "extractFood", "extractAirBubbles"}, at = @At(value = "INVOKE", target = SPRITE))
	//? 26.4..
	private void frost$hasThePicture(GuiGraphicsExtractor to, GuiPipeline pipeline, Identifier picture, int x, int y, int width, int height) {
	//? ..26.4
	//private void frost$hasThePicture(GuiGraphicsExtractor to, RenderPipeline pipeline, Identifier picture, int x, int y, int width, int height) {
	//? end
	}

	@Redirect(method = "extractItemHotbar", at = @At(value = "INVOKE", target = PART))
	//? 26.4..
	private void frost$hasThePart(GuiGraphicsExtractor to, GuiPipeline pipeline, Identifier picture, int wholeWidth, int wholeHeight, int u, int v, int x, int y,
	//? ..26.4
	//private void frost$hasThePart(GuiGraphicsExtractor to, RenderPipeline pipeline, Identifier picture, int wholeWidth, int wholeHeight, int u, int v, int x, int y,
	//? end
			int width, int height) {
	}

	@Redirect(method = "extractArmor", at = @At(value = "INVOKE", target = SPRITE))
	//? 26.4..
	private static void frost$hasTheArmor(GuiGraphicsExtractor to, GuiPipeline pipeline, Identifier picture, int x, int y, int width, int height) {
	//? ..26.4
	//private static void frost$hasTheArmor(GuiGraphicsExtractor to, RenderPipeline pipeline, Identifier picture, int x, int y, int width, int height) {
	//? end
	}
}
