// Puts Frost Native where the launcher's build picks it up, with its SHA-256.
//
//   cargo build --release --locked -p frost-client      (in engine/)
//   npm run native:stage [path to the program]          (in launcher/)
//
// The program is never committed: src-tauri/frost/ is ignored by Git.
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const launcher = dirname(dirname(fileURLToPath(import.meta.url)));
const engine = resolve(launcher, "../engine");
const find = (file, pattern) => {
	const found = pattern.exec(readFileSync(join(engine, file), "utf8"));
	if (!found) throw new Error(`${file} does not say ${pattern}`);
	return found[1];
};

const source = resolve(process.argv[2] ?? join(engine, "target/release/frost-client.exe"));
const program = readFileSync(source);
if (program.toString("latin1", 0, 2) !== "MZ") throw new Error(`${source} is not a program for Windows`);
const info = {
	version: find("Cargo.toml", /^version = "(.+)"/m),
	minecraft: find("client/src/home.rs", /USUAL: &str = "(.+)"/),
	sha256: createHash("sha256").update(program).digest("hex"),
};
const target = join(launcher, "src-tauri/frost");
mkdirSync(target, { recursive: true });
writeFileSync(join(target, "frost-native.exe"), program);
writeFileSync(join(target, "frost-native.json"), `${JSON.stringify(info, null, "\t")}\n`);
console.log(`staged ${source}\n${JSON.stringify(info, null, 2)}`);
