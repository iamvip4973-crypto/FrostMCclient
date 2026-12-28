# Frost's own world server

Worlds on this computer are run by Minecraft's own server, in Java. Next to a client in Rust it is the largest part of Frost's memory and processor time. The owner decided on 2026-12-27 to have one in Rust.
This says how we get there, what is done and what is not.

## The order

Each step is useful by itself, and Minecraft's server stays the one that players get until ours can do the same.

| Step | State |
|---|---|
| 1. The land of new chunks: shape, water and lava underground, biomes, ground, veins of ore | done, `engine/server/src/land` |
| 2. The same land inside Minecraft's own server, to compare | done, `engine/server/src/host.rs`, `engine/server/check/FrostLand.java`. It stays a test (below) |
| 3. Ores, trees, plants, springs, lakes, geodes | done, `engine/server/src/grow`, except for what is listed below |
| 3b. Tunnels, rooms and canyons dug into the land | done, `engine/server/src/grow/dig.rs` |
| 3c. Buildings | not begun |
| 4. A server: joining, chunks, light, building, saving | done, `engine/server/src/play.rs` |
| 5a. Survival without creatures: mining, items on the ground, health, hunger, crafting, chests, furnaces | done, `engine/server/src/play/survive.rs`, `boxes.rs` |
| 5b. Animals, monsters, fighting, experience | done for the common ones, `engine/server/src/play/creatures.rs`, `spawn.rs`, `path.rs`, `fight.rs` |
| 5b2. Growing: crops, trees, reeds, grass, leaves; hoes, bone meal | done, `engine/server/src/play/growing.rs` |
| 5c. Redstone | yes, without rails, sculk and daylight detectors, see "Redstone" |
| 5d. Everything else that the rules of the game say | see "Missing" |

Steps 4 and 5 in full are the work of years for whole projects. Until then a world without Java can only be a part of the game, and Frost will say so where it offers one.

## How the land is made

The rules stand in data files inside the player's own Minecraft (`data/minecraft/worldgen`). `land/rules.rs` reads them from there; nothing of them is in Frost. What the numbers in these files mean is public knowledge
about the format. Where the descriptions disagreed or were silent we compared with what Minecraft makes and changed our reading until it was the same. No code of Minecraft was copied or translated.

- `random.rs`, `noise.rs`: the random numbers and noises.
- `density.rs`: where there is ground. Works out what belongs to a column or a cell once.
- `aquifer.rs`: water and lava underground.
- `biome.rs`: biomes, with the rough borders that Minecraft gives them. The points in climate space come from `engine/prepare`, because they are only in Minecraft's classes.
- `material.rs`: grass, sand, bedrock, deepslate, large veins.
- `maker.rs`: all of it for one chunk. It takes from Minecraft where caves were dug and where villages bend the ground.

It takes about 10 ms for each chunk on one core of an i5-7400, after 131 ms for the first version. What helped most: whole columns are worked out at once instead of single blocks, because between the corners of a cell
noise is a simple function of the height.

## Is it the same land

`FrostLand.java` starts Minecraft's server and puts one question in front of the method that makes the land of a chunk, before that class is loaded. Frost (`examples/land_host.rs`) answers over a connection inside the
computer. With `-Dfrost.land.check=true` Minecraft makes every chunk as well, and the differences are printed. On 2026-12-27, seed 1234, four places up to 8,000 blocks apart: of 3,388 chunks 3,335 were the same in
each of their 98,304 blocks. In the other 53 about 920 blocks were different:

- 750 at the edges of sulfur caves, 119 on one border between a beach and grass, where two biomes fit equally well;
- about 50 single blocks where a rounded number decides.

Frost does not know the special shapes of badlands and frozen oceans, and there is only the overworld. `examples/land_check.rs` compares with the files of a saved world, `examples/land_values.rs` single functions
with numbers from Minecraft.

## What grows on it

`grow/` reads the same data files: about 200 descriptions of what grows, how often, and on which blocks. `read.rs` has numbers, conditions, sources of blocks and ways to a place, `feature.rs` ores and small things,
`tree.rs` trees, `shapes.rs` the larger rest.

