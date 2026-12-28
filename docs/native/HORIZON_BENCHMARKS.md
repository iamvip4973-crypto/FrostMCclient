# Horizon: benchmarks on the reference PC

Part of milestone N0.1. Measured on 2026-12-24 with Horizon at commit `23f0a20`, built by us from unchanged source.
Scripts and the numbers of every run: `engine/experiments/horizon-bench`.

## Result

On this PC, at render distance 12, **Horizon was clearly faster and much smoother than every Java setup**: 66% more FPS than
vanilla, 27% more than Sodium and 22% more than the full mod stack, with 2.6 to 3 times their 1% lows and less than half their
memory. In the mountain scene its FPS lead over Sodium (6%) is too small to be certain.

This says that a Rust client can beat Java on weak hardware. It says nothing yet about an engine Frost would write.

## Setup

| | |
|---|---|
| PC | i5-7400 (4 cores), Intel HD Graphics 630, 16 GB, Windows 10 22H2 |
| Game version | 26.4.1 for all four, same seed, a new world in every launch |
| Vanilla | 26.4.1 on Fabric Loader, only the small driver mod that flies and records |
| Sodium | the same with Sodium 0.9.4 |
| Full stack | Sodium 0.9.4, Lithium 0.27.1, FerriteCore 9.0.0, ImmediatelyFast 1.18.0, Entity Culling 1.12.3, Fabric API 0.170.1 |
| Java | JDK 25.0.2, 2 GB heap, the options of the official launcher |
| Graphics | all four through Vulkan on the same Intel driver (1.3.215), 1280x720 window, VSync off, no FPS limit |
| Options | one `options.txt` for all: render and simulation distance 12, vanilla's Fancy settings |
| Workload | four places, 12 seconds of flight each at 16 blocks/s, after the terrain around the start had loaded |
| Launches | 4 of each setup, order rotated, 16 in total |

The flight uses Horizon's own `tools/perf_bench.py`. Our wrapper keeps the raw data, adds CPU and GPU time and waits for a quiet PC.
We changed one thing: its driver mod still asked for Minecraft 26.3.

**Frost Classic is not included.** It exists for 1.21.11 only, so no equal comparison is possible.

## Averages over the four scenes

Mean of 4 launches ± 95% confidence interval.

| | Vanilla | Sodium | Full stack | Horizon |
|---|---|---|---|---|
| FPS | 71.5 ± 8.3 | 93.2 ± 6.0 | 97.0 ± 4.6 | **118.5 ± 6.5** |
| 1% low, FPS | 17.1 ± 2.5 | 17.1 ± 2.9 | 19.7 ± 2.8 | **51.7 ± 8.4** |
| 0.1% low, FPS | 13.1 ± 2.5 | 11.4 ± 3.4 | 14.5 ± 1.8 | **36.6 ± 11.9** |
| Median frame, ms | 12.0 ± 1.2 | 8.8 ± 0.5 | 8.7 ± 0.3 | 8.5 ± 0.5 |
| 99th percentile frame, ms | 50.4 ± 7.0 | 47.2 ± 5.8 | 43.1 ± 6.0 | **16.3 ± 0.2** |
| Longest frame, ms | 85 ± 20 | 109 ± 42 | 89 ± 19 | **31 ± 16** |
| CPU, share of all 4 cores | 67% ± 3 | 76% ± 2 | 74% ± 3 | **29% ± 2** |
| GPU | 79% ± 3 | 74% ± 1 | 77% ± 3 | 97% ± 1 |
| Memory in flight, MB | 2,406 ± 42 | 2,530 ± 142 | 2,464 ± 16 | **1,137 ± 10** |
| Start to title screen, s | 20.1 ± 6.4 | 21.6 ± 0.9 | 23.5 ± 2.6 | **7.5 ± 1.6** |
| Start to playing in a new world, s | 61.4 ± 5.5 | 78.9 ± 7.9 | 81.9 ± 6.9 | **25.5 ± 2.6** |
| Terrain after a teleport, s | 27.5 ± 2.3 | 30.7 ± 0.9 | 29.2 ± 1.3 | **15.9 ± 1.7** |

The low figures are the average of the slowest 1% and 0.1% of frames. A 12 second flight has about 1,000 frames, so the 0.1% low
rests on one or two frames per flight: read it as "the worst hitch".

## FPS by scene

| Scene | Vanilla | Sodium | Full stack | Horizon | Horizon against Sodium | against the stack |
|---|---|---|---|---|---|---|
| Village | 66.2 | 84.0 | 91.6 | 137.4 | +53 ± 14 | +46 ± 14 |
| Forest | 63.2 | 86.4 | 92.3 | 106.4 | +20 ± 7 | +14 ± 5 |
| Ocean | 75.3 | 94.1 | 98.8 | 115.1 | +21 ± 8 | +16 ± 7 |
| Mountain | 81.4 | 108.2 | 105.4 | 115.0 | +7 ± 8, **unclear** | +10 ± 5 |

## What explains the difference

- The median frame of Horizon and Sodium is almost the same (8.5 and 8.8 ms). **Sodium already draws about as fast.** Horizon
  wins because it has far fewer slow frames.
- Horizon keeps the GPU busy (97%) and leaves most of the CPU free. The Java setups use 67 to 76% of the CPU, partly for creating
  and loading terrain during the flight, and the GPU has to wait. On four cores that shows as stutter.
- So the lead should shrink with more CPU cores, and when standing still in a loaded world. We did not measure either. Horizon's
  own claim is 38% over Sodium on a Ryzen 9800X3D with an RTX 5080.

The second and third point are our reading of the CPU, GPU and frame time figures. We did not profile it.

## How equal is the comparison?

| Point | Judgement |
|---|---|
| Picture | We compared captures of two scenes at the same place. Shape of the terrain, fog, water, flowers, buildings, clouds and view distance look the same. Trees differ slightly, as they do between two vanilla runs. No difference in quality that would explain the speed |
| Resolution | 1280x720 at 100% scale reported by both. FSR and dynamic resolution were off |
| World | 0.15% of blocks differ from vanilla, and 0.14% between two vanilla runs (HORIZON_EVALUATION.md) |
| Behaviour | Both run a complete singleplayer world. Mobs differ by chance |
| Java warm-up | Every launch is new and each scene is flown once, so Java's compiler is still at work. That is how a session starts, but a long session would treat Java better |
| Frame times | Each program records its own. The sum matches the 12 seconds measured outside for every run |
| Mods | The Java setups can run thousands of mods. Horizon cannot run Java mods. **This is not the same product** |

## Runs that were thrown out

- The first series ran from 20:59 to 22:11. From about 21:24 another program used a whole core (probably a browser tab opened
  then). We found it by comparing the CPU time of the game with that of the PC. Ten runs were set aside for it, one crashed.
- Runs in which other programs used more than 20% of the CPU in any flight were repeated. In the runs that count it was between
  8 and 20%.
- In the disturbed runs Horizon lost little (111 FPS on average) and vanilla a lot (57 FPS). With only 4 cores, the Java game
  suffers more from a browser in the background. This was not a planned test, so treat it as a hint.
- **The full stack crashed twice** during a run. One report was kept: an access violation inside the JVM's garbage collector. Both
  runs were repeated. Vanilla, Sodium alone and Horizon did not crash.

  Earlier that day the Rust compiler also died once from a damaged heap. Three such crashes in different programs can come from
  a mod, but also from **faulty memory in this PC**. We have not tested that; Windows Memory Diagnostic would.

## Not measured

Other render distances, full-screen, long sessions, many entities, multiplayer, and other hardware. One PC is one data point.
