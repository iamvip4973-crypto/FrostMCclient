# Status of Frost Native

The native Rust client in `engine/`. Frost Classic (the Fabric mod) is in `docs/PROGRESS.md`. Updated 2026-12-28.

## Works, and how it was checked

| Part | State | Check |
|---|---|---|
| Loop, ticks, commands, events (`core`) | N0 | unit tests |
| Frost Alloy: embedded JVM, Fabric Loader, one test mod (`alloy`, `java`) | N0 | unit tests |
| Block facts from the user's Minecraft (`prepare`) | 37,840 states | run on 26.1.2, 26.2, 26.3, 26.4 and 26.4.1 |
| Joining a vanilla server, chunks, light, block changes (`net`, `world`) | done | 329 chunks from a local vanilla 26.4.1 server; 5 placed blocks compared by name and properties |
| Block models, textures, biome colours (`assets`) | all 37,840 states in 0.9 s | unit tests, `examples/bake.rs`: no missing texture |
| Drawing the world (`render`, `client`) | terrain, water, plants, light, fog, sky, clouds, rain, creatures, items, particles | unit tests, pictures from a vanilla server |
| Playing (`physics`, `client`) | walking, swimming, riding, gliding, sneaking, mining, placing, fighting, eating, dying, all container windows, chat, scoreboards, books, signs, maps | scripts against a vanilla 26.4.1 server |
| Sound | effects, music, surroundings | the list of what was played, not by ear |
| Worlds on this computer | made, played, paused, saved, changed, removed, copied from Minecraft; run by Minecraft's own server | scripts, pictures; Frost killed: nothing lost |
| Worlds without Java (`server`), on request | building and survival on land with ores, trees and plants, with the common animals and monsters: fighting, breeding, experience, mining, crafting, chests, furnaces, health, hunger, saving | `examples/own.rs`, `examples/survive.rs`, `examples/creatures.rs`, `examples/growing.rs`, scripts, pictures |
| Land in Rust (`server`) | shape, water and lava, biomes, covers, large veins of the overworld | 3,335 of 3,388 chunks the same in every block as Minecraft's |
| What creatures do | sit, sleep, eat, roll up, cast, swell; larger or smaller than usual | scripts, pictures of the common ones |
| Fabric mods on the server of own worlds | Fabric API, Lithium, FerriteCore, EntityCulling load and the world can be played | script, server log |
| Mods with new blocks and items, own worlds | shown, placed, broken, in the creative inventory; switched between worlds; the mods' own windows | our own test mod, Farmer's Delight, Ecologics, CC: Tweaked; scripts, pictures |
| The same with NeoForge or Forge (ADR-0060) | blocks, items and windows, one loader for each world | Tom's Simple Storage on NeoForge, Storage Delight on Forge; scripts, pictures |
| Mods that show something | lines on the screen, keys and pages, on servers and in own worlds, through Minecraft's hidden client; 26.1 to 26.4.1 | our own test mod, Xaero's Minimap, Jade, AppleSkin in an own world; scripts, pictures |
| Creatures and special blocks of mods | drawn by the mod, shown by Frost (ADR-0059) | our own test creature on 26.4; unit test, pictures |
| Minecraft's menus on request | the look of all pages; the real pause menu when client mods run | scripts, pictures, a test mod with a button |
| Alloy Resolver | loaders, versions, missing and unfit mods, what runs where, in plain words | unit tests, pages of launcher and game |
| Frost Discover | search, pages of projects, installing with dependencies, updates, removing, undo; in launcher and game | unit tests with a server of our own; searching, icons and pages with the real Modrinth; four real mods and a resource pack installed in the game |
| Resource packs | the player's and those of servers: pictures, models, fonts, sounds, languages | our own test pack, Complementary Reimagined r5.10.1, MakeUp Ultra Fast 9.6b, on an HD 630 only; unit tests, scripts, pictures |
| Shader packs | early: sky, land, water, creatures, hand, weather, shadows and the later steps; pages for the pack's settings | **our own test pack only**; unit tests, scripts, pictures by day, night, in rain and in the Nether |
| Pages of servers | rules, dialogs with fields, links, books with links | vanilla test server, pictures; dialogs before joining unchecked |
| Languages | all of Minecraft, also from right to left, letters of nearly all scripts | scripts, pictures |
| Skins | of players, mannequins and heads, old and new form, capes, own wings, hidden parts, faces for spectators | unit tests, pictures with our own skins; Minecraft's address not yet asked |
| Items in detail | trims, banner patterns, bundles, recipe book, advancements, text displays | scripts, pictures |
| Starting | finds Minecraft, Java and Fabric, reads what it needs at the first start | a folder made of links to a test installation; scripts, pictures |
| From the launcher | instances with 26.1 to 26.4.1 can be played by Frost Native | test that clicks through the built launcher (`npm run e2e:native`) |
| Safe Mode | after a crash or with `--safe`: no resource packs, no shaders, no Java mods; `crash.txt` | a crash on purpose, a killed Frost; scripts, pictures |
| Frost's pages | main menu with ten moving banners, servers with status, Simple and Advanced settings, keys, pause, profiles | pictures of each page |
| Modules | 28, in `modules.rs`: 15 HUD parts with Frost Pulse, display of Minecraft, 10 for the view with freelook and crosshair, toggle sprint and sneak. HUD editor with snapping, grid and preview | unit tests, pictures |

