# Known issues

Anything broken, unverified, flaky or deliberately deferred. Remove an entry
only when it is fixed and verified; note the fix in `PROGRESS.md`.

## Not verified yet (as of 2026-12-14)

What was verified, and how, is in `PROGRESS.md`. Remaining gaps follow.

- **Official Minecraft Launcher:** the built jar in a normal Fabric install. All
  in-game runs used Loom's development environment with an offline account.
- **Multiplayer:** joining a server, and how modules behave there.
- **Other mods:** Iris, Mod Menu and others (Milestone 6). Frost started and ran in 20
  benchmark launches together with Sodium 0.8.15, Lithium 0.21.4, FerriteCore 8.2.0 and
  ImmediatelyFast 1.14.3 (M3E, 2026-12-14; logs show only the usual offline errors). Its HUD
  modules were off in those launches, so how they look with Sodium was not checked.
- **Frost allocates more on the render thread than Fabric in particle-heavy scenes, unexplained**
  (M3E, PERFORMANCE section 8): about +95 to +148 KiB/frame (3%) with every module off or only
  the since-removed particle shortcut on, and +108 KiB/frame ★ between shortcut on and off in an
  entity scene with the optimised mods. No frame-time effect was found. Needs a Flight Recorder
  allocation profile of `frost-m3e-off` against `fabric` in the particle world.
- **M3E workloads are synthetic and one PC only:** 289 campfires and 400 mobs are extreme;
  multiplayer was not measured; render distance 20 was profiled, not benchmarked. The `fly`
  scene is too noisy at 5 rounds (chunk generation varies between launches).
- **Hand play:** physical keyboard and mouse, non-US keyboard layouts, long sessions.
- **Other hardware:** only an Intel HD 630 on Windows 10 was used. No NVIDIA or AMD
  GPU, and no Windows 11.
- **Frost's own frame time cost was measured on one PC only** (PERFORMANCE section 4): nothing
  detectable with modules off. Frost's modules switched on were not part of that comparison.
- **A Rust failure in the middle of a session** in the real game (unit tested only).
- **Write failures on a real disk** (full disk, missing permissions) in the real game.

## Frost Native: the client (2026-12-25)

**Shader packs (2026-12-28):** early. Light mode measures one view, so a denser place can be slower; it takes up to about a minute. Tried with our own small pack, Complementary Reimagined r5.10.1 and MakeUp Ultra Fast 9.6b, only on an Intel HD 630. Slow there, see PROGRESS.md. Why its driver hangs without a flush after the shadows is not known, only that it does. Moving shadows are up to one frame old. Changing the pack stops the game for some seconds. They need Windows and OpenGL 4 with the old functions (NVIDIA, AMD and Intel drivers have them).
The picture goes from OpenGL to Frost through normal memory, which costs time in each frame. `!program` in profiles is ignored. A pack that asks for what Iris adds beyond OptiFine may be drawn wrong. What the driver refuses is said on the page of the pack.

**"Disable Frost screen":** the main menu only looks like Minecraft's, so buttons that mods put there are missing; those of the pause menu are there once the client for mods has joined. While Minecraft's own pause
menu is open, an own world goes on. Frost's modules have no button then, only their key.

**Missing:** what a spectator sees as a creeper or spider. Of the messages of a vanilla server Frost ignores: minecarts of the experiments, effects over the whole picture that a server asks for (new in 26), blocks that appear only for a moment, taking back a line of the chat, and everything for finding errors in maps.

**Simplified, look different from Minecraft:** the patches of swamp grass are at other places; creatures in the Nether are lit as elsewhere; water behind glass; blocks of resource packs with more than 128 pixels are shown with 128, their letters only from pictures (no TrueType fonts),
and nothing of the shaders in resource packs; models in OptiFine's form (Fresh Animations and others) are not drawn, those creatures look as without the pack; a model that is missing is not shown; items in dialogs are shown without their components, and labels that are too long are cut; a bundle's icon does not show the chosen item, and a bundle
within a bundle counts as a sixteenth in the bar; the stars of the end portal move in Frost's own way; needles of compasses do not swing, and those in frames and on the ground point as the player's would; large things on a lead have one rope, not four; special blocks are drawn to 64
blocks, and small things to 64 where Minecraft hides them earlier; rain does not make the haze thicker; at most 8,192 particles; sound has only distance and left or right.

