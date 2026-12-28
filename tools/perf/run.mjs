// Measures real Minecraft 1.21.11 in several setups (tools/perf/setups.mjs) and writes one JSON
// file per launch. report.mjs turns them into tables, CSV and JSON. See docs/PERFORMANCE.md.
//
// Every launch uses the same Java, game arguments, options, window size and a fresh copy of the
// same world. Each round starts every setup once, in a random but repeatable order, so slow
// drifts (heat, background programs) spread over all setups instead of favouring one.
//
// Needs:
//   - a Minecraft 1.21.11 installation: the folder holding versions/, libraries/ and assets/.
//     The official launcher's .minecraft works once it has started 1.21.11 once; so does
//     launcher/e2e/output-launch/home/library (npm run e2e:launch);
//   - a world, made by ./gradlew runClientGameTest -PfrostPhase=perfworld (PERFORMANCE section 6);
//   - the Frost jar and Loom's mappings, both made by ./gradlew build;
//   - Java 21 to run the game, and a JDK (JAVA_HOME) to compile the agent.
//
// Usage: node tools/perf/run.mjs --java <java 21> --world <save folder> [--suite modules]
//        [--setups a,b] [--rounds 6] [--measure 30] [--warmup 35] [--scenes ...]
//        [--library <.minecraft>] [--fabric-api <jar>] [--frost <jar>] [--frost-baseline <jar>]
//        [--out build/perf-modules] [--resume]
import { execFileSync, spawn } from 'node:child_process';
import dns from 'node:dns';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, openSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { hardware } from './hardware.mjs';
import { profile, SETUPS, SUITES } from './setups.mjs';

const root = path.resolve(import.meta.dirname, '../..');
const { values: options } = parseArgs({
	options: {
		java: { type: 'string' },
		world: { type: 'string' },
		library: { type: 'string', default: path.join(root, 'launcher/e2e/output-launch/home/library') },
		suite: { type: 'string', default: 'modules' },
		setups: { type: 'string' },
		rounds: { type: 'string', default: '6' },
		measure: { type: 'string', default: '30' },
		warmup: { type: 'string', default: '35' },
		// name,yaw,pitch[,degrees per second]
		scenes: { type: 'string', default: 'landscape,0,20;sky,0,-90;pan,0,10,18' },
		seed: { type: 'string', default: '20261212' },
		'fabric-api': { type: 'string' },
		frost: { type: 'string' },
		// The earlier Frost build for setups with jar: 'baseline' (M3D: optimised against previous).
		'frost-baseline': { type: 'string' },
		out: { type: 'string' },
		resume: { type: 'boolean', default: false },
		// M3E: the render distance of every launch (simulation distance stays 5).
		'render-distance': { type: 'string', default: '12' },
		// M3E: extra mods for setups with mods: 'optimised' (a folder of jars, see setups.mjs).
		'optimised-mods': { type: 'string' },
	},
});
const VERSION = '1.21.11';
const LOADER = '0.20.1';
const FABRIC_API = '0.141.7+1.21.11';
const suite = SUITES[options.suite];
if (!suite) throw new Error(`unknown suite ${options.suite}; known: ${Object.keys(SUITES).join(', ')}`);
const setups = options.setups ? options.setups.split(',') : suite.setups;
for (const name of setups) if (!SETUPS[name]) throw new Error(`unknown setup ${name}`);
if (!options.java || !options.world) throw new Error('--java and --world are required');
const out = path.resolve(options.out ?? path.join(root, `build/perf-${options.suite}`));
const java = path.resolve(options.java);
const world = path.resolve(options.world);
for (const [what, file] of [['--java', java], ['--world', path.join(world, 'level.dat')], ['--library', path.join(options.library, 'versions', VERSION)]]) {
	if (!existsSync(file)) throw new Error(`${what}: ${file} does not exist`);
}

const files = (folder, pattern) => existsSync(folder)
	? readdirSync(folder, { recursive: true }).filter((name) => pattern.test(name)).map((name) => path.join(folder, name))
	: [];
const only = (list, what, hint) => {
	if (list.length !== 1) throw new Error(`expected one ${what}, found ${list.length}${list.length ? `: ${list.join(', ')}` : ''}. ${hint}`);
	return list[0];
};