What the directive asks for and how much of it is there: `docs/native/FEATURES.md`. How to test it independently: `docs/native/TESTING.md`. What is missing or simplified: `docs/KNOWN_ISSUES.md`, "Frost Native: the client".

## Tasks

1. [x] Join a local vanilla server, receive chunks
2. [x] Window, input, chunk meshes, textures
3. [x] Movement and collision
4. [x] Breaking and placing blocks
5. [x] Inventory and entities
6. [x] Light, particles, sound
7. [x] Native interface, HUD, modules, profiles
8. [x] Riding, elytra, pistons
9. [x] Singleplayer through a local Java server
10. [ ] Java mods. Done: Fabric mods on the server of own worlds; new blocks and items, HUD, keys and pages (own test mod, Xaero's Minimap, Jade, AppleSkin), windows of mods (ADR-0049); mods for Fabric, NeoForge and Forge at once (ADR-0047); creatures and special blocks (ADR-0059); own worlds with NeoForge or Forge (ADR-0060); sounds, particles and fluids (ADR-0061). Next: what mods draw freely in the world
11. [ ] A world server in Rust instead of Java. Done: land, building, survival, common animals and monsters. Also growing crops and trees, buildings (without strongholds, monuments and mansions), spawners, villagers who work and trade, redstone. Next: a comparison with Horizon (`docs/native/WORLD_SERVER.md`)
12. [x] Benchmark against vanilla, Sodium, the full stack and Horizon

Sign-in, encryption, joining servers with accounts and signed chat are built (ADR-0062, ADR-0063), but not tried with a real account.

After that: SDK, Quilt when it has a version for 26.4.1, and the list of known issues.

## Blocked

- CurseForge in Frost Discover needs a key of the owner and an answer about CurseForge's terms (ADR-0045).
- Playing through the launcher needs Mojang's approval of the app. Mojang refused it on 2026-12-29 (ADR-0064); the owner applies again.

## Performance

Reference PC (i5-7400, HD 630), 12 chunks, 4 launches of each on 2026-12-26, average FPS and 1% low: vanilla 82 and 20, Sodium 111 and 21, full stack 111 and 23,
Horizon 131 and 60, Frost 207 and 44. After ADR-0048, in a second series that day: Horizon 132 and 60, **Frost 230 and 118**. Horizon still needs less memory (1,134 against 1,366 MB), less than half
of the CPU, and shows terrain sooner after a teleport (17 s against 23 s).
Java mods cost no FPS that could be shown, but CPU and about 750 MB. Everything else, and how to read it: `docs/native/FROST_BENCHMARKS.md`.

## Branches

All of Frost's work is one line of commits, so nothing has to be reconciled:
`main` < `develop` < milestone branches of Frost Classic < `claude/project-thread-c9w80d` < `claude/project-thread-rbh0be` (this one).
`main` and `develop` only add merge commits. Apart from the line: `feature/performance-mod-compatibility` (Codex, local). Nothing of
this branch is merged; the owner decides that.

## Run it

```
cd engine && cargo test
cargo run --release -p frost-client     # finds an installed Minecraft 26.4.1; another version: -- --version 26.2
java -cp <client jar and libraries of 26.4.1> engine/prepare/FrostPrepare.java <data folder>     # once, Java 25, only for what follows
cargo run --release -p frost-client -- --jar <client.jar> --data <data folder> --assets <Minecraft's assets folder> --java <java.exe of Java 25> --libraries <Minecraft's libraries folder> --fabric <Fabric Loader's jars>   # opens the main menu; the last three are for own worlds
cargo run --release -p frost-client -- ... --server <host:port> --script orders.txt   # no window; orders: engine/client/src/script.rs
```
