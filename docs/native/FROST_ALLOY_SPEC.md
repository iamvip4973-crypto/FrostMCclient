# Frost Alloy: specification

Status: **N0 draft** (2026-12-24). "Proven" means a test in `engine/alloy/tests` shows it. Terms and
evidence: [FEASIBILITY_REPORT.md](FEASIBILITY_REPORT.md). Loader details:
[MODLOADER_COMPATIBILITY.md](MODLOADER_COMPATIBILITY.md).

## 1. What it is, and two different promises

Alloy lets Java mods run next to the Rust engine. There are two ways, and they promise different
things. Mixing them up is how a false compatibility claim would happen.

| | **Façade route** | **Real-classes route** |
|---|---|---|
| Mods see | Frost's own small Java API | The user's own Minecraft classes, loaded as a library |
| Which mods | Mods written for Frost | In principle existing mods, one loader at a time |
| Minecraft files needed | None | The user's own installation |
| State after N0 | **Proven** in small | **Experimental.** Loading is shown, playing is not |
| Hard part | Nobody has written such mods | Keeping Java's copy of the world equal to Rust's |

**Not an option:** writing our own classes named `net.minecraft.*`. Mods use hundreds to thousands of
members and patch method bodies (numbers in MODLOADER_COMPATIBILITY.md), so the look-alikes would have
to copy Minecraft's code to work.

## 2. Hosting the JVM

- One JVM per process, started by Rust through the JNI Invocation API, never stopped (HotSpot cannot
  be started twice; the `jni` crate assumes the same). **Proven.**
- Changing the loader or the mod list means restarting the game.
- `-Xrs`, so the engine keeps signals; a fixed `-Xmx`; `--enable-native-access` for Java 24+.
- Ship a runtime image or use the instance's Java. Java 25 for Minecraft 26.x; N0 ran on JDK 25.0.2.
- The engine thread is attached once and keeps running Rust. Every call that creates Java objects uses
  a local frame, because references would otherwise never be freed.

## 3. Native methods

- All in one class, `EngineNative`, bound with `RegisterNatives` after the loader exists. Looking
  symbols up by name would bind the copy of the class in the wrong class loader.
- Every implementation runs in `EnvUnowned::with_env`: errors and panics become Java exceptions.
  **Proven** for panics, invalid positions and dead handles.
- Primitives and primitive arrays only. No critical sections around real work.
- Find Java classes *before* Fabric starts and keep global references. Afterwards the thread's context
  class loader is Fabric's, and looking up a host class by name failed in N0.

## 4. Handles and façades

A façade object holds a 64-bit handle and no game state. `FrostEntity.state()` reads everything in one
call so the values belong to the same moment. A dead handle throws. **Proven.**

## 5. Events

Rust collects the events of a tick, encodes them into one `int[]`, and makes one call. Java loops over
the listeners. A listener that throws is logged and skipped. **Proven.**

Batching is not free: for a single event, one direct call was three times cheaper than one batch.
At 16 events the batch won in two of three processes and lost in one; from 256 events it was four to
six times cheaper in all three (experiment 8). Use one batch per tick and event type.

Changes that Java may stop or alter (`BlockChangeHook`, ADR-0046) are asked about in one batch before the tick that would make them. **Proven.**
Things that need an answer in the middle of a tick cannot be batched. Allow them only for rare ones (chat, using an item), never for rendering.

## 6. Commands, and reading your own writes

Today a Java call becomes a command for the next tick. **Proven**, including that the engine may
reject it. Real mods break with this, because `setBlock` followed by `getBlock` must show the new
block. Proposed rule for the real-classes route, **not built**:

- Java mod code runs only on the engine thread, in the mod phase of a tick.
- In that phase commands apply at once, still through the engine's checks, and their events queue up.
- Calls from any other Java thread are queued, as now.

Rust stays the owner, since the engine decides when the phase opens and may refuse a change.

## 7. The real-classes route

**Replaced for published mods by ADR-0039 (2026-12-25):** Minecraft's own client runs hidden in a second process and hears the server itself.
The rest of this section is the plan before that.

Extra experiment 9 showed that the JVM inside the Rust process can load Minecraft 1.21.11 from an
installation, initialise its registries, and apply every Mixin of 54 published mod modules, without
the game's `main` running. What it would take from there, all **experimental**:

1. **Mirror.** Java's `Level` and entities become a copy, filled from Rust in batches per tick.
2. **Choke points.** Frost's own Mixins on the few methods that change state (block, entity, inventory
   writes) turn them into commands.
3. **Hook points.** Fabric API events and Mixins fire only if the Java method that holds them runs.
   Rust doing the same work skips them. So for each hook that mods use, the engine must call the Java
   method at the matching moment. This is the real size of the project, and it is open-ended.
4. **Drawing.** Mods' HUDs and screens are recorded as data and drawn by Frost Render. Mods that
   replace the renderer (Sodium, Iris) have nothing to replace and are refused.

The strongest evidence of the limit in point 3 is a test: a Mixin that cancels `setBlock` for one id
works for Java callers, and the engine places that block anyway.

Horizon, another Rust client, describes this same approach and says 39 of the 60 most downloaded
Fabric 26.3 mods work with it, using about 31,000 lines of Java-side code. Those are its author's
statements (pull request #10216, closed without merging; the project says its bridge will be a
separate optional download). We did not test them.

## 8. Isolation and security

- A Java mod can do anything the user can. Class loaders separate names, not permissions; Java's
  Security Manager is gone. Alloy is **not** a sandbox and must not be described as one.
- An embedded JVM shares the process: `System.exit`, a crash in a mod's own native library or running
  out of memory end the game.
- Alternative considered: the JVM in a second process with shared memory. It survives crashes, but
  each synchronous call then costs a switch between processes. Keep the message format (batches of
  primitives) free of JNI types, so this remains possible.
- Sandboxed mods, if wanted, need the WebAssembly route in TECH_STACK.md.

## 9. One adapter interface, one adapter first

All four loaders need the same five steps from the engine, so the adapter is this small:

```
classpath(instance)      jars and JVM options
boot()                   start the loader, get the class loader mods live in
load_class(name)         through that class loader
init_mods()              run mod entry points
describe()               loader, mods, and which were refused and why
```

`FabricHost` is the first one and exists. **Do not write the interface as code until a second
adapter exists**; with one implementation it would be a guess.

## 10. Measured budget

Reference PC, medians over three processes; details in FEASIBILITY_REPORT.md.

| Rule | Reason |
|---|---|
| No per-block or per-entity calls on a frame path | 96 ns per block, against 0.4 ns through shared memory |
| Bulk reads: shared snapshot, or one call per section | One call per section costs 13 ns per block (not optimised) |
| A lone, rare event may use a direct call | 241 ns, against 718 ns for a batch of one |
| Alloy cost shown by Frost Pulse | So a slow mod is visible by name |
