// Rebuilds src-tauri/catalog/minecraft.json: which Minecraft releases exist and which
// mod loaders have published a build for each. The launcher starts with this snapshot and
// replaces the Minecraft and Fabric parts with the live lists when it has network.
//
// Usage: npm run catalog
import { writeFile } from 'node:fs/promises';

const SOURCES = {
	minecraft: 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json',
	fabric: 'https://meta.fabricmc.net/v2/versions/game',
	quilt: 'https://meta.quiltmc.org/v3/versions/game',
	forge: 'https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json',
	neoforge: 'https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge',
};

const get = async (url) => {
	const response = await fetch(url);
	if (!response.ok) throw new Error(`${url} answered ${response.status}`);
	return response.json();
};

/**
 * NeoForge versions encode the Minecraft version without its leading "1." up to 1.21.x
 * (21.1.77 is 1.21.1, 21.0.10 is 1.21) and in full from 26.1 on (26.1.2.5 is 26.1.2,
 * 26.1.0.3 is 26.1).
 */
const neoforgeToMinecraft = (version) => {
	const [a, b, c] = version.split('.').map((part) => Number.parseInt(part, 10));
	if (Number.isNaN(a) || a < 20) return null;
	if (a >= 26) return c > 0 ? `${a}.${b}.${c}` : `${a}.${b}`;
	return b > 0 ? `1.${a}.${b}` : `1.${a}`;
};

const [minecraft, fabric, quilt, forge, neoforge] = await Promise.all(Object.values(SOURCES).map(get));

const fabricIds = new Set(fabric.map((v) => v.version));
const quiltIds = new Set(quilt.map((v) => v.version));
const forgeIds = new Set(Object.keys(forge.promos).map((key) => key.replace(/-(latest|recommended)$/, '')));
const neoforgeIds = new Set(neoforge.versions.map(neoforgeToMinecraft));

const versions = minecraft.versions
	.filter((v) => v.type === 'release')
	.map((v) => ({
		id: v.id,
		released: v.releaseTime.slice(0, 10),
		loaders: [
			fabricIds.has(v.id) && 'fabric',
			forgeIds.has(v.id) && 'forge',
			neoforgeIds.has(v.id) && 'neoforge',
			quiltIds.has(v.id) && 'quilt',
		].filter(Boolean),
	}));

const rows = versions.map((v) => `\t\t${JSON.stringify(v)}`).join(',\n');
const text = `{\n\t"generated": "${new Date().toISOString().slice(0, 10)}",\n\t"versions": [\n${rows}\n\t]\n}\n`;
await writeFile(new URL('../src-tauri/catalog/minecraft.json', import.meta.url), text);
console.log(`${versions.length} releases written`);
