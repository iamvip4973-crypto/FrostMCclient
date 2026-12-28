package dev.frostclient.client;

import static net.fabricmc.fabric.api.client.command.v2.ClientCommandManager.argument;
import static net.fabricmc.fabric.api.client.command.v2.ClientCommandManager.literal;

import java.util.List;
import java.util.function.Function;

import com.mojang.blaze3d.systems.RenderSystem;
import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.context.CommandContext;
import com.mojang.brigadier.suggestion.SuggestionProvider;

import net.fabricmc.fabric.api.client.command.v2.ClientCommandRegistrationCallback;
import net.fabricmc.fabric.api.client.command.v2.FabricClientCommandSource;
import net.minecraft.ChatFormatting;
import net.minecraft.commands.SharedSuggestionProvider;
import net.minecraft.network.chat.Component;

import dev.frostclient.core.keybind.KeybindConflict;
import dev.frostclient.core.module.Module;
import dev.frostclient.core.module.ModuleFailure;
import dev.frostclient.core.perf.PerformanceSnapshot;
import dev.frostclient.core.profile.Profile;
import dev.frostclient.core.setting.Keybind;
import dev.frostclient.core.setting.KeybindSetting;
import dev.frostclient.core.setting.Setting;
import dev.frostclient.nativebridge.NativeBridge;

/**
 * {@code /frost} client command: a temporary, text-only way to drive the module system until
 * the Frost UI exists (milestone 2 has no UI by design). Client-side only; nothing is sent to
 * the server.
 *
 * <pre>
 * /frost modules                         list modules, state and toggle key
 * /frost toggle|enable|disable &lt;module&gt;
 * /frost settings &lt;module&gt;               list settings with values and bounds
 * /frost set &lt;module&gt; &lt;setting&gt; &lt;value&gt;
 * /frost reset &lt;module&gt; [setting]
 * /frost bind &lt;module&gt; &lt;key|none&gt;       e.g. g, f6, key.mouse.4
 * /frost conflicts
 * /frost profile list|create|switch|rename|duplicate|delete ...
 * /frost diagnostics
 * /frost perf [start|stop|reset]         frame time, CPU and memory measurements
 * </pre>
 */
final class FrostCommands {
	private FrostCommands() {
	}

	static void register() {
		ClientCommandRegistrationCallback.EVENT.register((dispatcher, registryAccess) -> {
			FrostRuntime frost = FrostRuntime.get();
			if (frost != null) {
				build(frost, dispatcher);
			}
		});
	}

