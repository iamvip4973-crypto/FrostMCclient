// Installs real Minecraft through the built launcher and plays it: start, log, stop, crash,
// repair, and a launcher that closes while the game runs. Opens Minecraft several times.
//
// Downloads about 1.2 GB to e2e/output-launch, which Git ignores. Not part of CI.
// FROST_E2E_KEEP=1 uses the installations of the last run again.
//
// Usage: npm run frost:stage, npm run app:build, then npm run e2e:launch
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { invoke, launcher, open, passed, problems, shot as capture, sleep, start, step, until } from './driver.mjs';

const output = path.join(launcher, 'e2e/output-launch');
const shots = path.join(output, 'screenshots');
const shot = (page, name) => capture(page, path.join(shots, `${name}.png`));
const PLAYER = 'Frosty_1';
const LONG = 40 * 60_000;
const START = 4 * 60_000;

if (!process.env.FROST_E2E_KEEP) await rm(output, { recursive: true, force: true });
await rm(shots, { recursive: true, force: true });
await mkdir(shots, { recursive: true });

let app = await start(output);
let { page } = app;

const instanceOf = async (name) =>
	(await invoke(page, 'instances_list')).value.instances.find((instance) => instance.name === name);
const gameOf = async (name) => (await invoke(page, 'games_list')).value.find((game) => game.name === name);
const logOf = async (name) => {
	const { id } = await instanceOf(name);
	return (await invoke(page, 'game_log', { id, after: 0 })).value;
};
/** Waits for a game to reach a state and fails early when it ends differently. */
const reached = (name, state, timeout = START) =>
	until(
		`${name} to be ${state}`,
		async () => {
			const game = await gameOf(name);
			if (!game) return null;
			const ended = ['closed', 'crashed'].includes(game.state);
			assert.ok(!ended || game.state === state, JSON.stringify(game));
			return game.state === state ? game : null;
		},
		timeout,
	);
const logged = (name, pattern, timeout = START) =>
	until(
		`${pattern} in the log`,
		async () => {
			const line = (await logOf(name)).find((entry) => pattern.test(entry.text));
			if (line) console.log(`      ${line.level}: ${line.text.split('\n')[0]}`);
			return line;
		},
		timeout,
	);
const finished = (name) =>
	until(
		`${name} to be installed`,
		async () => {
			const { value } = await invoke(page, 'downloads_list');
			const task = value.find((entry) => entry.name === name);
			assert.notEqual(task?.status, 'failed', JSON.stringify(task));
			return task?.status === 'completed' ? task : null;
		},
		LONG,
	);
const install = async (name, version, vanilla) => {
	if (await instanceOf(name)) return;
	await open(page, 'Instances');
	await page.getByRole('button', { name: 'New instance' }).click();
	await page.getByLabel('Name', { exact: true }).fill(name);
	if (version) await page.getByLabel('Minecraft version').selectOption(version);
	if (vanilla) await page.getByRole('radio', { name: /^Vanilla/ }).check();
	await page.getByRole('button', { name: 'Create instance' }).click();
	await page.getByRole('heading', { level: 2, name }).waitFor();
	await page.getByRole('button', { name: 'Install', exact: true }).click();
	console.log(`      ${(await finished(name)).note}`);
};
const select = async (name) => {
	const { id } = await instanceOf(name);
	await open(page, 'Home');
	await page.getByLabel('Instance', { exact: true }).selectOption(id);
	await page.getByRole('heading', { level: 1, name }).waitFor();
	return id;
};
const playButton = () => page.getByRole('button', { name: /^Play/ });
/** Presses Play and waits until the new game is there, so the last one is not mistaken for it. */
const play = async (name) => {
	const before = (await gameOf(name))?.started_at;
	await playButton().click();
	await until('the new game', async () => {
		const game = await gameOf(name);
		return game && game.started_at !== before;
	});
};
const stopButton = () => page.getByRole('button', { name: /^Stop/ });
const javaProcesses = () =>
	execFileSync('tasklist', ['/FI', 'IMAGENAME eq java.exe', '/FO', 'CSV', '/NH'], { encoding: 'utf8' })
		.split('\n')
		.map((line) => /^"java\.exe","(\d+)"/.exec(line)?.[1])
		.filter(Boolean);

