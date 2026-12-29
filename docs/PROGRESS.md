# Progress

Newest entries first. Record what changed and the **actual** results of the
checks you ran: command, environment, date, outcome. Never record a result you
did not observe.

---

## 2026-12-29 · A sign-in test that failed on a busy computer (branch `claude/project-thread-kj7b3y`)

The public build of 0be3021 failed in the launcher's Rust tests, its log was not read. On the owner's PC under load `waiting_can_be_cancelled` failed in 25 of 49 runs: it cancelled after 100 ms, before
the first answer. It now waits for that answer. The build shows failed launcher tests as annotations, which need no sign-in to read.
2026-12-29, i5-7400, Windows 10, under load: that group of tests passed 85 of 85 times, all 125 launcher tests twice. Clippy and format are clean.

## 2026-12-29 · Sign-in and corrected pages for the public repository (branch `claude/project-thread-kj7b3y`)

- Merged `claude/project-thread-rbh0be` (4ad07e6). Two decisions have new numbers: open source is ADR-0065, the website ADR-0066.
- The website says that a game needs an account that owns Minecraft, and that Mojang has not approved Frost yet.
- The new libraries are in `docs/native/THIRD_PARTY.md`; no code of theirs or of Azalea is in the repository, so `THIRD_PARTY_NOTICES.md` stays as it is.

Checked on 2026-12-29, i5-7400, Windows 10: `cargo test` in `launcher/src-tauri` 125 passed, `npm test` in `launcher` 39 passed, `npm test` in `website` 3 passed, `npm run check` there without a finding.
Not run again here: the tests of `engine/`, whose code is the same as in 4ad07e6 (268 passed there).

## 2026-12-29 · No play without an account (branch `claude/project-thread-rbh0be`)

- Mojang refused the app. Playing under a made-up name is gone from the launcher, from Frost Native and from test builds (ADR-0064). Offline play after a verified sign-in stays.
- README says first what Frost is, that it is not official, and how the sign-in works.

Checked on 2026-12-29, i5-7400, 16 GB, Windows 10: `cargo clippy` without a warning in both workspaces; `cargo test` in `engine/` 268 passed, in `launcher/src-tauri` 125 passed, 0 failed; `npm test` 39 passed.
Launcher built without any switch: `npm run e2e` 29 steps; `npm run e2e:native` 5 steps: Microsoft gives a code, `game_start` is refused without an account, and `frost-native.exe` started by itself says to start it from the launcher.
Not tried: a game started from the launcher (needs the approval), `npm run e2e:launch` and `e2e:install` after their change.

## 2026-12-29 · Microsoft sign-in, servers with accounts (branch `claude/project-thread-rbh0be`)

- Launcher: sign-in with a code on Microsoft's page, the check that the account owns Minecraft, and offline play after one sign-in (ADR-0062). Private test builds still start without an account.
- Frost Native: encrypted connections, joining servers that check accounts, signed chat (ADR-0063). The launcher hands the sign-in over through the program's input.

Tried on 2026-12-29, i5-7400, 16 GB, Windows 10. **Never with a real account:** that waits for Mojang's approval. Mojang's servers were played by `engine/tools/accounts.mjs`.
Minecraft's own servers of 26.1.2, 26.2, 26.3, 26.4 and 26.4.1 on this PC with `online-mode=true` and `enforce-secure-profile=true`, joined by `engine/net/examples/join.rs`: in each the player came in with the account's id, and 200 of 200 chat messages arrived as signed.
`cargo clippy` without a warning in both workspaces; `cargo test` in `engine/` 267 passed, in `launcher/src-tauri` 126 passed, 0 failed; `npm test` 39 passed.
Private test build: `npm run e2e` 29 steps, one of them the sign-in pages with made-up answers; `npm run e2e:native` 7 steps, one of them asking Microsoft for a real code and cancelling.
The release client starts with a handed-over sign-in, refuses an incomplete one, and shows the token in neither case.
Afterwards the commands: `/say`, `/me`, `/msg`, `/tell` and `/w` were accepted with a signature between those 200 messages, `/execute as @s run say` without one, on the same five servers. Whispering to oneself threw the player out before, because the server counts that message once; fixed.
Not tried: a real sign-in and ownership check, the whole client (not only its connection) on a server that checks accounts, public servers, Mojang's certificates for the chat. A build without `FROST_PRIVATE_TEST` was not made.

## 2026-12-29 · Sounds, particles and fluids of mods (branch `claude/project-thread-rbh0be`)

- Sounds and particles that a mod's blocks and creatures make only in the player's client now reach Frost (ADR-0061). Those that the server sends already worked; the list of missing things was wrong about that.
- Fluids of mods show with their own pictures and do not merge with water.