**Creatures:** armadillos, baby axolotls and foxes, bats, breezes, camels, copper golems, creakings, frogs, nautiluses, rabbits, sniffers and wardens move by Minecraft's
own animations, read at the player's computer; how fast they walk and when they look around are Frost's numbers. The others change between single poses of Frost's, players that swim, crawl, throw or aim among them; they lie down at once when they start to swim, and the arms do not follow how far a crossbow is drawn. A snifflet that falls out of its egg stands at once. Not there: the view of a spectator as a creeper or
spider, the attributes for friction, air drag, bounciness and the distance of the camera.

**Guessed:** whether a block, item or creature takes a click is decided by lists, so an arm may swing without need. Clicks in windows and
placed blocks wait for the server; breaking does not. Climbable blocks are a list, not the tag.

**Riding:** a boat on slime is faster than published; a camel gets up without its delay; boats make no paddle sounds; a caravan of llamas
is only what the server shows.

**Pistons:** they move blocks and the player. Things and creatures move with what the server says, a little later. Blocks on their way have the
grass colour of a plain and no soft shadows.

**Finding Minecraft:** only in the usual folders of the official launcher and of Frost's launcher, not in moved ones or those of other launchers (`--jar` and the others still work). A release build has no console, so its messages are only seen when they are redirected.

**Safe Mode:** Frost's own modules stay on in it, and closing Frost with the Task Manager or a power cut counts as a crash. `crash.txt` keeps only the last report, and crashes in the graphics driver leave none.

**Letters and languages:** Arabic, Persian and Hebrew are shown in their order and joined, but a line that is being written has its cursor at the wrong place, and pages stay
as they are for languages from the left; signs that join (Hindi, Thai) stand next to each other as in Minecraft's Unifont; no Japanese forms of Chinese signs; no `unihex` fonts of resource packs. Frost's own pages are in English. Without Minecraft's downloaded files (`--assets`) there are neither languages nor these letters.

**Not checked:** sounds by ear, opening a link, servers other than vanilla, a real mouse and keyboard over a longer time, other graphics cards.

**Worlds run by Frost ("early"):** survival works with the common animals and monsters, but without taming, riding, effects, rails, strongholds, ocean monuments and woodland mansions. Mineshafts, desert pyramids, jungle temples and swamp huts are drawn by Frost and differ from Minecraft's in detail. Villages stand in other places than in Minecraft with the same seed. How creatures behave was not compared side by side with Minecraft. Shulker boxes drop what is in them. Trees and dug caves are in other places than in Minecraft's world with the same seed. The list of what is missing: `docs/native/WORLD_SERVER.md`. Unchanged land is made again, so it may change with a later version. If Frost
crashes, up to 30 seconds are lost. Never tried: opening such a world with Minecraft.

**Worlds on this computer:** cancelling the start waits until Minecraft's server has started and saved, and a new world stays on the list. Cancelling a copy ends after the file it is at. The server's memory limit is that of Frost's launcher, else 2 GB
(`--memory`). Copying from Minecraft was tried with a world of this version only. Worlds of earlier versions are changed by Minecraft's own server when they
are opened, which has not been tried; worlds of later versions are refused. A world's pets keep the owner they had, so they do not know a player whose
name has changed or whose world was copied.

**Versions before 26.4.1** (ADR-0058): 26.1.2, 26.2, 26.3 and 26.4 were played by script in own worlds; 26.1 and 26.1.1 were not started, they speak the same protocol as 26.1.2. Not tried in them: servers of
others, Java mods (an instance with Fabric API started), shader packs. From the launcher 26.1.2 was started. Worlds run on Minecraft's own server only, and Frost installs mod loaders only for 26.4.1. Before 26.4 the borders between biomes are steps of 4 blocks in the
colours of grass and water, where Minecraft roughens them.

