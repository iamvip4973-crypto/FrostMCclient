// Puts the built Frost mod where the launcher's build picks it up, with its SHA-256.
//
//   ./gradlew build -PfrostNative=require      (in the repository)
//   npm run frost:stage [path to the jar]      (in launcher/)
//
// The jar is never committed: src-tauri/frost/ is ignored by Git.
import { createHash } from "node:crypto";
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { inflateRawSync } from "node:zlib";

const launcher = dirname(dirname(fileURLToPath(import.meta.url)));
const MOD_FILE = "fabric.mod.json";
const NATIVE = "natives/windows-x86_64/frost_native.dll";

function findJar() {
	const libs = resolve(launcher, "../build/libs");
	const jars = readdirSync(libs).filter((name) => /^frost-client-.*(?<!-sources)\.jar$/.test(name));
	if (jars.length !== 1) throw new Error(`expected one jar in ${libs}, found: ${jars.join(", ") || "none"}`);
	return join(libs, jars[0]);
}

/** Reads the central directory of a zip file: just enough to look into our own jar. */
function entries(zip) {
	const end = zip.lastIndexOf(Buffer.from([0x50, 0x4b, 5, 6]));
	if (end < 0) throw new Error("not a jar file");
	const found = new Map();
	let at = zip.readUInt32LE(end + 16);
	for (let left = zip.readUInt16LE(end + 10); left > 0; left--) {
		const nameLength = zip.readUInt16LE(at + 28);
		const name = zip.toString("utf8", at + 46, at + 46 + nameLength);
		found.set(name, {
			method: zip.readUInt16LE(at + 10),
			size: zip.readUInt32LE(at + 20),
			offset: zip.readUInt32LE(at + 42),
		});
		at += 46 + nameLength + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32);
	}
	return found;
}

function read(zip, { method, size, offset }) {
	const start = offset + 30 + zip.readUInt16LE(offset + 26) + zip.readUInt16LE(offset + 28);
	const data = zip.subarray(start, start + size);
	return method === 0 ? data : inflateRawSync(data);
}

const source = process.argv[2] ? resolve(process.argv[2]) : findJar();
const jar = readFileSync(source);
const files = entries(jar);
if (!files.has(MOD_FILE)) throw new Error(`${source} is not a Fabric mod`);
// Frost works without it, but a launcher for Windows should never ship the slower half.
if (!files.has(NATIVE)) throw new Error(`${source} has no ${NATIVE}. Build with -PfrostNative=require.`);
const mod = JSON.parse(read(jar, files.get(MOD_FILE)).toString("utf8"));
if (mod.id !== "frostclient") throw new Error(`unexpected mod id ${mod.id}`);

const info = {
	version: mod.version,
	// "~1.21.11" in the mod means 1.21.11 and later fixes of 1.21, of which there are none.
	minecraft: mod.depends.minecraft.replace(/^~/, ""),
	sha256: createHash("sha256").update(jar).digest("hex"),
};
const target = join(launcher, "src-tauri/frost");
mkdirSync(target, { recursive: true });
writeFileSync(join(target, "frost-client.jar"), jar);
writeFileSync(join(target, "frost-client.json"), `${JSON.stringify(info, null, "\t")}\n`);
console.log(`staged ${source}\n${JSON.stringify(info, null, 2)}`);
