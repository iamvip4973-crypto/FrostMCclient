# Mod loader compatibility

Status: **N0 research and one working experiment** (2026-12-24). Only Fabric was run. Forge, NeoForge
and Quilt are **design only**. Replaces `MOD_COMPATIBILITY.md` (2026-12-15), whose verdict "Java mods
cannot work outside the real game" is refined here: they cannot work without the real game's
*classes*, but the game does not have to be running.

**Since 2026-12-26** mods for Fabric, NeoForge and Forge run next to Frost, all at once, each loader in a hidden client of its own (ADR-0047). The table is
about the other way, inside of Frost's engine, and is the state of N0.

## 1. Summary

| Loader | Loader itself starts under Rust | Mods written for Frost's API | Existing mods | Recommendation |
|---|---|---|---|---|
| **Fabric** | **Proven** (Loader 0.20.1, unmodified, Mixin 0.8.7) | **Proven** with our own test mods | **Experimental**: loading shown, playing not | First adapter |
| **Quilt** | Not tried | Not tried | Not tried | Second: its loader is a fork of Fabric's and keeps that API |
| **NeoForge** | Not tried | Not tried | Not tried | Third, only with NeoForge's own patched Minecraft classes |
| **Forge** | Not tried | Not tried | Not tried | Last: same problem as NeoForge |

**In N0 no existing gameplay mod was shown to work on the Rust engine** (which ones have been tried since: `docs/PROGRESS.md`). Our test mods prove the
mechanism, not Fabric compatibility.

## 2. How deeply mods depend on Minecraft

Counted from the published jars with `engine/tools/ModSurvey.java` (it reads class files; numbers are
lower bounds, because reflection and access wideners are not counted).

| Mod (1.21.11) | Classes | use Minecraft | extend its classes | Minecraft classes named | Members used | Mixins | Injections |
|---|---:|---:|---:|---:|---:|---:|---:|
| fabric-api-base | 16 | 5 | 0 | 3 | 4 | 0 | 0 |
| FerriteCore 8.2.0 | 48 | 13 | 0 | 11 | 6 | 11 | 9 |
| Frost Classic | 94 | 8 | 0 | 26 | 63 | 4 | 4 |
| ImmediatelyFast 1.14.3 | 117 | 28 | 4 | 69 | 129 | 20 | 32 |
| Lithium 0.21.4 | 687 | 289 | 47 | 270 | 620 | 280 | 410 |
| Sodium 0.8.15 | 1,233 | 451 | 11 | 423 | 974 | 205 | 304 |
| Fabric API 0.141.7 | 1,830 | 831 | 49 | 743 | 1,721 | 430 | 589 |

What follows from it:

- **Fabric API is itself a Minecraft mod** with 430 Mixins. Without Minecraft's classes even its
  smallest module fails: the published `fabric-api-base` is accepted by the loader, then its `Event`
  class throws `NoClassDefFoundError: net/minecraft/class_2960` (kept as a test).
- **Mixins need method bodies.** `@Inject`, `@Redirect` and the rest edit bytecode at an instruction.
  A façade whose method is `native` has none, and Mixin refuses it (kept as a test). A façade with an
  ordinary Java body can be patched, but only Java callers notice.
- So a look-alike `net.minecraft` would need the same classes, members **and bodies**. That is
  rewriting Minecraft in Java, and copying it would be unlawful. **Unsupported, by decision.**

## 3. Fabric

**Proven.** Rust starts the JVM and boots an unmodified Fabric Loader through its public
`GameProvider` interface (`FrostGameProvider`). It finds mods in a folder, reads `fabric.mod.json`,
runs entry points and applies Mixins. The provider calls itself `frost`, not `minecraft`, so mods that
declare a Minecraft dependency are correctly refused.

**Experimental.** With Fabric's own Minecraft provider and the files of an installed 1.21.11, the
loader, 54 mod modules (Fabric API's modules, Lithium, FerriteCore, Sodium, ImmediatelyFast, Frost
Classic) and all their Mixins load inside the Rust process. No mod entry point ran and no game was
played. FEASIBILITY_REPORT.md, experiment 9.

**Not shown.** Running mods' `main` and `client` entry points, state kept equal between Rust and Java,
events firing at the right moment, HUDs, screens, networking.

Expected fit on the real-classes route, by kind of mod (judgement, not measured):

| Kind | Expectation |
|---|---|
| Client logic with events, chat, key binds, simple HUDs | Best candidates |
| New blocks, items, recipes, mobs | Logic belongs on the server (section 7); the client needs their models and screens |
| Screens and menus | Hard: they draw through Minecraft's renderer |
| Vanilla optimisation (Lithium, FerriteCore) | Load, but there is little left for them to speed up |
| Renderers and shaders (Sodium, Iris) | **Unsupported**: they replace what Frost replaces |

## 4. Quilt

- Quilt Loader (Apache-2.0) is a fork of Fabric Loader and contains Fabric Loader's API. The newest
  listed release on 2026-12-24 was a beta, 0.31.0-beta.9.
- Quilt's own libraries (QSL, QKL, QFAPI) are retired as of 26.1, so Quilt mods now mostly use Fabric
  API. A second adapter should be small **if** Quilt's game provider interface still matches. Not checked in code.

## 5. NeoForge and Forge

- Both change Minecraft itself. At their repositories' heads on 2026-12-24 NeoForge carries patches for
  **768** Minecraft source files and Forge for **612**. Their mods call the methods those patches
  add, so vanilla classes are not enough; the classes must be produced on the user's PC by the loader's
  own installer. We must not ship them.
- Both discover mods by annotation (`@Mod`), use an event bus, and transform classes with their own
  class loaders. NeoForge has taken ModLauncher into its own code. Both support Mixin.
- NeoForge and Forge are LGPL-2.1. Loading them unmodified as separate jars is the simple case; any
  copying of code into Frost is not.
- **Unproven:** starting either under our host. Their start-up expects to own the process more than
  Fabric's does. First step when their turn comes: repeat experiment 9 with NeoForge.

## 6. One loader per running game

There is one JVM per process, and each loader patches the same Minecraft classes in its own way, so
two loaders cannot share them. **An instance has exactly one loader.** The unified part of Frost Alloy
is what sits on Frost's side: hosting, handles, events, commands, errors, reporting.

Mixing Fabric mods into NeoForge exists as a mod of its own (Sinytra Connector, MIT). It can be used
as that; Frost should not rebuild it.

## 7. Server and content mods

In singleplayer, run the loader's normal server as a separate Java process
([NATIVE_ARCHITECTURE.md](NATIVE_ARCHITECTURE.md) section 5). There, all four loaders work today
because nothing about them changes. What remains for Frost is what the *client* needs: registries
sent by the server, models from the mod's jar, and screens. Modded handshakes differ per loader.

## 8. Rules for claims

1. "Compatible" is said of a **named mod, version, loader and Minecraft version**, after its features
   were used in a game, with the date.
2. "Loads" is not "works", and is reported as "loads".
3. A test mod of ours is never evidence about other people's mods.
4. The launcher shows a mod without a recorded result as "not tested".

## 9. Sources (read 2026-12-24)

Repositories on GitHub: FabricMC/fabric-loader, fabric, Mixin; SpongePowered/Mixin;
LlamaLad7/MixinExtras; QuiltMC/quilt-loader; neoforged/NeoForge, FancyModLoader;
MinecraftForge/MinecraftForge; Sinytra/Connector. Patch counts: files ending in `.java.patch` in the
tree at the default branch. Mod jars: Modrinth releases already on the reference PC from M3E.