Played by script on 2026-12-29, i5-7400, 16 GB, HD 630, Windows 10, client without a window, 1280x720, volume 0, pictures looked at and the list of played sounds read, Minecraft 26.4.1, own worlds:
Farmer's Delight 26.4-3.6.32+refabricated with Fabric Loader 0.20.1, published file unchanged: the cooking pot boils and bubbles, 11 puffs of its steam arrived in Frost, the stove has flames and smoke, cabinet and cutting board sound when used. Before the change the pot and the stove were silent and without steam and flames.
Our own test mod, which has a fluid now: it stands and flows with its own two pictures beside water.
Tom's Simple Storage on NeoForge and Storage Delight on Forge show as before.
`cargo clippy` without a warning, `cargo test` in `engine/` 261 passed, 0 failed.
Launcher built with it: `npm run e2e` 28 steps, `npm run e2e:native` 6 steps.
Not tried: fluids of published mods, creatures of published mods that make sounds, the change in the game on 26.1 to 26.4 (Frost's part inside Minecraft compiles for them, and the places it hooks into were looked up there), how loud it is to the ear.

## 2026-12-28 · Own worlds with NeoForge and Forge mods (branch `claude/project-thread-rbh0be`)

- Mods with blocks and items now also run in own worlds with NeoForge or Forge, one loader for each world (ADR-0060). The Mods page says which mods rest.
- Files of mods that begin with a byte order mark are read; a block of Storage Delight was invisible because of it. Mods inside of mods are also found in the place that NeoForge and Forge use.

Played by script on 2026-12-28, i5-7400, 16 GB, HD 630, Windows 10, client without a window, 1280x720, pictures looked at, Minecraft 26.4.1, a new world and the same world opened again, published files unchanged:
Tom's Simple Storage 2.13.1 on NeoForge 26.4.1.5-beta: six blocks and two items show, the storage terminal lists the 20 and 7 items of the chest behind it, names appear under the mouse.
Storage Delight 26.12.22 on Forge 26.4.1-68.0.2: five blocks and two items show, a drawer opens, an item put into it is there afterwards (asked with `/data`).
With Farmer's Delight for Fabric beside it, the Mods page says that Tom's Simple Storage rests, and its world is not opened without asking.
After it the Fabric mods again, in 26.1.2, 26.3 and 26.4: Farmer's Delight, Jade and the map show as before.
`cargo clippy` without a warning, `cargo test` in `engine/` 259 passed, 0 failed.
Launcher built with it: `npm run e2e` 28 steps, after three runs that ran into time limits at different steps while the PC was slow (the limit for one step is now 20 s instead of 5 s); `npm run e2e:native` 6 steps.
Not tried: more than one mod with blocks for a loader at once, servers of others with NeoForge or Forge, mods whose models need the loader, Quilt.

## 2026-12-28 · Java mods on 26.1 to 26.4, creatures of mods (branch `claude/project-thread-rbh0be`)

- Mods that show something now work on 26.1 to 26.3 as well; Frost's part inside Minecraft only fitted 26.4 and 26.4.1.
- Creatures and special blocks of mods are drawn by the mod itself and shown by Frost, in place of their spawn egg or item (ADR-0059).
- Fabric Loader: the newest one with all of its libraries is taken, not the last one by name.

Played by script on 2026-12-28, i5-7400, 16 GB, HD 630, Windows 10, client without a window, 1280x720, pictures looked at, new worlds on Minecraft's own server, published files unchanged, Fabric Loader 0.19.5: AppleSkin 3.0.10, Jade, Xaero's Minimap, Farmer's Delight Refabricated and Fabric API together, in 26.1.2, 26.2, 26.3 and 26.4 each. Seen: the map and its settings, Jade's label with the tool, the cooking pot and its window, cabinet, stove, sign, three items, exhaustion. The exact versions are in `evidence.json`.
Our own test mod in 26.4: its creature with its own look.
Farmer's Delight in 26.4: a tomato laid on the cutting board shows there, drawn by the mod; skillet and written canvas sign show.
`cargo clippy` without a warning, `cargo test` in `engine/` 257 passed, 0 failed.
Not tried: creatures of published mods, 26.1, 26.1.1 and 26.4.1 with this build, servers of others.

## 2026-12-28 · Launcher tests that do not depend on the speed of the computer

The first build of the public repository failed in the launcher's Rust tests. Its log needs a sign-in and was not read. On the owner's PC with one processor core, `a_stopped_installation_goes_on_where_it_was`
failed: it stopped the download after 400 ms, before anything had arrived. It and `cancelling_is_quick_and_the_next_try_continues` now wait for the first bytes (`cancel_when_started`).
Windows 10, i5-7400: all 121 launcher tests pass on one core, and these two passed 169 of 169 times while the PC was busy. Clippy and format are clean.

## 2026-12-28 · Open source under GPL-3.0

- `LICENSE` (GPL-3.0, or later), `LICENSE-EXCEPTION.md`, `THIRD_PARTY_NOTICES.md`, licence fields in all manifests, ADR-0065. The public repository starts from one commit of these files; pushing waits until the owner has made it.
- History searched with patterns: no keys or tokens, no Minecraft files, one private email address in old commits (the reason for the new repository). `cargo metadata --locked` for the three workspaces
  passes. The programs were not built again for this change; `tools/release.mjs` was only checked for syntax.

## 2026-12-28 · Website: newest benchmarks and a roadmap (branch `claude/project-thread-kj7b3y`)

- Merged `claude/project-thread-rbh0be` (bf0b10d); the website's decision is now ADR-0066. Charts, tables and the replay show the series of 27/28 December next to that of 26 December, never mixed.
  New: roadmap, versions, shader packs, light mode. The launcher's picture is cropped above its news.
- `npm run build` passes, `npm test` 3 passed (three tables of the report, 235,661 frames), `npm run check` in Chrome passed at 1440, 768 and 390 pixels. Not tried: Firefox, Safari, a real phone.

## 2026-12-28 · Frost Native plays Minecraft 26.1 to 26.4.1 (branch `claude/project-thread-rbh0be`)

- One Frost Native for 26.1, 26.1.1, 26.1.2, 26.2, 26.3, 26.4 and 26.4.1 (ADR-0058). The launcher offers it for instances with these versions and passes on which one it is.
- Fixed on the way, also for 26.4.1: the key that swaps the hands sent another action to the server, so nothing was swapped.
- 26.1.2 disconnected when a world was opened again: 26.1 and 26.2 write which sections have light in another form. Found in a chunk that failed. After that the read and write code of about 900 network classes was compared between 26.1.2, 26.2, 26.3 and 26.4; no other difference was missing.

Played by script on 2026-12-28, i5-7400, 16 GB, HD 630, Windows 10, client without a window, 1280x720, pictures looked at, Minecraft's own server, in 26.1.2, 26.2, 26.3 and 26.4 each: a new world; bed, chest, pot, banner, signs of all kinds, trimmed armour, five creatures,
items with special data, particles, inventory, advancements; swapping hands, digging, placing, a villager's trades, a horse, damage, chat, the Nether and dying there. A sign written by hand arrived in 26.2 and 26.3 (asked with `/data`). In 26.4.1 swapping hands again.
`cargo clippy` without a warning, `cargo test` in `engine/` 255 passed, 0 failed; launcher `cargo test` 121, `npm test` 39 passed. Launcher built with it: `npm run e2e` 28 steps; `npm run e2e:native` 6 steps with 26.4.1 and 6 with 26.1.2 (`FROST_E2E_VERSION`), the second start of 26.1.2 with Fabric API as the only mod. The first build had packed an older Frost Native, because `stage-native.mjs` looked for the version in a file that no longer says it; fixed.
Not tried: 26.1 and 26.1.1 themselves (same protocol as 26.1.2), servers of others, Java mods other than Fabric API and shader packs on the older versions.

## 2026-12-28 · Light mode, keys for shaders, Discover in the pause menu (branch `claude/project-thread-rbh0be`)

- **Light mode** (button at a shader pack and in its settings): tries lower resolutions and then the pack's lighter profiles in the player's own world, measures each for two calm seconds and keeps the best looking one that reaches 40 frames per second, or the fastest. The old settings can be put back.
- When a pack stays under 30 frames per second after a world has opened or the pack was changed, Frost says so once and offers light mode.
- Keys as in Iris: R loads the pack again, K turns it on or off, O opens the page (from Iris' own guide, not its code). All can be changed.
- Discover in the pause menu. Mods cannot change while a world uses them, so a bar offers to close the world, change the mods and open it again. A new shader pack can be turned on at once, and changed settings can be shown without leaving the page.
- A pack's profile is chosen with arrows; its buttons lay over the description.

Tried on 2026-12-28, i5-7400, 16 GB, HD 630, Windows 10, client without a window, 1280x720, distance 8, one start each (no benchmark): Complementary Reimagined r5.10.1 from 11 to 52 frames per second (Potato, 70 %), MakeUp Ultra Fast 9.6b from 29 to 42 (70 %). Also by script: the warning, cancelling, putting back, the three keys, all three bars. The world was restarted with our own test mod on Minecraft's server.
`cargo clippy` without a warning, `cargo test` 250 passed, 0 failed.
Launcher built with it: `npm run e2e` 28 steps, `npm run e2e:native` 6 steps, installed twice over itself and removed.
Not tried: light mode on servers of others, restarting on such a server, installing a pack from Modrinth followed by "Turn it on" (tried with taking back a removal), other graphics cards.

## 2026-12-28 · Shader packs of others: a crash, missing textures, speed (branch `claude/project-thread-rbh0be`)

- MakeUp Ultra Fast 9.6b had no textures: Intel's driver refuses `attribute int` and `gl_VertexID` before GLSL 1.30. A refused program is tried again with `GL_EXT_gpu_shader4`.
- The owner's "crash" with it: while land loads, one frame hung for 17 to 28 seconds, then the driver reset itself and the picture stood still for good. It comes from the step of the shadows: it hung in 7 of 12 starts of a variant that provokes it, and in 0 of 8 with a `glFlush` after that step. Without the flush the usual version hung in 11 of 52 starts, with it in 0 of 40.
- The OpenGL context now says when a driver gives up; the pack is then started again, and turned off after the third time. Tried by provoking it: it came back in 4 of 4 starts.
- Setting "Shader resolution" (30 to 100 %), shadows in every second frame (not for packs that write in that step), outer faces of the land first. A message while a new look is made ready.

Speed, frames per second, 1920x1080, one view over a forest, distance 8, Frost's own server, three starts each, a pack's usual settings unless named (not a controlled benchmark, no interval):

| Pack | 100 % | 70 % | 50 % |
|---|---|---|---|
| Complementary Reimagined r5.10.1 | 7 | 11 to 12 | 18 to 19 |
| Complementary, its profile LOW | | | 26 to 30 |
| Complementary, its profile POTATO | | 27 to 29 | |
| MakeUp Ultra Fast 9.6b | 14 to 16 | 25 to 26 | 39 to 40 |

At 100 % the other two changes together gave Complementary about half a frame per second (6.5 to 6.9 before, one start).

Checked on 2026-12-28, i5-7400, 16 GB, HD 630, Windows 10, client without a window: both packs in the overworld, Complementary to MakeUp in a running world with the owner's resource packs, MakeUp also under water, in the Nether and the End. `cargo clippy` without a warning, `cargo test` 248 passed, 0 failed.
Launcher built with it: `npm run e2e` 28 steps, `npm run e2e:native` 6 steps, installed twice over itself and removed.
Not tried: other graphics cards, the other profiles, shadows of fast creatures at low frame rates by eye.

## 2026-12-28 · Shader packs, first part (branch `claude/project-thread-rbh0be`)

- Packs of the OptiFine and Iris kind can be installed (launcher, Frost Discover in the game, folder `shaderpacks`), turned on under Settings, Shaders, and set up with their own pages, words and profiles. Design: ADR-0055.
- The launcher no longer refuses them for instances played by Frost Native.

Checked on 2026-12-28, i5-7400, 16 GB, HD 630, Windows 10: `cargo clippy` without a warning, `cargo test` 247 passed, 0 failed; the launcher's `npm run typecheck` and `npm test` (39 passed). Client without a window, with our own test pack:
day, night, rain, the Nether, a chest, torch, glowstone, glass, a cow, a zombie, the hand and the outline of a block; its settings changed on its page. Not tried: packs of others, other graphics cards, how fast it is, the End.
Launcher built with it: `npm run e2e` 28 steps, `npm run e2e:native` 6 steps. Not tried: installing a real shader pack from Modrinth, in the launcher or in the game.

## 2026-12-28 · Weather and all creatures in our own world server (branch `claude/project-thread-rbh0be`)

- Rain, snow, storms and lightning, `/weather`, see `WORLD_SERVER.md`. The client plays thunder, also in worlds of Minecraft's server, where it was silent.
- Our worlds seemed to have a third of the creatures: the server told the client only of those within 96 blocks in all directions. Now it goes by the wiki's table, up to 160 blocks and no matter how deep.
  Counted at the four places of the benchmark after 30 to 60 seconds, one run each: 173, 103, 78, 84 (Minecraft's server 172, 68, 116, 29; ours before 30, 59, 37, 6).

Checked on 2026-12-28, i5-7400, 16 GB, HD 630, Windows 10: `examples/weather.rs` (3 lightnings in 45 seconds of a storm, snow in the mountains, none in the sun), pictures of rain, `cargo clippy` without a warning, `cargo test` 232 passed, 0 failed.
Launcher built with it: `npm run e2e` 28 steps, `npm run e2e:native` 6 steps. Not tried: a whole cycle of the weather by itself in play, thunder by ear.

## 2026-12-28 · Benchmark with our own world server (branch `claude/project-thread-rbh0be`)

- 12 launches in turns, 2 more repeated, i5-7400, HD 630, 16 GB, Windows 10, `bench.py own-runs 12 4 horizon,frost,frost-own`. Table and limits: `docs/native/FROST_BENCHMARKS.md`.
- Against Horizon, Frost with Minecraft's server is ahead in frames and slow frames, behind in memory, CPU and terrain. With its own server it is behind only in CPU, but that server does less than Minecraft's.

## 2026-12-27 · The bare hand, and packs with models of their own (branch `claude/project-thread-rbh0be`)

- The bare arm lay flat and pointed at the middle. Its place at rest is now worked out from a picture of Minecraft 26.4.1 taken for `experiments/` (twelve corners of the skin's pixels and two edges, 0.32 pixels off on average). How it swings is still Frost's own.
- The owner saw creatures without eyes: Fresh Animations takes the eyes out of the pictures and draws them with models in OptiFine's form (`optifine/cem`), which Frost does not have. Pictures of a creature for which a pack brings such a model are now left out, so it looks as Minecraft or the pack below has it.

Checked on 2026-12-27, i5-7400, 16 GB, HD 630, Windows 10, client without a window: pictures of cows, pigs, a zombie, a creeper, an enderman, a horse and an iron golem with the owner's three packs on, and of the hand at rest and while it swings. `cargo clippy` without a warning, `cargo test` 231 passed, 0 failed.
The launcher was built with it: `npm run e2e` 28 steps and `npm run e2e:native` 6 steps passed with the installed copy.
Not tried: the swing side by side with Minecraft.

## 2026-12-27 · Armour in the creative inventory, creatures and arms (branch `claude/project-thread-rbh0be`)

- Creative inventory: number keys, the key for the other hand, the drop key and shift-click work on the own things. Armour goes on and off, only where it fits, one piece at a time. Right click from the hotbar already did it.
- Suggested commands can be clicked; the wheel goes through them.
- "Allow commands" is out of the pause menu again, on the owner's wish. The chat says where to allow them: Worlds, Change.
- Ordinary cows, pigs, chickens, frogs, wolves and cats looked like those of another climate, villagers of the plains like those of the desert, shulkers were white and collars without a dye white. The server leaves out what is usual, and Frost took the first of the list for it.
- The cave spider had no skin, only eyes. Young pigs and chickens in cold and warm places had the grown animal's body.
- Swimming, crawling, a raised trident, a loaded crossbow, a spyglass and a goat horn now have their arms where they belong, seen from outside. Crawling players stood upright before.

Checked on 2026-12-27, i5-7400, 16 GB, HD 630, Windows 10, client without a window, by looking at pictures: about 85 kinds of creatures and 43 young ones in a world of Minecraft's server; the player with sword, food, bow, crossbow, trident, shield, map and potion from inside and outside, sneaking, sprinting, swimming, crawling and gliding.
Armour and clicked suggestions in a world of Minecraft's server and in one of Frost's own. `cargo clippy` without a warning, `cargo test` 230 passed, 0 failed.
The launcher was built with it: `npm run e2e` 28 steps and `npm run e2e:native` 6 steps passed with the installed copy.
Not tried: side by side with Minecraft, the creatures while they move, tamed wolves and cats with their collars.

## 2026-12-27 · Commands can be allowed in a world, Installed in Discover (branch `claude/project-thread-rbh0be`)

The owner's `/gamemode survival` was refused with "Unknown or incomplete command". Cause: "Commands" was off in that world, and Minecraft's server answers then as if there were no such command.

- The chat now says that commands are off and where to allow them. "Allow commands" in the pause menu does it at once (`op @a` to Minecraft's server) and keeps it in the world's `frost.json`. Not for hardcore worlds.
- New creative worlds have commands on, as in Minecraft, unless they are switched off on the page.
- Frost's own worlds suggest how a command goes on, and understand `@s`, the player's name, and `~` in `setblock`.
- Frost Discover in the game has "Browse" and "Installed": mods and resource packs with their switches, removing, updating all and undoing. The pages "Java mods" and "Resource packs" stay.

Checked on 2026-12-27, i5-7400, 16 GB, HD 630, Windows 10, client without a window: refused, allowed in the pause menu, suggestions for `/gamemode s`, then creative, in a new world of Minecraft's server and in one of Frost's own; `frost.json` had `commands: true` afterwards. Installed showed our own test mod and a test pack. `cargo clippy` without a warning, `cargo test` 229 passed, 0 failed. The launcher was built with it: `npm run e2e` 28 steps and `npm run e2e:native` 6 steps passed with the installed copy.
Not tried: "Update all" and "Undo" from the new page (the same buttons as on the old pages), and the pause page that a hidden Minecraft client shows with "Disable Frost screen", which has no "Allow commands"; there it goes under Worlds with "Change".

## 2026-12-27 · Launcher with the new worlds (branch `claude/project-thread-rbh0be`)

The launcher was built again, with the client that has villagers and redstone in Frost's own worlds. The new kind of world is still a choice in advanced mode.

Checked on 2026-12-27, i5-7400, 16 GB, HD 630, Windows 10, with the copy that the installer had put in place: `npm run e2e` 28 steps passed, `npm run e2e:native` 6 steps passed (a window 2.2 s after Play). Installed twice over itself and removed again; the data of the launcher stayed as it was.
Not tried: making one of Frost's own worlds in the copy started by the launcher. It is the same program that was tried without a window.

## 2026-12-27 · Redstone in Frost's own worlds (branch `claude/project-thread-rbh0be`)

What it does, what is different and what is missing: `docs/native/WORLD_SERVER.md`, "Redstone". What a piston moves is now in `engine/world`, used by client and server.

Checked on 2026-12-27, i5-7400, 16 GB, HD 630, Windows 10, seed 1234:

- `cargo clippy` without a warning, `cargo test` 228 passed, 0 failed.
- `examples/circuits` holds: dust, torches, repeaters, comparators, plates, buttons, doors, observers, pistons, hoppers, droppers, dispensers, a note block and TNT did what they should, at the ticks expected (within two, as seen from the client). A clock of two repeaters went on after a restart.
- Two mistakes found by it: repeaters that switch in the same tick had no order, which stopped the clock, and a sticky piston took its block back after a pulse that was too short.
- `creatures` held in eight of eight runs and `survive` in four of four, `growing` and `trade` once each. Before that `creatures` failed often, also with the version before redstone (four of five runs): it shot at a zombie far away, looked for things where they no longer lay,
  and missed a calf when a wild cow walked away. The mistakes were in the test. The one failure of `survive` noted below had the second of these causes.
- A round of these runs had to be thrown away: an old copy of the source, built into the same `target` folder, was taken for the current one. Build old versions into a folder of their own.
- In the client, without a window: dust, repeater, comparator, lamps, a sticky piston that lifts a gold block, TNT that blinks and leaves a hole. A block that starts to move was black for a moment, corrected. Hoppers, dispensers and note blocks were only tried in `examples/circuits`.

## 2026-12-27 · Villagers work and trade in Frost's own worlds (branch `claude/project-thread-rbh0be`)

What it does and what is missing: `docs/native/WORLD_SERVER.md`, "Villagers". Chests in buildings now also have enchanted and worn things.

Checked on 2026-12-27, i5-7400, 16 GB, HD 630, Windows 10, seed 1234:

- `cargo clippy` without a warning, `cargo test` 226 passed, 0 failed.
- `examples/trade` holds: a villager took up work at a lectern, traded up to the third level at the prices shown, opened a door on the way to bed, slept, and had the same offers after a restart.
- `survive`, `creatures` and `growing` hold.
- In the client: a toolsmith with two offers in the trade window. Choosing an offer with the mouse was not tried there, only in `examples/trade`.

## 2026-12-27 · More buildings, and spawners, in Frost's own worlds (branch `claude/project-thread-rbh0be`)

Frost's own worlds now also have shipwrecks, ocean ruins, igloos, ruined portals, buried treasure, mineshafts, desert pyramids, jungle temples, swamp huts and dungeons. Spawners make monsters.

Checked on 2026-12-27, i5-7400, 16 GB, HD 630, Windows 10, seed 1234:

- `cargo clippy` without a warning, `cargo test` 225 passed, 0 failed.
- `examples/buildings`, within 100 chunks: 27 shipwrecks, 36 ocean ruins, 2 igloos, 25 ruined portals, 10 treasures, 163 mineshafts. Within 500 chunks 14 desert pyramids, 21 jungle temples, 9 swamp huts. A second generator gave the same blocks.
- In the client: shipwreck, igloo, portal, pyramid, hut, mineshaft and dungeon look right. Of the jungle temple only a part was visible, and the ocean ruins were too dark to judge.
- Two cages next to the player made cave spiders and skeletons (seen in the server's own output, not in a picture).
- `survive`, `creatures` and `growing` hold. `survive` failed once in six runs: not all things of the dead player were found. It searched only four blocks around, and now searches six. That this was the cause is likely, not proven.
- A new world of 529 chunks was there after 9.8 and 7.4 s (two runs, so no more than a rough number).

## 2026-12-27 · Buildings in Frost's own worlds (branch `claude/project-thread-rbh0be`)

- `engine/server/src/build`: villages, outposts, camps, trail ruins, ancient cities and trial chambers from the plans in the player's own Minecraft, with filled chests and those who live there. The switch for buildings of a new world is respected.
- `examples/buildings.rs` (26.4.1, seed 1234, up to 100 chunks from the middle) found 6 camps, 9 ancient cities, 1 outpost, 2 trail ruins, 29 trial chambers and 5 villages. One village: 4 chests, 6 villagers, an iron golem, two cats. Every 16th chunk of them was made a second time by another server in another state: the same blocks.
- Looked at in the real client, without a window: a village at a cliff and one on a plain, an outpost, a camp, an ancient city, a trial chamber.
- `engine/`: clippy clean, 225 passed, 0 failed. `examples/survive.rs`, `creatures.rs` and `growing.rs` passed again with buildings in the world. Joining a new world took 9.0 and 9.1 s for 529 chunks, without buildings 8.4 and 8.5 s (two runs each). PC: i5-7400, 16 GB, HD 630, Windows 10.
- One of Minecraft's own pools (`ancient_city/walls/no_corners`) names a plan that is not in its files; it is used without it.
- **Not tried:** desert and taiga villages in a picture, looking into chests by hand, trail ruins in a picture. **Not compared** side by side with Minecraft.

## 2026-12-27 · Farming in Frost's own worlds (branch `claude/project-thread-rbh0be`)

- `engine/server/src/play/growing.rs`: crops, stems with their fruit, saplings, reeds, bamboo, kelp, vines, berries, grass, falling leaves, melting snow, sheep that eat grass. Hoes, shovels and axes on blocks, bone meal, picking berries, trampled fields.
  New commands for trying things out: `setblock` and `gamerule random_tick_speed` (until one leaves).
- `examples/growing.rs` (26.4.1) passed: wheat ripe on a wet field, a pumpkin and its stem after the harvest, sugar cane three high, 14 bamboo, grass over the dirt; 14 kinds of trees and a huge mushroom from bone meal;
  all 57 leaves of an oak stayed with its log and fell without it; a stripped log, a path, berries.
- Looked at in the real client, without a window: a field, a cherry tree and a poplar from saplings, bamboo.
- `examples/survive.rs` and `examples/creatures.rs` passed again. `engine/`: clippy clean, 224 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.
- **Not tried:** sheep that eat, trampling, melting, kelp and vines in a running world. **Not compared** side by side with Minecraft, so how long things take is by the known numbers only.

## 2026-12-27 · Animals, monsters and fighting in Frost's own worlds (branch `claude/project-thread-rbh0be`)

- `engine/server/src/play`: `creatures.rs`, `spawn.rs`, `path.rs`, `fight.rs`. The common animals and monsters appear by biome and light, walk, flee, breed, hunt, shoot and explode, leave what Minecraft's own tables say, and give experience.
  Swords, bows and shields. `engine/prepare` now also writes health, speed and damage of each kind (`life.json`).
- `examples/creatures.rs` (26.4.1) passed: two cows had a calf; a killed cow left beef and experience; a sheep was shorn; a zombie bit (20 to 17 health); an arrow of the player hit; a skeleton shot and hit; a creeper took 63 blocks; monsters came at night;
  after leaving and coming back the animals were there.
- Time for a step of the world: numbers and conditions in `docs/native/WORLD_SERVER.md`. Saving held up the world for up to 0.9 s, so a thread of its own writes now; the longest step after that was 32 ms.
- Found on the way: every animal got the look of a warm biome, because the biome was asked for at the wrong place.
- `examples/survive.rs` and `examples/own.rs` passed (529 of 529 chunks after 7.5 s). Animals and monsters looked at in the real client, without a window.
- `engine/`: clippy clean, 222 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.
- **Not tried:** the shield, slimes that split, milking, sun on zombies seen in pictures, a person at the mouse. **Not compared** side by side with Minecraft. The new server is not in the launcher yet.

## 2026-12-27 · Survival in Frost's own worlds, without creatures (branch `claude/project-thread-rbh0be`)

- New worlds run by Frost can be survival, creative, adventure or hardcore, with a difficulty. Mining takes as long as the tool needs, blocks drop what Minecraft's own tables say, tools wear out, things lie on the ground and are picked up.
- Health, hunger, eating, falling, drowning, fire, lava, cactus, suffocating, armour, dying and coming back. Crafting in the bag and at the table. Chests that join, barrels, shulker boxes, three kinds of furnaces.
- `examples/survive.rs` (26.4.1) passed: stone by hand gives nothing, with a wooden pickaxe cobblestone; 12 planks of 3 logs, a table of 4; ten blocks of falling cost 7 health; a golden apple is eaten in 1.6 s; after dying the
  things lay there; two chests became one with 54 slots; iron was baked in 9.8 s; everything was there after leaving and coming back.
- `examples/own.rs` passed as before: 529 of 529 chunks 6.3 s after the start.
- In the real client, without a window: digging with a shovel, the chest, the furnace and falling damage looked at in pictures.
- `engine/`: clippy clean, 218 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.
- **Not tried:** drowning, fire, armour and hardcore in a running world (air and armour have unit tests), a person at the mouse. **Not compared** side by side with Minecraft. **Missing:** creatures, experience, effects.

## 2026-12-27 · Dug caves and canyons in Frost's own worlds (branch `claude/project-thread-rbh0be`)

- `engine/server/src/grow/dig.rs`: tunnels, rooms and canyons. Water and lava that a tunnel lays open begins to flow when the chunk is loaded.
- `examples/grow_check.rs` now also counts what is open at each height (table in `docs/native/WORLD_SERVER.md`). 400 chunks from height -64 to 63: digging opens 264,000 blocks, in Minecraft's world 239,000, with its mineshafts.
  Lava 13,089 to 13,911 (5,979 before).
- Working out what is dug takes 1.1 to 1.4 ms for each chunk. For whole chunks the PC was not quiet: 24.7 ms, later 34 to 37 ms with and without the last change.
- `examples/own.rs`: 529 of 529 chunks, everything built was still there after leaving. A canyon and a flooded cave looked at in the client.
- `engine/`: clippy clean, 215 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.

## 2026-12-27 · Ores, trees and plants in Frost's own worlds (branch `claude/project-thread-rbh0be`)

- `engine/server/src/grow`: reads what grows where from the player's own Minecraft and grows it. The amounts are close to Minecraft's, the places and exact shapes are our own (`docs/native/WORLD_SERVER.md` has the tables).
- `examples/grow_check.rs` (200 chunks next to a world that Minecraft made): coal 17,734 to 18,381, deepslate diamonds 4,648 to 4,575, short grass 6,763 to 7,058. 50 chunks made again in the opposite order were the same. 25 ms for each chunk on one core.
- `examples/grow_shapes.rs`: 36 kinds of trees, mushrooms and rocks against those that Minecraft's server (26.4.1) placed on a flat world.
- `examples/own.rs`: 529 of 529 chunks 7.4 s after the start (6.5 s with bare land); everything built was still there after leaving.
- Pictures from the client in 18 biomes: forest, birch, dark and flower forest, cherry grove, both giant taigas, taiga, meadow, bamboo jungle, savanna, swamp, mangroves, dappled forest, pale garden, ice spikes, snowy taiga, sunflower plains.
- Client and server together, the same script as below, two runs: 40 and 40 s of CPU, memory 490 and 494 MB on average. The runs with bare land had shown 60 and 58 s and 455 and 444 MB. Why the time is lower was not looked into, so this is no gain to speak of.
- `engine/`: clippy clean, 214 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.
- **Not tried:** deserts, badlands and warm oceans in pictures (none near in that world), caves from inside, a person at the mouse. **Missing:** icebergs, fossils, dungeons, desert wells, dug caves, buildings.

## 2026-12-27 · Water flows and sand falls in Frost's own worlds (branch `claude/project-thread-rbh0be`)

- `engine/server/src/nature.rs`: flowing water and lava, buckets, falling blocks, concrete powder, support of torches, rails, doors, signs, plants, snow and others. What was still going on is saved in Minecraft's form.
- Unit tests: levels and corners, the way to the nearest edge, a third source between two, obsidian and cobblestone, a torch without its stone.
- `examples/own.rs` (26.4.1): a bucket of water changed 65 blocks, sand at the side of a tower fell three blocks, all there after coming back. Pictures of both in the client.
- `engine/`: clippy clean, 211 passed, 0 failed.
- **Not compared** with Minecraft block by block; lava, buckets in the client's hand and concrete powder in a real world were not tried.

## 2026-12-27 · Worlds without Java, a first try for players (branch `claude/project-thread-rbh0be`)

- New worlds can be run by Frost's own server: "Run by: Frost (early)" in the advanced mode of the page for new worlds. Off unless chosen. Creative and spectator only, on bare land (`docs/native/WORLD_SERVER.md`, ADR-0053).
- Joining, land, light, placing and breaking, doors, stairs and fences that fit together, inventory, five commands, saving.
- `engine/server/examples/own.rs` (26.4.1, seed 1234, 12 chunks): 529 of 529 chunks 6.5 s after the start, then placed, broke, left, came back: every changed block, the inventory and the light of a torch as before.
- Scripts with pictures in the client: made the world on the page, flew, teleported 3,000 blocks, took logs from the inventory, placed two and broke a block, came back.
- **Found and fixed on the way:** closing Frost's window ended the world before it was saved.
- Client and server together, one script (start, 20 s, teleport, 25 s; 12 chunks), two runs each: 60 and 58 s of CPU against 216 and 217 s with Minecraft's server; memory 455 and 444 MB on average against 887 and 918 MB. **Not a comparison of equals:** Frost's land has no trees, ores, buildings or creatures. The Java program that Frost starts ahead is part of the 60 s; since then it is not started if the last world was one of Frost's.
- `engine/`: clippy clean, 207 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.
- **Not tried:** Minecraft itself opening such a world, or joining such a server; a person at the mouse.

## 2026-12-27 · Land in Rust, the first part of a world server (branch `claude/project-thread-rbh0be`)

- New crate `engine/server`: shape of the land, water and lava, biomes, ground covers and large veins of ore of the overworld, from the player's own Minecraft. Players do not see any of it yet.
- **Compared inside Minecraft's real server** (26.4.1, seed 1234): 3,335 of 3,388 chunks the same in every block, the other 53 differ in about 920 blocks together.
- 131 ms for each chunk at first, now about 10 ms on one core.
- **Tried and left out:** Frost's land in today's Java worlds. 5% less CPU time, no less waiting (`docs/native/WORLD_SERVER.md`, ADR-0052).
- `engine/`: clippy clean, 201 passed, 0 failed. PC: i5-7400, 16 GB, Windows 10.
- **Not there yet:** the server itself, dug caves, trees, ores, buildings, badlands and frozen oceans as they should be, Nether, End.

## 2026-12-27 · Minecraft's menus on request, less memory (branch `claude/project-thread-rbh0be`)

- "Disable Frost screen": main menu, pause menu and all pages with Minecraft's look. Scripts with pictures at 1920x1080 (26.4.1): main menu, worlds, new world, servers, settings, pause menu.
- With a small Fabric mod of our own that adds a button to the pause menu (not in the repository): Escape opens Minecraft's own menu with it, pressing it works, Options opens Frost's settings and Escape
  leads back, Disconnect saves the world and goes back to the list. Until the client for mods is in the world (up to a minute), Escape opens Frost's page.
- **Found and fixed on the way:** Escape did nothing on a settings page that was opened alone.
- The server of own worlds: 16% less memory on average, 26% less at the highest, a later teleport about 2 s sooner, the first ones and the CPU as before. Numbers and what was left out: ADR-0051.
- `engine/`: clippy clean, 196 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.
- **Not tried:** published mods with buttons there (Mod Menu), NeoForge and Forge with it, other languages, other sizes of the window, a person at the mouse.

## 2026-12-26 · Installer for the launcher (branch `claude/project-thread-rbh0be`)

- `node tools/release.mjs` makes `Frost Launcher Setup.exe` (9.3 MB) with NSIS 3.13 (ADR-0050).
- **Found by testing the installed copy:** it did not start (0xC0000135), because `WebView2Loader.dll` was missing next to it. Tests of the build folder could not show that. The earlier test build had the
  same fault wherever the library was not beside it. It is in the installer and in `release/` now.
- **Checked** on Windows 10, i5-7400, 2026-12-26, silently into a folder of its own: installed, installed again over it, uninstalled, each with exit code 0; links on the desktop and in the start menu and the
  entry under Apps gone afterwards, files of others in the folder left alone; the launcher's real data had the same 6331 files and bytes after each step. On the installed copy: `npm run e2e` 28 steps
  passed, `npm run e2e:native` 6 steps passed. The uninstaller's extra question, in a small copy: No keeps, Yes deletes.
- **Not checked:** the installer's windows, a PC without WebView2, Windows 11.

## 2026-12-26 · Published mods with new blocks and items (branch `claude/project-thread-rbh0be`)

- **Tried:** Farmer's Delight Refabricated 26.4-3.6.32, Ecologics 2.8.2 and CC: Tweaked 1.123.0 with Fabric API 0.170.1, all together in one own world, played by script with pictures (22:50 to 23:50). The files came
  from Modrinth, their SHA-512 was checked, and they were deleted afterwards. Before this work no world with them opened.
- **Works now:** the world opens; 234 blocks were placed with commands and looked at; tabs of the mods in the creative inventory; a cabinet opens; the cooking pot takes tomatoes and its window moves a turtle in the hotbar,
  after which Frost's own inventory is right; its recipe book has the mod's recipes, and Frost's own book is full, which it was not before; a computer starts and answers a typed `ls`; a turtle with 500 fuel that was moved in creative mode still has it, as `/data get` says.
- **What it took** (ADR-0049): data packs and registries of mods while Frost reads their facts, a length in front of the mods' own item data, Fabric's question for the versions of mods, windows of mods in
  Minecraft's client next to Frost, and items in place of what only a mod can draw.
- **Not tried:** cooking, farming, new land with these mods, peripherals and moving turtles, playing for long, a person at the mouse. Frame rates with them were not measured.
- `engine/`: clippy clean, 195 passed, 0 failed. The facts of Minecraft without mods are the same as before, file by file. PC: i5-7400, 16 GB, HD 630, Windows 10.

## 2026-12-26 · Cancelling a world's start or copy (branch `claude/project-thread-rbh0be`)

- "Cancel" (or Escape) while a world of this computer starts, and next to a world that is being copied from Minecraft. Script with pictures (22:21, own world): cancelled one second after opening, back on the list of
  worlds within 16 seconds, no way into the world afterwards. Stopping a copy is covered by a unit test only, its button was not pressed.
- `engine/`: clippy clean, 192 passed, 0 failed. The launcher and the test build do not have this yet.

## 2026-12-26 · Long test in an own world (branch `claude/project-thread-rbh0be`)

- 55 minutes by script (21:22 to 22:18, hidden window, 12 chunks) on the build of commit `d2786a2`: flights through all three dimensions, summoned creatures, lightning, windows, items. It ended in the normal way, no crash
  report. Looked at every 30 seconds: the game took 150 to 500 MB and did not grow over time, handles stayed at 250 and threads at 8; the server took 0.8 to 1.6 GB, at the end 965 MB. The server said once that it could not keep up.
- Not covered: a person at the mouse and keyboard, mods, other PCs.

## 2026-12-26 · Less memory, faster slow frames (branch `claude/project-thread-rbh0be`)

- **Benchmark** (`docs/native/FROST_BENCHMARKS.md`), 19:21 to 20:16, build before, build after and Horizon in turns, 4 launches each: FPS 204.9, 229.7, 131.7; 1% low 43.4, 117.8, 59.9; memory 2,146, 1,366,
  1,134 MB; terrain after a teleport 29.4, 23.0, 16.9 s; CPU 68, 71, 28%. **The CPU load did not fall.** With VSync, 3 launches each, 51% before and 58% after.
- Changes: priority and Java options of the server of own worlds (ADR-0048), one frame at a time for the graphics card, textures' smaller versions kept, clouds kept between frames, creatures
  that cannot be seen skipped, terrain memory in exact blocks, changes behind the player built when looked at, light that comes out the same no longer builds anything again.
- Pictures of an own world: clouds in all directions, a ghast, a dragon, a happy ghast and a cow at the edges of the picture. Not looked at: beams, ropes and displays, which are always drawn.
- `engine/`: clippy clean, 192 passed, 0 failed. Launcher built again with this client: `npm run e2e` 28 steps, `npm run e2e:native` 6 steps, all passed. PC: i5-7400, 16 GB, HD 630, Windows 10.

## 2026-12-26 · Website: features and benchmarks as sections of their own (branch `claude/project-thread-kj7b3y`)

- After the owner's comment the home page shows Features first (all 28 modules, seven of them to try in the picture, five parts with screenshots, a short list of the rest), then
  Benchmarks with every chart, then what works today. Names and descriptions of the modules are from `engine/client/src/modules.rs`.
- `npm run build` passes, `npm test` 3 passed, `npm run check` in Chrome passed (1440, 768, 390 pixels; now also the switches).

## 2026-12-26 · Website (branch `claude/project-thread-kj7b3y`)

- `website/`: home page and benchmark report, see `docs/WEBSITE.md` and ADR-0066. Not hosted, no download link.
- `npm run build` passes (`tsc` clean). `npm test`: 3 passed. `npm run check` in Chrome: both pages at 1440, 768 and 390 pixels without sideways scrolling, errors or missing files; landscapes, flight
  charts, metrics, HUD demo and the pause button used by script. Not tried: Firefox, Safari, a real phone, a screen reader.
- Work of the page's main thread in headless Chrome, 5 seconds each, one run: landscape at the top 5% while its pictures are painted, then 2%; flight charts playing 33%; the ten small landscapes 41%, then 14%.
  PC: i5-7400, HD 630, Windows 10.

## 2026-12-26 · New worlds appear sooner with VSync off (branch `claude/project-thread-rbh0be`)

- At most 60 frames a second while a world on this computer lacks a third or more of its terrain, so that its server gets the processor (`Shell::is_loading`). Trial, hidden window, 3 launches of
  each build in turns, 16:00 to 16:26: playing in a new world after 35.8 s instead of 48.3 s, three of four teleports 4 to 6 s faster, the forest not (`docs/native/FROST_BENCHMARKS.md`).
- `engine/`: clippy clean, 191 passed, 0 failed. Launcher and test build made again with this client, `npm run e2e:native` 6 steps passed; `npm run e2e` was not repeated, only the client changed. PC: i5-7400, 16 GB, HD 630, Windows 10.

## 2026-12-26 · Benchmark, haze, further clouds and creatures (branch `claude/project-thread-rbh0be`)

- **Benchmark** (`docs/native/FROST_BENCHMARKS.md`): 20 launches, 13:14 to 14:51, average FPS of vanilla 82.1, Sodium 110.6, full stack 111.3, Horizon 131.0, Frost 207.3; 1% low 19.9, 21.2,
  22.9, 59.9, 43.5. With Fabric API and our test mod, 15:11 to 15:39: 202.5 against 205.0 FPS without, more CPU and memory.
- A first series (10:43 to 12:27, Frost 223.1 FPS) does not count. Looking for reasons why it might flatter Frost, we found that Frost drew less than Minecraft: no haze between 0 and 1,024 blocks,
  clouds to 576 blocks, creatures to 64. Now haze as Minecraft's data gives it, clouds to 1,020 blocks, and creatures as far as their size and the view distance allow. Compared with
  vanilla, Sodium and Horizon by pictures at the same four places. Not looked at: animals beyond 64 blocks with the final formula, haze in the Nether.
- The benchmark leaves out frames that were not drawn (there were none) and notes how much terrain was still waiting.
- `engine/`: clippy clean, 191 passed, 0 failed. Launcher built again with this client: `npm run e2e` 28 steps, `npm run e2e:native` 6 steps, all passed. The test build in `release/` is from this state. PC: i5-7400, 16 GB, HD 630, Windows 10. All mods downloaded for this were deleted.

## 2026-12-26 · Fewer stutters over new terrain, Frost in the benchmark (branch `claude/project-thread-rbh0be`)

- **Benchmark:** `frost-client --flight <file>` (`flight.rs`) flies the same four flights, with the same waiting rules, as the driver for Minecraft. `bench.py` has a setup `frost`: a new
  world of the same seed on Minecraft's own server, whose CPU time and memory count as Frost's. **Not measured yet**: every number below is from trials with a hidden window while the PC
  was in use, good for comparing two builds and for nothing else.
- What the trials found, and what was done:
  - Each message about light had 216 sections built again, changed or not. Now only those whose light is another one, and never those of air. After loading a new world: up to
    1,772 sections a second before, 104 or fewer after.
  - The thread that draws lost its processor to the terrain threads and the server. Its priority is now one step higher (Windows). Two pairs of trials in turns, frame time that 99% stay
    under: village 31.7 and 35.4 ms before, 9.2 and 10.1 ms after; mountains 39.5 and 30.8 ms before, 14.7 and 14.8 ms after. With an unlimited frame rate, new terrain takes
    longer to appear for it (village 21 and 24 s before, 28 and 29 s after).
  - Light was worked out anew for each changed block, up to 4 ms for one message about flowing water. Now once for all blocks of a frame, and not at all if light passes the new block
    as it did the old one. The test that compares with starting over now covers this as well.
- What is left of long frames is mostly waiting for the graphics driver.
- `engine/`: clippy clean, 191 passed, 0 failed. Launcher built again with this client, `npm run e2e` passes; `e2e:native` was not repeated. PC: i5-7400, 16 GB, HD 630, Windows 10.

## 2026-12-26 · Hints of items, moving item pictures (branch `claude/project-thread-rbh0be`)

- **Hints** (`hints.rs`) now say everything that Minecraft says of its own items: effects of potions and what they change, fireworks, contents of shulker boxes, songs, horns,
  paintings, templates, beehives, pots, banners, trims, books, fish, dyes, changes of attributes. Compared line by line, with colours, with Minecraft 26.4.1 itself for every plain
  item and 36 with contents; what differed was fixed. After the fixes the 36 were compared again: only spaces between colours and "no colour" against white differ. The hoes,
  spears, rockets and banner patterns fixed last were not compared again.
- What mods write into hints shows (Fabric and NeoForge guests with real mods, pictures). Words that only a mod knows come from the mod. Renamed keys of languages (`deprecated.json`) work.
- Animated pictures of items move (magma, looked at).
- **Long play test** by script: 72 rounds through three dimensions in 29 minutes, no crash, handles and threads steady. Private memory grew from 572 MB after 2 minutes to 783 MB.
  Decoded sounds were kept without limit; now two minutes of sound at most. Repeated with that
  limit, 72 rounds in 28 minutes: 500 MB after 2 minutes, 610 MB at the end, no crash. Whether the rest ever levels off needs a longer test.
- Outlines of stairs, fences and hoppers are one piece (unit test, looked at). A minecart with burning TNT blinks (looked at; how it grows in the last half second was not caught).
  A book was written, signed and read.
- **Launcher:** Fabric API installed from Modrinth through the Discover page, removed, brought back; Frost Native started with it (`npm run e2e:native`, 6 steps). `npm run e2e` 28 steps,
  39 unit tests, backend 121 passed. With `FROST_LAUNCHER_HOME` a launcher may run next to another one, so that these tests do not need the player's launcher to be closed.
- `engine/`: clippy clean, 190 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.

## 2026-12-26 · Security and licence review, real updates (branch `claude/project-thread-rbh0be`)

- **Security**, by reading, from everything that a server, pack or mod sends to what it does. Found and fixed, each a way to freeze or end Frost: translated sentences within
  sentences without end; numbers that are none ("NaN"); a push so strong that billions of blocks were looked at; a chunk of a server with one biome; completions with a negative
  length; a font that refers to itself; the same jar many times within a jar. If the network part ever fails, the game says so and goes back instead of standing still.
  New tests for four of them. Nobody has attacked Frost for real, and there is no fuzzing yet.
- **Licences:** all may be used, see `docs/native/THIRD_PARTY.md`. New: `tools/release.mjs`, which writes them down for each release.
- **Frost Discover with real downloads:** Jade 26.4.1 for Fabric installed with Fabric API, updated to 26.4.3, taken back. Jade for NeoForge next to it was not touched.
- `engine/`: clippy clean, 188 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.

## 2026-12-26 · Mods for Fabric, NeoForge and Forge in one game (branch `claude/project-thread-rbh0be`)

One hidden client for each loader (ADR-0047), a button that gets NeoForge or Forge, and Frost Discover for each loader's mods.

- Real, unmodified mods from Modrinth, together in one session on the local 26.4.1 server, played by script with pictures: AppleSkin 3.0.10 with Fabric API (Fabric 0.20.1),
  Jade 26.4.3 (NeoForge 26.4.1.5-beta), Xaero's Minimap 26.6.7 (Forge 68.0.2). All three show at once; the minimap's settings and waypoint page open over the game.
  Xaero's Minimap alone was also run on Fabric and on NeoForge (memory only for NeoForge).
- Memory of that session, private, after 100 s, one run: Frost 430 MB, Fabric 1168 MB, NeoForge 1144 MB, Forge 1190 MB. It stays there over the last 30 s.
- Installed from the page in the game: NeoForge and Forge, 184 MB together, one minute each at most.
- Found and fixed: Forge stops all its events while it wants to show warnings, so the minimap was empty and leaked 40 MB a second. Java's own
  messages could get between the pictures of the guest and end it. Forge needs a folder for assets.
- `engine/`: clippy clean, 186 passed, 0 failed. PC: i5-7400, 16 GB, HD 630, Windows 10.
- Not tried: a Quilt mod, more than one mod for NeoForge or Forge, own worlds with them. Jade for NeoForge was installed through Frost Discover in the game.

## 2026-12-25 · What had never been looked at (branch `claude/project-thread-rbh0be`)

Played by script in survival mode on the local 26.4.1 server, with pictures: burning, powder snow, a totem that saves, sleeping through a night, a thunderstorm with lightning,
layers of snow, a map and a sword in frames. Found and fixed:

- A click shorter than a tick (50 ms) did nothing with the use key. It counts now (unit test).
- The front of item frames was all wood, and frames of commands hung beside their wall.
- The flames over the view were too small.

## 2026-12-25 · Text from right to left, `/tick freeze`, completions of servers (branch `claude/project-thread-rbh0be`)

- `bidi.rs` puts letters in order (unicode-bidi 0.3.18) and joins Arabic ones by Unicode's list of forms. All languages of Minecraft can be chosen now.
- Looked at on the local server with Arabic chosen: a sign, the chat with colours, a name, the pause menu. Nobody who reads Arabic or Hebrew has checked it.
- Creatures stand still while the server is frozen, go on for `/tick step`; words that a server offers for the chat are completed (this last without a test).
- `engine/`: clippy clean, 183 passed, 0 failed.

## 2026-12-25 · Minecraft's animations for its newer creatures (branch `claude/project-thread-rbh0be`)

- `FrostPrepare` writes down the 74 animations of 16 creatures (`animations.json`, 144 KB, on the player's computer). `poses::moves` says which run.
- Looked at on the local 26.4.1 server: all of these creatures standing, some walking, a camel and an armadillo that lie, a bat that hangs, a warden that comes out of the
  ground. Not looked at: breeze attacks, golems at chests, creakings that attack, diggings of a sniffer.
- `engine/`: clippy clean, 182 passed, 0 failed.

## 2026-12-25 · Frost Hooks and the report about Mixins (branch `claude/project-thread-rbh0be`)

- Frost Hooks (ADR-0046) in `engine/core`, and `BlockChangeHook` for Java through Alloy Direct: change, stop, order, a broken hook stays alone.
- The resolver reads Mixins. Tool: `cargo run -p frost-resolver --example mixins -- a.jar`. Tried with the files of EntityCulling 1.12.3 (14 changes, 4 to the
  drawing of the world), FerriteCore 9.0.0 (48), Lithium 0.27.1 (500) and Sodium 0.9.4 (113, 68): this reads them, it does not run them.
- Fixed on the way: "Lithium needs mixinextras, which is not there" was wrong, since every loader brings it.
- `engine/`: clippy clean, 181 passed, 0 failed.

## 2026-12-25 · Freelook, crosshair, HUD editor, Frost Pulse (branch `claude/project-thread-rbh0be`)

- Modules: **Freelook** (left Alt, held or toggled; the text says that some servers forbid it) and an own **crosshair**. Everything with a colour can have
  one of its own from red, green and blue.
- HUD editor: grid to stick to, preview, resetting all places, right click opens the options of a part.
- Frost Pulse: milliseconds of the graphics card (its own clock, only while shown), graphics memory that Frost has taken, processor and memory of Frost and
  of its Java programs, chunks loaded and arriving, faces drawn. What a computer does not tell is "n/a".
- `engine/`: clippy clean, 175 passed, 0 failed. Looked at (i5-7400/HD 630, Windows 10, local 26.4.1 server, 1280x720): all of it but the toggled and
  inverted Freelook, and the Java line with its new share of the processor.

## 2026-12-25 · Frost Alloy, Alloy Resolver and Frost Discover (branch `claude/project-thread-rbh0be`)

- Frost Bridge is called **Frost Alloy** everywhere (ADR-0044).
- **Alloy Resolver** (`engine/resolver`): reads Fabric, Quilt, Forge and NeoForge mods, finds what is missing, does not fit or conflicts, says what helps, and
  where a mod runs. States of mods come from `evidence.json`.
- **Frost Discover** (`engine/discover`, ADR-0045): searching and filtering, pages of projects with pictures, versions, installing with what is needed, updates,
  switching, removing with a warning, undo, and in the launcher modpacks. Launcher and Frost Native change the same folders with the same code.
- In Frost Native: new entry "Discover" in the main menu, buttons on "Java mods" and "Resource packs". The files that the launcher looks after are not changed.
- Looked at (i5-7400/HD 630, Windows 10, real Modrinth, 1280x720): lists of mods and packs, a search, three pages of projects, CurseForge's notice; with our own test mods: switching off,
  removing, undoing, "Update all" without a result. **No real mod or pack was downloaded.**
- Launcher: typecheck clean, `vitest` 39, `e2e/run.mjs` 28 steps (before the last changes of styles). Backend: `cargo test` 121. `engine/`: 174 passed, 0 failed.

## 2026-12-25 · Moving banners, also in Frost Native (branch `claude/project-thread-rbh0be`)

- **Launcher:** all ten banners move, a loop of six seconds with 48 pictures: aurora, water, stars, loose snow, blizzard, clouds, corona, smoke, windows, glints on ice.
  Every picture is painted once and then only shown again. They stand still in a window that is not in use, with reduced motion, and with "Moving banners and snow" off
  (the setting that was "Snow on the home page").
- **Frost Native:** the same ten scenes behind its main menu, with arrows for the scene and "New landscape". Setting "Moving banner" (Video, Advanced).
  Started from the launcher it wears the banner of the instance. The latest choice counts, but a choice made in Frost does not go back to the launcher (ADR-0043).
- **A new launcher now brings its Frost Native by itself** at the next Play. Before, the instance had to be installed again. A program that somebody changed is not replaced.
- Same picture on both sides: `launcher/src/art/scene.check.json` holds checksums of 30 pictures. `npm test` and `cargo test` both compare with it, and both match.
- Processor use of the launcher with all its WebView processes (release build, i5-7400, 1180x700, one run of 6 s each after the first loop, share of **one** core): home 9.0% moving, 0.0% still;
  list of 8 instances 15.0% moving, 0.2% still. Memory 163 to 183 MB moving, 167 to 169 MB still. Frost Native's menu was not measured.
- Pictures looked at: all scenes at three moments, launcher home and list, Frost Native's menu with aurora, cabin, icebergs, blizzard, citadel. The movement was seen as
  single pictures, not as a film. Replacing an older Frost Native was tried with real programs: installed with the launcher of the entry below, played with the new one, which put its own Frost in place and passed the banner.
- Launcher: typecheck clean, `vitest` 36, `cargo test` 121, `e2e/run.mjs` 26 steps, `e2e/native.mjs` 5 steps, which now also checks the banner that Frost gets. `engine/`: 153 passed, 0 failed.

## 2026-12-25 · Launcher: Frost Native started by click (branch `claude/project-thread-rbh0be`)

- New test `launcher/e2e/native.mjs` (`npm run e2e:native`): makes an instance with 26.4.1, switches Frost Native on, installs it, plays, stops, plays again, and checks that
  `frost-native.exe` is what runs. 5 steps passed (built launcher, i5-7400, Windows 10). Libraries and assets were copied from an installation on this PC and only checked by the
  launcher, so **a download of the whole version was not tried**. Its first version forgot the switch and started Minecraft; the picture showed it.
- The installed Frost Native then read its facts and opened its menu and "Worlds" (script, pictures looked at). No world was opened from it.
- Launcher: typecheck clean, `vitest` 35 passed, `e2e/run.mjs` 26 steps passed. `cargo test` not run again, its code has not changed.

## 2026-12-25 · Frost Native: what creatures do (branch `claude/project-thread-rbh0be`)

- New: `client/src/poses.rs`. Sitting wolves and cats, sleeping foxes, lying camels, eating horses, rolled-up armadillos, creepers that swell and flash, evokers that cast,
  their fangs, crossed and free arms of illagers, spikes and beam of guardians, villagers in bed, goats with one horn, and others.
- Creatures and the player larger or smaller than usual (attribute `scale`), with the eyes at the right height. Swift Sneak, Depth Strider, Soul Speed and dolphin's grace change the speed.
- Particles and sounds for more of what the server says about creatures (hits, hearts, broken items, thrown eggs and snowballs).
- Checked on the test server (vanilla 26.4.1, i5-7400/HD 630, Windows 10) by scripts; pictures looked at of all that is named in the first line, of sheep at half and double size and of
  the player at half size. Found by them and fixed: all goats had lost their horns. **Not looked at:** other poses in `poses.rs` (frog, sniffer, warden, turtle, bee and more),
  the new particles and sounds; the four speeds have unit tests or none, and were not compared with Minecraft.
- `cargo test` for all of `engine/`: 150 passed, 0 failed; clippy without warnings.

## 2026-12-25 · Frost Native: three published mods that show something (branch `claude/project-thread-rbh0be`)

Tried together with Fabric API 0.170.1 in an own flat world, 1280x720, by scripts without a window; pictures looked at. The files came from Modrinth with
the owner's permission, matched its SHA-512 sums, and were deleted after the test.

- **Xaero's Minimap 26.6.4:** ground, creatures as dots, directions and position; its pages for a new waypoint (B) and settings (Y) open. Not tried: saving a
  waypoint, waypoints in the world (Frost does not show what mods draw there), clicks in its pages.
- **Jade 26.4.3:** name, picture and tool of a block, name and health of a cow. Not tried: its settings, contents of chests.
- **AppleSkin 3.0.10:** what the held food restores, saturation, exhaustion. Not there: its lines in the hint of an item, because the inventory is Frost's.

What was wrong in Frost and is fixed:

- Mods that add status effects, particles or sounds but no blocks or items were not read, so Frost left the world ("things of mods that Frost does not have").
  Things that a mod registers in its start for servers are read too.
- Minecraft's client was sent into the game before Fabric had compared its numbers. Its answer came too late and it lost the connection after a second or
  two. The relay now waits for the answer (test in `relay.rs`).
- Minecraft's own death page and its picture for loading lay over Frost's.
- The pictures of mods lay behind Frost's hearts and hotbar; now they lie over them, but behind Frost's pages.
- What mods add after hearts, food, armor, air and the hotbar was left out together with Minecraft's own icons.

`cargo test` for all of `engine/`: 150 passed, 0 failed; clippy without warnings (i5-7400, Windows 10; includes unfinished work on creatures that is not in this commit).

## 2026-12-25 · Frost Native: screenshots, addresses that point elsewhere (branch `claude/project-thread-rbh0be`)

- F2 (a key that can be changed) saves a PNG file in `screenshots` in Frost's folder and says its name in the chat. Not on Frost's own menu pages. Checked by a script and once in a
  real window; both pictures looked at.
- An address without a port follows its SRV record, asked from Windows (`windows-sys`, no new library). Checked with one public server:
  `hypixel.net` leads to `mc.hypixel.net`, which answers with its status (`cargo test -- --ignored`). Not on other systems than Windows.
- Advancements: key L opens a page with a tab for each group, a tree that can be dragged, hints with what is needed and how much of it is done. What is reached
  shows a note at the upper right (a switch of "Minecraft HUD"). Drawn from Frost's own layout with the game's frames and items. Checked on the test server with
  `/advancement grant` and `revoke`; pictures looked at. The first try read the packet wrongly: places come after the conditions, not with the title.
- Book of recipes beside the own window, crafting tables and furnaces: search, "All" or "Possible", those that can be made first, needs in the hint, a click
  lets the server place them (with shift as often as possible), what is missing is shown in red in its places, a note about new ones. Checked on the test server
  with all 1798 recipes: lever, sticks and bread at a crafting table, beef in a furnace; the places shown for bread are those the server used.
- Text displays (floating texts of servers): lines, alignment, background, shadow, opacity. All displays follow the viewer where they should, have their own
  brightness, and move, turn and grow over their time. Checked on the test server with summoned ones; pictures looked at.
- Trims on worn armour and on its icons in the colours of the material, patterns on banners and shields in hands, slots and hints, bundles that show
  what is in them with the wheel choosing what comes out, and a stand that shows the result in the smithing window. Checked on the test server; pictures looked at.
- Resource packs of the player (`resourcepacks` in Frost's folder, archives or folders, Settings > Resource packs): pictures up to 128 pixels for a block, models,
  item models with `custom_model_data`, pictures of the interface of any fineness, languages, fonts with their own letters and spaces, sounds, overlays for versions.
  They are changed in the middle of a game. Checked with **our own test pack** only; pictures looked at, sounds by the list of what was played.
- Resource packs of servers: Frost asks once for each server, downloads, compares the SHA-1, keeps the last ten, puts them on before the world appears, takes them off
  after leaving. Checked with the test server and a file from this computer: accepted, joined again without a second download, refused where it was required (the server
  sent the player away with its reason). HTTPS checked with one public address (`cargo test -- --ignored`). Not checked: a public server's pack, several at once.
- Rules of a server (code of conduct): shown before the game, asked once for each text, and the server hears of it. Seen with the test server.
- Watching through another entity (`/spectate`, or a click as a spectator) and leaving it by sneaking; clouds of lingering potions and dragon's breath. Pictures.
- Dialogs: text, items, all four kinds of fields, buttons in columns, links of the server and further dialogs in the pause menu, quick actions on G. Clicking and
  pointing at words in books. An address is opened only after a question. There is always a button for leaving, because a server can show pages without a way out.
  Seen with the test server: fields filled into a command arrived. Data for plugins (`custom`) was sent and the server went on; nothing there answers it. **Not checked:**
  dialogs before the game has begun, and waiting for the server's answer, because a vanilla server does neither.
- Saved hotbars: V and a number keeps the hotbar, X and a number brings it back (creative), with their page in the creative inventory. They are kept by name in
  `hotbars.json`. An enchanted, named sword came back after a restart of Frost.
- Recipe book: tabs for the categories, recipes of one group in one place (right click shows all), marks on new ones that go away when pointed at.
- Fixed: whoever left a server while dead never came back in, because servers send no chunks to dead players. Now the death page is shown and respawning works.
- Languages of Minecraft with a page to choose one (Settings), and letters of nearly all scripts from the player's Unifont, also in Frost's own pages. Seen with the
  test server: Japanese and German; Russian, Chinese, Greek, Hindi and Korean in chat; a floating text.
- Frost starts without arguments: it finds Minecraft 26.4.1, its libraries, its Java and Fabric Loader in `.minecraft` or in the folder of Frost's launcher, and reads
  the facts out of Minecraft at the first start (about 30 s on the reference PC) behind its own page. Tried with a folder like the official launcher's, made of
  links to the files of the test installation: first start, second start, a new world; the facts are the same as those of the script. Without Minecraft a small window says
  what to install; without Java there is a page with the reason. **Not checked:** a real installation of 26.4.1 by either launcher.
- Safe Mode: when the last Frost in the folder crashed or was cut off, the next one starts without the player's resource packs and Java mods and says so in the main
  menu, with a button to leave it; `--safe` asks for it. A crash writes `crash.txt` (reason, place, versions, time) and says so in a window. Tried with a crash on
  purpose, with leaving Safe Mode, and with killing Frost; pictures viewed. **Not checked:** the window with the message, and Safe Mode with Java mods on.
- The menu of a spectator: the number keys, the wheel and the key for picking blocks open it, choose and go to a player, also by team; the wheel changes the speed of
  flying while it is closed. Tried on the test server with three players, pictures viewed.
- Skins of players, mannequins and heads (blocks, items, in slots), the old form with 32 lines, capes, own wings, parts that players hide, faces in a spectator's menu (ADR-0042).
  Checked on the test server with our own pictures laid into the cache, and the download with a server on this computer; pictures looked at. Not checked: Minecraft's address.
- Frost Pulse, a part of the HUD (Advanced): a bar for each of the last 120 frames, what ticks, picture and waiting for the graphics card take, the world in the graphics card,
  ticks of the server in a second, memory of the Java programs. All values are measured while it is shown. Checked in an own world with mods; picture looked at.
  The window's title no longer shows numbers.
- The launcher can start Frost Native for instances with Minecraft 26.4.1 (ADR-0041). `cargo test --locked` in `launcher/src-tauri`: 121 passed; `npm test`: 35 passed; clippy and
  typecheck clean. The start command was run by hand, with a folder made of links in place of the launcher's library. **Not checked:** the start by a click in the launcher and a real
  installation of 26.4.1 by it (`npm run e2e` needs the screen, which was in use).
- Enchanted items and armour have Minecraft's moving pattern; names and text displays that ask for it are seen through walls; the colours of the sky and the fog
  change softly between biomes. Pictures from the test server looked at, except for the biomes.
- Worlds of Minecraft (`saves`) can be copied into Frost, with the player's things. The original is only read, and refused while Minecraft plays it. Name, mode,
  difficulty and commands of a world can be changed. A player who changes their name keeps their things (`player.txt` in the world). Checked with a world
  laid into such a folder: copied, opened under two other names, changed from creative and normal to survival and hard; the saved files say the same.
- Compared all messages that a vanilla server can send with those that Frost reads, and added what was missing: statistics (a page in the pause menu), the bar with the
  directions of other players, leads, changed biomes, the server's view distance, `/tick rate`, being turned to a place, and being sent to another server with its cookies.
  Compasses, lodestone and recovery compasses and clocks point where they should; before, they always stood still. Checked on the test server, pictures looked at.
  Seen by a script only: the change of the server (to the same one). Not checked: cookies, the bar with real players far away.
- The End portal and gateways with their stars, two shades of swamp grass, light from below in the Nether, a spectator's view as an enderman. Pictures looked at.
- `cargo test --locked --workspace`: 148 passed, 0 failed. `cargo clippy --workspace --all-targets -- -D warnings`: clean.

---

## 2026-12-25 · Frost Native: mods that show something (branch `claude/project-thread-rbh0be`)

- New: `engine/guest`, `client/src/guest.rs`, `net/src/relay.rs`, `render/src/overlay.rs`, a client part of our own test mod. ADR-0039.
- Windows 10, i5-7400, HD 630, Java 25.0.1, Minecraft 26.4.1, Fabric Loader 0.20.1, Fabric API 0.170.1+26.4.1, 2026-12-25, by scripts, pictures
  looked at, **with our own test mod only**, next to Lithium, FerriteCore and EntityCulling. On a vanilla server and in an own world: its lines on the
  screen show the right place and the block looked at; its key opens its page; two clicks on its button count two; typed text arrives in its
  field; Escape closes it. After leaving and opening the world again the lines are there again.
- What the mod shows followed a turn of the view after more than 2 and at most 7 ticks.
- Cost, `fn/cost.ps1` and `cost2.ps1` (scratch), window 1280x720, 8 chunks, standing still, no limit of pictures, 10 to 12 s each: 308 and 289 FPS
  without mods, slowest frame of a second 9 ms (median). With the four mods, a minute after joining: 268 and 262 FPS, slowest frame 11 and 25 ms, one of
  99 ms; Java 1.2 to 1.5 GB and a quarter of a core. While Java starts (about 45 s) it takes two to three cores. It now has a lower priority: in
  one run each the median of the slowest frames was 12 to 13 ms instead of 22 to 24. Few runs on a PC in use: a first look, not a benchmark.
- The hidden client was ended by force: the world goes on, the chat says so, and the mods start again when joining.
- `cargo test --locked --workspace`: 119 passed, 0 failed. `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- Not tried then: any published mod with a HUD or a page (see the newer entry); a real mouse and keyboard with a mod's page; commands and packets of mods on a real server.

---

## 2026-12-25 · Frost Native: mods with new blocks and items (branch `claude/project-thread-rbh0be`)

- New: `client/src/contents.rs`, `net/src/fabric.rs`, `prepare/FrostPrepareMods.java`, our own test mod in `tools/content-mod`. ADR-0038.
- Windows 10, i5-7400, HD 630, Java 25.0.1, Minecraft 26.4.1, Fabric Loader 0.20.1, Fabric API 0.170.1+26.4.1, 2026-12-25, by scripts, pictures
  looked at, **with our own test mod only** (a lamp, a pillar, a slab, an item, a creative tab), next to Lithium, FerriteCore and EntityCulling:
  its blocks and items are shown with their pictures and names, in the world, in the hand and in the inventory; a pillar was placed and broken;
  the second page of creative tabs works. The mod was switched off and on again between worlds without starting Frost anew.
- The facts that Frost reads with the mod are the same as without it, plus those of the mod: all block ids of Minecraft keep their numbers.
- First opening with a new set of mods: 59 s for a whole script, its waits included. Later openings read nothing.
- Found on the way: a world opened without a mod loses that mod's blocks for good, as in Minecraft. Frost now asks before it does that.
- `cargo test --locked`: 116 passed, 0 failed. `cargo clippy --all-targets -- -D warnings`: clean. Joining a vanilla server still works.
- Not tried: any published mod with blocks or items; creatures, containers, sounds and particles of mods; servers of others with mods.

---

## 2026-12-25 · Frost Native: Fabric mods in own worlds (branch `claude/project-thread-rbh0be`)

- New: `client/src/java_mods.rs` and the page "Java mods". ADR-0037.
- Windows 10, i5-7400, Java 25.0.1, Minecraft 26.4.1, Fabric Loader 0.20.1, 2026-12-25: a world opened with **Fabric API 0.170.1+26.4.1,
  Lithium 0.27.1, FerriteCore 9.0.0 and EntityCulling 1.12.3** together, all unchanged, joined and asked with `/tick query`. The log shows that
  they were loaded and their Mixins applied. What they improve was not measured. Sodium 0.9.4 and ImmediatelyFast 1.18.0 are shown as only for
  Minecraft's own client. A mod with a missing dependency: Frost shows Fabric's explanation.
- Found on the way: with Fabric API the join failed, because Frost was faster than the start of the server.
- `cargo test --locked`: 110 passed, 0 failed. `cargo clippy --all-targets -- -D warnings`: clean.
- Not tried: a mod that adds blocks, items or creatures; the button that opens the folder; Forge, NeoForge and Quilt.

---

## 2026-12-25 · Frost Native: worlds on this computer (branch `claude/project-thread-rbh0be`)

- New: `client/src/worlds.rs`, `engine/solo/FrostServer.java`, pages for the list, a new world and the licence. ADR-0036.
- Windows 10, i5-7400, HD 630, Java 25.0.1, Minecraft 26.4.1, 2026-12-25, by scripts, pictures looked at: a survival world made, played, paused in
  mid-air for 2 seconds without falling, saved, left and opened again at the same place. A flat creative world with commands: `/tp` and
  `/setblock` work. Frost killed 10 seconds after a block was placed: the server ended by itself and the block was there afterwards.
  Server killed: Frost says so and goes on. A removed world is in the recycle bin.
- From the click to standing in an existing world, one run each: 15.5 s at once, 6.8 s after 20 seconds on the page.
- `cargo test --locked`: 108 passed, 0 failed. `cargo clippy --all-targets -- -D warnings`: clean.
- Not tried: hardcore, bonus chest, large biomes, amplified, a given seed in the game, worlds copied from Minecraft, the button that accepts the licence.

---

## 2026-12-25 · Frost Native: riding and elytra (branch `claude/project-thread-rbh0be`)

- New: `physics/src/ride.rs`, `client/src/ride.rs`. The numbers come from the published speeds on minecraft.wiki. The facts file has seats now,
  so `FrostPrepare` must run again.
- Windows 10, i5-7400, 2026-12-25, scripts against a vanilla 26.4.1 server: boat 7.85 blocks/s (published 8.0), horse 9.71, camel 3.885
  walking, nautilus 6.5 in water, elytra with a rocket 33.4 (published 33.5). Pig, strider on lava, happy ghast, minecart on rails and
  riptide work. The pictures were looked at. One early elytra run gave the warning "moved too quickly", later ones did not.
- Found and fixed on the way: a rocket did nothing because the rider's id is sent plus one; wings folded when an old flag arrived late.
- `cargo test --locked`: passed, 0 failed. `cargo clippy --all-targets -- -D warnings`: clean.
- Moving pistons (`client/src/pistons.rs`): 56 random machines of slime, honey and other blocks on the server, 110 movements. Every block
  that the server reported afterwards (498) was already at its place in the client. A player on slime and an armour stand on the server fly
  the same way: 1.51, 2.41, 3.22, 3.93 blocks above the start after 1, 2, 3 and 4 ticks.
- Not tried: a second rider, boats with chests in all sizes, a camel's dash after its last correction.

---

## 2026-12-25 · Frost Native can be played on a vanilla server (branch `claude/project-thread-rbh0be`)

State, tasks and how to run it: `STATUS.md`. Decisions: ADR-0034, ADR-0035. What is missing: `KNOWN_ISSUES.md`.

- New: movement, mining, placing, fighting, inventory and all container windows, creatures, particles, sound, weather, chat, scoreboards, maps,
  Frost's main menu, server list, settings, key bindings, pause menu, 25 modules, HUD editor and profiles.
- Windows 10, i5-7400, HD 630, 2026-12-25: `cargo test --locked` in `engine/`: 99 passed, 0 failed. `cargo clippy --all-targets -- -D warnings`
  and `cargo fmt --check`: clean. Each feature was played by a script (`--script`) against a local vanilla 26.4.1 server, and the pictures
  were looked at. No person has played it yet.
- Not run: benchmark, Frost Classic's tests (no file of it changed).

---

## 2026-12-25 · Frost Native joins a vanilla server (branch `claude/project-thread-rbh0be`)

The owner accepted ADR-0032 and asked for continuous work (ADR-0033). State and next tasks are in `STATUS.md`.

- New: `engine/net`, `engine/world`, `engine/prepare`. Frost Classic is unchanged.
- Windows 10, i5-7400, 2026-12-25: `FrostPrepare` on Minecraft 26.4.1: 16 seconds, 37,840 states. `join 25571 14` against a local
  vanilla 26.4.1 server in offline mode: 329 chunks, no disconnection. Stairs, a lantern and gold blocks placed from the server's
  console arrived with the right name, properties and position. `cargo test -p frost-net -p frost-world`: 8 passed.
- What 26.4 does differently from older descriptions: compression starts with the login options, not with the threshold;
  biomes are sent per block; block ids need 16 bits.

---

## 2026-12-24 · Frost Native N0.1: Horizon evaluation (branch `claude/project-thread-rbh0be`)

Question of ADR-0031: build on Horizon, fork it, or write our own engine. Result: ADR-0032 (proposed) recommends our own.
`src/`, `native/`, `launcher/`, `tools/` and the N0 crates are unchanged. Horizon is not integrated.

- Three documents: `docs/native/HORIZON_EVALUATION.md` (start here), `HORIZON_BENCHMARKS.md`,
  `HORIZON_BRIDGE_EXPERIMENT.md`.
- Two experiments outside the `engine/` workspace: `engine/experiments/horizon-bridge`, `engine/experiments/horizon-bench`.
- Windows 10, i5-7400, HD 630, JDK 25.0.2, Horizon `23f0a20`, 2026-12-24:
  - Horizon built from unchanged source, played in singleplayer and on a local vanilla 26.4.1 server. The owner accepted the
    Minecraft EULA for that test server.
  - Benchmark: 16 clean launches at render distance 12. FPS: vanilla 71.5, Sodium 93.2, full stack 97.0, Horizon 118.5.
    1% low: 17.1, 17.1, 19.7, 51.7. Disturbed runs and two crashes of the full stack are described in the document.
  - Bridge: a Java test mod read 98,304 blocks twice, by call and by shared memory, with 0 differences in 5 rounds, and
    one checked block change was applied. Output in `engine/experiments/horizon-bridge/results/`.
  - Horizon ran 12 minutes through 55 places in three dimensions without a crash.
  - `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked` in `engine/`: clean,
    23 passed, 0 failed. Not run: Frost Classic's own tests (no file of it changed).
- Next: the owner accepts or rejects ADR-0032. N1 does not start before that.

---

## 2026-12-24 · Frost Native N0: Rust-first feasibility (branch `claude/project-thread-rbh0be`)

Branched from `claude/project-thread-c9w80d` (`25055d9`), so it sits on the whole unmerged stack. The
owner changed the direction to a Rust-first client (ADR-0031). `src/`, `native/`, `launcher/` and
`tools/` are unchanged.

- New workspace `engine/`: a loop, tick and command core without dependencies, a bridge that embeds the
  JVM, a Java façade, a host for unmodified Fabric Loader 0.20.1, and two test mods.
- Six documents in `docs/native/`: start with `FEASIBILITY_REPORT.md`. The four documents of 2026-12-15
  are marked as history.
- Windows 10, i5-7400, JDK 25.0.2, Rust 1.100.1 (gnullvm), 2026-12-24:
  - `./gradlew -p engine/java stage`: BUILD SUCCESSFUL.
  - `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings` in `engine/`: clean.
  - `cargo test --locked` in `engine/`: 23 passed, 0 failed (6 core, 9 plain JVM, 8 Fabric and Mixin).
    Three of them assert limits: what does **not** work.
  - `frost-loop`: 99 ticks, 2,699 frames in 5.001 s. `bridge-bench`: three processes, numbers in
    the report, section 3.
  - `minecraft-classes-probe`, by hand with the installed 1.21.11: 54 mod modules loaded, no error.
    No mod entry point ran and no game was played.
- Not run: Frost Classic's own tests (no file of it changed), anything on Linux or macOS. The new CI job
  `engine` had not run when this was written.
- Next: the owner's decision on Horizon and the open points of ADR-0031, before N1.

---

## 2026-12-15 · Frost Native feasibility study (branch `claude/project-thread-c9w80d`)

Branched from `claude/project-thread-bifs9t` (M3E). Documentation only; no code changed.

- Added `docs/native/FEASIBILITY.md`, `MOD_COMPATIBILITY.md`, `ARCHITECTURE.md`, `ROADMAP.md`
  and ADR-0030 (Proposed).
- Sources read on 2026-12-15 (web pages, crates.io API); each is listed in FEASIBILITY section 7.
  Crate versions in the study come from the crates.io API on that date.
- Nothing was built, run or measured. All effort estimates are judgement, marked as such.

---

## 2026-12-14 · M3E Minecraft performance investigation (branch `claude/project-thread-bifs9t`)

Stacked on M3D (`claude/project-thread-envop0`, `04dcc13`), which is on Codex's M3C.1 tooling
branch (`claude/project-thread-wn7t6a`). Windows 10, i5-7400, HD 630, Java 21.0.7 for the game.

- Profiled vanilla (Fabric) and Fabric with Sodium 0.8.15, Lithium 0.21.4, FerriteCore 8.2.0 and
  ImmediatelyFast 1.14.3 in new workload worlds (dense forest, 400 entities, 289 campfires, flying
  at 20 blocks/s, render distance 12 and 20). Largest vanilla render-thread cost with particles:
  particle block collision (53 to 76% of Java samples). Coverage of the four mods checked from
  their mixin lists. Spec: `docs/specifications/M3E-PERFORMANCE-INVESTIGATION.md`.
- Implemented (`feee129`) module `particle_physics`: skip particle collision when every section
  the search reads is air. `./gradlew build -PfrostNative=require`: 138 JUnit tests passed.
  `./gradlew runClientGameTest -PfrostNative=require`: BUILD SUCCESSFUL; "shortcut answered 17564
  of 20000 moves, all identical to vanilla". The first game test run failed because the id
  `particle-physics` broke the module id rule; renamed to `particle_physics`.
- `tools/perf` suite `m3e`, 5 rounds, 60 launches, all accepted (PERFORMANCE section 8): the
  shortcut changed nothing measurable, with or without the optimised mods. A profile with it on
  showed collision still at 39 to 58% plus 8% for the check: searches rarely lie wholly in air.
  **Removed** in the next commit (ADR-0029). The optimised mods gave +30 to +43 FPS ★.
- Kept: workload world phases, flying scenes, `--render-distance`, `--optimised-mods`, Flight
  Recorder setups and `tools/perf/JfrHot.java`.
- After the removal: `./gradlew build runClientGameTest -PfrostNative=require` BUILD SUCCESSFUL
  (2 min 21 s), 132 JUnit tests passed (the 6 shortcut tests went with it).
- `node --test tools/perf/test/stats.test.mjs`: 8 of 8 passed.
- The workload benchmark stopped after 12 launches when the session ended and was resumed with
  `--resume` about 80 minutes later. Codex processes ran on the PC throughout.

---

## 2026-12-14 · M3D Frost render-thread optimisation (branch `claude/project-thread-envop0`)

Stacked on `claude/project-thread-wn7t6a` (`ad677ac`, M3C.1 tooling), which is on
`feature/frost-core` (M3C), on `feature/offline-launch`. The first commit (`2d8a2c9`) is Codex's
M3C.1 analysis from the working copy, carried over unchanged. Windows 10, i5-7400, HD 630.

- Profiled with Java Flight Recorder (`frost-all-jfr`, `tools/perf/JfrAlloc.java`): 65.6% of what
  Frost caused on the render thread was `Language.getVisualOrder` inside `drawString(Font, String)`.
  Frost's module code, event dispatch and JNI allocated nothing per frame. PERFORMANCE section 7.
- Changed: `TextLayoutCache` (core) and `GuiGraphicsCanvas` draw a cached
  `FormattedCharSequence`; `drawLabel` measures once. ADR-0028. No native change.
- `./gradlew build -PfrostNative=require`: BUILD SUCCESSFUL, 132 JUnit tests (7 new) and 12 Rust
  tests passed. One earlier run had `PerformanceMonitorTest.quickRestartsDoNotLeak` time out while
  Minecraft was running for a profile; it passed on rerun with the game closed (KNOWN_ISSUES).
- `./gradlew runClientGameTest -PfrostNative=require`: BUILD SUCCESSFUL (4 min 14 s).
- `tools/perf` m3d suite, 6 rounds, 23 of 24 launches: Frost's extra allocation with all modules
  on in the sky scene fell from 39.03 to 20.09 KiB/frame (−48.5%, ★). Below the 80% goal. No
  confirmed FPS, frame-time or GC change between builds. The PC was not idle (Codex processes ran).
- `node --test "tools/perf/test/*.test.mjs"`: 8 of 8 passed.

---

## 2026-12-14 · M3C.1 Frost Core performance validation

Analysed the saved 2026-12-13 run on Windows 10, i5-7400, HD 630, Node v24.21.0.
Branch `claude/project-thread-wn7t6a`, analysis HEAD `ad677ac`, run HEAD `527de21`.

- `node tools/perf/report.mjs build/perf-modules` printed “65 launches read. Left out: 0.”
  It wrote report.md, results.json and three CSVs. Of 66 logs, r03-vanilla had an agent
  error and no result. Checked 195 scenes against raw timings and core logs. Recomputed
  paired intervals and Holm decisions for all 540 rows. See PERFORMANCE section 5.
- 17 starred rows represent 11 distinct findings after collapsing repeated end-of-launch
  memory readings. No confirmed FPS difference or Rust advantage.
- `node --test "tools/perf/test/*.test.mjs"` passed 8 of 8, zero failed or skipped.
  Reused the existing measurements. No game launches or code changes.

---

## 2026-12-13: M3C Frost Core V1, measuring performance (branch `feature/frost-core`)

Branched from `feature/offline-launch` at `0aadac5`, which is not merged yet (nor are 3A and 3B).
Specification: `specifications/M3C-FROST-CORE.md`. The owner's spec calls it M3C; it is not the
offline-mode entry below. Design: ARCHITECTURE section 6b, ADR-0024 to 0026. All numbers and
methods: PERFORMANCE.md. PC: i5-7400, Intel HD 630, 16 GB, Windows 10 22H2; game on Java 21.0.7;
Gradle on JDK 25.0.2; Rust 1.100.1 (llvm-mingw).

### Works
- **Frame recording:** a mixin at the end of `Minecraft.runTick` writes one `nanoTime` value into
  a lock-free ring (29 ns, no allocation). Pauses, world changes and minimized windows are not frames.
- **Background monitor:** one Java thread, started only while something uses it (`acquire()`),
  updates once per second, stops within 2 s at shutdown, bounded memory everywhere.
- **Statistics:** average FPS and frame time, min, max, 50/95/99/99.9th percentiles, 1% and 0.1%
  lows, variance, stutters, a two-minute history. Java and Rust give bit-identical results.
- **Telemetry:** process and system CPU, working set, private bytes, physical memory, CPU name.
  Native on Windows; the Java fallback fills what the JVM can.
- **Rust core 0.2.0, ABI 2:** analytics behind checked handles (no pointers), telemetry through
  `windows-sys`, no threads, no pinned arrays, all inputs validated. The loader loads the library
  once per process, self-tests the statistics against Java at every start, and deletes extracted
  libraries unused for 7 days.
- **Failover:** a Rust failure in the middle of a session switches to Java without losing the game.
- **For Frost Pulse:** `FrostRuntime.performance()` returns snapshots with all values. The
  developer view is `/frost perf [start|stop|reset]` and `-Dfrost.perf.log=<seconds>`.
- **Measurement tools:** JMH benchmarks (`frostBench`) and `tools/perf`, which compares
  vanilla, Fabric and Frost in the real game with a frame-time agent and paired statistics.

### Results
- `cargo test --locked`: 12 passed. `cargo clippy --locked --all-targets -- -D warnings`: clean.
  `cargo fmt --check`: clean. (2026-12-13)
- `./gradlew build -PfrostNative=require`: successful, 125 JUnit tests in 14 classes, 0 failures,
  including `NativeParityTest` against the real DLL. (2026-12-13, after the last code change)
- `./gradlew runClientGameTest -PfrostNative=require` (2026-12-12): passed. Log: `Rust native
  core active ... (core 0.2.0, ABI 2)`, monitor `FPS 59.8 average, 1% low 58.2, 0.1% low n/a (120
  frames in 2.0 s)`, `analytics rust, telemetry rust, last update took 0.09 ms`. Repeated on
  2026-12-13 after the last code change: passed, `FPS 59.8 average, 1% low 57.1`, 0 stutters,
  0 dropped samples, private bytes 1208 MB, `last update took 0.08 ms`.
- Launcher with the new mod jar (`npm run frost:stage`, `npm run app:build`): `npm run e2e` 26
  steps passed; `npm run e2e:launch` 12 steps passed with the real game, log showing `core 0.2.0,
  ABI 2`. (2026-12-12)
- **JMH** (2026-12-12, PERFORMANCE section 3): Rust statistics 3 times faster than Java at every
  size (62 µs against 199 µs for 3,600 frames); handing over frames costs 238 ns per JNI call, so
  frames go over in batches (986 ns against 1,457 ns for 120); an empty JNI call costs 52 ns; Rust
  telemetry 10 µs. Java telemetry took 50 ms on this PC because of a damaged Windows counter
  database, see KNOWN_ISSUES.
- **Game comparison** (2026-12-13 00:32 to 02:25, 8 rounds × 5 setups = 40 launches, two scenes,
  PERFORMANCE section 4): no launch left out, no frame dropped by the recorder.
  - Frost with modules off against Fabric: −0.001 ms mean frame time in the CPU-bound scene
    (95% interval −0.009 to +0.007 ms). **No overhead detectable.**
  - Frost Core measuring, Java or Rust, against Frost off: all differences inconclusive, within
    ±0.008 ms in the CPU-bound scene.
  - Fabric against vanilla in the CPU-bound scene: +0.011 ms median, +0.025 ms render CPU per
    frame, +0.05 CPU cores. That cost belongs to Fabric.
  - Rust looked better than Java and Frost off at the 99th percentile in the GPU-bound scene.
    Treated as chance, explained in PERFORMANCE.

### Fixed while working
- Two copies of the DLL loaded in one JVM mixed their state ("invalid or closed analytics
  handle"): the loader now loads the bundled library once per process.
- Java's `getCpuLoad` cost 50 ms and failed on this PC: the fallback gives up after 3 failures.
- `tools/perf`: vanilla refused the agent in the default package (signer mismatch), Fabric
  crashed on `Runtime.halt` (0xC0000409), and LWJGL's arm64 natives were missing. All fixed.
- Deleting old native folders stopped at the first locked one; now it skips that folder only.

### Not verified
- CI for this branch had not run when this was written.
- Only one PC, with a still camera. Movement, chunk loading, entities, multiplayer and other GPUs
  were not measured. Frost's modules switched on were not part of the comparison.
- The native telemetry on Linux and macOS (it returns "not supported"; the Java fallback runs).
- A Rust failure in the middle of a real game session (unit tested only).
- Java's system CPU load on a PC with healthy counters.

### Handoff for the next agent (Claude Code or Codex)
1. Read ADR-0024 and ADR-0025, then ARCHITECTURE section 6b. The rules are in AGENTS.md
   ("Performance data"): one sampler, nothing on the render thread but `FrameRecorder`,
   unknown values are NaN or -1.
2. Code: `core/perf/PerformanceMonitor.java` (thread and lifecycle), `nativebridge/*Analytics*`
   and `*Telemetry*` (Java and Rust twins), `native/src/analytics.rs`, `sessions.rs`, `telemetry.rs`.
   Any change to the statistics must stay bit-identical in both languages: `NativeParityTest`.
3. Frost Pulse (next): a screen and HUD element that call `monitor.acquire()` while open and read
   `snapshot()`. Do not add a second sampler or per-frame JNI.
4. Before claiming a performance change, run `tools/perf` (about 2 hours, PERFORMANCE section 5)
   and compare launches in pairs. One launch proves nothing.
5. Merge order: PR 5 (3A), PR 6 (3B), `feature/offline-launch`, then this branch.

---

## 2026-12-12: Milestone 3C, playing in offline mode (branch `feature/offline-launch`)

Branched from `feature/minecraft-installer` at `8aba85b`, which is not merged yet either.
Asked for by the owner, because Microsoft Azure is unavailable and sign-in has to wait.
Design: ARCHITECTURE section 8, ADR-0022 (offline mode) and ADR-0023 (launch engine). The
mod and the native core were not changed. Same PC and tools as the M3A entry.

### Works
- **Play** starts an installed instance, vanilla or Fabric, with the command line from Mojang's
  and Fabric's own files, the instance's memory and Java arguments.
- **Offline player:** a name chosen before the first game and in Settings. The id is the one
  vanilla gives that name offline, so worlds keep their player data. No tokens exist or are stored.
- **Running and Stop:** Stop asks the game to close, so it saves the world. Ending by force is a
  second step. Games keep running when the launcher closes.
- **Game log** while playing, and after a crash the reason when Frost knows it.
- Missing files are noticed before the start and can be repaired from the same dialog.
- The interface says that this is offline mode and that most servers will refuse the player.

### Results
- `cargo test --locked`: 119 passed. `cargo clippy -D warnings`, `cargo fmt --check`: clean.
- `npm run typecheck`: clean. `npm test`: 34 passed.
- `npm run app:build`: successful. `npm run e2e` on the final build: 26 steps passed.
- `launcher/e2e/launch.mjs` on the final build: 12 steps passed with the real game. It reused
  the installations of the first run (`FROST_E2E_KEEP=1`). Observed:
  - 1.21.11 with Fabric Loader 0.20.1 opened its window after 18.9 s (48.4 s on the first start
    ever). The log shows `Setting user: Frosty_1`, `Frost Client 0.1.0-SNAPSHOT initialized
    (native core: rust 0.1.0)`, `Rust native core active`, `Frost modules ready: 5 registered`.
  - A new singleplayer world was created and joined. Stop saved it and the exit code was 0.
  - A wrong Java argument is explained. Two deleted files were found before the start and repaired.
  - Vanilla 1.21.11 starts and can be ended by force. 1.17.1 starts with the Java 16 that Frost
    downloaded. A game survives closing the launcher.
- Two offline ids were compared with Java's own `UUID.nameUUIDFromBytes`: equal.

### Fixed while testing
- A wrong Java argument left `javaw.exe` open behind a message box, which looked like a running
  game. Frost now starts `java.exe` without a console window, which prints the error and ends.
- The log dialog did not stay at the newest line.

### Not verified
- CI for this branch had not run when this was written.
- `npm run e2e:install` and the Gradle tests were not repeated. The mod jar inside the launcher
  was built earlier the same day.
- No server was joined, neither one in online mode nor one in offline mode.
- Versions that need Java 8 were not started. A crash report written by the game itself is only
  covered by unit tests. See also KNOWN_ISSUES.

### Handoff for the next agent
1. Read ADR-0022 first: a public release should need a Microsoft sign-in before offline play.
2. Then `launch/mod.rs` and `launch/command.rs`. Sign-in replaces `launch/player.rs`.
3. `npm run e2e:launch` is the proof with the real game. It opens Minecraft windows and clicks
   in them, so leave the PC alone while it runs. Delete `launcher/e2e/output-launch/home` afterwards.

---

## 2026-12-12: Milestone 3B, Minecraft installation engine (branch `feature/minecraft-installer`)

Branched from `feature/frost-launcher` at `dd4eca3`, which is not merged into `develop` yet.
Specification: `specifications/M3B-INSTALLATION.md`. Design: ARCHITECTURE section 8, ADR-0019
to 0021. The mod and the native core were not changed. Same PC and tools as the M3A entry.

### Before starting
M3A at `dd4eca3` was checked again: `cargo test --locked` 40 passed, `npm test` 23 passed,
clippy, fmt and typecheck clean, release build successful, `npm run e2e` 26 steps passed.

### Works
- **Versions:** live lists from Mojang and Fabric, kept for use without network. Snapshots
  with a setting. A Fabric Loader version can be chosen.
- **Installing** vanilla and Fabric: client, libraries, assets, log configuration, native
  libraries of old versions, the Frost mod and Fabric API. Every file is hash checked.
- **Downloads page:** real bytes, files, speed and time left; pause, resume, cancel, retry.
- **Java:** uses a fitting one on this PC, otherwise downloads Mojang's runtime.
- **Check and repair**, and the five instance states of the specification.

### Results
- `cargo test --locked`: 98 passed. `cargo clippy -D warnings`, `cargo fmt --check`: clean.
- `npm run typecheck`: clean. `npm test`: 31 passed.
- `npm run app:build`: successful, exe 9.9 MB with the mod inside (7.1 MB in M3A).
- `npm run e2e` on the final build: 26 steps passed.
- `npm run e2e:install`: 13 steps passed, twice, with real downloads to F:. After the second run
  only one line of CSS changed (the page scroll fix below). `verify.mjs` asked Mojang and Fabric
  for the lists again and hashed everything on disk with its own code:

| Installation | Files checked | Size | Result |
|---|---|---|---|
| 1.21.11, Fabric Loader 0.20.1, Frost, Fabric API | 4,664 | 556.2 MB | all match |
| 1.8.9 vanilla, after the launcher was killed at 20% | 761 | 145.9 MB | all match |
| 1.17.1 vanilla with Java 16 from Mojang | 3,080 + 400 Java | 514.9 MB | all match |

- The same runs also showed: pause and resume; cancel and retry without downloading
  finished files again; one flipped bit in the client jar, one deleted asset and an
  overwritten Frost mod found by the check and repaired with two downloads; a second 1.21.11
  instance ready in 1.6 to 3.0 s with 0 bytes downloaded and an empty `mods` folder; without
  network, a check that still works and a new installation that fails with a clear message.
- In the first run the real connection dropped and Fabric's server stopped answering for a
  while. The retries handled the files; the editor's loader list fell back to "best version".

### Fixed while testing
- The "Installed" label took its layout from a class of the mods page.
- Choosing a value on the Settings page could scroll the whole window, because hidden inputs
  reached outside the page. Every e2e screenshot now checks for this.

### Not verified
- **The game was never started** from an installed instance. That needs sign-in, which is deferred.
- CI for this branch had not run when this was written: the launcher job now gets the mod jar
  from the build job.
- Java 21 from Mojang: this PC already had a fitting one, so only the Java 16 download was real.
- `e2e/desktop.ps1` (CPU, memory, start time) was not repeated. See also KNOWN_ISSUES.

### Handoff for the next agent
1. Read ARCHITECTURE section 8 and ADR-0019 to 0021, then `install/mod.rs` from the top.
2. Set up: `gradlew build -PfrostNative=require`, then in `launcher/` `npm ci`,
   `npm run frost:stage`, `npm run app:build`. Without a Windows SDK, dot-source
   `scripts/windows-env.ps1` first.
3. New behaviour goes into `install/tests.rs` first: it installs a tiny made-up game from
   `test_server.rs` in milliseconds. `npm run e2e:install` is the proof with the real servers.
4. Likely next work: starting the game (sign-in and its security review first; Fabric's main
   class is not in the recipe yet), cleaning up the shared library, Java 8.

---

## 2026-12-12: Launcher branding, instance banners and design review (branch `feature/frost-launcher`)

The owner reviewed M3A (7.7/10) and supplied the official logo. Same PC and tools as the
M3A entry below. Decisions: ADR-0018. The mod and the native core were not changed.

### Changed
- **Official logo** in the sidebar and title bar corner, on the startup error page and as
  the app icon (16 to 256 pixels). Narrow windows show the mark alone. The original
  picture is in `assets/brand/`.
- **Ten pixel-art banner scenes** with the logo in the middle: Moonlit peaks (the original
  home picture), Aurora, First light, Ice spires, Cabin valley, Iceberg sea, Eclipse, Ice
  cave, Citadel, Blizzard. Each has 1000 landscapes.
- **Each instance wears one** on its card, in its details and on Home while it is active.
  The instance form has "Change banner" and "New landscape". Database schema 2.
- **Instances** is a grid of cards instead of a list of rows.
- **Settings** has titled sections with the controls lined up on the right.
- **Typography:** body text 14 px, page titles 30 px, section titles 19 px, a clear step
  between names and details. The accent colour follows the blue of the logo.

### Results
- `cargo test --locked`: 40 passed. `cargo clippy -D warnings`, `cargo fmt --check`: clean.
- `npm run typecheck`: clean. `npm test`: 23 passed. Every scene is painted at three sizes.
- `npm run app:build`, then `npm run e2e` on that build: 26 steps passed. Screenshots were
  looked at for 940x580, 1180x700 and maximized (1360x767 on this screen).
- A copy of the owner's own schema 1 database opened in the new build with its instance
  intact, a derived banner and a `.schema-1.bak` backup.

### Not checked
- `e2e/desktop.ps1` (CPU, memory, start time, real mouse) was not repeated, because it takes
  over the mouse. The M3A measurements are from before this change.
- Larger screens than this one, and display scaling above 100%.

---

## 2026-12-12: Milestone 3A, standalone launcher (branch `feature/frost-launcher`)

Branched from `develop` at `3fff968`, which contains the runtime verification of M1
and M2. Specification: `specifications/M3A-LAUNCHER.md`. Design: ARCHITECTURE section 8,
ADR-0015 to 0017. The mod and the native core were not changed.

**Environment:** Windows 10 Home 22H2 (19045), Intel Core i5-7400 (4 cores), Intel HD
Graphics 630, 16 GB RAM, one 100% scaled monitor, Node 24.21.0, Rust 1.100.1
`x86_64-pc-windows-gnullvm` (no Windows SDK on this PC; CI uses MSVC).

### Works
- Instances: create, edit, duplicate, delete (Recycle Bin, or keep the files), select.
  Each has its own folders. Input is checked in Rust.
- Settings, saved at once and kept after a restart. Reset to defaults.
- Hardware and Java information read from this PC. Memory presets.
- Pages for mods, modpacks, shaders, resource packs and downloads. They list files
  already in an instance and say that browsing and downloading come later.
- Window: drag, resize, maximize, minimize, remembered size and place, one launcher at a time.

### Not built (by specification)
Sign-in, installing or starting Minecraft, content search, downloads. Play explains this.

### Results
- `cargo test --locked`: 38 passed. `cargo clippy -D warnings`, `cargo fmt --check`: clean.
- `npm run typecheck`: clean. `npm test`: 10 passed.
- `npm run app:build`: successful; exe about 7.1 MB plus `WebView2Loader.dll` 0.2 MB.
- `npm run e2e` on the built app: 25 steps passed.
- `e2e/desktop.ps1`: title bar drag, edge resize, minimum width, double-click to
  maximize and second-launcher handover passed.
- **M1 and M2 on this branch:** `gradlew build -PfrostNative=require --rerun-tasks`
  successful, JUnit 103 total, 0 failed, 0 skipped; `cargo test --locked` in `native/` 2 passed.
  The in-game tests were not repeated, because nothing they cover changed.

### Measurements
Release build, 1180x700 window, Home page, one run of `e2e/desktop.ps1`, two samples of
30 s each. Private memory and CPU of all 7 processes, including WebView2.

| State | Private memory | CPU, share of one core |
|---|---|---|
| In use, snow falling | 131, 129 MB | 5.73%, 5.00% |
| In use, still picture | 132, 131 MB | 0.68%, 0.52% |
| Minimized | 130, 128 MB | 0.68%, 0.42% |

The launcher's own process was 5 MB. Start to visible window: 2875 ms with a new browser
profile, then 835, 600, 612, 635 and 636 ms. GPU use was not measured.

### Fixed while testing
- Two quick settings changes overwrote each other. Saves are now queued.
- The first CPU measurement was wrong: animations are turned off in Windows on this PC, so
  no snow was falling. The script now sets the state and checks that the picture moves.

### Next
Owner review and a pull request into `develop`. Then see ROADMAP, Milestone 3A, "Suggested next".

---

## 2026-12-12: Windows runtime verification of Milestones 1 and 2 (branch `feature/windows-runtime-verification`)

First time the project ran in real Minecraft on a Windows desktop. Branched from
`develop` at `0eed2a0`.

**Environment:** Windows 10 Home 22H2 (19045), Intel Core i5-7400, Intel HD
Graphics 630, 16 GB RAM, JDK 25.0.2 (Oracle), Rust 1.100.1 with the
`x86_64-pc-windows-gnullvm` toolchain (this PC has the MSVC linker but Rust could
not use it, see KNOWN_ISSUES). Minecraft 1.21.11 in Loom's dev environment.

### Fixed
- **Coordinates and Keystrokes overlapped at their default positions** (3 GUI
  pixels, seen in the first HUD screenshot). Keystrokes now starts at y=54 instead
  of 50. New test `defaultPositionsDoNotOverlap` failed before the fix ("keystrokes
  starts at y=50 but the element above ends at y=53") and passes after. Existing
  profiles keep their saved position.
- **Config recovery notes contained Gson's multi-line message** and printed a raw
  `\n` in chat. Only the first line is kept now (assertion added to
  `corruptFileIsQuarantinedAndBackupUsed`).

### Added (test code only, not shipped)
- `FrostRestartGameTest`: verification over several launches that share one run
  directory, `-PfrostPhase=write|read|corrupt|boot` (see README, Tests).
- `FrostPerfProbe` and `./gradlew runFrostPerf`: frame time measurement with a
  frozen world and fixed camera, with or without Frost.

### Results
- **Build:** `gradlew build -PfrostNative=require` successful; JUnit **103 total,
  0 failed, 0 skipped**, including the real DLL over JNI. `cargo test --locked`
  2 passed, `cargo clippy -D warnings` and `cargo fmt --check` clean.
- **Fabric and Rust:** `runClientGameTest -PfrostNative=require` passed (run twice,
  the second time on the final code). Log: `Rust native core active: loaded ...
  frost_native.dll (core 0.1.0, ABI 1)`, `Frost modules ready: 5 registered, 1
  enabled`, `Frost modules stopped and configuration saved`.
- **Native fallback:** one launch each, into a world, with modules running:

  | Situation | Result |
  |---|---|
  | No DLL in the build (`-PfrostNative=skip`) | Java fallback |
  | Extracted DLL renamed | extracted again, Rust active |
  | Extracted DLL overwritten with garbage | detected, extracted again, Rust active |
  | `frost.native.path` to a missing file | Java fallback |
  | `frost.native.path` to a garbage file | Java fallback (`not a valid Win32 application`) |
  | `frost.native.path` to an unrelated DLL | Java fallback (handshake failed) |
  | `-Dfrost.native.disable=true` | Java fallback |

  The first missing-file launch hung at the title screen: the thread dump showed
  Fabric's game test threads waiting for each other and no Frost code on any
  thread. The repeat passed. See KNOWN_ISSUES.
- **Modules** (typed `/frost` commands, simulated key and mouse callbacks):
  FPS shows; CPS showed exactly `5 | 1 CPS` for 5 left and 1 right click and went
  back to 0; Coordinates followed the player; Keystrokes lit the held keys
  (checked in the screenshot); F1 hides everything; Fullbright in a sealed dark
  room raised mean screen brightness from 8.7 to 71.6 (of 255) and back to 8.7,
  with the vanilla gamma option unchanged at 0.5. Toggle keys are ignored in chat,
  conflicts are reported, invalid setting values are rejected.
- **Persistence:** after a real restart the active profile, settings, module states
  and keybinds were all restored, and the restored key worked.
- **Profiles:** create, switch, rename, duplicate, delete; `CON` saved as
  `con-2.json`; Default cannot be deleted.
- **Damaged config:** `{{{` in `default.json` was recovered from the `.bak`, the
  bad file kept as `default.json.corrupt-<time>`. The backup is the version before
  the last save, so the most recent save can be lost (by design).
- **Logs:** no unexpected Frost warnings or errors. Other messages came from
  Minecraft or its libraries: paging file counters, `Illegal option value 0 for
  Anisotropic Filtering`, Realms authorization (offline dev account), one
  `Can't keep up` while a world loaded.

### Performance (1280x720, render distance 16, uncapped, no VSync)
Median frame time per 10 s window, world frozen at noon, same save, camera at yaw 0,
pitch 0 (locked by the probe from Frost B on):

| Launch | Windows | Median ms |
|---|---|---|
| Without Frost, A | 8 | 13.2 to 13.3 |
| Without Frost, B | 7 seen, launch disturbed | 12.1 to 12.7 |
| Frost, B | 8 | 12.0 to 12.8 |
| Without Frost, C | 8 | 11.8 to 11.9 |
| Frost, C | 8 | 13.2 to 13.3 |

**Whether Frost itself has a fixed cost is not settled.** Launches of the *same*
setup differ by up to 1.4 ms and the ranges overlap, but the results lean towards
Frost being slower: the fastest launches (11.9 ms) were all without Frost. Two earlier
pairs, with an unlocked camera and a live world, showed about 78 FPS with Frost (even
with all modules off) and 83 without. A cost of up to about 1.5 ms per frame (5 to
8 FPS here) is possible.

Not used above: windows recorded while the game was minimized or a screen was open,
a launch with Frost whose camera had been moved ("Frost A", used below), and a last
launch without Frost that was stopped, unread, because the final build was running at
the same time. Raw logs were not kept.
Within one launch, where the comparison is much tighter: in a launch where the
camera pointed at the ground (about 560 FPS, "Frost A"), all modules off took a median
1.68 ms, FPS only 1.68 to 1.69, four HUD modules 1.76 to 1.77, and all five 1.73 to
1.75. So the modules together cost **under 0.1 ms per frame** on this PC. The four HUD
modules add about 38 KB of allocation per frame on the render thread, see
KNOWN_ISSUES. Nothing was measured with Sodium or on a server.

### Not verified
- The built jar in the official Minecraft Launcher with a normal Fabric install.
- Physical keyboard and mouse input by a person (input was simulated through
  Minecraft's own callbacks).
- Multiplayer servers, other GPUs, other mods (Sodium, Iris), long sessions.
- A Rust failure in the middle of a session in the real game (unit tested only).

---

## 2026-12-12: Pre-merge review of Milestones 1 and 2 (branch `claude/project-thread-q42y70`)

Full review of M1 (`develop`) and M2 (PR #2) before merging M2 into `develop`.
Reviewed: native bridge and Rust FFI, module manager, event bus, settings,
config/profiles, keybinds, the five modules, runtime wiring, mixins, `/frost`
command, CI, and the whole git history for assets and secrets.

### Fixed
- **Profiles named after Windows device names** (`CON`, `AUX`, `NUL`, `PRN`,
  `COM1`-`COM9`, `LPT1`-`LPT9`) produced files such as `con.json`, which Windows
  cannot create. Such ids now get a suffix (`con-2`); the display name is kept.
- **Migrated profiles were overwritten without a backup.** A file upgraded from
  an older schema is now copied to `<file>.schema-<old>.bak` before the first
  save, the same protection newer-schema files already had (no migrations exist
  yet, so this affected no real user).
- **A throwing `onWantedChanged` listener** could abort a user's enable/disable
  half way; it is now isolated and logged like the other module listeners.
- **Shutdown** always stops modules even if saving throws, and the log says
  whether the configuration was actually saved.

New tests: `migratedFileIsBackedUpBeforeOverwrite`,
`windowsReservedNamesGetASafeFileName`,
`throwingPreferenceListenerDoesNotBreakOthersOrTheAction`.

### Reviewed, no change needed
- JNI: every export goes through `EnvUnowned::with_env` (panics never cross into
  the JVM); the critical array section makes no JNI calls; null arrays are
  rejected on the Java side; ABI handshake; runtime failover to Java.
- Leaks: module teardown removes all bus subscriptions and closes resources;
  setting and module listeners are installed once; failure history is bounded
  (32); per-frame and per-input events are reused.
- Security: profile file names come only from a strict id pattern (no path
  traversal); `/frost` is client-side only; `frost.native.path` is a developer
  JVM option. No credentials, tokens, Minecraft jars, textures, sounds or other
  game assets anywhere in history (only binary: the Gradle wrapper jar, checked
  by `wrapper-validation` in CI).

### Test results
**Local, Linux x86_64 cloud container, 2026-12-12** (Fabric/Mojang hosts blocked,
so Gradle/Loom could not run; same method as M2):
- `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings`
  clean; `cargo test --locked` 2 passed (Rust 1.100.1). Release build exports
  the three `Java_dev_frostclient_nativebridge_FrostNative_*` symbols (`nm -D`).
- `src/main` + `src/test` with `javac --release 21 -Xlint:all -Werror`, JUnit 6.1.3
  console: with the real `libfrost_native.so` and `-Dfrost.test.requireNative=true`
  **102 found, 102 passed**; without the library 102 found, 101 passed, 1 aborted
  (the native test, skipped by assumption).

**GitHub Actions:** run 48953886280
on commit `d523e70` (PR #3), 2026-12-12. All three jobs passed.
- build (windows-2025), `build -PfrostNative=require`: Rust fmt/clippy clean,
  cargo test 2 passed, JUnit **102 passed, 0 failed, 0 skipped** (including the
  3 new tests and `bundledLibraryLoadsAndMatchesFallback` over the real DLL).
- client gametest, native=require: `Rust native core active`, `Frost modules
  ready: 5 registered, 1 enabled`, crashing test module isolated, profile switch
  round trip, `Frost modules stopped and configuration saved`, BUILD SUCCESSFUL.
- client gametest, native=skip: `Rust native core unavailable, using Java
  fallback: no native library bundled for linux-x86_64`, then the same in-game
  checks passed, BUILD SUCCESSFUL.

**Not verified (needs a person on Windows):** see the manual checklist in the
Milestone 2 entry below; nothing in-game has been run on Windows yet, and HUD
and Fullbright output have not been checked by eye.

---

## 2026-12-12: Milestone 2 core module system (branch `claude/project-thread-hr89y8`)

Author: Claude Code (Opus 5.5). Branched from `develop` at `0e72ba4` (M1, CI green
in run 48945913077). Not merged anywhere; needs owner review.

### Done

| # | Milestone 2 item | Where | State |
|---|---|---|---|
| 1 | Module system: registry, unique ids, metadata, categories, lifecycle, dependencies, state, error isolation, cleanup | `core.module` | Done, unit + in-game tested |
| 2 | Event system on Fabric events + 3 minimal mixins | `core.event`, `FrostRuntime`, `client.mixin` | Done, unit + in-game tested |
| 3 | Settings API: boolean, int, double, enum, string, colour, keybind; defaults, validation, bounds, descriptions, listeners, reset | `core.setting` | Done, unit tested |
| 4 | Config: persistent states/settings/keybinds, schema version, atomic writes, corruption recovery, migration, defaults | `core.config`, `core.profile` | Done, unit tested; files written in-game |
| 5 | Profiles: default, create, rename, duplicate, delete, switch, persistent selection | `core.profile` | Done, unit + in-game tested |
| 6 | Keybind manager: toggle keys, conflicts (Frost and Minecraft), persistence, screen-aware | `core.keybind` | Done, unit tested; real key press in-game |
| 7 | FPS, CPS, Keystrokes, Fullbright, Coordinates + minimal HUD | `core.modules`, `core.hud`, `client` | Done, unit tested; rendered in-game without failures |
| 8 | Error handling: structured logs, deactivation, diagnostics, cleanup | `ModuleManager`, `/frost diagnostics` | Done, unit + in-game tested |
| 9 | Tests | `src/test/.../core`, `src/gametest` | 86 new unit tests, extended game test |

Also: temporary `/frost` client command (ADR-0014), ADRs 0009 to 0014,
ARCHITECTURE section 6, README "Using Frost in game", AGENTS.md module rules,
roadmap reorder (UI moves to Milestone 3).

### Test results

**Local, Linux x86_64 cloud container, 2026-12-12.** Fabric and Mojang hosts are
blocked here (403 from the proxy for `maven.fabricmc.net` and
`piston-meta.mojang.com`), so Gradle/Loom could not run locally.

- `src/main` and `src/test` compiled with `javac --release 21 -Xlint:all -Werror`
  (OpenJDK 21.0.13) against Gson 2.11.0, slf4j-api 2.0.17 and
  error_prone_annotations 2.27.0 from Maven Central, and run with the JUnit 6.1.3
  console launcher: **99 tests found, 98 successful, 0 failed, 1 aborted** (the
  aborted one is the M1 native-library test, skipped by assumption without
  `-Dfrost.test.requireNative`).
- `cargo test --locked`: 2 passed. `cargo clippy --locked --all-targets -- -D warnings`:
  clean. `cargo fmt --check`: clean. (Rust unchanged in M2.)
- `src/client` and `src/gametest` cannot compile without Minecraft; only a
  parse-level `javac` check was possible locally.

**GitHub Actions:** run 48948725714
on commit `176c78e`, 2026-12-12. All three jobs passed.

- **build (windows-2025), `./gradlew build -PfrostNative=require`:** Rust fmt and
  clippy clean, `cargo test` 2 passed, Gradle build successful. JUnit: 99 passed,
  0 failed, 0 skipped (BuiltInModulesTest 11, ConfigFilesTest 9, EventBusTest 9,
  KeybindManagerTest 8, ModuleManagerTest 20, ProfileManagerTest 16,
  SettingsTest 13, plus the 13 M1 tests including the real DLL over JNI).
- **client gametest (ubuntu-24.04, Xvfb), `-PfrostNative=require` and `skip`:**
  both `BUILD SUCCESSFUL`. Minecraft 1.21.11 booted with all three mixins applied
  (they use `defaultRequire: 1`, so a missing target would have failed startup).
  Log: `Frost modules ready: 5 registered, 1 enabled, profile 'Default'`. The test
  enabled all five modules and rendered 40 ticks with no module failures;
  pressed G through Minecraft's keyboard handler (`TestInput.pressKey`) and
  Fullbright toggled on; a deliberately throwing HUD module was isolated
  (`[module=gametest_crash phase=EVENT detail=HudRenderEvent] Module error,
  module deactivated`, chat notice shown) while FPS kept running; created,
  switched to and from, and deleted a profile; checked `frost.json` and
  `profiles/default.json` exist. Shutdown logged
  `Frost modules stopped and configuration saved`.

Earlier CI runs on this branch failed to compile `src/client` (48948101177: a
missing parenthesis in `FrostCommands`; 48948404576: a generic type error in
`/frost set`). Both fixed; no test logic was changed to get green.

**Not verified:**

- The HUD screenshots (`frostclient-hud.png` in the `gametest-*` artifacts) were
  not looked at: artifact downloads are blocked in the authoring environment.
  "Rendered without failures" means no exceptions, not that the layout looks right.
- Fullbright's visual effect (the test checks the override is active, not the
  image). Manual `runClient` on Windows with a GPU. Behaviour on a multiplayer
  server. No performance measurements were made; none are claimed.

### Manual test checklist (Windows, `.\gradlew runClient`)

1. Log shows `Frost modules ready: 5 registered, 1 enabled, profile 'Default'`.
2. Create a world. Top-left shows `<n> FPS`.
3. `/frost enable keystrokes`, `/frost enable cps`, `/frost enable coordinates`:
   elements appear; WASD/space/mouse highlight; clicking raises CPS; F1 hides all.
4. `/frost bind fullbright g`, close chat, press G in a dark cave: it gets bright;
   press G again: normal. Vanilla Brightness slider is unchanged in Options.
5. `/frost bind fullbright w` then `/frost conflicts`: lists Minecraft's forward key.
6. `/frost set fps x 100`, quit the game, restart: FPS counter still at x=100.
7. `/frost profile create PvP`, `/frost profile switch PvP`: defaults; switch back:
   your setup returns. Restart: last active profile is still active.
8. Close the game, put `{{{` into `config/frostclient/profiles/default.json`,
   start: settings come back from `default.json.bak`, the broken file is kept as
   `default.json.corrupt-<time>`, `/frost diagnostics` shows the recovery note.

### Next

- Owner review of this branch, then merge into `develop` (not `main`).
- Open owner decisions: Minecraft version (ADR-0002), license, mod id.
- Milestone 3: Frost UI (settings screen generated from the settings API).

---

## 2026-12-12: Milestone 1 foundation (branch `develop`)

Author: Claude Code (Opus 5.5).

### Done

| # | Milestone 1 item | State |
|---|---|---|
| 1 | Repository structure | Done |
| 2 | Fabric + Gradle (Loom 1.19.7, MC 1.21.11, Mojang mappings) | Done, verified in CI (see below) |
| 3 | Rust native core (`native/`, jni 0.22.4, pinned Rust 1.100.1) | Done, verified locally and in CI |
| 4 | JNI communication with ABI handshake | Done, verified locally (Linux) and in CI |
| 5 | Graceful fallback (load-time and runtime failover) | Done, unit tested; in-game fallback in CI |
| 6 | GitHub Actions | Done |
| 7 | Build instructions (`README.md`) | Done |
| 8 | Compilation and Minecraft integration | Done, verified in CI (Windows build; in-game tests on Linux) |

Also: `AGENTS.md` (shared agent instructions), `CLAUDE.md`, all `docs/` files,
`.gitignore`, `.gitattributes`.

### Test results

**Local, Linux x86_64 cloud container, 2026-12-12.** Fabric/Mojang hosts were
blocked by the network policy, so Gradle/Loom could not run locally.

- `cargo test --locked` (Rust 1.100.1): 2 passed, 0 failed.
- `cargo clippy --locked --all-targets -- -D warnings`: clean.
- `cargo fmt --check`: clean.
- `nm -D` on `libfrost_native.so`: exports `..._FrostNative_abiVersion`,
  `..._coreVersion`, `..._fnv1a64`.
- Java bridge + JUnit tests compiled with `javac --release 21 -Xlint:all -Werror`
  (OpenJDK 21.0.13, outside Gradle, against slf4j-api 2.0.17 and JUnit 6.1.3)
  and run with the JUnit console launcher:
  - with the real `libfrost_native.so` on the class path and
    `-Dfrost.test.requireNative=true`: **13 found, 13 passed**
    (includes loading the library over JNI and Rust/Java parity for 0 B to 1 MiB inputs);
  - without the library: 13 found, 12 passed, 1 skipped by assumption (the native test).

**GitHub Actions:** run 48945436405
on commit `5e7b68e`, 2026-12-12. All three jobs passed.

- **build (windows-2025, x86_64), `./gradlew build -PfrostNative=require`:** Rust
  fmt and clippy clean; `cargo test` 2 passed; Gradle build successful; JUnit
  13 passed, 0 failed, 0 skipped, including `bundledLibraryLoadsAndMatchesFallback`,
  which loaded the real `frost_native.dll` over JNI and matched the Java fallback.
  Mod jar uploaded as artifact `frost-client-windows-x86_64`.
- **client gametest (ubuntu-24.04, Xvfb), `-PfrostNative=require`:** Minecraft
  1.21.11 booted with Fabric; log showed `Rust native core active: loaded ...
  libfrost_native.so (core 0.1.0, ABI 1)`; the game test checked native status and
  parity, created a singleplayer world, waited for chunks to render, took a
  screenshot, and exited. `BUILD SUCCESSFUL`.
- **client gametest (ubuntu-24.04, Xvfb), `-PfrostNative=skip`:** same, with
  `Rust native core unavailable, using Java fallback: no native library bundled
  for linux-x86_64`, proving the client runs normally without Rust. `BUILD SUCCESSFUL`.

Fixed along the way (earlier runs 48944402243, 48944890399):
1. PowerShell split `-Pfrost.native=require` at the dot; property renamed `frostNative`.
2. Client game test world load stalled at "Preparing spawn area: 16%"; disabled
   Fabric's game test network synchronizer as its docs recommend.
3. On Windows, JUnit could not delete the temp dir holding the loaded DLL; that
   test now keeps its directory.

Not verified: a manual `runClient` on a real Windows desktop with a GPU, and
installing the jar into the official launcher. No performance measurements
have been made; none are claimed.

### Next

- Owner decisions listed in `DECISIONS.md` ("Open questions").
- Manual `.\gradlew runClient` on a Windows machine to confirm the log lines in README.
- Then Milestone 2 (client shell).
