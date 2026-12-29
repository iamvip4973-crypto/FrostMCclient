# Frost Client

Frost Client is an independent, third-party project for people who own **Minecraft: Java Edition**. It is not an
official Minecraft product and is not approved by or associated with Mojang or Microsoft. It has three parts:

- **Frost mod:** a **Fabric** mod for Minecraft 1.21.11 with a **Rust** core. It runs in the real, unmodified Minecraft.
- **Frost Launcher:** a Windows app that installs Minecraft from Mojang's servers and starts it.
- **Frost Native:** a client with an engine of its own, in development, for Minecraft 26.1 to 26.4.1. It contains no
  code or files of Minecraft and reads what it needs from the player's own installation.

**You need an account that owns Minecraft: Java Edition.** Nothing starts from the launcher before you have signed in on
Microsoft's own page and Minecraft's servers have confirmed that you own the game. Frost never sees your password. After
that you can also play without internet, as the same player. There is no way to play under a made-up name. Mojang has not
approved Frost for its servers yet, so the sign-in can't be completed at this time. [How it works](#signing-in).

Frost shows only what Minecraft itself knows of skins and capes; it has none of its own.
Questions and problems: open an issue in this repository.

> **Status: Milestone 2 (module system).** On top of the Milestone 1 foundation
> (build, Rust/JNI bridge with Java fallback, CI, in-game tests), Frost has a
> module system with settings, profiles and keybinds, and five modules: FPS
> Counter, CPS Counter, Keystrokes, Fullbright and Coordinates. There is no Frost
> in-game UI yet; use the `/frost` command.
>
> **Milestones 3A and 3B (standalone launcher)** add a separate Windows app in
> [`launcher/`](#launcher). It manages instances and installs Minecraft, Fabric and
> Frost from the official servers. **Milestone 3C** starts them for a
> player who has signed in. See [docs/PROGRESS.md](docs/PROGRESS.md) and
> [docs/ROADMAP.md](docs/ROADMAP.md).
>
> **Frost Native** is the new long-term direction: a client with its own Rust engine, in
> `engine/`, for Minecraft 26.1 to 26.4.1. The launcher can start it. What works:
> [docs/native/FEATURES.md](docs/native/FEATURES.md); how to build and try it: [docs/native/TESTING.md](docs/native/TESTING.md).

## Contents

- [Prerequisites](#prerequisites)
- [Build](#build)
- [Run the client in development](#run-the-client-in-development)
- [Tests](#tests)
- [Native core options](#native-core-options)
- [Install the built jar](#install-the-built-jar)
- [Using Frost in game](#using-frost-in-game)
- [Launcher](#launcher)
- [Project layout](#project-layout)
- [Troubleshooting](#troubleshooting)
- [Documentation](#documentation)

## Prerequisites

Windows x64 is the primary target. Linux works for development and CI.

| Tool | Version | Why |
|---|---|---|
| Git | any recent | clone the repo |
| JDK | **25** (e.g. Eclipse Temurin 25) | Gradle and Fabric Loom 1.19 run on Java 25. The mod itself targets Java 21. |
| Rust (rustup) | installed automatically from `native/rust-toolchain.toml` (1.100.1) | builds the native core |
| Visual Studio Build Tools (Windows only) | 2022 or newer, workload "Desktop development with C++" | the MSVC linker Rust needs on Windows |

You do **not** need to install Gradle; use the included wrapper (`gradlew`).
You do **not** need Minecraft installed; Loom downloads the game for development.

### Windows setup, step by step

1. Install Git: <https://git-scm.com/download/win>.
2. Install JDK 25 (Temurin): <https://adoptium.net/>. Tick "Set JAVA_HOME".
   Check in a new terminal: `java -version` shows 25.
3. Install Visual Studio Build Tools: <https://visualstudio.microsoft.com/downloads/>
   (under "Tools for Visual Studio"), select **Desktop development with C++**.
4. Install Rust: <https://rustup.rs/> (`rustup-init.exe`, default options).
   Check: `cargo --version`.

Rust is optional: without it the build produces a Java-only jar and Frost runs
on its Java fallbacks.

## Build

```powershell
git clone https://github.com/iamvip4973-crypto/FrostMCclient.git
cd FrostMCclient
.\gradlew build
```

On Linux/macOS use `./gradlew build`.

The first build downloads Minecraft, Fabric and dependencies (several hundred MB)
and can take a few minutes. Output:

- `build/libs/frost-client-<version>.jar` (the mod, with the native library
  for your platform inside it when Rust was available)
- `build/libs/frost-client-<version>-sources.jar`

The build log prints `[frost] cargo not found` if the native core was skipped.

## Run the client in development

```powershell
.\gradlew runClient
```

This launches Minecraft 1.21.11 with Fabric and Frost in Fabric Loom's usual dev
profile (`run/` directory). Look for these lines in the log:

```
[Frost/NativeBridge] Rust native core active: loaded ...\frostclient\natives\<hash>\frost_native.dll (core 0.2.0, ABI 2)
[Frost] Frost Client 0.1.0-SNAPSHOT initialized (native core: rust 0.2.0)
```

or, without the native library:

```
[Frost/NativeBridge] Rust native core unavailable, using Java fallback: ...
```

### IDE

IntelliJ IDEA: *File > Open* the project folder, let Gradle import, set the
Gradle JVM to JDK 25 (*Settings > Build Tools > Gradle*). Loom generates run
configurations ("Minecraft Client"). Run `.\gradlew genSources` once if you want
readable Minecraft sources in the IDE (they are generated locally and never committed).

## Tests

| What | Command |
|---|---|
| Everything the build checks (Java tests + Rust tests) | `.\gradlew build` |
| Java unit and JNI tests | `.\gradlew test` |
| Rust unit tests | `cd native; cargo test --locked` |
| Rust lint and format | `cd native; cargo clippy --locked --all-targets -- -D warnings; cargo fmt --check` |
| In-game test (opens a window, loads a world, exits) | `.\gradlew runClientGameTest` |
| Same, demanding the native core | `.\gradlew runClientGameTest -PfrostNative=require` |

Checks that need several launches or a person at the PC (each opens Minecraft):

```powershell
.\gradlew runClientGameTest -PfrostPhase=write    # drives every module, edits settings and profiles
.\gradlew runClientGameTest -PfrostPhase=read     # next launch: everything must still be there
# put {{{ into build\run\clientGameTest\config\frostclient\profiles\default.json, then:
.\gradlew runClientGameTest -PfrostPhase=corrupt  # settings must come back from the backup
```

Frame times: run `-PfrostPhase=perfworld` once, copy
`build\run\clientGameTest\saves\New World` to `build\run\frostPerf\saves\`, then
`.\gradlew runFrostPerf` (add `-PfrostPerfBaseline=true` to measure without Frost) and
look for `PERF` lines in the log. Copy the save again before every run.

To compare Java with Rust, Minecraft with and without Frost, each module, or the Rust core
with the Java fallback, on your own PC, see [PERFORMANCE](docs/PERFORMANCE.md) section 6
(`node tools/perf/run.mjs`, then `node tools/perf/report.mjs`).

The JNI tests in `NativeLoaderTest` and `NativeParityTest` load the real library when the build bundled
one and check that every result matches the Java fallback. They skip otherwise,
unless `-PfrostNative=require` is set, in which case a missing library fails the build.

Test reports: `build/reports/tests/test/index.html`.

## Native core options

Gradle property `frostNative` (default `auto`, set in `gradle.properties`):

| Value | Behaviour |
|---|---|
| `auto` | Build the native core if `cargo` is found, otherwise warn and build a Java-only jar |
| `require` | Fail if `cargo` is missing or the build fails; tests require the library to load (CI) |
| `skip` | Never build the native core |

Example: `.\gradlew build -PfrostNative=skip`.

JVM system properties at runtime (add to the run configuration or launcher JVM arguments):

| Property | Effect |
|---|---|
| `-Dfrost.native.disable=true` | Force the Java fallback |
| `-Dfrost.native.path=C:\path\to\frost_native.dll` | Load this library instead of the bundled one |
| `-Dfrost.perf.log=30` | Measure from the start and log frame time, CPU and memory every 30 seconds |
| `-Dfrost.perf.engine=java` | Measure with the Java implementation although Rust is loaded (for comparisons) |

## Install the built jar

Frost is a normal Fabric mod for now:

1. Install Fabric Loader 0.20.1 or newer for Minecraft 1.21.11 with the official
   Fabric installer: <https://fabricmc.net/use/installer/>.
2. Download **Fabric API** for 1.21.11 (0.141.7 or newer) from its official
   page (Modrinth or CurseForge) into `%APPDATA%\.minecraft\mods`. Frost needs it
   since Milestone 2.
3. Copy `build/libs/frost-client-<version>.jar` (not the `-sources` jar) into
   `%APPDATA%\.minecraft\mods`.
4. Start the "fabric-loader-1.21.11" profile in the Minecraft Launcher.

The native library is extracted on first start to
`.minecraft\frostclient\natives\<hash>\`. It is safe to delete that folder.

## Using Frost in game

Frost has no menu yet. Open chat in a world and use `/frost` (client-side only,
nothing is sent to the server; tab completion works):

| Command | Does |
|---|---|
| `/frost modules` | List modules with state and toggle key |
| `/frost toggle fps` (`enable`, `disable`) | Turn a module on or off |
| `/frost settings keystrokes` | Show a module's settings, values and descriptions |
| `/frost set coordinates decimals 2` | Change a setting (validated) |
| `/frost set fps text_color #FF7FD4FF` | Colours are `#RRGGBB` or `#AARRGGBB` |
| `/frost reset fps` / `/frost reset fps x` | Restore defaults |
| `/frost bind fullbright g` | Toggle key (`g`, `f6`, `key.mouse.4`, or `none`) |
| `/frost conflicts` | Keys shared with other Frost or Minecraft bindings |
| `/frost profile list` | Profiles; `>` marks the active one |
| `/frost profile create PvP` / `switch PvP` / `rename PvP "PvP 1.8"` / `duplicate PvP Bedwars` / `delete Bedwars` | Manage profiles (quote names with spaces) |
| `/frost diagnostics` | Native core status, config recovery notes, module failures |
| `/frost perf start`, `/frost perf`, `/frost perf stop` | Measure FPS, 1% and 0.1% lows, frame times, stutters, CPU and memory; show the last minute; stop |

Settings are saved automatically to `.minecraft\config\frostclient\` (one JSON
file per profile, written atomically, with a `.bak` of the previous version).
Toggle keys work only while no screen (chat, inventory, menu) is open.

## Launcher

A separate Windows app (Tauri 2, Rust, React). It does not need the mod, Gradle or
a JDK, and building the mod does not need the launcher.

It can: create, edit, duplicate, delete and select instances (each with its own
folders), install vanilla and Fabric Minecraft with the Frost mod, check and repair the
files, download the right Java (except Java 8), sign in with Microsoft, play online or offline with the game log,
crash reasons and a Stop button, save settings, and list hardware and files in an instance.
It also starts Frost Native, and finds and installs mods, modpacks, resource packs and shaders from Modrinth.
It cannot yet install Forge, NeoForge or Quilt (Frost Native gets NeoForge and Forge itself). It contacts only
Mojang's, Fabric's and Modrinth's servers, and for signing in Microsoft's and Xbox Live's.

### Signing in

Playing needs an account that owns Minecraft: Java Edition (ADR-0062, ADR-0064).

1. The launcher shows a short code. You type it on Microsoft's own page in your browser and sign in there.
2. Microsoft's answer goes through Xbox Live to Minecraft's servers. The launcher asks them whether the account owns the game.
3. Only then can a game start. Only the token for signing in again is kept, encrypted by Windows for your user. It is sent to
   Microsoft and nobody else. "Sign out" deletes it.
4. After this check you can switch on "Play offline": the same player, without internet, only for singleplayer and servers
   that don't check accounts.

Mojang has not approved Frost yet, so Minecraft's servers refuse step 2 at this time and no game starts. The code is in
`launcher/src-tauri/src/account.rs`.

**Needs:** [Node.js](https://nodejs.org/) 22.12 or newer, Rust (rustup picks the
pinned version), the same C++ build tools **with a Windows SDK** as the native core,
and WebView2 (part of current Windows 10 and 11). Without a Windows SDK, use
llvm-mingw as described in [KNOWN_ISSUES](docs/KNOWN_ISSUES.md#build-and-environment)
and run `. .\scripts\windows-env.ps1` first in each terminal.

```powershell
.\gradlew build "-PfrostNative=require"   # the mod, which the launcher carries inside
cd launcher
npm ci
npm run frost:stage
npm run app:build
.\src-tauri\target\release\frost-launcher.exe
```

Without the first and the `frost:stage` line the launcher builds too, but cannot install
Frost modules. For development with live reload: `npm run app:dev`. A build made with llvm-mingw
needs `WebView2Loader.dll` (written next to the exe) kept beside it.

| Check (in `launcher/`) | Command |
|---|---|
| Types and frontend tests | `npm run typecheck; npm test` |
| Backend tests, lint, format (in `src-tauri/`) | `cargo test --locked; cargo clippy --locked --all-targets -- -D warnings; cargo fmt --check` |
| Drive the real built app, with screenshots | `npm run e2e` |
| Install real Minecraft versions into `e2e/output-install` and check every hash (about 1 GB) | `npm run e2e:install` |
| Install and really play (a person signs in; opens Minecraft several times, about 1.2 GB) | `npm run e2e:launch` |
| Real mouse, start time, memory, CPU (moves your mouse) | `powershell -ExecutionPolicy Bypass -File e2e\desktop.ps1` |
| Refresh the version list from official sources | `npm run catalog` |

The logo and the pixel-art banners are drawn by code (ADR-0018). After a change to
`src/art/logo.json`, run `node scripts/make-icon.mjs` to redraw the app icon.

Data is in `%LOCALAPPDATA%\dev.frostclient.launcher`: `launcher.db`, `logs\`, `cache\`,
`instances\` and `library\` (game files and Java, shared by all instances). Choose another
drive for the last two in Settings. Set `FROST_LAUNCHER_HOME` to use another folder, for example for tests.

## Project layout

```
src/main/java/dev/frostclient/nativebridge/   JNI bridge and Java fallbacks (no Minecraft imports)
src/main/java/dev/frostclient/core/           Module system, settings, config, profiles, keybinds (no Minecraft imports)
src/client/java/dev/frostclient/client/       Fabric client entrypoint, Minecraft adapters, /frost command, mixins
src/test/java/                                JUnit tests
src/gametest/                                 Fabric client game tests
src/bench/                                    JMH benchmarks, Java against Rust
tools/perf/                                   Frame time comparison of vanilla, Fabric and Frost
native/                                       Rust crate (frost_native)
engine/                                       Frost Native, a Rust-first client
launcher/                                     Standalone launcher (separate app, see its section above)
docs/                                         Architecture, roadmap, progress, decisions, known issues
AGENTS.md                                     Instructions for AI agents and contributors
```

## Troubleshooting

| Problem | Fix |
|---|---|
| `Unsupported class file major version 69` or Loom says it needs Java 25 | Gradle is running on an older JDK. Set `JAVA_HOME` to JDK 25, or set the Gradle JVM in your IDE. |
| `frostNative=require but cargo was not found` | Install Rust from rustup.rs and open a new terminal, or build with `-PfrostNative=auto`. |
| `linker 'link.exe' not found` (Windows) | Install Visual Studio Build Tools with "Desktop development with C++" (including a Windows SDK), or use the LLVM-MinGW toolchain, see [KNOWN_ISSUES](docs/KNOWN_ISSUES.md). |
| `Rust native core unavailable ... no native library bundled` in the log | The jar was built without Rust. Install Rust and rebuild. |
| `ABI mismatch` in the log | The Java and Rust sides are from different builds. Run `.\gradlew clean build`. |
| `Task '.native=...' not found` or similar in PowerShell | PowerShell splits `-Pa.b=c` arguments at dots. Frost's own properties avoid dots; for others, quote the whole argument: `"-Pa.b=c"`. |
| Build fails downloading from `maven.fabricmc.net` | Network/proxy blocks it. The build needs access to `maven.fabricmc.net`, Mojang's servers, Maven Central and the Gradle plugin portal. |

More in [docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md).

## Documentation

- [AGENTS.md](AGENTS.md): rules for contributors and AI agents (Claude Code, OpenAI Codex)
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md): what is measured, how, and the results
- [docs/ROADMAP.md](docs/ROADMAP.md)
- [docs/PROGRESS.md](docs/PROGRESS.md)
- [docs/DECISIONS.md](docs/DECISIONS.md)
- [docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md)

## Licence

Frost Client is free software under the [GNU General Public License, version 3](LICENSE) or later: you may use, study, change and share it, and
changed versions that you share must stay under the same licence with their source.
An [additional permission](LICENSE-EXCEPTION.md) allows combining it with Minecraft, mod loaders and mods under other licences. What Frost took from others:
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Frost contains no Minecraft code or assets; you need your own copy of the game.

Frost Client is not affiliated with Mojang Studios or Microsoft. Minecraft is a
trademark of Mojang Synergies AB.
