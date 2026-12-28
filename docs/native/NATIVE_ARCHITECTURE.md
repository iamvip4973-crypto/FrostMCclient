# Native engine: architecture

Status: **N0 design** (2026-12-24). Only the parts marked *exists* are code, and that code is a proof
of concept in `engine/`. The Fabric client ("Frost Classic": `src/`, `native/`, `launcher/`) is
unchanged. What was proven: [FEASIBILITY_REPORT.md](FEASIBILITY_REPORT.md).
Replaces the design in `ARCHITECTURE.md` of 2026-12-15, which stays as history.

## 1. Rules

1. **Rust owns the process, the main loop, the game state and every frame.** Java is a guest: the
   engine starts it, calls it at fixed points, and works without it.
2. **The JVM is optional.** An instance without Java mods never starts one.
3. **Changes go in as commands, facts come out as events.** Nothing outside a tick mutates the world.
4. **Alloy is coarse.** Batched calls or shared memory per frame and per section; never one call
   per block, vertex or entity on a hot path. Measured reason: FEASIBILITY_REPORT.md, experiment 8.
5. **No Mojang code, assets or data derived from them** in the repository or in a binary. They are
   read from the user's own installation at run time. Behaviour is implemented from protocol
   documentation and observation, not from decompiled or unobfuscated Minecraft source.
6. **On a server, the server is right.** "Authoritative" below means authoritative inside the client
   process. The engine predicts its own player and otherwise shows what the server says.
7. Every component builds and tests without a window, network or JVM, except the ones whose job it is.

## 2. Components

| Component | Owns | Planned crate | State after N0 |
|---|---|---|---|
| **Frost Core** | Loop, fixed 20 Hz tick, commands, events, handles | `engine/core` | *exists* as proof of concept |
| **Frost World** | Chunk columns, palettes, light, entities, registries | `engine/world` | a 32³ toy inside `core` |
| **Frost Network** | TCP, compression, encryption, protocol states | `engine/network` | design |
| **Frost Physics** | Own player's movement and collision | `engine/physics` | placeholder gravity inside `core` |
| **Frost Render** | wgpu device, meshes, culling, pipelines | `engine/render` | design |
| **Frost UI** | HUD, menus, Simple and Advanced mode | `engine/ui` | design |
| **Frost Modules** | Native modules (FPS, keystrokes, ...), settings, profiles | `engine/modules` | design; the Java module system is the behaviour to match |
| **Frost API** | The one definition of what a mod may do | `engine/api` + Java `dev.frostclient.engine.api` | *exists* for blocks, entities and one event |
| **Frost Alloy** | JVM hosting, loaders, translation | `engine/alloy` + `engine/java` | *exists* as proof of concept, see [FROST_ALLOY_SPEC.md](FROST_ALLOY_SPEC.md) |
| **Frost Pulse** | Frame times, tick times, memory, Alloy cost | `engine/pulse` | reuse the algorithms of `native/src/analytics.rs` and `telemetry.rs` |
| **Frost Launcher** | Installing and starting both clients | `launcher/` (existing) | an `engine` field per instance is planned |

Crates are created when the first code for them is written, not before.

```
                       frost (binary: window, main loop)
   ┌──────────┬───────────┬─────┴─────┬──────────┬───────────┐
 render       ui        modules     network    pulse      alloy (optional, feature "java")
   │          │            │           │          │           │
   └──────────┴────────────┴─── api ───┴──────────┘           └── JVM ── loader ── mods
                                 │
                        core ── world ── physics          no GPU, socket, JVM or async runtime below here
```

`core`, `world` and `physics` must never depend on `jni`, `wgpu`, `winit` or `tokio`. Today that is
true by construction: `engine/core` has no dependencies.

## 3. One frame

```
main thread                                          other threads
──────────────────────────────────────────────       ──────────────────────────────
1 input from winit
2 packets decoded since the last frame        ◄──    network: Tokio, answers keep-alive itself
3 for each tick that is due (at most 10):
    apply commands → physics → collect events
    publish snapshot for Java
    Java listeners get the batch of events           meshing: worker pool, gets immutable
    (their changes become commands)                  copies of a section and its neighbours
4 native modules and UI build draw lists
5 Java HUD data taken from the last tick
6 upload finished meshes, draw, present       ◄──    finished meshes
```

- Step 3 is what `Dispatcher::tick` does now. The engine lock is released before Java runs.
- After a long stall at most 10 ticks run in one frame, then time is dropped (tested).
- Java never runs in steps 4 to 6. A slow mod delays a tick, and Pulse shows which one.

## 4. State, handles and time

- An entity is named by a **generational handle** (32 bit slot, 32 bit generation). A handle to a
  removed entity never resolves again, even if its slot is reused. Java holds the 64 bits and gets
  `IllegalStateException` once it is dead. Tested in Rust and through Java.
- A command is applied by the next tick, in order. Invalid ones are counted and dropped.
- **Open problem:** Minecraft's Java code expects to read a block right after setting it. The
  proof of concept shows the old value until the next tick. That is fine for Frost's own API and
  wrong for real mods. FROST_ALLOY_SPEC.md section 6 has the proposed rule.

## 5. Singleplayer

Recommended: run an ordinary server from the user's own installation as a **separate Java process**
and connect to it over loopback, as if it were any server.

- World generation, redstone, mobs and saves are vanilla's, exactly.
- Server-side and content mods of *any* loader run there on their real loader, unmodified.
- A crash or garbage collection there does not stop the frame loop.

The cost is a Java process and its memory in singleplayer. Writing a server in Rust is a project of
Pumpkin's size and is not planned. This departs from "Frost Core owns all state" for singleplayer:
the server owns the world, as in multiplayer, and Frost Core owns the client. ADR-0031 asks the
owner to confirm it.

## 6. Launcher and installation

The launcher stays one application. An instance gets `engine: classic | native` in an appended
database migration. The installer already downloads the client jar and assets that the native engine
reads. The native binary ships inside the launcher, like the mod jar does today, so the rule that no
downloaded program runs except the instance's Java stays true. Java is installed only for instances
that have Java mods or singleplayer.

## 7. Failure

| Failure | What happens |
|---|---|
| No Java, broken JVM, broken loader | Game runs without Java mods and says so |
| A mod's listener throws | Logged, counted, the others still run (tested) |
| Rust panics in a call from Java | Arrives in Java as `RuntimeException` (tested) |
| A Mixin cannot be applied | Start of the Java side fails with the mod's name (tested). The engine should then offer to start without it |
| The JVM process memory is corrupted or it calls `System.exit` | The whole game ends. Embedding means sharing a process, see FROST_ALLOY_SPEC.md section 8 |
