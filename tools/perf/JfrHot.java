import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

import jdk.jfr.consumer.RecordedEvent;
import jdk.jfr.consumer.RecordedFrame;
import jdk.jfr.consumer.RecordingFile;

/**
 * Where the game spends CPU time, per measured scene, from a Flight Recorder recording made by
 * tools/perf (M3E, docs/PERFORMANCE.md section 8).
 *
 * <p>Usage: {@code java tools/perf/JfrHot.java <file.jfr> <mappings.tiny> [top] [threads]}. The
 * scenes come from {@code <file.jfr>.scenes}, written by the agent. {@code mappings.tiny} is Loom's
 * (Gradle cache, {@code fabric-loom/1.21.11/.../mappings.tiny}); it turns Fabric's intermediary names
 * into Mojang's, so the stacks are readable. {@code threads} is a comma separated list of thread
 * name prefixes (default: the render thread, the integrated server and the chunk workers).
 *
 * <p>For every scene and thread group it prints how many execution samples there were (Java code
 * running) and how many native samples (the thread inside native code, which on the render thread
 * includes waiting for the GPU driver), the methods with most samples on top of the stack ("self")
 * and the Minecraft methods with most samples anywhere on the stack ("total", each counted once per
 * sample). Samples are taken every 10 or 20 ms (settings "profile"), so a share is an estimate whose
 * error shrinks with the sample count printed next to it.
 */
public final class JfrHot {
	private static final Map<String, String> CLASSES = new HashMap<>();
	private static final Map<String, String> METHODS = new HashMap<>();

	private JfrHot() {
	}

	public static void main(String[] args) throws IOException {
		Path file = Path.of(args[0]);
		readMappings(Path.of(args[1]));
		int top = args.length > 2 ? Integer.parseInt(args[2]) : 20;
		String[] groups = (args.length > 3 ? args[3] : "Render thread,Server thread,Worker-Main").split(",");
		List<String[]> scenes = new ArrayList<>();
		for (String line : Files.readAllLines(Path.of(file + ".scenes"))) {
			if (!line.isBlank()) {
				scenes.add(line.split(" "));
			}
		}
		List<RecordedEvent> events = RecordingFile.readAllEvents(file);
		for (String[] scene : scenes) {
			long from = Long.parseLong(scene[1]);
			long to = Long.parseLong(scene[2]);
			System.out.printf(Locale.ROOT, "%n================ scene %s (%.0f s)%n", scene[0], (to - from) / 1000.0);
			for (String group : groups) {
				report(events, group, from, to, top);
			}
		}
	}

	private static void report(List<RecordedEvent> events, String group, long from, long to, int top) {
		long java = 0;
		long natives = 0;
		Set<String> threads = new HashSet<>();
		Map<String, Long> self = new HashMap<>();
		Map<String, Long> total = new HashMap<>();
		Map<String, Long> nativeSelf = new HashMap<>();
		// -Dfocus=<text>: also the callers (up to six frames) of every sample whose top frame contains it.
		String focus = System.getProperty("focus");
		Map<String, Long> callers = new HashMap<>();
		long focused = 0;
		for (RecordedEvent event : events) {
			String type = event.getEventType().getName();
			boolean isNative = type.equals("jdk.NativeMethodSample");
			if (!isNative && !type.equals("jdk.ExecutionSample")) {
				continue;
			}
			long time = event.getStartTime().toEpochMilli();
			if (time < from || time > to) {
				continue;
			}
			var thread = event.getThread("sampledThread");
			if (thread == null || thread.getJavaName() == null || !thread.getJavaName().startsWith(group)) {
				continue;
			}
			threads.add(thread.getJavaName());
			List<RecordedFrame> frames = event.getStackTrace() == null ? List.of() : event.getStackTrace().getFrames();
			if (frames.isEmpty()) {
				continue;
			}
			if (isNative) {
				natives++;
				// The innermost Java frame calling into native code, and its Minecraft caller.
				nativeSelf.merge(name(frames.get(0)) + " <- " + firstMinecraft(frames), 1L, Long::sum);
				continue;
			}
			java++;
			self.merge(name(frames.get(0)), 1L, Long::sum);
			if (focus != null && name(frames.get(0)).contains(focus)) {
				focused++;
				List<String> chain = new ArrayList<>();
				for (int i = 1; i < Math.min(frames.size(), 7); i++) {
					chain.add(name(frames.get(i)));
				}
				callers.merge(String.join(" <- ", chain), 1L, Long::sum);
			}
			Set<String> seen = new HashSet<>();
			for (RecordedFrame frame : frames) {
				String name = name(frame);
				if (name.startsWith("net.minecraft") || name.startsWith("com.mojang") || name.startsWith("dev.frostclient")
						|| name.startsWith("net.caffeinemc") || name.startsWith("me.jellysquid")) {
					String method = name.substring(0, name.lastIndexOf(':'));
					if (seen.add(method)) {
						total.merge(method, 1L, Long::sum);
					}
				}
			}
		}
		if (java + natives == 0) {
			return;
		}
		System.out.printf(Locale.ROOT, "%n--- %s (%d threads): %d Java samples, %d native samples%n", group, threads.size(), java, natives);
		print("self (Java)", self, java, top);
		print("total, Minecraft methods (Java)", total, java, top);
		print("native (innermost frame <- Minecraft caller)", nativeSelf, natives, Math.min(top, 10));
		if (focused > 0) {
			print("callers of " + focus + " (share of its " + focused + " samples)", callers, focused, 8);
		}
	}

	private static void print(String title, Map<String, Long> map, long all, int top) {
		System.out.printf("  %s:%n", title);
		map.entrySet().stream().sorted(Map.Entry.<String, Long>comparingByValue().reversed()).limit(top)
				.forEach(e -> System.out.printf(Locale.ROOT, "  %5.1f%%  %s%n", 100.0 * e.getValue() / all, e.getKey()));
	}

	private static String firstMinecraft(List<RecordedFrame> frames) {
		for (RecordedFrame frame : frames) {
			String name = name(frame);
			if (name.startsWith("net.minecraft") || name.startsWith("com.mojang")) {
				return name;
			}
		}
		return "?";
	}

	private static String name(RecordedFrame frame) {
		String type = frame.getMethod().getType().getName();
		String mapped = CLASSES.getOrDefault(type, type);
		String method = frame.getMethod().getName();
		return mapped + "." + METHODS.getOrDefault(method, method) + ":" + frame.getLineNumber();
	}

	/** Intermediary to named, from a tiny v2 file with the columns official, intermediary, named. */
	private static void readMappings(Path tiny) throws IOException {
		for (String line : Files.readAllLines(tiny)) {
			String[] part = line.split("\t");
			if (part.length >= 4 && part[0].equals("c")) {
				CLASSES.put(part[2].replace('/', '.'), part[3].replace('/', '.'));
			} else if (part.length >= 6 && part[1].equals("m")) {
				METHODS.put(part[4], part[5]);
			}
		}
	}
}
