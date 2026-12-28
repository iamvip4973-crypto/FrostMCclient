package dev.frostclient.nativebridge;

import java.lang.management.ManagementFactory;

import com.sun.management.OperatingSystemMXBean;

/**
 * {@link SystemTelemetry} from the JVM's own counters. The JVM does not know the working set of
 * the process, so that stays -1.
 *
 * <p>On Windows the JVM reads the system CPU load from the performance counter database. On a PC
 * where that is damaged, every attempt fails after about 50 ms of CPU time (measured on the test
 * PC), so this gives up after {@link #MAX_FAILURES} failures in a row.
 */
final class JavaTelemetry implements SystemTelemetry {
	/** Null on a JVM without the {@code com.sun.management} extension. */
	private final OperatingSystemMXBean system =
			ManagementFactory.getOperatingSystemMXBean() instanceof OperatingSystemMXBean bean ? bean : null;
	private static final int MAX_FAILURES = 3;

	private int systemLoadFailures;
	private long lastTime;
	private long lastCpu = -1;

	@Override
	public NativeCore.Kind kind() {
		return NativeCore.Kind.JAVA_FALLBACK;
	}

	@Override
	public SystemSample sample() {
		if (system == null) {
			return SystemSample.UNKNOWN;
		}
		long now = System.nanoTime();
		long cpu = system.getProcessCpuTime();
		double systemLoad = -1;
		if (systemLoadFailures < MAX_FAILURES) {
			systemLoad = system.getCpuLoad();
			systemLoadFailures = systemLoad < 0 ? systemLoadFailures + 1 : 0;
		}
		double processLoad = Double.NaN;
		boolean first = lastCpu < 0;
		if (!first && cpu >= 0 && now > lastTime) {
			processLoad = clamp((double) (cpu - lastCpu) / (now - lastTime) / system.getAvailableProcessors());
		}
		lastTime = now;
		lastCpu = cpu;
		return new SystemSample(processLoad, first || systemLoad < 0 ? Double.NaN : clamp(systemLoad), -1,
				system.getCommittedVirtualMemorySize(), system.getTotalMemorySize(), system.getFreeMemorySize());
	}

	/** The counters have steps of up to 16 ms, so a short interval can give slightly more than 1. */
	static double clamp(double load) {
		return Math.max(0, Math.min(1, load));
	}
}