try {
	await step('Minecraft 1.21.11 with Fabric and Frost is installed', async () => {
		await until('the live list', async () => (await invoke(page, 'catalog')).value.source === 'live', 60_000);
		await install('Frost');
		const { id, ...instance } = await instanceOf('Frost');
		assert.equal(instance.install_state, 'installed');
		// A run that failed may have left them.
		await invoke(page, 'instance_update', { id, input: { ...instance, jvm_args: '' } });
	});

	await step('the first game asks for a player name and then starts', async () => {
		await select('Frost');
		if ((await invoke(page, 'settings_get')).value.player_name === '') {
			await playButton().click();
			await page.getByRole('heading', { name: 'Play in offline mode' }).waitFor();
			await shot(page, '01-player');
			await page.getByRole('textbox', { name: 'Player name' }).fill(PLAYER);
			await page.getByRole('button', { name: 'Save and play' }).click();
		} else {
			await playButton().click();
		}
		const begin = Date.now();
		await stopButton().waitFor();
		await shot(page, '02-starting');
		const game = await reached('Frost', 'running');
		console.log(`      a window after ${((Date.now() - begin) / 1000).toFixed(1)} s`);
		assert.equal(game.player, PLAYER);
		assert.ok((await instanceOf('Frost')).last_played_at >= game.started_at - 5_000);
	});

	await step('the log shows the player, Fabric and Frost with its native core', async () => {
		await logged('Frost', /Loading Minecraft 1\.21\.11 with Fabric Loader 0\.20\.1/);
		await logged('Frost', /Setting user: Frosty_1/);
		await logged('Frost', /Frost Client .* initialized \(native core/);
		await logged('Frost', /Rust native core active/);
		await logged('Frost', /Frost modules ready/);
		// The last thing a start does before the title screen.
		await logged('Frost', /Created: .*textures\/atlas\/gui/);
		const levels = new Set((await logOf('Frost')).map((line) => line.level));
		console.log(`      ${(await logOf('Frost')).length} lines, levels: ${[...levels].join(', ')}`);
		assert.ok((await logOf('Frost')).every((line) => !line.text.includes('log4j:')), 'no raw XML');
		await page.getByRole('button', { name: 'Game log' }).click();
		await page.getByText(/Setting user/).first().waitFor();
		await shot(page, '03-log');
		await page.getByRole('dialog').getByRole('button', { name: 'Close' }).last().click();
		await shot(page, '04-running');
	});

	await step('a running game keeps its files and is not started twice', async () => {
		const { id, ...instance } = await instanceOf('Frost');
		const refused = async (command, args) =>
			assert.equal((await invoke(page, command, { id, ...args })).error?.code, 'busy', command);
		await refused('game_start');
		await refused('instance_repair');
		await refused('instance_delete', { keepFiles: true });
		await refused('instance_duplicate');
		await refused('instance_update', { input: { ...instance, minecraft_version: '1.21.10', frost_integration: false } });
		assert.equal((await invoke(page, 'instance_update', { id, input: instance })).error, undefined);
	});

	await step('Stop closes the game in the normal way', async () => {
		const begin = Date.now();
		await stopButton().click();
		const game = await reached('Frost', 'closed');
		console.log(`      exit code ${game.exit_code} after ${((Date.now() - begin) / 1000).toFixed(1)} s`);
		assert.equal(game.exit_code, 0);
		await logged('Frost', /Stopping!/);
		const { directory } = await instanceOf('Frost');
		const log = await readFile(path.join(directory, 'logs/latest.log'), 'utf8');
		assert.match(log, /Stopping!/);
		assert.deepEqual(await readdir(path.join(directory, 'crash-reports')).catch(() => []), []);
		await playButton().waitFor();
		await shot(page, '05-closed');
	});

	await step('Stop saves the open world', async () => {
		const { directory } = await instanceOf('Frost');
		const saves = path.join(directory, 'saves');
		await rm(saves, { recursive: true, force: true });
		await mkdir(saves);
		// Skips the welcome screen about accessibility. A small world is enough.
		const options = path.join(directory, 'options.txt');
		const text = (await readFile(options, 'utf8')).replace(/^(onboardAccessibility|renderDistance|pauseOnLostFocus):.*\r?\n/gm, '');
		await writeFile(options, `${text.trimEnd()}\nonboardAccessibility:false\nrenderDistance:4\npauseOnLostFocus:false\n`);
		const before = javaProcesses();
		await play('Frost');
		await reached('Frost', 'running');
		await logged('Frost', /Created: .*textures\/atlas\/gui/);
		const pid = javaProcesses().find((entry) => !before.includes(entry));
		await sleep(8_000);
		const click = (x, y) =>
			console.log(
				`      ${execFileSync('powershell', ['-ExecutionPolicy', 'Bypass', '-File', path.join(launcher, 'e2e/click.ps1'), '-ProcessId', pid, '-X', x, '-Y', y], { encoding: 'utf8' }).trim()}`,
			);
		click(0.5, 0.49); // Singleplayer, which goes straight to a new world when there is none
		await sleep(4_000);
		click(0.31, 0.93); // Create New World
		await logged('Frost', /Frosty_1 joined the game/);
		await sleep(5_000);
		await shot(page, '09-in-world');
		await stopButton().click();
		const game = await reached('Frost', 'closed');
		await logged('Frost', /Stopping singleplayer server|Stopping server/);
		await logged('Frost', /All dimensions are saved/);
		console.log(`      exit code ${game.exit_code}`);
		assert.equal(game.exit_code, 0);
		const [world] = await readdir(saves);
		assert.ok(existsSync(path.join(saves, world, 'level.dat')));
	});

	await step('a start that fails says why', async () => {
		const { id, ...instance } = await instanceOf('Frost');
		const set = async (jvm_args) =>
			assert.equal((await invoke(page, 'instance_update', { id, input: { ...instance, jvm_args } })).error, undefined);
		await set('-XX:+NoSuchOption');
		await play('Frost');
		const game = await reached('Frost', 'crashed');
		console.log(`      ${game.exit_code}: ${game.reason}`);
		assert.match(game.reason, /Java arguments/);
		await page.getByText('Minecraft crashed.', { exact: true }).waitFor();
		await shot(page, '06-crashed');
		await page.getByRole('button', { name: 'Game log' }).click();
		await page.getByText(/NoSuchOption/).first().waitFor();
		await shot(page, '07-crash-log');
		await page.getByRole('dialog').getByRole('button', { name: 'Close' }).last().click();
		await set('');
	});

	await step('missing files are noticed before the start and can be repaired', async () => {
		const { directory } = await instanceOf('Frost');
		const mods = path.join(directory, 'mods');
		for (const name of await readdir(mods)) await rm(path.join(mods, name));
		await playButton().click();
		await page.getByRole('button', { name: /^Repair/ }).waitFor();
		console.log(`      ${(await instanceOf('Frost')).install_error}`);
		await shot(page, '08-repair-required');
		await page.getByRole('button', { name: /^Repair/ }).click();
		await finished('Frost');
		await playButton().waitFor();
	});

	await step('vanilla starts too, and can be ended by force', async () => {
		await install('Plain', null, true);
		const id = await select('Plain');
		await play('Plain');
		await reached('Plain', 'running');
		await logged('Plain', /Setting user: Frosty_1/);
		assert.equal((await invoke(page, 'game_stop', { id, force: true })).error, undefined);
		const game = await reached('Plain', 'closed', 20_000);
		console.log(`      exit code ${game.exit_code}`);
		assert.ok(!(await logOf('Plain')).some((line) => /fabric/i.test(line.text)));
	});

	await step('an older version starts with the Java Frost downloaded', async () => {
		await install('Older', '1.17.1', true);
		const { installed } = await instanceOf('Older');
		console.log(`      Java ${installed.java}, from Frost: ${installed.java_managed}`);
		await select('Older');
		await play('Older');
		await reached('Older', 'running');
		await logged('Older', /Setting user: Frosty_1/);
		await logged('Older', /Created: .*atlas/);
		await stopButton().click();
		console.log(`      exit code ${(await reached('Older', 'closed')).exit_code}`);
	});

	await step('a game survives when the launcher closes', async () => {
		await select('Frost');
		const before = javaProcesses();
		await play('Frost');
		await reached('Frost', 'running');
		const own = javaProcesses().filter((pid) => !before.includes(pid));
		assert.equal(own.length, 1);
		const { directory } = await instanceOf('Frost');
		await app.quit();
		const log = path.join(directory, 'logs/latest.log');
		await until('the rest of the start', async () => /textures\/atlas\/gui/.test(await readFile(log, 'utf8')), START);
		await sleep(10_000);
		assert.ok(javaProcesses().includes(own[0]), 'the game must still run');
		// Without /F this asks the window to close, like its own button.
		execFileSync('taskkill', ['/PID', own[0]]);
		await until('the game to end', () => !javaProcesses().includes(own[0]), 60_000);
		assert.match(await readFile(log, 'utf8'), /Stopping!/);
	});

	await step('no page errors were logged', () => assert.deepEqual(problems, []));
	assert.ok(existsSync(path.join(output, 'home/logs/launcher.log')));
	console.log(`\n${passed} steps passed`);
} catch (error) {
	console.error(error);
	for (const name of ['Frost', 'Plain', 'Older']) {
		const lines = await logOf(name).catch(() => []);
		if (lines?.length) console.error(`--- ${name}\n${lines.slice(-25).map((line) => line.text).join('\n')}`);
	}
	await page.screenshot({ path: path.join(output, 'failure.png') }).catch(() => {});
	// Only games this test started.
	for (const game of (await invoke(page, 'games_list').catch(() => ({ value: [] }))).value ?? []) {
		await invoke(page, 'game_stop', { id: game.instance_id, force: true }).catch(() => {});
	}
	await sleep(1_500);
	app.child.kill();
	process.exitCode = 1;
}
process.exit();
