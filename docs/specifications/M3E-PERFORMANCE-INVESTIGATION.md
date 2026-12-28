# M3E: Minecraft performance investigation

Status: sections 1 to 6 were written on 2026-12-14 before any code of the optimisation and are
kept as written. **Outcome (section 7): the optimisation was implemented, measured, gave no
measurable gain, and was removed.** Results: docs/PERFORMANCE.md section 8; decision ADR-0029.

Goal set by the owner: find and implement a genuine improvement to Minecraft's own performance,
beyond Frost's overhead, that is supported by profiling, low in risk, not already done by Sodium,
Lithium, FerriteCore or ImmediatelyFast, behind a toggle, and validated with the existing
benchmark tools. Do not replace Sodium or rewrite the renderer. Use Rust only where profiling
justifies it.

## 1. Profiling method

Everything ran on the test PC of PERFORMANCE section 2 (i5-7400, HD Graphics 630, Windows 10,
Java 21.0.7), Minecraft 1.21.11, Fabric Loader 0.20.1, Fabric API 0.141.7.

`tools/perf` was extended rather than replaced:

- **Workload worlds**, made by game tests (`./gradlew runClientGameTest -PfrostPhase=workloadworld`
  and `-PfrostPhase=particleworld`), seed "frost", same frozen rules as the perf world (noon, no
  weather, no mob spawning, random ticks off). The player floats, flying, 12 blocks above the
  nearest dark forest (the densest vegetation in vanilla) at x -928, z -928, with 20 chunks in
  every direction generated in advance.
  - `perf-world-workloads`: 400 animals and villagers without AI north of the player (yaw 180).
  - `perf-world-particles`: 289 lit campfires south of the player (yaw 0), no entities. Campfire
    smoke is spawned by the campfire's client ticker every tick, so it is a steady, repeatable
    stream, and every smoke particle has physics.
  - Separate worlds because smoke is ticked wherever the player looks. A first profile with both
    in one world (below) showed smoke dominating every scene.
- **Scenes** (the agent): `forest` (yaw 90, looking over the forest), `entities` (yaw 180),
  `particles` (yaw 0), and a new moving scene `fly` (yaw 90, flying west at 20 blocks/s, so
  chunks load, generate and mesh as when exploring). The agent moves the player on the client
  thread through `Minecraft` as an `Executor`.
- **Render distance** is now an option (`--render-distance`, default 12). High render distance
  runs use 20.
- **Profiles**: setups `fabric-jfr` (Fabric and Fabric API only) and `optimised-jfr` (plus
  Sodium 0.8.15, Lithium 0.21.4, FerriteCore 8.2.0, ImmediatelyFast 1.14.3, from Modrinth with
  their published SHA-512 checked). The agent records exactly the measured scenes with Flight
  Recorder ("profile" settings) and writes the scene times next to the recording.
  `tools/perf/JfrHot.java` splits it by scene and thread, maps Fabric's intermediary names to
  Mojang's with Loom's `mappings.tiny`, and prints self time, total time, native time and, with
  `-Dfocus=`, the callers of a hot method.

Flight Recorder samples Java code every 10 to 20 ms; native samples show a thread inside native
code (on the render thread mostly the OpenGL driver: waiting for a fence, drawing). Shares are
estimates from a few hundred to a thousand samples per scene and thread, from one launch per
setup: they locate costs, they do not measure them. All costs are measured afterwards with the
benchmark (section 6).

Not profiled: multiplayer. A dedicated server would need its own start-up in `tools/perf` and a
network path that differs between runs; the integrated server of single player is profiled
instead (its thread is in every recording). GPU time is not visible to Flight Recorder; a scene
counts as GPU-bound when the render thread spends most samples in the driver's wait.

## 2. What the profiles show

First recording (both stations in one world, render distance 12, `build/m3e/profile-rd12`):

| Scene | Fabric FPS | Optimised FPS | Fabric: render thread Java samples in particle ticking | of which in `Particle.move` block collision |
|---|---|---|---|---|
| forest | 62.3 | 98.6 | 66.8% | 63.9% |
| entities | 56.1 | 80.9 | 49.5% | 47.3% |
| particles | 60.5 | 83.0 | 51.6% | 49.9% |
| fly | 136.9 | 186.5 | 37.3% | 35.7% |

- In vanilla, the single largest render-thread cost was **block collision of particles**:
  `ParticleEngine.tick → CampfireSmokeParticle.tick → Particle.move → Entity.collideBoundingBox
  → BlockCollisions`. The innermost frames are `PalettedContainer.get` (27.5%) and
  `ZeroBitStorage.get` (13.2%). `ZeroBitStorage` is the storage of a chunk section that holds a
  single block state, in the sky that is air: most of the work is reading air, block by block.
