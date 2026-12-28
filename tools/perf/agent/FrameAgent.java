// Not the default package: vanilla's own obfuscated classes live there, and their jar is signed.
package dev.frostclient.perfagent;

import java.io.IOException;
import java.io.PrintWriter;
import java.lang.instrument.Instrumentation;
import java.lang.management.GarbageCollectorMXBean;
import java.lang.management.ManagementFactory;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.Arrays;
import java.util.Locale;
import java.util.Properties;

/**
 * Measures frame times from outside the game, in the same way for every setup, including
 * unmodified Minecraft.
 *
 * <p>Vanilla itself stores the length of every frame in a ring of 240 values for its F3 graph,
 * whether the graph is shown or not. This agent reads that ring from its own thread. It changes
 * no game code. It also turns the player's head, so that all launches look at the same thing.
 * Class and field names come from the configuration, because they differ with and without Fabric.
 *
 * <p>A scene is "name,yaw,pitch", "name,yaw,pitch,degreesPerSecond" or
 * "name,yaw,pitch,degreesPerSecond,blocksPerSecond". With a turning speed the view turns at that
 * rate, driven by the clock and not by frames, so every setup sees the same path. With a flying speed
 * (M3E) the player moves straight ahead at that rate, in the direction of the scene's yaw, so new
 * chunks load and generate as they would while exploring; the move is done on the client thread.
 * The used heap is sampled once per second while a scene is measured.
 */
public final class FrameAgent {
	private static final int RING = 240;

