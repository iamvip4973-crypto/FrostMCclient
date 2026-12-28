# Frost Native: mod compatibility

> **History.** Study of 2026-12-15, replaced by [MODLOADER_COMPATIBILITY.md](MODLOADER_COMPATIBILITY.md) (milestone N0, ADR-0031).
> Kept for its sources and reasoning.

Status: research only (2026-12-15). Classification marks (F, S, E, X) are defined in
[FEASIBILITY.md](FEASIBILITY.md) section 1.

## 1. Short answer

| Kind of mod | On Frost Native | Mark |
|-------------|-----------------|------|
| Server-side mods, plugins, data packs (Fabric server mods, Paper/Spigot plugins, datapacks) | Work, because they run on the server and the client only sees the protocol | **F** |
| Vanilla-format resource packs | Supported once the asset pipeline is complete | **S** |
| Client-side Fabric, Quilt, Forge, NeoForge mods (Sodium, Iris, Lithium, minimaps, HUD mods, Mod Menu, ...) | Do not run | **X** |
| Shader packs (OptiFine/Iris GLSL) | The driver takes them as they are, with OpenGL (ADR-0055) | **E** |
| Mods with client and server halves (custom blocks, entities, GUIs via custom payloads) | Server half works; client half does not; players see missing or wrong content | **X** for the client half |
| Frost Native WebAssembly mods | New API, written for Frost Native | **F** (narrow API) |

Frost Classic is the answer for players who need Java mods. The launcher offers both
(ARCHITECTURE.md section 5).

## 2. Why Java mods cannot run on a Rust engine

### 2.1 What a Fabric mod is

A Fabric mod is a jar of JVM bytecode that:

1. **links against Minecraft's classes** by name: `net.minecraft.client.Minecraft`,
   `net.minecraft.world.level.block.Block`, `GuiGraphics`, and thousands more. Frost Classic
   itself does this in `src/client`;
2. **subclasses and instantiates** them (new blocks, entities, screens, renderers);
3. **registers** into Minecraft's registries and Fabric API events;
4. **rewrites Minecraft's bytecode** with Mixins at class-load time.

Fabric Loader (Apache-2.0) is the program that finds mods, builds the class path, sets up a
transforming class loader and hands control to the real game's `main`. It "provides mod
loading facilities and useful abstractions for other mods to use". It does not contain the
game; every mod still needs Minecraft's classes to be present and executing.

### 2.2 What Mixin needs

SpongePowered Mixin (MIT) is "a trait/mixin and bytecode weaving framework for Java using
ASM". Fabric ships its own fork. A Mixin names a **target class and method** and an
injection point inside that method's bytecode (a call, a field access, a return). When the
JVM loads the target class, Mixin rewrites it. Consequences:

- The target must be a Java class with that exact name, method descriptor and, for most
  injection points, the same **instruction sequence** as vanilla. Mods depend on the shape of
  Minecraft's method bodies, not only on its API.
- A Rust engine has no `net.minecraft` classes at all. A Mixin targeting
  `LevelRenderer.renderLevel` has nothing to attach to, and the behaviour it changes (vanilla's
  OpenGL/Blaze3D rendering) does not exist.

This is why Sodium, Iris or Lithium can never be "loaded" by Frost Native: each is a
replacement for parts of Minecraft's Java implementation, expressed as patches to that
implementation.

### 2.3 Approaches that were evaluated

| Approach | How it would work | Verdict |
|----------|------------------|---------|
| **A. Embed a JVM and run the real Minecraft client in it** | Rust hosts a JVM via the invocation API, loads Fabric Loader and Minecraft | Works, but this *is* Frost Classic with a Rust launcher stub. Rust no longer owns the engine. Not "Frost Native". |
| **B. Shim: re-implement `net.minecraft.*` in Java, backed by the Rust engine over JNI** | Mods link against Frost's look-alike classes | **X.** Thousands of classes with matching names, signatures, and method bodies close enough for Mixin injection points. That recreates Minecraft's Java internals, mirrors Mojang's class structure (copyright risk, EULA "Modded Versions"), and every call from mod code into the engine crosses JNI per block or entity, breaking AGENTS.md's JNI rules. |
| **C. Fabric API–only shim** | Support only mods that use Fabric API events, not Mixins or Minecraft classes | **X in practice.** Fabric API's own types expose Minecraft classes (`MinecraftClient`/`Minecraft`, `GuiGraphics`, `BlockState`, `Identifier`). Almost no useful mod uses Fabric API alone. |
| **D. Ahead-of-time translation of mod bytecode to WebAssembly** | Compile a mod's own classes to WASM and map Minecraft calls to Frost APIs | **E with a very low ceiling.** Same mapping problem as B for every Minecraft call, plus Mixins cannot be expressed. Could only work for tiny, self-contained logic. Not recommended. |
| **E. Per-mod native ports** | Re-implement popular features (minimap, keystrokes, zoom) as Frost Native features or WASM mods | **F per feature.** This is what Lunar and Badlion do for their own features. Respect each mod's license and name; implement from behaviour, not code. |

