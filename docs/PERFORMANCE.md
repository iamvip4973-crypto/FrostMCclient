# Performance

What Frost Core measures, how it computes it, and everything that was measured about Frost itself.
Every number here was observed on the PC named below. Nothing is estimated. Results that the data
cannot decide are marked **inconclusive**.

Design: ARCHITECTURE section 6b. Decisions: ADR-0024 (how), ADR-0025 (Java or Rust).

## 1. Definitions used by Frost Core

All values come from one window of the most recent frames: at most 60 s and 65,536 frames.
Frames are durations in nanoseconds from one end of `Minecraft.runTick` to the next, read from
`System.nanoTime` (monotonic). A frame after a pause (world change, minimized window, no world) is
not counted, because the pause is not a frame.

| Value | Definition |
|---|---|
| Average FPS | frames / sum of their durations, so long frames weigh what they cost |
| Average frame time | sum of durations / frames |
| Percentiles (50, 95, 99, 99.9) | nearest rank: the value at position ceil(p × n) in the sorted window |
| 1% low | mean of the slowest ceil(n / 100) frames, as FPS. Empty below 100 frames |
| 0.1% low | the same for the slowest ceil(n / 1000). Empty below 1000 frames |
| Variance | population variance in ns², computed in two passes in the order the frames arrived |
| Stutter | a run of frames that are each longer than 2 × reference **and** longer than reference + 8 ms. The reference starts at the median and follows normal frames with weight 1/16; an input is limited to 4 × the reference, so a stutter cannot raise its own bar |
| Stutters per minute | stutters / covered time |
| History | one point per update (1 s): average frame time and the worst frame, last 120 points |

Why these choices:
- **Exact, not approximate.** The window is sorted each second. A histogram would be cheaper but
  its percentiles depend on the bucket width.
- **1% low as a mean** matches what most benchmarking tools call "1% low". The 99th percentile is
  reported as well, for tools that use that instead.
- **Empty instead of guessed.** Values that need more frames than exist are `NaN` and shown as
  "n/a". The same goes for telemetry a platform does not provide (`-1`).
- Java and Rust compute these **bit for bit identically**; `NativeParityTest` checks 200 random
  windows and the self test at every start compares 1100 frames.

System telemetry (Windows, native): process CPU time, system busy and total CPU time (as deltas
per update), process working set and private bytes, total and available physical memory, CPU name.
The Java fallback has process CPU time, system load when the JVM can read it, committed heap
instead of private bytes, and no working set. GPU data is not collected (see KNOWN_ISSUES).

## 2. Test PC

Intel Core i5-7400 (4 cores, 4 threads, 3.0 GHz), Intel HD Graphics 630 (driver 31.0.101.2141),
15.9 GB RAM, Windows 10 Home 22H2 (19045). The game ran on the Java 21.0.7 that Minecraft
downloads (`java-runtime-delta`). The PC was otherwise idle but not cleaned of background
programs. One PC only: other hardware may behave differently.

## 3. Java against Rust (JMH)

`./gradlew frostBench -PfrostNative=require "-PfrostBenchJava=<java.exe of Java 21>"`, source
`src/bench`. JMH 1.37, 3 forks × 5 measured iterations of 1 s after warm-up, with `-prof gc`. Run on
2026-12-12. Results ± the 99.9% error JMH reports. Raw output: `build/frost-bench.json` (not
committed).

| Benchmark | Java | Rust |
|---|---|---|
| Hand over 1 frame | 12.0 ± 0.3 ns | 238 ± 7 ns |
| Hand over 120 frames | 1,457 ± 5 ns | 986 ± 16 ns |
| Hand over 1024 frames | 12,299 ± 149 ns | 6,960 ± 300 ns |
| Statistics, 1 frame | 49 ns | 170 ns |
| Statistics, 3,600 frames (1 min at 60 FPS) | 199 ± 15 µs | 62 ± 1 µs |
| Statistics, 14,400 frames | 907 ± 4 µs | 302 ± 6 µs |
| Statistics, 65,536 frames (full window) | 4.70 ± 0.02 ms | 1.54 ± 0.08 ms |
| Memory allocated per statistics call | 256 to 288 B | 128 to 139 B |
| CPU and memory counters | 49.9 ± 0.8 ms * | 10.0 ± 3.1 µs |
| Empty native call (JNI cost alone) | | 51.8 ± 0.4 ns |
| Recording a frame on the render thread (Java only) | 29.4 ± 0.1 ns | |