**It is not the same as in Minecraft's world with the same seed.** The land is the same, and so are the kinds and amounts, but a tree stands in another place and has a shape of our own. The files only name a shape
("fancy_trunk_placer") and its size. How it is built is in Minecraft's code, which we do not copy. So we let Minecraft put each of 36 kinds of trees, mushrooms and rocks 16 times on a flat world (`/place feature`), counted blocks for
each height, and made ours after these numbers (`examples/grow_shapes.rs`). Wood and leaves together are mostly within a tenth; pines, spruces and swamp oaks differ by up to a fifth, mega spruces, mega pines and the roots of mangroves by about a quarter.

Amounts next to a world of Minecraft (200 chunks, seed -3316621225938128213, `examples/grow_check.rs`, 2026-12-27):

| | Frost | Minecraft |
|---|---|---|
| Coal ore | 17,734 | 18,381 |
| Iron ore, deepslate | 6,669 | 6,931 |
| Diamond ore, deepslate | 4,648 | 4,575 |
| Copper ore | 15,069 | 15,325 |
| Short grass | 6,763 | 7,058 |
| Seagrass | 1,325 | 1,396 |
| Oak logs (400 chunks) | 320 | 323 |

**Dug caves.** Number, height, thickness and chance come from the data files, the way a tunnel winds is our own, so a cave lies elsewhere than in Minecraft. A tunnel may begin up to eight chunks away; each chunk works out
all that could reach it, which takes 1.3 ms. Blocks that are open (air, water, lava) in the same 400 chunks, 2026-12-27:

| From height | Without digging | Frost | Minecraft |
|---|---|---|---|
| -64 | 32,541 | 46,702 | 44,378 |
| -48 | 207,681 | 238,197 | 213,467 |
| -32 | 167,170 | 210,202 | 201,325 |
| -16 | 115,332 | 136,603 | 150,696 |
| 0 | 164,116 | 189,649 | 204,845 |
| 16 | 184,191 | 241,744 | 237,063 |
| 32 | 144,485 | 195,802 | 182,007 |
| 48 | 376,609 | 397,096 | 397,428 |

Minecraft's column has its mineshafts and dungeons in it. Where a tunnel cuts through a pond underground, the water beside or above the hole begins to flow when the chunk is loaded.

A chunk is grown together with its eight neighbours. Each chunk writes down what it puts, also over its borders, and looks only at bare land and its own work. So a chunk is the same no matter from where the player
comes; `grow_check` tests that. Where trees of two chunks meet, wood goes through leaves and nothing else is replaced. A chunk takes about 25 ms on one core with its land, against 10 ms for bare land.

**Not there:** icebergs, crevasses and blue ice, fossils, desert wells and other things from building plans, the largest dripstones. Bees in nests. The special ways of the Nether and the End.

## Why today's worlds do not use it

The idea was to give Minecraft's server Frost's land at once. Measured on 2026-12-27 (i5-7400, JDK 25.0.2, 12 chunks, seed 1234, four pieces of new land, about 3,350 chunks, others used 3 to 4% of the CPU):

| | Minecraft alone | with Frost's land |
|---|---|---|
| Runs | 3 | 2 |
| CPU time, server and Frost | 174, 176, 174 s | 165, 163 s |
| The four pieces together | 55.6, 53.2, 53.7 s | 52.5, 52.7 s |
| Memory of the server, mean | 975, 907, 1062 MB | 934, 964 MB |

About 5% less CPU, and land that is there no sooner. Of the server's CPU time more than half is Java compiling Minecraft (a flight recording: 55%), and that stays. This is not worth a second way in which land
can go wrong. The gain comes when there is no Java.

## The server

A thread inside Frost, no program of its own and no Java. The client joins it over the network of this computer like any other server, so nothing in the client is special for it. Chosen for each new world
(`frost.json` in its folder says so); such a world is always opened by Frost's server.