// ---------------------------------------------------------------- what to start

const OS = { win32: 'windows', darwin: 'osx', linux: 'linux' }[process.platform];
const ARCH = { x64: '', arm64: 'arm64', ia32: 'x86' }[process.arch];
const allowed = (rules) => {
	let result = !rules;
	for (const rule of rules ?? []) {
		const matches = !rule.os || ((!rule.os.name || rule.os.name === OS) && (!rule.os.arch || rule.os.arch === (ARCH || 'x86_64')));
		if (matches) result = rule.action === 'allow';
	}
	return result;
};
// LWJGL ships one native jar per system and processor, e.g. "natives-windows-arm64".
const nativeFits = (name) => {
	const match = /:natives-(windows|linux|macos)(?:-(\w+))?$/.exec(name);
	return !match || ((match[1] === 'macos' ? 'osx' : match[1]) === OS && (match[2] ?? '') === ARCH);
};
const meta = JSON.parse(readFileSync(path.join(options.library, 'versions', VERSION, `${VERSION}.json`), 'utf8'));
const libraries = meta.libraries
	.filter((entry) => allowed(entry.rules) && entry.downloads?.artifact && nativeFits(entry.name))
	.map((entry) => path.join(options.library, 'libraries', entry.downloads.artifact.path));
const client = path.join(options.library, 'versions', VERSION, `${VERSION}.jar`);
// The installation's own copy if it has one, else Fabric's server, kept for the next run.
const fabricProfile = await (async () => {
	const local = [path.join(options.library, 'versions', `fabric-loader-${LOADER}-${VERSION}`, `fabric-loader-${LOADER}-${VERSION}.json`),
		path.join(out, 'fabric-profile.json')].find(existsSync);
	if (local) return JSON.parse(readFileSync(local, 'utf8'));
	dns.setDefaultResultOrder('ipv4first'); // IPv6 timed out on the test PC
	const response = await fetch(`https://meta.fabricmc.net/v2/versions/loader/${VERSION}/${LOADER}/profile/json`);
	if (!response.ok) throw new Error(`Fabric's server answered ${response.status}`);
	const text = await response.text();
	mkdirSync(out, { recursive: true });
	writeFileSync(path.join(out, 'fabric-profile.json'), text);
	return JSON.parse(text);
})();
const fabricLibraries = fabricProfile.libraries.map(({ name }) => {
	const [group, artifact, version] = name.split(':');
	return path.join(options.library, 'libraries', ...group.split('.'), artifact, version, `${artifact}-${version}.jar`);
});
const missing = [...libraries, client, ...(setups.some((name) => SETUPS[name].loader === 'fabric') ? fabricLibraries : [])].filter((file) => !existsSync(file));
if (missing.length) {
	throw new Error(`missing ${missing.length} files, first ${missing[0]}. Start ${VERSION} (and Fabric Loader ${LOADER}) once from that installation.`);
}

// Gradle's cache holds Fabric API and Loom's mappings after ./gradlew build.
const gradleHome = process.env.GRADLE_USER_HOME
	?? [path.join(root, '.gradle/user-home'), path.join(os.homedir(), '.gradle')].find((folder) => existsSync(path.join(folder, 'caches')));
const cache = path.join(gradleHome ?? '', 'caches');
const fabricApi = options['fabric-api'] ? path.resolve(options['fabric-api'])
	: only(files(path.join(cache, 'modules-2/files-2.1/net.fabricmc.fabric-api/fabric-api', FABRIC_API), /\.jar$/)
		.filter((name) => !name.includes('sources')), 'Fabric API jar', 'Run ./gradlew build, set GRADLE_USER_HOME, or pass --fabric-api.');
const frost = options.frost ? path.resolve(options.frost)
	: only(files(path.join(root, 'build/libs'), /^frost-client-.*\.jar$/).filter((name) => !name.includes('sources')), 'Frost jar', 'Run ./gradlew build.');
