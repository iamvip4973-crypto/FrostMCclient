# Frost Native: roadmap

> **History.** Study of 2026-12-15, replaced by [NATIVE_ROADMAP.md](NATIVE_ROADMAP.md) (milestone N0, ADR-0031).
> Kept for its sources and reasoning.

Status: proposal (2026-12-15). Nothing is scheduled until the owner accepts ADR-0030.
Frost Classic's roadmap (`docs/ROADMAP.md`) keeps priority; Native work must not delay it.

Estimates are engineering judgement in engineer-weeks (ew), **not measurements**. Replace them
with measured velocity after N1. Marks F/S/E/X are defined in FEASIBILITY.md section 1.

Every phase ends at a **gate**: the owner reads the phase report (results recorded in
`docs/PROGRESS.md` with command, environment, date and output) and decides continue / change /
stop. A phase that misses its kill criterion stops; it is not extended silently.

## N0: Decisions before code (0.5 to 1 ew)

- Owner decides: accept ADR-0030 as a research track; Frost's license (affects whether GPL
  code like Pumpkin can be studied closely or reused); pinned Minecraft version for Native.
- Confirm on the official Minecraft help site the API review process for Microsoft sign-in.
- Create `engine/` workspace skeleton with CI (fmt, clippy, test) and the "no Mojang files" check.

Acceptance: decisions recorded in `docs/DECISIONS.md`; empty workspace builds in CI on Windows.

## N1: Connect (2 to 4 ew), F

- `frost-protocol` wrapping pinned `azalea-protocol`; `frost-net` state machine, compression,
  keep-alive, teleport ack, chunk batch ack.
- Fake-server tests; local offline-mode server script.

Acceptance: A1, A6 and A7 from ARCHITECTURE.md section 6.6.
Kill criterion: cannot hold a 10-minute session after 4 ew.

## N2: Draw chunks, the proof of concept (5 to 9 ew), F

- `frost-world` paletted sections; `frost-registry` from the user's jar or local data generator.
- `frost-assets` reads blockstates, models, textures for full cubes and crosses; atlas.
- `frost-mesh` face culling on a worker pool; `frost-render` wgpu terrain with frustum culling.
- Free-fly camera; frame time and memory logging.

Acceptance: A2 to A5 from ARCHITECTURE.md section 6.6, with numbers next to Frost Classic.
**Go/no-go gate.** Continue only if, at equal view distance on the reference PC, Native's
terrain-only frame time and memory are clearly better than Frost Classic **and** than vanilla
on Mojang's Vulkan backend (26.2+), measured, and the owner still wants a second client.
"Clearly" is set by the owner at N0 (suggestion: 99th-percentile frame time at least 30% lower).

## N3: Walk around (12 to 24 ew), S

- `frost-sim`: player movement prediction and collision; movement packets.
- Full block model support (multipart, rotation, tint, fluids), smooth lighting.
- Entities as boxes with interpolation; then a few common models.
- Chat (unsigned display), Brigadier tree for command completion, basic HUD in Frost style.

Acceptance: walk and fly on a private Paper server for 30 minutes without corrections beyond
those vanilla also gets (counted from server logs); visual comparison checklist against
Frost Classic signed off by a person.
Kill criterion: prediction mismatches remain above vanilla's after 8 ew of work on them.

## N4: Mods and launcher (8 to 14 ew), F/E

- `frost-mods`: wasmtime host, WIT v0.1 (MOD_COMPATIBILITY.md section 6), Keystrokes and FPS
  as WASM mods.
- Launcher: `engine` field, migration appended, `launch/native.rs`, Native binary bundled,
  developer-setting gate, honest UI text.

Acceptance: WASM mods at < 0.1 ms per frame (99th percentile, measured); launcher e2e test
creates a Native instance and starts it against the local server.

## N5: Toward a playable client (100+ ew), S

Inventory and containers, all entity models, block entities, particles, sky and weather,
sound, resource pack completeness, signed chat and Microsoft sign-in (after app approval),
settings in Simple and Advanced modes, per-release update process.
Re-plan this phase from measured N1 to N4 velocity before starting.

## Not on this roadmap

- Running Fabric, Quilt, Forge or NeoForge client mods (X, MOD_COMPATIBILITY.md section 2).
- Singleplayer with Native simulation (S/X). Singleplayer, if wanted, starts the official
  server jar locally.
- Multiple Minecraft versions in one Native build.
- Shader packs (E): started on the owner's request (ADR-0055). Open: packs of others, one after another.

## Totals

| Through | Estimate | Confidence |
|---------|----------|-----------|
| N2 (proof of concept) | 8 to 14 ew | Medium |
| N4 (walkable client with mods, in launcher) | 28 to 52 ew | Low |
| Playable for multiplayer PvP | 150 to 250 ew plus 4 to 12 ew per Minecraft release | Very low |

## Parallel track (recommended, Frost Classic)

Measure Minecraft's Vulkan backend (26.2+) and the wgpu-mc/Electrum Blaze3D-backend approach as
a cheaper way to get native rendering inside the real game while keeping mod compatibility.
This belongs on Frost Classic's roadmap under ADR-0006 and needs the version decision of
ADR-0002 first.