	private static void build(FrostRuntime frost, CommandDispatcher<FabricClientCommandSource> dispatcher) {
		SuggestionProvider<FabricClientCommandSource> moduleIds = (ctx, builder) -> SharedSuggestionProvider
				.suggest(frost.modules().all().stream().map(Module::id), builder);
		SuggestionProvider<FabricClientCommandSource> settingIds = (ctx, builder) -> {
			Module m = frost.modules().get(StringArgumentType.getString(ctx, "module"));
			return m == null ? builder.buildFuture()
					: SharedSuggestionProvider.suggest(m.settings().stream().map(Setting::id), builder);
		};
		SuggestionProvider<FabricClientCommandSource> profileNames = (ctx, builder) -> SharedSuggestionProvider
				.suggest(frost.profiles().list().stream().map(p -> quoteIfNeeded(p.name())), builder);

		dispatcher.register(
				literal("frost")
						.then(literal("modules").executes(ctx -> listModules(ctx, frost)))
						.then(literal("toggle").then(argument("module", StringArgumentType.word()).suggests(moduleIds)
								.executes(ctx -> moduleAction(ctx, frost, "toggle"))))
						.then(literal("enable").then(argument("module", StringArgumentType.word()).suggests(moduleIds)
								.executes(ctx -> moduleAction(ctx, frost, "enable"))))
						.then(literal("disable").then(argument("module", StringArgumentType.word()).suggests(moduleIds)
								.executes(ctx -> moduleAction(ctx, frost, "disable"))))
						.then(literal("settings").then(argument("module", StringArgumentType.word()).suggests(moduleIds)
								.executes(ctx -> listSettings(ctx, frost))))
						.then(literal("set").then(argument("module", StringArgumentType.word()).suggests(moduleIds)
								.then(argument("setting", StringArgumentType.word()).suggests(settingIds)
										.then(argument("value", StringArgumentType.greedyString())
												.executes(ctx -> setSetting(ctx, frost))))))
						.then(literal("reset").then(argument("module", StringArgumentType.word()).suggests(moduleIds)
								.executes(ctx -> reset(ctx, frost, false))
								.then(argument("setting", StringArgumentType.word()).suggests(settingIds)
										.executes(ctx -> reset(ctx, frost, true)))))
						.then(literal("bind").then(argument("module", StringArgumentType.word()).suggests(moduleIds)
								.then(argument("key", StringArgumentType.greedyString())
										.executes(ctx -> bind(ctx, frost)))))
						.then(literal("conflicts").executes(ctx -> conflicts(ctx, frost)))
						.then(literal("diagnostics").executes(ctx -> diagnostics(ctx, frost)))
						.then(literal("perf").executes(ctx -> performance(ctx, frost))
								.then(literal("start").executes(ctx -> {
									frost.setPerformanceDiagnostics(true);
									info(ctx, "Measuring. See the results with /frost perf");
									return 1;
								}))
								.then(literal("stop").executes(ctx -> {
									frost.setPerformanceDiagnostics(false);
									info(ctx, frost.performance().isRunning() ? "Still running: a module uses it" : "Measuring stopped");
									return 1;
								}))
								.then(literal("reset").executes(ctx -> {
									frost.performance().reset();
									info(ctx, "Measurements start again");
									return 1;
								})))
						.then(literal("profile")
								.then(literal("list").executes(ctx -> listProfiles(ctx, frost)))
								.then(literal("create").then(argument("name", StringArgumentType.string())
										.executes(ctx -> profileAction(ctx, frost, f -> "Created profile "
												+ f.profiles().create(StringArgumentType.getString(ctx, "name")).name()))))
								.then(literal("switch").then(argument("name", StringArgumentType.string()).suggests(profileNames)
										.executes(ctx -> profileAction(ctx, frost, f -> {
											f.profiles().switchTo(StringArgumentType.getString(ctx, "name"));
											return "Switched to profile " + f.profiles().active().name();
										}))))
								.then(literal("rename").then(argument("name", StringArgumentType.string()).suggests(profileNames)
										.then(argument("new_name", StringArgumentType.string())
												.executes(ctx -> profileAction(ctx, frost, f -> {
													f.profiles().rename(StringArgumentType.getString(ctx, "name"),
															StringArgumentType.getString(ctx, "new_name"));
													return "Renamed profile to " + StringArgumentType.getString(ctx, "new_name");
												})))))
								.then(literal("duplicate").then(argument("name", StringArgumentType.string()).suggests(profileNames)
										.then(argument("new_name", StringArgumentType.string())
												.executes(ctx -> profileAction(ctx, frost, f -> "Created profile "
														+ f.profiles().duplicate(StringArgumentType.getString(ctx, "name"),
																StringArgumentType.getString(ctx, "new_name")).name())))))
								.then(literal("delete").then(argument("name", StringArgumentType.string()).suggests(profileNames)
										.executes(ctx -> profileAction(ctx, frost, f -> {
											f.profiles().delete(StringArgumentType.getString(ctx, "name"));
											return "Deleted profile " + StringArgumentType.getString(ctx, "name");
										}))))));
	}

