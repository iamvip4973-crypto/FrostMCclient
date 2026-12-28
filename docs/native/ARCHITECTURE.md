# Frost Native: architecture

> **History.** Study of 2026-12-15, replaced by [NATIVE_ARCHITECTURE.md](NATIVE_ARCHITECTURE.md) (milestone N0, ADR-0031).
> Kept for its sources and reasoning.

Status: **design only** (2026-12-15). Nothing here exists in the repository yet. Frost Classic
(`src/`, `native/`, `launcher/`) is unchanged; its architecture is `docs/ARCHITECTURE.md`.
Feasibility and verdicts: [FEASIBILITY.md](FEASIBILITY.md).

## 1. Names

- **Frost Classic**: the existing Fabric mod on the real Minecraft Java client, plus its
  optional Rust core over JNI. The product.
- **Frost Native**: a standalone Rust client that speaks the Java Edition protocol and renders
  with wgpu. Research track.
- **Frost Launcher**: the existing Tauri launcher, extended to start either.

## 2. Principles

1. **No Mojang code or assets in the repository or the binaries.** The engine reads the user's
   own client jar and asset index, downloaded by the launcher from Mojang (FEASIBILITY.md 5.2).
2. **One pinned Minecraft version per Native release.** Version-specific code lives in
   `frost-protocol` and `frost-registry` only.
3. **The server is authoritative.** The client predicts its own movement and interpolates
   everything else. No world simulation in the multiplayer client.
4. **Measure before optimising** (same method as `docs/PERFORMANCE.md`). No greedy meshing,
   ECS, or custom allocators until a measurement asks for them.
5. **Independent crates, each testable without a GPU or network**, except `frost-render` and
   the app crate.
6. **Same safety rules as the launcher**: downloads only through the launcher's allowed hosts,
   no account tokens in logs, offline mode only until Microsoft sign-in exists (ADR-0022).

## 3. Rust workspace

New top-level folder `engine/`, its own Cargo workspace. It does not include `native/` (the
JNI core, which must stay a small `cdylib` with its own ABI rules) or `launcher/src-tauri`.
Shared code between launcher and engine is limited to a small crate (`frost-instance`) that
both can depend on by path.

```
engine/
  Cargo.toml                 [workspace], shared [workspace.dependencies], one Cargo.lock
  rust-toolchain.toml        same toolchain as native/ and launcher/
  crates/
    frost-instance/          instance layout and launch arguments shared with the launcher (no I/O deps)
    frost-protocol/          trait + types for the pinned version; wraps azalea-protocol
    frost-net/               connection task: TCP, compression, (later) encryption, state machine
    frost-registry/          blocks, block states, biomes, dimension types, read from the user's jar
    frost-world/             chunk columns, paletted sections, light, entity positions
    frost-assets/            resource pack stack: blockstates, models, textures, atlas, fonts, lang
    frost-mesh/              CPU meshing per section, worker pool, no GPU types
    frost-render/            wgpu device, pipelines, buffers, camera, frustum culling
    frost-sim/               player prediction, collision, entity interpolation (phase N3+)
    frost-ui/                HUD and menus in Frost's design language (phase N3+)
    frost-mods/              wasmtime host, WIT interface (phase N4, experimental)
    frost-jvm/               JNI invocation host (experimental, off by default)
    frost-native/            binary: winit window, frame loop, wiring, CLI arguments
  tools/
    poc-server/              scripts to start a local offline-mode vanilla server for tests
```

### 3.1 Dependency graph

```
frost-native (bin)
 ├─ frost-render ── frost-mesh ── frost-world ── frost-registry
 │        │              └────── frost-assets ─┘
 │        └─ wgpu, winit (window handle only)
 ├─ frost-net ── frost-protocol ── azalea-protocol (pinned)
 ├─ frost-sim ── frost-world
 ├─ frost-ui ── frost-render
 ├─ frost-mods ── wasmtime          (feature "mods")
 ├─ frost-jvm ── jni (invocation)   (feature "jvm", off)
 └─ frost-instance
```

Rules: `frost-world`, `frost-mesh`, `frost-registry`, `frost-assets` and `frost-protocol` have
no async runtime, GPU or window dependencies. `frost-net` is the only crate that owns sockets.

