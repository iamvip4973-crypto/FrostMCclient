# Architecture

Status: Milestone 2 (module system) on top of Milestone 1 (foundation), Frost Core
(Milestone 3C, sections 3 and 6b) and the separate launcher (section 8). This
document describes what exists and the rules future work must follow. Planned
parts are marked **(planned)**.

> This file describes **Frost Classic** (the Fabric mod) and the launcher. The Rust-first client is in
> [native/NATIVE_ARCHITECTURE.md](native/NATIVE_ARCHITECTURE.md).

## 1. Big picture

```
┌───────────────────────────── Minecraft Java 1.21.11 (unmodified game) ─────────────────────────────┐
│                                                                                                     │
│   Fabric Loader 0.20.1  ──loads──►  Frost Client mod (one jar)                                       │
│                                      │                                                              │
│                                      ├── src/client  FrostClient, FrostRuntime (Fabric glue),       │
│                                      │               HUD canvas, GameView, /frost command, mixins   │
│                                      │                                                              │
│                                      └── src/main    core: modules, events, settings, config,       │
│                                                      profiles, keybinds, built-in module logic      │
│                                                      nativebridge (both: no Minecraft imports)      │
│                                                      NativeBridge ─► NativeCore                      │
│                                                                        ├─ RustNativeCore ──JNI──┐    │
│                                                                        └─ JavaFallbackCore      │    │
└─────────────────────────────────────────────────────────────────────────────────────────────────┼────┘
                                                                                                  ▼
                                                   frost_native.dll (Rust, native/)  analytics, telemetry, ffi
```

The client itself is a **Fabric mod**, not a game reimplementation. The launcher in
`launcher/` is a separate program that shares no code with it. The
game, its renderer (OpenGL via LWJGL), networking and assets are Mojang's,
downloaded by Fabric Loom at build time and by the launcher at play time.

## 2. Build

- **Gradle 9.8.2** with **Fabric Loom 1.19.7** (`net.fabricmc.fabric-loom-remap`).
  Gradle runs on JDK 25; Java code compiles with `--release 21` because
  Minecraft 1.21.11 runs on Java 21.
- **Official Mojang mappings** (`loom.officialMojangMappings()`), matching the
  official Fabric example mod for 1.21.11 and the unobfuscated 26.x line.
- **Cargo** builds `native/` as a `cdylib`. Gradle's `cargoBuild` task runs
  `cargo build --release --locked`, and `processResources` copies the library to
  `natives/<os>-<arch>/<file>` inside the jar. `-PfrostNative=auto|require|skip`
  controls this (see README).
- Source sets: `main` (platform code), `client` (Minecraft-facing), `test`
  (JUnit), `gametest` (Fabric client game tests, separate mod id
  `frostclient-gametest`, never shipped).

## 3. Native bridge

### Loading (`NativeLoader`)

1. `-Dfrost.native.disable=true` → Java fallback.
2. `-Dfrost.native.path=<file>` → load that file (development override).
3. Otherwise read `natives/<classifier>/<lib>` from the jar, hash it (SHA-256,
   first 16 hex chars), extract to `<gameDir>/frostclient/natives/<hash>/<lib>`
   via temp file + atomic move, and `System.load` it.
   Content addressing means a running game holding the DLL open (Windows locks
   it) never blocks a newer build, and stale libraries are never reused.
4. **ABI handshake:** call `abiVersion()`; it must equal
   `FrostNative.EXPECTED_ABI_VERSION`. Then read `coreVersion()`.
5. **Self test:** every operation runs once and the statistics are compared with Java's, bit by
   bit. A library from another build that passed step 4 is caught here.
6. Any failure at any step returns a `Result` with `JavaFallbackCore` and a
   one-line reason. `NativeLoader.load` never throws.

The bundled library is loaded **once per process**. It has state, and the JVM binds each native
method to any loaded library that has it, so two copies would mix their state (this happened in
the tests). Folders of older libraries are deleted after a week without use.

