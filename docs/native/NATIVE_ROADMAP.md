# Native engine: roadmap

Status: **N0 and N0.1 done, the rest proposed** (2026-12-24). Every milestone ends with a gate. If a gate fails,
stop and decide again; do not carry on by habit. There are no dates: nobody has built one of these
steps here yet, so any number would be invented. Replaces `ROADMAP.md` of 2026-12-15.

Frost Classic stays the usable client the whole time and is not removed by any step below.

## N0 Feasibility (done)

Eight experiments and six documents. [FEASIBILITY_REPORT.md](FEASIBILITY_REPORT.md).

## Decision before N1

> Since 2026-12-25 the current tasks are in [STATUS.md](../../STATUS.md) and no milestone waits for approval (ADR-0033).

N0.1 evaluated Horizon ([HORIZON_EVALUATION.md](HORIZON_EVALUATION.md)). ADR-0032 recommends our own engine, with
Horizon as a benchmark. The owner accepts that or chooses Horizon, and confirms the Minecraft version. The milestones
below are for our own engine; with Horizon, N1 to N3 shrink to integration and N4 and N5 remain.

## N1 See a real world

Window (winit, wgpu), one protocol version, join a local offline-mode vanilla server, receive chunks,
draw them with textures from the user's installation, fly a camera.

**Gate:** joins and stays connected for 30 minutes; the terrain matches vanilla in side-by-side
screenshots; works on the HD 630.

## N2 Prove the performance

Meshing on worker threads, culling, light, transparent blocks, chunk updates. Frost Pulse with the
statistics from `native/`.

**Gate:** in the same scene, at the same view distance and window size, on the reference PC, frame
time and 1% low are better than current Minecraft with Vulkan **and** with Sodium, over several
launches with a confidence interval (the method of `docs/PERFORMANCE.md`). The owner sets the margin
beforehand. If it is not faster, the main reason for a native engine is gone.

## N3 Play

Movement and collision, breaking and placing, inventory, chat, entities, sound, singleplayer
through a local Java server.

**Gate:** recorded vanilla movement replays with the same positions; an ordinary survival session on an
unmodified vanilla server without corrections from the server.

## N4 Frost

Interface with Simple and Advanced mode, customizable HUD, native modules matching Classic's five,
settings and profiles, `engine` field in the launcher.

**Gate:** the owner prefers it to Classic for daily play.

## N5 Java mods, Fabric only

Can start as a spike in parallel once N1 has a world, because its risk is separate:

1. Repeat experiment 9 on the chosen 26.x version.
2. Mirror one chunk and the player into Java's classes; run one small published client mod.
3. Command phase with read-your-own-writes (FROST_ALLOY_SPEC.md section 6).
4. A list of named mods, tested and recorded one by one.

**Gate:** ten published mods picked beforehand by the owner; count how many work fully. Alloy cost per
frame measured. If fewer than half work, keep only Frost's own API.

## Later

Quilt, then NeoForge, then Forge adapters; Microsoft sign-in (owner's decision, apply for Mojang's
review early); sandboxed WebAssembly mods; Linux and macOS.

**A world server in Rust** instead of Minecraft's own. It is the one way we know to get near Horizon's CPU load and memory: the Java server takes about 50 of Frost's 71% CPU and
815 of its 1,366 MB while new land is made (`FROST_BENCHMARKS.md`). Not before the release candidate, and only with the owner's yes: it means writing the making of land, creatures, redstone and all
other rules again from observation, and Fabric mods for the server would not run on it.

## Not planned

Support for several protocol versions, Java renderer mods, and mixing
loaders in one instance.
