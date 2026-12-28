package dev.frostclient.nativebridge;

import java.util.function.Function;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * Process-wide access point to the native core.
 *
 * <p>Call {@link #initialize(NativeLoader.Config)} once at startup (the client
 * entrypoint does this), then use {@link #core()} everywhere else. If the Rust
 * library is missing, fails to load, fails the ABI handshake, or later throws
 * from a native call, the bridge switches to {@link JavaFallbackCore} and the
 * game keeps running. Calls never fail because of the native layer.
 */
public final class NativeBridge {
	private static final Logger LOGGER = LoggerFactory.getLogger("Frost/NativeBridge");

	private static volatile NativeBridge instance;

	private final FailoverCore core;
	private final String loadDetail;

	private NativeBridge(NativeLoader.Result result) {
		this.core = new FailoverCore(result.core());
		this.loadDetail = result.detail();
	}

	/**
	 * Loads the native core and installs the process-wide bridge. Later calls return the
	 * existing bridge: a JVM can load a given native library only once.
	 */
	public static synchronized NativeBridge initialize(NativeLoader.Config config) {
		if (instance != null) {
			return instance;
		}
		NativeLoader.Result result = NativeLoader.load(config);
		if (result.isNative()) {
			LOGGER.info("Rust native core active: {}", result.detail());
		} else {
			LOGGER.warn("Rust native core unavailable, using Java fallback: {}", result.detail());
		}
		instance = new NativeBridge(result);
		return instance;
	}

	/** The installed bridge. Throws if {@link #initialize} has not run. */
	public static NativeBridge get() {
		NativeBridge bridge = instance;
		if (bridge == null) {
			throw new IllegalStateException("NativeBridge.initialize() has not been called");
		}
		return bridge;
	}

	/** The core to call. Never null, never throws because of native failures. */
	public NativeCore core() {
		return core;
	}

	/** True while the Rust implementation is answering calls. */
	public boolean isNativeActive() {
		return core.kind() == NativeCore.Kind.RUST;
	}

	/** One-line explanation of how the core was loaded, for logs and diagnostics screens. */
	public String loadDetail() {
		return loadDetail;
	}

	/**
	 * Wraps the loaded core. If a native call throws, logs it once, switches permanently to
	 * the Java fallback, and answers the call from the fallback.
	 */
	static final class FailoverCore implements NativeCore {
		private volatile NativeCore delegate;

		FailoverCore(NativeCore delegate) {
			this.delegate = delegate;
		}

		@Override
		public Kind kind() {
			return delegate.kind();
		}

		@Override
		public String version() {
			return delegate.version();
		}

		@Override
		public long fnv1a64(byte[] data) {
			return call("fnv1a64", core -> core.fnv1a64(data));
		}

		@Override
		public FrameAnalytics newAnalytics(int capacity, long windowNanos) {
			return new FailoverAnalytics(this, capacity, windowNanos);
		}

		@Override
		public SystemTelemetry newTelemetry() {
			return new FailoverTelemetry(this);
		}

		@Override
		public String cpuName() {
			return call("cpuName", NativeCore::cpuName);
		}

		private <T> T call(String operation, Function<NativeCore, T> action) {
			NativeCore current = delegate;
			if (current.kind() == Kind.RUST) {
				try {
					return action.apply(current);
				} catch (NullPointerException e) {
					throw e; // Caller error, identical in both implementations.
				} catch (RuntimeException | LinkageError e) {
					demote(operation, e);
				}
			}
			return action.apply(JavaFallbackCore.INSTANCE);
		}

		private synchronized void demote(String operation, Throwable cause) {
			if (delegate.kind() == Kind.RUST) {
				LOGGER.error("Native call {} failed; switching to the Java fallback for the rest of this session", operation, cause);
				delegate = JavaFallbackCore.INSTANCE;
			}
		}
	}

	/**
	 * Analytics that continue in Java when the native core fails. The window is native memory
	 * and lost with it, so the statistics start again with the frames that were being added.
	 */
	private static final class FailoverAnalytics implements FrameAnalytics {
		private final FailoverCore core;
		private final int capacity;
		private final long windowNanos;
		private FrameAnalytics delegate;

		FailoverAnalytics(FailoverCore core, int capacity, long windowNanos) {
			this.core = core;
			this.capacity = capacity;
			this.windowNanos = windowNanos;
			this.delegate = core.call("newAnalytics", c -> c.newAnalytics(capacity, windowNanos));
		}

		@Override
		public NativeCore.Kind kind() {
			return delegate.kind();
		}

		@Override
		public void add(long[] frames, int count) {
			call("analytics add", analytics -> {
				analytics.add(frames, count);
				return null;
			});
		}

		@Override
		public FrameStats compute() {
			return call("analytics compute", FrameAnalytics::compute);
		}

		@Override
		public void reset() {
			call("analytics reset", analytics -> {
				analytics.reset();
				return null;
			});
		}

		@Override
		public void close() {
			try {
				delegate.close();
			} catch (RuntimeException | LinkageError e) {
				core.demote("analytics close", e);
			}
		}

		private <T> T call(String operation, Function<FrameAnalytics, T> action) {
			if (delegate.kind() == NativeCore.Kind.RUST) {
				try {
					return action.apply(delegate);
				} catch (NullPointerException | IndexOutOfBoundsException e) {
					throw e; // Caller error, identical in both implementations.
				} catch (RuntimeException | LinkageError e) {
					core.demote(operation, e);
					close(); // Give the native memory back if that still works.
					delegate = JavaFallbackCore.INSTANCE.newAnalytics(capacity, windowNanos);
				}
			}
			return action.apply(delegate);
		}
	}

	/** Telemetry that continues with the JVM's counters when the native core fails. */
	private static final class FailoverTelemetry implements SystemTelemetry {
		private final FailoverCore core;
		private SystemTelemetry delegate;

		FailoverTelemetry(FailoverCore core) {
			this.core = core;
			this.delegate = core.call("newTelemetry", NativeCore::newTelemetry);
		}

		@Override
		public NativeCore.Kind kind() {
			return delegate.kind();
		}

		@Override
		public SystemSample sample() {
			if (delegate.kind() == NativeCore.Kind.RUST) {
				try {
					return delegate.sample();
				} catch (RuntimeException | LinkageError e) {
					core.demote("telemetry", e);
					delegate = JavaFallbackCore.INSTANCE.newTelemetry();
				}
			}
			return delegate.sample();
		}
	}
}
