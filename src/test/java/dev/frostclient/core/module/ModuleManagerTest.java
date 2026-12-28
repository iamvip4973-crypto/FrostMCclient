package dev.frostclient.core.module;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;

import org.junit.jupiter.api.Test;

import dev.frostclient.core.TestModule;
import dev.frostclient.core.event.ClientTickEvent;
import dev.frostclient.core.event.Subscription;

class ModuleManagerTest {
	private final ModuleManager manager = new ModuleManager(() -> true);

	@Test
	void enableAndDisableRunLifecycleAndCleanUp() {
		TestModule m = manager.register(new TestModule("alpha"));
		assertEquals(ModuleState.DISABLED, m.state());

		assertTrue(manager.enable("alpha"));
		assertEquals(ModuleState.ENABLED, m.state());
		assertTrue(m.isWanted());
		assertEquals(1, manager.bus().listenerCount(ClientTickEvent.class));
		manager.bus().post(ClientTickEvent.INSTANCE);
		assertEquals(1, m.ticks);

		manager.disable("alpha");
		assertEquals(ModuleState.DISABLED, m.state());
		assertFalse(m.isWanted());
		assertEquals(List.of("enable", "disable"), m.calls);
		assertTrue(m.resourceClosed);
		assertEquals(0, manager.bus().totalListenerCount());
		manager.bus().post(ClientTickEvent.INSTANCE);
		assertEquals(1, m.ticks);
	}

	@Test
	void throwingPreferenceListenerDoesNotBreakOthersOrTheAction() {
		TestModule m = manager.register(new TestModule("alpha"));
		List<Boolean> seen = new ArrayList<>();
		manager.addListener(new ModuleListener() {
			@Override
			public void onWantedChanged(Module module, boolean wanted) {
				throw new IllegalStateException("boom");
			}
		});
		manager.addListener(new ModuleListener() {
			@Override
			public void onWantedChanged(Module module, boolean wanted) {
				seen.add(wanted);
			}
		});
		assertTrue(manager.enable("alpha"));
		assertTrue(m.isEnabled());
		assertEquals(List.of(true), seen);
	}

	@Test
	void enablingTwiceDoesNotDuplicateSubscriptions() {
		TestModule m = manager.register(new TestModule("alpha"));
		manager.enable("alpha");
		manager.enable("alpha");
		assertEquals(List.of("enable"), m.calls);
		assertEquals(1, manager.bus().totalListenerCount());
		manager.disable("alpha");
		manager.enable("alpha");
		assertEquals(1, manager.bus().totalListenerCount());
	}

	@Test
	void duplicateIdsAreRejected() {
		manager.register(new TestModule("alpha"));
		IllegalArgumentException e = assertThrows(IllegalArgumentException.class,
				() -> manager.register(new TestModule("alpha")));
		assertTrue(e.getMessage().contains("duplicate module id 'alpha'"));
		assertEquals(1, manager.all().size());
	}

	@Test
	void invalidIdsAreRejected() {
		assertThrows(IllegalArgumentException.class, () -> new TestModule("Bad Id"));
		assertThrows(IllegalArgumentException.class, () -> new TestModule("self", "self"));
	}

	@Test
	void unknownModuleIsAnError() {
		assertThrows(IllegalArgumentException.class, () -> manager.enable("nope"));
		assertNull(manager.get("nope"));
	}

	@Test
	void enablingEnablesDependenciesFirst() {
		TestModule base = manager.register(new TestModule("base"));
		TestModule top = manager.register(new TestModule("top", "base"));
		List<String> order = new ArrayList<>();
		manager.addListener(new ModuleListener() {
			@Override
			public void onStateChanged(Module module, ModuleState oldState, ModuleState newState) {
				order.add(module.id() + ":" + newState);
			}
		});
		assertTrue(manager.enable("top"));
		assertEquals(List.of("base:ENABLED", "top:ENABLED"), order);
		assertTrue(base.isWanted());
		assertTrue(top.isEnabled());
	}

	@Test
	void disablingDependencyDisablesDependentsFirst() {
		TestModule base = manager.register(new TestModule("base"));
		TestModule top = manager.register(new TestModule("top", "base"));
		manager.enable("top");
		List<String> order = new ArrayList<>();
		manager.addListener(new ModuleListener() {
			@Override
			public void onStateChanged(Module module, ModuleState oldState, ModuleState newState) {
				order.add(module.id() + ":" + newState);
			}
		});
		manager.disable("base");
		assertEquals(List.of("top:DISABLED", "base:DISABLED"), order);
		assertFalse(top.isWanted());
		assertFalse(base.isEnabled());
	}

	@Test
	void missingDependencyPreventsEnable() {
		TestModule m = manager.register(new TestModule("lonely", "ghost"));
		assertFalse(manager.enable("lonely"));
		assertEquals(ModuleState.DISABLED, m.state());
		assertEquals(List.of("module 'lonely' depends on unknown module 'ghost'"), manager.validateDependencies());
	}

	@Test
	void dependencyCycleIsDetectedAndDoesNotRecurseForever() {
		manager.register(new TestModule("a", "b"));
		manager.register(new TestModule("b", "a"));
		assertEquals(2, manager.validateDependencies().size());
		assertFalse(manager.enable("a"));
	}

