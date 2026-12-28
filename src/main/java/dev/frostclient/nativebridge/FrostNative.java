package dev.frostclient.nativebridge;

/**
 * Raw JNI declarations, implemented in {@code native/src/ffi.rs}.
 *
 * <p>Only {@link RustNativeCore} and {@link NativeLoader} may call these. Calling
 * any of them before the library is loaded throws {@link UnsatisfiedLinkError}.
 *
 * <p>Renaming this class, its package, or any method breaks the JNI symbol names.
 * Any change to the set of methods or their signatures must bump both
 * {@link #EXPECTED_ABI_VERSION} and {@code ABI_VERSION} in {@code native/src/core.rs}.
 */
final class FrostNative {
	/** Must equal {@code core::ABI_VERSION} in the Rust crate. */
	static final int EXPECTED_ABI_VERSION = 2;

	private FrostNative() {
	}

	/** Version of the JNI contract the loaded library implements. */
	static native int abiVersion();

	/** Cargo package version of the loaded library. */
	static native String coreVersion();

	/** 64-bit FNV-1a hash of {@code data}. The array must not be mutated during the call. */
	static native long fnv1a64(byte[] data);

	/**
	 * Creates a frame window in native memory and returns its handle, never 0. The caller owns
	 * it and must pass it to {@link #analyticsDestroy} once. At most 8 can exist.
	 */
	static native long analyticsCreate(int capacity, long windowNanos);

	/** Copies {@code count} frame times, oldest first, into the window. */
	static native void analyticsAdd(long handle, long[] frames, int count);

	/** Fills {@code out} with the values of {@link FrameStats}, in its order. */
	static native void analyticsCompute(long handle, double[] out);

	static native void analyticsReset(long handle);

	static native void analyticsDestroy(long handle);

	/** Fills {@code out}, see {@link RustTelemetry}. False if this platform is not supported. */
	static native boolean telemetryRead(long[] out);

	/** Processor name, or an empty string. */
	static native String cpuName();
}