\* Java's `OperatingSystemMXBean.getCpuLoad` and `getProcessCpuLoad` each took 47 to 62 ms of CPU
time on this PC and returned -1, because Windows' performance counter database is damaged here
(Minecraft's own library logs errors about the same database). A small separate Java 21 program
confirmed it; `getProcessCpuTime` alone took under 0.001 ms. Since this measurement the Java
fallback stops asking after three failures. How the JVM behaves on a healthy PC was not measured.

**JNI overhead.** A call that does nothing costs 52 ns; handing over one frame costs 238 ns,
because the array is copied in a bounded loop instead of being pinned (pinning stops garbage
collection on Java 21). That is why frames are never handed to Rust one at a time: the render
thread records them in Java (29 ns) and the background thread hands them over once per second.
From about 100 frames per batch Rust is faster.

**What it means for the game.** The statistics run once per second on a background thread. At 60
FPS Rust saves about 0.14 ms of CPU time per second; at 1000 FPS about 3 ms. That does not make
the game faster. Rust is used because it is cheaper and is the only path with the working set; the
Java fallback remains a complete replacement.

## 4. The game: vanilla, Fabric and Frost

### Method

`node tools/perf/run.mjs --java <java.exe 21> --world .gradle/perf-world-2 --rounds 8`, then
`node tools/perf/report.mjs build/perf`. Started 2026-12-13 00:32, finished 02:25 (local time,
UTC+5:30). 40 launches.

Five setups, each started fresh in every round, in a shuffled (seeded) order per round:

| Setup | What runs |
|---|---|
| vanilla | Minecraft 1.21.11 without a loader |
| fabric | Fabric Loader 0.20.1 and Fabric API 0.141.7, no Frost |
| frost-off | + Frost, all modules off, nothing measuring |
| frost-java | + Frost Core measuring with the Java implementation (`-Dfrost.perf.engine=java`, `-Dfrost.perf.log=20`) |
| frost-rust | + Frost Core measuring with the Rust core (`-Dfrost.perf.log=20`) |

The same for all: Java 21.0.7, `-Xms2G -Xmx2G`, window 1280×720, the same `options.txt` (render
distance 12, simulation distance 5, no VSync, frame limit 260, no pause on focus loss), offline
player, and a fresh copy of the same world each launch. The world (seed "frost") was prepared with
a Frost game test: creative, noon, clear weather, no daylight or weather cycle, no mobs, random tick
speed 0, the area around the player generated in advance, the player standing on glass at y 151.

Frame times come from a Java agent (`tools/perf/agent`) that reads vanilla's own frame time graph
(`DebugScreenOverlay`'s 240-frame ring), so every setup is measured by the same code, including
vanilla. It also reads render-thread CPU time and allocation, process CPU time and GC. It holds
the camera still and waits 35 s after the world is visible, then measures two scenes for 40 s
each with 5 s between them:

- **landscape:** looking at the terrain. On this PC the GPU limits it to about 69 FPS.
- **sky:** looking straight up. About 665 FPS, limited by the CPU, so Java overhead shows here first.

The unit of comparison is a launch, not a frame. For each pair the report takes the difference
within the same round and gives a 95% confidence interval (Student's t, 7 degrees of freedom). A
launch is left out if its recorded frames do not cover 98 to 102% of the measured time; none was.

### Results (mean ± standard deviation over 8 launches)

**landscape**

| Setup | Frame time ms | Median ms | 99th pct ms | 1% low FPS | Render CPU ms/frame | Allocated KB/frame | CPU cores used |
|---|---|---|---|---|---|---|---|
| vanilla | 14.439 ± 0.041 | 14.375 ± 0.051 | 16.94 ± 0.80 | 49.4 ± 2.6 | 9.394 ± 0.061 | 531.7 ± 3.8 | 0.789 ± 0.012 |
| fabric | 14.458 ± 0.046 | 14.397 ± 0.035 | 16.66 ± 0.60 | 50.4 ± 2.3 | 9.399 ± 0.153 | 542.6 ± 18.1 | 0.799 ± 0.022 |
| frost-off | 14.456 ± 0.079 | 14.406 ± 0.083 | 16.90 ± 0.73 | 51.2 ± 2.0 | 9.470 ± 0.096 | 534.8 ± 2.5 | 0.801 ± 0.019 |
| frost-java | 14.470 ± 0.057 | 14.408 ± 0.043 | 16.98 ± 0.81 | 50.0 ± 5.7 | 9.432 ± 0.138 | 534.8 ± 3.1 | 0.795 ± 0.020 |
| frost-rust | 14.421 ± 0.016 | 14.366 ± 0.027 | 16.38 ± 0.35 | 52.0 ± 2.3 | 9.361 ± 0.080 | 532.5 ± 2.3 | 0.791 ± 0.011 |

**sky**

| Setup | Frame time ms | Median ms | 99th pct ms | 1% low FPS | Render CPU ms/frame | Allocated KB/frame | CPU cores used |
|---|---|---|---|---|---|---|---|
| vanilla | 1.497 ± 0.005 | 1.348 ± 0.008 | 4.21 ± 0.18 | 211 ± 9 | 1.339 ± 0.008 | 44.6 ± 0.5 | 1.131 ± 0.014 |
| fabric | 1.505 ± 0.008 | 1.360 ± 0.005 | 4.13 ± 0.08 | 210 ± 17 | 1.365 ± 0.019 | 45.1 ± 0.9 | 1.183 ± 0.038 |
| frost-off | 1.504 ± 0.005 | 1.363 ± 0.007 | 4.12 ± 0.05 | 217 ± 4 | 1.376 ± 0.019 | 45.8 ± 0.4 | 1.167 ± 0.039 |
| frost-java | 1.504 ± 0.006 | 1.361 ± 0.003 | 4.12 ± 0.06 | 216 ± 6 | 1.368 ± 0.010 | 45.5 ± 0.5 | 1.181 ± 0.022 |
| frost-rust | 1.505 ± 0.007 | 1.360 ± 0.008 | 4.15 ± 0.10 | 214 ± 8 | 1.375 ± 0.012 | 45.4 ± 0.6 | 1.175 ± 0.041 |

No launch dropped a frame from Frost's recorder (96 log lines, all 0). The Rust core loaded in
every Frost launch (`core 0.2.0, ABI 2`). The logs contain only the expected offline errors
(no Microsoft account, Realms refused).

### Paired differences (95% interval)

Only differences whose interval excludes 0 are listed as findings; all others are inconclusive.
The full table is the output of `report.mjs`.

| Question | Scene | Mean frame time | Other findings |
|---|---|---|---|
| Fabric − vanilla | landscape | +0.019 ms (−0.045 to +0.082), inconclusive | none |
| | sky | +0.008 ms (−0.002 to +0.017), inconclusive | median +0.011 ms (+0.004 to +0.018); render CPU +0.025 ms/frame (+0.012 to +0.039); CPU +0.052 cores (+0.015 to +0.089) |
| Frost off − Fabric | landscape | −0.002 ms (−0.086 to +0.082), inconclusive | none |
| | sky | −0.001 ms (−0.009 to +0.007), inconclusive | allocation +0.78 KB/frame (+0.19 to +1.38) |
| Frost Java − Frost off | landscape | +0.014 ms (−0.046 to +0.074), inconclusive | none |
| | sky | −0.000 ms (−0.008 to +0.008), inconclusive | none |
| Frost Rust − Frost off | landscape | −0.035 ms (−0.105 to +0.034), inconclusive | 99th percentile −0.51 ms (−0.97 to −0.05) |
| | sky | +0.001 ms (−0.007 to +0.009), inconclusive | none |
| Frost Rust − Frost Java | landscape | −0.049 ms (−0.095 to −0.004) | median −0.042 ms, 99th percentile −0.60 ms (−1.02 to −0.18) |
| | sky | +0.001 ms (−0.004 to +0.006), inconclusive | none |

### What this shows

- **Frost with its modules off costs nothing that this test can detect.** Against Fabric alone
  the mean frame time differs by −0.001 ms in the CPU-bound scene, with an interval of ±0.008 ms
  (±0.5% of a 1.5 ms frame). The spec asked to investigate a possible FPS overhead with modules
  off: there is none at this resolution. The one marked difference, 0.78 KB more allocation per
  frame in the sky scene (1.7%), is small, did not change frame times or GC visibly, and is one of
  60 comparisons, where about 3 would be marked by chance at 95%. It is not confirmed.
- **Measuring with Frost Core costs nothing detectable either**, with Java or with Rust: every
  frame-time difference against Frost off is inconclusive, within ±0.008 ms in the sky scene.
- **Rust looked better than Java and than Frost off in the GPU-bound scene** (99th percentile
  0.5 to 0.6 ms lower). Measuring cannot make the game faster than not measuring, so this is not
  caused by Frost Core: frost-rust simply had the calmest launches (its standard deviation is a
  third of the others'). It is treated as chance, and should be checked with more rounds before
  anyone claims it.
- The apparent Fabric sky CPU and median costs are leads only. The section 4 reanalysis in ADR-0027 found no difference surviving Holm.
- In the GPU-bound scene every setup is within 0.05 ms of the others: at 69 FPS the GPU decides.

### What this does not show

- Only one PC, an integrated GPU and one world. A faster GPU would make more scenes CPU-bound.
- No movement, no chunk loading during measurement, no entities, no multiplayer. Those are where
  stutter comes from in practice, and they are harder to repeat exactly.
- Frost modules (FPS display, and so on) were off in every Frost setup. Section 5 measures their cost in a separate run.
- 8 rounds resolve about ±0.01 ms in the sky scene and ±0.08 ms in the landscape scene; smaller
  effects would not be seen.

## 5. M3C.1: each module, all modules, Rust against the Java fallback

**No average FPS difference passed both checks.** The clearest cost was in the sky scene.
With all five modules enabled and monitoring off, median frame time rose by 0.084 ms
and render-thread allocation by 38.33 KiB per frame compared with Frost off. The direct
Rust versus Java fallback comparison was inconclusive for every metric after correction.

### Run and inclusion audit

The run started on 2026-12-13 at 14:48 UTC. The run manifest records HEAD `527de21`.
Analysis on 2026-12-14 used the tools at `ad677ac`. The recorded revision identifies
the checkout at launch. It does not establish the binary provenance of the mod JAR.

- Windows 10 build 19045, Balanced power plan, i5-7400, HD Graphics 630 (31.0.101.2141),
  15.9 GB RAM, Java 21.0.7+6-LTS, Minecraft 1.21.11, Loader 0.20.1 and Fabric API 0.141.7+1.21.11.
- Six rounds of 11 setups in seeded order (20261212). Each launch used a fresh copy of
  the same world, 1280 × 720 windowed, 2 GiB heap, distances 12/5, VSync and sound off.
  After 35 s warm-up, each scene had 5 s settling and 30 s measurement. Landscape and
  sky used fixed views. Pan turned 18°/s at pitch 10° without moving the player.
- **66 attempts, 65 completed, 195 scenes, 1,553,231 frames.** The agent stopped
  `r03-vanilla` when a screen opened (class `grx`, recorded in its .json.agent.error).
  It produced no launch JSON. The report's “Left out: 0” counts rejected results only.
  All completed scenes covered 99.94–100.09% of wall time, within the 98–102% rule.
  The logs agreed with the core fields, including all six Rust and six forced Java runs.
- Frost-off disables every module. Each individual setup enables only its namesake.
  Frost-all enables all five with monitoring off. Both monitored variants set
  `-Dfrost.perf.log=20`. Only frost-all-java sets `-Dfrost.native.disable=true`.
  This measures the real fallback, including its different telemetry coverage.

### Launch means

Every cell averages per-launch statistics with equal launch weight. The lows use the
slowest 1% and 0.1% of frames as defined in section 1. Stutters are events per minute.
Use paired differences below for inference, especially where the vanilla launch is missing.

#### Landscape

| Setup | n | FPS | Mean ms | p99 ms | 1% low FPS | 0.1% low FPS | Stutters/min | CPU cores |
|---|---|---|---|---|---|---|---|---|
| vanilla | 5 | 67.3 | 14.859 | 19.95 | 40.0 | 23.6 | 5.20 | 0.788 |
| fabric | 6 | 67.8 | 14.745 | 20.46 | 39.0 | 24.2 | 5.33 | 0.788 |
| frost-off | 6 | 68.6 | 14.585 | 19.63 | 42.9 | 28.0 | 5.33 | 0.794 |
| frost-fps | 6 | 67.9 | 14.731 | 20.67 | 40.4 | 26.9 | 3.33 | 0.784 |
| frost-cps | 6 | 68.3 | 14.651 | 20.36 | 38.1 | 21.4 | 7.66 | 0.794 |
| frost-coordinates | 6 | 68.7 | 14.560 | 20.40 | 39.5 | 24.6 | 5.00 | 0.826 |
| frost-keystrokes | 6 | 68.2 | 14.684 | 20.47 | 38.2 | 24.3 | 6.00 | 0.825 |
| frost-fullbright | 6 | 67.1 | 14.922 | 20.60 | 34.7 | 18.7 | 6.66 | 0.789 |
| frost-all | 6 | 69.1 | 14.482 | 19.77 | 44.2 | 32.9 | 3.67 | 0.804 |
| frost-all-rust | 6 | 66.5 | 15.052 | 23.88 | 37.3 | 22.9 | 10.66 | 0.809 |
| frost-all-java | 6 | 67.6 | 14.801 | 19.89 | 39.4 | 24.2 | 6.00 | 0.810 |

#### Sky

| Setup | n | FPS | Mean ms | p99 ms | 1% low FPS | 0.1% low FPS | Stutters/min | CPU cores |
|---|---|---|---|---|---|---|---|---|
| vanilla | 5 | 656.1 | 1.525 | 4.21 | 188.8 | 97.4 | 10.00 | 1.135 |
| fabric | 6 | 653.3 | 1.532 | 4.31 | 178.7 | 80.7 | 9.66 | 1.178 |
| frost-off | 6 | 663.0 | 1.510 | 4.20 | 186.8 | 86.2 | 10.99 | 1.179 |
| frost-fps | 6 | 644.8 | 1.552 | 4.29 | 182.8 | 91.0 | 11.66 | 1.220 |
| frost-cps | 6 | 654.4 | 1.530 | 4.21 | 192.4 | 109.1 | 6.33 | 1.198 |
| frost-coordinates | 6 | 648.9 | 1.544 | 4.22 | 195.3 | 112.9 | 9.33 | 1.228 |
| frost-keystrokes | 6 | 640.3 | 1.564 | 4.30 | 175.6 | 88.0 | 16.66 | 1.216 |
| frost-fullbright | 6 | 644.3 | 1.553 | 4.34 | 166.3 | 76.1 | 15.33 | 1.188 |
| frost-all | 6 | 639.4 | 1.565 | 4.13 | 196.9 | 99.7 | 10.00 | 1.260 |
| frost-all-rust | 6 | 601.9 | 1.667 | 4.79 | 160.2 | 69.8 | 26.32 | 1.237 |
| frost-all-java | 6 | 624.4 | 1.603 | 4.30 | 179.8 | 85.0 | 10.33 | 1.244 |

#### Pan

| Setup | n | FPS | Mean ms | p99 ms | 1% low FPS | 0.1% low FPS | Stutters/min | CPU cores |
|---|---|---|---|---|---|---|---|---|
| vanilla | 5 | 84.7 | 11.801 | 21.94 | 34.5 | 21.3 | 32.39 | 1.279 |
| fabric | 6 | 85.8 | 11.661 | 21.27 | 36.4 | 21.3 | 32.32 | 1.248 |
| frost-off | 6 | 86.8 | 11.521 | 20.71 | 38.4 | 22.6 | 26.66 | 1.274 |
| frost-fps | 6 | 85.8 | 11.657 | 20.01 | 38.5 | 22.3 | 23.99 | 1.250 |
| frost-cps | 6 | 86.4 | 11.584 | 20.96 | 36.3 | 21.5 | 26.32 | 1.244 |
| frost-coordinates | 6 | 87.0 | 11.505 | 20.16 | 39.5 | 25.0 | 22.00 | 1.240 |
| frost-keystrokes | 6 | 84.7 | 11.831 | 25.97 | 31.5 | 18.5 | 43.99 | 1.249 |
| frost-fullbright | 6 | 84.6 | 11.835 | 23.35 | 29.6 | 15.3 | 39.99 | 1.242 |
| frost-all | 6 | 87.6 | 11.418 | 19.16 | 40.6 | 25.3 | 22.66 | 1.256 |
| frost-all-rust | 6 | 83.9 | 11.930 | 24.50 | 31.7 | 17.4 | 44.98 | 1.253 |
| frost-all-java | 6 | 85.7 | 11.683 | 20.83 | 37.8 | 22.6 | 27.32 | 1.245 |

### Paired differences

Each difference subtracts the second setup from the first within the same round. The
sampling unit is a launch. Comparisons with vanilla use five matched rounds and all
others use six. Brackets are two-sided, unadjusted 95% Student t intervals. A **★**
requires both an interval excluding zero and rejection by Holm at 5% across all
540 tests (12 contrasts × 3 scenes × 15 metrics, ADR-0027). Of those, 440 intervals
included zero, 83 were unconfirmed leads and 17 rows passed both checks. Process
memory was sampled once after the final scene and appears three times in the report.
Counting each memory result once leaves **11 distinct findings**. The correction
still includes all 540 tests.

#### All confirmed differences

Positive values mean higher cost for the first setup. Memory uses MiB and allocation
uses KiB, following the byte divisors in stats.mjs. Memory entries use five pairs.
All sky entries use six.

| Sample | First − second | Metric | Difference [95% CI] |
|---|---|---|---|
| End of launch | fabric − vanilla | Working set (MiB) | +99.94 [+88.47, +111.42] ★ |
| End of launch | fabric − vanilla | Private memory (MiB) | +56.76 [+46.98, +66.54] ★ |
| End of launch | frost-off − vanilla | Private memory (MiB) | +55.15 [+46.23, +64.06] ★ |
| Sky | frost-fps − frost-off | Render allocation (KiB/frame) | +4.44 [+3.73, +5.16] ★ |
| Sky | frost-cps − frost-off | Render allocation (KiB/frame) | +4.26 [+3.55, +4.96] ★ |
| Sky | frost-coordinates − frost-off | Render allocation (KiB/frame) | +14.14 [+13.41, +14.86] ★ |
| Sky | frost-keystrokes − frost-off | Render allocation (KiB/frame) | +17.42 [+16.84, +17.99] ★ |
| Sky | frost-all − frost-off | Median frame time (ms) | +0.084 [+0.075, +0.092] ★ |
| Sky | frost-all − frost-off | Render CPU (ms/frame) | +0.122 [+0.095, +0.149] ★ |
| Sky | frost-all − frost-off | Render allocation (KiB/frame) | +38.33 [+37.05, +39.61] ★ |
| Sky | frost-all − frost-off | GCs/min | +5.33 [+4.25, +6.41] ★ |

The two comparisons against vanilla include the loader and API. Frost-off versus
Fabric showed no confirmed memory difference. The four HUD modules each increased
allocation in the sky scene. Fullbright alone had no confirmed effect. The run did
not isolate the allocation sites or establish a causal chain from allocation to GC
or frame time.

#### Average FPS differences [95% CI]

All 36 average FPS comparisons are unconfirmed. A range wholly above or below zero
is a lead here. A range spanning zero is inconclusive.

| First − second | landscape | sky | pan |
|---|---|---|---|
| fabric − vanilla | +0.29 [-2.69, +3.27] | -4.54 [-38.16, +29.09] | +0.75 [-2.30, +3.81] |
| frost-off − fabric | +0.74 [-1.35, +2.83] | +9.63 [-18.34, +37.60] | +1.02 [-2.12, +4.17] |
| frost-off − vanilla | +1.66 [-0.14, +3.46] | +13.72 [-6.58, +34.02] | +2.77 [+1.04, +4.50] |
| frost-fps − frost-off | -0.67 [-3.38, +2.04] | -18.14 [-52.49, +16.21] | -1.00 [-5.38, +3.38] |
| frost-cps − frost-off | -0.30 [-2.52, +1.92] | -8.60 [-36.09, +18.88] | -0.45 [-3.78, +2.88] |
| frost-coordinates − frost-off | +0.12 [-1.88, +2.11] | -14.05 [-45.01, +16.91] | +0.13 [-3.02, +3.28] |
| frost-keystrokes − frost-off | -0.42 [-2.83, +1.99] | -22.64 [-49.90, +4.62] | -2.14 [-6.39, +2.11] |
| frost-fullbright − frost-off | -1.50 [-3.84, +0.85] | -18.68 [-38.91, +1.56] | -2.28 [-4.60, +0.04] |
| frost-all − frost-off | +0.47 [-0.92, +1.85] | -23.54 [-40.04, -7.04] | +0.75 [-1.20, +2.70] |
| frost-all-rust − frost-all | -2.55 [-4.86, -0.23] | -37.53 [-62.16, -12.90] | -3.68 [-6.15, -1.22] |
| frost-all-java − frost-all | -1.46 [-3.27, +0.35] | -14.97 [-30.92, +0.97] | -1.94 [-4.22, +0.34] |
| frost-all-rust − frost-all-java | -1.09 [-3.89, +1.72] | -22.56 [-49.71, +4.59] | -1.74 [-5.32, +1.83] |

The direct Rust-minus-Java pan 0.1% low was −5.15 FPS [−10.03, −0.26], a lead
that failed Holm. No FPS low, p99, p99.9, stutter rate or mean frame time passed
both checks. These data establish neither equivalent performance nor an FPS gain.
Short scenes and five or six pairs limit sensitivity, particularly for rare stalls.
This single PC has a known Windows CPU-counter problem. The run cannot establish
costs on other machines, during chunk streaming or multiplayer, or GPU time per frame.

Reproduce with section 6. For the saved run, `node tools/perf/report.mjs build/perf-modules`
writes report.md and results.json plus launches.csv (195 rows), summary.csv (495)
and comparisons.csv (540). The latter includes all metrics and Holm flags, including
metrics omitted from the Markdown report's headline columns.

## 6. Running the measurements, also on other hardware

M3D added `--frost-baseline <jar>` (setups with `jar: 'baseline'`, such as `frost-all-m3c` in the
`m3d` suite) and the `profile` suite for Flight Recorder recordings (section 7).

### JMH (Java against Rust)

Section 3. About 10 minutes. Close other programs.

### The game comparison (`tools/perf`)

**What you need**

| Thing | How to get it |
|---|---|
| Node.js 22 or newer | nodejs.org |
| A JDK 21 or newer as `JAVA_HOME` | compiles the measuring agent |
| Java 21 to run the game | the one Minecraft's launcher downloads (`.minecraft/runtime/java-runtime-delta/...`) or any Java 21 |
| A Minecraft 1.21.11 installation | any folder with `versions/1.21.11`, `libraries` and `assets`: your `.minecraft` after starting 1.21.11 once, or `launcher/e2e/output-launch/home/library` from `npm run e2e:launch`. Fabric setups also need Fabric Loader 0.20.1's libraries in it: start Fabric 0.20.1 for 1.21.11 once, or let `npm run e2e:launch` do it |
| The Frost jar, Fabric API and Loom's mappings | `./gradlew build` (puts them in `build/libs` and Gradle's cache; set `GRADLE_USER_HOME` if yours is not `~/.gradle`) |
| The test world | `./gradlew runClientGameTest -PfrostPhase=perfworld`; the log names the save folder; copy it somewhere outside `build/`, for example `.gradle/perf-world-2` |

**Run**

```
node tools/perf/run.mjs --java <java 21> --world <save folder> --library <.minecraft> [--suite modules] [--rounds 6]
node tools/perf/report.mjs build/perf-modules
```

| Option | Default | Meaning |
|---|---|---|
| `--suite` | `modules` | `modules` (M3C.1, 11 setups, about 3.5 h for 6 rounds), `quick` (5 setups, to see that everything starts), `m3c` (the five setups of section 4) |
| `--setups` | the suite's | a comma separated subset, names in `tools/perf/setups.mjs` |
| `--rounds` | 6 | rounds; each starts every setup once in a seeded random order |
| `--warmup`, `--measure` | 35, 30 | seconds after the world is visible, and per scene |
| `--scenes` | `landscape,0,20;sky,0,-90;pan,0,10,18` | `name,yaw,pitch[,degrees per second]` |
| `--fabric-api`, `--frost` | from Gradle's cache and `build/libs` | other jars |
| `--out` | `build/perf-<suite>` | where launches and the report go |
| `--resume` | off | skip launches that already have a result |

Every launch writes `rNN-<setup>.json` (every frame time, CPU, allocation, GC, heap samples,
process memory, the Frost core the log names) and its game log. `run.json` holds the settings, the
Frost commit and a description of the PC (`node tools/perf/hardware.mjs` prints it alone).
`report.mjs` writes `report.md`, `results.json`, `launches.csv`, `summary.csv` and
`comparisons.csv`, and leaves out launches whose frames do not cover 98 to 102% of the measured
time or whose log names the wrong Frost core.

**Kept the same in every launch:** Java and `-Xms2G -Xmx2G`, window 1280×720 (not fullscreen),
a fresh `options.txt` (render distance 12, simulation distance 5, no VSync, frame limit 260 which
means unlimited, sound off, every other option at the game's default), a fresh copy of the same
world, offline player, the same warm-up and scenes, the same agent. Frost's profile names every
module, so a module's default never decides.

**For a result that means something:**
- Use the PC for nothing else while it runs. Plug a laptop in and use the same power plan for all
  launches; `run.json` records the plan on Windows.
- The display must be at least 1280×720; the game window must stay visible (a minimized window
  is not measured).
- Run at least 5 rounds. Compare setups only within one run on one PC; never pool PCs.
- A difference counts as found when its 95% interval excludes 0 **and** it holds after Holm's
  correction (★ in the report). An interval that excludes 0 without ★ is a lead for a longer run.
  An interval containing zero is inconclusive. It does not demonstrate equivalence.
- Share `run.json` (hardware), `report.md` and `results.json`; the game logs if something failed.

**On Linux and macOS** the runner picks the right libraries and reads memory through `/proc` or
`ps`, but it has only been run on Windows. The jar bundles the native core only for the system
that built it (`./gradlew build` with Cargo). Without it, `frost-all-rust` runs the Java fallback
and the report leaves those launches out as "wrong core"; every other setup is unaffected.

### In the game

`/frost perf start`, then `/frost perf`, or `-Dfrost.perf.log=<seconds>`.

## 7. M3D: Frost's own render-thread allocation

**Result: with every module on, Frost's extra render-thread allocation in the sky scene fell
from 39.03 to 20.09 KiB per frame, a 48.5% cut. The 80% goal was not reached.** No FPS,
frame-time, stutter or GC difference between the two builds passed both checks.

### Where the bytes came from (Java Flight Recorder)

`node tools/perf/run.mjs ... --suite profile --frost build/m3d/frost-m3c.jar` recorded one launch
of `frost-all-jfr` (all modules, `settings=profile`, 110 s from the start of the landscape scene);
`java tools/perf/JfrAlloc.java <file.jfr> "Render thread" 25 9 <markers>` sums the sample weights.
JFR slows the game (sky 401 FPS instead of about 650), so these are shares, not costs.

In the sky part of the recording (65 to 95 s), 30.6% of render-thread allocation had a Frost frame
on its stack. Of that:

| Where (stack passes through) | Share of Frost's | Avoidable inside the vanilla GUI path? |
|---|---|---|
| `Language.getVisualOrder` (ICU `Bidi`, Arabic shaping, `StringBuilder`, lists), called by `GuiGraphics.drawString(Font, String, ...)` on every call | 65.6% | yes: the result only changes when the string or language does |
| `GuiRenderState.submitText`: `GuiTextRenderState`, glyph preparation (`BakedGlyph` instances, lists) | 20.0% | no: created per element per frame by Minecraft |
| `GuiGraphics.fill`: `ColoredRectangleRenderState`, `Matrix3x2f`, bounds | 5.1% | no |
| `Font.width` (`StringSplitter` lambda, `MutableFloat`) | 3.2% | partly: halved in `drawLabel`; a cache needs a font-reload signal |

Frost's own module code, the event bus and JNI did not appear: no Frost frame allocated except
the canvas calls into Minecraft, and nothing in a HUD frame calls native code. With the monitor on,
native calls happen once a second on the monitor's thread. The Rust core therefore cannot help the
render thread, and none of this work was moved to Rust (ADR-0028).

A recording of `frost-off-jfr` (same jar, modules off) and one of the optimised jar confirm the
picture: after the change no Frost stack passes through `getVisualOrder`, and the remaining Frost
share is glyph preparation and fills. The optimised recording's result JSON was cut short when the
session ended (not analysed); its `.jfr` is complete.

### What changed

`GuiGraphicsCanvas` draws through `drawString(Font, FormattedCharSequence, ...)` with the sequence
kept per string in `TextLayoutCache` (64 strings, least recently used out, cleared when the language
changes). `HudModule.drawLabel` measures its text once. `HudAllocationTest` checks that a steady
frame of the four HUD modules allocates nothing in Frost's code (20,000 frames, under 1 KiB).

### The comparison run

`node tools/perf/run.mjs --suite m3d --rounds 6 --frost build/m3d/frost-m3d.jar --frost-baseline build/m3d/frost-m3c.jar --out build/perf-m3d`,
then `node tools/perf/report.mjs build/perf-m3d`. Same PC, Java, world, options, warm-up and
scenes as section 5. Started 2026-12-14 06:07 UTC at commit `1d9a2a6`; `run.json` records the
SHA-256 of both jars (new in M3D). `frost-all-m3c` is the M3C build (`527de21`, unchanged code
through `2d8a2c9`); `frost-all` is the M3D build.

- **24 attempts, 23 completed.** `r02-frost-all` stopped when the pause screen opened
  (`class_433`, in its `.json.agent.error`; the log shows "Saving and pausing game" 40 s after
  start). The cause is unknown. **The PC was not idle:** Codex's computer-use processes were found
  running afterwards, started before this run. Pairing within rounds limits, but cannot exclude,
  their influence. Comparisons with `frost-all` use the five complete rounds.
- All 23 launches were accepted by the report (frame coverage and core checks).

Differences within the same round, 95% interval, ★ = also holds after Holm over all 225 tests:

| Scene | a − b | Render allocation KiB/frame | Median ms | Render CPU ms/frame | GCs/min |
|---|---|---|---|---|---|
| sky | frost-all-m3c − frost-off (before) | +39.03 [+38.79, +39.27] ★ | +0.052 [+0.036, +0.068] | +0.110 [+0.075, +0.144] | +3.66 [+2.08, +5.25] |
| sky | frost-all − frost-off (after) | +20.09 [+19.40, +20.78] ★ | +0.034 [−0.000, +0.069] | +0.060 [−0.006, +0.126] | +2.80 [−0.53, +6.13] |
| sky | frost-all − frost-all-m3c | −18.99 [−19.78, −18.20] ★ | −0.020 [−0.043, +0.003] | −0.046 [−0.101, +0.008] | −1.20 [−5.35, +2.95] |
| pan | frost-all − frost-all-m3c | −20.72 [−25.23, −16.21] ★ | −0.152 [−0.393, +0.090] | −0.075 [−0.350, +0.200] | +0.40 [−3.68, +4.48] |
| landscape | frost-all − frost-all-m3c | −20.95 [−27.42, −14.48] | −0.148 [−0.340, +0.044] | −0.086 [−0.509, +0.336] | −0.40 [−4.08, +3.28] |
| sky | frost-all − fabric | +21.03 [+18.79, +23.27] ★ | +0.052 [+0.038, +0.067] | +0.089 [+0.032, +0.147] | +3.20 [+0.37, +6.03] |

Average FPS, frame-time difference between the builds: inconclusive in all three scenes
(sky +3.98 FPS [−21.1, +29.1]). The median and CPU leads point the expected way but are not
established. Frost with modules off against Fabric: nothing passed either check. One more row holds after Holm:
in pan, frost-all-m3c had 4.33 fewer GCs a minute than frost-off [−5.19, −3.48]. Fewer collections
with more allocation is not plausible as an effect of the modules; GC counts over 30 s are coarse
(whole collections), so this is treated as chance.

### Why 48% and not 80%

The cut matches the avoidable part: about two thirds of what had a Frost frame on its stack.
The rest of Frost's cost is what Minecraft creates for every drawn element (text render states,
glyph lists, rectangles) plus work done later in `GuiRenderer` for those elements, which carries no
Frost frame. Inside the vanilla `GuiGraphics` path, 80% is not reachable without drawing fewer
elements. Reaching it would need the HUD drawn into a texture and redrawn only when its content
changes (ADR-0028, "not done"), which is a separate piece of work with its own compatibility risks.

## 8. M3E: Minecraft itself under heavier workloads

**Result: no Frost optimisation of Minecraft was established. The particle collision shortcut
(ADR-0029) changed nothing measurable and was removed. Sodium, Lithium, FerriteCore and
ImmediatelyFast together gave +30 to +43 FPS (★) in every steady scene on this PC.**

Design, profiles and candidate list: `docs/specifications/M3E-PERFORMANCE-INVESTIGATION.md`.

### Workloads and tools

Two worlds made by game tests (`-PfrostPhase=workloadworld`, `-PfrostPhase=particleworld`), the
player flying 12 blocks above the dark forest at x −928, z −928, seed "frost", 20 chunks generated
around it, the perf world's frozen rules. `perf-world-workloads`: 400 animals and villagers without
AI to the north. `perf-world-particles`: 289 lit campfires to the south. Scenes: `particles`
(yaw 0, pitch 30), `forest` (yaw 90, pitch 20; in the particle world the smoke is behind the
player but still ticks), `entities` (yaw 180, pitch 30), `fly` (yaw 90, pitch 10, moving west at
20 blocks/s, so chunks generate, load and mesh). Optimised mods: Sodium 0.8.15, Lithium 0.21.4,
FerriteCore 8.2.0, ImmediatelyFast 1.14.3 for 1.21.11, from Modrinth's API, SHA-512 checked, kept
in `build/m3e/optimised` (not committed). New in `tools/perf`: flying scenes, `--render-distance`,
`--optimised-mods`, setups that record Flight Recorder profiles of exactly the measured scenes, and
`JfrHot.java` to read them.

### Benchmark

`node tools/perf/run.mjs --suite m3e --rounds 5 --optimised-mods build/m3e/optimised --frost build/m3e/frost-m3e.jar`
with `--world .gradle/perf-world-particles --scenes "particles,0,30;forest,90,20" --out build/m3e/bench-particles`
and with `--world .gradle/perf-world-workloads --scenes "entities,180,30;fly,90,10,0,20" --out build/m3e/bench-workloads`.
Frost jar from commit `feee129`, SHA-256 `c8067058…eaf14`. Same PC, Java, options (render distance
12), warm-up, settle and measuring times as section 5. Started 13:02 UTC on 2026-12-14. 60 launches,
all accepted. The particle world ran in one go (13:02 to 14:22 UTC); the workload world's run
stopped after 12 launches when the session ended and was resumed at 15:45 UTC with `--resume`, so
its rounds 3 to 5 ran about 80 minutes later than rounds 1 and 2. Codex processes were running on
the PC throughout; one `frost-m3e-off` entities launch was far slower than the rest (standard
deviation 10 FPS against 1.6 for Fabric), cause unknown.

Average FPS, launch means:

| Setup | particles | forest | entities | fly |
|---|---|---|---|---|
| fabric | 61.9 | 70.0 | 67.8 | 249.9 |
| frost-m3e-off (Frost, every module off) | 61.7 | 69.7 | 62.4 | 234.1 |
| frost-m3e (Frost, shortcut on) | 61.8 | 69.9 | 64.2 | 237.9 |
| optimised | 91.6 | 113.2 | 97.9 | 282.6 |
| optimised-frost-off | 91.4 | 113.4 | 95.4 | 271.6 |
| optimised-frost | 91.3 | 112.3 | 97.9 | 270.1 |

Paired differences, 95% interval, ★ = also holds after Holm over the run's 210 tests:

| a − b | particles FPS | forest FPS | entities FPS | fly FPS |
|---|---|---|---|---|
| frost-m3e − frost-m3e-off (shortcut, Fabric) | +0.08 [−0.17, +0.33] | +0.17 [−0.67, +1.01] | +1.71 [−0.63, +4.05] | +3.8 [−61.5, +69.0] |
| optimised-frost − optimised-frost-off (shortcut, optimised) | −0.13 [−0.46, +0.20] | −1.08 [−3.77, +1.62] | +2.49 [−7.73, +12.72] | −1.4 [−44.1, +41.3] |
| frost-m3e-off − fabric (Frost present) | −0.16 [−0.45, +0.13] | −0.27 [−1.08, +0.54] | −5.35 [−16.40, +5.70] | −15.8 [−52.2, +20.7] |
| optimised-frost-off − optimised (Frost present) | −0.17 [−0.55, +0.21] | +0.10 [−0.16, +0.36] | −2.47 [−11.97, +7.03] | −11.1 [−49.8, +27.7] |
| optimised − fabric | **+29.72 [+29.32, +30.13] ★** | **+43.26 [+42.79, +43.73] ★** | **+30.09 [+29.12, +31.06] ★** | +32.8 [+16.6, +48.9] |

- **The shortcut:** no FPS, mean or 99th percentile frame time, 1% or 0.1% low, stutter or GC
  difference passed Holm. One allocation row did: in the entity scene with the optimised mods,
  render-thread allocation +108 KiB/frame [+87, +129] ★ with the shortcut on, in a scene without
  particle sources, where the shortcut has almost nothing to do; its own code allocates nothing by
  construction (not measured separately). Unexplained (KNOWN_ISSUES).
  Leads only (interval excluding 0, not Holm): process CPU
  +0.033 cores [+0.019, +0.048] in the Fabric particle scene, render CPU +0.17 ms/frame
  [+0.03, +0.31] in the optimised forest scene (costs, not gains); median −0.55 ms [−1.03, −0.07] in
  the Fabric particle scene; stutters −22/min in Fabric fly, where the scene's own spread is
  ±50/min.
- **Why:** a profile with the shortcut on (`build/m3e/profile-shortcut`, one launch) still had
  `BlockCollisions` at 39.2% (particles) and 57.6% (forest) of render-thread Java samples, plus
  7.9 to 8.0% for the check. The searches rarely lie wholly in air: ADR-0029.
- **Frost present:** with every module off, no frame-time, FPS, low or stutter row passed Holm
  against Fabric or against the optimised mods. Not proof of zero cost; the entity and fly
  intervals are wide. In the particle world Frost allocated more on the render thread than Fabric:
  off − Fabric +148 KiB/frame [+98, +197] (particles) and +111 [+84, +138] (forest), leads;
  shortcut on − Fabric +108 and +95, ★. About 3% of the 4 MB Fabric allocates per frame there.
  M3C found +0.8 KiB/frame in the sky scene, so this grows with the workload. Not explained here
  (KNOWN_ISSUES).
- **The optimised mods:** frame time −5.25 ms (particles), −5.46 ms (forest), −4.54 ms (entities),
  each ★; 1% low +46.7 FPS (forest, ★); process CPU −0.28 to −0.34 cores (★ in particles and
  forest). Working set +52 MB in the particle world and +196 MB in the workload world (leads).
- `fly` is too noisy for comparisons at 5 rounds (standard deviation 50 to 77 FPS within a setup):
  chunk generation on the integrated server runs at the same time and varies between launches.

### What this does not show

One PC with an integrated GPU, synthetic and extreme workloads (289 campfires), single player
only (no multiplayer measurements), render distance 20 profiled but not benchmarked, GPU time not
measured. Profiles are one launch per setup.
