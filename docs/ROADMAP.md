# Roadmap

Milestones are ordered. Scope can change; record changes here and in
`DECISIONS.md`. "Done" means verified by tests or CI, per `PROGRESS.md`.

> **Direction since 2026-12-24 (ADR-0031):** the long-term client is Frost Native, a Rust engine with
> its own milestones in `docs/native/NATIVE_ROADMAP.md` (N0 and N0.1 done, N1 waits for the owner). The
> milestones below belong to Frost Classic, the working Fabric client. Which of its open ones still
> matter is for the owner to decide.

## Milestone 1: Foundation (done)

1. Repository structure.
2. Fabric + Gradle build for Minecraft 1.21.11.
3. Rust native core crate.
4. Working JNI communication with ABI handshake.
5. Graceful fallback when Rust is missing, broken or fails at runtime.
6. GitHub Actions: Windows build, in-game tests.
7. Build instructions.
8. Verified compilation and Minecraft integration.

## Milestone 2: Core module system and configuration (done)

Changed on 2026-12-12 by the owner's Milestone 2 spec (ADR-0014). It replaces
the earlier "client shell" plan, which moves to Milestone 3.

1. Module registry, metadata, categories, lifecycle, dependencies, state, error isolation.
2. Event bus fed by Fabric events and minimal mixins.
3. Settings API: boolean, integer, floating-point, enum, string, colour, keybind.
4. Versioned, atomic, self-recovering JSON configuration with migrations.
5. Profiles: default, create, rename, duplicate, delete, switch, persistent selection.
6. Keybind manager with conflict detection.
7. Modules: FPS, CPS, Keystrokes, Fullbright, Coordinates, with minimal HUD rendering.
8. Tests for all of the above; temporary `/frost` command as control surface.

## Milestone 3A: Standalone launcher (in review)

Added on 2026-12-12 by the owner's specification (`specifications/M3A-LAUNCHER.md`,
ADR-0015). A separate Windows app: instances, settings, hardware and Java information,
and the pages that later features will fill.

Not part of it: Microsoft sign-in, installing or starting Minecraft, live Modrinth or
CurseForge, automatic mod installation.

## Milestone 3B: Minecraft installation engine (in review)

Added on 2026-12-12 by the owner's specification (`specifications/M3B-INSTALLATION.md`,
ADR-0019 to 0021). Installs Minecraft, Fabric, Java and the Frost mod into an instance from
the official servers, with hash checks, the real download queue and repair.

Not part of it: Microsoft sign-in, starting the game, Forge, NeoForge, Quilt, mod search.

## Milestone 3C: Playing in offline mode (in review)

Added on 2026-12-12 by the owner, because the Azure app registration is not available
(ADR-0022, ADR-0023). Starts installed instances with an offline player, shows the game log,
explains crashes and stops the game.

Not part of it: Microsoft sign-in, online-mode servers, skins, Java 8, mod search.

Before a public release: Microsoft sign-in with a licence check and its security review.

## M3C Frost Core V1: measuring performance (in review)

Added on 2026-12-13 by the owner's specification (`specifications/M3C-FROST-CORE.md`,
ADR-0024 to 0026). The owner's spec calls it M3C; it is not the offline-mode milestone above,
which carries the same label. Frame-time statistics, CPU and memory telemetry, a bounded
background monitor, the Java and Rust implementations with benchmarks, an internal API for the
coming Frost Pulse, and a repeatable comparison of vanilla, Fabric and Frost in the real game.
It covers most of Milestone 4 below except the overlay and graph.

Not part of it: the Frost Pulse interface, GPU telemetry, Vulkan, Microsoft sign-in.

## M3C.1 Frost Core performance validation (in review)

Analysed 2026-12-14. The modules suite covered individual and combined modules, Rust versus the real Java fallback, and a rotating camera. PERFORMANCE section 5 records the 65 completed launches, the missing vanilla attempt and corrected findings. Replication on other hardware remains open.

## M3D Frost render-thread optimisation (in review)

Done 2026-12-14: profiling, cached text layout, allocation tests, comparison against the M3C build.
Frost's per-frame HUD allocation fell 48.5%. Next if needed: HUD drawn into a texture and redrawn
only on change (ADR-0028), and width caching.

## Milestone 3: Client shell (Frost UI)

- Frost design system (colors, typography, spacing, motion).
- Settings screen generated from the settings API metadata, with Simple and
  Advanced modes; profile management and keybind editing with conflict display.
- Keybinding to open Frost settings; Mod Menu entry.
- In-game diagnostics page (native core status, versions, module failures, config notes).

## Milestone 4: Performance monitoring and measurement

- Low-overhead frame time, FPS, memory and GC monitor (overlay + graph). The monitor exists
  since M3C Frost Core; the overlay and graph (Frost Pulse) are still to do.
- Reproducible benchmark procedure: done in M3C (`docs/PERFORMANCE.md`, including camera rotation in M3C.1).
  Still to do: a moving camera path with chunk loading, and a second PC.
- Baseline numbers for vanilla and vanilla + Frost: done in M3C for one PC.

## Milestone 5: HUD

- Drag-to-place editor, anchors and scaling for HUD modules (the elements and
  per-element toggles exist since Milestone 2).
- More elements: armor, potion effects, clock, direction. Each individually
  toggleable and styleable.

## Milestone 6: Compatibility

- Test matrix with Sodium, Iris, Lithium, ModMenu and other popular mods.
- CI game tests with the most important combinations.

## Milestone 7: Distribution

- Release builds, versioning, changelog.
- Code signing and updates for the launcher (the installer is there, ADR-0050).

## Later / research

- Server-specific automatic profiles ("Frost Flow").
- Azure app registration and Microsoft authentication: deferred by the owner on
  2026-12-12, milestone not assigned yet. Needs a security review first.
- Rust components where measurements justify them.
- Vulkan experimental backend: research spike only (ADR-0006).
- Additional platforms (Linux, macOS) once Windows x64 is solid.
- Minecraft version strategy beyond 1.21.11 (ADR-0002).