	private final Instrumentation instrumentation;
	private final Properties config;
	private final com.sun.management.ThreadMXBean threads =
			(com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
	private final com.sun.management.OperatingSystemMXBean system =
			(com.sun.management.OperatingSystemMXBean) ManagementFactory.getOperatingSystemMXBean();

	private Object minecraft;
	private Object player;
	private Field screen;
	private Field level;
	private Field playerField;
	private Field[] yaw;
	private Field[] pitch;
	private java.lang.reflect.Method setPos;
	private java.lang.reflect.Method getX;
	private java.lang.reflect.Method getY;
	private java.lang.reflect.Method getZ;
	private Object logger;
	private long[][] samples;
	private Field start;
	private Field size;
	private long renderThread;

	private long[] frames = new long[1 << 20];
	private int count;
	private final long[] heap = new long[4096];
	private int heapCount;

	private FrameAgent(Instrumentation instrumentation, Properties config) {
		this.instrumentation = instrumentation;
		this.config = config;
	}

	public static void premain(String file, Instrumentation instrumentation) throws IOException {
		Properties config = new Properties();
		try (var in = Files.newBufferedReader(Path.of(file))) {
			config.load(in);
		}
		Thread thread = new Thread(() -> new FrameAgent(instrumentation, config).run(), "perf-agent");
		thread.setDaemon(true);
		thread.start();
	}

	private void run() {
		Path out = Path.of(config.getProperty("out"));
		try {
			connect(Long.parseLong(config.getProperty("startTimeoutSeconds")));
			hold(Double.parseDouble(config.getProperty("warmupSeconds")), angles(0), false);
			StringBuilder json = new StringBuilder("{\"java\":\"" + Runtime.version() + "\",\"scenes\":[");
			String[] scenes = config.getProperty("scenes").split(";");
			// M3E: a Flight Recorder profile of exactly the measured scenes, written before the game
			// is ended (a killed JVM writes no recording). Each scene's start and end, in epoch
			// milliseconds, go next to it, so tools/perf/JfrHot.java can take the scenes apart.
			jdk.jfr.Recording recording = null;
			StringBuilder times = new StringBuilder();
			if (config.getProperty("jfr") != null) {
				recording = new jdk.jfr.Recording(jdk.jfr.Configuration.getConfiguration("profile"));
				recording.start();
			}
			for (int i = 0; i < scenes.length; i++) {
				hold(Double.parseDouble(config.getProperty("settleSeconds")), angles(i), false);
				long from = System.currentTimeMillis();
				json.append(i == 0 ? "" : ",").append(measure(scenes[i].split(",")[0], angles(i)));
				times.append(scenes[i].split(",")[0]).append(' ').append(from).append(' ').append(System.currentTimeMillis()).append('\n');
			}
			json.append("]}");
			if (recording != null) {
				recording.stop();
				recording.dump(Path.of(config.getProperty("jfr")));
				recording.close();
				Files.writeString(Path.of(config.getProperty("jfr") + ".scenes"), times);
			}
			// run.mjs ends the game when the result exists, so it must appear complete.
			Path part = Path.of(out + ".part");
			Files.writeString(part, json);
			Files.move(part, out, StandardCopyOption.ATOMIC_MOVE);
		} catch (Throwable e) {
			try (PrintWriter writer = new PrintWriter(Files.newBufferedWriter(Path.of(out + ".error")))) {
				e.printStackTrace(writer);
			} catch (IOException ignored) {
				e.printStackTrace();
			}
			Runtime.getRuntime().halt(3);
		}
	}

	/** {yaw, pitch, degrees per second, blocks per second} of a scene "name,yaw,pitch[,turn[,fly]]". */
	private float[] angles(int scene) {
		String[] parts = config.getProperty("scenes").split(";")[scene].split(",");
		return new float[] {Float.parseFloat(parts[1]), Float.parseFloat(parts[2]),
				parts.length > 3 ? Float.parseFloat(parts[3]) : 0, parts.length > 4 ? Float.parseFloat(parts[4]) : 0};
	}

	private void connect(long timeoutSeconds) throws Exception {
		long end = System.nanoTime() + timeoutSeconds * 1_000_000_000L;
		Class<?> type = null;
		while (true) {
			if (System.nanoTime() > end) {
				throw new IllegalStateException("the world did not open in time");
			}
			Thread.sleep(250);
			if (type == null) {
				type = Arrays.stream(instrumentation.getAllLoadedClasses())
						.filter(c -> c.getName().equals(config.getProperty("minecraft"))).findFirst().orElse(null);
				if (type == null) {
					continue;
				}
				level = field(type, "level");
				playerField = field(type, "player");
				screen = field(type, "screen");
			}
			minecraft = field(type, "instance").get(null);
			if (minecraft != null && level.get(minecraft) != null && playerField.get(minecraft) != null
					&& screen.get(minecraft) == null) {
				break;
			}
		}
		player = playerField.get(minecraft);
		Class<?> entity = player.getClass();
		while (!entity.getName().equals(config.getProperty("entity"))) {
			entity = entity.getSuperclass();
		}
		yaw = new Field[] {field(entity, "yRot"), field(entity, "yRotO")};
		pitch = new Field[] {field(entity, "xRot"), field(entity, "xRotO")};
		if (config.getProperty("setPos") != null) {
			setPos = method(entity, "setPos", double.class, double.class, double.class);
			getX = method(entity, "getX");
			getY = method(entity, "getY");
			getZ = method(entity, "getZ");
		}
		Object gui = field(type, "gui").get(minecraft);
		Object overlay = field(gui.getClass(), "debugOverlay").get(gui);
		logger = field(overlay.getClass(), "frameTimeLogger").get(overlay);
		samples = (long[][]) field(logger.getClass(), "samples").get(logger);
		start = field(logger.getClass(), "start");
		size = field(logger.getClass(), "size");
		renderThread = Arrays.stream(threads.getThreadInfo(threads.getAllThreadIds()))
				.filter(info -> info != null && info.getThreadName().equals("Render thread")).findFirst().orElseThrow()
				.getThreadId();
	}

	private Field field(Class<?> type, String name) throws NoSuchFieldException {
		Field field = type.getDeclaredField(config.getProperty(name));
		field.setAccessible(true);
		return field;
	}

	private java.lang.reflect.Method method(Class<?> type, String name, Class<?>... parameters) throws NoSuchMethodException {
		java.lang.reflect.Method method = type.getDeclaredMethod(config.getProperty(name), parameters);
		method.setAccessible(true);
		return method;
	}

	/** Keeps the view still and, when recording, collects every finished frame. */
	private void hold(double seconds, float[] angles, boolean record) throws Exception {
		while (size.getInt(logger) < RING) {
			Thread.sleep(50);
		}
		int last = start.getInt(logger);
		long begin = System.nanoTime();
		long end = begin + (long) (seconds * 1e9);
		long nextHeap = begin;
		double[] origin = null;
		if (record && angles.length > 3 && angles[3] > 0) {
			if (setPos == null) {
				throw new IllegalStateException("a flying scene needs the setPos mapping");
			}
			origin = new double[] {(double) getX.invoke(player), (double) getY.invoke(player), (double) getZ.invoke(player)};
		}
		while (System.nanoTime() < end) {
			Thread.sleep(20);
			if (playerField.get(minecraft) != player || level.get(minecraft) == null) {
				throw new IllegalStateException("the player left the world");
			}
			if (screen.get(minecraft) != null) {
				throw new IllegalStateException("a screen opened: " + screen.get(minecraft).getClass());
			}
			// Only a measured scene turns: settling starts every scene from the same view.
			float turned = record ? (float) ((angles[0] + angles[2] * (System.nanoTime() - begin) / 1e9) % 360) : angles[0];
			for (Field field : yaw) {
				field.setFloat(player, turned);
			}
			for (Field field : pitch) {
				field.setFloat(player, angles[1]);
			}
			if (origin != null) {
				// Minecraft's yaw 0 faces +Z and 90 faces -X. The move runs on the client thread,
				// which owns the player's position; Minecraft is an Executor (BlockableEventLoop).
				double distance = angles[3] * (System.nanoTime() - begin) / 1e9;
				double radians = Math.toRadians(angles[0]);
				double x = origin[0] - Math.sin(radians) * distance;
				double y = origin[1];
				double z = origin[2] + Math.cos(radians) * distance;
				((java.util.concurrent.Executor) minecraft).execute(() -> {
					try {
						setPos.invoke(player, x, y, z);
					} catch (ReflectiveOperationException e) {
						throw new IllegalStateException(e);
					}
				});
			}
			int now = start.getInt(logger);
			if (record) {
				// When the ring is full, "start" is the place of the next frame.
				for (int i = last; i != now; i = (i + 1) % RING) {
					frames[count++] = samples[i][0];
				}
				if (System.nanoTime() >= nextHeap && heapCount < heap.length) {
					nextHeap += 1_000_000_000L;
					heap[heapCount++] = Runtime.getRuntime().totalMemory() - Runtime.getRuntime().freeMemory();
				}
			}
			last = now;
		}
	}

	private String measure(String name, float[] angles) throws Exception {
		count = 0;
		heapCount = 0;
		long[] before = counters();
		hold(Double.parseDouble(config.getProperty("measureSeconds")), angles, true);
		long[] after = counters();
		StringBuilder json = new StringBuilder();
		json.append(String.format(Locale.ROOT, "{\"name\":\"%s\",\"wallNanos\":%d,\"renderCpuNanos\":%d,\"renderAllocated\":%d,"
				+ "\"processCpuNanos\":%d,\"gcCount\":%d,\"gcMillis\":%d,\"heapUsed\":%d,\"heapCommitted\":%d,"
				+ "\"heapSamples\":[", name,
				after[0] - before[0], after[1] - before[1], after[2] - before[2], after[3] - before[3],
				after[4] - before[4], after[5] - before[5],
				Runtime.getRuntime().totalMemory() - Runtime.getRuntime().freeMemory(), Runtime.getRuntime().totalMemory()));
		for (int i = 0; i < heapCount; i++) {
			json.append(i == 0 ? "" : ",").append(heap[i]);
		}
		json.append("],\"frames\":[");
		for (int i = 0; i < count; i++) {
			json.append(i == 0 ? "" : ",").append(frames[i]);
		}
		return json.append("]}").toString();
	}

	private long[] counters() {
		long collections = 0;
		long millis = 0;
		for (GarbageCollectorMXBean gc : ManagementFactory.getGarbageCollectorMXBeans()) {
			collections += Math.max(0, gc.getCollectionCount());
			millis += Math.max(0, gc.getCollectionTime());
		}
		return new long[] {System.nanoTime(), threads.getThreadCpuTime(renderThread),
				threads.getThreadAllocatedBytes(renderThread), system.getProcessCpuTime(), collections, millis};
	}
}