- `facts.rs`: what a player is told on joining, from the player's own Minecraft.
- `play.rs`: one thread for the world with 20 ticks a second, up to four with the lowest priority for land, one that listens for the player. Only the player who opened the world is let in, and only from this computer.
- `nature.rs`: water and lava (levels, edges, new sources, hardening), falling blocks, concrete powder, blocks that go when their support does. Only where something was changed; new land rests.
- `place.rs`: what a placed block becomes. `save.rs`, `region.rs`: files in Minecraft's own form.

- `loot.rs`, `craft.rs`: what blocks drop and what can be made or baked, read from the data files of the player's own Minecraft. `bag.rs`: what a click in a window does.
- `play/survive.rs`: things on the ground, tools and their wear, health, food, air, fire, falling, armour, dying. The numbers are those that are publicly known about the game.
- `play/boxes.rs`: chests, double chests, barrels, shulker boxes, furnaces, smokers and blast furnaces.

`examples/survive.rs` plays through it: mines by hand and with a pickaxe, picks up, crafts, falls, eats, dies, takes its things back, joins two chests, bakes iron, leaves and comes back.

**Creatures.** Health, speed, damage and size of each kind come from the player's own Minecraft (`life.json`, written by `engine/prepare`), where they may appear from the biomes in its data files, and what they leave from its loot tables.
How they behave is our own, after what is publicly known about the game: timid ones flee, some defend themselves, others hunt, shoot, explode, hop, swim or fly.

- `spawn.rs`: new land gets its animals, later monsters come in the dark and animals in the light, up to a number for each group.
- `path.rs`: finds a way over at most 400 places. Whoever cannot get there waits longer before trying again.
- `creatures.rs`: walking, following food, breeding, shearing, milking, burning in the sun, dying. They sleep with their chunk and are saved in Minecraft's own `entities` files.
- `fight.rs`: swords, bows, shields, arrows, explosions, experience.

`examples/creatures.rs` lives among them. Ten seconds of the world at a time, 2026-12-27, i5-7400, 8 chunks around the player, one run: with 102 to 169 creatures the median step took 0.6 to 2.0 ms and 95% took less than 5.4 ms, of the 50 ms that there are.
The longest was 32 ms. Before, saving once held up the world for 0.9 s, so a thread of its own writes the files now.

**Growing** (`growing.rs`). In up to eight chunks around the player three blocks of each section have their turn in every tick, as is known of the game. Crops look at their light, the water near their field and the rows they stand in; saplings become the trees
that also grow on new land; sugar cane, cactus, bamboo, kelp and vines get longer; grass spreads and dies in the dark; leaves know how far their log is and fall without one; snow and ice melt next to lamps; shorn sheep eat grass and get their wool back. Players have
hoes, shovels and axes on blocks, bone meal, and berries to pick. `examples/growing.rs` runs such a farm. It takes 0.4 ms of a tick (median of 200, 95% below 0.9 ms, 12 chunks of view, i5-7400, 2026-12-27).

Which colour a poplar sapling gets is not known to us and left to luck, and bone meal gives the same two flowers everywhere.

Only chunks that were changed are saved, every 30 seconds and at the end. Something grows in most chunks near the player, so these are saved too. The others are made again from the seed. **So better land in a later version changes the places where nobody built**, with an edge at the
chunks that were saved.

**Buildings** (`build/`). Villages, pillager outposts, abandoned camps, trail ruins, ancient cities and trial chambers are joined from the plans (`.nbt`) in the player's own Minecraft, joint to joint, as the wiki describes jigsaw blocks.
`plan.rs` reads and turns the plans and has the rules that change some blocks (moss, decay), `join.rs` joins, `mod.rs` says where one stands, makes the ground around it even and puts it into the chunk. They are there before anything grows.

