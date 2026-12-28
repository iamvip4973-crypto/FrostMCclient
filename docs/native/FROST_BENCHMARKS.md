# Frost Native: benchmarks on the reference PC

Measured on 2026-12-26, 13:14 to 15:39, with Frost at commit `442cb00`. Same PC, same four flights and same rules as
[HORIZON_BENCHMARKS.md](HORIZON_BENCHMARKS.md), which describes the setups. Every program was measured again: these numbers are not mixed with the older ones.
Scripts and the figures of every flight: `engine/experiments/horizon-bench` (`frost-runs.json`, `frost-mods-runs.json`).

## With Frost's own world server (2026-12-27, 23:48, to 2026-12-28, 00:41)

Frost with Minecraft's server, Frost with its own (`docs/native/WORLD_SERVER.md`), and Horizon: 4 launches each, in turns, render distance 12, 1280x720, VSync off, visible window, same PC and flights
as below. Mean ± 95% confidence interval over the four scenes. Figures of every flight: `frost-own-runs.json`. Two launches of the third setup were repeated because other programs used 21% and 22% of the CPU (the limit is 20%).

| | Horizon | Frost, Minecraft's server | Frost, own server |
|---|---|---|---|
| FPS | 128.2 ± 4.5 | 215.8 ± 3.8 | **240.7 ± 3.5** |
| 1% low, FPS | 57.4 ± 10.4 | 112.1 ± 5.4 | **116.2 ± 3.2** |
| 0.1% low, FPS | 41.6 ± 10.8 | 89.6 ± 13.2 | **95.6 ± 4.8** |
| 99th percentile frame, ms | 15.0 ± 2.4 | 8.1 ± 0.3 | **7.8 ± 0.2** |
| Longest frame, ms | 28.6 ± 9.4 | 13.6 ± 4.8 | **12.0 ± 1.2** |
| Memory in flight, MB | 1,135 ± 12 | 1,459 ± 171 | **867 ± 14** |
| of these: the game / the world's server | | 497 / 855 | 443 / 391 |
| CPU, share of all 4 cores | **28% ± 1** | 69% ± 4 | 47% ± 1 |
| of this: the game / the world's server | | 20% / 49% | 22% / 25% |
| GPU | 97% ± 3 | 94% ± 1 | 87% ± 1 |
| Terrain after a teleport, s | 15.5 ± 2.6 | 24.9 ± 1.7 | **9.1 ± 1.0** |

**The third column is not the same work.** Frost's own server lacks parts of the game (the list is in `WORLD_SERVER.md`). In round 1 its worlds had 37, 69, 52 and 7 creatures and things in the four scenes, those of Minecraft's
server 171, 112, 126 and 42, and it sent about 570 chunks where Minecraft's sent about 630. Some of the difference comes from that; how much was not measured. The second column is the fair comparison with Horizon.

In these runs our server was a program of its own (`examples/flight_host.rs`), so that it could be counted like Minecraft's. In the game it runs inside of Frost. Frames per second are higher than at 60 Hz with VSync, as Frost is set at first,
so an ordinary player's CPU and GPU do less. Not measured: Horizon and our server with VSync, render distances other than 12, other PCs.

## After the work on memory and slow frames (same day, 19:21 to 20:16)

The build before (commit `fdba807`), the build after and Horizon, 4 launches each, in turns, with a visible window. Mean ± 95% confidence interval over the four scenes. Figures of every
flight: `frost-light-runs.json`. Vanilla and Sodium were not measured again, so their numbers further down are from another series of the same day.

| | Frost before | **Frost after** | Horizon |
|---|---|---|---|
| FPS | 204.9 ± 3.1 | **229.7 ± 7.7** | 131.7 ± 0.6 |
| 1% low, FPS | 43.4 ± 1.4 | **117.8 ± 4.7** | 59.9 ± 6.1 |
| 0.1% low, FPS | 24.3 ± 3.4 | **96.5 ± 9.7** | 41.6 ± 8.2 |
| 99th percentile frame, ms | 15.5 ± 0.7 | **7.7 ± 0.2** | 13.6 ± 1.2 |
| Longest frame, ms | 49.4 ± 9.0 | **11.9 ± 2.7** | 29.2 ± 9.2 |
| Memory in flight, MB | 2,146 ± 71 | 1,366 ± 67 | **1,134 ± 12** |
| of these: the game / the world's server | 727 / 1,411 | 484 / 815 | |
| CPU, share of all 4 cores | 68% ± 1 | 71% ± 4 | **28% ± 1** |
| of this: the game / the world's server | 25% / 43% | 20% / 50% | |
| GPU | 92% ± 2 | 96% ± 1 | 99% ± 1 |
| Terrain after a teleport, s | 29.4 ± 3.1 | 23.0 ± 1.8 | **16.9 ± 3.9** |

