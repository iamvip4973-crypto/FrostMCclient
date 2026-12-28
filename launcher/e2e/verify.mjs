// Checks an installed instance against the official lists, without using any of the
// launcher's own code or files lists: everything expected is asked for again from Mojang
// and Fabric, and every file on disk is hashed.
//
// Usage: node e2e/verify.mjs <instance folder> <minecraft version> [fabric loader version]
import { createHash } from 'node:crypto';
import { readdir, readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const get = async (url) => {
	const response = await fetch(url);
	if (!response.ok) throw new Error(`${url}: ${response.status}`);
	return Buffer.from(await response.arrayBuffer());
};
const json = async (url, sha1) => {
	const bytes = await get(url);
	if (sha1 && digest('sha1', bytes) !== sha1) throw new Error(`${url} has the wrong hash`);
	return JSON.parse(bytes);
};
const digest = (kind, bytes) => createHash(kind).update(bytes).digest('hex');

async function* walk(folder) {
	for (const entry of await readdir(folder, { withFileTypes: true })) {
		const full = path.join(folder, entry.name);
		if (entry.isDirectory()) yield* walk(full);
		else yield full;
	}
}

/** Windows on a 64-bit Intel or AMD processor, which is what this test runs on. */
function wanted(library) {
	let allowed = !library.rules;
	for (const rule of library.rules ?? []) {
		if (!rule.os || rule.os.name === 'windows') allowed = rule.action === 'allow';
	}
	return allowed && !/natives-windows-(x86|arm64)$/.test(library.name);
}

export async function verify(instance, version, loader) {
	const library = path.join(instance, '../../library');
	/** Path inside the library, hash kind, hash, size. */
	const expected = new Map();
	const expect = (file, kind, hash, size) => expected.set(path.join(library, file), { kind, hash, size });

	const manifest = await json('https://piston-meta.mojang.com/mc/game/version_manifest_v2.json');
	const entry = manifest.versions.find((candidate) => candidate.id === version);
	const details = await json(entry.url, entry.sha1);
	expect(`versions/${version}/${version}.json`, 'sha1', entry.sha1);
	const { client } = details.downloads;
	expect(`versions/${version}/${version}.jar`, 'sha1', client.sha1, client.size);
	for (const item of details.libraries.filter(wanted)) {
		const native = item.downloads.classifiers?.[item.natives?.windows?.replace('${arch}', '64')];
		for (const artifact of [item.downloads.artifact, native].filter(Boolean)) {
			expect(`libraries/${artifact.path}`, 'sha1', artifact.sha1, artifact.size);
		}
	}
	const log = details.logging?.client?.file;
	if (log) expect(`assets/log_configs/${log.id}`, 'sha1', log.sha1, log.size);
	const index = details.assetIndex;
	expect(`assets/indexes/${index.id}.json`, 'sha1', index.sha1, index.size);
	for (const { hash, size } of Object.values((await json(index.url, index.sha1)).objects)) {
		expect(`assets/objects/${hash.slice(0, 2)}/${hash}`, 'sha1', hash, size);
	}
	if (loader) {
		const profile = await json(
			`https://meta.fabricmc.net/v2/versions/loader/${version}/${loader}/profile/json`,
		);
		for (const { name } of profile.libraries) {
			const [group, id, number] = name.split(':');
			const file = `${group.replaceAll('.', '/')}/${id}/${number}/${id}-${number}.jar`;
			// The hash next to the file on the server, not the one in the profile.
			const sidecar = await get(`https://maven.fabricmc.net/${file}.sha256`);
			expect(`libraries/${file}`, 'sha256', sidecar.toString().trim());
		}
	}

	const problems = [];
	let bytes = 0;
	const check = async (file, { kind, hash, size }) => {
		const content = await readFile(file).catch(() => null);
		if (!content) return problems.push(`missing ${file}`);
		bytes += content.length;
		if (size !== undefined && size !== content.length) problems.push(`wrong size ${file}`);
		if (digest(kind, content) !== hash) problems.push(`wrong hash ${file}`);
	};
	for (const [file, about] of expected) await check(file, about);

	// Java that Frost downloaded: its own list, also fetched again.
	const runtimes = path.join(library, 'runtimes');
	let javaFiles = 0;
	const all = await json(
		'https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json',
	);
	for (const folder of await readdir(runtimes).catch(() => [])) {
		if (!(await stat(path.join(runtimes, folder))).isDirectory()) continue;
		const [component, [runtime]] = Object.entries(all['windows-x64']).find(
			([name, [first]]) => first && folder === `${name}-${first.version.name}`,
		);
		const list = await json(runtime.manifest.url, runtime.manifest.sha1);
		for (const [name, file] of Object.entries(list.files)) {
			if (file.type !== 'file') continue;
			javaFiles++;
			const { sha1, size } = file.downloads.raw;
			await check(path.join(runtimes, folder, name), { kind: 'sha1', hash: sha1, size });
		}
		console.log(`      java: ${component} ${runtime.version.name}`);
	}
	const leftovers = [];
	for await (const file of walk(library)) if (file.endsWith('.part')) leftovers.push(file);
	return { files: expected.size, javaFiles, bytes, problems, leftovers };
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
	const result = await verify(...process.argv.slice(2));
	console.log(JSON.stringify(result, null, 2));
	process.exitCode = result.problems.length > 0 ? 1 : 0;
}
