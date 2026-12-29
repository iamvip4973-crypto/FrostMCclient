# AGENTS.md

Shared instructions for every AI coding agent working on Frost Client
(Claude Code, OpenAI Codex, and others). This file is the single source of
truth. `CLAUDE.md` only points here. Human contributors should follow it too.

Read this file fully before changing anything. Then read
`docs/PROGRESS.md` to see where work stands, and `docs/KNOWN_ISSUES.md`
before debugging anything.

## 1. What Frost Client is

Frost Client is a premium Minecraft Java Edition client built as a **Fabric
mod** for **Minecraft 1.21.11**, with a **Rust native core** loaded over
**JNI**. It aims to compete with Lunar Client and Badlion on performance,
stability, a premium UI, and low resource use.

A separate **standalone launcher** (Tauri 2, Rust, React) lives in `launcher/`. It
shares no code with the mod and neither needs the other to build. With Frost Native it shares two crates,
`engine/resolver` and `engine/discover` (ADR-0045).

**Two tracks since 2026-12-24 (ADR-0031, owner's decision):**

- **Frost Classic** is the Fabric mod above plus the launcher: `src/`, `native/`, `launcher/`. It is
  the working product. Do not delete it, and do not reimplement parts of the game inside it.
- **Frost Native** is a Rust-first client compatible with Minecraft Java Edition, with Java only as a
  guest that runs existing mods. It lives in `engine/` and has finished N0 (feasibility) and N0.1 (Horizon). Read
  `docs/native/FEASIBILITY_REPORT.md` and `HORIZON_EVALUATION.md` first, then section 5b below.

History: the project was previously called NEXORA, an earlier attempt to recreate Minecraft in Rust
that ADR-0001 abandoned. Its code is not used.

Long-term product goals:

- Performance, stability and low resource use, all **measured**, never assumed.
- Premium UI with **Simple** and **Advanced** modes.
- Customizable HUD and built-in performance monitoring.
- Modular design: features can be toggled and tested independently.
- Strong compatibility with popular Fabric mods (Sodium, Iris, Lithium, etc.).
- Vulkan as a future, experimental rendering backend (research only for now).

## 2. Non-negotiable rules

1. **Preserve the authentic vanilla experience.** Features are opt-in. Nothing
   changes gameplay, physics, rendering output or game balance by default.
2. **Never ship Minecraft assets or code.** Do not commit textures, sounds,
   models, jars, decompiled sources or anything downloaded by Loom. Loom fetches
   the game at build time.
3. **Never commit secrets.** No credentials, Microsoft/Mojang account tokens,
   API keys, keystores or `launcher_accounts.json`. Check `.gitignore` covers any
   new file type you introduce.
4. **Never fabricate results.** Do not write test results, benchmark numbers,
   FPS gains or "verified" claims you did not observe. Record what you ran, where,
   when and the actual output. If something could not be run, say so.
5. **Verify dependency versions before using them.** Check the official source
   (FabricMC GitHub/Maven, crates.io, Maven Central, Gradle) and record the date
   and source in `gradle.properties` comments or `docs/DECISIONS.md`.
6. **Add a dependency only when it clearly earns its place.** Prefer the JDK,
   Fabric API and the Rust standard library. Justify new ones in `docs/DECISIONS.md`.
7. **Do not merge into `main` without the project owner's explicit approval.**
   Work on `develop` or a feature branch off it.
8. **Challenge questionable decisions.** If an instruction or existing design
   looks wrong (performance, maintainability, legal, security), say so and
   propose an alternative in `docs/DECISIONS.md` rather than silently complying.

## 3. Repository map

```
build.gradle, settings.gradle, gradle.properties   Gradle + Fabric Loom build
gradle/wrapper/                                    Gradle wrapper (do not edit by hand)
src/main/java/dev/frostclient/nativebridge/        JNI bridge + Java fallbacks (NO Minecraft imports)
src/main/java/dev/frostclient/core/                Module system: modules, events, settings, config,
                                                   profiles, keybinds, HUD interface, built-in module
                                                   logic (NO Minecraft or Fabric imports)
src/main/java/dev/frostclient/core/perf/           Performance monitor: frame recorder, background thread,
                                                   snapshots for modules and diagnostics
src/client/java/dev/frostclient/client/            Fabric client entrypoint, Minecraft-facing code:
                                                   FrostRuntime wiring, GameView/HudCanvas adapters,
                                                   /frost command
src/client/java/dev/frostclient/client/mixin/      Mixins (each documents its target and why)
src/client/resources/frostclient.client.mixins.json Mixin config
src/main/resources/fabric.mod.json                 Mod metadata
src/test/java/                                     JUnit tests for src/main (no game needed)
src/gametest/                                      Fabric client game tests (boots real Minecraft)
src/bench/                                         JMH benchmarks, Java against Rust (`frostBench`)
tools/release.mjs                                  Puts a release together: launcher, installer, licences of others
tools/perf/                                        Frame times of vanilla, Fabric and Frost in the real game
native/                                            Rust crate `frost_native` (cdylib)
native/src/core.rs                                 ABI version, probe. Pure Rust, unit tested without a JVM
native/src/analytics.rs, sessions.rs, telemetry.rs Frame statistics, handles for native state, CPU and memory
native/src/ffi.rs                                  JNI exports only, no logic
launcher/src-tauri/                                Launcher backend (Rust): database, instances, commands
launcher/src-tauri/src/install/                    Installation engine: Minecraft, Fabric, Java, Frost, repair
launcher/src-tauri/capabilities/main.json          Everything the launcher's window is allowed to call
launcher/src-tauri/src/account.rs                  Microsoft sign-in, ownership check, the encrypted account file
launcher/src-tauri/src/launch/                     Starting the game: command line, log, crashes
launcher/src/                                      Launcher interface (React, TypeScript)
launcher/e2e/                                      Tests that drive the real built launcher
website/                                           Marketing site and public benchmark report (docs/WEBSITE.md)
.github/workflows/build.yml                        CI: Windows build, Linux in-game tests, launcher
engine/                                            Frost Native, its own Cargo workspace. State: STATUS.md
engine/core/                                       Loop, ticks, commands, events, world. No dependencies
engine/core/src/hooks.rs                           Frost Hooks: how others take part in what the engine does (ADR-0046)
engine/world/                                      Block table, chunk storage, light
engine/net/                                        Protocol of Minecraft 26.1 to 26.4.1 (`version.rs`) and connection. `examples/join.rs` tests it
engine/assets/                                     Textures, block models, biome colours from the user's Minecraft
engine/render/                                     Section meshes (`mesh.rs`), visibility and buffers (`terrain.rs`), wgpu
engine/shaders/                                    Shader packs as files: settings, conditions, lists of blocks. `test-pack` is our own
engine/render/src/shaded/                          Draws the world through a shader pack, with OpenGL (ADR-0055). Nothing of it exists without a pack
engine/net/src/secure.rs                           Encryption, proof of the account and signed chat for servers with accounts
engine/net/src/commands.rs                         The server's commands, read to find what the player says in one
engine/client/src/account.rs                       The account that the launcher hands over. Talks to Mojang
engine/tools/accounts.mjs                          Stands in for Mojang, to test servers with accounts on this computer
engine/client/src/shaders.rs, menu/looks.rs        Which shader pack is on, and its pages
engine/physics/                                    Movement and collision: walking, swimming, elytra; `ride.rs` boats and mounts
engine/render/src/scene.rs, atlas.rs               What is built anew each frame, and the one picture it takes its parts from
engine/client/                                     Window, input, the game. `--script` plays without a window and saves pictures
engine/client/src/flight.rs                         Flies and times its frames for `experiments/horizon-bench`
engine/client/src/pistons.rs                       What a piston moves, worked out here because the server does not say it
engine/client/src/worlds.rs, engine/solo/          Worlds on this computer: Minecraft's own server, started by Frost
engine/server/                                     A world server of our own. Building and survival with animals and monsters, on request (`docs/native/WORLD_SERVER.md`). `src/grow`: ores, trees, plants, dug caves. `src/build`: villages and other buildings
engine/resolver/                                   Alloy Resolver: does a set of mods fit, and where does it run. `evidence.json`: what was tried
engine/resolver/src/mixins.rs                      What a mod changes inside of Minecraft, read from its class files
engine/discover/                                   Frost Discover: Modrinth, and every change to a folder of mods. Launcher and client use it
engine/client/src/market.rs, menu/shop.rs          Frost Discover in the game: the network, and the pages
engine/client/src/loaders.rs                       Fabric, NeoForge, Forge, Quilt: found, started, installed (ADR-0047)
engine/client/src/java_mods.rs                     Java mods: the list, on and off, and where each one runs
engine/client/src/guest.rs, engine/guest/          Minecraft's own client, hidden next to Frost, for mods that show something. One for each loader
engine/net/src/relay.rs                            Lets that client hear the server, and answer a NeoForge or Forge server while joining (ADR-0060)
engine/client/src/backdrop.rs                      The banners, the same as in launcher/src/art/scene.ts (one test file for both)
engine/client/src/shell.rs, menu.rs                What outlives one world: Frost's pages, joining and leaving
engine/client/src/modules.rs, panels.rs            Frost's modules and the parts of the HUD that they draw
engine/client/src/settings.rs, keys.rs             Settings, profiles and key bindings, kept as JSON
engine/client/fonts/                               Frost's fonts (OFL 1.1), the same as in the launcher
engine/prepare/FrostPrepare.java                   Reads block and model facts from the user's own Minecraft
engine/prepare/FrostPrepareMods.java               The same with the player's Fabric mods, for their blocks and items
engine/client/src/contents.rs                      Loads blocks, items, pictures and words, for each set of mods
engine/tools/content-mod/                          Our own test mod: three blocks, a fluid, an item, a creature, a line on the screen, a page
engine/alloy/                                      Hosts the JVM: native methods, event batches, shared memory
engine/java/                                       Separate Gradle build: Java façade, Fabric host, test mods
engine/tools/ModSurvey.java                        Counts how deeply a mod jar depends on Minecraft
engine/experiments/                                Horizon experiments (N0.1), outside the workspace and CI
docs/                                              Architecture, roadmap, progress, decisions, issues
docs/native/                                       Design and results of Frost Native
```

## 4. Build and test commands

Full instructions are in `README.md`. The short version:

| Task | Command |
|------|---------|
| Build mod jar (with native if Cargo found) | `./gradlew build` |
| Require the native core (CI does this) | `./gradlew build -PfrostNative=require` |
| Java-only build | `./gradlew build -PfrostNative=skip` |
| JUnit tests only | `./gradlew test` |
| Rust tests | `cd native && cargo test --locked` |
| Rust lint/format | `cd native && cargo clippy --locked --all-targets -- -D warnings && cargo fmt --check` |
| Put the mod jar into the launcher | `./gradlew build -PfrostNative=require`, then `cd launcher && npm run frost:stage` |
| Put Frost Native into the launcher | `cd engine && cargo build --release --locked -p frost-client`, then `cd launcher && npm run native:stage` |
| Launcher build | `cd launcher && npm ci && npm run app:build` |
| Real installation test (about 1 GB) | `cd launcher && npm run e2e:install` |
| Real start test (a person signs in; opens Minecraft, about 1.2 GB) | `cd launcher && npm run e2e:launch` |
| Frost Native from the launcher (about 700 MB; opens it only with `FROST_E2E_SIGN_IN=1` and a person who signs in) | `cd launcher && npm run e2e:native` |
| Launcher tests | `cd launcher && npm run typecheck && npm test && npm run e2e`; `cargo test --locked` in `launcher/src-tauri` |
| Launch dev client | `./gradlew runClient` |
| In-game test | `./gradlew runClientGameTest` |
| Java against Rust benchmark (10 minutes) | `./gradlew frostBench -PfrostNative=require "-PfrostBenchJava=<java.exe of Java 21>"` |
| Compare vanilla, Fabric and Frost (opens Minecraft, 100 minutes) | `node tools/perf/run.mjs ...`, see `docs/PERFORMANCE.md` |
| Measure in the game | `/frost perf start`, then `/frost perf`; or JVM arg `-Dfrost.perf.log=30` |
| Frost Native: Java part (needed before its tests) | `./gradlew -p engine/java stage` |
| Frost Native: all tests | `cd engine && cargo test --locked` |
| Frost Native: lint/format | `cd engine && cargo clippy --locked --all-targets -- -D warnings && cargo fmt --check` |
| Frost Native: loop, Alloy benchmark | `cd engine && cargo run --release --bin frost-loop` (or `alloy-bench`) |
| Force fallback at runtime | JVM arg `-Dfrost.native.disable=true` |
| Load a specific native file | JVM arg `-Dfrost.native.path=C:\path\frost_native.dll` |

Gradle itself must run on **JDK 25** (required by Loom 1.19). The mod compiles
to Java 21 bytecode. Rust uses the toolchain pinned in `native/rust-toolchain.toml`.

Before you say work is done, run the relevant commands and report the real
output. If your environment cannot run them (for example no network access to
`maven.fabricmc.net`), say so explicitly and rely on CI.

## 5. Architecture rules

See `docs/ARCHITECTURE.md` for the full picture.

**Java vs Rust.** Default to Java on Fabric. Move code to Rust only when a
measurement shows a meaningful gain that outweighs JNI overhead and added
complexity, and record the measurement in `docs/DECISIONS.md`.

**JNI boundary:**

- Keep crossings coarse. Never call native code per block, per entity or per
  vertex. Batch work so one call does a lot.
- Pass primitives and primitive arrays. Avoid creating Java objects from Rust
  and avoid calling back into Java from Rust.
- Every Rust export goes through `EnvUnowned::with_env` so panics never unwind
  into the JVM. Keep `panic = "unwind"` in `Cargo.toml`.
- `ffi.rs` converts types and calls the other modules. No logic in it.
- Native state is reached through a checked handle in `sessions.rs`, never a raw pointer. The
  Java class that creates it closes it. The library starts no threads of its own (ADR-0024).
- No critical array sections around work that takes longer than a copy: on Java 21 they hold up
  garbage collection for the whole game.
- Every native operation has a Java fallback in `JavaFallbackCore` returning
  identical results, plus a parity test in `NativeParityTest`. `NativeLoader`
  compares both once at every start.
- Changing any export (add, remove, rename, signature) requires bumping
  `ABI_VERSION` in `native/src/core.rs` **and** `FrostNative.EXPECTED_ABI_VERSION`
  in the same commit.
- `FrostNative` method names map to Rust symbol names. Do not rename or move the
  class without updating `ffi.rs`.

**Fallback:** the game must always start and play normally with no native
library. `NativeBridge` never throws because of native failures. Do not add code
paths that require the native core.

**Source sets:** `src/main` must not import `net.minecraft.*`, so it stays unit
testable. Minecraft-facing code goes in `src/client`.

**Mixins:** keep them minimal, prefer Fabric API events, and document each
target and why in the mixin class Javadoc. Observe rather than cancel. Keep
`defaultRequire: 1` so a broken target fails the game test. Current list:
`docs/ARCHITECTURE.md` section 6.

**Modules** (see `docs/ARCHITECTURE.md` section 6):

- New features are `Module` subclasses in `core` with a stable, unique id. Read
  game state through an interface (like `GameView`) implemented in `src/client`,
  so the module stays unit testable.
- Subscribe only through `ModuleContext`; never register Fabric callbacks from a
  module. If a new Fabric hook is needed, add one callback in `FrostRuntime`
  that posts a Frost event.
- Per-frame code must not allocate: reuse event objects, rebuild strings only
  when the shown value changes.
- Settings ids and module ids are persisted: never rename them without a
  `ConfigMigrator` step and a schema bump.
- Everything runs on the client thread; `ModuleManager` enforces it.

**Performance data** (see `docs/ARCHITECTURE.md` section 6b, `docs/PERFORMANCE.md`):

- Use `FrostRuntime.performance()`. A module calls `context.onCleanup(monitor.acquire())` and
  reads `snapshot()`; nothing is measured while nobody does. Never add a second sampler.
- On the render thread: only `FrameRecorder`. Everything else runs on the monitor's one thread.
- What cannot be measured is `NaN` or -1 and shown as "n/a", never estimated.
- A performance claim needs several launches and a confidence interval, not one run.

**Launcher** (see `docs/ARCHITECTURE.md` section 8):

- The window is untrusted. It gets named commands only: no shell, file system,
  dialog or network permission. A new command needs an entry in `build.rs` **and**
  `capabilities/main.json`, and validates all its input in Rust.
- Commands take ids, never paths. Paths come from a native picker or the database.
- Never edit a released entry of `MIGRATIONS` in `db.rs`; append one.
- Show only real data. Features that do not exist yet say so.
- Downloads come only from the hosts in `install/net.rs`, have a known hash, and reach the
  disk through `install/paths.rs`. The only downloaded program that is ever run is the Java
  of an installed instance, to start its game.
- Never commit anything from `library/`, `e2e/output*` or `src-tauri/frost/`.
- Who plays is decided in `account.rs` only (ADR-0062). A game needs one sign-in that proved ownership of Minecraft;
  after it, offline play is allowed. No build, option or setting starts a game under a made-up
  name, not for tests either (ADR-0064). Frost Native plays without the launcher's word only in `--script` and `--flight`, where nobody can play.
- Tokens never reach the window, a log, the database or an error message. Nothing gets an offline player past an account check.

## 5b. Frost Native rules (`engine/`)

Design: `docs/native/NATIVE_ARCHITECTURE.md`, `FROST_ALLOY_SPEC.md`. Section 5's JNI and `unsafe`
rules apply; its rules about modules, Mixins and source sets are for Frost Classic.

- Rust owns the loop, the state and the frame. The engine must run without a JVM.
- `engine/core` never depends on JNI, a GPU library, a window or an async runtime.
- Changes enter as `Command`, facts leave as `Event`. Never hold the engine lock while Java runs.
- No per-block, per-entity or per-vertex calls between Java and Rust.
- Write behaviour from protocol documentation and observation. **Never copy or translate Minecraft
  code**, decompiled or unobfuscated, nor code of GPL projects such as Pumpkin and Pomme.
- No look-alike `net.minecraft` classes. Minecraft's own come from the user's installation.
- Never say "Fabric compatible" because our own test mod works. Name the mod and what was tested.
- Work goes on without the owner's approval of each milestone (ADR-0033). Keep `STATUS.md` current. The owner decides
  credentials, money, legal questions, irreversible steps, scope, releases and merges into `main`.
- What Minecraft knows only in its classes comes from `engine/prepare` at the user's computer. Never commit its output.
- A mod gets a state other than Untested only through an entry in `evidence.json` with what was tried and in which versions.
- Mods, packs and their record change only through `frost_discover::Store`, so that every change can be taken back.
- Record every new library in `docs/native/THIRD_PARTY.md`.

## 6. Code style

- Java 21, tabs for indentation (Fabric convention), UTF-8. No wildcard imports.
  Public classes get a Javadoc saying what they are for.
- Rust 2024 edition, `cargo fmt`, `cargo clippy -D warnings` clean. Every
  `unsafe` block has a `// SAFETY:` comment.
- Comments explain *why*, not *what*.
- Small, focused classes. Avoid frameworks, dependency injection containers,
  reflection-heavy patterns and speculative abstractions.

## 7. UI and design direction

For any user-facing UI: minimal, frost-inspired, dark surfaces with icy blue
accents, lightweight animations that never cost noticeable frame time, clear
typography. Avoid generic "AI-generated" looks (heavy gradients, glassmorphism
everywhere, emoji, stock icon soup). Simple mode shows only the essentials;
Advanced mode exposes everything. The HUD must be fully customizable and every
element must be individually disableable.

## 8. Documentation duties

Update these as part of the same change, not later:

- `docs/PROGRESS.md`: what changed, and test results (command, environment,
  date, actual outcome).
- `docs/DECISIONS.md`: any architectural or dependency decision, with
  alternatives considered. Append new ADRs; do not rewrite accepted ones, supersede them.
- `docs/KNOWN_ISSUES.md`: anything broken, flaky, unverified or deferred.
- `docs/ROADMAP.md`: when scope or milestone order changes.

## 9. Git workflow

- Branches: `main` (owner-approved releases only), `develop` (integration),
  `feature/<topic>` off `develop`.
- Small commits with imperative subjects ("Add HUD layout store").
- CI must be green before asking for a merge.
- Never force-push `main` or `develop`. Never rewrite someone else's history.
