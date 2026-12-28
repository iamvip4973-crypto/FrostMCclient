# Milestone N0: feasibility report

2026-12-24, branch `claude/project-thread-rbh0be`. Question: can Frost become a Rust-first client for
Minecraft Java Edition, with Java kept only to run existing mods?

## 1. Answer

1. **Rust can own the process, the loop and the state, with Java as a guest. Proven**, at the size of
   a proof of concept: 23 tests, all eight requested experiments done.
2. **Mods written for a Frost API work. Proven**, including unmodified Fabric Loader and Mixins, with
   test mods we wrote ourselves.
3. **Existing Fabric mods: not proven.** They need Minecraft's own classes. Those classes, and 54 real
   mod modules, can be *loaded* inside the Rust process (extra experiment 9). Whether mods can then be
   *played with*, while Rust owns the world, is the largest open question of the project.
4. **Forge, NeoForge and Quilt: only studied.** Forge and NeoForge mods need the loaders' own patched
   Minecraft.
5. **The engine itself is the bigger part.** Drawing, protocol, movement, menus and sound were not
   part of N0 and none of it exists.
6. **Someone is already there.** Horizon (LGPL-3.0) is a Rust client for Minecraft 26.4.1 that plays
   existing worlds and servers, and it designed a Java bridge close to the one we found best. The owner
   should decide between building on it and starting from zero before N1. See section 6.

## 2. Results

| # | Experiment | Result | Evidence |
|---|---|---|---|
| 1 | Native game loop without a JVM | **Proven** | 6 tests in `engine/core`. The crate has no dependencies. In real time: 99 ticks and 2,699 frames in 5.001 s |
| 2 | Embedded JVM, calls both ways | **Proven** | Rust to Java to Rust; exceptions and panics cross as errors |
| 3 | Java façade over Rust state | **Proven** | `FrostWorld`, `FrostEntity`; a dead handle throws |
| 4 | Java call becomes a native operation | **Proven** | Applied by the next tick, and refused by the engine if invalid |
| 5 | Native event becomes a Java event | **Proven** | One batch per tick; a listener that throws does not stop the others |
| 6 | Minimal Fabric-compatible test mod | **Proven for our mod only** | Loaded by unmodified Fabric Loader 0.20.1. A published Fabric API module does **not** run without Minecraft's classes (test) |
| 7 | Simple Mixin on a façade | **Proven, with two limits** | Inject, ModifyVariable and Redirect work on Java bodies. A Mixin does not see what the engine does itself, and cannot patch a `native` method (tests) |
| 8 | Frequent against batched calls | **Measured** | Section 3 |
| 9 | Extra: real Minecraft classes as a library | **Experimental** | Section 4. Run by hand, not in CI |

**A warning about experiments 6 and 7.** They show that the loader and Mixin run under a Rust host.
They do not show Fabric compatibility, because our mods call Frost's classes and not Minecraft's.

## 3. Experiment 8: cost of the bridge

`alloy-bench`, release build, three processes one after another. Median of the three processes'
medians, and the lowest and highest of the three. Intel i5-7400, Windows 10, JDK 25.0.2,
Rust 1.100.1. A browser and a game were running on the PC, so treat differences below about 20% as noise.

| Java reads 4,096 blocks | ns per block | range | one section |
|---|---:|---:|---:|
| Plain Java array (baseline) | 0.36 | 0.35 to 0.44 | 0.0015 ms |
| Shared memory, no call | 0.41 | 0.41 to 0.42 | 0.0017 ms |
| One call for the section | 13.3 | 13.2 to 14.0 | 0.055 ms |
| One call per block | 95.8 | 95.7 to 109 | 0.39 ms |

An empty call from Java to Rust took 66 ns.

| Rust sends events to Java | One call each, ns per event | One call for all, ns per event |
|---|---:|---:|
| 1 event | 241 | 718 |
| 16 events | 234 | 140 (114 to 424) |
| 256 events | 236 | 44.7 (38.5 to 60.9) |
| 4,096 events | 244 | 31.2 (30.1 to 32.3) |

- Shared memory is as good as a Java array and over 200 times cheaper than a call per block.
- One call per block for 100 sections would take 39 ms, more than two whole frames at 60 FPS.
- Batching events pays off for many events. For one event it is slower, and at 16 one of the three
  processes had the batch slower too.
- Not measured: several threads reading while Rust writes, and garbage collection caused by events.

## 4. Experiment 9: Minecraft's classes without the game

