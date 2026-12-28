package dev.frostclient.testcontent;

import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.creativetab.v1.CreativeModeTabEvents;
import net.fabricmc.fabric.api.creativetab.v1.FabricCreativeModeTab;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.RotatedPillarBlock;
import net.minecraft.world.level.block.SlabBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;

/** Frost's own test mod with new blocks and an item. That it works says nothing about other mods. */
public final class ContentMod implements ModInitializer {
	private static final String ID = "frosttest";

	@Override
	public void onInitialize() {
		block("ice_lamp", new Block(properties("ice_lamp").lightLevel(state -> 12)));
		block("ice_pillar", new RotatedPillarBlock(properties("ice_pillar")));
		block("ice_slab", new SlabBlock(properties("ice_slab")));
		ResourceKey<Item> shard = ResourceKey.create(Registries.ITEM, id("shard"));
		Item item = Registry.register(BuiltInRegistries.ITEM, shard, new Item(new Item.Properties().setId(shard)));
		CreativeModeTab tab = FabricCreativeModeTab.builder().icon(() -> new ItemStack(item)).title(Component.translatable("itemGroup.frosttest")).build();
		ResourceKey<CreativeModeTab> all = ResourceKey.create(Registries.CREATIVE_MODE_TAB, id("all"));
		Registry.register(BuiltInRegistries.CREATIVE_MODE_TAB, all, tab);
		CreativeModeTabEvents.modifyOutputEvent(all).register(output -> BuiltInRegistries.ITEM.stream()
				.filter(i -> BuiltInRegistries.ITEM.getKey(i).getNamespace().equals(ID)).forEach(i -> output.accept(new ItemStack(i))));
	}

	private static Identifier id(String name) {
		return Identifier.fromNamespaceAndPath(ID, name);
	}

	private static BlockBehaviour.Properties properties(String name) {
		return BlockBehaviour.Properties.of().strength(1.5F).setId(ResourceKey.create(Registries.BLOCK, id(name)));
	}

	private static void block(String name, Block block) {
		Registry.register(BuiltInRegistries.BLOCK, id(name), block);
		Item.Properties item = new Item.Properties().useBlockDescriptionPrefix().setId(ResourceKey.create(Registries.ITEM, id(name)));
		Registry.register(BuiltInRegistries.ITEM, id(name), new BlockItem(block, item));
	}
}