const frostBaseline = options['frost-baseline'] ? path.resolve(options['frost-baseline']) : null;
if (setups.some((name) => SETUPS[name].jar === 'baseline') && !(frostBaseline && existsSync(frostBaseline))) {
	throw new Error('these setups need --frost-baseline <the earlier Frost jar>');
}
// M3E: Sodium, Lithium, FerriteCore and ImmediatelyFast for the "optimised" setups, from a folder.
const optimisedMods = options['optimised-mods'] ? readdirSync(path.resolve(options['optimised-mods']))
	.filter((name) => name.endsWith('.jar')).map((name) => path.join(path.resolve(options['optimised-mods']), name)) : [];
if (setups.some((name) => SETUPS[name].mods === 'optimised') && !optimisedMods.length) {
	throw new Error('these setups need --optimised-mods <folder of mod jars>');
}
// Which bytes ran: the checkout's commit alone does not say which jar was copied.
const sha256 = (file) => (file && existsSync(file) ? createHash('sha256').update(readFileSync(file)).digest('hex') : null);

// ---------------------------------------------------------------- names for the agent

const wanted = {
	'net/minecraft/client/Minecraft': { as: 'minecraft', fields: ['instance', 'gui', 'level', 'player', 'screen'] },
	'net/minecraft/client/gui/Gui': { fields: ['debugOverlay'] },
	'net/minecraft/client/gui/components/DebugScreenOverlay': { fields: ['frameTimeLogger'] },
	'net/minecraft/util/debugchart/LocalSampleLogger': { fields: ['samples', 'start', 'size'] },
	'net/minecraft/world/entity/Entity': { as: 'entity', fields: ['yRot', 'xRot', 'yRotO', 'xRotO'],
		methods: { setPos: '(DDD)V', getX: '()D', getY: '()D', getZ: '()D' } },
};
const names = { vanilla: {}, fabric: {} };
{
	const mappings = only(files(path.join(cache, 'fabric-loom', VERSION), /[\\/]mappings\.tiny$/), 'mappings.tiny', 'Run ./gradlew build, or set GRADLE_USER_HOME.');
	let current;
	for (const line of readFileSync(mappings, 'utf8').split('\n')) {
		const part = line.trimEnd().split('\t');
		if (part[0] === 'c') {
			current = wanted[part[3]];
			if (current?.as) {
				names.vanilla[current.as] = part[1].replaceAll('/', '.');
				names.fabric[current.as] = part[2].replaceAll('/', '.');
			}
		} else if (current && part[1] === 'f' && current.fields.includes(part[5])) {
			names.vanilla[part[5]] = part[3];
			names.fabric[part[5]] = part[4];
		} else if (current?.methods && part[1] === 'm' && current.methods[part[5]] === part[2]) {
			// M3E: flying scenes move the player (FrameAgent).
			names.vanilla[part[5]] = part[3];
			names.fabric[part[5]] = part[4];
		}
	}
}

mkdirSync(path.join(out, 'agent'), { recursive: true });
const agent = path.join(out, 'agent/frame-agent.jar');
const tools = [process.env.JAVA_HOME && path.join(process.env.JAVA_HOME, 'bin'), path.dirname(java)]
	.find((folder) => folder && existsSync(path.join(folder, process.platform === 'win32' ? 'javac.exe' : 'javac')));
if (!tools) throw new Error('no javac: set JAVA_HOME to a JDK 21 or newer');
execFileSync(path.join(tools, 'javac'), ['--release', '21', '-Xlint:-options', '-d', path.join(out, 'agent/classes'), path.join(import.meta.dirname, 'agent/FrameAgent.java')], { stdio: 'inherit' });
writeFileSync(path.join(out, 'agent/manifest.txt'), 'Premain-Class: dev.frostclient.perfagent.FrameAgent\n');
execFileSync(path.join(tools, 'jar'), ['cfm', agent, path.join(out, 'agent/manifest.txt'), '-C', path.join(out, 'agent/classes'), '.']);

// ---------------------------------------------------------------- one launch

