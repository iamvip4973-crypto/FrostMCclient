package dev.frostclient.core;

import java.util.ArrayList;
import java.util.List;
import java.util.Set;

import dev.frostclient.core.event.ClientTickEvent;
import dev.frostclient.core.module.Module;
import dev.frostclient.core.module.ModuleCategory;
import dev.frostclient.core.module.ModuleContext;
import dev.frostclient.core.module.ModuleInfo;
import dev.frostclient.core.setting.BooleanSetting;
import dev.frostclient.core.setting.IntSetting;

/** Configurable module for tests: records lifecycle calls and can be told to throw. */
public final class TestModule extends Module {
	public final List<String> calls = new ArrayList<>();
	public final IntSetting number;
	public final BooleanSetting flag;
	public boolean failOnEnable;
	public boolean failOnDisable;
	public boolean failOnTick;
	public int ticks;
	public boolean resourceClosed;

	public TestModule(String id, String... dependencies) {
		this(id, false, dependencies);
	}

	@SuppressWarnings("this-escape")
	public TestModule(String id, boolean enabledByDefault, String... dependencies) {
		super(new ModuleInfo(id, "Test " + id, "Test module.", ModuleCategory.UTILITY, Set.of(dependencies),
				enabledByDefault));
		number = add(new IntSetting("number", "Number", "A number.", 5, 0, 10));
		flag = add(new BooleanSetting("flag", "Flag", "A flag.", false));
	}

	@Override
	protected void onEnable(ModuleContext context) throws Exception {
		calls.add("enable");
		resourceClosed = false;
		context.subscribe(ClientTickEvent.class, e -> {
			ticks++;
			if (failOnTick) {
				throw new IllegalStateException("tick boom");
			}
		});
		context.onCleanup(() -> resourceClosed = true);
		if (failOnEnable) {
			throw new IllegalStateException("enable boom");
		}
	}

	@Override
	protected void onDisable() throws Exception {
		calls.add("disable");
		if (failOnDisable) {
			throw new IllegalStateException("disable boom");
		}
	}
}
