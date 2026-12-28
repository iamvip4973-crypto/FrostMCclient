// Puts a release together in release/: the launcher, which has Frost Classic and Frost Native inside, its installer, what the
// licences of others ask for, and the sums of the files. Everything has to be built before, see README.md.
//
//   node tools/release.mjs [path to frost-launcher.exe]
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const out = join(root, "release");
const isLicence = (name) => /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(name) && !/\.(rs|js|ts)$/i.test(name);
const textsOf = (folder) =>
	readdirSync(folder, { withFileTypes: true })
		.filter((f) => f.isFile() && isLicence(f.name))
		.map((f) => readFileSync(join(folder, f.name), "utf8").replaceAll("\r\n", "\n").trim());

/** What is in the program for Windows, without tools that only build it. */
function crates(folder) {
	const args = ["metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"];
	const all = JSON.parse(execFileSync("cargo", args, { cwd: join(root, folder), maxBuffer: 1 << 28 }));
	const nodes = new Map(all.resolve.nodes.map((n) => [n.id, n]));
	const used = new Set();
	const visit = (id) => {
		if (used.has(id)) return;
		used.add(id);
		for (const dep of nodes.get(id).deps) if (dep.dep_kinds.some((k) => k.kind === null)) visit(dep.pkg);
	};
	all.workspace_members.forEach(visit);
	return all.packages
		.filter((p) => p.source && used.has(p.id))
		.map((p) => ({ name: `${p.name} ${p.version}`, licence: p.license, from: p.repository, texts: textsOf(dirname(p.manifest_path)) }));
}

function packages() {
	const { packages: all } = JSON.parse(readFileSync(join(root, "launcher/package-lock.json"), "utf8"));
	return Object.entries(all)
		.filter(([path, p]) => path && !p.dev && !p.optional && existsSync(join(root, "launcher", path)))
		.map(([path, p]) => {
			const name = path.split("node_modules/").pop();
			return { name: `${name} ${p.version}`, licence: p.license, from: `https://www.npmjs.com/package/${name}`, texts: textsOf(join(root, "launcher", path)) };
		});
}

// The crate that brings the library along does not bring its licence.
const WEBVIEW2 = `Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following
conditions are met:

   * Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following
     disclaimer in the documentation and/or other materials provided with the distribution.
   * The name of Microsoft Corporation, or the names of its contributors may not be used to endorse or promote products
     derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING,
BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT
SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`;
const fonts = join(root, "engine/client/fonts");
const parts = new Map([...crates("engine"), ...crates("launcher/src-tauri"), ...crates("native"), ...packages()].map((p) => [p.name, p]));
parts.set("fonts", { name: "Fonts of Frost Native", licence: "OFL-1.1", from: null, texts: readdirSync(fonts).filter((f) => /ofl|licen/i.test(f)).map((f) => readFileSync(join(fonts, f), "utf8").trim()) });
parts.set("webview2", { name: "WebView2Loader of the WebView2 SDK", licence: "BSD-3-Clause", from: "https://www.nuget.org/packages/Microsoft.Web.WebView2", texts: [WEBVIEW2] });
// Many have the very same text, which is there once.
const byText = new Map();
for (const p of parts.values())
	for (const text of p.texts.length ? p.texts : ["(The package has no file with the text. It is the usual one of this licence.)"])
		byText.set(text, [...(byText.get(text) ?? []), p]);
const list = [...parts.values()].sort((a, b) => a.name.localeCompare(b.name));
const notices = [
	"Frost uses the work of others. This is the list, followed by the texts of the licences.",
	"Parts under MPL-2.0 are used unchanged; their source is at the address in the list.",
	"",
	...list.map((p) => `${p.name}: ${p.licence}${p.from ? `, ${p.from}` : ""}`),
	...[...byText].map(([text, users]) => `\n${"=".repeat(100)}\n${users.map((u) => u.name).join(", ")}\n\n${text}`),
].join("\n");

mkdirSync(out, { recursive: true });
const program = resolve(process.argv[2] ?? join(root, "launcher/src-tauri/target/release/frost-launcher.exe"));
copyFileSync(program, join(out, "Frost Launcher.exe"));
writeFileSync(join(out, "THIRD_PARTY_LICENSES.txt"), `${notices}\n\n${readFileSync(join(root, "THIRD_PARTY_NOTICES.md"), "utf8")}`);
writeFileSync(join(out, "LICENSE.txt"), `${readFileSync(join(root, "LICENSE-EXCEPTION.md"), "utf8")}\n\n${readFileSync(join(root, "LICENSE"), "utf8")}`);
copyFileSync(join(root, "docs/native/TESTING.md"), join(out, "TESTING.md"));
// Tauri gets NSIS itself the first time, in a fixed version with a known hash. The licences above go into the installer.
const launcher = join(root, "launcher");
// A build with llvm-mingw does not start without this library of Microsoft next to it. One with MSVC has it inside.
const loader = join(dirname(program), "WebView2Loader.dll");
const extra = existsSync(loader) ? [loader] : [];
const { version } = JSON.parse(readFileSync(join(launcher, "package.json"), "utf8"));
execFileSync(process.execPath, ["node_modules/@tauri-apps/cli/tauri.js", "bundle", "--ci", "--bundles", "nsis", "--config", "src-tauri/tauri.installer.json",
	"--config", JSON.stringify({ bundle: { resources: Object.fromEntries(extra.map((file) => [file, basename(file)])) } })], {
	cwd: launcher,
	env: { ...process.env, CARGO_TARGET_DIR: dirname(dirname(program)) },
	stdio: "inherit",
});
copyFileSync(join(dirname(program), `bundle/nsis/Frost Launcher_${version}_x64-setup.exe`), join(out, "Frost Launcher Setup.exe"));
for (const file of extra) {
	copyFileSync(file, join(out, basename(file)));
}
const files = ["Frost Launcher Setup.exe", "Frost Launcher.exe", ...extra.map((file) => basename(file)), "LICENSE.txt", "THIRD_PARTY_LICENSES.txt", "TESTING.md"];
const sums = files.map((f) => `${createHash("sha256").update(readFileSync(join(out, f))).digest("hex")}  ${f}`);
writeFileSync(join(out, "SHA256SUMS.txt"), `${sums.join("\n")}\n`);
const without = list.filter((p) => !p.texts.length).map((p) => p.name);
console.log(`${list.length} parts, ${without.length} without a text: ${without.join(", ")}\n${sums.join("\n")}`);