### Runtime (`NativeBridge`)

- Initialized once from the client entrypoint; `NativeBridge.get()` afterwards.
- Wraps the core in `FailoverCore`: if a native call throws (a Rust error or
  panic surfaces as a Java `RuntimeException`), it logs once, switches
  permanently to the Java fallback, and answers from the fallback. Game code
  never sees native failures. Analytics and telemetry objects do the same for themselves:
  after a failure in the middle of a session, the failed batch is repeated in Java and the
  statistics continue from there. The older frames were native memory and are lost.

### Rust side

- `core.rs` (ABI version, probe), `analytics.rs` (frame window and statistics), `telemetry.rs`
  (Windows counters, processor name): pure Rust, no JNI types, unit tested with `cargo test`.
- `sessions.rs` owns native state. Java gets a **handle** (slot and generation), not a pointer, so
  a wrong, closed or invented handle is an exception and cannot reach freed memory. At most 8
  sessions. One mutex guards them; if a call panics while holding it, everything except closing is
  refused from then on and Java takes over.
- `ffi.rs`: `extern "system"` exports named `Java_dev_frostclient_nativebridge_FrostNative_*`.
  Each uses `EnvUnowned::with_env(...).resolve::<ThrowRuntimeExAndDefault>()`,
  which catches panics and turns errors into Java exceptions.
- `panic = "unwind"` in release so panics can be caught at the boundary.
- Only `fnv1a64` uses a JNI critical section. Frame times are copied through a 4 KB stack buffer:
  on Java 21 a critical section keeps the garbage collector waiting, and with it the render thread.
- `unsafe` exists for the five Windows calls in `telemetry.rs` and for `fnv1a64`, each with a
  `SAFETY` comment. Analytics and sessions have none.
- Memory is reserved with `try_reserve`, because a failed normal allocation ends the process.
- No Rust threads (ADR-0024).

### Contract (ABI 2)

| Java (`FrostNative`) | Rust | Purpose |
|---|---|---|
| `int abiVersion()` | `core::ABI_VERSION` | handshake |
| `String coreVersion()` | `core::CORE_VERSION` | diagnostics |
| `long fnv1a64(byte[])` | `core::fnv1a64` | round-trip probe with bit-exact Java parity |
| `long analyticsCreate(int, long)` | `sessions::create` | window of at most n frames and t ns; Java owns the handle |
| `void analyticsAdd(long, long[], int)` | `sessions::add` | copies a batch of frame times |
| `void analyticsCompute(long, double[])` | `sessions::compute` | 14 values in the order of `FrameStats` |
| `void analyticsReset(long)`, `analyticsDestroy(long)` | `sessions::reset`, `destroy` | |
| `boolean telemetryRead(long[])` | `telemetry::read` | 7 raw counters; false on other systems than Windows |
| `String cpuName()` | `telemetry::cpu_name` | from the CPUID instruction |

`fnv1a64` is a probe that proves data crosses the boundary correctly and that
parity testing works. It is **not** a performance feature.

## 4. Where Rust is (and is not) worth it

JNI calls cost tens of nanoseconds plus marshalling, and the JIT cannot inline
across them. Modern HotSpot code is often as fast as Rust for small, hot,
allocation-free loops. So:

- **Good Rust candidates** (only after measurement): large batch computations
  over primitive buffers, compression/decompression of large payloads, SIMD
  heavy processing, work on background threads with no per-frame JNI chatter.
