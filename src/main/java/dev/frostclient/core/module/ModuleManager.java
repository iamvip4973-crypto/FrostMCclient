package dev.frostclient.core.module;

import java.time.Instant;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Deque;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.function.BooleanSupplier;
import java.util.function.Consumer;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import dev.frostclient.core.event.EventBus;
import dev.frostclient.core.event.Subscription;

/**
 * Central registry and lifecycle owner of all modules.
 *
 * <ul>
 * <li><b>Registry:</b> unique ids, registration order is the iteration order.</li>
 * <li><b>Dependencies:</b> enabling a module first enables its dependencies (which become
 * wanted too); disabling a module first disables the modules that depend on it. Missing
 * dependencies and cycles prevent enabling and are logged.</li>
 * <li><b>Isolation:</b> an exception from {@code onEnable}, {@code onDisable} or any event
 * listener of a module deactivates that module (and its dependents), releases its
 * listeners and resources, records a {@link ModuleFailure} and leaves the rest of the
 * client running. {@link VirtualMachineError}s are not caught.</li>
 * <li><b>Threading:</b> all methods must be called on the owner (client) thread; violations
 * throw {@link IllegalStateException} instead of corrupting state.</li>
 * </ul>
 */
public final class ModuleManager {
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/Modules");
	private static final int MAX_FAILURES_KEPT = 32;

	private final Map<String, Module> modules = new LinkedHashMap<>();
	private final Map<Module, Context> contexts = new LinkedHashMap<>();
	private final List<ModuleListener> listeners = new CopyOnWriteArrayList<>();
	private final Deque<ModuleFailure> failures = new ArrayDeque<>();
	private final BooleanSupplier onOwnerThread;
	private final EventBus bus;

	/**
	 * @param onOwnerThread returns whether the caller is on the client thread; tests pass
	 *                      {@code () -> true}
	 */
	public ModuleManager(BooleanSupplier onOwnerThread) {
		this.onOwnerThread = Objects.requireNonNull(onOwnerThread, "onOwnerThread");
		this.bus = new EventBus(this::onListenerError);
	}

	/** The bus modules subscribe to. Frost's own client glue posts events here. */
	public EventBus bus() {
		return bus;
	}

	// ------------------------------------------------------------------ registry

	/** Registers a module. Throws {@link IllegalArgumentException} if the id is taken. */
	public <M extends Module> M register(M module) {
		checkThread("register");
		Objects.requireNonNull(module, "module");
		Module existing = modules.putIfAbsent(module.id(), module);
		if (existing != null) {
			throw new IllegalArgumentException("duplicate module id '" + module.id() + "' ("
					+ existing.getClass().getName() + " and " + module.getClass().getName() + ")");
		}
		return module;
	}

	public Module get(String id) {
		return modules.get(id);
	}

	public <M extends Module> M get(Class<M> type) {
		for (Module m : modules.values()) {
			if (type.isInstance(m)) {
				return type.cast(m);
			}
		}
		return null;
	}

	/** All modules in registration order. */
	public List<Module> all() {
		return Collections.unmodifiableList(new ArrayList<>(modules.values()));
	}

	/**
	 * Checks every module's dependencies. Returns one human-readable problem per missing
	 * dependency or cycle; empty when all is well. Called at startup for early diagnostics.
	 */
	public List<String> validateDependencies() {
		List<String> problems = new ArrayList<>();
		for (Module m : modules.values()) {
			for (String dep : m.info().dependencies()) {
				if (!modules.containsKey(dep)) {
					problems.add("module '" + m.id() + "' depends on unknown module '" + dep + "'");
				}
			}
			if (findCycle(m, new ArrayDeque<>())) {
				problems.add("module '" + m.id() + "' is part of a dependency cycle");
			}
		}
		return problems;
	}

	private boolean findCycle(Module m, Deque<String> path) {
		if (path.contains(m.id())) {
			return true;
		}
		path.push(m.id());
		for (String dep : m.info().dependencies()) {
			Module d = modules.get(dep);
			if (d != null && findCycle(d, path)) {
				return true;
			}
		}
		path.pop();
		return false;
	}

	// ------------------------------------------------------------------ lifecycle

	/** User action: turn a module on (and its dependencies). Returns whether it is now enabled. */
	public boolean enable(String id) {
		checkThread("enable");
		Module m = require(id);
		setWanted(m, true);
		return activate(m, new ArrayDeque<>());
	}