	@Test
	void failureDuringEnableIsIsolatedAndCleanedUp() {
		TestModule bad = manager.register(new TestModule("bad"));
		TestModule good = manager.register(new TestModule("good"));
		bad.failOnEnable = true;
		List<ModuleFailure> reported = new ArrayList<>();
		manager.addListener(new ModuleListener() {
			@Override
			public void onFailure(ModuleFailure failure) {
				reported.add(failure);
			}
		});

		assertFalse(manager.enable("bad"));
		assertTrue(manager.enable("good"));

		assertEquals(ModuleState.FAILED, bad.state());
		assertTrue(bad.isWanted(), "a failure must not change the user's preference");
		assertTrue(bad.resourceClosed, "resources registered before the failure are released");
		assertEquals(List.of("enable", "disable"), bad.calls);
		assertEquals(1, manager.bus().totalListenerCount(), "only the good module's listener remains");
		assertEquals(1, reported.size());
		assertEquals(ModuleFailure.Phase.ENABLE, reported.get(0).phase());
		assertTrue(reported.get(0).summary().contains("bad failed during enable: IllegalStateException: enable boom"));
		assertEquals(reported, manager.failures());
	}

	@Test
	void failingListenerDisablesOnlyItsModule() {
		TestModule bad = manager.register(new TestModule("bad"));
		TestModule good = manager.register(new TestModule("good"));
		manager.enable("bad");
		manager.enable("good");
		bad.failOnTick = true;

		manager.bus().post(ClientTickEvent.INSTANCE);
		manager.bus().post(ClientTickEvent.INSTANCE);

		assertEquals(ModuleState.FAILED, bad.state());
		assertEquals(1, bad.ticks, "a failed module receives no further events");
		assertEquals(2, good.ticks);
		assertTrue(good.isEnabled());
		ModuleFailure f = manager.failures().get(0);
		assertEquals(ModuleFailure.Phase.EVENT, f.phase());
		assertEquals("ClientTickEvent", f.detail());
	}

	@Test
	void failureDisablesDependentsButKeepsTheirPreference() {
		TestModule base = manager.register(new TestModule("base"));
		TestModule top = manager.register(new TestModule("top", "base"));
		manager.enable("top");
		base.failOnTick = true;
		manager.bus().post(ClientTickEvent.INSTANCE);
		assertEquals(ModuleState.FAILED, base.state());
		assertEquals(ModuleState.DISABLED, top.state());
		assertTrue(top.isWanted());
	}

	@Test
	void failedModuleCanBeRetried() {
		TestModule m = manager.register(new TestModule("flaky"));
		m.failOnEnable = true;
		assertFalse(manager.enable("flaky"));
		m.failOnEnable = false;
		assertTrue(manager.enable("flaky"));
		assertEquals(ModuleState.ENABLED, m.state());
	}

	@Test
	void failureInDisableIsRecordedAndModuleStillTurnsOff() {
		TestModule m = manager.register(new TestModule("sticky"));
		manager.enable("sticky");
		m.failOnDisable = true;
		manager.disable("sticky");
		assertEquals(ModuleState.DISABLED, m.state());
		assertTrue(m.resourceClosed);
		assertEquals(0, manager.bus().totalListenerCount());
		assertEquals(ModuleFailure.Phase.DISABLE, manager.failures().get(0).phase());
	}

	@Test
	void contextCannotBeUsedAfterDisable() {
		ModuleContext[] saved = new ModuleContext[1];
		Module m = manager.register(new Module(ModuleInfo.of("ctx", "Ctx", "", ModuleCategory.UTILITY, false)) {
			@Override
			protected void onEnable(ModuleContext context) {
				saved[0] = context;
			}
		});
		manager.enable(m.id());
		manager.disable(m.id());
		assertThrows(IllegalStateException.class, () -> saved[0].subscribe(ClientTickEvent.class, e -> { }));
	}

	@Test
	void syncAppliesWantedStates() {
		TestModule a = manager.register(new TestModule("a"));
		TestModule b = manager.register(new TestModule("b"));
		manager.enable("a");
		manager.setWanted(a, false);
		manager.setWanted(b, true);
		manager.sync();
		assertFalse(a.isEnabled());
		assertTrue(b.isEnabled());
	}

	@Test
	void shutdownDisablesAllButKeepsPreferences() {
		TestModule a = manager.register(new TestModule("a"));
		manager.enable("a");
		manager.shutdown();
		assertFalse(a.isEnabled());
		assertTrue(a.isWanted());
		assertEquals(0, manager.bus().totalListenerCount());
	}

	@Test
	void callsOffTheClientThreadAreRejected() {
		AtomicBoolean onThread = new AtomicBoolean(true);
		ModuleManager guarded = new ModuleManager(onThread::get);
		guarded.register(new TestModule("a"));
		onThread.set(false);
		IllegalStateException e = assertThrows(IllegalStateException.class, () -> guarded.enable("a"));
		assertTrue(e.getMessage().contains("off the client thread"));
	}

	@Test
	void nonModuleListenerThatThrowsIsRemoved() {
		Subscription s = manager.bus().subscribe(ClientTickEvent.class, "core", e -> {
			throw new IllegalStateException("x");
		});
		manager.bus().post(ClientTickEvent.INSTANCE);
		assertFalse(s.isActive());
	}

	@Test
	void moduleSettingIdsMustBeUnique() {
		assertThrows(IllegalArgumentException.class, () -> new Module(ModuleInfo.of("dup", "Dup", "", ModuleCategory.UTILITY, false)) {
			{
				add(new dev.frostclient.core.setting.BooleanSetting(TOGGLE_KEY, "x", "x", true));
			}
		});
	}
}
