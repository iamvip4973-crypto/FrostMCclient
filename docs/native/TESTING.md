# Testing Frost Native independently

For somebody who did not write it: Codex, or a person. What should work: `FEATURES.md`. What is known not to: `docs/KNOWN_ISSUES.md`, "Frost Native: the client".
Results so far: `docs/PROGRESS.md`. Please doubt them. Report what you ran, where, and the output.

## Before you start

- Windows 10 or 11, x64, a graphics card with Vulkan, Direct3D 12 or OpenGL. 8 GB of memory, 16 GB for mods of several loaders.
- Minecraft: Java Edition 26.4.1, started once in the official launcher, or installed by Frost's launcher.
- To play, start Frost Native from the Frost Launcher, signed in with an account that owns Minecraft. This waits for Mojang's approval of the app. Without it, `--script` works (below). The connection to a server of your own with `online-mode=true` can be tried with `engine/tools/accounts.mjs`. Use a server of your own, never somebody else's.
- Never press "I agree" on Minecraft's licence for somebody else.

## Build

Rust by rustup (it takes the pinned version), a C++ linker with a Windows SDK or llvm-mingw, JDK 25, Node.js 22.12 or newer.

```powershell
.\gradlew -p engine/java stage                 # Java part, needed by the tests; JAVA_HOME is JDK 25
cd engine
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked -p frost-client
cd ..
.\gradlew build "-PfrostNative=require"        # Frost Classic, which the launcher carries too
cd launcher
npm ci
npm run frost:stage
npm run native:stage
npm run app:build
npm run typecheck; npm test; npm run e2e; npm run e2e:native
cd ..
node tools/release.mjs                         # release/: the launcher, its installer, licences, sums
```

## Without a window

`--script <file>` plays orders and saves pictures, without a window and without sound. Good for repeating a finding.

```powershell
.\engine\target\release\frost-client.exe --folder <empty folder> --server 127.0.0.1:25565 --script orders.txt
```

`--folder` keeps settings, mods and worlds away from the real ones. Orders, one on each line, are in `engine/client/src/script.rs`:
`wait <ticks>`, `keys forward sprint jump <ticks>`, `keys use 2`, `look <yaw> <pitch>`, `slot <1 to 9>`, `say <chat or command>`, `key e`, `mouse <x> <y>`,
`click left`, `type <text>`, `picture <file.png>`, `where`, `sounds`. A click with `click right` reaches pages only; in the world it is `keys use 2`. After a
script that was killed, the next start in the folder is in Safe Mode.

## What to try, most valuable first

1. **A person plays for an hour** with mouse and keyboard, in an own world: from punching a tree to the Nether. Everything so far was tried by script.
2. **Movement against vanilla:** the server's log must not say "moved wrongly" or "moved too quickly" while sprinting, jumping, swimming, gliding, riding, on ice, slime and stairs.
3. **Worlds are safe:** play, build, quit, kill Frost with the Task Manager, start again. Compare with vanilla opening the same world. Use copies.
4. **Servers that are not vanilla:** Paper, Fabric with content mods (Frost has to say what it lacks), behind Velocity.
5. **Mods:** any from the Java mods page. `--loaders <folder of a launcher>` uses NeoForge and Forge that are there. Logs: `guest*/log.txt`, `worlds/*/errors.txt` in Frost's folder.
   A new entry in `engine/resolver/src/evidence.json` needs version, loader and what was seen.
6. **Discover:** install, update, remove, undo; pull the network cable during a download; kill Frost during an installation, then start: the change must be gone whole.
7. **Another graphics card**, another screen scale, several screens, full screen, an own language.
8. **Broken input:** a server that sends nonsense, a damaged settings file, a damaged world, a mod that is not a mod, a full disk.
9. **Speed:** `engine/experiments/horizon-bench/README.md`. Nothing else may run, and one run is no result.

## What only a person can judge

Sounds by ear, how movement and mouse feel, whether pages are understood without help, right-to-left text by somebody who reads it.
