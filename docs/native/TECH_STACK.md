# Native engine: technology choices

Status: **N0 recommendation** (2026-12-24). Versions and licences from the crates.io and GitHub APIs on
that date. Only `jni` was used in code; the rest was judged from documentation. Each dependency gets
its own check when the milestone that needs it starts.

## 1. Libraries

| Candidate | Version | Licence | Verdict | Why |
|---|---|---|---|---|
| **wgpu** | 31.0.1 | MIT/Apache-2.0 | **Use, from N1** | One API over Vulkan, D3D12 and Metal, safe Rust. Its cost against raw Vulkan is unknown for our scenes: measure in N2 |
| **winit** | 0.30.13 | Apache-2.0 | **Use 0.30** | The usual partner of wgpu. 0.31 is in beta; do not start on it |
| **bevy_ecs** | 0.20.1 | MIT/Apache-2.0 | **Not now** | Blocks are arrays, not entities. A client sees hundreds of entities; the generational array of N0 is enough. Revisit if entity updates show up in a profile |
| **Tokio** | 1.55.0 | MIT | **Network only** | Fits sockets. Must never run the game loop or meshing. A client has one connection, so a plain thread is an acceptable alternative |
| **Rayon** | 1.12.0 | MIT/Apache-2.0 | **For meshing, with its own pool** | Its shared pool would let any library take the cores the frame needs. Leave cores for the main and driver threads |
| **jni** | 0.22.5 | MIT/Apache-2.0 | **Use** | Already in Frost Classic. N0 covered starting the JVM, native methods, exceptions and panics |
| **OpenJDK** | 25 | GPLv2 with Classpath Exception | **Use, as a separate download** | Needed by Minecraft 26.x. The exception permits use by programs under other terms; read the licence file of the exact build before shipping one |
| **Wasmtime** | 52.0.1 | Apache-2.0 with LLVM exception | **Later, optional** | The only candidate here that can sandbox a mod. Large; decide when there is a native mod API worth exposing |
| **azalea-protocol** | 0.17.0+mc26.4 | MIT | **Evaluate in N1** | Current protocol in Rust. Young and changing: pin it and keep it behind Frost Network's own types |

Not needed: an async runtime in the core, a scripting language, a plugin framework, a UI framework
(decide in N4), Panama/FFM instead of JNI (the native side would still need JNI to start the JVM).

## 2. Existing projects

What other projects say about themselves is their claim; we ran none of them.

| Project | Licence | What it is | Use for Frost |
|---|---|---|---|
| **Horizon** | LGPL-3.0-or-later (older code MIT) | Minecraft 26.4.1 client in Rust; plays existing worlds and servers; claims 38% more FPS than Java with Sodium on a fast PC | **Not used**, a benchmark reference. ADR-0032 (proposed), HORIZON_EVALUATION.md |
| **Pomme** | GPL-3.0 | Rust and Vulkan client; its README says it is ported line by line from the decompiled game | Do not read its code for ours, do not copy |
| **Azalea** | MIT | Bot library: protocol, physics, world, authentication | Usable parts for network; compare its physics. It carries data generated from Minecraft: review before depending on it |
| **Pumpkin** | GPL-3.0 | Minecraft server in Rust | Knowledge only; copying would make Frost GPL |
| **Leafish** | Apache-2.0 | Rust client, last push August 2024 | History |
| **hypercubed** | None stated | Unfinished 1.21.1 client | No licence means no use |
| **wgpu-mc** | MPL-2.0 | wgpu renderer inside the real game | The alternative that keeps mods; last push June 2026 |
| **Fabric Loader, Fabric API** | Apache-2.0 | Loader and API | Loader used unmodified in N0 |
| **Mixin (Sponge and Fabric's fork), MixinExtras** | MIT | Bytecode patching | Fabric's fork used unmodified in N0 |
| **Quilt Loader** | Apache-2.0 | Fork of Fabric Loader | Second adapter |
| **NeoForge, Forge** | LGPL-2.1 | Loaders that patch Minecraft | Later adapters, unmodified |
| **Sodium** | PolyForm Shield 1.0.0 | Renderer | Do not copy: the licence forbids competing products |
| **Iris** | LGPL-3.0 | Shaders | Do not copy into Frost |

Frost is under GPL-3.0 since 2026-12-28 (ADR-0065). We still take no code of GPL or LGPL projects (AGENTS.md section 5b).

## 3. Minecraft version

Newest release on 2026-12-24: **26.4.1**, which needs Java 25. Recommended target: the newest 26.x at
the start of N1, then stay on it until N3 is decided. Reasons: since 26.1 the game's classes keep
their real names, so Alloy needs no remapping; Azalea's current release is for 26.4.
The probe of experiment 9 used 1.21.11, because that is what Frost Classic supports and what was
installed. **It must be repeated on 26.x.**

Readable names do not change the licence. The rule stays: do not copy or translate Mojang's code.

Mojang's own renderer uses Vulkan by default since 26.4 (reported by the feed-the-mods project; not
checked by us). The comparison for our renderer is therefore current Minecraft with Vulkan, and with
Sodium where it exists, not old OpenGL Minecraft.

## 4. Protocol

- The protocol changes with nearly every release. Support one version at a time. Older servers often
  accept newer clients through their own plugins; Frost does not translate versions itself.
- Offline-mode servers are enough for N1. Online mode needs section 5 first.
- Anti-cheat plugins expect vanilla movement to small fractions of a block. Physics must be
  compared with the real client by recorded movement, which is N3's main risk.

## 5. Authentication

- Microsoft account, Xbox Live, XSTS, then Minecraft services. Mojang reviews applications by hand
  before they may use the Minecraft services. We found this in a mirror of a Mojang help article and
  in the earlier study, and could not open the official page: **confirm before planning on it.**
- The sign-in is built (ADR-0062) and no game starts without it (ADR-0064). Mojang refused the first application on 2026-12-29,
  so it was not tried with a real account.
- Tokens are stored through the operating system's credential store, never in a file or log.
- No way round a licence check, in any client.

## 6. Assets, licensing, distribution

- Textures, sounds, models, language files and `client.jar` are downloaded by the launcher from
  Mojang's servers to the user's PC, as today, and read there. Frost ships none.
- Data tables that only exist in Mojang's code (block shapes, hardness) must be produced on the
  user's PC from their own copy, or written from public documentation. Do not commit generated tables.
- Frost must not look official: "not an official Minecraft product" stays in the launcher.
- Loading Minecraft's classes in our own process, unmodified and from the user's installation, is
  close to what mod loaders do. Whether Mojang's terms accept it in a different client is a **legal
  question for a lawyer before release**, not something this study can settle. Section 5 of the earlier
  `FEASIBILITY.md` lists the terms.