	private static int listModules(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost) {
		info(ctx, "Frost modules (profile " + frost.profiles().active().name() + "):");
		for (Module m : frost.modules().all()) {
			ChatFormatting colour = switch (m.state()) {
				case ENABLED -> ChatFormatting.AQUA;
				case FAILED -> ChatFormatting.RED;
				case DISABLED -> ChatFormatting.GRAY;
			};
			ctx.getSource().sendFeedback(Component.literal(" " + m.id() + "  " + m.info().name() + "  ["
					+ m.state().name().toLowerCase(java.util.Locale.ROOT) + "]  key: "
					+ MinecraftKeys.describe(m.toggleKey().value())).withStyle(colour));
		}
		return 1;
	}

	private static int moduleAction(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost, String action) {
		Module m = module(ctx, frost);
		if (m == null) {
			return 0;
		}
		switch (action) {
			case "enable" -> frost.modules().enable(m.id());
			case "disable" -> frost.modules().disable(m.id());
			default -> frost.modules().toggle(m.id());
		}
		info(ctx, m.info().name() + " is now " + m.state().name().toLowerCase(java.util.Locale.ROOT));
		return 1;
	}

	private static int listSettings(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost) {
		Module m = module(ctx, frost);
		if (m == null) {
			return 0;
		}
		info(ctx, m.info().name() + ": " + m.info().description());
		for (Setting<?> s : m.settings()) {
			String value = s instanceof KeybindSetting k ? MinecraftKeys.describe(k.value()) : s.format();
			ctx.getSource().sendFeedback(Component.literal(" " + s.id() + " = " + value + (s.isDefault() ? "" : " (changed)")
					+ "  " + s.description()).withStyle(ChatFormatting.GRAY));
		}
		return 1;
	}

	@SuppressWarnings("unchecked")
	private static int setSetting(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost) {
		Module m = module(ctx, frost);
		Setting<?> found = m == null ? null : setting(ctx, m);
		if (found == null) {
			return 0;
		}
		String text = StringArgumentType.getString(ctx, "value");
		try {
			if (found instanceof KeybindSetting keybind) {
				keybind.set(MinecraftKeys.parse(text));
			} else {
				Setting<Object> s = (Setting<Object>) found;
				s.set(s.parseText(text));
			}
		} catch (IllegalArgumentException e) {
			error(ctx, e.getMessage());
			return 0;
		}
		info(ctx, m.id() + "/" + found.id() + " = " + found.format());
		return 1;
	}

	private static int reset(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost, boolean single) {
		Module m = module(ctx, frost);
		if (m == null) {
			return 0;
		}
		if (single) {
			Setting<?> s = setting(ctx, m);
			if (s == null) {
				return 0;
			}
			s.reset();
		} else {
			m.settings().forEach(Setting::reset);
		}
		info(ctx, "Reset " + (single ? m.id() + "/" + StringArgumentType.getString(ctx, "setting") : "all settings of " + m.id()));
		return 1;
	}

	private static int bind(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost) {
		Module m = module(ctx, frost);
		if (m == null) {
			return 0;
		}
		Keybind key;
		try {
			key = MinecraftKeys.parse(StringArgumentType.getString(ctx, "key"));
		} catch (IllegalArgumentException e) {
			error(ctx, e.getMessage());
			return 0;
		}
		m.toggleKey().set(key);
		info(ctx, m.info().name() + " toggle key: " + MinecraftKeys.describe(key));
		List<String> others = frost.keybinds().usersOf(key, m.toggleKey());
		if (!others.isEmpty()) {
			ctx.getSource().sendFeedback(Component.literal("Warning: also used by " + String.join(", ", others)
					+ ". Both will react to the key.").withStyle(ChatFormatting.YELLOW));
		}
		return 1;
	}

	private static int conflicts(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost) {
		List<KeybindConflict> conflicts = frost.keybinds().conflicts();
		boolean any = false;
		for (KeybindConflict c : conflicts) {
			if (c.owners().stream().noneMatch(o -> !o.startsWith("Minecraft: "))) {
				continue; // conflicts purely between vanilla mappings are vanilla's business
			}
			any = true;
			ctx.getSource().sendFeedback(Component.literal(MinecraftKeys.describe(c.key()) + ": "
					+ String.join(", ", c.owners())).withStyle(ChatFormatting.YELLOW));
		}
		if (!any) {
			info(ctx, "No Frost keybind conflicts.");
		}
		return 1;
	}