	/** User action: turn a module off (and anything that depends on it). */
	public void disable(String id) {
		checkThread("disable");
		Module m = require(id);
		setWanted(m, false);
		deactivate(m, true);
		if (m.state == ModuleState.FAILED) {
			setState(m, ModuleState.DISABLED);
		}
	}

	/** User action: flip a module. Returns whether it is enabled afterwards. */
	public boolean toggle(String id) {
		Module m = require(id);
		if (m.isEnabled()) {
			disable(id);
			return false;
		}
		return enable(id);
	}

	/**
	 * Sets the persisted preference without the dependency side effects of a user action.
	 * Used when a profile is loaded; call {@link #sync()} afterwards.
	 */
	public void setWanted(Module module, boolean wanted) {
		checkThread("setWanted");
		if (module.wanted != wanted) {
			module.wanted = wanted;
			for (ModuleListener l : listeners) {
				try {
					l.onWantedChanged(module, wanted);
				} catch (RuntimeException e) {
					LOGGER.error("Module preference listener threw", e);
				}
			}
		}
	}

	/**
	 * Makes runtime state match the wanted state: disables unwanted modules, then enables
	 * wanted ones (failed ones are retried). Used at startup and after a profile switch.
	 */
	public void sync() {
		checkThread("sync");
		List<Module> ordered = all();
		for (int i = ordered.size() - 1; i >= 0; i--) {
			Module m = ordered.get(i);
			if (!m.wanted && m.state != ModuleState.DISABLED) {
				deactivate(m, false);
				setState(m, ModuleState.DISABLED);
			}
		}
		for (Module m : ordered) {
			if (m.wanted && !m.isEnabled()) {
				activate(m, new ArrayDeque<>());
			}
		}
	}

	/** Disables every module without changing preferences. Call when the client stops. */
	public void shutdown() {
		checkThread("shutdown");
		List<Module> ordered = all();
		for (int i = ordered.size() - 1; i >= 0; i--) {
			deactivate(ordered.get(i), false);
		}
	}

	private boolean activate(Module m, Deque<String> chain) {
		if (m.isEnabled()) {
			return true;
		}
		if (chain.contains(m.id())) {
			LOGGER.error("Not enabling module '{}': dependency cycle {} -> {}", m.id(), chain, m.id());
			return false;
		}
		chain.push(m.id());
		try {
			for (String depId : m.info().dependencies()) {
				Module dep = modules.get(depId);
				if (dep == null) {
					LOGGER.error("Not enabling module '{}': required module '{}' is not registered", m.id(), depId);
					return false;
				}
				setWanted(dep, true);
				if (!activate(dep, chain)) {
					LOGGER.warn("Not enabling module '{}': dependency '{}' could not be enabled", m.id(), depId);
					return false;
				}
			}
		} finally {
			chain.pop();
		}
		Context context = new Context(m);
		contexts.put(m, context);
		try {
			m.onEnable(context);
		} catch (VirtualMachineError fatal) {
			throw fatal;
		} catch (Throwable error) {
			fail(m, ModuleFailure.Phase.ENABLE, "", error);
			return false;
		}
		setState(m, ModuleState.ENABLED);
		LOGGER.debug("Enabled module '{}'", m.id());
		return true;
	}

	/**
	 * Turns a module off, first turning off enabled modules that depend on it.
	 *
	 * @param userAction whether dependents should stop being wanted too (a user disabling a
	 *                   dependency) or keep their preference (a failure or shutdown)
	 */
	private void deactivate(Module m, boolean userAction) {
		if (!contexts.containsKey(m)) {
			return;
		}
		for (Module other : all()) {
			if (other != m && other.info().dependencies().contains(m.id()) && contexts.containsKey(other)) {
				if (userAction) {
					setWanted(other, false);
				}
				deactivate(other, userAction);
			}
		}
		teardown(m);
		if (m.state == ModuleState.ENABLED) {
			setState(m, ModuleState.DISABLED);
		}
	}

