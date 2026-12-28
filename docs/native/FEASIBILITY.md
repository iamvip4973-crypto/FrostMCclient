# Frost Native: feasibility study

> **History.** Study of 2026-12-15, replaced by [FEASIBILITY_REPORT.md](FEASIBILITY_REPORT.md) (milestone N0, ADR-0031).
> Kept for its sources and reasoning.

Status: **research only** (2026-12-15). Nothing in this folder is built. Frost Classic (the
Fabric client in `src/`, `native/` and `launcher/`) is unchanged and remains the product.
Proposed decision: ADR-0030 in `docs/DECISIONS.md`.

Companion documents: [ARCHITECTURE.md](ARCHITECTURE.md) (workspace, launcher, proof of
concept), [MOD_COMPATIBILITY.md](MOD_COMPATIBILITY.md) (Java mods, Mixin, loaders, WebAssembly),
[ROADMAP.md](ROADMAP.md) (phases, acceptance criteria, estimates).

## 0. Summary for the owner

1. **A Rust program that joins a vanilla server and draws the chunks it receives is feasible.**
   It has been done before (Stevenarella, up to 1.18.2), and Azalea already implements the
   current protocol (26.4) in MIT-licensed Rust. A proof of concept is a matter of weeks.
2. **A client that plays like vanilla is a multi-year project.** The client half of Minecraft
   (prediction physics, every block and entity model, block entities, particles, sound, UI,
   inventory, chat signing, the resource pack system) is the same scope that ADR-0001
   abandoned for NEXORA. It must be re-done for every Minecraft release, and 2026 shipped four
   (26.1 to 26.4).
3. **Running existing Java mods on a Rust engine is not possible without recreating
   Minecraft's Java internals.** Fabric, Forge, NeoForge and Quilt mods are compiled against
   `net.minecraft.*` classes, and Mixins rewrite the bytecode of those classes. Without the
   real classes there is nothing to link against or inject into. The only working "interop
   layer" is the real game, which is Frost Classic. Details in MOD_COMPATIBILITY.md.
