# Features of Frost Native

The list of the owner's directive of 2026-12-25 ("Final product completion"), and what of it is there. Details and tests: `STATUS.md`, `docs/PROGRESS.md`,
what is missing within a part: `docs/KNOWN_ISSUES.md`.

**Done** means built and checked as described there. **Part** says what is left. **Blocked** needs somebody outside of the code.

| Part | State | What is left |
|---|---|---|
| 1. Audit | done | |
| 2. Frost Alloy: name, resolver | done | |
| 2. Alloy Legacy (Fabric) | part | what mods draw freely in the world; sounds that a mod plays only for the player who uses something; fluids that are not like water. Creatures and fluids were tried with our own test mod only, special blocks with Farmer's Delight |
| 2. Alloy Direct | part | works with our own test mods, not part of the client |
| 2. NeoForge, Forge | part | mods that show something and mods with blocks, one of each kind tried for each loader; own worlds run the mods of one loader at a time (ADR-0060). Models of a loader's own kind |
| 2. Quilt | blocked | no version for Minecraft 26.4.1 yet; no mod tried |
| 2. Loaders together | done | Fabric, NeoForge and Forge at once (ADR-0047); 1.1 GB of memory for each |
| 3. Frost Hooks | part | one function has hooks, and only Alloy Direct uses it (ADR-0046) |
| 3. Alloy Mixin Resolver | done | Mixins of mods inside of a mod's jar are not read |
| 4. Frost Discover in the launcher | done | installing, removing and undoing tried with one real mod |
| 4. Frost Discover in the game | done | browse and installed; installs, updates and undoing tried with real downloads; modpacks are for the launcher |
| 4. CurseForge | blocked | needs a key of the owner and an answer about their terms (ADR-0045) |
| 5. Frost Modules | done | |
| 6. Frost Canvas (HUD editor) | done | |
| 7. Frost Pulse | done | how busy the whole graphics card is, with other programs, is not shown: only Frost's own time |
| 8. Appearance | done | |
| 9. Minecraft itself | part | `docs/KNOWN_ISSUES.md` |
| 9. Versions of Minecraft | part | 26.1 to 26.4.1 play (ADR-0058); 1.21.11 and older need a decision of the owner |
| 10. Launcher | part | updates of the launcher itself, code signing |
| 10. Microsoft sign-in | part | in the launcher (ADR-0062); Frost Native uses it for servers (ADR-0063); no real account until Mojang approves the app |
| 11. Benchmark | done | `FROST_BENCHMARKS.md`: one PC, one render distance; NeoForge and Forge not measured |
| 12. Quality, security, licences | part | long tests by a person and with mods, reviews |
| 14. Release candidate | part | a test build for the audit (`tools/release.mjs`, `TESTING.md`); the rows above that say "part" or "blocked" are missing in it |

## Mods that were tried

On Minecraft 26.4.1, with the published files, unchanged. "Works" is what was seen, not more. The client shows the same from `engine/resolver/src/evidence.json`.

| Mod | For | Works | Missing or not tried |
|---|---|---|---|
| Fabric API 0.170.1 | Fabric | own worlds, and next to Frost | drawing in the world has no effect |
| AppleSkin 3.0.10 | Fabric | food, saturation, exhaustion on the screen | its pictures in the hints of items |
| Jade 26.4.3 | Fabric, NeoForge | name, picture and tool of what is looked at | its settings; contents of chests |
| Xaero's Minimap 26.6.4 to 26.6.7 | Fabric, Forge; NeoForge started only | map, settings, page for waypoints | saving a waypoint |
| AppleSkin, Jade, Xaero's Minimap and Farmer's Delight together | Fabric, on 26.1.2, 26.2, 26.3 and 26.4 | what the lines for 26.4.1 say, apart from waypoints, creatures and moving items | the same |
| Lithium 0.27.1 | Fabric | loads, the world can be played | what it speeds up |
| FerriteCore 9.0.0 | Fabric | loads, the world can be played | what it saves |
| Farmer's Delight Refabricated 26.4-3.6.32 | Fabric | its blocks and items show; a cabinet and the cooking pot open, items move in and out | cooking, farming and other rules |
| Ecologics 2.8.2 | Fabric | its blocks and items show | creatures look like their spawn egg; its new land |
| CC: Tweaked 1.123.0 | Fabric | its blocks and items show, items keep their data, a computer opens and runs a typed command | text on monitors, moving turtles, everything else |
| Tom's Simple Storage 2.13.1 | NeoForge | six blocks and two items show; the storage terminal lists what is in a chest behind it | crafting, networks of cables, filters, the wireless terminal |
| Storage Delight 26.12.22 | Forge | five blocks and two items show; a drawer opens and keeps an item | its other blocks |
| Sodium, Iris, ImmediatelyFast, EntityCulling, Indium, LambDynamicLights, Continuity | all | nothing: they change how Minecraft draws the world, which Frost does itself | |
| **AppleSkin for Fabric + Jade for NeoForge + Xaero's Minimap for Forge** | all three at once | all three show in one session | more than these |

## Minecraft itself

**Yes** was played by script against vanilla 26.4.1 with pictures. Details of what is simplified: `docs/KNOWN_ISSUES.md`.

| Part | State |
|---|---|
| Walking, sprinting, sneaking, swimming, climbing, gliding, riding, boats, minecarts | yes; boats on slime and the camel's delay differ |
| Mining, placing, fighting, eating, dying, sleeping, experience, effects | yes |
| Inventory, crafting, recipe book, all container windows, enchanting, trading | yes; clicks wait for the server |
| Creatures and their looks | yes; 16 kinds with Minecraft's animations, the others simpler |
| Signs, books, maps, banners, heads, beacons, chests, pistons and other special blocks | yes |
| Particles, weather, sky, light, fog, Nether, End, portals | yes; particles limited to 8,192 |
| Sound, music | by the list of what was played, not by ear |
| Minecraft's menus instead of Frost's ("Disable Frost screen") | yes; with client mods the pause menu is Minecraft's own, buttons of mods in the main menu are missing |
| Shader packs | early: chosen and set up in the game (Settings, Shaders), installed from Frost Discover and the launcher; its own resolution setting; light mode that measures and picks settings; keys as in Iris; tried with our own test pack, Complementary Reimagined r5.10.1 and MakeUp Ultra Fast 9.6b on one graphics card (ADR-0055) |
| Resource packs of the player and of servers | yes; animated pictures of blocks and items move, no shaders of resource packs |
| Own worlds: make, play, save, copy from Minecraft | yes, by Minecraft's own server. On request by a server of our own, for building and for survival with the common animals and monsters (fighting, breeding, farming, experience, mining, crafting, chests, furnaces, health, hunger), on land with ores, trees, plants, villages, mineshafts, temples and other buildings, with flowing water and falling sand (`WORLD_SERVER.md`) |
| Multiplayer | vanilla servers without accounts; others not tried |
| Languages, accessibility settings, keys, screenshots | yes |
| Servers with accounts | built, tried on own servers of 26.1.2 to 26.4.1 with a stand-in for Mojang, not with a real account |
| Realms | no |