	private static int diagnostics(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost) {
		NativeBridge bridge = NativeBridge.get();
		info(ctx, "Native core: " + (bridge.isNativeActive() ? "rust " + bridge.core().version() : "java fallback")
				+ " (" + bridge.loadDetail() + ")");
		info(ctx, "Config: " + frost.profiles().root() + ", profile " + frost.profiles().active());
		for (String note : frost.configNotes()) {
			ctx.getSource().sendFeedback(Component.literal(" config: " + note).withStyle(ChatFormatting.YELLOW));
		}
		List<ModuleFailure> failures = frost.modules().failures();
		if (failures.isEmpty()) {
			info(ctx, "No module failures this session.");
		}
		for (ModuleFailure f : failures) {
			ctx.getSource().sendFeedback(Component.literal(" " + f.time() + " " + f.summary()).withStyle(ChatFormatting.RED));
		}
		return 1;
	}

	private static int performance(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost) {
		if (!frost.performance().isRunning()) {
			info(ctx, "Performance measuring is off. Start it with /frost perf start");
			return 0;
		}
		PerformanceSnapshot snapshot = frost.performance().snapshot();
		if (snapshot == null) {
			info(ctx, "The first result needs a second");
			return 0;
		}
		snapshot.describe().forEach(line -> info(ctx, line));
		// Hardware is not a measurement, so it is read here and not by the monitor.
		String cpu = NativeBridge.get().core().cpuName();
		info(ctx, "Hardware: " + (cpu.isEmpty() ? "unknown processor" : cpu) + ", "
				+ Runtime.getRuntime().availableProcessors() + " threads; "
				+ RenderSystem.getDevice().getRenderer() + "; " + RenderSystem.getDevice().getVersion());
		return 1;
	}

	private static int listProfiles(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost) {
		for (Profile p : frost.profiles().list()) {
			boolean active = p == frost.profiles().active();
			ctx.getSource().sendFeedback(Component.literal((active ? "> " : "  ") + p.name() + " (" + p.id() + ")")
					.withStyle(active ? ChatFormatting.AQUA : ChatFormatting.GRAY));
		}
		return 1;
	}

	private static int profileAction(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost,
			Function<FrostRuntime, String> action) {
		try {
			info(ctx, action.apply(frost));
			return 1;
		} catch (IllegalArgumentException | IllegalStateException e) {
			error(ctx, e.getMessage());
			return 0;
		}
	}

	private static Module module(CommandContext<FabricClientCommandSource> ctx, FrostRuntime frost) {
		String id = StringArgumentType.getString(ctx, "module");
		Module m = frost.modules().get(id);
		if (m == null) {
			error(ctx, "Unknown module '" + id + "'. Try /frost modules");
		}
		return m;
	}

	private static Setting<?> setting(CommandContext<FabricClientCommandSource> ctx, Module m) {
		String id = StringArgumentType.getString(ctx, "setting");
		Setting<?> s = m.setting(id);
		if (s == null) {
			error(ctx, "Module " + m.id() + " has no setting '" + id + "'. Try /frost settings " + m.id());
		}
		return s;
	}

	private static String quoteIfNeeded(String name) {
		return name.matches("[A-Za-z0-9_.+-]+") ? name : "\"" + name + "\"";
	}

	private static void info(CommandContext<FabricClientCommandSource> ctx, String message) {
		ctx.getSource().sendFeedback(Component.literal(message).withStyle(ChatFormatting.AQUA));
	}

	private static void error(CommandContext<FabricClientCommandSource> ctx, String message) {
		ctx.getSource().sendError(Component.literal(message));
	}
}