### 3.2 Dependencies (all to be re-verified on crates.io on the day they are added)

| Crate | Version seen 2026-12-15 | License | Why |
|-------|-------------------------|---------|-----|
| wgpu | 31.0.1 | MIT OR Apache-2.0 | Rendering on Vulkan / DX12 / Metal |
| winit | 0.30.13 (0.31 in beta) | Apache-2.0 | Window and input |
| azalea-protocol (+ azalea-buf, azalea-registry) | 0.17.0+mc26.4 | MIT | Packet definitions for the pinned version |
| tokio | 1.54.2 | MIT | Network task only (already used by the launcher) |
| glam | 0.34.3 | MIT OR Apache-2.0 | Math |
| zip | (launcher uses 9.9.0) | MIT | Reading the user's client jar |
| serde, serde_json | as launcher | MIT OR Apache-2.0 | Models, blockstates |
| wasmtime | 51.0.1 | Apache-2.0 WITH LLVM-exception | Mods (phase N4) |
| jni | 0.22.x | MIT OR Apache-2.0 | Experimental JVM host |

Not chosen for now: Bevy (engine) and `bevy_ecs` (FEASIBILITY.md 3.3), Valence crates (stale
for current versions), any GPL code (Pumpkin) unless the owner picks a GPL-compatible license.

## 4. Threads and data flow

```
                 ┌────────────── network thread (tokio current_thread) ───────────────┐
 server ◄──TCP──►│ frost-net: framing, zlib, state machine, keep-alive, teleport ack  │
                 └──────────────┬─────────────────────────────────────────────────────┘
                                │ bounded channel of decoded events (ChunkData, BlockUpdate, ...)
                                ▼
                 ┌──────────── main thread (winit event loop) ────────────┐
                 │ apply events to frost-world; mark dirty sections        │
                 │ input → camera / prediction (frost-sim)                 │
                 │ submit dirty sections to mesh pool                      │
                 │ receive finished meshes → upload → render (frost-render)│
                 └──────────────┬──────────────────────────▲───────────────┘
                                │ section snapshot (Arc)    │ mesh buffers
                                ▼                           │
                 ┌──────────── mesh worker pool (N-1 cores) ─┘
                 │ frost-mesh: pure function section + neighbours → vertices
                 └───────────────────────────────────────────
```

- Bounded channels everywhere: a slow renderer drops nothing on the network side but applies
  back-pressure to meshing, not to keep-alive.
- Keep-alive is answered on the network thread so a frame hitch never disconnects the player.
- The world is owned by the main thread; workers get immutable snapshots of a section and its
  six neighbours.

## 5. Shared launcher architecture

The launcher stays one app. An instance gains an **engine** field.

```
launcher/src (React)
   │ same named commands; new values only
   ▼
commands.rs
   ├── instances.rs     engine: "classic" | "native"     (new DB migration, appended)
   ├── install/
   │     ├── mojang.rs  shared: version json, client jar, asset index, assets   (both engines)
   │     ├── fabric.rs  classic only
   │     ├── java.rs    classic only (and native singleplayer server, later)
   │     ├── frost.rs   classic: Frost mod jar compiled in
   │     └── native.rs  native: Frost Native binary shipped inside the launcher bundle
   └── launch/
         ├── classic.rs  existing Java command line
         └── native.rs   frost-native.exe --instance <dir> --library <dir> --version <id>
                                          --player <name> [--server host:port]
```

Rules:

- **Same install pipeline for assets.** Native needs the client jar and assets for textures and
  models, so `mojang.rs` is reused unchanged; Fabric and Java steps are skipped.
- **The Native binary is part of the launcher bundle**, like the Frost mod jar is compiled into
  the launcher today. It is never downloaded. AGENTS.md says "The only downloaded program that is
  ever run is the Java of an installed instance"; a bundled binary keeps that rule true. If
  downloadable Native updates are wanted later, that needs its own ADR and a signature check.
- **Shared contract** in `frost-instance`: folder layout and argument names, so the launcher and
  engine cannot drift. The launcher depends on it by path; it has no other engine code.
- **UI**: the New Instance dialog shows an engine choice only when a developer setting enables
  Native. The instance page says plainly "Frost Native is experimental. Java mods do not run."
  (AGENTS.md: features that do not exist yet say so.)