**What did not get better: the CPU.** The game needs less for more frames, the server of its world needs more. That server is Minecraft's own; most of its work in these flights is making land
that nobody has seen before, and Java compiling itself. When the player stands still in a finished place it takes about 10 to 15% (one look with `jcmd`, 14 samples over 2 minutes).

With VSync on, as Frost is set at first (3 launches each in turns, village and forest, 60 Hz, `frost-vsync-runs.json`): 1% low 27.5 ± 3.4 before and 44.7 ± 7.7 after, memory 2,131 ± 113 and 1,397 ± 175 MB,
CPU 51% ± 4 and 58% ± 5.

What was changed, and what single trials said about each:

- The world's server runs at a lower priority. By far the most for slow frames: 1% low 61 to 95 before, 106 to 133 after.
- Java options for that server (ADR-0048): about 1,400 to 800 MB. Two trials of each of five settings: the thriftiest for the CPU saved about 5 points and took about 550 MB more. We kept the memory.
- Only one frame waits for the graphics card. Before, several piled up and came out unevenly.
- Smaller versions of moving textures are worked out once instead of 20 times a second, clouds are kept from frame to frame, creatures outside of the picture or behind walls are skipped,
  and looking up a chunk is quicker.
- The graphics driver's blocks of memory were twice as large as the terrain in them.
- What changes behind the player, such as water flowing in caves, is built again when it is looked at.

Tried and left out: Java's simple compiler (terrain 10 to 18 s later, no less CPU) and a saved start state of Java (2.5 s sooner, but 100 s once to make it).

## The series against vanilla and Sodium

Everything from here on is about Frost before that work.


At render distance 12 on this PC, **Frost drew 2.5 times as many frames as vanilla, 1.9 times as many as Sodium and 1.6 times as many as Horizon.**
Its 1% low is twice that of the Java setups.

**Horizon was better in four things** (now in three: memory, CPU and terrain): its slowest frames are faster (1% low 60 against 43 FPS), it needs about half of the memory and less than half of the CPU, and
terrain is there sooner after a teleport.

## Averages over the four scenes

Mean of 4 launches ± 95% confidence interval, 20 launches in rotating order. All numbers of Frost include the Java server that runs its worlds.

| | Vanilla | Sodium | Full stack | Horizon | Frost |
|---|---|---|---|---|---|
| FPS | 82.1 ± 1.9 | 110.6 ± 1.5 | 111.3 ± 1.7 | 131.0 ± 1.6 | **207.3 ± 3.1** |
| 1% low, FPS | 19.9 ± 1.7 | 21.2 ± 1.4 | 22.9 ± 0.8 | **59.9 ± 5.8** | 43.5 ± 3.3 |
| 0.1% low, FPS | 14.8 ± 1.9 | 15.0 ± 3.1 | 16.2 ± 1.1 | **39.0 ± 4.3** | 25.0 ± 2.4 |
| Median frame, ms | 10.7 ± 0.1 | 7.8 ± 0.1 | 7.8 ± 0.2 | 7.7 ± 0.1 | **3.6 ± 0.0** |
| 99th percentile frame, ms | 42.8 ± 4.1 | 38.9 ± 2.2 | 36.7 ± 1.6 | **13.4 ± 1.0** | 15.6 ± 0.9 |
| Longest frame, ms | 77 ± 11 | 88 ± 34 | 76 ± 4 | **31 ± 4** | 72 ± 69 |
| CPU, share of all 4 cores | 65% ± 1 | 75% ± 1 | 74% ± 1 | **29% ± 2** | 69% ± 0.4 |
| GPU | 84% ± 2 | 81% ± 1 | 82% ± 2 | 99% ± 1 | 92% ± 1 |
| Memory in flight, MB | 2,360 ± 87 | 2,492 ± 90 | 2,504 ± 67 | **1,135 ± 11** | 2,144 ± 245 |
| Start to title screen, s | 17.1 ± 0.9 | 20.4 ± 1.0 | 22.3 ± 0.6 | 6.9 ± 0.1 | **2.2 ± 0.6** |
| Start to playing in a new world, s | 55.6 ± 1.0 | 72.8 ± 2.5 | 77.4 ± 1.5 | **22.8 ± 5.5** | 49.0 ± 5.5 |
| Terrain after a teleport, s | 24.1 ± 0.3 | 28.8 ± 2.9 | 26.3 ± 1.1 | **14.5 ± 2.8** | 33.8 ± 1.4 |