- How far apart, in which biomes and how likely is from the data files. **Where exactly is our own**: the wiki does not say how Minecraft works it out, and we do not take it from the code. So a village stands elsewhere than in Minecraft's world with the same seed.
- `lone.rs`: shipwrecks, ocean ruins, igloos with their cellars, ruined portals and buried treasure, from Minecraft's plans too. How deep and how decayed they are is our own. Vines and leaves on portals are left out.
- `drawn.rs`: mineshafts, desert pyramids, jungle temples and huts in swamps. Minecraft has no plans of them in its files, so **these are drawn by us**: they look alike and hold the same loot, but not block by block. Mineshafts have
  chests instead of minecarts, temples have no traps yet, huts no witch.
- Dungeons (`grow/shapes.rs`) open into caves and have a cage with zombies, skeletons or spiders. Cages work: up to four monsters every 10 to 40 seconds while a player is within 16 blocks (`play/spawn.rs`).
- Chests are filled from the loot tables, the same each time until something in the chunk changes. With enchantments, potions and wear; maps and names of these tables are left out.
- Villagers, golems, cats, allays and farm animals come with the plans. Pillagers can be summoned. They walk.
- `examples/buildings.rs` finds each kind, counts what it is made of and checks that a chunk is the same when another server makes it.

### Villagers

`play/village.rs`, `trade.rs`, `enchant.rs`. A villager looks for a block to work at and a bed, up to 24 blocks away, that nobody else has. They go to work in the day and to bed in the evening, open doors and close them again. What they buy and
sell stands in the `villager_trade` files of the player's own Minecraft. Five levels, prices that rise when much is bought, new goods up to twice a day, enchanted goods, dyed leather, potions, stews. Offers, experience, work and bed are saved.

Missing: maps (they are not drawn yet, so cartographers offer less), children of villagers, gossip and its discounts, meeting at the bell, farming, golems that they call, zombies that hunt them, the wandering trader. A summoned villager wears
the clothes of the desert wherever it is. The plan of the day is a rough one of our own.

`examples/trade.rs` lives next to one: gives work, trades up to the third level, sees them go to bed through a door and comes back to the same offers.

### Redstone

`circuit.rs` says what each part gives and takes, `play/circuits.rs`, `pistons.rs` and `machines.rs` let it happen. Dust, torches, repeaters with their lock, comparators, observers, levers, buttons, plates, lamps, copper bulbs, doors,
pistons, hoppers, droppers, dispensers, note blocks and TNT. Written from Minecraft's wiki. What is due in the same tick has the order that the wiki gives, because clocks of players depend on it. Client and server work out what a piston moves with the same code (`frost_world::train`).

Other than in Minecraft: everything within two blocks of a change looks again, so what works only because Minecraft forgets to look does not work here. A torch that is switched too often does not burn out.
A comparator reads each half of a double chest by itself and does not read lecterns, record players and shelves. TNT that burns is gone when the world is left. The flint and steel of a dispenser does not wear out.

Missing: rails and minecarts, tripwire, daylight detectors that change, targets, sculk sensors, trapped chests that give power, lightning rods, crafters, arrows on wooden buttons and plates; dispensers that use shears, eggs of creatures, boats, armour, potions and fireworks.

`examples/circuits.rs` builds them and measures their time.

### Weather

`play/weather.rs`, written from Minecraft's wiki: rain and storms come and go by themselves or with `/weather`, and are kept in the file that Minecraft uses. Snow falls and stays in the cold, water freezes from the shore, rain waters fields,
puts out fires on creatures and harms endermen, a storm is dark enough for monsters, and lightning harms what is within three blocks. Missing: lightning sets nothing on fire and changes no creature, cauldrons do not fill.
`examples/weather.rs` waits for snow and lightning.

**Missing:** witches, phantoms, wardens, striders and some others; taming, riding, the colours of sheep by climate, sounds of steps; critical hits are not shown; what killed the player is not said; crossbows and tridents; effects of food and potions, sleeping, fire, bees, mushrooms that spread, copper that ages, growing dripstone, composters, flower pots, water in blocks beside flowing water, support for vines, dripleaves and hanging signs, ender chests,
anvils, enchanting, brewing, stonecutters, campfires, the recipe book, fishing, strongholds, ocean monuments, woodland mansions, the cages of trial chambers, Nether and End, mods, more than one player. The start of a world is at another place than in Minecraft.