const gameOptions = [
	`version:${4671}`, `renderDistance:${Number(options['render-distance'])}`, 'simulationDistance:5', 'enableVsync:false', 'maxFps:260',
	'inactivityFpsLimit:"minimized"', 'pauseOnLostFocus:false', 'onboardAccessibility:false', 'tutorialStep:none',
	'fullscreen:false', 'narrator:0', 'soundCategory_master:0.0', 'realmsNotifications:false', 'joinedFirstServer:true',
].join('\n'); // Everything else is the game's default, the same on every PC because the file is new.

/** Working set and private memory of a running process, or nulls where the system does not say. */
function processMemory(pid) {
	try {
		if (process.platform === 'win32') {
			const text = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
				`Get-Process -Id ${pid} | Select-Object WorkingSet64,PrivateMemorySize64 | ConvertTo-Json -Compress`], { encoding: 'utf8', timeout: 30_000 });
			const data = JSON.parse(text);
			return { workingSet: data.WorkingSet64, privateBytes: data.PrivateMemorySize64 };
		}
		if (process.platform === 'linux') {
			const status = readFileSync(`/proc/${pid}/status`, 'utf8');
			const kb = (key) => Number(new RegExp(`${key}:\\s+(\\d+)`).exec(status)?.[1]) * 1024 || null;
			return { workingSet: kb('VmRSS'), privateBytes: kb('RssAnon') };
		}
		const rss = Number(execFileSync('ps', ['-o', 'rss=', '-p', String(pid)], { encoding: 'utf8' }).trim());
		return { workingSet: rss * 1024 || null, privateBytes: null };
	} catch {
		return { workingSet: null, privateBytes: null };
	}
}

function launch(name, launchName) {
	const setup = SETUPS[name];
	const game = path.join(out, 'game');
	rmSync(game, { recursive: true, force: true });
	mkdirSync(path.join(game, 'saves'), { recursive: true });
	mkdirSync(path.join(game, 'mods'));
	mkdirSync(path.join(game, 'natives'));
	cpSync(world, path.join(game, 'saves/perf'), { recursive: true });
	writeFileSync(path.join(game, 'options.txt'), gameOptions);
	const fabric = setup.loader === 'fabric';
	if (fabric) cpSync(fabricApi, path.join(game, 'mods/fabric-api.jar'));
	if (setup.frost) {
		cpSync(setup.jar === 'baseline' ? frostBaseline : frost, path.join(game, 'mods/frost.jar'));
		mkdirSync(path.join(game, 'config/frostclient/profiles'), { recursive: true });
		writeFileSync(path.join(game, 'config/frostclient/profiles/default.json'), JSON.stringify(profile(setup)));
	}
	const result = path.join(out, `${launchName}.json`);
	rmSync(result, { force: true });
	if (setup.mods === 'optimised') {
		for (const jar of optimisedMods) cpSync(jar, path.join(game, 'mods', path.basename(jar)));
	}
	if (setup.config) {
		for (const [file, text] of Object.entries(setup.config)) {
			mkdirSync(path.dirname(path.join(game, 'config', file)), { recursive: true });
			writeFileSync(path.join(game, 'config', file), text);
		}
	}
	const config = { ...names[fabric ? 'fabric' : 'vanilla'], ...(setup.jfr ? { jfr: path.join(out, `${launchName}.jfr`) } : {}), out: `${result}.agent`, scenes: options.scenes, startTimeoutSeconds: 180, warmupSeconds: options.warmup, settleSeconds: 5, measureSeconds: options.measure };
	const configFile = path.join(out, 'agent/config.properties');
	writeFileSync(configFile, Object.entries(config).map(([key, value]) => `${key}=${String(value).replaceAll('\\', '/')}`).join('\n'));
	const natives = path.join(game, 'natives');
	const args = [
		'-Xms2G', '-Xmx2G', `-Djava.library.path=${natives}`, `-Djna.tmpdir=${natives}`,
		`-Dorg.lwjgl.system.SharedLibraryExtractPath=${natives}`, `-Dio.netty.native.workdir=${natives}`,
		`-Djava.io.tmpdir=${natives}`, ...(setup.properties ?? []), `-javaagent:${agent}=${configFile}`,
		'-cp', [...(fabric ? fabricLibraries : []), ...libraries, client].join(path.delimiter),
		fabric ? fabricProfile.mainClass : meta.mainClass,
		'--username', 'FrostPerf', '--version', VERSION, '--gameDir', game, '--assetsDir', path.join(options.library, 'assets'),
		'--assetIndex', meta.assetIndex.id, '--uuid', '00000000000000000000000000000000', '--accessToken', '0',
		'--width', '1280', '--height', '720', '--quickPlaySingleplayer', 'perf',
	];
	const logFile = path.join(out, `${launchName}.log`);
	const log = openSync(logFile, 'w');
	const agentResult = `${result}.agent`;
	rmSync(agentResult, { force: true });
	return new Promise((resolve, reject) => {
		const child = spawn(java, args, { cwd: game, stdio: ['ignore', log, log] });
		const limit = setTimeout(() => child.kill(), 10 * 60_000);
		let memory = null;
		// The world is a copy, so the game does not need to close in the normal way. Memory is read
		// after the last scene, so reading it cannot disturb a measurement.
		const watch = setInterval(() => {
			if (memory || !existsSync(agentResult)) return;
			memory = processMemory(child.pid);
			child.kill();
		}, 500);
		child.on('error', reject);
		child.on('exit', (code) => {
			clearTimeout(limit);
			clearInterval(watch);
			if (!existsSync(agentResult)) {
				reject(new Error(`${launchName} ended with code ${code}, see ${launchName}.log and ${launchName}.json.agent.error`));
				return;
			}
			const data = JSON.parse(readFileSync(agentResult, 'utf8'));
			const text = readFileSync(logFile, 'utf8');
			const core = /Rust native core active/.test(text) ? 'rust' : /using Java fallback/.test(text) ? 'java' : null;
			const launchData = { setup: name, process: memory, frostCore: core, ...data };
			writeFileSync(result, JSON.stringify(launchData));
			rmSync(agentResult, { force: true });
			resolve(launchData);
		});
	});
}