- **Logs and crashes** reuse `launch/`'s log window. Native writes a crash report file in the
  instance's `logs/` folder; the launcher shows it.
- Window security unchanged: no new permission for the web view.

## 6. Proof of concept: join a vanilla server and draw its chunks

### 6.1 Scope

In: offline-mode login to a local vanilla server of the pinned version, configuration state,
receiving chunks, decoding block states, meshing full-cube and simple cross models, textures
from the user's own client jar, a free-fly camera, frame time overlay in the window title or a
log.

Out: movement packets beyond what the protocol requires, entities, block entities, lighting
beyond server-sent light as a brightness factor, sound, UI, inventory, chat, online mode, mods.

### 6.2 Version

Pin to the version supported by the newest `azalea-protocol` release on the day work starts
(26.4 today). Reason: reusing an MIT protocol implementation saves 6 to 10 ew. Frost Classic
stays on 1.21.11; the PoC is not a gameplay comparison, so the version mismatch is acceptable
for the PoC. Revisit when ADR-0002 is decided.

### 6.3 Sequence

```
1. Handshake (intent: login) → Login Start (name, offline UUID)
2. Login: Set Compression? → Login Success → Login Acknowledged
3. Configuration: Known Packs, Registry Data (dimension types, biomes, ...), Feature Flags,
   Tags → Finish Configuration (ack)
4. Play: Login (dimension, view distance) → Synchronize Player Position (ack teleport)
   → Chunk Batch Start / Level Chunk With Light × n / Chunk Batch Finished (reply with rate)
   → Keep Alive (echo) for the rest of the session
```

The exact packet names and fields come from the pinned `azalea-protocol` and the Minecraft
Wiki protocol page for that version, not from Mojang's source.

### 6.4 Data needed at run time (from the user's own files)

- Block state ids → block + properties: generated on the user's machine by the **server
  jar's data generator** (`--reports`) or read from Azalea's generated registry for the pinned
  version (review the licensing note in FEASIBILITY.md 5.2 first).
- Block models, blockstates, textures: from the user's client jar in the launcher's `library/`.

### 6.5 Test setup

`engine/tools/poc-server/` holds a script, not a server jar: it asks the developer for the path
of an official server jar they downloaded themselves, writes `eula.txt` only after the
developer accepts it, sets `online-mode=false`, `view-distance=8`, a fixed seed, and starts it
on `127.0.0.1`. Nothing is committed from its world folder.

### 6.6 Acceptance criteria

| # | Criterion | How it is checked |
|---|-----------|-------------------|
| A1 | Logs in to a local offline-mode vanilla server of the pinned version and stays connected 10 minutes | Server log shows join, no timeout; automated test with a timeout |
| A2 | Receives and decodes every chunk inside view distance 8 (289 columns) | Count logged vs expected; unit tests for paletted containers with fixtures **generated locally**, not committed Mojang data |
| A3 | Renders terrain recognisably: full cubes textured from the user's jar, correct face culling | Screenshot compared by a person to Frost Classic at the same seed and position; screenshot stays out of git |
| A4 | Frame time and memory reported, not claimed | `docs/PERFORMANCE.md` method: 3 runs, median and 99th percentile frame time, working set, on the reference PC; Frost Classic at the same view distance as baseline |
| A5 | No Mojang file in the repository or binary | CI check: no `.png`, `.ogg`, `.json` model files under `engine/` except Frost's own; binary contains no Mojang texture bytes |
| A6 | Disconnect, server stop and bad packets are handled without a crash | Fault-injection test with a local fake server |
| A7 | `cargo test`, `cargo clippy -D warnings`, `cargo fmt --check` pass for the workspace | CI job on Windows |

## 7. Testing layers

| Layer | What | Needs |
|-------|------|-------|
| Unit | protocol framing, paletted containers, meshing, model parsing | Nothing; fixtures generated at test time |
| Fake server | `frost-net` against a scripted Rust server | Nothing |
| Integration | join a real local vanilla server | The developer's own server jar; CI only if the jar is downloaded from Mojang in the job |
| Render | headless wgpu (software adapter) renders a fixed scene and checks pixel statistics | A software adapter on CI |
| Performance | PERFORMANCE.md method vs Frost Classic | Reference PC |