- **Poor candidates:** anything per-frame and fine-grained, anything that needs
  Minecraft objects, UI/HUD logic, anything that must call OpenGL on the render
  thread (the GL context belongs to LWJGL on Minecraft's thread).

Every move to Rust needs a before/after measurement recorded in
`docs/DECISIONS.md`.

## 5. Rendering

- **OpenGL:** Minecraft's own renderer, untouched. Frost's future HUD/UI renders
  through Minecraft's GUI rendering APIs, so it stays compatible with Sodium and
  Iris. (planned)
- **Vulkan:** research only. Replacing Minecraft's renderer is a very large,
  compatibility-breaking project (see ADR-0006). Not scheduled before the core
  client is solid.

## 6. Module system (Milestone 2)

All of it lives in `src/main/java/dev/frostclient/core` and has **no Minecraft or
Fabric imports**, so every part is unit tested without the game. The client
source set only adapts Minecraft to it.

```
 Fabric callbacks (registered once)          Mixins (observe only)
 END_CLIENT_TICK  HudElementRegistry         KeyboardHandler.keyPress  MouseHandler.onButton
        │               │                              │                      │
        ▼               ▼                              ▼                      ▼
 ClientTickEvent   HudRenderEvent(canvas)          InputEvent ◄──────────────┘
        └───────────────┴──────────────┬───────────────┘
                                       ▼
                         EventBus (core.event)  ── listener throws ──► ModuleManager.fail()
                                       │
            ┌──────────────────────────┼─────────────────────────────┐
            ▼                          ▼                             ▼
   Modules (via ModuleContext)   KeybindManager               ClickTracker
   FPS, CPS, Coordinates,        toggle keys, conflicts       clicks/second
   Keystrokes, Fullbright
            │ settings (core.setting)
            ▼
   ProfileManager (core.profile) ── JsonFiles / AtomicFiles / ConfigMigrator (core.config)
            │
            ▼
   .minecraft/config/frostclient/{frost.json, profiles/<id>.json}
```

### Packages

| Package | Responsibility |
|---|---|
| `core.event` | `EventBus`, `Subscription`, events `ClientTickEvent`, `HudRenderEvent`, `InputEvent` |
| `core.module` | `Module` base class, `ModuleInfo` metadata, `ModuleCategory`, `ModuleState`, `ModuleManager`, `ModuleContext`, `ModuleFailure` |
| `core.setting` | Typed settings: boolean, int, double, enum, string, colour, keybind (`Keybind` value type) |
| `core.config` | `AtomicFiles` (crash-safe writes), `JsonFiles` (read with recovery), `ConfigMigrator` (schema versions) |
| `core.profile` | `ProfileManager`, `Profile`: persistence of module state, settings and keybinds per profile |
| `core.keybind` | `KeybindManager` (toggle keys), `KeybindConflict` |
| `core.hud` | `HudCanvas` (drawing interface), `HudModule` (positioned HUD element base) |
| `core.perf` | `PerformanceMonitor`, `FrameRecorder`, `PerformanceSnapshot`, `FrameHistory` (section 6b) |
| `core.modules` | Built-in modules and `GameView` (read-only game state interface), `ClickTracker` |
| `client` | `FrostRuntime` (wiring), `MinecraftGameView`, `GuiGraphicsCanvas`, `MinecraftKeys`, `FrostCommands`, `FrostInputHooks` |
| `client.mixin` | `KeyboardHandlerMixin`, `MouseHandlerMixin`, `LightTextureMixin`, `MinecraftMixin` |

### Startup and shutdown

1. `FrostClient.onInitializeClient` (inside Minecraft's constructor) loads the
   native bridge and calls `FrostRuntime.install`, which registers every Fabric
   callback **once**. Callbacks are no-ops until the runtime exists.
2. On `CLIENT_STARTED` (options, font, window exist; client thread)
   `FrostRuntime.start` registers the modules, loads profiles, applies the active
   profile and enables wanted modules. Any exception is logged and Frost stays
   inactive; Minecraft continues normally.
3. Every client tick: `ClientTickEvent` is posted and the config is saved if it
   changed and has been quiet for 2 s.
4. On `CLIENT_STOPPING`: save, then disable all modules (cleanup runs).

### Modules

- A module is a `Module` subclass with a `ModuleInfo` (`id` matches
  `[a-z][a-z0-9_]*`, unique, stable; name; description; category;
  dependency ids; enabled-by-default). It declares settings in its constructor
  and gets a `toggle_key` keybind setting automatically.
- `onEnable(ModuleContext)` subscribes through the context; the manager removes
  those subscriptions and closes registered resources on disable or failure,
  in reverse order. Modules cannot leak listeners.
- States: `DISABLED`, `ENABLED`, `FAILED`. Separately, `wanted` is the user's
  persisted preference. A failure never changes `wanted`, so a module that
  crashed because of a transient problem is retried next start.
- Dependencies: enabling a module enables its dependencies first (they become
  wanted). Disabling a module disables its enabled dependents first (a user
  action also un-wants them). Unknown dependencies and cycles are reported at
  startup by `validateDependencies()` and block enabling.
- Error isolation: exceptions from `onEnable`, `onDisable`, cleanup or any event
  listener are caught, logged with `[module=... phase=... detail=...]`, recorded
  as `ModuleFailure` (last 32 kept, shown by `/frost diagnostics` and in chat),
  and only that module (and modules depending on it) is turned off.
  `VirtualMachineError` (out of memory, stack overflow) is never swallowed.
- Threading: every `ModuleManager` method checks it runs on the client thread
  and throws `IllegalStateException` otherwise. Hot paths do not check.

### Events

- One Fabric callback per event kind, fanned out through `EventBus`. Fabric
  `Event`s have no unregistration, so per-module Fabric callbacks would outlive
  disabled modules (ADR-0009).
- Exact-type dispatch, priority then registration order, copy-on-write arrays:
  `post` is an array loop with no allocation. Per-frame and per-input event
  objects are reused instances. `hasListeners` lets callers skip work.
- Same listener + same type = one subscription. Unsubscribing mid-dispatch is
  safe and takes effect immediately.
- No JNI anywhere in the module system (ADR-0010).

### Settings

`Setting<T>` (sealed): `BooleanSetting`, `IntSetting` (min/max),
`DoubleSetting` (min/max, finite), `EnumSetting`, `StringSetting` (max length,
no control characters), `ColorSetting` (ARGB, optional alpha, `#AARRGGBB`),
`KeybindSetting`. Each has id, name, description, default, validation
(`set` throws and keeps the old value), `reset()`, change listeners (only on
real change; a throwing listener cannot block others), JSON conversion and
text parsing for commands. No UI types: the future settings screen reads this
metadata.

### Configuration and profiles

```
config/frostclient/frost.json                {"schema":1,"active_profile":"default"}
config/frostclient/profiles/default.json     {"schema":1,"name":"Default","modules":{"fps":{"enabled":true,"settings":{"x":2,...,"toggle_key":"none"}}}}
config/frostclient/profiles/<id>.json.bak    previous good version
```

- Atomic writes (temp file, fsync, atomic rename). Writes happen only when the
  serialized text changed, debounced by 2 s after the last change.
- Corrupt file: renamed to `<file>.corrupt-<millis>` (never deleted), `.bak`
  used if valid, otherwise defaults. A missing file with a `.bak` is restored.
- A single invalid value falls back to its default; everything else is kept.
  Unknown modules, settings and top-level keys are preserved on save.
- `schema` versioning with step-wise `ConfigMigrator`. Files from a newer Frost
  are loaded best-effort and copied to `<file>.schema-N.bak` before the first
  overwrite.
- Profiles: Default (cannot be deleted), create, rename (changes the name only,
  id and file stay), duplicate (includes unsaved changes), delete (switches to
  Default if active), switch (saves the current one, applies the target).
  Selection persists in `frost.json`.

### Keybinds

Frost-owned keybinds stored per profile as `keyboard:<glfw>` / `mouse:<button>`.
Toggle keys fire on press (not repeat or release) and only when no screen is
open. Input is observed, never consumed, so a key shared with vanilla does both
things; `KeybindManager.conflicts()` reports shared keys against Frost and all
registered Minecraft/modded key mappings (ADR-0012).

### HUD (minimal)

`HudModule` draws at a top-left position in GUI pixels, clamped on screen, with
colour, shadow and background settings, through `HudCanvas` implemented on
`GuiGraphics` (vanilla GUI pipeline, compatible with Sodium/Iris). Registered
with Fabric's `HudElementRegistry` before the chat layer; hidden with F1.
Strings are rebuilt only when the displayed value changes. The drag-and-drop
editor, anchors and the final look are out of scope (HUD milestone).

### Built-in modules

| id | Default | What | Minecraft data used |
|---|---|---|---|
| `fps` | on | `<n> FPS` | `Minecraft.getFps()` (vanilla's own counter) |
| `cps` | off | `L \| R CPS`, last second | mouse presses from the mixin, not in screens |
| `coordinates` | off | `XYZ` and facing | player position and yaw; hidden when `reducedDebugInfo` applies |
| `keystrokes` | off | WASD, mouse, jump | the player's own key mappings (`isDown`) |
| `fullbright` | off | brighter lightmap | substitutes gamma while the lightmap is built; `options.txt` untouched |

### Mixins

Four, all documented in their Javadoc, all `require = 1` so a broken target
fails the game test instead of silently doing nothing:

| Mixin | Target | Kind |
|---|---|---|
| `KeyboardHandlerMixin` | `KeyboardHandler.keyPress(long, int, KeyEvent)` | `@Inject` HEAD, observe only |
| `MinecraftMixin` | `Minecraft.runTick(boolean)` | `@Inject` RETURN, observe only: a frame has ended |
| `MouseHandlerMixin` | `MouseHandler.onButton(long, MouseButtonInfo, int)` | `@Inject` HEAD, observe only |
| `LightTextureMixin` | `OptionInstance.get()` calls in `LightTexture.updateLightTexture(float)` | `@WrapOperation`, substitutes only the gamma option's value while Fullbright is on |

### `/frost` command (temporary)

Until the Frost UI exists, `/frost` (client-side only) lists and toggles
modules, edits settings, binds keys, reports conflicts, manages profiles and
shows diagnostics. See `FrostCommands` Javadoc and the README.

## 6b. Frost Core: performance data (Milestone 3C)

```
 render thread                           "Frost performance monitor" thread, once per second
 MinecraftMixin: end of runTick          PerformanceMonitor.Worker
   └► FrostRuntime.onFrameEnd              ├─ drain ─► FrameAnalytics.add (batches of 1024)
        └► FrameRecorder.frameEnd ──ring──►├─ FrameAnalytics.compute ─► FrameStats
           (8192 frames, no locks)         ├─ SystemTelemetry.sample ─► SystemSample
                                           └─ publish PerformanceSnapshot (immutable, volatile)
 anybody ◄── PerformanceMonitor.snapshot() ────────────┘
```

- **For modules:** `FrostRuntime.get().performance()`. `context.onCleanup(monitor.acquire())` in
  `onEnable` keeps it running while the module is on. `snapshot()` has the statistics of the last
  minute, one history entry per second for two minutes, and CPU and memory.
  `copyRecentFrames(long[])` gives the newest frame times for a live graph, on the render thread.
- **Nobody uses it, nothing runs:** no thread, no buffers, one volatile read per frame.
- **Render thread:** one `System.nanoTime()` and one array write per frame. If the background
  thread falls behind, frames are dropped and counted; the render thread never waits.
- **Background:** one daemon thread below normal priority. It owns the analytics and frees them when
  it ends. Stopping wakes it at once. Shutdown waits at most 2 s. An error turns the monitor off
  and is logged; the game continues.
- **What counts as a frame:** from the end of one `runTick` to the end of the next, with a world
  open and the window not minimized. Opening another world starts the statistics again.
- **Rust or Java:** Rust when it is loaded, except for recording frames, which is Java because a
  native call per frame costs more than the whole recorder (ADR-0025).
- Definitions of all values, and all measurements: [PERFORMANCE.md](PERFORMANCE.md).
- Diagnostics: `/frost perf` and `-Dfrost.perf.log=<seconds>`. The final interface (Frost Pulse) is
  not built.

## 6c. Planned (not built yet)

- `ui`: Frost design system (dark, icy blue accents), settings screen built on
  the settings metadata, Simple/Advanced visibility.
- `hud` editor: drag-to-place, anchors, scaling.
- Frost Pulse: the interface for section 6b, with TPS and garbage collection.
- `compat`: detection and integration for Sodium, Iris and other popular mods.

## 7. Testing layers

| Layer | Where | Runs |
|---|---|---|
| Rust unit | `native/src/*.rs` | `cargo test` |
| Java unit + JNI integration | `src/test` | `./gradlew test` (loads the real library when bundled) |
| Module system unit tests | `src/test/java/dev/frostclient/core` | `./gradlew test` (no game needed) |
| In-game, several launches | `src/gametest` (`FrostRestartGameTest`) | by hand, `-PfrostPhase=...`: persistence across restarts, config recovery, module effects |
| Java against Rust | `src/bench` (JMH) | by hand, `./gradlew frostBench` |
| Frame times, CPU, memory and stutters of vanilla, Fabric, Frost, each module and Rust against the Java fallback | `tools/perf` (`run.mjs`, `report.mjs`) | by hand, see PERFORMANCE section 6 |
| Statistics of `tools/perf` | `tools/perf/test` | `node --test "tools/perf/test/*.test.mjs"` (CI, launcher job) |
| Frame times of single modules | `src/gametest` (`FrostPerfProbe`) | by hand, `./gradlew runFrostPerf` |
| In-game | `src/gametest` | `./gradlew runClientGameTest` (CI under Xvfb, with and without native): boots, renders a world, enables all modules, presses a toggle key through the real keyboard handler, checks failure isolation, profile switching and config files |

## 8. Standalone launcher (Milestones 3A to 3C)

```
launcher/src (React, untrusted window)
   │  named commands, each listed in capabilities/main.json; "downloads" and "games" events back
   ▼
launcher/src-tauri/src/commands.rs     thin: lock, call, return
   ├── instances.rs   create, edit, duplicate, delete, select, and input checks
   ├── settings.rs    typed settings, one database row each
   ├── folders.rs     instance folders, ownership marker, Recycle Bin
   ├── catalog.rs     Minecraft versions and loader support: bundled, then live or cached
   ├── downloads.rs   the queue behind the Downloads page
   ├── install/       the installation engine, see below
   ├── launch/        starting and watching the game, see below
   ├── java.rs, hardware.rs   read-only information about this PC
   ├── content.rs     Frost Discover: network, modpacks; the rest is in engine/discover (ADR-0045)
   └── db.rs          SQLite, migrations, damaged file handling
```

**Boundary.** The content security policy allows only the app itself, and pictures from
`cdn.modrinth.com`. The window has no
shell, file, dialog or network permission. File pickers and "Open folder" run in Rust;
opening a folder takes an instance id, never a path. Commands not listed in the
capability file are refused (checked by `e2e/run.mjs`).

**Data.** `%LOCALAPPDATA%\dev.frostclient.launcher` (or `FROST_LAUNCHER_HOME`):
`launcher.db` (schema version in `PRAGMA user_version`), `window.json`, `logs/`, and
`instances/<slug>-<id>/` with `mods`, `config`, `saves`, `resourcepacks`,
`shaderpacks`, `logs` and a `.frost-instance` marker. A folder is deleted only if its
marker matches, and only to the Recycle Bin. A damaged database is renamed to
`launcher.db.corrupt-*` and a new one starts; a database from a newer launcher is left
untouched and the window explains why it cannot open.

**Installing (Milestone 3B, ADR-0019 to 0021).** `commands.rs` puts a task (install, repair
or check) in the queue of `downloads.rs`, which runs one at a time on its own thread.

```
install/job.rs       instance and settings from the database -> Installer -> new state
install/mod.rs       Installer: resolve -> Java -> mods -> file list -> scan -> download -> finish
  ├── mojang.rs      version files, rules, libraries, assets, Java runtimes
  ├── fabric.rs      loader versions and libraries, Fabric API
  ├── frost.rs       the Frost mod and Frost Native, compiled into the launcher, and the tested versions
  ├── engine.rs      scan, parallel downloads, resume, retries, progress counters
  ├── net.rs         the list of allowed servers, HTTPS, cached lists
  ├── natives.rs     unpacks native libraries of older versions
  └── paths.rs, hash.rs   names that cannot leave their folder, SHA-1 and SHA-256
```

```
<data folder>/
  instances/<slug>-<id>/   mods, config, saves, ..., natives (unpacked for this instance)
  library/                 shared by all instances beside it
    versions/<id>/<id>.json, .jar
    libraries/   assets/{indexes,objects,log_configs}
    runtimes/<component>-<version>/   Java from Mojang; counts once .frost-runtime is in it
<launcher home>/cache/     lists that change: versions, Fabric, Java runtimes
```

- An installation scans first and downloads only what is missing or has the wrong hash, so
  install, retry and repair are the same code. A **repair** keeps the versions of the stored
  recipe; an **install** looks up the newest fitting ones.
- Only files Frost placed are replaced or removed from `mods`, and only while their hash is
  still the one Frost wrote. The user's own mods are never touched.
- Changing the version, loader or Frost modules sets the state to "not installed". Changing
  Java asks for a repair. Both, and delete and duplicate, wait while a task is open.
- Every name from a downloaded list passes `paths.rs`: no `..`, drives, device names or
  links that lead out of the folder. Nothing that was downloaded is ever run.

**Playing (Milestone 3C, ADR-0022 and 0023).**

```
commands.rs play()      installed? nothing else working on it? -> prepare -> start
launch/command.rs       recipe + version file + files on disk -> program, arguments, folder
launch/player.rs        name rules and the offline id
launch/mod.rs           one Game per instance: process, state, log; "games" events on changes
  ├── output.rs         the game's XML or plain output -> lines with time, level and thread
  ├── crash.rs          crash reports, Java's own crash files, known problems
  └── window.rs         finds and closes the game's window (Windows)
```

States: starting (no window yet), running, stopping, closed, crashed. A thread per game waits
for its end and two read its output. While a game is open, its instance cannot be installed,
repaired, duplicated, deleted or given another version. `command::prepare` needs no network.

**Interface.** One small store (`state.ts`) and a hash router, no libraries for either.
Each settings save sends all settings, so saves are queued: without that, two quick
changes overwrite each other. Snow is drawn 12 times a second, only while the window has
focus and motion is not reduced (Windows setting or Frost's own).

**Art.** `art/painter.ts` holds the brushes, `art/scene.ts` the ten banner scenes and
`art/pixelLogo.ts` the logo in pixels. They use no DOM, so `npm test` paints every scene.
`BannerArt` and `FrostScene` put the result on a canvas through `art/motion.ts`, which keeps
the pictures of the loop and shows eight a second while the launcher is in use (ADR-0043). `lib/banner.ts` decides which banner an instance wears (ADR-0018).

**Connecting later milestones.** Sign-in and Modrinth search do not exist. An account would
replace the player name, id, token and user type in `command::prepare`. `content::Project` defines what the mod pages will show.

| Test layer | Where | Runs |
|---|---|---|
| Backend, with a local test server | `launcher/src-tauri/src` | `cargo test --locked` (CI) |
| Frontend rules, banners | `launcher/src/lib/*.test.ts` | `npm test` (CI) |
| Real built app | `launcher/e2e/run.mjs` | `npm run e2e`, by hand on Windows |
| Real installations, hashes checked independently | `launcher/e2e/install.mjs`, `verify.mjs` | `npm run e2e:install`, by hand, about 1 GB |
| Real games: start, log, stop, crash, repair | `launcher/e2e/launch.mjs` | `npm run e2e:launch`, by hand, about 1.2 GB |
| Mouse and measurements | `launcher/e2e/desktop.ps1` | by hand on Windows |