- With the optimised mods, Lithium's collision code (`lithium$CollideMovement`,
  `ChunkAwareBlockCollisionSweeper`) replaces vanilla's and the share falls to about 31% in the
  forest scene, but it is still the largest item.
- The next costs, with the optimised mods: the per-particle frustum test in
  `QuadParticleGroup.extractRenderState` (9 to 21% self), and in the particle scene the light
  lookup per particle per frame (`LevelRenderer.getLightColor`, 25% total).
- Entity rendering (vanilla): `BufferBuilder.addVertex` 26.6% self in the entities scene. Sodium
  replaces model-part vertex writing (`ModelPartMixin`, `CubeMixin`).
- Flying: `ViewArea.repositionCamera` 16% self in vanilla (Sodium replaces the section manager)
  and stalls with a 99th percentile of 87 ms (61 ms with the optimised mods).

Second recording, separate worlds (`build/m3e/profile-particles`, `profile-workloads`,
`profile-rd20`), one launch per setup. "Java" is the render thread's Java samples; "native" its
samples inside native code, mostly the OpenGL driver. FPS and 99th percentile come from the same
launches, which ran with Flight Recorder on, so they are lower than without it.

| World, scene | Setup | FPS | p99 ms | Java / native samples | Largest render-thread items (share of Java samples, total) |
|---|---|---|---|---|---|
| particles, `particles` | Fabric | 60.8 | 28.4 | 998 / 638 | particle tick 55.0%, of it `Particle.move` 53.3% (`BlockCollisions` 43.1%); particle extract 23.6% (light 16.2%) |
| | optimised | 90.9 | 14.1 | 765 / 848 | particle extract 48.8% (light 31.9%, frustum test 11.5% self); particle tick 25.0%, `Particle.move` 21.2% (Lithium's sweeper) |
| particles, `forest` (smoke behind the player) | Fabric | 69.9 | 23.1 | 703 / 830 | particle tick 78.9%, `Particle.move` 76.2% |
| | optimised | 113.0 | 10.3 | 357 / 1113 | particle tick 44.5%, `Particle.move` 38.4%; extract 27.7% (frustum 18.8%) |
| workloads, `forest` | Fabric | 81.7 | 16.6 | 224 / 1058 | GPU-bound (driver); vertex writing 14.3% self |
| | optimised | 136.4 | 9.4 | 245 / 1095 | GPU-bound; entity visibility test 20.0% |
| workloads, `entities` | Fabric | 67.9 | 21.2 | 608 / 881 | entity models: `BufferBuilder.endLastVertex` 58.7% self, feature rendering 72.0% |
| | optimised | 97.3 | 13.6 | 549 / 961 | entity rendering through Sodium's model path 85% total |
| workloads, `fly` | Fabric | 265.8 | 35.4 | 533 / 684 | `ViewArea.repositionCamera` 25.1%, clouds 13.3% |
| | optimised | 245.2 | 34.1 | 422 / 755 | spread out; the server thread generates chunks (native samples 107) |
| render distance 20, `forest` | Fabric | 78.1 | 17.4 | 218 / 1088 | GPU-bound, like distance 12 |
| | optimised | 135.9 | 10.4 | 246 / 1112 | GPU-bound |
| render distance 20, `fly` | Fabric | 225.3 | 48.7 | 486 / 682 | `ViewArea.repositionCamera` 22.8%, `RenderSection.reset` 20.4% |
| | optimised | 247.7 | 41.5 | 475 / 711 | spread out |

What this adds:
- With smoke out of view (`forest` in the particle world), collision is still 76% (Fabric) and
  38% (optimised) of render-thread Java time, because particles tick wherever the player looks.
- Without particles, the forest is GPU-bound on this PC at both distances: no CPU work on the
  render thread would raise its FPS here.
- Entities: the cost is vanilla's model vertex writing, which Sodium replaces.
- Exploring: vanilla's section bookkeeping (`ViewArea`, `RenderSection.reset`) grows with render
  distance; Sodium replaces it. Stalls (p99 35 to 49 ms) remain with and without Sodium; the
  integrated server is generating chunks at the same time. Their cause was not isolated here.
- Multiplayer and the CPU-bound sky scene were not profiled again: M3C.1 and M3D did the sky scene;
  multiplayer is section 1's gap.

## 3. What the established mods already cover

From the mixin lists inside the jars used here (the authoritative list of what each one touches):

| Area | Sodium 0.8.15 | Lithium 0.21.4 | FerriteCore 8.2.0 | ImmediatelyFast 1.14.3 |
|---|---|---|---|---|
| Chunk meshing, section culling, terrain draw | replaces | | | |
| Entities not in visible sections | culls (`features/render/entity/cull`) | | | |
| Entity model vertex writing | replaces (`ModelPartMixin`, `CubeMixin`) | | | |
| Particle quad writing | replaces (`QuadParticleRenderStateMixin`) | | | |
| Particle block collision | | general collision code also used by particles | | |
| Particle frustum test, light lookup | no | no | no | no |
| Immediate-mode batching, text, HUD, signs, maps | | | | yes |
| Server tick, AI, entity collisions | | yes | | |
| Memory of block states, models | | | yes | |
| Clouds, sky | replaces | | | |

None of them skips collision work for particles that are in empty space.

## 4. Candidates

| Candidate | Evidence | Covered by | Risk | Verdict |
|---|---|---|---|---|
| Skip particle block collision when the swept box is in sections of only air | largest vanilla cost in particle scenes; mostly reading air | partly (Lithium makes it cheaper, does not skip it) | low: exact, one call site | **selected** |
| Cache particle light per tick | 25% with Sodium in the particle scene | no | output can lag a light change by up to one tick | not now: changes rendering, however slightly |
| Cheaper particle frustum test | 9 to 21% self with Sodium | no | joml's test is already a few multiply-adds per particle; the cost is the count | not now: no evidence of a cheaper exact test |
| Entity culling (occlusion, distance) | entity vertex writing | Sodium (section culling, vertex writing); EntityCulling mod | changes what is drawn or needs a raycast thread | rejected: covered or not output-preserving |
| Chunk building, section manager while flying | `ViewArea.repositionCamera`, stalls | Sodium replaces | high | rejected: Sodium's domain |
| Server tick | small share at these settings | Lithium | | rejected |
| Rust for any of these | per-particle work is a few block reads; a JNI call costs 52 ns (PERFORMANCE section 3) | | | rejected: crossings per particle would cost more than the work |

## 5. Selected optimisation: particle collision in empty space

### Root cause

Every tick, `Particle.move` runs `Entity.collideBoundingBox(null, movement, box, level, List.of())`
for each particle with physics (`Particle`'s constructor turns it on; campfire smoke keeps it,
and only 16 particle classes of 1.21.11 write the flag at all). That builds a `BlockCollisions` iterator over every block in the
box swept by the move, widened by one block, reads each block state, asks for its collision
shape, builds an immutable list and returns the movement unchanged if the list is empty. A smoke
particle rising through the sky reads 27 to 64 air blocks per tick to find that nothing is there.
With hundreds of smoke columns this is thousands of particles, every tick, on the render thread
(the client ticks on the render thread).

### Solution

In `Particle.move`, wrap the call to `Entity.collideBoundingBox` (MixinExtras `@WrapOperation`,
which chains with other mods' wrappers). Before calling the original, look at the chunk sections
that the original could read: the box swept by the move, widened by one block plus the same
epsilon as `BlockCollisions`. If each of those sections is missing (unloaded chunk, which the
original also treats as empty), outside the world's height, or `hasOnlyAir()`, return the
movement unchanged. Otherwise call the original.

Exactness: vanilla's `collectColliders` adds the world border only when the entity is not null
(it is null here), and `collideWithShapes` returns the very same `movement` object when the
collider list is empty. A section with `hasOnlyAir()` contains only air, cave air or void air,
whose collision shape is empty for every context. So whenever the shortcut answers, the original
would have returned the same object. A game test compares both answers for many boxes in a real
world to check it.

The section-range arithmetic lives in `core` (`ParticleCollisionShortcut`, no Minecraft types,
unit tested); the mixin and the section lookup live in `src/client`.

### Toggle

A module `particle_physics` ("Fast particle physics", category PERFORMANCE, a new category). Off by
default, as AGENTS.md requires for features, although the output is identical. Its state is read
by the mixin through `FrostRuntime` once per call (a volatile boolean). Turning it off restores
vanilla's path completely. Recommendation to the owner after validation: default on, since it
changes no output (ADR-0029).

### Expected benefits

- Fewer block reads per particle when particles are in the sky or in caves of air: rising smoke,
  explosions in the air, weather and portal particles above ground. The upper bound, from the
  profile, is the share of collision work in sections of only air: up to roughly 40% of
  render-thread Java time in the vanilla smoke scene (the `ZeroBitStorage` and
  `PalettedContainer.get` frames), less where particles move through blocks.
- With Lithium the absolute gain is smaller, because Lithium already makes the same work cheaper.
- No gain where particles are few or move through non-empty sections (leaves falling through a
  canopy, rain splashes on the ground). No effect in GPU-bound scenes unless the render thread is
  the limit.

These are expectations. Only the benchmark decides.

### Compatibility risks

- Mods that redirect the same call in `Particle.move`: `@WrapOperation` chains with other
  wrappers; a `@Redirect` by another mod on the same call would conflict and fail loudly at start
  (`defaultRequire: 1`), not silently.
- Mods that replace `Particle.move` entirely: the wrapper then does not apply (start fails with
  `defaultRequire: 1`); the game test catches it for the mods tested.
- Lithium replaces `Entity.collideBoundingBox` itself; the shortcut runs before it and calls it
  unchanged otherwise. Sodium does not touch `Particle.move`.
- Mods whose particles collide with something other than blocks through this call: the call
  passes an empty entity list and a null entity, so there is nothing else in it to skip.
- Custom chunk section implementations whose `hasOnlyAir()` is wrong would already break vanilla
  (it uses it for ticking and meshing).

### Java or Rust

Java. The work saved is a handful of array reads per particle per tick, inside Minecraft's own data
structures; a JNI crossing (52 ns measured) per particle would cost more than the check it
replaces, and batching particles across the boundary would mean copying world data into Rust.
No native code is involved.

## 6. Benchmark method

Same tools, PC, Java, options, warm-up (35 s), settle (5 s) and measuring time (30 s per scene) as
M3C.1 and M3D, fresh world copy per launch, seeded order per round, pairs within a round, 95%
Student t intervals and Holm over all tests of the run (ADR-0027). The PC must be idle; Codex's
computer-use processes are checked before the run.

Setups (suite `m3e`):

| Setup | What runs |
|---|---|
| `fabric` | Fabric Loader and Fabric API |
| `frost-m3e-off` | + Frost, every module off (the shortcut off) |
| `frost-m3e` | + Frost, only `particle_physics` on |
| `optimised` | Fabric with Sodium, Lithium, FerriteCore and ImmediatelyFast |
| `optimised-frost-off` | + Frost, every module off |
| `optimised-frost` | + Frost, only `particle_physics` on |

Comparisons: `frost-m3e − frost-m3e-off` and `optimised-frost − optimised-frost-off` (the effect of
the optimisation alone, vanilla and optimised), `frost-m3e-off − fabric` and
`optimised-frost-off − optimised` (Frost's presence), `frost-m3e − fabric` and
`optimised-frost − optimised` (what a user gets).

Worlds and scenes: the particle world with `particles` (yaw 0, pitch 30) and `forest` (yaw 90,
smoke out of view but ticking), and the workload world with `entities` and `fly`, as two runs of
the same suite, so a scene without particles shows that the shortcut costs nothing where it
cannot help.

Metrics: average FPS, mean, median and 99th percentile frame time, 1% and 0.1% lows, stutters per
minute (section 1 definition), render-thread CPU and allocation per frame, GCs. An improvement is
claimed only for rows marked ★ (interval excluding zero and Holm at 5%).

## 7. Outcome

- Implemented as planned (commit `feee129`): module, mixin, unit tests, a game test that compared
  20,000 random moves with vanilla (all identical).
- Benchmark (PERFORMANCE section 8): no frame-time, FPS, low or stutter difference passed Holm in
  any scene, with Fabric or with the optimised mods.
- Why: a profile with the module on still had `BlockCollisions` at 39 to 58% of render-thread Java
  samples, plus 8% for the check itself. The expectation in section 5 was wrong: smoke stays within
  a block or two of sections that hold blocks (the ground, trees, the platform), so almost every
  search touches one non-air section, and the air read in that search is in its other sections.
  The profile's `ZeroBitStorage` share showed that air was read, not that whole searches were air.
  Section 4 should have checked that before choosing.
- Skipping air sections inside the search is what Lithium does. Removed rather than kept off by
  default: an option that costs time when on and gains nothing is dead weight.
- What the investigation leaves: the tools (workload worlds, flying scenes, render distance,
  optimised setups, agent-made profiles, `JfrHot`), the profiles, the coverage table, and one
  uncovered cost (particle light per frame, 32% with Sodium) that needs the owner's decision
  because the cheap fix changes output by up to one tick.
