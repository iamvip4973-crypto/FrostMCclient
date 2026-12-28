# Horizon engine evaluation (milestone N0.1)

2026-12-24. Horizon commit [`23f0a20`](https://github.com/horizon-rust/horizon/commit/23f0a20629692a6792e9888ddd54365dddf8aead),
version 0.1.0, for Minecraft 26.4.1. Question: should Frost Native use Horizon, fork it, or have its own engine?

Details: [benchmarks](HORIZON_BENCHMARKS.md),
[bridge experiment](HORIZON_BRIDGE_EXPERIMENT.md). Decision record: ADR-0032 (proposed).

## 1. Answer

**Recommendation: C, an independent Frost Engine**, with Horizon as the measuring stick and not as a part of Frost. The owner decides.

Horizon is much better than we expected. It builds, plays Minecraft properly on the reference PC and is faster and smoother
there than Java with any mod set we tried. **On technology alone, A or B would win.** Two things speak against them:

1. **Rules for code.** Frost writes behaviour only from public documentation and observation (AGENTS.md section 5b). We could not hold the code of
   another project to that rule.
2. **Control.** Its mod interface copies world data and changes often, its code changes by over 200 commits a day, and
   Frost's core idea, state owned by Frost Core, would be replaced by Horizon's.

**The price of C is high, and it should be said plainly.** Horizon is about 1.8 million lines of Rust, made by hundreds of accounts with
many AI agents in twelve weeks. Frost will not repeat that. C only makes sense with a much smaller goal: first a client that joins
servers, and a normal Java server for singleplayer. If the owner wants a complete Rust Minecraft soon, C cannot deliver it.

**What would change the answer:** if that rule could be met. Then B is worth a new look.

## 2. Build

| | |
|---|---|
| Source changes needed | none |
| Release build | about 85 minutes with 3 jobs, almost all of it compiling |
| First attempt | failed with a damaged heap in the compiler at 4 jobs, while memory was short |
| Preparing the game's files | 3 min 4 s, from the user's own download |
| Rebuild after a small change | 15 to 20 minutes (release profile) |
| Program size | 207 MB |

## 3. Playtest

Played by an AI agent through Horizon's control tool, with screenshots, on the i5-7400 and HD 630 with Vulkan. "Works" means that we
saw it work in the cases named, not that it is complete.

| Area | Result |
|---|---|
| Singleplayer | Works: create, play, save, quit, reopen; placed blocks were still there |
| Server connection | Works with a vanilla 26.4.1 server and with Horizon's own, both local and in offline mode. The vanilla server confirmed position, chat, one placed and one broken block |
| Chunks | Works. A teleport to 2000, 2000 was complete in 7.2 s |
| World generation | Seed 1234 against vanilla: 43.4 million blocks compared, 0.152% differ. Two vanilla runs differ by 0.139%, so this is as close as vanilla is to itself |
| Movement and collision | Walking, stopping at a wall, falling, drowning. Not compared step by step with vanilla |
| Inventory and crafting | Mined four logs by hand, crafted planks, table, sticks and a pickaxe, placed and used a crafting table |
| Textures and lighting | Looks like vanilla in the scenes we compared; day and night work |
| Entities and particles | Cow, sheep, pig, villager, horse, iron golem, zombie attack, smoke. One log line: `minecraft:ambient_entity_effect` is unknown to it |
| Audio | We recorded its output: not silent, and bee, campfire, cow and pig were listed. Nobody listened to it |
| Nether and End | Both load |
| Stability | 12 minutes at render distance 12 with a jump to new terrain every 13 seconds, 55 places in all three dimensions: no crash, no error in the log, clean exit. Memory rose from about 1.1 to 1.3 GB (peak 1.4). A longer run must show whether that levels off |

### Missing or weak

- **No Java mods.** Fabric mods do not run. The project ports popular mods to Rust by AI. A JVM bridge is only planned (#13914).
- **Mods in Rust must match the game's build**, and broke after an update (#27646, four published mods).
- Open bugs reported by others, not tried by us: crash when pressing F11 (#25593), crash with an old save (#18510), hostile mobs not
  spawning in a farm (#19955), sky errors (#27150), GPU culling on AMD Vega (#27799), black window with OpenGL on an AMD integrated GPU (#11686).
  In total 347 open issues, 68 of them marked as bugs.
- One Minecraft version only, 26.4.1.
- Its page `docs/status.md` claims no gaps in 833 checked features. That is a self-check from 13 October against 26.3, on Linux and macOS.

### Not tested

Online-mode accounts and public servers (we do not sign in), a vanilla client on Horizon's server, redstone and farms, commands beyond
a few, resource packs and shaders, controllers, other graphics cards, Linux and macOS, hours of play.

## 4. Performance in short

Averages over four scenes at render distance 12, four launches each:

| | Vanilla | Sodium | Full stack | Horizon |
|---|---|---|---|---|
| FPS | 71.5 | 93.2 | 97.0 | 118.5 |
| 1% low | 17.1 | 17.1 | 19.7 | 51.7 |
| Memory | 2.4 GB | 2.5 GB | 2.5 GB | 1.1 GB |
| Start to playing | 61 s | 79 s | 82 s | 26 s |

Frost Classic runs 1.21.11 and could not be compared. Horizon's typical frame is no faster than Sodium's; it has far fewer slow
ones. This is good news for option C too: it shows that Rust can pay off on this PC, mostly by taking load off the CPU.

## 5. Does Frost's architecture fit?

Evidence: **tried** in the experiment, **read** in its code and documents, or **judged** from both.

| Frost needs | With Horizon | Evidence |
|---|---|---|
| State owned by Frost Core | No. Horizon owns it. Frost Core would shrink to a mirror | read |
| Frost Alloy and the N0 experiments | Yes, reused as they were | tried |
| Embedded JVM | Yes, 1.8 s to start | tried |
| Shared world memory | Only as a copy, about 2 ms for each changed column | tried |
| Batched events | Yes | tried |
| Checked native operations | Yes | tried |
| Frost Modules | Yes, as built-in mods with hooks, compiled for one exact version | tried in small |
| Frost's own interface | Likely. The look can be replaced; deeper changes need a fork | read |
| Frost Pulse | Yes. It reports frame times, renderer and memory figures already | read |
| Fabric mods | Same problem as before: they need Minecraft's own classes kept in step with Rust. Horizon does not make that easier or harder | judged |
| Forge, NeoForge, Quilt | As above, and nothing was tried | judged |
| Multiplayer without Java | Yes, it does that today | tried |
| Java-backed singleplayer | Possible by joining a local Java server. Horizon has its own server and does not need it | tried in part |

## 6. The three options

| | A. Dependency | B. Frost fork | C. Own engine |
|---|---|---|---|
| Engineering cost | Lowest: interface, modules and bridge | Medium at first, then constant merging | **Highest.** Realistic only with a small first goal |
| Time to something playable | Weeks | Weeks | Many months, unknown until N1 is done |
| Maintainability | Breaks whenever its internal interfaces change | Hundreds of commits a day to merge or give up | Small code base that we understand. We follow every Minecraft version ourselves |
| Performance | Measured: best of all we tried | Same, and can be tuned | **Unknown.** N2 must prove it |
| Licence | LGPL; closed parts must stay replaceable | Same, and all changes to it are published | Free choice |
| Legal origin | **Open question** | **Open question, and Frost becomes the publisher** | Clean if our rules are kept (AGENTS.md 5b) |
| Fabric mods | Not solved | Not solved | Not solved; the bridge can be designed in |
| Control | Little | Full on paper, limited by 1.8 million foreign lines | Full |
| Long-term risk | The project changes direction, is taken down or stops | Same, with us carrying the code | We do not finish |

## 7. If the owner agrees with C

1. **N1 stays small:** join a local server, receive chunks, draw them, fly.
2. **Horizon becomes a reference to measure against**, next to vanilla and Sodium. We do not read its gameplay code to write ours.
3. **Sharper gate for N2:** beat Java with Sodium on the reference PC in the same scenes, above all in the 1% low, where Horizon shows
   what is possible (52 against 17 FPS). If N2 fails, stop.
4. **Frost Classic stays the product players can use.** Until N2 passes, it deserves most of the effort.
5. Ask a lawyer the questions in the licence review before any public release of the native client. Loading Minecraft's own
   classes for mods needs an answer too.

## 8. What was done to the repository

Everything of Horizon stays in ignored folders under `.worktrees/`. Committed are our documents, the experiment
(`engine/experiments/horizon-bridge`) and the benchmark scripts (`engine/experiments/horizon-bench`). Nothing in `src/`, `native/`,
`launcher/`, `tools/` or the N0 crates changed.
