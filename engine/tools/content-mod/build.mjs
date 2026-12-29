// Builds Frost's test mod with new blocks: node build.mjs <JDK 25> <client.jar> <Minecraft's libraries folder;folder with Fabric API's jars> <fabric-loader.jar> <out.jar>
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";

const [jdk, client, libraries, loader, out] = process.argv.slice(2);
if (!out) throw new Error("see the first line of this file");
const here = import.meta.dirname;
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "frost-content-"));
const write = (name, content) => {
	const file = path.join(dir, name);
	fs.mkdirSync(path.dirname(file), { recursive: true });
	fs.writeFileSync(file, typeof content === "string" || Buffer.isBuffer(content) ? content : JSON.stringify(content));
};

/** A square picture. `color` gives red, green and blue for a place, or nothing for a hole. */
function png(color, size = 16) {
	const rows = Buffer.concat([...Array(size).keys()].map((y) => Buffer.from([0, ...[...Array(size).keys()].flatMap((x) => (color(x, y) ? [...color(x, y), 255] : [0, 0, 0, 0]))])));
	const chunk = (type, data) => {
		const body = Buffer.concat([Buffer.from(type), data]);
		const length = Buffer.alloc(4), sum = Buffer.alloc(4);
		length.writeUInt32BE(data.length);
		sum.writeUInt32BE(zlib.crc32(body));
		return Buffer.concat([length, body, sum]);
	};
	const head = Buffer.from([0, 0, 0, size, 0, 0, 0, size, 8, 6, 0, 0, 0]);
	return Buffer.concat([Buffer.from("\x89PNG\r\n\x1a\n", "latin1"), chunk("IHDR", head), chunk("IDAT", zlib.deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
}

const edge = (x, y) => x === 0 || y === 0 || x === 15 || y === 15;
const texture = (name, color, size) => write(`assets/frosttest/textures/${name}.png`, png(color, size));
texture("block/ice_lamp", (x, y) => (edge(x, y) ? [60, 90, 130] : Math.hypot(x - 7.5, y - 7.5) < 5 ? [240, 250, 255] : [140, 200, 240]));
texture("block/ice_pillar", (x) => (x % 4 === 0 ? [70, 120, 170] : [150, 205, 235]));
texture("block/ice_pillar_top", (x, y) => (edge(x, y) ? [70, 120, 170] : [205, 235, 250]));
texture("item/shard", (x, y) => (Math.abs(x + y - 15) < 4 && Math.abs(x - y) < 9 ? [170, 225, 250] : null));

texture("entity/ice_cow", (x, y) => (y % 8 < 4 ? [40, 110, 200] : [215, 240, 255]), 64);

texture("block/slush_still", (x, y) => ((x * 7 + y * 3) % 11 < 3 ? [250, 170, 210] : [220, 90, 160]));
texture("block/slush_flow", (x, y) => (x % 8 < 2 ? [250, 170, 210] : [200, 70, 140]), 32);

const model = (name) => ({ model: `frosttest:block/${name}` });
write("assets/frosttest/blockstates/ice_lamp.json", { variants: { "": model("ice_lamp") } });
write("assets/frosttest/blockstates/ice_pillar.json", {
	variants: { "axis=y": model("ice_pillar"), "axis=z": { ...model("ice_pillar"), x: 90 }, "axis=x": { ...model("ice_pillar"), x: 90, y: 90 } },
});
write("assets/frosttest/blockstates/ice_slab.json", {
	variants: { "type=bottom": model("ice_slab"), "type=top": model("ice_slab_top"), "type=double": model("ice_lamp") },
});
write("assets/frosttest/blockstates/slush.json", { variants: { "": model("slush") } });
write("assets/frosttest/models/block/slush.json", { textures: { particle: "frosttest:block/slush_still" } });
write("assets/frosttest/models/block/ice_lamp.json", { parent: "minecraft:block/cube_all", textures: { all: "frosttest:block/ice_lamp" } });
write("assets/frosttest/models/block/ice_pillar.json", {
	parent: "minecraft:block/cube_column",
	textures: { end: "frosttest:block/ice_pillar_top", side: "frosttest:block/ice_pillar" },
});
const slab = { bottom: "frosttest:block/ice_pillar_top", top: "frosttest:block/ice_pillar_top", side: "frosttest:block/ice_lamp" };
write("assets/frosttest/models/block/ice_slab.json", { parent: "minecraft:block/slab", textures: slab });
write("assets/frosttest/models/block/ice_slab_top.json", { parent: "minecraft:block/slab_top", textures: slab });
write("assets/frosttest/models/item/shard.json", { parent: "minecraft:item/generated", textures: { layer0: "frosttest:item/shard" } });
const drops = (name) => ({ type: "minecraft:block", pools: [{ rolls: 1, entries: [{ type: "minecraft:item", name: `frosttest:${name}` }] }] });
for (const name of ["ice_lamp", "ice_pillar", "ice_slab"]) {
	write(`assets/frosttest/items/${name}.json`, { model: { type: "minecraft:model", ...model(name) } });
	write(`data/frosttest/loot_table/blocks/${name}.json`, drops(name));
}
write("assets/frosttest/items/shard.json", { model: { type: "minecraft:model", model: "frosttest:item/shard" } });
write("assets/frosttest/lang/en_us.json", {
	"block.frosttest.ice_lamp": "Ice Lamp",
	"block.frosttest.ice_pillar": "Ice Pillar",
	"block.frosttest.ice_slab": "Ice Slab",
	"block.frosttest.slush": "Slush",
	"item.frosttest.shard": "Ice Shard",
	"entity.frosttest.ice_cow": "Ice Cow",
	"itemGroup.frosttest": "Frost Test",
});
write("fabric.mod.json", {
	schemaVersion: 1,
	id: "frosttest",
	version: "1.0.0",
	name: "Frost test content",
	description: "Frost's own test mod: three blocks, a fluid, an item, a creature, a line on the screen and a page.",
	entrypoints: { main: ["dev.frostclient.testcontent.ContentMod"], client: ["dev.frostclient.testcontent.ContentClient"] },
	depends: { "fabric-api": "*", minecraft: "*" },
});
const jars = libraries.split(path.delimiter).flatMap((l) => fs.readdirSync(l, { recursive: true }).filter((f) => f.endsWith(".jar")).map((f) => path.join(l, f)));
const tool = (name, args) => execFileSync(path.join(jdk, "bin", name), args, { stdio: "inherit" });
tool("javac", ["-d", dir, "-proc:none", "-nowarn", "-cp", [client, loader, ...jars].join(path.delimiter), path.join(here, "ContentMod.java"), path.join(here, "ContentClient.java")]);
tool("jar", ["cfM", out, "-C", dir, "."]);
fs.rmSync(dir, { recursive: true });