4. **The main premise has moved.** Minecraft itself is moving from OpenGL to a multi-threaded
   Vulkan backend (experimental and switchable in 26.2, OpenGL planned for removal once Vulkan
   is stable, per FabricMC's 26.2 notes). Part of the performance case for a native renderer
   is being delivered by Mojang inside the real game.
5. **Recommendation.** Keep Frost Native as a time-boxed research track with its own
   WebAssembly mod API and no promise of Java mod compatibility. Build the proof of concept
   (ROADMAP phase N0 to N2), measure it against Frost Classic on the same PC, and decide at a
   go/no-go gate whether to continue. Do not market it as "compatible with Fabric mods".
   In parallel, the cheaper path to native speed for existing players is a Rust backend
   *inside* the real game, the approach wgpu-mc/Electrum takes against Blaze3D (section 4.3).

## 1. Classification used in all four documents

| Mark | Meaning |
|------|---------|
| **F** Feasible | Known techniques, prior art exists, bounded scope. Weeks to a few months. |
| **S** Substantial engineering | Feasible in principle but large, version-sensitive, and needs continuous maintenance. Many months to years. |
| **E** Experimental | Might work for some cases; no evidence it works in general. Research spike with a kill criterion. |
| **X** Not without recreating Java internals | Requires reimplementing Minecraft's Java classes or running the real game. Out of scope for Frost Native. |

Estimates in this folder are **engineering judgement, not measurements**. They assume one
experienced engineer (or agent pair) working full time and are given as ranges in
engineer-weeks (ew). They should be replaced with measured velocity after phase N1.

## 2. Area-by-area assessment

| # | Area | Verdict | Estimate | Notes |
|---|------|---------|----------|-------|
| 1 | Protocol: handshake, status, login, configuration, play | **F** | 2 to 4 ew using `azalea-protocol`; 8 to 14 ew from scratch | Azalea 0.17.0 targets 26.4. Section 3.1. |
| 2 | Online-mode encryption and Microsoft sign-in | **F** technically, **blocked** by policy | 2 to 3 ew after approval | Needs an allow-listed app. Section 5.3. |
| 3 | Chunk decoding (paletted containers, light, heightmaps) | **F** | 2 to 3 ew | Well documented on the Minecraft Wiki protocol pages. |
| 4 | Chunk meshing for full cubes | **F** | 2 to 4 ew | Face culling, then greedy meshing on a worker pool. |
| 5 | Meshing for every vanilla block model | **S** | 12 to 20 ew | JSON models, multipart states, tinting, fluids, AO, biome blending. |
| 6 | wgpu renderer: terrain, frustum culling, atlas | **F** | 4 to 6 ew | wgpu 31.0.1 (crates.io, 2026-12-05). |
| 7 | Renderer parity: entities, block entities, particles, sky, weather, fog, translucency sorting, UI, fonts | **S** | 40 to 80 ew | Each entity model is hand-written Java in the client. |
| 8 | Resource packs: vanilla format (models, blockstates, textures, atlases, fonts, lang) | **S** | 10 to 16 ew | Format changes most releases. |
| 9 | Shader packs (OptiFine / Iris GLSL) | **E** | in work | Given to the driver through OpenGL instead of translated (ADR-0055). MOD_COMPATIBILITY.md. |
| 10 | Player movement and collision prediction | **S** | 8 to 16 ew | Must match the server's physics closely or anti-cheat and rubber-banding follow. Azalea has a physics crate to learn from. |
| 11 | Entity tracking and interpolation | **F** for positions, **S** for full behaviour | 4 to 6 / 20+ ew | Client only interpolates and animates; server simulates. |
| 12 | World simulation (ticking blocks, redstone, mobs) | **not needed** on a client connected to a server | n/a | The server simulates. Singleplayer needs an integrated server, see row 13. |
| 13 | Singleplayer | **S**, and **X** for vanilla parity | 100+ ew | Needs a whole server (Pumpkin-scale). Alternative: launch the official server jar locally. |
| 14 | Inventory, containers, crafting UI, chat, commands (Brigadier tree), scoreboards, boss bars | **S** | 20 to 30 ew | Large but mostly data-driven. |
| 15 | Sound | **S** | 6 to 10 ew | Sound events come from the user's asset index. |
| 16 | Signed chat and secure profiles | **S** | 4 to 8 ew | Needs Microsoft auth first. |
| 17 | Embedded JVM in a Rust process | **F** | 1 to 2 ew | JNI invocation API (`jni` crate, `InitArgsBuilder`). Useful only for Java code that does not need Minecraft classes. |
| 18 | Running Fabric / Forge / NeoForge / Quilt mods | **X** | n/a | MOD_COMPATIBILITY.md. |
| 19 | Server-side mods and plugins | **F** (works by design) | 0 | They run on the server; a protocol-correct client is compatible with them. |
| 20 | WebAssembly mod API | **F** for a small API, **S** for a rich one | 6 to 10 ew for v1 | wasmtime 51.0.1, Apache-2.0 WITH LLVM-exception. |
| 21 | Multi-version support | **S** per version | 4 to 12 ew per release | 2026 had four releases. Recommend one pinned version. |

**Total to a client a player would choose over vanilla for multiplayer PvP** (rows 1 to 11,
14 to 16, a minimal subset of 7): roughly 150 to 250 engineer-weeks, plus 4 to 12 ew of
upkeep per Minecraft release. Confidence: low; this is an order of magnitude, not a plan.

## 3. Findings by topic

### 3.1 Networking and protocol compatibility (F)

- The Java Edition protocol is documented by the community on the Minecraft Wiki (the former
  wiki.vg content was merged there). Mojang does not publish a specification. Every release
  can change packet ids and layouts; the configuration state (registries, known packs, feature
  flags) is sent before play and must be decoded before any chunk can be interpreted.
- **Azalea** (MIT, "a collection of Rust crates for making Minecraft bots, clients, and
  tools") ships `azalea-protocol`, `azalea-world`, `azalea-physics`, `azalea-registry`,
  `azalea-block`, `azalea-auth` and others. `azalea` 0.17.0+mc26.4 was published on crates.io
  on 2026-12-13. It supports one version at a time and is "maintained primarily by one
  person as a hobby project": a real bus-factor risk. Graphics is a non-goal.
- **Valence** (MIT, server framework on Bevy ECS) targets one recent release. Its newest
  crates.io release is `valence 0.1.0+mc1.19.2` (2023-08-11) and its sub-crates on docs.rs are
  `0.2.0-alpha.1+mc.1.20.1`. Useful as design reference only; not as a dependency.
- **Pumpkin** (GPL-3.0 server; its plugin API crates are MIT OR Apache-2.0) claims to support
  "the latest Java & Bedrock Minecraft server version". Useful as a test server and as a
  reference. **Its code cannot be copied into Frost** unless Frost is GPL-3.0 (owner's license
  question, DECISIONS open question 2).
- **Recommendation:** depend on pinned `azalea-protocol` (+ `azalea-buf`, `azalea-registry`)
  for the PoC behind a Frost trait (`frost-protocol`), so it can be replaced if Azalea stalls.
  Do not depend on the `azalea` bot crate (its Bevy-based client loop is built for bots).

### 3.2 Chunk storage, meshing and rendering (F for the PoC, S for parity)

- Storage: one `Chunk` per column, sections of 16x16x16 with the paletted container format
  the protocol sends (single value, indirect palette, direct). Keep the packed form in memory
  and unpack per section only for meshing: this is what keeps memory low.
- Meshing runs on a thread pool, one job per dirty section, producing vertex buffers that the
  render thread uploads. Face culling first; greedy meshing only after it is measured.
- Rendering with **wgpu** (MIT OR Apache-2.0, 31.0.1): Vulkan, DX12 and Metal backends;
  frustum culling per section; one texture array or atlas built at start from the user's
  resource packs. **Prior art:** wgpu-mc (MPL-2.0), now being reworked as a Blaze3D backend
  (its README, note dated June 2026), and the archived-in-practice Stevenarella (last push
  2024-12-01, protocols up to 1.18.2).
- Lighting: the server sends sky and block light per section; the client only re-lights on
  local block changes. Smooth lighting and AO are S.

### 3.3 World simulation, physics and entities (S)

A multiplayer client does **not** simulate the world. It (a) predicts its own player's
movement and collision, (b) interpolates other entities between server updates, (c) animates
models. (a) must match vanilla closely or servers' anti-cheat flags the player; this is the
part that keeps changing between versions. Singleplayer needs a full integrated server:
that is Pumpkin's entire scope, and vanilla parity is X. The sensible singleplayer path for
Frost Native is to start the official server jar from the user's own installation and
connect to it over loopback.

ECS: Bevy ECS (`bevy_ecs` 0.20.1) is a reasonable choice for entities but adds a large
dependency and frequent breaking changes. For the PoC, plain structs plus `slotmap`-style
storage is enough; decide on an ECS only when entity count makes it necessary (AGENTS.md
rule 6: dependencies must earn their place).

### 3.4 Resource packs, block models and textures (S)

Block states map to JSON models (elements, faces, UV, rotation, multipart conditions), item
models changed format in recent releases, and atlases are defined by JSON sources. All of
this is readable from the client jar the launcher already downloads into
`library/versions/<id>/<id>.jar`. The engine must read it **from the user's own copy at run
time**; nothing from it is committed or shipped (section 5.2).

### 3.5 Embedded JVM and JNI (F mechanically, limited value)

A Rust process can host a JVM through the JNI invocation API (`jni` crate, already a Frost
dependency at 0.22.4; 0.22.5 on crates.io 2026-12-15). Costs: JVM start time, a GC heap of
hundreds of MB, and every crossing must be coarse (AGENTS.md section 5). It can run Java
libraries that do not touch `net.minecraft`. It cannot make Fabric mods work, because those
need Minecraft's classes (MOD_COMPATIBILITY.md section 2).

### 3.6 WebAssembly modding (F for a narrow API)

wasmtime (Apache-2.0 WITH LLVM-exception, 51.0.1) with the component model and WIT
interfaces gives sandboxed, language-neutral mods with explicit capabilities. Pumpkin's
repository contains a `pumpkin-plugin-wit` crate, while its published plugin docs still
describe native dynamic-library plugins, so treat Pumpkin as a hint, not proof of a mature
pattern. Extism (1.42.0) is an alternative host; wasmtime directly is preferred (one fewer
layer). Design in MOD_COMPATIBILITY.md section 6.

## 4. Alternatives considered

### 4.1 Full native engine with Java mod interop (requested premise)

Rejected as stated: mod interop is X. Recreating `net.minecraft` in Java on top of Rust is
both the NEXORA trap and a likely infringement (it would mirror Mojang's class structure).

### 4.2 Native engine with its own WebAssembly mod API (recommended research track)

Feasible step by step, honest about scope, does not depend on Mojang's code. Cost: a new mod
ecosystem starts at zero.

### 4.3 Native backend inside the real game (recommended to evaluate alongside)

Keep Minecraft and Fabric, and replace hot paths (terrain meshing, a Blaze3D backend) with
Rust behind coarse calls. wgpu-mc/Electrum are attempting this against Blaze3D. It keeps mod
compatibility and vanilla behaviour, and it fits ADR-0001. It competes with Mojang's own
Vulkan backend, so measure Mojang's Vulkan first. ADR-0006 (Vulkan research only) still applies.

### 4.4 Do nothing new

Frost Classic already has measured wins (M3C, M3D). Frost's own M3E measurement (ADR-0029,
PERFORMANCE section 8) found the largest gain on the reference PC in Sodium, Lithium,
FerriteCore and ImmediatelyFast together (+30 to +43 FPS in every steady scene). A native
engine gives all of that up and must win it back on its own. Frost Native must beat Frost
Classic *with those mods* on the same PC to be worth its cost.

## 5. Licensing, authentication and asset distribution

*Not legal advice. Before any public release of Frost Native the owner should get a legal
review.* Sources were read on 2026-12-15.

### 5.1 Minecraft EULA and Usage Guidelines

- EULA: "you must not distribute anything we've made unless we specifically agree to it";
  "You may not distribute any Modded Versions of our game or software"; "You may develop
  tools, plug-ins and services as long as they do not seem official or approved by us";
  "we need all game downloads and updates to come from a source that we authorize."
- Usage Guidelines: "Do not redistribute our games or any alterations of our games or game
  files"; "You may not use the Minecraft name as the primary or dominant name or title."
- Mojang's unobfuscation article (2025-10-29): removing obfuscation does not change the EULA
  or Usage Guidelines. Readable code is **not** an open-source license.

### 5.2 What this means for Frost Native

| Item | Position |
|------|----------|
| Shipping textures, sounds, models, lang files, fonts | **Forbidden.** Read them at run time from the user's own client jar and asset index, downloaded from Mojang by the launcher (as Classic does). |
| Copying or translating Mojang's Java code into Rust | **Forbidden.** Implement from the community protocol documentation and observed behaviour, not from decompiled or unobfuscated source. Record this as a contribution rule. |
| Generated data (block states, registries) | Produce it on the user's machine from their own jar (the server jar's data generator, or reading the client jar). Do not commit generated Mojang data to the repo. Azalea and Pumpkin do commit generated data; that is their risk, and inheriting it through a dependency should be reviewed. |
| Protocol reimplementation | Widely practised (Azalea, Pumpkin, Valence, ViaVersion). No statement from Mojang allows it explicitly. Low but non-zero risk. |
| Name | "Frost Native" is fine; never "Minecraft ..." as the primary name; no Minecraft logo. |
| Ownership check | Before public release, require a Microsoft sign-in with a licence check (same recommendation as ADR-0022). Without it, a public client that plays Minecraft servers without proof of purchase is at odds with the EULA's intent. |

### 5.3 Authentication

- Online-mode servers need a Minecraft access token from Microsoft sign-in (Azure app
  registration, Xbox Live, XSTS, Minecraft services). Frost has no Azure registration yet
  (ADR-0022).
- Mojang's Java Edition support article "Java Edition Game Service API Review or Application
  Process" (dated 2026-12-05) says new API integrations are reviewed manually and added to an
  allow list via `aka.ms/mce-reviewappid`. The copy found was on a Zendesk host, not
  help.minecraft.net, so the owner should confirm it on the official help site.
- The PoC uses an **offline-mode local server** only. Nothing in Frost Native may get an
  offline player past an account check (AGENTS.md launcher rules).

### 5.4 Third-party licenses

| Project | License (source) | Use in Frost |
|---------|------------------|--------------|
| Azalea | MIT (GitHub, crates.io) | Dependency candidate (protocol). |
| Valence | MIT code; logo CC BY-NC-ND 4.0 | Reference only. |
| Pumpkin | GPL-3.0 server; plugin API MIT OR Apache-2.0 | Test server, reference. Do not copy code. |
| Stevenarella | MIT / Apache-2.0 (README) | Historical reference. |
| wgpu-mc | MPL-2.0 | Reference. File-level copyleft if code is reused. |
| wgpu, naga | MIT OR Apache-2.0 | Dependency. |
| winit | Apache-2.0 | Dependency. |
| wasmtime | Apache-2.0 WITH LLVM-exception | Dependency (mods). |
| jni | MIT OR Apache-2.0 | Already used. |
| Fabric Loader | Apache-2.0 | Not used by Native. |
| SpongePowered Mixin | MIT | Not used by Native. |
| Sinytra Connector | MIT | Reference for cross-loader translation. |
| NeoForge / Forge | LGPL-2.1 (from memory, **not re-verified** today) | Not used. |

## 6. Technical risks

| Risk | Likelihood | Impact | Mitigation |
|------|-----------|--------|------------|
| Scope creep into a full reimplementation (NEXORA repeat) | High | High | Phase gates with kill criteria (ROADMAP). |
| Mojang release cadence breaks protocol and assets 4x a year | Certain | High | Pin one version; protocol behind a trait; version-specific code in one crate. |
| Azalea maintainer bus factor | Medium | Medium | Pin a version, wrap behind `frost-protocol`, keep a fork plan. |
| Movement prediction mismatch flags anti-cheat | High | High for PvP | Test against Paper with common anti-cheats in a private server only. |
| Mojang's Vulkan backend removes the performance gap | Medium | High | Measure 26.x Vulkan vs the PoC before phase N3. |
| Legal: assets, generated data, public offline play | Medium | High | Section 5 rules; legal review before release. |
| Users expect Fabric mods to work | High | High | Say plainly in UI and docs that they do not. |
| wgpu driver issues on older GPUs | Medium | Medium | wgpu's DX12/Vulkan fallbacks; hardware list in KNOWN_ISSUES. |
| Two products split a small team | High | High | Classic stays the product; Native is time-boxed. |

## 7. Sources (read 2026-12-15 unless noted)

- Azalea: https://github.com/azalea-rs/azalea ; crates.io API for `azalea` 0.17.0+mc26.4.
- Valence: https://github.com/valence-rs/valence ; crates.io `valence` 0.1.0+mc1.19.2; docs.rs `valence_network` 0.2.0-alpha.1+mc.1.20.1.
- Pumpkin: https://github.com/Pumpkin-MC/Pumpkin ; plugin docs https://www.mintlify.com/Pumpkin-MC/Pumpkin/plugins/introduction
- wgpu-mc: https://github.com/wgpu-mc/wgpu-mc
- Stevenarella: https://awesome.ecosyste.ms/projects/github.com%2Ficeiix%2Fstevenarella
- Fabric Loader: https://github.com/FabricMC/fabric-loader
- Mixin: https://github.com/SpongePowered/Mixin
- Sinytra Connector: https://github.com/Sinytra/Connector
- Fabric for 26.1: https://fabricmc.net/2026/03/14/261.html ; Fabric for 26.2: https://fabricmc.net/2026/06/15/262.html
- NeoForge 2025 retrospective: https://neoforged.net/news/2025-retrospection/
- Quilt non-obfuscated plans: https://quiltmc-org.pages.dev/en/blog/2026-02-03-non-obfuscated-updates
- Mojang version manifest (latest release 26.4, 2026-12-08): https://piston-meta.mojang.com/mc/game/version_manifest_v2.json
- Minecraft EULA: https://www.minecraft.net/en-us/eula ; Usage Guidelines: https://www.minecraft.net/en-us/usage-guidelines
- Removing obfuscation: https://minecraft.net/en-us/article/removing-obfuscation-in-java-edition
- Game Service API review: https://help-redesign.zendesk.com/hc/en-us/articles/38994884924941-Java-Edition-Game-Service-API-Review-or-Application-Process (mirror; confirm on help.minecraft.net)
- Protocol documentation: https://minecraft.wiki/w/MCW:Projects/wiki.vg_merge
- Crate versions and licenses: crates.io API, queried 2026-12-15 (wgpu 31.0.1, naga 31.0.1, winit 0.30.13, wasmtime 51.0.1, extism 1.42.0, jni 0.22.5, bevy_ecs 0.20.1, tokio 1.54.2, glam 0.34.3).