// ---------------------------------------------------------------- rounds

let state = Number(options.seed) >>> 0;
const random = () => {
	state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
	return state / 2 ** 32;
};
const runFile = path.join(out, 'run.json');
if (!options.resume || !existsSync(runFile)) {
	writeFileSync(runFile, JSON.stringify({
		started: new Date().toISOString(), suite: options.suite, setups, rounds: Number(options.rounds),
		measureSeconds: Number(options.measure), warmupSeconds: Number(options.warmup), settleSeconds: 5, scenes: options.scenes,
		seed: options.seed, minecraft: VERSION, fabricLoader: LOADER, fabricApi: FABRIC_API, java, jvmArgs: '-Xms2G -Xmx2G',
		window: '1280x720', gameOptions, renderDistance: Number(options['render-distance']),
		optimisedMods: optimisedMods.map((file) => ({ file: path.basename(file), sha256: sha256(file) })), frost, frostSha256: sha256(frost), frostBaseline, frostBaselineSha256: sha256(frostBaseline), frostCommit: (() => {
			try {
				return execFileSync('git', ['rev-parse', '--short', 'HEAD'], { cwd: root, encoding: 'utf8' }).trim();
			} catch {
				return null;
			}
		})(), hardware: hardware(),
	}, null, '\t'));
}
for (let round = 1; round <= Number(options.rounds); round++) {
	const order = [...setups];
	for (let i = order.length - 1; i > 0; i--) {
		const other = Math.floor(random() * (i + 1));
		[order[i], order[other]] = [order[other], order[i]];
	}
	for (const name of order) {
		const launchName = `r${String(round).padStart(2, '0')}-${name}`;
		if (options.resume && existsSync(path.join(out, `${launchName}.json`))) continue;
		try {
			const { scenes, frostCore } = await launch(name, launchName);
			console.log(`${new Date().toISOString().slice(11, 19)} ${launchName}${frostCore ? ` (${frostCore})` : ''}: ${scenes.map((scene) => `${scene.name} ${(scene.frames.length * 1e9 / scene.wallNanos).toFixed(1)} FPS`).join(', ')}`);
		} catch (error) {
			console.log(`FAILED ${error.message}`);
		}
	}
}
console.log(`finished. Report: node tools/perf/report.mjs ${path.relative(process.cwd(), out)}`);
