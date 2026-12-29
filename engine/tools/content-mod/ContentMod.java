package dev.frostclient.testcontent;

import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.creativetab.v1.CreativeModeTabEvents;
import net.fabricmc.fabric.api.creativetab.v1.FabricCreativeModeTab;
import net.fabricmc.fabric.api.object.builder.v1.entity.FabricDefaultAttributeRegistry;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.animal.cow.Cow;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.RotatedPillarBlock;
import net.minecraft.world.level.block.SlabBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.FlowingFluid;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FluidState;

/** Frost's own test mod with new blocks, an item and a creature. That it works says nothing about other mods. */
public final class ContentMod implements ModInitializer {
	private static final String ID = "frosttest";
	static final EntityType<Cow> COW = EntityType.Builder.of(Cow::new, MobCategory.CREATURE).sized(0.9F, 1.4F)
			.build(ResourceKey.create(Registries.ENTITY_TYPE, id("ice_cow")));

	private static final Slush SLUSH = Registry.register(BuiltInRegistries.FLUID, id("slush"), new Slush());
	private static final LiquidBlock SLUSH_BLOCK = new LiquidBlock(SLUSH, properties("slush").noCollision().replaceable().liquid()) { };

	@Override
	public void onInitialize() {
		block("slush", SLUSH_BLOCK);
		block("ice_lamp", new Block(properties("ice_lamp").lightLevel(state -> 12)));
		block("ice_pillar", new RotatedPillarBlock(properties("ice_pillar")));
		block("ice_slab", new SlabBlock(properties("ice_slab")));
		Registry.register(BuiltInRegistries.ENTITY_TYPE, id("ice_cow"), COW);
		FabricDefaultAttributeRegistry.register(COW, Cow.createAttributes());
		ResourceKey<Item> shard = ResourceKey.create(Registries.ITEM, id("shard"));
		Item item = Registry.register(BuiltInRegistries.ITEM, shard, new Item(new Item.Properties().setId(shard)));
		CreativeModeTab tab = FabricCreativeModeTab.builder().icon(() -> new ItemStack(item)).title(Component.translatable("itemGroup.frosttest")).build();
		ResourceKey<CreativeModeTab> all = ResourceKey.create(Registries.CREATIVE_MODE_TAB, id("all"));
		Registry.register(BuiltInRegistries.CREATIVE_MODE_TAB, all, tab);
		CreativeModeTabEvents.modifyOutputEvent(all).register(output -> BuiltInRegistries.ITEM.stream()
				.filter(i -> BuiltInRegistries.ITEM.getKey(i).getNamespace().equals(ID)).forEach(i -> output.accept(new ItemStack(i))));
	}

	static Identifier id(String name) {
		return Identifier.fromNamespaceAndPath(ID, name);
	}

	private static BlockBehaviour.Properties properties(String name) {
		return BlockBehaviour.Properties.of().strength(1.5F).setId(ResourceKey.create(Registries.BLOCK, id(name)));
	}

	/** A fluid that runs as far as water. */
	private static final class Slush extends FlowingFluid {
		private Slush() {
			super(Fluid.Properties.of());
		}

		@Override
		protected boolean canConvertToSource(ServerLevel level) {
			return false;
		}

		@Override
		protected int getSlopeFindDistance(LevelReader level) {
			return 4;
		}

		@Override
		protected int getDropOff(LevelReader level) {
			return 1;
		}

		@Override
		public int getTickDelay(LevelReader level) {
			return 5;
		}

		@Override
		protected boolean canBeReplacedWith(FluidState state, BlockGetter level, BlockPos at, FluidState by, Direction from) {
			return false;
		}

		@Override
		protected BlockState createLegacyBlock(FluidState state) {
			return SLUSH_BLOCK.defaultBlockState().setValue(LiquidBlock.LEVEL, getLegacyLevel(state));
		}
	}

	private static void block(String name, Block block) {
		Registry.register(BuiltInRegistries.BLOCK, id(name), block);
		Item.Properties item = new Item.Properties().useBlockDescriptionPrefix().setId(ResourceKey.create(Registries.ITEM, id(name)));
		Registry.register(BuiltInRegistries.ITEM, id(name), new BlockItem(block, item));
	}
}
