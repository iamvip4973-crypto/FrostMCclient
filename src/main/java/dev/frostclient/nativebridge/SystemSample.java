package dev.frostclient.nativebridge;

/**
 * CPU and memory of this process and this PC at one moment. What cannot be measured here is
 * {@code NaN} (loads) or -1 (bytes), never a guess.
 *
 * @param processCpuLoad       share of all processors this process used since the last sample, 0 to 1
 * @param systemCpuLoad        share of all processors in use by anything, 0 to 1
 * @param processWorkingSet    bytes of physical memory the process occupies
 * @param processPrivateBytes  bytes only this process can use, in memory or paged out
 * @param totalMemory          physical memory of the PC in bytes
 * @param availableMemory      physical memory that programs can still get, in bytes
 */
public record SystemSample(double processCpuLoad, double systemCpuLoad, long processWorkingSet,
		long processPrivateBytes, long totalMemory, long availableMemory) {
	public static final SystemSample UNKNOWN = new SystemSample(Double.NaN, Double.NaN, -1, -1, -1, -1);
}