**Speed** (`docs/native/FROST_BENCHMARKS.md`): the server of own worlds takes about half of a 4-core processor while new land is made, 10 to 15% otherwise. Horizon needs less than half of Frost's CPU
time, about 230 MB less memory, and shows terrain sooner after a teleport (17 s against 23 s at 12 chunks). Vanilla and Sodium were not compared with the latest build.

**Java mods:** an own world runs with one loader: the first one whose mods bring blocks or items. World mods of the others rest meanwhile, and the Mods page says so. In a world with blocks of mods, the mods of other loaders show nothing either; on servers they do.
To open a world of another loader, turn off the mods with blocks of the first one; Frost asks before a world loses anything. The same mod for two loaders shows twice.
With NeoForge or Forge (ADR-0060) nobody can enter a world before the hidden client has started, the first start after a change of mods takes minutes (about four with one mod on the test PC) and runs up to three Java programs at once, and models that need a loader's own kind of model are not drawn. Tried with one mod each. Quilt has no
version for 26.4.1 and no Quilt mod was tried. Each loader needs about 1.1 GB of memory. Twelve published mods have been tried (`PROGRESS.md`), five of them with
new blocks and items. Their sounds and particles are there; one that a mod plays only on the player's side when that player uses a block or an item is missing, because Frost does not run the mod's code for it. Fluids of mods look like the particle picture in their block model, and all move the player like water; a colour that only the mod's code knows is missing (tried with our own test mod only). Not there yet: what a mod draws freely in the world. Its creatures and special blocks have their own look within 48 blocks, once Minecraft's client next to Frost has started
(ADR-0059); before that, further away and on Frost's own world server, Frost shows the spawn egg or the item. Only our own test creature was tried so far. The windows of mods open only when Minecraft's client next to Frost has started, about half a minute after joining the first time; until then a
click seems to do nothing. Recipes for the mods' own machines are only in the books of those machines. Data that mods give to items is lost in saved hotbars. Servers of others with mods: Frost names what it
lacks and leaves.

**Frost Discover:** in the game, installing was tried with four real mods and a resource pack, updating and undoing with one, removing only with a server of our own; in the launcher installing, removing and undoing with one. JPEG and GIF pictures stay empty. While a world is
open whose mods run, no mod can be changed. A project's page shows its text without tables, and without pictures within the text. Searching needs the network; what is installed is shown without it.

**Mods that show something** (ADR-0039): tried with our own test mod, Xaero's Minimap, Jade and AppleSkin (`PROGRESS.md` says what of them). They need Minecraft's client next to Frost, with more than a gigabyte of
memory, and appear about 25 s after joining the first time. What they show is up to a third of a second late. Frost's
slowest frames get longer with them. Not there: what mods draw in the
world, their sounds, their changes to Minecraft's own pages and windows (lines in the hints of items show, pictures in them such as the food of AppleSkin do not), the talk of mods with a server before the world begins, mods that replace
Minecraft's drawing (Sodium, Iris). What is put into the inventory in creative mode or thrown away with Q is seen by them only after the server
speaks of that place again. The first program on this computer that connects to the guest's port while it starts would hear what the server says.

## Frost Native (milestone N0, 2026-12-24)

- **Existing mods are not shown to work.** Only our own test mods ran. Experiment 9 loaded real mods'
  classes and Mixins without running them.
- **Read after write:** a block set from Java is visible to Java only after the next tick.
- **The shared snapshot is for one thread.** Reading it from another thread while Rust writes is not safe
  and not tested.
- **The physics in `engine/core` is a placeholder.** The client uses `engine/physics`.
- **Tests that start a JVM need one process each**, because a process can have only one JVM. A new
  loader setup means a new file in `engine/alloy/tests`.
- **Tests need `./gradlew -p engine/java stage` first** and `JAVA_HOME` set to JDK 25.
- **Linux and macOS** were not tried.
- **The reference PC may have faulty memory** (N0.1): on 2026-12-24 the JVM crashed twice in the full mod stack and the Rust
  compiler once from a damaged heap. The cause is unknown. Run Windows Memory Diagnostic before trusting crash reports.
