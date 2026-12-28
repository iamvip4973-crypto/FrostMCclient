# Horizon: bridge experiment

Part of milestone N0.1. Run on 2026-12-24 on the reference PC (i5-7400, 16 GB, HD 630, Windows 10) with Horizon at commit
`23f0a20`, JDK 25.0.2 and Fabric Loader 0.20.1. Code: `engine/experiments/horizon-bridge`. Raw output:
`engine/experiments/horizon-bridge/results/run-2026-12-24.txt`.

## Result

**It works.** A Java test mod, loaded by the unmodified Fabric Loader inside Horizon's process, read real blocks of a
Horizon world and asked for a block change, which Rust checked and Horizon carried out.

This is our own test mod on Frost's own small Java interface. It is **not** evidence that existing Fabric mods run on
Horizon. It uses no Minecraft class.

## How it is built

```
Horizon.exe with one extra built-in mod (Rust)
  Horizon's hooks:  block changed -> note it      end of tick -> one batch      start of tick -> requests
                                                       |                              ^
  Frost Alloy from N0 (unchanged)                     v                              |
  JVM in the same process:  Fabric Loader -> EventDispatcher -> HorizonProbe -> submitSetBlock
                            shared memory: one chunk column, 98,304 blocks, 16 bits each
```

- Horizon's server thread is the only thread that runs Java. Java never changes the world directly.
- A request is checked in Rust: known block, block position loaded and within 64 blocks of a player, at most 256 per tick.
  Horizon applies it at the start of the next tick.
- If Java does not start, the game goes on without it. That path is in the code; we did not provoke it in the game.
- No source file of Horizon was changed, except its workspace list, which names the extra crate.

## What was measured

| Step | Result |
|---|---|
| Start JVM, Fabric Loader and mod | 1.79 s, once, on the first tick |
| Block changes sent to Java | one batch per tick, 1 or 2 changes each in this run |
| Java's handler, normal batch | 30 to 95 µs |
| Copy a chunk column to shared memory | 1.4 to 3.5 ms |
| Read one block with a native call | 118 to 154 ns |
| Read one block from shared memory | 4.0 to 5.6 ns after the first round (143.5 ns in the first round, before Java had compiled the loop) |
| Both ways compared | 5 rounds of 98,304 blocks, 0 differences |

One run, one PC. Read these as orders of magnitude, not as a benchmark.

## Reading and writing, checked from outside

1. A gold block was placed with a command at -536 71 60. Java reported it, and `minecraft:diamond_block` below it, which was
   there.
2. Java asked for the diamond block at -536 72 60. Horizon answered `Ok(true)`. `horizon-ctl block` and
   `/execute if block` in the game both confirmed it.
3. These were refused: a position at height 5000, a position 1,000 blocks away, an unknown block id, and a read outside
   the world.

## What the experiment shows about Horizon

| Question | Finding |
|---|---|
| Can a JVM live in Horizon's process? | Yes, together with its own threads and its 136 MB main stack |
| Can the N0 bridge be reused? | Yes. Dispatcher, host and Java façade were used as they were |
| Batched events? | Yes. Horizon's hooks are per block, collecting them is ours |
| Shared memory without a copy? | **No.** The mod interface hands out a palette and indices per section, so we copy: about 2 ms for each changed column. Zero copy would need Horizon's internal types, or Frost owning the memory |
| Stable interface? | **No.** A built-in mod must be compiled into the executable with the exact same commit. Three calls did not match what we had written from its documentation and code, and upstream refused four published mods after a change (issue #27646) |
| Turnaround | About 20 minutes per rebuild on this PC with the release profile |
| Shared block ids | Horizon's numeric ids are not in the interface, so we key on text and hand out our own ids |

## Limits

- Copying the column is done on the server thread and takes up to 7% of a 50 ms tick for one column. With many changed columns
  per tick this design would be too slow; a real one would publish sections and only what changed.
- Only the overworld, only in singleplayer, only blocks. No entities, inventories or client-side events.
- Reads from other Java threads are refused.
- Tested on Windows only.
