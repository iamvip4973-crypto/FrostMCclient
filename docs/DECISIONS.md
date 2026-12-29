# Decisions

Architecture decision records (ADRs). Append new entries; never rewrite an
accepted one. To change a decision, add a new ADR that supersedes it.

Format: context, decision, alternatives, consequences. Status is one of
Proposed, Accepted, Superseded, Open.

---

## ADR-0001: Frost is a Fabric mod on the real Minecraft client

**Status:** Accepted (2026-12-12). Supersedes the NEXORA approach.

**Context.** The earlier NEXORA project tried to recreate Minecraft in Rust.
That is enormous, legally risky and cannot match vanilla behaviour.

**Decision.** Frost runs the unmodified Minecraft Java client through Fabric
Loader. Frost code is a Fabric mod. Rust is used only for isolated components
where a measurement justifies it.

**Consequences.** Vanilla behaviour and multiplayer compatibility come for free.
Performance work must happen inside Minecraft's architecture (or alongside
mods like Sodium), not by replacing it.

## ADR-0002: Target Minecraft 1.21.11 first

**Status:** Accepted for Milestone 1, **Open** for the long term (2026-12-12).

**Context.** The owner chose 1.21.11. As of 2026-12-12 the FabricMC example mod
also has branches for 26.1, 26.1.1, 26.1.2, 26.2 and 26.3, so 1.21.11 is no
longer the newest release. 1.21.11 is the last obfuscated version; the 26.x line
ships unobfuscated and Fabric is moving to the non-remapping Loom plugin.

**Challenge / recommendation.** Many PvP players stay on older versions, so
1.21.11 is a defensible first target. But building a long-lived client on a
version that is already a year behind will mean a port soon. To keep that port
cheap we use **official Mojang mappings** now (same names as 26.x) and keep
Minecraft-facing code in `src/client`, separate from platform code.
**Owner decision needed before Milestone 2:** stay on 1.21.11 only, move to the
current 26.x release, or support both (multi-version adds real maintenance cost).

## ADR-0003: Toolchain and dependency versions

**Status:** Accepted (2026-12-12).

| Component | Version | Verified against |
|---|---|---|
| Minecraft | 1.21.11 | owner requirement |
| Fabric Loader | 0.20.1 | FabricMC/fabric-loader tags; fabric-example-mod `1.21.11` branch |
| Fabric API | 0.141.7+1.21.11 | FabricMC/fabric tags (newest for 1.21.11); example mod |
| Fabric Loom | 1.19.7 (`net.fabricmc.fabric-loom-remap`) | FabricMC/fabric-loom tags; example mod uses `1.19-SNAPSHOT` |
| Gradle | 9.8.2 | example mod wrapper; Loom 1.19.7 builds with 9.8.0. 9.9.4 exists but is untested with Loom 1.19 |
| JDK for Gradle | 25 | Loom 1.19.7 compiles with `jvmTarget = 25`; example mod CI uses 25 |
| Java bytecode | 21 | Minecraft 1.21.11 requirement |
| Rust | 1.100.1 (pinned) | static.rust-lang.org stable channel, 2026-11-27 |
| `jni` crate | 0.22.4 | crates.io max stable |
| JUnit | 6.1.3 | Maven Central latest non-milestone |
| GitHub Actions | checkout v7, setup-java v6, cache v6, upload-artifact v7, gradle/actions v6 | latest major tags on GitHub |

We pin Loom to a release (1.19.7) instead of the template's `1.19-SNAPSHOT` so
builds are reproducible.

## ADR-0004: JNI through the `jni` crate (0.22)

**Status:** Accepted (2026-12-12).

**Alternatives.**
- *Raw `jni-sys`*: fewer dependencies, but every export would need hand-written
  panic catching and unsafe pointer handling.
- *Java Foreign Function & Memory API (Panama)*: lower overhead and no C-style
  symbol names, but it is a **preview** API in Java 21 (final in Java 22). Preview
  features cannot be used in a mod for Java 21 runtimes. Revisit if Frost moves
  to a 26.x Minecraft that requires Java 25 (see ADR-0002).
- *JNA*: convenient but slower per call and an extra runtime dependency.

**Decision.** `jni` 0.22: its `EnvUnowned::with_env` catches panics at every
export, which is the most important safety property for code running inside
the game process. Build-time cost (proc macros) is acceptable.

## ADR-0005: Native packaging, handshake and failover

**Status:** Accepted (2026-12-12).

- The library is bundled in the mod jar at `natives/<os>-<arch>/<file>` and
  extracted to a content-addressed directory under the game dir. Users install
  one jar; Windows DLL locking cannot break updates.
- An ABI version handshake guards against a mismatched library.
- Any load or runtime failure switches to Java fallbacks with identical results.
  The client must always work without the native library.

## ADR-0006: Vulkan is research only

**Status:** Accepted (2026-12-12).

**Challenge.** "Vulkan as a future experimental rendering backend" means
replacing Minecraft's entire OpenGL renderer and shader pipeline. Existing
community attempts show this is a multi-year effort that breaks compatibility
with Sodium, Iris, resource packs with shaders, and many mods. It also conflicts
with "preserve the vanilla experience" and "strong Fabric mod compatibility".

**Decision.** No Vulkan work until the client core, HUD and compatibility
milestones are done. Then a time-boxed research spike with clear success
criteria. Most real-world FPS gains for players come from compatibility with
Sodium-class optimizations and from Frost itself being cheap, not from a new API.

## ADR-0007: In-game verification with Fabric client game tests

**Status:** Accepted (2026-12-12).

Client game tests (`fabric-client-gametest-api-v1`) boot the real client, load a
singleplayer world and assert on Frost's state. CI runs them on Linux under
Xvfb because GitHub's Windows runners have no display. They run twice: native
required, and Java-only, to verify the fallback in-game. Server game tests are
disabled; `eula` stays `false` because accepting the Minecraft EULA is the
owner's decision and client tests with an integrated server do not need it.

## ADR-0008: Fabric API is compile-time only for now

**Status:** Accepted (2026-12-12).

Fabric API is on the classpath (game tests need it, and Milestone 2 key
bindings and HUD events will need it) but `fabric.mod.json` does not yet
declare it as a dependency, because no shipped code uses it. Add
`"fabric-api": "*"` to `depends` in the same change that first uses it.

## ADR-0009: Frost event bus fed by one Fabric callback per event kind

**Status:** Accepted (2026-12-12, Milestone 2).

**Context.** The spec asks to prefer Fabric APIs over custom infrastructure.
Modules must be enabled and disabled at runtime without leaking listeners.

**Decision.** Frost registers each Fabric callback it needs (client tick, HUD
element, lifecycle, client commands) exactly once, and dispatches to modules
through a small `EventBus` in `core.event`. Modules subscribe through their
`ModuleContext`, which unsubscribes automatically.

**Why not use Fabric events directly per module?** Fabric's `Event` has no
unregistration: a disabled module would keep a live callback forever, and a
re-enabled module would register a duplicate. Wrapping each Fabric callback
with an "is enabled" flag works but spreads lifecycle logic over every module.

**Consequences.** One extra array loop per event. `post` does not allocate;
hot events are reused instances. Fabric APIs are still used for everything they
cover (HUD layering, ticks, lifecycle, commands); the bus is only the fan-out.

## ADR-0010: The module system is pure Java; no Rust

**Status:** Accepted (2026-12-12).

Module lifecycle, events, settings, config and the five modules are small,
per-frame, object-heavy and tied to Minecraft state. Per ARCHITECTURE section 4
these are poor Rust candidates: every JNI crossing would cost more than the work
itself and the JIT cannot inline across it. Nothing was measured as slow, so
there is nothing to move. The module system makes **zero** JNI calls.

## ADR-0011: JSON config with Gson, one file per profile

**Status:** Accepted (2026-12-12).