## FPS by scene

| Scene | Vanilla | Sodium | Full stack | Horizon | Frost |
|---|---|---|---|---|---|
| Village | 77.6 ± 6.1 | 107.4 ± 7.6 | 106.8 ± 1.6 | 149.8 ± 2.4 | 213.0 ± 10.2 |
| Forest | 74.9 ± 1.1 | 100.2 ± 2.9 | 102.7 ± 1.8 | 116.3 ± 1.1 | 202.5 ± 4.0 |
| Ocean | 86.0 ± 0.6 | 111.1 ± 1.6 | 113.5 ± 1.4 | 126.3 ± 1.9 | 183.9 ± 2.0 |
| Mountain | 90.1 ± 3.6 | 123.7 ± 3.2 | 122.4 ± 3.9 | 131.9 ± 1.6 | 229.8 ± 2.3 |

## What Java mods cost

Fabric API and our own test mod, which run in a hidden Minecraft next to Frost (its CPU time and memory are counted). 3 launches with mods and 2 without, in turns; the
time ran out before the third.

| | Without mods | With mods |
|---|---|---|
| FPS | 205.0 ± 7.6 | 202.5 ± 8.5 |
| 1% low, FPS | 42.6 ± 2.7 | 40.9 ± 7.1 |
| 99th percentile frame, ms | 15.6 ± 1.2 | 16.1 ± 2.1 |
| CPU, share of all 4 cores | 69% ± 0.1 | 83% ± 3 |
| Memory in flight, MB | 2,162 ± 436 | 2,909 ± 278 |

No difference in FPS can be shown with so few launches. The cost is CPU (about 14 points) and memory (about 750 MB on average; in the last scene, mountain, 1,100 MB). Mods that draw much, and
NeoForge and Forge, were not measured.

## How to read this

- **The median flatters Frost.** Its frames are uneven: many take 2 to 4 ms, then one takes 10 to 14. The average FPS counts all of them and is the honest number.
- **Terrain comes later in Frost.** After a teleport it takes longest of all five. During the flights 60 to 320 of 3,000 to 4,800 sections in view waited to be built (median, in the scene with
  the fewest and the most). In pictures taken in the same places the terrain was complete.
- One flight of Frost over the village had a frame of 0.42 s. That is where the wide interval of the longest frame comes from. The cause is not known.
- Frost's worlds run on Minecraft's own server, in a second program. Horizon has its own server in Rust. That explains most of Frost's memory and
  of the time until a new world can be played; how much of the CPU it is was not separated.
- The picture was compared at the same places in vanilla, Sodium, Horizon and Frost. Before this series Frost lacked Minecraft's haze, drew clouds to 576 blocks instead of 1,020 and
  creatures to 64 blocks at most. **A first series of 20 launches the same day (Frost 223 FPS) was therefore thrown away**, the three things were added, and all five programs were measured again.
- Frost does not draw everything that Minecraft does (`docs/KNOWN_ISSUES.md`). What is missing did not stand out in these four scenes.
- Frames that were not drawn would have counted as fast ones. The benchmark now leaves them out; there were none.
- Other programs used 8 to 20% of the CPU. Runs above 20% are repeated automatically.
- Each launch is new, so Java is still warming up, in Frost's server too.

## After this measurement: new terrain comes sooner

With VSync off, Frost drew 200 to 500 frames a second while the terrain was still being made, and took the processor from the server that makes it. In worlds on this computer it now draws
at most 60 a second until about two thirds of the terrain are there. With VSync on, a 60 Hz screen had this effect before. Trial with a hidden window, 3 launches of each build in turns
(`FROST_CLIENT` chooses the build), so good for comparing these two and for nothing else:

| Seconds, mean of 3 | Before | After |
|---|---|---|
| Start to playing in a new world | 48.3 | 35.8 |
| Terrain after a teleport: village | 32.5 | 26.2 |
| forest | 36.3 | 38.7 |
| ocean | 20.9 | 16.9 |
| mountain | 39.1 | 35.4 |

FPS in the flights did not change. These times end when nothing has been built for a second. In the forest that takes long after the terrain is complete, because
single blocks keep changing: a look at each second of one trial showed the last chunk after 23 s, and the measured time was 42 s. The tables above were not measured again.

## Not measured

Other render distances, full screen, long sessions, many creatures, servers of others, and other PCs. One PC is one data point.