- **The Horizon experiments are not built by CI** and fit only commit `23f0a20`.

## Deferred

- **Nobody can play through Frost's launcher yet.** Mojang refused the app on 2026-12-29 and named no single reason; its list
  asks for a check of ownership before any play. Made-up names are gone since (ADR-0064), so no game starts until Mojang
  approves. The Frost mod works in the official Minecraft Launcher.
- **The sign-in was never finished with a real account** (ADR-0062). Microsoft's part gives a code; Minecraft's servers
  refuse Frost. Everything after the code was only tested against a stand-in, so real answers may differ.
- **What the saved sign-in does not protect against:** another program that runs as the same Windows user can decrypt it.
  While a game runs, its access token is in the command line, as with every launcher, and Java writes that line into its own
  crash files (`hs_err_pid*.log`). Such a file must not be passed on within a day of the crash. Frost Native gets the token
  through its input instead, so it is in neither.
- **Ownership is asked about only when playing online.** Somebody who stays offline after signing in keeps playing even if
  the game leaves the account, for example when a Game Pass ends.

## Build and environment

- **Gradle must run on JDK 25.** Fabric Loom 1.19 is compiled for Java 25, so
  Gradle fails on older JDKs even though the mod targets Java 21. (ADR-0003)
- **Restricted networks cannot build the Fabric side.** (Still true for
  Milestone 2: the module system's `src/main` + `src/test` were compiled and
  tested locally with `javac` + the JUnit console launcher against Gson 2.11.0
  from Maven Central; `src/client` and the game test were verified only in CI,
  which uses Minecraft's Gson 2.13.2.) Loom needs
  `maven.fabricmc.net`, Mojang's `piston-meta`/`libraries.minecraft.net`/asset
  servers, Maven Central and the Gradle plugin portal. The cloud environment used
  to write Milestone 1 blocked the Fabric and Mojang hosts, so the Gradle/Fabric
  build was verified only in GitHub Actions, not locally. Rust and the JNI bridge
  were verified locally (see `PROGRESS.md`).
- **Rust needs a working linker on Windows.** The default MSVC toolchain needs both
  the C++ build tools and a Windows SDK; otherwise the build stops with `linker
  link.exe not found`. Without them, use the LLVM-MinGW toolchain: put llvm-mingw's
  `bin` on PATH and set `RUSTUP_TOOLCHAIN=1.100.1-x86_64-pc-windows-gnullvm`. The
  DLL it builds was verified in-game and imports only Windows system DLLs. CI uses MSVC.
- **`RUSTUP_TOOLCHAIN` overrides the pinned Rust version.** If it is set to
  `stable-...`, an older stable than 1.100 cannot build the crate
  (`rust-version = "1.100"`).
- **Loom version pinned to 1.19.7, not the template's `1.19-SNAPSHOT`.** If a
  future Fabric update needs a newer Loom, bump it deliberately and record it.

## Native core

- **Only the host platform's library is bundled.** A Windows build contains the
  Windows DLL; a Linux build contains the Linux `.so`. There is no
  cross-compilation or multi-platform jar yet. Windows x64 is the only
  supported release target.
- **macOS is not built or tested** anywhere.
- **A loaded native library cannot be unloaded.** If the ABI handshake fails,
  the library stays mapped in the process (harmless, unused). Reloading after a
  failure requires a game restart.
- **Frost Core is the only feature that uses Rust** (frame statistics and telemetry,
  ADR-0025). Everything else is Java by design (ADR-0001).
- **Windows locks a loaded DLL until the JVM exits.** The JNI test therefore
  leaves its temp extraction directory behind (`CleanupMode.NEVER`); the first CI
  run failed when JUnit tried to delete it.
- **Old extracted libraries are deleted only after 7 days unused** (one small folder per
  build in `<gameDir>/frostclient/natives/`). A folder still locked by another running game
  is left for the next start.

## Testing

- **CI runs the in-game tests on Linux, not Windows.** GitHub's Windows runners have
  no display for Minecraft's window. They were run by hand on a Windows PC on
  2026-12-12 (see `PROGRESS.md`); repeat that before a release. The jar has not
  been tried in the official launcher yet.
- **The game test can hang at the title screen.** Seen once in about a dozen Windows
  launches: Fabric's test thread and the render thread waited for each other, with
  no Frost code involved. Stop the game and run it again.
- **Frost's fixed frame time cost with modules off: none detectable** (2026-12-13, 8 rounds of
  5 setups, PERFORMANCE section 4). The earlier suspicion of up to 1.5 ms (2026-12-12) came from
  single launches. The test resolves about ±0.01 ms in a CPU-bound scene, only on the HD 630 PC,
  with a still camera. Movement, chunk loading and multiplayer were not measured.