	/** Releases everything a module holds. Never throws (except fatal VM errors). */
	private void teardown(Module m) {
		Context context = contexts.remove(m);
		if (context == null) {
			return;
		}
		context.closed = true;
		bus.unsubscribeAll(m);
		try {
			m.onDisable();
		} catch (VirtualMachineError fatal) {
			throw fatal;
		} catch (Throwable error) {
			record(new ModuleFailure(m.id(), ModuleFailure.Phase.DISABLE, "", error, Instant.now()));
		}
		for (int i = context.resources.size() - 1; i >= 0; i--) {
			AutoCloseable resource = context.resources.get(i);
			try {
				resource.close();
			} catch (VirtualMachineError fatal) {
				throw fatal;
			} catch (Throwable error) {
				record(new ModuleFailure(m.id(), ModuleFailure.Phase.CLEANUP, resource.getClass().getName(), error,
						Instant.now()));
			}
		}
	}

	private void fail(Module m, ModuleFailure.Phase phase, String detail, Throwable error) {
		ModuleFailure failure = new ModuleFailure(m.id(), phase, detail, error, Instant.now());
		record(failure);
		// Dependents cannot run without this module; they keep their preference.
		for (Module other : all()) {
			if (other != m && other.info().dependencies().contains(m.id()) && contexts.containsKey(other)) {
				deactivate(other, false);
			}
		}
		teardown(m);
		setState(m, ModuleState.FAILED);
		for (ModuleListener l : listeners) {
			try {
				l.onFailure(failure);
			} catch (RuntimeException e) {
				LOGGER.error("Module failure listener threw", e);
			}
		}
	}

	private void record(ModuleFailure failure) {
		LOGGER.error("[module={} phase={} detail={}] Module error, module deactivated: {}", failure.moduleId(),
				failure.phase(), failure.detail(), failure.summary(), failure.error());
		if (failures.size() == MAX_FAILURES_KEPT) {
			failures.removeFirst();
		}
		failures.addLast(failure);
	}

	private void onListenerError(Subscription subscription, Object event, Throwable error) {
		String eventName = event.getClass().getSimpleName();
		if (subscription.owner() instanceof Module m && modules.get(m.id()) == m) {
			if (contexts.containsKey(m)) {
				fail(m, ModuleFailure.Phase.EVENT, eventName, error);
			}
			return;
		}
		// A Frost-internal listener: drop it rather than spamming the log every frame.
		subscription.unsubscribe();
		LOGGER.error("Frost listener for {} owned by {} threw and was removed", eventName, subscription.owner(), error);
	}

	private void setState(Module m, ModuleState state) {
		ModuleState old = m.state;
		if (old == state) {
			return;
		}
		m.state = state;
		for (ModuleListener l : listeners) {
			try {
				l.onStateChanged(m, old, state);
			} catch (RuntimeException e) {
				LOGGER.error("Module state listener threw", e);
			}
		}
	}

	// ------------------------------------------------------------------ diagnostics

	public void addListener(ModuleListener listener) {
		listeners.add(Objects.requireNonNull(listener, "listener"));
	}

	public void removeListener(ModuleListener listener) {
		listeners.remove(listener);
	}

	/** Most recent failures, oldest first (bounded). */
	public List<ModuleFailure> failures() {
		return List.copyOf(failures);
	}

	private Module require(String id) {
		Module m = modules.get(id);
		if (m == null) {
			throw new IllegalArgumentException("unknown module '" + id + "'");
		}
		return m;
	}

	private void checkThread(String operation) {
		if (!onOwnerThread.getAsBoolean()) {
			throw new IllegalStateException("ModuleManager." + operation + " called off the client thread ("
					+ Thread.currentThread().getName() + ")");
		}
	}

	/** Per-enable context; invalid once the module is disabled. */
	private final class Context implements ModuleContext {
		private final Module module;
		private final List<AutoCloseable> resources = new ArrayList<>();
		private final Logger logger;
		private boolean closed;

		Context(Module module) {
			this.module = module;
			this.logger = LoggerFactory.getLogger("Frost/" + module.id());
		}

		@Override
		public <E> Subscription subscribe(Class<E> type, Consumer<? super E> listener) {
			return subscribe(type, 0, listener);
		}

		@Override
		public <E> Subscription subscribe(Class<E> type, int priority, Consumer<? super E> listener) {
			checkOpen();
			return bus.subscribe(type, module, priority, listener);
		}

		@Override
		public void onCleanup(AutoCloseable resource) {
			checkOpen();
			resources.add(Objects.requireNonNull(resource, "resource"));
		}

		@Override
		public Logger logger() {
			return logger;
		}

		private void checkOpen() {
			checkThread("context");
			if (closed) {
				throw new IllegalStateException("module '" + module.id() + "' is no longer enabled");
			}
		}
	}
}