**Decision.** JSON files under `config/frostclient/`, parsed with **Gson, which
Minecraft already ships** (no new dependency in the jar or the build; Loom puts
Minecraft's libraries on the compile and test class paths). One file per
profile plus `frost.json` for the active selection.

**Alternatives.** TOML/YAML would need a new library. A single file for all
profiles would make one corruption lose everything and turn every profile edit
into a rewrite of all profiles. Fabric has no config API.

**Data-safety rules** (see ARCHITECTURE section 6): atomic writes with fsync,
write only on change (debounced 2 s), `.bak` of the last good file, corrupt
files quarantined never deleted, per-value fallback, unknown entries preserved,
`schema` versioning with step migrations, newer-schema files backed up before
overwrite. Schema 1 is the first format, so the migration chain is empty; the
mechanism is tested with test-only steps.

## ADR-0012: Frost-owned keybinds instead of vanilla key mappings

**Status:** Accepted (2026-12-12).

**Context.** Fabric's `KeyBindingHelper` registers vanilla `KeyMapping`s, which
appear in the vanilla Controls screen. But they are stored globally in
`options.txt` (cannot follow Frost profiles), must all be registered at startup,
and Frost would show N extra entries in vanilla's menu.

**Decision.** Module toggle keys are `KeybindSetting`s, persisted per profile.
Raw input is observed by two HEAD mixins (keyboard and mouse) that never cancel
anything, so vanilla and other mods see unchanged input. Toggles fire on press
only, only when no screen is open. Conflicts with Frost binds and with every
registered `KeyMapping` (vanilla and modded) are reported, not prevented: a
shared key does both things, like vanilla's own duplicate bindings.

**Trade-off.** Frost keys do not appear in the vanilla Controls screen; the
Frost UI will show them. Revisit if users expect them there.

## ADR-0013: Mixins only where Fabric API has no hook

**Status:** Accepted (2026-12-12).

| Need | Fabric API? | Solution |
|---|---|---|
| Ticks, HUD layer, lifecycle, commands | yes | Fabric API |
| Every key press (toggle keys) | no raw key event | `KeyboardHandlerMixin`, observe only |
| Every mouse press (CPS) | no in-world click event; polling undercounts | `MouseHandlerMixin`, observe only |
| Gamma above 1.0 (Fullbright) | no | `LightTextureMixin` wraps the gamma read |

**Fullbright alternatives rejected.** Setting the gamma option to e.g. 10:
rejected by its validator and, if forced through an accessor, written to
`options.txt` and reset to default on the next start, destroying the user's
brightness. Applying a fake night vision effect: alters game state and other
mods can see it. The chosen wrapper substitutes the value only while the
lightmap is computed and leaves the option untouched.

Mixin targets were taken from the 1.21.11 Mojang mappings (mappings.dev) and
are verified by the CI game test, which fails if a target does not match
(`defaultRequire: 1`) and presses a key through the real keyboard handler.

**Fair play.** Fullbright is client-side visual only (the same as the vanilla
slider taken further) and off by default. Some competitive servers forbid it;
users must follow server rules. CPS only displays the user's own clicks.
Coordinates hide themselves when the server enables `reducedDebugInfo`.
Nothing automates input or reveals hidden information.

## ADR-0014: Milestone 2 scope and the temporary `/frost` command

**Status:** Accepted (2026-12-12).

**Context.** `ROADMAP.md` (written in Milestone 1) planned "Client shell" as
Milestone 2 (settings screen, design system). The owner's Milestone 2 spec
replaces this with the module system and says not to build the final UI.

**Decision.** Follow the owner's spec. The roadmap is updated: settings screen
and design system move to Milestone 3. Until then, a client-side `/frost`
command is the only control surface (modules, settings, keybinds, profiles,
diagnostics). It is intentionally plain text and will stay as a power-user and
debugging tool after the UI exists.

**Other choices made while implementing the spec:**

- *Module runtime starts on `CLIENT_STARTED`, not in the mod initializer*,
  because the initializer runs inside Minecraft's constructor before options
  and fonts exist.
- *"Floating-point" setting is `double`*, so values round-trip through JSON
  exactly.
- *Enabling a module enables its dependencies* (instead of refusing), because a
  user pressing a toggle key expects it to work. None of the five built-in
  modules has a dependency; CPS and Keystrokes share a `ClickTracker` service
  instead of depending on each other, so turning on Keystrokes does not force
  the CPS counter onto the HUD.
- *Fabric API is now a runtime dependency* (completes ADR-0008): Frost uses its
  lifecycle, HUD and client command APIs and declares `"fabric-api": "*"`.
  Users must install Fabric API alongside Frost.
- *Failure does not change the saved preference*, so a crash caused by a
  transient problem does not silently disable a feature forever.

## ADR-0015: The launcher is a separate Tauri application

**Status:** Accepted (2026-12-12, owner specification for M3A).

**Decision.** `launcher/` is its own app: Tauri 2 with a Rust backend and a React
interface. It is not part of the Gradle build or the `native/` crate.

**Why.** The launcher runs before any game or JVM exists, and has a different release
rhythm. Keeping it apart means a launcher change cannot break the mod.

**Alternatives.** Electron ships a whole browser per app. Native Rust toolkits use less
memory, but styling and accessibility would take far longer. JavaFX needs a JVM.

**Cost.** WebView2 still uses about 130 MB in total (see PROGRESS), of which the
launcher's own process is about 5 MB.

## ADR-0016: Launcher data, safety and network

**Status:** Accepted (2026-12-12).

- **SQLite compiled in**, because instances need unique names and all-or-nothing edits.
  Settings are one row each, so one unreadable value does not lose the rest.
- **Instances are folders with a marker file.** Delete checks the marker and uses the
  Recycle Bin, so a wrong path in the database cannot erase someone's files.
- **The version list is bundled and dated** (Mojang, Fabric, Quilt, Forge and NeoForge,
  2026-12-12, refreshed with `npm run catalog`). The launcher makes no network requests
  in M3A. Cost: it ages until a later milestone fetches it.
- **Frost modules are offered only for Fabric on 1.21.11**, the one combination that was
  ever tested.

## ADR-0017: Launcher dependencies and look

**Status:** Accepted (2026-12-12). Versions were looked up on npm and crates.io that day
and are pinned in `package-lock.json` and `Cargo.lock`.

- Frontend: React 19.3.1, TypeScript 7.0.2, Vite 8.4.2, Motion 15.0.2, lucide-react
  1.91.0, Vitest 5.1.2, and playwright-core 1.66.0 for tests only. Fonts (Chakra Petch,
  IBM Plex Sans) are bundled. No router, state or component library: each would replace
  fewer than 100 lines.
- Backend: Tauri 2.13.0 with its dialog, window-state, single-instance and log plugins,
  rusqlite 0.44, sysinfo 0.40.5, `trash` 5.4.0, `windows` 0.101 (graphics card names).
- The "FROST CLIENT" wordmark and the app icon are **temporary**, until the owner
  supplies branding. The home picture is drawn by our own code; no Minecraft assets.

## ADR-0018: Official logo and instance banners

**Status:** Accepted (2026-12-12). Replaces the "temporary" branding of ADR-0017.

- **Logo.** The owner supplied the official logo. The original is kept unchanged in
  `assets/brand/frost-client-logo.png`. The launcher draws it from outlines measured in that
  picture (`launcher/src/art/logo.json`), because the picture has an opaque, slightly grainy
  background and blurs when small. Compared pixel by pixel at the original size, 20 of about
  128,000 pixels differ by more than half. Do not restyle it: change the outlines only if
  the owner changes the logo, then run `node scripts/make-icon.mjs` for the app icon.
- **Accent colour** moved from `#8fd8f2` to `#8ccbf0`, a lighter tone of the logo's blue.
- **Banners are code, not image files.** Ten original scenes are painted at run time
  (`launcher/src/art/scene.ts`) at exactly the size shown, so pixels stay square at every
  window size. Alternative: PNG files, which need one file per size and scene, or scale
  badly. No Minecraft assets are involved.
- **An instance stores `scene:number`** (schema 2, column `banner`). The number grows the
  landscape, so two instances with the same scene still differ. New instances get a scene
  the others use least. Older instances and copies have NULL and derive a banner from their
  id, which is stable. The backend checks only the shape of the text; the list of scenes is
  in `launcher/src/lib/banner.ts`, and an unknown scene falls back to the id.
- **Scene names are persisted.** Adding a scene at the end of the list changes the derived
  banner of instances that never chose one; renaming one loses the choice.

## ADR-0019: Minecraft installation engine

**Status:** Accepted (2026-12-12). Replaces the "no network requests" part of ADR-0016.

- **Official servers only**, HTTPS only, from a fixed list in `install/net.rs`: Mojang's
  six hosts and Fabric's meta and Maven servers. The list applies to every address found in
  a downloaded file and after every redirect. Nothing goes through a Frost server.
- **Verification.** Mojang publishes SHA-1, so that is what its files are checked with.
  Fabric's files and everything Frost places (the Frost mod, Fabric API) use SHA-256. SHA-1
  is not collision resistant; HTTPS to Mojang is the real protection there.
- **One task at a time, 16 files at once inside it.** Two installations would write the same
  shared files. Downloads go to `.part` files named after the hash, resume with HTTP ranges,
  and get their real name only after the hash matched.
- **Shared library, separate instances.** Game, libraries, assets and Java are stored once in
  `library/` beside `instances/`, because they never change and are about 0.5 GB per version.
  Mods, worlds, config and unpacked native libraries stay in the instance. The library is found
  from the instance's own folder, so changing the folder for new instances breaks nothing.
  Cost: deleting an instance does not free library space (KNOWN_ISSUES).
- **A recipe per instance** (schema 3, `install_recipe`): exact versions, addresses and
  hashes. The full file list is rebuilt from it, so a check works offline and a repair gets the
  same versions. "Installing" is never stored: before work starts, the state becomes "failed,
  the launcher was closed", which is the truth if the process dies.
- **The Frost mod is compiled into the launcher** (`npm run frost:stage`) with its SHA-256.
  Alternative: download it from GitHub releases, which needs a release channel and signing that
  do not exist. The mod already contains and unpacks its native library, so the launcher places
  no separate DLL.
- **Frost modules only on tested versions:** Minecraft 1.21.11 with Fabric Loader 0.20.1 and
  Fabric API 0.141.7+1.21.11 (hash pinned). Extend `VERIFIED_LOADERS` only after running the
  in-game tests with that version.
- **No Mojang asset or code is in this repository.** Tests use a made-up game on a local server.

## ADR-0020: Where Java comes from

**Status:** Accepted (2026-12-12).

- Order: the Java chosen for the instance (refused if it cannot run this Minecraft), the
  default one if it is exactly right, any exact match on this PC, then **Mojang's own runtime
  list**, the same files the official launcher uses, kept in the Frost library.
- **Java 8 is not downloaded.** Mojang's `jre-legacy` is Oracle Java 8u51 under Oracle's
  commercial licence, which Frost has no right to pass on. The others are OpenJDK builds.
  Minecraft 1.16.5 and older therefore install, and say that Java 8 is needed if none is found.
  Alternative for later: Eclipse Temurin 8 from Adoptium, one more server and format to trust.

## ADR-0021: Dependencies of the installation engine

**Status:** Accepted (2026-12-12). Versions looked up on crates.io that day.

- `reqwest` 0.13.5 with `native-tls` (Windows' own TLS and certificates) and `system-proxy`,
  without its default features. The standard library has no HTTPS.
- `tokio` 1.54.2 and `tokio-util` 0.7.20 (cancellation). reqwest needs tokio anyway. Each task
  has its own runtime on its own thread, so the window never waits for a download.
- `sha1` 0.11.0 and `sha2` 0.11.3 (RustCrypto).
- `zip` 9.9.0 with only `deflate`, for the native libraries of older versions.

## ADR-0022: Offline mode until Microsoft sign-in exists

**Status:** Accepted (2026-12-12, owner's request: "currently microsoft azure is unavailable.
Till then, make it offline"). Temporary. Lifts the "no launching before sign-in" of M3B.

- The user chooses a **player name** (3 to 16 letters, digits, underscores). The id is the one
  Minecraft itself gives offline players: `UUID.nameUUIDFromBytes("OfflinePlayer:" + name)`.
  The name is a normal setting. A settings reset keeps it, because another name is another player.
- The game gets the token `0`. Nothing is stored that could sign anybody in, and no server is
  asked anything. **Nothing works around an account check:** servers in online mode and Realms
  refuse the player. No skin or authentication replacement will be added.
- The interface says so before the first game, in the account panel and on the Play button.
- **Concern, for the owner.** Frost cannot check that the user owns Minecraft. The dialog says
  that they must, but a public launcher that starts the full game for anybody conflicts with
  Minecraft's EULA and would put Frost next to launchers Mojang acts against. Recommendation:
  use this mode for development and private testing only. **Before any public release**, require
  one successful Microsoft sign-in with a licence check and keep offline play for accounts that
  passed it, like Prism Launcher does. See the open questions.

Alternatives: wait for the Azure registration (nothing could be tested until then), or
Minecraft's demo mode (`--demo`, five days in one world, no use for testing mods).

## ADR-0023: Starting and watching the game

**Status:** Accepted (2026-12-12). Code: `launcher/src-tauri/src/launch/`.

- **The command line comes from the official version file** and, for Fabric, from Fabric's
  profile, which the recipe now stores (`entrypoint`). Instances installed before this have
  none and use Fabric's fixed main class. Arguments that depend on features Frost does not offer
  (demo, window size, quick play) are left out.
- **Before each start** every file is looked up by name and size, and the version file by its
  hash, because it decides what is run. Something missing sets "repair required" instead of
  starting a broken game. Full hashes stay in "Check files": they would delay every start.
- **Mojang's log configuration is always used.** It protects old versions from the Log4j hole
  (CVE-2021-44228). It prints XML, which `output.rs` turns back into lines. The launcher keeps
  the last 5,000 lines in memory. The window asks for new ones while the log is open, so a noisy
  game never floods it.
- **Stop closes the game's window**, so worlds are saved. Ending the process is offered after ten
  seconds, or happens at once if there is no window yet.
- **A crash** is a non-zero exit code or a new crash report, unless the user pressed Stop. The
  reason comes from a short list of known problems, then from the report.
- **java.exe instead of javaw.exe**, without a console window. javaw shows a failed start in a
  message box and stays open, so the launcher saw a running game with a window (found in testing).
- **The game is independent of the launcher.** Closing the launcher does not close it.
- **Java arguments of the user** are split like in a shell. Those that replace the program, the
  classpath or the memory setting, or run other programs (`-XX:OnError`), are refused: the
  launcher's window is not trusted to start programs.
- `JAVA_TOOL_OPTIONS` and similar variables are removed for the game, so an instance behaves the
  same on every PC.
- **New dependency:** `md-5` 0.11.0 (RustCrypto, looked up on crates.io 2026-12-12), from the same
  family as `sha1` and `sha2`, for the offline id. `windows` got one more feature for finding
  and closing the game's window.

## ADR-0024: How Frost Core measures

**Status:** Accepted (2026-12-13, owner specification for M3C). Code: `core.perf`,
`nativebridge`, `native/src`. Definitions: PERFORMANCE.md.

- **Time per frame is taken at the end of `Minecraft.runTick`** with a mixin, where vanilla
  measures its own graph. Alternatives: Fabric's HUD or world render events run in the middle of a
  frame and not in every frame; the buffer swap is one step earlier, before the frame limiter.
- **The render thread only writes a number into a ring buffer.** One background thread drains it
  once per second. Frames are dropped and counted if it ever falls behind.
- **The background thread is a Java thread, not a Rust one.** A native thread would need its own
  start, stop and JVM attachment, could not be seen in Java's tools, and the library cannot be
  unloaded. Rust is called from the Java thread and gets the same parallelism.
- **Measuring runs only while something uses it.** Otherwise Frost would cost every player
  something for numbers nobody sees.
- **Native state behind handles, not pointers.** Checking a number costs nothing at two calls per
  second, and it removes a whole class of crashes and all `unsafe` from the analytics.
- **The statistics are exact** (a sorted window), not estimated from a histogram. The window is
  limited to 60 s and 65,536 frames, 1 MB including the copy that is sorted.
- **1% low is the mean of the slowest 1% of frames**, given as FPS. Other programs use the 99th
  percentile instead, which is available too. Values that need more frames than there are stay
  empty.

## ADR-0025: Java or Rust for each part of Frost Core

**Status:** Accepted (2026-12-13). Based on the benchmark in PERFORMANCE.md (Java 21, i5-7400).

| Work | Decision | Measured |
|---|---|---|
| Recording a frame | **Java** | 29 ns with reading the clock. One native call per frame would be 238 ns. |
| Handing over a batch | Rust | 985 ns against 1457 ns for 120 frames. Single frames: Java 20 times faster. |
| Statistics | Rust | 0.06 ms against 0.20 ms for a minute at 60 FPS, 3 times faster at all sizes. Sorting is nearly all of it. |
| CPU and memory counters | Rust | 0.01 ms, and the only one with the working set. Java needed 50 ms of CPU time on the test PC and gave no system load, see below. |
| Thread, scheduling, history | **Java** | Not measured: no computation worth moving. |

**What this does not mean.** The statistics run once per second in the background. Rust saves about
0.14 ms of CPU time per second at 60 FPS and 3 ms at 1000 FPS. Nobody can notice that: it does not make the
game faster. Java alone would be good enough for the statistics, and it stays as a full
replacement. The telemetry is the part where native code brings something Java cannot.

**The JVM's system CPU load** comes from Windows' performance counter database. On the test PC that
database is damaged (Minecraft's own library logs errors about it too). The JVM then returns -1 and
uses 50 ms of CPU time for every try. How long it takes on a healthy PC was not measured. The
native path does not use that database. The Java fallback stops asking after three failures.

## ADR-0026: Dependencies of Frost Core

**Status:** Accepted (2026-12-13). Looked up on crates.io and Maven Central on 2026-12-12.

- **`windows-sys` 0.61.2** for the declarations of five Windows functions. Writing them by hand
  risks a wrong structure, which is memory corruption. It was already in the dependency tree of
  `jni`; 0.101.0 exists, but would add a second copy. Alternative: `sysinfo`, which the launcher
  uses, does much more than needed and reads all processes.
- **JMH 1.37** for benchmarks only, in its own source set. Simple loops around `nanoTime` give
  wrong results for code of this size. It is not in the jar and not part of `build`.

## ADR-0027: How Frost's performance is validated (M3C.1)

**Status:** Accepted (2026-12-13, owner request for M3C.1). Code: `tools/perf`. Method and
results: PERFORMANCE.md sections 5 and 6.

- **One tool, extended, not a second one.** `tools/perf/run.mjs` already measured vanilla, Fabric
  and Frost from outside the game with the same agent. M3C.1 adds setups to it instead of writing a
  new harness. Setups and the questions asked of them live in `setups.mjs`, so the runner and the
  report cannot disagree. Alternative: `runFrostPerf` (`FrostPerfProbe`) measures inside the
  game test, which cannot run vanilla or a game without Fabric's test code; it stays as a quick
  developer check.
- **Modules are switched on through the profile file** (`config/frostclient/profiles/default.json`)
  that every setup writes with all modules named. That is the path a player uses; no test-only
  switch was added to the mod.
- **Rust against Java is the real fallback** (`-Dfrost.native.disable=true`), not the
  `frost.perf.engine` switch of M3C: a player without the DLL gets exactly that path. Both run with
  every module on and the monitor running, because modules alone never call native code.
- **The unit is a launch; comparisons are paired within a round**, with a Student's t interval.
  Rounds run every setup once in a seeded random order. New: the paired t test's p-value and
  **Holm's correction over every test of a report**. With 11 setups, 12 questions, 3 scenes and 15
  metrics, about 27 of 540 tests would be "significant" at 95% by chance alone. A finding is stated
  as confirmed only when it survives Holm; otherwise it is reported as a lead. Applied to the M3C
  data (re-read with the new report), none of the 11 differences marked at 95% survive, including
  Fabric's CPU cost in the sky scene (p = 0.003, Holm needs about 0.0003 there).
- **A turning scene** ("pan": 18° per second, driven by the clock, not by frames) so that stutter
  frequency measures something closer to play; a still camera produces only a few per minute.
- **Process memory is read once per launch after the last scene** (PowerShell on Windows, `/proc`
  on Linux, `ps` on macOS), so reading it cannot disturb a frame. The heap is sampled once per
  second during each scene by the agent.
- **The PC is described by `hardware.mjs`** in every `run.json` (CPU, GPU and driver, memory
  modules, operating system, power plan), so results from contributors can be told apart. No
  results from different PCs are pooled.
- **Not done:** GPU time per frame (needs vendor libraries or GL timer queries inside the game) and
  CI runs (no GPU, hours per run). Both are in KNOWN_ISSUES.

## ADR-0028: Cut Frost's render-thread allocation inside the vanilla GUI path (M3D)

**Status:** accepted, 2026-12-14. Measurements: PERFORMANCE section 7.

**Context.** M3C.1 found that all five modules together added 38.33 KiB of render-thread
allocation per frame in the sky scene, plus 0.084 ms median frame time and 5.3 more GCs a
minute. Frost's own module code already rebuilt strings only on change. A Java Flight Recorder
recording (`frost-all-jfr`, read with `tools/perf/JfrAlloc.java`) showed where the bytes came
from: 92% under `GuiGraphicsCanvas.text`, and two thirds of everything under a Frost frame inside
`Language.getVisualOrder`, which `GuiGraphics.drawString(Font, String, ...)` runs on every call
(ICU `Bidi`, Arabic shaping, a `StringBuilder`, lists). About 20% was the glyph preparation of
`GuiTextRenderState`, 5% `fill`'s render state, 3% `Font.width`.

**Decision.**
- `GuiGraphicsCanvas` keeps the `FormattedCharSequence` of each string in a `TextLayoutCache`
  (core, unit tested, LRU of 64, cleared when `Language.getInstance()` changes) and calls the
  `drawString(Font, FormattedCharSequence, ...)` overload. The sequence is the one vanilla would
  have computed for the same language, so the output is unchanged.
- `HudModule.drawLabel` measures its text once instead of twice.
- `HudAllocationTest` fails if a steady HUD frame of Frost's four HUD modules allocates.

**Not done, and why.**
- *Caching widths:* `Font.width` allocates a little (3%), but the width depends on the font,
  which a resource reload changes without a signal Frost already has. Needs a reload listener;
  small gain.
- *Glyph preparation and render states* (about a quarter of the original): they are created by
  `GuiGraphics` for every element in every frame. Avoiding them means drawing the HUD into a
  texture and redrawing it only on change. That is the next step if the remaining cost matters,
  but it replaces how the HUD reaches the screen (GUI scale, Sodium/Iris compatibility, shadows),
  so it needs its own milestone and measurement.
- *Rust:* nothing in a HUD frame calls native code. The native core is used once a second on
  the monitor's thread (ADR-0024). Moving text work to Rust would add JNI crossings per frame
  for work Java and Minecraft already do; rejected.

**Alternatives.** Keep a `Component` per string (vanilla components remember their visual order
per language too, but the canvas would still need a string-to-component map, so nothing is
gained); a
`WeakHashMap` keyed by string identity (allocates on lookup, unbounded under churn); per-module
caching of sequences (puts Minecraft types into `core`, breaking the source-set rule).

## ADR-0029: Particle collision shortcut tried and removed (M3E)

**Status:** rejected after measurement, 2026-12-14. Design: `docs/specifications/M3E-PERFORMANCE-INVESTIGATION.md`.
Measurements: PERFORMANCE section 8. The code is in commit `feee129` of this branch, removed in
the next commit.

**Context.** The owner asked for a real improvement to Minecraft's own performance, supported by
profiling, low in risk and not already done by Sodium, Lithium, FerriteCore or ImmediatelyFast.
Flight Recorder profiles of four workloads (dense forest, 400 entities, 289 campfires, flying at
20 blocks/s; render distance 12 and 20), with Fabric alone and with those four mods, put block
collision of particles first in vanilla's render-thread Java time wherever many particles exist
(53 to 76%), much of it reading air (`ZeroBitStorage.get`). The other large costs are covered by
Sodium (entity vertex writing, section bookkeeping) or would change what is drawn.

**What was tried.** A module `particle_physics` (off by default) whose mixin wrapped the
`collideBoundingBox` call in `Particle.move` and returned the movement unchanged when every chunk
section the search could read held only air. Exact: a game test compared 20,000 random moves with
vanilla, all identical (17,564 answered by the shortcut in that test's open world).

**Why it was removed.**
- Benchmark (30 launches in the particle world, 30 in the entity/flying world, 5 rounds): no
  frame-time, FPS, 1% low or stutter difference passed Holm, with Fabric or with the optimised
  mods. Particle scene, Fabric: +0.08 FPS [−0.17, +0.33]; optimised: −0.13 FPS [−0.46, +0.20].
- A profile with the module on showed why: `BlockCollisions` still took 39 to 58% of render-thread
  Java samples, and the check itself another 8%. Smoke stays near the ground it rises from, so the
  swept box almost always touches at least one section with blocks (platform, trees, the glass
  under the player); the reads of air happen in the air sections of those same searches. The
  section-level test was too coarse. Skipping air sections *inside* the search is what Lithium's
  `ChunkAwareBlockCollisionSweeper` already does, which is why `Particle.move` costs about half as
  much with Lithium.
- Keeping an option that costs time when on and gains nothing would be dead weight.

**What remains, for the owner to decide.**
- *Light per particle per frame* (`LevelRenderer.getLightColor`, 32% of render-thread Java time
  with Sodium in the smoke scene, not covered by any of the four mods). Caching it per tick can
  show a light change up to one tick (50 ms) late: a visible-output change, however small.
- The largest measured gain on this PC is the established mods themselves: Sodium, Lithium,
  FerriteCore and ImmediatelyFast together gave +30 to +43 FPS (★) in every steady scene.
  Supporting them well (compatibility, the launcher) is worth more than re-implementing them.

**Alternatives considered for the shortcut.** Per-block-cell air test (keeps the dominant reads);
overwriting `Entity.collideBoundingBox` for all callers (conflicts with Lithium); Rust (one JNI
crossing per particle costs more than the work).

## ADR-0030: Frost Native is a research track, not a replacement for Frost Classic

**Status:** Proposed (2026-12-15), for the owner. Does not supersede ADR-0001.
Study: `docs/native/FEASIBILITY.md`, `MOD_COMPATIBILITY.md`, `ARCHITECTURE.md`, `ROADMAP.md`.

**Context.** The owner asked for a feasibility study of "Frost Native": a Rust engine compatible
with Minecraft Java Edition servers, rendering with wgpu, with Java mods supported through an
interoperability layer, and a launcher that serves both it and Frost Classic.

**Challenge.** This is the approach ADR-0001 abandoned (NEXORA). Two findings matter most:
(1) Java mods (Fabric, Quilt, Forge, NeoForge) link against Minecraft's own classes and patch
their bytecode with Mixins; without those classes nothing can load them, so the only working
"interop layer" is the real game, which is Frost Classic. (2) Mojang is moving the real game to
a Vulkan backend (experimental in 26.2), and Frost's own M3E measurement found the largest gain
on the reference PC in Sodium, Lithium, FerriteCore and ImmediatelyFast (+30 to +43 FPS), which
a native engine would lose.

**Proposal.**
- Frost Classic stays the product; its roadmap keeps priority.
- Frost Native is a time-boxed research track in a separate `engine/` workspace, pinned to one
  Minecraft version, with its own WebAssembly mod API and no claim of Java mod compatibility.
- First deliverable is a proof of concept (join a local offline-mode vanilla server, draw its
  chunks with wgpu), then a measured go/no-go gate against Frost Classic and Mojang's Vulkan
  backend on the same PC.
- No Mojang code, assets or generated data in the repository or binaries; everything is read
  from the user's own installation at run time.

**Alternatives.** Full engine with a re-implemented `net.minecraft` shim for mods (recreates
Minecraft's internals, legal and JNI-cost problems); a Rust backend inside the real game
(wgpu-mc/Electrum approach, keeps mods, recommended for evaluation under ADR-0006); do nothing.

**Consequences if accepted.** A second client to maintain at 4 to 12 engineer-weeks per Minecraft
release (estimate, not measured); launcher gains an engine field per instance.

## ADR-0031: Rust-first native client, with Java as a guest for mods

**Status:** Direction accepted by the owner (2026-12-24). The points marked *proposed* wait for the
owner. Supersedes ADR-0030. ADR-0001 stays in force for Frost Classic only.
Evidence: `docs/native/FEASIBILITY_REPORT.md`.

**Context.** The owner changed Frost's direction: the primary client is to be a Rust engine compatible
with Minecraft Java Edition, and Java is to serve existing mods only. Milestone N0 tested the
foundations without building the engine.

**Decision.**
- Rust owns process, loop, client state and frames. The JVM is embedded, optional and called at fixed
  points in coarse batches or through shared memory.
- The code lives in `engine/`, apart from Frost Classic, which stays complete and working.
- No look-alike `net.minecraft` classes. Existing mods, if supported, get Minecraft's own classes from
  the user's installation, with Rust's state mirrored into them. This is experimental.
- One mod loader per instance. Fabric first; no other adapter until Fabric mods work.
- New dependency: `jni` 0.22.5 with its `invocation` feature, only in `engine/bridge`.

**Correction to ADR-0030.** It said Java mods cannot work outside the running game. N0 loaded
Minecraft's classes and 54 mod modules in a Rust process without the game running. Playing with them
is still unproven.

**Proposed.**
1. Evaluate Horizon (LGPL-3.0, already plays 26.4.1) before writing an engine from zero.
2. In singleplayer, an ordinary Java server in its own process owns the world.
3. Target the newest Minecraft 26.x for the native client (ADR-0002 stays open for Classic).
4. Stop the native engine if N2 is not faster than current Minecraft on the reference PC.

**Alternatives.** Translate Java mods automatically (not possible: they patch Minecraft's bytecode); a
JVM in a second process (safer, slower calls; kept possible); a Rust renderer inside the real game
(keeps all mods, but Java stays in control, against the owner's direction).

**Consequences.** Two clients to maintain. No performance gain is shown yet. Legal review is needed
before a release that loads Minecraft's classes.

## ADR-0032: Horizon is a reference, not Frost's engine

**Status:** Accepted by the owner (2026-12-25). ADR-0033 replaces condition 2. Answers point 1 of ADR-0031.
Evidence: `docs/native/HORIZON_EVALUATION.md` and the three documents it names.

**Context.** ADR-0031 proposed to evaluate Horizon, an LGPL Rust client for Minecraft 26.4.1, before writing an
engine. We built it, played it, measured it against vanilla, Sodium and a full mod stack on the reference PC and
connected Frost Bridge to its world.

**Proposed decision: option C, an independent Frost Engine.** Horizon is used as a benchmark beside vanilla and
Sodium. None of its code enters Frost.

**Why.**
- Frost writes behaviour only from public documentation and observation (AGENTS.md 5b). We could not hold the code of another
  project to that rule.
- Its mod interface copies world data, is tied to one exact build and does not let Frost Core own the state. A fork
  would have to follow more than 200 commits a day in about 1.8 million lines.

**What speaks against it.** Horizon was the fastest client we measured (118.5 FPS and 51.7 at the 1% low; Sodium 93.2 and
17.1) and already plays. C costs far more, and its performance is unproven.

**Conditions.**
1. The first goal is small: join a server, draw its world, fly (N1). No attempt to copy the whole game.
2. N2 must beat Java with Sodium on the reference PC, the 1% low above all. If not, the native engine stops.
3. Frost Classic stays the product until then.
4. Legal questions are answered before a public native release.

**Alternatives.** A, Horizon as a dependency: cheapest and fastest today, but it does not meet our rule for code and brings an
unstable interface. B, a Frost fork: more control, but Frost becomes the publisher of that code and must maintain it.
Look at B again if that rule could be met.

**Consequences.** Months without a playable native client. No new dependency.

## ADR-0033: How the native client is built

**Status:** Accepted (2026-12-25). The owner approved an independent engine, continuous work without approval of each
milestone, and left technical decisions to the agents. The owner still decides credentials, money, legal questions,
irreversible steps, scope and merges into `main`.

**Decisions.**
1. **Minecraft 26.4.1 only**, protocol 779, until the client is stable. Our benchmarks of vanilla, Sodium and Horizon use
   it, its classes have readable names, and the test server is here. Mods for Frost Classic's 1.21.11 will not run.
2. **Own protocol code** (`engine/net`). Azalea 0.17.0+mc26.4 (MIT) does not build on stable Rust: E0554 on 1.100.1, and
   with unstable features allowed it needs the new trait solver. It would also bring about 250 packages. We need some 60
   packets and skip the rest by their length. Azalea's field order served as a reference for the wire format, together with
   the packet report of Minecraft's own data generator; each packet is checked against a running vanilla server.
   Pumpkin and Pomme are GPL and were not used. Valence stops at 1.20.
3. **Frost Prepare** (`engine/prepare/FrostPrepare.java`). Collision boxes, light values and entity models exist only in
   Minecraft's classes. A small Java program asks the player's own installation once, in 16 seconds, and writes local JSON.
   Textures, models and sounds are read from the player's own files. Nothing of this may be committed or shipped.
   Java is not needed while playing. Rejected: shipping such a table (Minecraft's data), or typing it in by hand.
4. **A performance miss leads to work, not to the end of the project** (owner). This replaces ADR-0032's condition 2.

**Dependencies** (crates.io, 2026-12-25): `flate2` 1.1.11 (protocol and region compression), `serde_json` 1.0.157 (Minecraft's
files are JSON). Licences: `docs/native/THIRD_PARTY.md`.

**Consequences.** A new Minecraft version means new layouts by hand. 26.4 alone changed login options, movement and
biomes, so several versions at once must wait.

## ADR-0034: How the world is drawn

**Status:** Accepted (2026-12-25).

**Decisions.**
- **wgpu 31.0.1** (Vulkan, Direct3D 12 as fallback) and **winit 0.30.13**. Writing against Vulkan directly would save some
  overhead but take months. Look at it again if a measurement shows that wgpu limits us. Also new: `glam` 0.34.4, `bytemuck` 1.25.2,
  `png` 0.18.1, `zip` 9.10.1, `pollster` 1.0.3 (all crates.io, 2026-12-25).
- **Textures are layers of an array**, not parts of an atlas, so mipmaps never mix neighbours. Layers have 32x32 texels, because
  some of Minecraft's have; the usual 16x16 ones are doubled and look the same.
- **16 bytes per vertex**, built on worker threads. Sections share large buffers and are drawn with indirect draws.
  Quads are grouped by the side they face; groups turned away from the camera are skipped.
- **Colours are multiplied as stored (no sRGB conversion)**, as Minecraft does, because the picture has to match.
- **Sky, fog and daylight come from the server's own data** (dimension, biome, timeline), so data packs work.

**Consequences.** The array holds at most 2,048 textures on common cards. Minecraft has 1,355; large mods will need a second one.

## ADR-0035: Sound, letters and Frost's own interface in the native client

**Status:** Accepted (2026-12-25).

**Decisions.**
- **kira 0.12.6** for sound, on its own thread that gets one message for each tick. rodio 0.23.0 has no fades or changes of
  volume in time, oddio is not maintained. It brings symphonia, which is MPL-2.0: free to use unchanged, listed in `THIRD_PARTY.md`.
- **Frost's pages and HUD panels use the launcher's look**: its colours, its landscape, Chakra Petch and IBM Plex Sans, drawn with
  **ab_glyph 0.2.33** at the real pixel size. Chat, inventory and hotbar keep Minecraft's letters and pictures, because they are part of
  the game. An interface library (egui, iced) was rejected: it would bring its own renderer and look for eight pages.
- **Pages are drawn anew each frame and note what can be clicked**, so that the layout is written down once.
- **A module is an entry in one table** (`modules.rs`) with its options. Pages, files and checks follow from the table. The code that
  a module changes asks whether it is on. There is no plug-in interface yet; the SDK will need one.
- **Modules only change what the player sees or how the own keys work.** Nothing tells the server what Minecraft would not.
- **arboard 3.7.0** for the clipboard, **windows-sys 0.61.2** for local time, memory and processor use.

All versions: crates.io, 2026-12-25.

## ADR-0036: Worlds on this computer run on Minecraft's own server

**Status:** Accepted (2026-12-25). Carries out section 5 of `docs/native/NATIVE_ARCHITECTURE.md`.

**Decisions.**
- **Frost starts the server that is inside the user's own client jar** (`net.minecraft.server.Main`) as a process of its own and joins it
  on 127.0.0.1. Nothing is downloaded or shipped. A server in Rust was rejected again: it is a project of its own.
- **`engine/solo/FrostServer.java` starts it**, a source file that Java runs directly, so there is no jar to build. It ends the server, which saves,
  as soon as its input ends. So a crash of Frost loses nothing.
- **The part of the start that does not depend on the world runs while the player looks at the list.** One run each on the reference PC, from
  the click to standing in the world: 15.5 s without it, 6.8 s with it. A Java class archive (AOT cache) was tried: 13.1 s instead of 17.5 s
  for the server's start, but making it took 3.5 minutes and it depends on the exact files. Not used.
- **Only this player can come in**: loopback address, whitelist. Frost writes the whitelist and the operators itself. The server's commands
  `whitelist add` and `op` ask Mojang for the name and get the id of an account, which is not the id of a player without one.
- **Worlds are in Frost's folder, not in `.minecraft/saves`**, because opening a world can change it so that an older Minecraft cannot read it.
  A removed world goes to the recycle bin.
- **The player accepts Minecraft's EULA on a page** before the first world. Frost never does it for them.
- A pause is the server's `tick freeze`, and Frost holds the player still.

**Consequences.** A Java process with up to 2 GB of heap runs next to Frost while a world is open or the list of worlds was opened.

## ADR-0037: Fabric mods run on the server of own worlds first

**Status:** Accepted (2026-12-25).

**Context.** A Fabric mod changes Minecraft's own classes. On the server of an own world those classes are really there, in the client that
Frost draws they are not. So most mods for rules, commands and speed of the world can run unchanged, and mods for Minecraft's picture cannot.

**Decisions.**
- **Fabric Loader itself starts the server** when a mod is on. `FrostServer.java` calls its `Knot.init`, so the early start of ADR-0036 also works
  with mods. Without mods nothing of Fabric is loaded.
- **Mods are given with `fabric.addMods`**, so a mod is switched off in Frost's list and its file stays untouched.
- **Mods that say `environment: client` cannot be switched on**, and the page says why.
- **Frost joins when the server answers a command**, not at its line "Done". Fabric API turns players away until the server has started.
- **zip 9.10.1**, already used by `frost-assets`, now also reads the names of mods.

**Consequences.** Frost has to be told where Fabric Loader is (`--fabric`). A mod with new blocks or items needs facts and pictures that Frost
does not have yet. Mods on the client side stay the task of Frost Bridge.

## ADR-0038: Blocks and items of mods are read by running the mods once

**Status:** Accepted (2026-12-25).

**Context.** Frost knows blocks and items from files that `FrostPrepare.java` writes from the player's Minecraft. A mod registers its own in
Java code, so nothing but running that code tells what they are. Their pictures and models are ordinary files in the mod's jar.

**Decisions.**
- **`FrostPrepare` runs under Fabric Loader with the player's mods**, once for each set of mods, at the same time as the first start of the
  server. The result is kept in `prepared/<hash of the set>`, the last four sets. No code of a mod runs inside Frost for this.
- **Frost changes its blocks and items between worlds**, without a new start: `Contents` is loaded anew and the renderer takes new textures.
  Servers of others always get Minecraft's own set.
- **The numbers are compared, not translated.** Fabric API sends the server's numbers of all blocks and items (`fabric:registry/sync`). Frost
  answers only servers that announce this, so a server without mods sees no difference. If a number means something else, Frost leaves and
  names the mod's things, because a wrong block would be worse.
- **`Pack` reads several jars** and the jars inside them. Names of mods keep their namespace, names of Minecraft's things have none.
- **A world remembers which mods had blocks or items in it** (`frost.json`), and Frost asks before it opens the world without them.

**Alternatives.** Reading the server's registry only at joining: the packet has names and numbers, but no shapes, hardness or light.
Running the mods in a JVM inside Frost: needed for Frost Bridge, but then every world with mods would need that JVM in the client.

**Consequences.** The first opening with new mods takes longer. Block states have 16 bits, so all mods together can add about 27,000.
How a block looks that a mod draws with its own Java code is not in the files; that is a task of Frost Bridge.

## ADR-0039: Mods for the client run in Minecraft's own client, hidden next to Frost

**Status:** Accepted (2026-12-25). Replaces the embedded JVM of `docs/native/FROST_BRIDGE_SPEC.md`, section 7, for published mods. The façade
route for mods written for Frost stays as it is.

**Context.** The directive asks for an embedded JVM. A published client mod needs Minecraft's classes to be alive: its events and Mixins only fire
when Minecraft's own methods run. The plan for that was a mirror of the world filled from Rust and a call from Rust for each hook, which is
open-ended. But Minecraft's client keeps such a copy by itself when it hears what the server says.

**Decisions.**
- **A second process, not a JVM inside Frost.** A crash, `System.exit` or full memory of a mod does not end Frost, the set of mods can change without
  a new start, and nothing of Minecraft's needs changes for a missing window or main thread.
- **The guest hears the server's packets** (`net/src/relay.rs`) through a connection on this computer. It may come late and catches up. Only commands
  and the packets of mods go from it to the server; Frost alone plays.
- **It never shows a window and draws no world.** Mixins in `engine/guest` leave out the world and Minecraft's own HUD parts, each at its innermost
  method, because Fabric API lets mods draw around them. What is left is what mods draw. Its changed rows are sent to Frost and laid over the picture.
- **Keys go to both, a page of a mod gets all input.** Minecraft's own pages never open there.
- **Mods that change how Minecraft draws the world cannot be switched on** (a list of ids in `java_mods.rs`), because they would do nothing.
- **It starts only if a mod that is on has something for the client.** Its source is compiled on the player's computer against the player's Minecraft.

**Alternatives.** The embedded JVM with a mirror: less memory, but every hook of every mod is work for us. Recording draw commands instead of
pixels: sharper control, but tied to Minecraft's internal classes, and mods that draw with their own shaders would be lost.

**Consequences.** More than a gigabyte of memory and some processor time while such mods are on (`PROGRESS.md`). What mods show is some ticks
late. What mods draw in the world, and their sounds, are not there. No Java Mixin changes what Frost's engine does.

## ADR-0040: Resource packs in Frost Native, and ureq for downloads

**Status:** Accepted (2026-12-25).

**Decisions.**
- **One stack of files** (`assets/src/pack.rs`): Minecraft, mods, the player's packs, the server's packs. Everything reads through it, so nothing else knows about packs.
- **Everything is loaded anew when the stack changes**, about a second. Loading only what changed would need a list of who uses which file.
- **All blocks share one size of layer**, the finest of the packs, at most 128 pixels: about 100 MB. Packs with 256 or more look like 128.
- **A picture keeps the size that Minecraft gave it** (`Rect::zoom`), so finer interface pictures need no change where they are drawn.
- **Server packs are asked for once for each server**, only over http and https, at most 250 MB as in Minecraft, checked against the server's SHA-1. Frost sends no name,
  account or version with the download, unlike Minecraft.
- **ureq 3.6.0** (crates.io, looked up 2026-12-25) with native-tls and Windows' certificates, and **sha1 0.11.0**. The sign-in will need both as well.

**Alternatives.** WinHTTP through `windows-sys`: no new library, but much unsafe code and only for Windows. reqwest, as in the launcher: brings an async runtime.

## ADR-0041: The launcher starts Frost Native

**Status:** Accepted (2026-12-25).

**Decisions.**
- **An instance with Minecraft 26.4.1 can be played by Frost Native**, with the switch that turns on the Frost mod for 1.21.11 (`frost_integration`). The two versions never
  overlap, so the database stays as it is. It is never on without asking, because Frost Native is young.
- **The program is compiled into the launcher** (`npm run native:stage`), like the mod, and placed in the instance as `frost-native.exe`. So installation, check, repair and removal
  need nothing new. Its SHA-256 is compared before every start.
- **The launcher only passes on** where its library, Java and the instance are, and the player's name. Frost Native finds the rest itself, as after a double click.
- The instance's folder is Frost Native's folder: `mods` and `resourcepacks` mean the same to both.

**Alternatives.** One copy in the shared library: saves 17 MB for each instance, but needs its own check and repair. Downloading it: there is no place to download from yet.

## ADR-0042: Where skins come from

**Status:** Accepted (2026-12-25).

**Decisions.**
- **Only `https://textures.minecraft.net/texture/`**, whatever address a server sends: only its last part is used, and only if it is a hexadecimal number. A server cannot make Frost
  open other addresses.
- **Pictures are kept in `skins`**, the newest 2000. One thread gets one after the other; until then a player has the standard skin, as in Minecraft.
- **base64 0.23.1** (crates.io, MIT or Apache-2.0) becomes a direct dependency. ureq already brought it, so nothing is added to the build.

## ADR-0043: Moving banners, painted twice

**Status:** Accepted (2026-12-25). Extends ADR-0018.

- **Movement is part of the painter**, as a time from 0 to 1 that ends where it starts. Alternative: video or GIF files, which are large, have one size and cannot follow the
  number of a landscape.
- **48 pictures are kept, none is painted twice**, and pictures of cards outside the screen are dropped. Painting takes 1 to 15 ms, too much to repeat eight times a second.
- **The scenes exist in TypeScript and in Rust.** One Rust version for both would need a call to the backend or WebAssembly for each picture of the launcher. Two versions
  are only safe because a file of checksums is compared by the tests of both. A change starts in `scene.ts`, then `npx vitest run -u`, then `backdrop.rs`.
- **The launcher tells Frost Native the banner** (`--banner`). Frost keeps the last one it was told, so that the same one does not undo a choice made in Frost.
  Not written back: the launcher's database is the launcher's alone.
- **The launcher replaces an older Frost Native at Play**, if the file is still the one it placed. Otherwise a new argument would stop an old program.

## ADR-0044: Frost Bridge is now Frost Alloy

**Date:** 2026-12-25. **Status:** accepted (owner's directive).

Frost's technology for mods is called **Frost Alloy**. It has two backends and a resolver:

- **Alloy Direct:** a JVM inside of Frost, with Rust's state behind Java classes (`engine/alloy`, `engine/java`). Proven with our own test mods; it is
  not part of the client yet.
- **Alloy Legacy:** Minecraft's own client, hidden next to Frost, and Minecraft's own server for own worlds (`guest.rs`, `worlds.rs`). This runs
  published mods today.
- **Alloy Resolver:** decides for a set of mods what fits and which of the two it needs (`engine/resolver`).

Older ADRs and results of experiments keep the old name, because they are records.

## ADR-0045: Frost Discover

**Date:** 2026-12-25. **Status:** accepted (owner's directive), CurseForge open.

- **One crate for launcher and client** (`engine/discover`): what a change does to a folder has to be the same in both, because both change the same instance.
  It knows no network: launcher and client give it a way to ask and to download (`trait Web`). So the launcher now builds two crates of `engine/`.
- **A change is whole or not at all.** Files are downloaded into `.frost/incoming`, checked (SHA-512), and the new set of mods is looked at by Alloy Resolver. Then the
  moves are written down and made. After a crash they are taken back at the next start. The last change can be undone.
- **A mod that is off ends in `.disabled`**, in the client too, as in most launchers. The client's own list (`java-mods.json`) is gone.
- **What Frost says about a mod** (Verified, Experimental, Untested, Incompatible) comes only from `engine/resolver/src/evidence.json`: mods that somebody tried, with their version.
  Everything else is Untested. Downloads and ratings of a marketplace are not evidence.
- **Modrinth:** public API, no key. Files only from `cdn.modrinth.com`; for modpacks also the hosts that Modrinth's format allows.
- **CurseForge is not connected.** Its API needs a personal key that "may not be shared with any third party", and its terms (14 August 2024) forbid keeping its data
  and competing products. A key inside of an open program is shared with everybody. Frost shows this instead of an empty list. Possible later, if the owner gets
  a key and CurseForge's consent: a small server of Frost's own that holds the key. Everything but `Source::CurseForge` stays as it is then.
- **New libraries:** sha2 0.11.3 (MIT or Apache-2.0), toml (MIT or Apache-2.0, for the files of Forge mods), image-webp 0.2.5 (MIT or Apache-2.0): three of four icons at Modrinth are WebP (43 of
  59 on 2026-12-25). JPEG is not read: no icon needed it.

## ADR-0046: Frost Hooks, and Mixins are read but not applied to Rust

Date: 2026-12-25. Status: accepted.

**Context.** The owner wants mods to take part in what Rust does: before, after, instead, with changed arguments and results, in a fixed order; and wants
to know how the injectors of Mixin relate to that.

**Decision.**

- `engine/core/src/hooks.rs`: a function of the engine that others may take part in is called through `Hooks<Arguments, Result>`. One kind of hook is
  enough, which gets the arguments and the rest of the way. Before, after and replace are written with it. Order: priority, then name of the owner.
  `conflicts()` names who keeps whom from running, `move_to` is the tool for compatibility rules.
- Java mods written for Frost use `BlockChangeHook`. All changes of a tick cross once, before the tick, and the engine is not locked while Java decides.
  Nothing crosses until the first hook is registered.
- The resolver reads the Mixins of a mod from its class files (`engine/resolver/src/mixins.rs`), without running them. It finds two mods that replace the
  same method or call, and says how much of a mod changes the drawing of the world, which has no effect in Frost Native.

**Mixins and Frost.** A Mixin is an edit of Java bytecode. It works in Frost Native where Minecraft's own classes run: the server of own worlds and the
client next to Frost. It can never change a function written in Rust. What a mod's author would use instead, if Frost has a hook at that place:

| Mixin | Frost Hooks |
|---|---|
| `@Inject` at head or return | `before`, `after` |
| `@Inject` with `cancel` | `before` that gives a result |
| `@Inject` in the middle | none |
| `@ModifyVariable` of an argument | `before` that changes the argument |
| `@ModifyVariable` of a local, `@ModifyConstant`, `@ModifyArg` | none |
| `@Redirect` | none; `around` only if the call inside is a function with hooks itself |
| `@Overwrite` | `replace` |
| `@Accessor`, `@Invoker` | none; the façade offers what is public |
| MixinExtras `@WrapMethod`, `@ModifyReturnValue` | `around`, `after` |

**Alternatives.** Translating Mixins into hooks automatically: an injector names instructions of Java code that Rust does not have, so the translation would
guess. Hooks as WebAssembly: isolation, but no mods exist for it either.

**Limits.** So far one function has hooks: changing a block in `engine/core`, which Alloy Direct uses. Frost's client does not use Alloy Direct, so hooks do
nothing for a player yet. More places are added when a mod or module needs one.

**Measured** (i5-7400, release, 20 million calls, one run): 0.60 ns for a plain call, 0.59 ns with no hook registered, 3.58 ns with one.

## ADR-0047: Mods of several loaders in one game: one hidden client for each loader

Date: 2026-12-26. Status: accepted.

**Context.** The owner wants mods for Fabric, NeoForge, Forge and Quilt together in one session of Frost Native. NeoForge and Forge each replace hundreds of
Minecraft's classes with their own versions, so their mods need exactly those classes.

**Decision.**

- The guest (Minecraft's own client, hidden next to Frost) exists once for each loader that has a mod with something to show. Each has its own process,
  folder (`guest`, `guest-neoforge`, `guest-forge`, `guest-quilt`), listener on the server's packets and layer in Frost's picture. The same Frost part
  runs in all four: it is a mod for each of them, and starts from a Mixin instead of a loader's own way. Mods are linked into the folder, unmodified.
- NeoForge and Forge are installed by their own official installers, into `loaders` in Frost's folder. Frost downloads the installer over HTTPS from the
  makers' Maven, only in the version that was tried, and runs it only if its SHA-512 is the one in `loaders.rs`. This widens the launcher's rule that only
  Java is run: the client has its own list, of two files. The player starts it with a button. Loaders of the player's own launcher are used too.
- A mod for several loaders gets the first that is there: Fabric, NeoForge, Forge, Quilt. If a mod is only for Quilt, Quilt also runs those for Fabric.
- The resolver looks at each loader's mods alone. The same mod for two loaders is therefore no conflict, and shows twice.

**Alternatives.** *One process with a translation layer, as Sinytra Connector does (MIT; Fabric mods on NeoForge):* saves about 1.1 GB for each loader, but
it is tied to versions of NeoForge (we did not check it for 26.4.1), and joins neither Forge nor Quilt. It is itself a mod, so a player can use it
in the NeoForge guest. *Own versions of the loaders' classes:* thousands of methods to follow in every version, and LGPL code to stay away from.

**Limits.** About 1.1 GB of memory for each loader. NeoForge and Forge mods run only where they show something: own worlds stay on Fabric's server, so blocks, items and
rules of NeoForge and Forge mods do nothing. Mods of different loaders cannot speak to each other. Quilt had no version for 26.4.1 on 2026-12-25; its loader 0.30.2 with the
profile for 26.3 started by hand, no Quilt mod was tried.

## ADR-0048: The server of own worlds runs thriftily and behind the game

Date: 2026-12-26. Status: accepted.

**Context.** Two thirds of the memory and CPU time of Frost Native belonged to Minecraft's server, which runs the player's own worlds (ADR-0031). Its many threads also took the processor
from the thread that draws: the slowest 1% of frames came at 43 FPS.

**Decision.** `worlds.rs` starts it below normal priority and with options for G1: compact object headers, a heap that shrinks (10 to 30% free), up to a tenth of the time for collection,
2 threads for it, and a collection after 30 idle seconds. The limit `-Xmx` stays what the player set. The benchmark reads the options from the source, so both stay the same.

**Measured** (`FROST_BENCHMARKS.md`): together with the other changes of that day the server went from 1,411 to 815 MB and the 1% low from 43 to 118 FPS. With normal priority the 1% low
with VSync was 16 to 35 instead of 44 to 46 (two trials).

**Alternatives.** *Only compact headers:* about 3 points less CPU, 440 MB more. *Marking later:* about 5 points less, 550 MB more. *Serial collector:* grew to 2.2 GB.
*C1 compiler only:* terrain 10 to 18 s later. *AOT cache of JDK 25:* 2.5 s off a start of 13.5 s, but 100 s and 92 MB to make it, again for each version. *A server of our own in Rust,* as Horizon has:
would remove most of this cost, but means writing Minecraft's rules again and is a decision about scope.

**Limits.** On a processor that is always busy the server can fall behind, which shows as slow creatures and late blocks. Measured on one PC with 4 cores. The options need Java 25, which
this version of Minecraft needs too; others are ignored.

## ADR-0049: Item data and windows of Fabric mods in own worlds

Date: 2026-12-26. Status: accepted.

**Context.** Mods give items their own kinds of data, and only their Java code knows how long such data is in a packet. One unknown item made the rest of a packet unreadable. Their windows were not
shown, because Frost cannot run their code.

**Decisions.**

- **A length in front.** Frost starts all three programs that write or read these items in an own world: the one that reads the facts, the server, and Minecraft's client next to Frost. Each of them wraps the mods'
  own data types and kinds of recipes, after the mods have loaded, so that a length comes first. The kinds of recipes are Java records, which reflection cannot change, so `sun.misc.Unsafe` does, after
  it has made sure that it found the right place. Frost keeps the bytes without understanding them and sends them back. Minecraft's own types stay as they are, and no file is changed.
- **Fabric's question for versions** is answered with what the server says, but only for own worlds, whose mods Frost itself started. Others still hear that Frost has none.
- **Windows of mods belong to the client next to Frost.** It may now also send clicks, buttons and the closing of a window. Its clicks are passed on with an old state number, so that the server says
  everything anew. After closing, Frost asks for its inventory in the same way.
- **An item stands for what only a mod can draw:** creatures and blocks without a model. Better than a creature that hits and cannot be seen.

**Alternatives.** *Reading the types from the mods' code:* there is no general way. *Drawing the mods' creatures in the hidden client and copying the picture:* they would not be hidden by hills, and late.
*Taking the models from the mods' code:* gives shapes, but neither pictures nor movements.

**Limits.** Servers of others do not put the length there, so their mods' items stay unreadable. The wrapping depends on inner names of Minecraft 26.4.1 and has to be looked at with each new version.

## ADR-0050: An NSIS installer for the launcher

**Date:** 2026-12-26. **Status:** accepted.

**Context.** The launcher was a bare exe. It has to come with `WebView2Loader.dll` when it was built with llvm-mingw, and nothing made links to it.

**Decision.** Tauri's own NSIS installer, made by `tools/release.mjs` from `launcher/src-tauri/tauri.installer.json`. It installs for one user, without administrator rights. The normal build stays without
it, so CI and tests need no NSIS. Frost Classic and Frost Native are inside the exe already. The uninstaller keeps the player's data. Tauri offers to delete "the application data"; because instances and
their worlds are in there, `installer.nsh` asks once more in plain words, with No as the default.

**Alternatives.** *MSI (WiX):* made for administrators, no gain here. *A zip:* no link, no uninstalling, and the library is easily lost.

**Limits.** Not signed; a certificate costs money and is the owner's decision. The launcher does not update itself, which needs an address for releases and a signing key first.

## ADR-0051: Less memory for the server of own worlds, and Minecraft's menus on request

Date: 2026-12-27. Status: accepted.

**Context.** Before a release Frost Native should use less processor and memory and show new land sooner after a teleport, and mods that put buttons into Minecraft's menus need those menus.

**Decisions.**

- **A limit that fits the render distance:** without mods the server gets 640 MB + 2.5 MB for each chunk of the distance squared (1000 MB at 12), never more than the player allows. With mods the player's limit stays.
- **`sync-chunk-writes=false`,** as Minecraft's own singleplayer has it on Windows. After a power cut the last seconds of a world may be lost, as there.
- **"Disable Frost screen"** (Settings, General) draws all of Frost's pages with Minecraft's own buttons, letters and landscape from the player's files. If a client for mods runs next to Frost, Escape opens
  that client's real pause menu, with the buttons of mods. Its options lead to Frost's settings, leaving it leaves the world.

**Measured** (i5-7400, Windows 10, JDK 25.0.2, 12 chunks, `engine/net/examples/land.rs`, four pieces of new land one after another, three runs of each in turn, others used 3 to 5% of the CPU):

| | before | now |
|---|---|---|
| Memory of the server, mean | 888, 937, 783 MB | 726, 718, 742 MB |
| Memory, highest | 1359, 1477, 1301 MB | 1019, 991, 1034 MB |
| The four pieces together | 52.8, 53.8, 52.7 s | 52.7, 51.1, 52.1 s |
| The last of them | 12.2, 12.5, 12.5 s | 10.9, 10.3, 9.9 s |
| CPU time of the server | 211, 212, 211 s | 220, 214, 222 s |

So memory is better and the CPU is not. New land costs what Minecraft's generator costs: about 126 of the CPU seconds of a run are Java compiling, most of the rest is terrain, ores and buildings.
Frost itself used 7 to 12 CPU seconds in the same time. Standing still afterwards takes about 0.18 cores for Frost and 0.2 to 0.3 for the server.

**Alternatives, tried once each.** *Keeping what Java has learned (AOT cache):* 192 instead of 211 CPU seconds and a start 3 s shorter, but one start of about a minute and 140 MB for each version to record it, and nothing after a
while of playing. *Parallel collector:* 193 CPU seconds, but it stops the world for 0.3 to 0.4 s now and then and gives no memory back. *Only the first compiler, more background threads, other limits for
compiling:* nothing or worse. *Mods that make land faster (C2ME, ScalableLux):* there are alpha versions for 26.4.1, not tried. *A server of our own in Rust:* a decision about scope.

**Shader packs** stay out of this release. Packs are programs for the steps, buffers and values of OptiFine and Iris, and Iris needs Minecraft's renderer, which Frost replaces. Frost would have to build those steps
again and translate the packs. That stays an experiment with an end (`MOD_COMPATIBILITY.md` section 5). An instance with Minecraft, Fabric and Iris plays them today.

## ADR-0052: A world server of our own, beginning with the land

Date: 2026-12-27. Status: accepted (the owner's decision to write it; the order is ours).

**Context.** Own worlds are run by Minecraft's Java server, which takes most of the memory and CPU of playing with Frost (ADR-0051, `FROST_BENCHMARKS.md`). The owner asked for a server in Rust.

**Decisions.**

- A crate `engine/server` without Java. Minecraft's server stays what players get until ours can do the same. Order and state: `docs/native/WORLD_SERVER.md`.
- The land follows the data files in the player's own Minecraft, so that a seed gives the same world. Sources: descriptions of the format (misode's deepslate and cubiomes, both MIT; Minecraft Wiki), and comparing results
  with those of Minecraft. No code of Minecraft or of GPL projects.
- For the layers of clay in badlands and for how caves are dug we found no description that we may use. Those will be ours: like Minecraft's, but in other places.
- Frost's land is **not** used inside Minecraft's server, although that works: it saves 5% of the CPU time and no waiting. Numbers in `WORLD_SERVER.md`.

**Alternatives.** *Pumpkin* (GPL-3.0) and other servers in Rust: licence, and none for 26.4.1 that we know to be complete. *Only tuning Java:* tried in ADR-0051. *Translating Minecraft:* not allowed.

**Consequences.** Years of work until everything of survival is there. New library in `engine/server`: none that was not used before (sha2, zip, flate2, serde_json).

## ADR-0053: Frost's own server for worlds, chosen for each world

Date: 2026-12-27. Status: accepted.

**Decisions.**

- The server is a thread inside of Frost and speaks Minecraft's protocol over the network of this computer. The client needs no second way to play, and tests can join without a window.
- Offered in the advanced mode as "Frost (early)", with what is missing said there. Off by default. A world stays with the server that made it.
- Worlds are saved in Minecraft's form, so that players are not locked in. Only changed chunks are saved: less to write and small folders.
- No licence page for these worlds: Minecraft's server is not used.

**Alternatives.** *A program of its own:* a crash would leave the game alive, but it costs a second process and its start. *Direct calls instead of the network:* faster in theory; joining takes most of its time making land.
*Saving every chunk:* land would not change with later versions of Frost, for about 10 KB for each chunk. To be decided again before this leaves the early state. *Hiding it until survival works:* nobody could try it for a long time.

**Consequences.** If Frost crashes, up to 30 seconds of building are lost.

## ADR-0054: Buildings from Minecraft's own plans, in places of our own

Date: 2026-12-27. Status: accepted.

**Decisions.**

- Villages, outposts, camps, trail ruins, ancient cities and trial chambers are joined from the plans and pools in the player's own Minecraft. Frost ships none of them.
- How far apart, how likely and in which biomes comes from the data files. The exact places are ours, because we found no description of Minecraft's way that we may use. The land of a seed stays Minecraft's, its villages do not.
- The ground around a building is made even with a formula of our own, a slope away from its floor.
- A building is worked out once and kept; each chunk puts its own part of it, so the order in which chunks are made does not matter.

**Alternatives.** *Reading the places from Minecraft's code:* not allowed here. *Leaving buildings to Minecraft's server:* needs Java again.

**Consequences.** Maps and tools that find villages by seed are wrong for these worlds. A new world takes about 6% longer to load (529 chunks in 9.0 and 9.1 s against 8.4 and 8.5 s, one PC, two runs each).

Also on 2026-12-27: mineshafts, desert pyramids, jungle temples and swamp huts have no plans in Minecraft's files, only code that we do not use. Frost draws its own, alike in size, material and loot. *Leaving them out* was the other choice; then
cave spiders, their loot and much of what one finds underground would be missing.

## ADR-0055: Shader packs through OpenGL, unchanged

Date: 2026-12-28. Status: accepted. Replaces the part of ADR-0051 about shader packs.

**Context.** The owner wants players of Frost Native to use the shader packs they know from OptiFine and Iris. Frost draws with wgpu (Vulkan or Direct3D 12); packs are GLSL for old OpenGL.

**Decisions.**

- While a pack is on, the world is drawn with OpenGL into a picture that nobody sees, and wgpu lays that picture behind Frost's interface. Without a pack nothing of this exists and nothing changes.
- The driver gets the pack's programs as they are, after its settings are written in. Our test of `#version 120`, `330` and `430` side by side in one context worked on the HD 630 (`experiments/shader-packs`).
- Steps, buffers and values follow OptiFine's public documentation. Iris (LGPL-3.0) is not read and not copied. Packs are never shipped: most licences forbid it.
- The meshes of the land get a second form with what packs ask for (block number, middle of the picture, tangent). It is made only while a pack is on.
- Which pack is on is a file of its own (`shader-pack.json`), so that an update can rename it. A pack that cannot be used is turned off with a message; Safe Mode leaves it out.

**Alternatives.** *Translating to SPIR-V with naga or glslang:* stops at what drivers forgive, and nearly every pack has some of that. *Drawing everything with OpenGL:* would give up the frames and the memory that Vulkan gives players without a pack.
*Iris in Minecraft's hidden client:* two complete games drawing at once. *Sharing the picture between OpenGL and Vulkan without a copy:* faster, but not every driver has it; to be added when it is measured.

**Consequences.** A second way to draw that has to follow every change of the first. New library: glow 0.18. Packs work one by one: each has to be tried before we say so.

## ADR-0056: Shader packs may draw fewer pixels, and the driver may fail

Date: 2026-12-28. Status: accepted. Adds to ADR-0055.

**Context.** Heavy packs ran at 7 frames per second on the owner's HD 630, most of it work for each pixel. Intel's driver sometimes hung and gave the context up without saying so.

**Decisions.**

- A setting draws the pack's picture smaller and stretches it; Frost's interface stays sharp. Usual value 100 %, so nothing changes unasked.
- The map of shadows is drawn in every second frame and looked at from the new place in between, except for packs that write pictures in that step.
- A flush after the shadows, because it stopped the hang in tests. The context is a robust one that reports a reset; Frost then makes the pack anew, at most twice for each start of Frost.

**Alternatives.** *Waiting for the driver after each step:* also without a hang, at about half the speed. *Sharper stretching (FSR and the like):* later, if players miss it. *Turning quality down by itself:* would change a pack's look unasked.

## ADR-0057: Light mode measures instead of guessing

Date: 2026-12-28. Status: accepted. Adds to ADR-0056.

**Context.** The owner wants one button that makes a heavy shader pack fit the player's PC, and a warning when a pack is too much for it.

**Decisions.**

- Settings are tried in the player's own world and measured. First fewer pixels, then the pack's own lighter profiles, at the end both. The first that reaches 40 frames per second stays, otherwise the fastest; a gain of less than 5 % does not count.
- It starts only when the player asks. What was set before is kept in `shader-pack.json` from the first moment on, so it can be put back even after a crash.
- The warning comes after three calm seconds in the world, within the first minute, once for each pack that the player keeps as it is.
- Mods change only while no world runs. Frost closes and opens the world itself, because Windows does not let files change that Java holds.

**Alternatives.** *A list of graphics cards and settings:* wrong for every card and pack that is not on it. *Warning before the world opens:* nothing has been measured then. *Changing settings all the time while playing:* each change of a profile stops the game for seconds.

**Consequences.** Light mode takes up to about a minute, and its result holds for the place where it was measured.

## ADR-0058: One Frost Native for several versions of Minecraft

Date: 2026-12-28. Status: accepted.

**Context.** The owner wants Frost Native for as many versions of Minecraft as possible. Until now it only played 26.4.1.

**Decisions.**

- One program plays 26.1 to 26.4.1. The version is chosen once, at the start (`--version`, from the launcher's instance), and holds until Frost ends.
- Inside of Frost everything has the form of the newest version. `engine/net/src/version.rs` turns the numbers of packets and particles of an older one into the newest ones; where a form differs, the reader asks `before(V26_3)`.
- Blocks, items, models and words come from the player's own Minecraft of that version, as before (`FrostPrepare`, class `Versions`).
- To find what differs, the read and write code of all network classes was compared between the versions by the names of the calls in it. Only what goes over the wire was taken from that, no code.
- Worlds of an older version are run by Minecraft's own server. Frost's own server, the installers of mod loaders and the evidence about mods stay with 26.4.1.

**Alternatives.** *One build for each version:* the same work and seven programs to test and ship. *Translating like ViaVersion between the server and Frost:* its code is GPL, and the player's own blocks and models would still be needed. *Changing version while Frost runs:* everything loaded would have to be thrown away; a new start takes two seconds.

**1.21.11 and older.** Not decided. Their classes have scrambled names, so the player's PC would need Mojang's list of names, whose terms are written for development. Frost Classic plays 1.21.11.

**Consequences.** A new version of Minecraft moves the newest form; the one before gets a table of differences.

## ADR-0059: Mods draw their creatures and special blocks themselves, Frost shows the result

Date: 2026-12-28. Status: accepted. Adds to ADR-0039 and ADR-0047.

**Context.** A mod's creature is drawn by the mod's own code, which only runs inside Minecraft. Frost showed its spawn egg instead, and an item for blocks without a model. Frost's part inside Minecraft also only fitted 26.4 and 26.4.1.

**Decisions.**

- The hidden client asks the mod's own renderer to draw, catches the finished corners (`Shapes.java`) and sends them to Frost, once for each picture that it draws. Frost keeps them until the next ones and draws them with its own light and shadows.
- Only what Frost cannot draw itself: creatures and blocks that do not belong to Minecraft, within 48 blocks, 64 at most, in one message for all of them.
- Until the hidden client has started, and without it, the spawn egg and the item stay.
- The sources of Frost's part inside Minecraft mark the lines that differ between versions (`//? 26.3..`). Frost picks the fitting ones, and the player's PC compiles them.
- Fabric Loader is the newest one in Minecraft's folder that has all of its libraries.

**Alternatives.** *Reading the mods' model classes and moving them in Rust:* each mod has its own code for movement, which would have to be rewritten. *Pictures of the creatures instead of corners:* no depth, wrong from every other side. *One set of sources for each version:* the same change in four places.

**Consequences.** Such creatures move as often as the hidden client draws, not with each frame of Frost. They need that client, so they do not show on Frost's own world server.

## ADR-0060: Own worlds with NeoForge and Forge, and the hidden client speaks for Frost

Date: 2026-12-28. Status: accepted. Adds to ADR-0047.

**Context.** Mods with blocks and items must run in the server of the world. Until now only Fabric's did. NeoForge and Forge servers also ask a client many questions of their own before they let it in: which channels, registries, settings and features it has.

**Decisions.**

- A world runs with one loader: the first whose mods bring blocks or items, else the first with other mods for worlds. Minecraft cannot run two in one server. The mods of the others rest there.
- The server starts from the client that the loader's own installer has put together on the player's PC. For NeoForge a folder of hard links gives its files the names that its server start looks for. Nothing more is downloaded.
- The hidden client of the same loader, with the same mods, answers the server's questions while joining. Frost only passes them on. It reads two of the server's messages itself, the ones with the numbers of blocks and items (`engine/net/src/loaders.rs`), and compares them with its own.
- The facts about blocks and items are read by the same `FrostPrepare` as before, inside a client of that loader, because the loader decides how mods register.
- The form of the messages comes from watching each loader's own client and server talk. The loaders' sources (LGPL) were not read for it.

**Alternatives.** *Frost answers by itself:* the questions depend on each mod and change with each version of the loader. *Turning the check off in the server:* mods rely on what is agreed there. *The loader's server installer:* one more download with nothing new in it.

**Consequences.** Such a world cannot be entered before the hidden client has started; Fabric worlds can. If that client fails while joining, Frost leaves and says so.

## ADR-0061: Sounds, particles and fluids of mods

Date: 2026-12-29. Status: accepted. Adds to ADR-0059.

**Context.** Sounds and particles that the server sends already reach Frost. But a cooking pot boils and steams only in the code that the mod runs in the player's client. How a fluid is drawn is also in that code.

**Decisions.**

- The hidden client knows whose turn it is: the block, block entity or creature that it is running. Sounds and particles made while that belongs to a mod go to Frost, in the same form that the server uses for its own. Those of Minecraft's blocks are left out, because Frost makes them itself.
- A mod's fluid looks like the particle picture of its block model, which every block has to name. The picture for flowing is found by its usual name (`still`, `flow` or `flowing`). It does not merge with water.

**Alternatives.** *Everything that the hidden client plays:* what the server sends would be heard twice. *Asking the mod's code for the fluid's pictures:* Frost builds the world before the hidden client is ready, and each loader keeps them elsewhere.

**Consequences.** A sound made after a mod's turn, for example from a timer of its own, is not heard. A fluid with a colour from code keeps the colour of its picture.

## ADR-0062: Microsoft sign-in, and offline play after it

Date: 2026-12-29. Status: accepted. Replaces ADR-0022. The owner asked for the sign-in and to "leave the option for players to play offline".

**Context.** Mojang approves an app for its servers only if it checks that players own the game and does not let them skip that. The owner has registered the app at Microsoft and sent Mojang's form. The approval takes an unknown time.

**Decisions.**

- The player signs in on Microsoft's own page with a short code that the launcher shows (OAuth device code). Frost never sees a password and needs no web server or browser part. The app has no secret; its id is public.
- One sign-in that proves ownership of Minecraft: Java Edition allows offline play from then on, with the account's name and id and without a token. The player chooses with a switch. Without any such sign-in no game starts.
- Until Mojang approves, that would leave us without a launcher to test. A build with `FROST_PRIVATE_TEST` set also starts games under a made-up name, as before. The default is the strict one, so a forgotten setting never makes an open release.
- Only Microsoft's token for signing in again is kept, with name and id, in one file that Windows encrypts for the user (DPAPI). Minecraft's token stays in memory. The window never gets either. Redirects are not followed, so no token goes to another server.
- An account that no longer owns the game is signed out the next time Frost asks. Other refusals, such as an expired sign-in, leave offline play as it is.

**Alternatives.** *A browser that comes back to the launcher (authorization code):* smoother, but needs a listening port and a registered address. *A sign-in page inside the launcher:* players should not type a Microsoft password into other programs. *Offline play for everyone:* against Mojang's rules, and it would cost the approval. *Checking the signature of the ownership answer:* it comes straight from Mojang over TLS; whoever can change that on their own PC can also change Frost.

**Consequences.** The first start needs internet and an account. Players without a Microsoft account that owns the game can't use a public build.

**Sources,** read 2026-12-29: [Microsoft on device codes](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-device-code), [Minecraft Wiki on the steps through Xbox Live](https://minecraft.wiki/w/Microsoft_authentication).

## ADR-0063: Servers with accounts in Frost Native

Date: 2026-12-29. Status: accepted.

**Context.** Servers that check accounts encrypt the connection and ask Mojang whether the player has announced the visit. Many also want signed chat. Up to 26.3 the keys are agreed on with RSA; 26.4 does it with X25519, and no public page describes that yet.

**Decisions.**

- The launcher hands name, id and token to Frost through its input, not the command line, which every program on the PC can read. Frost keeps the token in memory. The hidden client for mods never gets it: Frost relays the server to it.
- `engine/net` knows no token and no web address. It gets a function that announces the visit, and the key for the chat.
- The way of 26.4 is written from facts: which values, in which order, under which labels. They were learned from the Azalea project (MIT). Azalea says its file is a port of Minecraft's own code, so nothing of its code was taken over, only what both sides must send to understand each other. What settles that it is right is a running server.
- New libraries, all looked up on crates.io on 2026-12-29: aes 0.9.4, cfb8 0.9.1, rsa 0.10.0, x25519-dalek 3.0.0, hmac 0.13.0, hkdf 0.13.0, getrandom 0.4.4. Cryptography is not a place for own code. `rsa` needs its old form PKCS #1 v1.5 switched on, because the protocol uses it; Frost only encrypts and signs with it, which is not what the known attack on it needs.
- Frost says of no message that it has seen it, but tells the server how many came. Servers need the number, or they throw the player out after some thousands.

**Alternatives.** *Windows' own cryptography:* no libraries, but unsafe code, and nothing for other systems. *Leaving out signed chat:* a vanilla server with its usual settings then lets nobody speak.

**Consequences.** Messages can't be reported to Mojang from Frost. What is said in a command such as `/msg` is signed as well; for that Frost reads the server's list of commands. Behind `execute run` the servers of Minecraft expect no signature, so there is none.

## ADR-0064: No play without an account, in no build

Date: 2026-12-29. Status: accepted by the owner. Changes ADR-0062, which let builds with `FROST_PRIVATE_TEST` start games under a made-up name.

**Context.** Mojang refused the app. Its mail names no single reason, but asks to check among other things that "Offline or local-username profiles" are no way around the ownership check, for test builds too. The public repository then said that Frost starts Minecraft under a chosen name.

**Decisions.**

- The launcher has one way to a game: an account that was seen to own Minecraft. The build variable, the player name setting and the id made from a name are gone. Offline play after the check stays.
- Frost Native plays only for a player whom the launcher names. Its name option and the field in its settings are gone. `--script` (no window, no input) and `--flight` (a measured flight) still run alone, because nobody can play in them.
- Tests that open a game wait for a person who signs in. The others check that nothing opens.

**Consequences.** Until Mojang approves the app, nobody plays through the launcher, the owner included. Frost is open source, so somebody can build a version without the check; Frost itself offers none. Worlds that were played under a made-up name keep that player's inventory under the old name.

## ADR-0065: Open source under GPL-3.0, in a new repository

**Status:** Accepted (owner's decision, 2026-12-28).

- **GPL-3.0-or-later** for everything of ours, with a permission under its section 7 to combine Frost with Minecraft, mod loaders and mods of any licence (`LICENSE-EXCEPTION.md`), because Frost loads them
  into the same process. Whoever shares a changed Frost must share its source too. Alternative: MIT, which would allow closed clients made from Frost.
  The exception is `engine/experiments/horizon-bridge/rust`, LGPL-3.0-or-later like the program it is built with.
- **A new public repository** that begins with one commit of the newest code. The repository used until now stays private, because old commits have the owner's private email address. No branch of it may be
  pushed to the public one; only the files go there, with the GitHub address `…@users.noreply.github.com`.
- **Checked:** the licences of our libraries fit (`docs/native/THIRD_PARTY.md`). No legal advice was taken.

## ADR-0066: A static website that computes its numbers

**Status:** Accepted (2026-12-26).

- **Plain TypeScript, CSS and Vite**, with the launcher's versions and fonts. No React: two pages with four interactive parts do not need it. No chart library: bars are HTML, flights a canvas.
- **Numbers are computed from the benchmark's own file** and tested against the report. Alternative: typing them in, which goes wrong at the next measurement.
- **All recorded frames are shown** (247 KB), not a chosen flight, so that nobody has to trust our choice.
- **The landscapes are painted by the launcher's code.** Alternative: videos, which are larger and could differ from the product.
- **Comparisons name where Frost loses.** The owner asked for "why we are better"; one PC and our own measurement do not carry more than that.

## Open questions for the owner

1. **Minecraft version strategy** (ADR-0002).
2. **License.** Decided: GPL-3.0 (ADR-0065).
3. **Mod id / package.** Using `frostclient` and `dev.frostclient`. Change now
   if you prefer something else; it gets expensive later (JNI symbol names
   include the package).
4. **Distribution.** The launcher exists since M3A (ADR-0015), but has no installer, code
   signing or update mechanism (Milestone 7).
5. **Offline mode in public releases**: decided, see ADR-0062 and ADR-0064.
6. **Online services** (accounts, cosmetics, friends) are out of scope so far;
   they need a backend and Microsoft auth handling, with serious security work.
7. **Frost Native before a public release** (ADR-0032, ADR-0033): open legal
   questions, and the Microsoft sign-in for servers that need an account.