- **The game comparison is not in CI.** `tools/perf` requires an interactive GPU session (66 attempts for M3C.1)
  and needs the launcher's library. Run it by hand before claiming a performance change.
- **Frame times vary between launches** of the same setup (up to 0.8 ms at the 99th
  percentile on the HD 630). Compare launches in pairs, never single launches.
- **Client game test network synchronizer is disabled.** In the first CI run
  world loading stalled at "Preparing spawn area: 16%" until the 80 s timeout,
  matching the issue Fabric's docs warn about. `build.gradle` now passes
  `-Dfabric.client.gametest.disableNetworkSynchronizer=true` to the game test run.
- **Minecraft EULA not accepted** in `build.gradle` (`eula = false`), so server
  game tests are disabled. Owner decision (ADR-0007).

## Frost Core (M3C)

- **M3C.1 lost one vanilla attempt** (analysed 2026-12-14). A screen opened in round 3 (class `grx`). The trigger is unknown. The report counts completed JSON files, so check logs and agent errors against run.json. Five vanilla pairs remain. Use a fresh randomized run for replication.
- **HUD allocation is halved, not gone (M3D).** With all five modules on, Frost still adds about
  20 KiB per frame on the render thread in the sky scene (was 39). The rest is created by
  Minecraft's GUI path for every drawn element; removing it needs the HUD drawn into a texture
  (ADR-0028). The direct Rust versus fallback pan low from M3C.1 is still a lead only.
- **Text widths are not cached.** `Font.width` allocates a little each call; caching needs a
  font-reload signal. Keystrokes measures six labels per frame.
- **M3D run lost one launch and the PC was not idle.** `r02-frost-all` stopped at the pause screen
  (cause unknown). Codex computer-use processes were running during the run. Repeat on an idle PC
  before quoting the frame-time numbers.
- **`PerformanceMonitorTest.quickRestartsDoNotLeak` can time out (30 s) under heavy load**, seen
  once on 2026-12-14 while Minecraft was running; passed on rerun.

- **Telemetry is Windows-only natively.** On other systems the Java fallback runs: no working
  set, committed heap instead of private bytes, and system CPU only where the JVM provides it.