The reference PC's own installation of 1.21.11 was used; nothing from it is in the repository. The
JVM inside the Rust process started Fabric with its normal Minecraft provider, then initialised
Minecraft's registries. Minecraft's `main` never ran; there was no window and no world.

| Mods | Fabric ready | Registries ready | Java heap | Result |
|---|---:|---:|---:|---|
| None, first start | 32.3 s | 12.8 s more | not noted | 1,166 blocks registered |
| None, second start | 3.1 s | 10.8 s more | 102 MiB | same |
| Lithium | not noted | not noted | 113 MiB | same |
| Fabric API, Lithium, FerriteCore, Sodium, ImmediatelyFast, Frost Classic (54 modules) | 9.3 s | 15.3 s more | 122 MiB | all 358 Mixin target classes force-loaded without an error |

Single runs. The last row's times come from two runs of the same setup, the second with Mixin's audit
(3.9 s more).

**Shown:** class loading, remapping, access and Mixins of real mods work with Rust as the host.
**Not shown:** any mod entry point, event, screen or gameplay; any connection between this Minecraft
and Frost's world. Start-up time and memory are a real cost for players who use Java mods.

## 5. What is unsupported

- Our own copies of `net.minecraft` classes: rejected (MODLOADER_COMPATIBILITY.md section 2).
- Java renderer mods and shader mods (Sodium, Iris) on the Rust renderer.
- Two mod loaders in one running game.
- A sandbox for Java mods.
- Loading another set of mods without restarting.

## 6. The strategic question

> Answered by milestone N0.1: [HORIZON_EVALUATION.md](HORIZON_EVALUATION.md) and ADR-0032 (proposed).

Facts, as stated by the projects on GitHub on 2026-12-24 (we ran neither): Horizon supports 26.4.1,
existing worlds and servers, native mods, and claims 38% more FPS than Java with Sodium on a
9800X3D with an RTX 5080. Pomme (GPL-3.0) joins servers from 1.20 to 26.3.

| Option | For | Against |
|---|---|---|
| **A. Build on Horizon** (contribute, or a Frost client with its engine) | An engine that already plays exists; Frost can work on interface, modules, launcher and bridge | Its repository is under three months old and may change fast; LGPL conditions and a legal review; another team's direction |
| **B. Own engine from zero** | Full control and licence choice | Repeats what exists; the product is nothing to players for a long time |
| **C. Keep Frost Classic as the product, native as research** | Classic works today; the M3E result (+30 to +43 FPS from Sodium and others on this PC) is available now | Not the Rust-first direction the owner chose |

**Recommendation: evaluate A first, for a short, fixed time, and keep Classic working meanwhile.** Check
three things: licence and origin of Horizon's code, whether it runs well on the i5-7400 and HD 630
reference PC, and whether its structure lets Frost add its interface and bridge. If one fails, B
starts with N1 as planned; the work of N0 (bridge, rules, tests) is needed in both cases.

## 7. Where the brief was challenged

| Brief | Our finding |
|---|---|
| Frost Core owns all game state | Yes inside the client. On a server the server is right, and in singleplayer an ordinary Java server should own the world (NATIVE_ARCHITECTURE.md section 5) |
| Four adapters under one bridge | One shared host, but **one loader per instance**, and one adapter built at a time |
| Bridge translates Java mods | It cannot translate mods. It can give them Minecraft's real classes and keep those in step with Rust |
| bevy_ecs, Tokio, Wasmtime | Not now, network only, and later. TECH_STACK.md |
| Rust-first for performance | **Not shown.** N0 contains no renderer, so it makes no FPS claim. N2 has to measure it against current Minecraft |

## 8. Main risks

1. Keeping Java's copy of the world correct is open-ended work (FROST_ALLOY_SPEC.md section 7).
2. Minecraft releases often, and each one changes the protocol and the classes.
3. Movement that differs slightly from vanilla gets players kicked or banned.
4. Legal: use of Minecraft's classes in another client, and offline mode in a public release.
5. Mojang approval for sign-in is outside our control.
6. Two clients to maintain, with Classic.

## 9. How to repeat it

Needs JDK 25 (`JAVA_HOME`) and Rust; `engine/rust-toolchain.toml` pins the version. From the
repository root:

```
./gradlew -p engine/java stage
cd engine
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo run --release --bin frost-loop
cargo run --release --bin alloy-bench
java tools/ModSurvey.java <mod.jar> ...
```

Experiment 9 needs an installed 1.21.11 instance; see the comment at the top of
`engine/alloy/src/bin/minecraft-classes-probe.rs`.

Only Windows 10 x64 was used. Linux and macOS are untested.