Precedent check: **Sinytra Connector** (MIT) runs Fabric mods on NeoForge. It works because
both loaders run the *same* Minecraft classes, and still maintains jar transformers and Mixin
patches per mod, marking some issues "Not Planned" as "too complex". Cross-engine
translation is a much harder problem than Connector's cross-loader one.

## 3. Loader by loader

| Loader | State in late 2026 (sources in FEASIBILITY.md section 7) | On Frost Native |
|--------|--------------------------------------------------|-----------------|
| **Fabric** | 26.1 is unobfuscated; mods from 1.21.11 and earlier need at least recompilation. New `net.fabricmc.fabric-loom` plugin without remapping. Mods using raw OpenGL must move to Blaze3D (26.2 notes). | X (section 2) |
| **Quilt** | Retired QSL, QKL and Quilted Fabric API in 26.1 ("design of QSL as incompatible with FAPI"); Quilt Loader remains the flagship. | X |
| **NeoForge** | FancyModLoader no longer depends on ModLauncher; own Mixin service with "compatibility levels"; official 26.1 builds. | X |
| **Forge** | Same structural dependency on Minecraft classes and bytecode patching. Current status not re-verified for this study. | X |

Note for Frost **Classic**: the 26.x changes above matter for the open version question
(ADR-0002). They do not change Frost Native's verdict.

## 4. Resource packs (S)

Vanilla resource pack features to support, in order:

1. `pack.mcmeta` with format range, overlays.
2. Block states and block models (elements, rotation, UV lock, multipart).
3. Textures, `.mcmeta` animation, atlas source definitions.
4. Item models (format changed in recent releases).
5. Fonts (bitmap and TTF providers), language files.
6. Sounds (`sounds.json`).
7. Core shaders in resource packs: **E**, because vanilla core shaders are GLSL written for
   Minecraft's own pipeline (section 5).

Packs are read from the instance's `resourcepacks` folder and layered over the user's own
client jar. Pack format numbers are tied to the pinned Minecraft version.

## 5. Shader packs (E)

Built since 2026-12-28, see ADR-0055. The first plan was to translate packs to WGSL or SPIR-V. Packs are written for old
OpenGL and lean on what drivers forgive, so Frost gives them to the driver unchanged and draws the world with OpenGL
while a pack is on.

- `engine/shaders`: reads a pack (zip or folder), its settings, profiles, words and lists of blocks. No graphics.
- `engine/render/src/shaded`: buffers, shadow map, steps and values, after OptiFine's public documentation
  (`shaders.txt`, `shaders.properties`). Iris is LGPL-3.0: its source was not opened.
- Tried so far: our own small pack (`engine/shaders/test-pack`), Complementary Reimagined r5.10.1 and MakeUp Ultra
  Fast 9.6b, all on an Intel HD 630 only. No other pack counts as working before it
  was tried and is named here.

## 6. Frost Native WebAssembly mods (F for v1)

### 6.1 Principles

- **Capabilities, not access.** A mod declares what it needs (HUD drawing, chat read, key
  input, world read of loaded chunks, network send of custom payloads). The user approves.
  No file system, no network sockets, no process access.
- **Coarse calls.** Same rule as JNI: no per-block or per-vertex host calls. A mod gets a
  frame callback with a snapshot struct; world queries are batched.
- **Fair play by default.** No API that reveals information the vanilla client would not
  show (no x-ray, no entity positions outside render). Frost's "preserve vanilla" rule applies.
- **Stable WIT interface**, versioned separately from Minecraft versions.

### 6.2 v1 interface sketch (WIT, design only)

```wit
package frost:mod@0.1.0;

interface hud {
  record text-item { x: s32, y: s32, text: string, argb: u32 }
  draw-text: func(items: list<text-item>);
}

interface game {
  record frame-info { fps: u32, frame-time-us: u32, x: f64, y: f64, z: f64, yaw: f32, pitch: f32 }
  frame: func() -> frame-info;
}

interface input {
  key-down: func(key: u32) -> bool;
}

world frost-mod {
  import hud;
  import game;
  import input;
  export on-frame: func();
  export on-enable: func();
  export on-disable: func();
}
```

### 6.3 Host

- wasmtime (Apache-2.0 WITH LLVM-exception), component model, fuel or epoch interruption so
  a mod cannot stall a frame; per-mod memory limit.
- Mods load from the instance's `mods-native/` folder, never from the network.
- Acceptance: a Keystrokes and an FPS mod written in Rust and compiled to `wasm32-wasip2` run
  with under 0.1 ms per frame at the 99th percentile on the reference PC, **measured** with the
  same method as `docs/PERFORMANCE.md`.

## 7. Embedded JVM: what it is still good for (F)

- Running pure Java libraries (no `net.minecraft`): for example a mod author's existing
  algorithm library, or testing parity against Frost Classic's `src/main` core, which has no
  Minecraft imports by design.
- Running the **official server jar** for singleplayer is better done as a separate process
  started by the launcher than embedded, so a server crash does not take down the client.

Rules if it is ever used: one JVM per process, started lazily, coarse calls only, every call
from Rust wrapped so Java exceptions become Rust errors, no callbacks from Java into Rust per
frame.