- **GPU usage, GPU memory and temperatures are not collected.** They need vendor libraries
  (NVML, ADL, Intel's), each a dependency of its own. Only the GPU name and driver are shown.
- **On the test PC the JVM cannot read system CPU load**, because Windows' performance counter
  database is damaged there; each try cost 50 ms of CPU time. The Java fallback stops asking after
  three failures and then shows "n/a". It was not checked on a healthy PC.
- **If the Rust core fails during a session, the statistics window starts over** in Java with the
  frames of the current batch. Unit tested (`FailoverCoreTest`), not seen in the real game.
- **Statistics are exact, so they cost more with more frames:** about 1.5 ms of background CPU
  per second for a full window of 65,536 frames (1000+ FPS). Not on the render thread.
- **The 99th percentile of frost-rust looked lower than frost-off** in one scene. Measuring cannot
  speed the game up, so it is treated as chance (PERFORMANCE section 4).
- **The jar measured in the game comparison** was built before a refactor that merged the
  monitor's two cores into one argument. Behaviour is the same: both were always the same core.
- **No Frost Pulse interface yet,** by specification. `/frost perf` is a developer view.
- **Frame time is measured from the end of one `runTick` to the next.** It includes the frame
  limiter's sleep, as vanilla's own graph does.

## Module system (Milestone 2)

- **No UI yet, by design.** Modules, settings, keybinds and profiles are
  controlled with the client-side `/frost` command (ADR-0014). The command needs
  a loaded world (client commands only exist in-game).
- **HUD positions are top-left pixel offsets** (`x`, `y` settings). No anchors,
  scaling or editor yet; elements are clamped on screen after a resize. The
  default positions of FPS/CPS/Coordinates/Keystrokes are stacked at the left
  edge and can overlap the vanilla effect/boss bar areas in some layouts.
- **Drawing the HUD allocates about 38 KB per frame** with four HUD modules on
  (measured 2026-12-12). Frost's own strings are cached, so this is probably
  Minecraft's text and GUI rendering, but that was not profiled.
- **Fullbright's picture is not checked in CI.** The standard game test only checks
  that the override is active. `-PfrostPhase=write` measures screen brightness and
  passed on Windows on 2026-12-12. Values far above 1.0 are
  what vanilla's lightmap shader receives; if a future Minecraft clamps gamma in
  the shader, Fullbright will stop at "Bright".
- **Fullbright may be against some servers' rules.** It is visual-only and off
  by default; users are responsible for server rules (ADR-0013).
- **Frost keybinds are not in the vanilla Controls screen** (ADR-0012). Shared
  keys are allowed and trigger both actions; `/frost conflicts` lists them.
- **Toggle keys ignore modifier keys.** `Ctrl+G` and `G` are the same bind.
- **Keyboard layouts:** keys are stored as GLFW key codes (US positions), as
  vanilla does. `/frost bind <module> z` on AZERTY binds the physical key that
  vanilla calls Z.
- **CPS counts clicks that reach the world only** (no screen open), by design.
  More than 64 clicks within one second are capped at 64.
- **Mixin targets come from published 1.21.11 Mojang mappings** (mappings.dev),
  not from decompiling locally (Mojang hosts were blocked in the authoring
  environment). The CI game test is what proves they match.
- **Config writes on the client thread.** Saves are small (a few KB), debounced
  2 s, and only when content changed; not measured yet. Move to a background
  writer only if a measurement shows a hitch.
- **Write failures (disk full, permissions) are logged, not retried on a
  timer.** Create and duplicate roll back if their file cannot be written.
  Rename keeps the new name in memory even if the write failed; switch and
  autosave try again on the next change or at shutdown.
- **Recovery from a damaged profile can lose the last save.** The `.bak` is the
  version before the most recent write, so edits from that write are gone.
- **Old `.corrupt-*` and `.schema-*.bak` files are never cleaned up**
  automatically (intentional: they may be the user's only copy).

## Launcher (Milestones 3A to 3C)

- **Servers that check accounts, Realms and skins** need the sign-in and were not tried with a real account.
  Frost Native was tried on our own servers that ask a stand-in for Mojang (`engine/tools/accounts.mjs`).
- Realms are not in Frost Native. If it can't read a server's list of commands, `/msg`, `/me`, `/say` and the like go out
  without a signature, and servers that insist on signed chat refuse them.
- **The game log shows Realms errors** such as "Could not authorize you against Realms server".
  They are normal without an account.
- **Another player name is another player.** Inventories and progress can stay with the old name.
- **A launcher that was closed forgets its running games.** The game goes on, but the next
  launcher shows no Stop button or log for it and would start the instance a second time.
- **Only the known crash causes are explained.** Others show Minecraft's own description or
  point to the log.
- **A start does not compare hashes**, except for the version file. "Check files" does.
- **Forge, NeoForge and Quilt cannot be installed.** Instances with them can be set up and
  say so.
- **Java 8 is not provided** (ADR-0020). Minecraft 1.16.5 and older need one on this PC.
- **The library only grows.** Deleting an instance or changing its version leaves the shared
  game files and downloaded Java. No cleanup exists yet.
- **Very old versions:** before 1.7.3 the game expects sounds under their real names
  ("virtual" assets). The files are downloaded, but not laid out that way. Alpha and beta
  versions are not listed.
- **Frost modules are tied to Fabric Loader 0.20.1.** If Fabric removes it, Frost instances
  cannot be installed until a newer one is tested and added to `VERIFIED_LOADERS`.
- **A launcher built without `npm run frost:stage`** has no Frost mod inside and refuses to
  install instances with Frost modules.
- **Skins in Frost Native** were tested with our own pictures from the disk and a server on this computer, not yet with Minecraft's address. Heads and mannequins with only a name
  look like a standard skin. Capes lean with the speed but do not swing.
- **A launcher built without `npm run native:stage`** has no Frost Native inside and refuses to install an instance that wants it.
- **Frost Native ignores the Java arguments of an instance**, and uses the newest Fabric Loader in the library instead of the chosen one. A new launcher brings a new
  Frost Native only when the instance is installed again.
- **The Downloads page forgets finished tasks when the launcher closes.** The state of each
  instance is kept.
- **Closing the launcher during an installation stops it without asking.** The instance
  then says so, and the next try continues with the finished files.
- **Installing was not tried** behind a proxy that needs a password, on a nearly full drive, or
  on Windows on ARM.
- **Not checked by a person:** the Java and folder pickers, "Open folder", a screen
  reader, display scaling above 100%, several monitors, Windows 11, and other hardware.
  Contrast and full keyboard use were not audited either.
- **Close your own launcher before building or testing.** It locks the exe, and only one
  can run at a time. To test beside it, build to another folder with another identifier
  (`CARGO_TARGET_DIR`, `tauri build --config`) and set `FROST_LAUNCHER_EXE` for `npm run e2e`.
- **The app tests do not run in CI.** CI builds the launcher and runs its unit tests;
  `e2e/` needs a Windows desktop, and `e2e:install` downloads about 1 GB.
- **No code signing and no updates of the launcher itself.** Windows may warn about the unsigned installer. A new installer over an old one works.
- **WebView2 is required.** The installer gets it from Microsoft when it is missing; that was not tried, because this PC has it. The exe on its own does not.
- **llvm-mingw builds need `WebView2Loader.dll` beside the exe.** `tools/release.mjs` puts it there and into the installer.
- **The uninstaller's tick for deleting the data** was only tried in a small copy of the question, not on real data. The windows of the installer were not looked at, it was run silently.
- **Forge, NeoForge and Quilt support in the version list is a snapshot** from 2026-12-12
  (`npm run catalog`). Minecraft and Fabric are read live. Newer Minecraft versions show no
  build for those three until the snapshot is refreshed.
- **Changing the instance folder does not move existing instances.** They stay where
  they are and keep working.
- **Moving banners and snow cost 9% of one CPU core** on the home page and 15% with a list of eight
  instances, on the test PC while the launcher is in use. They stop in the background, with
  reduced motion, or with their own setting.
- **A banner chosen in Frost Native stays there**; the launcher keeps showing its own. An old instance
  that never had a banner chosen shows "Moonlit peaks" in Frost Native, not the launcher's guess.
- **Closing Frost Native in its first minute** leaves the Java program that reads Minecraft running
  until it is done.
- **Adding or removing a banner scene** changes the banner of instances that never had one
  chosen (ADR-0018).
- **The mod itself has no icon yet.** Only the launcher uses the logo so far.
- **Each `npm run e2e` leaves one small test folder in the Recycle Bin.**

## Website

- The sources of `modules.webp`, `pulse.webp` and `discover.webp` were overwritten by later tests: `scripts/images.mjs` would now make other pictures.
- **Not hosted**, no domain, no social preview picture, no job in CI.
- Tried in Chrome only. Ratios in the text are written by hand (`docs/WEBSITE.md`).
- Before it is public: check the screenshots and the name of the product against Minecraft's usage guidelines, together with the questions below.

## Product / legal

- **Licence:** GPL-3.0 since 2026-12-28 (ADR-0065). Not reviewed by a lawyer.
- **Minecraft version strategy is open** (ADR-0002): 1.21.11 is not the newest release.
