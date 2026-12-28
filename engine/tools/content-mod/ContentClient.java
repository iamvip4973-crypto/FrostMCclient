package dev.frostclient.testcontent;

import com.mojang.blaze3d.platform.InputConstants;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.keymapping.v1.KeyMappingHelper;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElementRegistry;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.components.EditBox;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.world.phys.BlockHitResult;

/** What Frost's test mod shows: a line on the screen, and a page that opens with K. */
public final class ContentClient implements ClientModInitializer {
	private static int clicks;

	@Override
	public void onInitializeClient() {
		KeyMapping key = KeyMappingHelper.registerKeyMapping(new KeyMapping("key.frosttest.page", InputConstants.KEY_K, KeyMapping.Category.MISC));
		ClientTickEvents.END_CLIENT_TICK.register(game -> {
			while (key.consumeClick()) {
				game.gui.setScreen(new Page());
			}
		});
		HudElementRegistry.addLast(Identifier.fromNamespaceAndPath("frosttest", "line"), ContentClient::draw);
	}

	private static void draw(GuiGraphicsExtractor to) {
		Minecraft game = Minecraft.getInstance();
		LocalPlayer player = game.player;
		if (player == null) {
			return;
		}
		String looksAt = game.hitResult instanceof BlockHitResult hit ? game.level.getBlockState(hit.getBlockPos()).getBlock().getName().getString() : "nothing";
		to.fill(4, 100, 190, 136, 0x80102030);
		to.text(game.font, "Frost test: %.2f %.2f %.2f".formatted(player.getX(), player.getY(), player.getZ()), 8, 104, 0xFFA0E0FF);
		to.text(game.font, "looks at " + looksAt, 8, 114, 0xFFFFFFFF);
		to.text(game.font, clicks + " clicks", 8, 124, 0xFFFFFFFF);
		to.item(player.getMainHandItem(), 170, 118);
	}

	private static final class Page extends Screen {
		private Page() {
			super(Component.literal("Frost test page"));
		}

		@Override
		protected void init() {
			addRenderableWidget(Button.builder(Component.literal("Count"), button -> clicks++).bounds(20, 40, 100, 20).build());
			addRenderableWidget(new EditBox(font, 20, 70, 100, 20, Component.literal("Text")));
		}
	}
}
