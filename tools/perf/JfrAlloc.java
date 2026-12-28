import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

import jdk.jfr.consumer.RecordedEvent;
import jdk.jfr.consumer.RecordedFrame;
import jdk.jfr.consumer.RecordingFile;

/**
 * Where one thread allocates, from a Java Flight Recorder recording (M3D, docs/PERFORMANCE.md).
 *
 * <p>Usage: {@code java tools/perf/JfrAlloc.java <file.jfr> [thread name] [top] [depth] [markers]}. Every
 * {@code jdk.ObjectAllocationSample} carries a weight, the bytes its thread allocated since the
 * previous sample, so sums of weights estimate bytes. Prints the thread's total, the part whose stack
 * passes through Frost ({@code dev.frostclient}), and that part by Frost caller, class and stack.
 * {@code markers} is a comma separated list of frame prefixes ({@code Class.method}); for each, the
 * share of Frost's allocation whose stack passes through such a frame is printed. {@code -Dfrom=<s>}
 * and {@code -Dto=<s>} keep only samples that many seconds after the recording's first event.
 */
public final class JfrAlloc {
	private JfrAlloc() {
	}

	public static void main(String[] args) throws IOException {
		String thread = args.length > 1 ? args[1] : "Render thread";
		int top = args.length > 2 ? Integer.parseInt(args[2]) : 25;
		int depth = args.length > 3 ? Integer.parseInt(args[3]) : 8;
		long total = 0;
		long frost = 0;
		long first = Long.MAX_VALUE;
		long last = Long.MIN_VALUE;
		Map<String, Long> byCaller = new HashMap<>();
		Map<String, Long> byClass = new HashMap<>();
		Map<String, Long> byStack = new HashMap<>();
		String[] markers = args.length > 4 ? args[4].split(",") : new String[0];
		long[] byMarker = new long[markers.length];
		List<RecordedEvent> events = RecordingFile.readAllEvents(Path.of(args[0]));
		// -Dfrom=<s> -Dto=<s>: only samples this many seconds after the recording's first event.
		long start = events.stream().mapToLong(e -> e.getStartTime().toEpochMilli()).min().orElse(0);
		long from = start + (long) (Double.parseDouble(System.getProperty("from", "0")) * 1000);
		long to = start + (long) (Double.parseDouble(System.getProperty("to", "1e9")) * 1000);
		for (RecordedEvent event : events) {
			if (!event.getEventType().getName().equals("jdk.ObjectAllocationSample") || event.getThread() == null
					|| !thread.equals(event.getThread().getJavaName())) {
				continue;
			}
			long weight = event.getLong("weight");
			long time = event.getStartTime().toEpochMilli();
			if (time < from || time > to) {
				continue;
			}
			first = Math.min(first, time);
			last = Math.max(last, time);
			total += weight;
			List<RecordedFrame> frames = event.getStackTrace() == null ? List.of() : event.getStackTrace().getFrames();
			int frostIndex = -1;
			for (int i = 0; i < frames.size(); i++) {
				if (frames.get(i).getMethod().getType().getName().startsWith("dev.frostclient")) {
					frostIndex = i;
					break;
				}
			}
			if (frostIndex < 0) {
				continue;
			}
			frost += weight;
			String caller = name(frames.get(frostIndex));
			byCaller.merge(caller, weight, Long::sum);
			byClass.merge(event.getClass("objectClass").getName(), weight, Long::sum);
			List<String> stack = new ArrayList<>();
			for (int i = 0; i <= frostIndex && i < depth; i++) {
				stack.add(name(frames.get(i)));
			}
			if (frostIndex >= depth) {
				stack.add("... " + caller);
			}
			byStack.merge(String.join(" <- ", stack), weight, Long::sum);
			for (int m = 0; m < markers.length; m++) {
				for (int i = 0; i < frostIndex; i++) {
					if (name(frames.get(i)).startsWith(markers[m])) {
						byMarker[m] += weight;
						break;
					}
				}
			}
		}
		System.out.printf(Locale.ROOT, "%s: %.1f MiB over %.0f s of samples; through Frost %.1f MiB (%.1f%%)%n", thread,
				total / 1048576.0, (last - first) / 1000.0, frost / 1048576.0, 100.0 * frost / total);
		for (int m = 0; m < markers.length; m++) {
			System.out.printf(Locale.ROOT, "%5.1f%%  of Frost passes through %s%n", 100.0 * byMarker[m] / frost, markers[m]);
		}
		print("Innermost Frost frame", byCaller, frost, top);
		print("Allocated class", byClass, frost, top);
		print("Allocation stack up to Frost", byStack, frost, top);
	}

	private static String name(RecordedFrame frame) {
		String type = frame.getMethod().getType().getName();
		return type.substring(type.lastIndexOf('.') + 1) + "." + frame.getMethod().getName() + ":" + frame.getLineNumber();
	}

	private static void print(String title, Map<String, Long> map, long frost, int top) {
		System.out.printf("%n%s (share of Frost):%n", title);
		map.entrySet().stream().sorted(Map.Entry.<String, Long>comparingByValue().reversed()).limit(top)
				.forEach(e -> System.out.printf(Locale.ROOT, "%5.1f%%  %s%n", 100.0 * e.getValue() / frost, e.getKey()));
	}
}
