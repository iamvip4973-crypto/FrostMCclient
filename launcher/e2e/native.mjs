// Installs Minecraft 26.4.1 (or FROST_E2E_VERSION) through the built launcher and plays it with Frost Native.
//
// Downloads about 700 MB, and Fabric API from Modrinth, to e2e/output-native, which Git ignores. Not part of CI.
// FROST_E2E_SEED=<a .minecraft folder> copies libraries and assets from there first; the launcher checks their hashes.
//
// With FROST_E2E_SIGN_IN=1 a person signs in with their Microsoft account and Frost is opened. Otherwise the test only
// checks that nothing opens without one.
//
// Usage: npm run frost:stage, npm run native:stage, npm run app:build, then node e2e/native.mjs
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { cpSync, readdirSync } from 'node:fs';
import { mkdir, readFile, rm } from 'node:fs/promises';
import path from 'node:path';
import { invoke, launcher, open, passed, problems, shot as capture, signedIn, sleep, start, step, until } from './driver.mjs';

const version = process.env.FROST_E2E_VERSION ?? '26.4.1';
const output = path.join(launcher, 'e2e/output-native');
const shot = (name) => capture(page, path.join(output, 'screenshots', `${name}.png`));
await rm(output, { recursive: true, force: true });
await mkdir(path.join(output, 'screenshots'), { recursive: true });
for (const folder of process.env.FROST_E2E_SEED ? ['libraries', 'assets', `versions/${version}`] : []) {
	cpSync(path.join(process.env.FROST_E2E_SEED, folder), path.join(output, 'home/library', folder), { recursive: true, dereference: true });
}

const app = await start(output);
const { page } = app;
const list = async (command) => (await invoke(page, command)).value;
const game = async () => (await list('games_list'))[0];
const reached = (state) =>
	until(
		state,
		async () => {
			const now = await game();
			assert.ok(now?.state === state || !['closed', 'crashed'].includes(now?.state), JSON.stringify(now));
			return now?.state === state && now;
		},
		120_000,
	);
const person = process.env.FROST_E2E_SIGN_IN === '1';
const runs = () => execFileSync('tasklist', { encoding: 'utf8' }).toLowerCase().includes('frost-native.exe');
const play = () => page.getByRole('button', { name: /^Play/ }).click();

try {
	await step(`an instance with ${version} gets Frost Native and is installed`, async () => {
		await until('the live list', async () => (await list('catalog')).source === 'live', 60_000);
		await open(page, 'Instances');
		await page.getByRole('button', { name: 'New instance' }).click();
		await page.getByLabel('Name', { exact: true }).fill('Native');
		await page.getByLabel('Minecraft version').selectOption(version);
		// It is off until the player chooses it.
		await page.getByRole('switch', { name: 'Frost Native' }).click();
		await page.getByRole('button', { name: 'Change banner' }).click();
		await page.getByRole('radio', { name: 'Aurora' }).check({ force: true });
		await shot('01-new');
		await page.getByRole('button', { name: 'Create instance' }).click();
		await page.getByRole('button', { name: 'Install', exact: true }).click();
		const done = await until(
			'the installation',
			async () => {
				const task = (await list('downloads_list')).find((entry) => entry.name === 'Native');
				assert.notEqual(task?.status, 'failed', JSON.stringify(task));
				return task?.status === 'completed' && task;
			},
			20 * 60_000,
		);
		console.log(`      ${done.note}`);
	});

	await step('Microsoft gives a code for signing in', async () => {
		await open(page, 'Home');
		await play();
		await page.getByRole('button', { name: 'Get a code' }).click();
		await page.getByRole('button', { name: 'Copy code and open page' }).waitFor();
		assert.match(await page.locator('.sign-in-code').innerText(), /^[A-Z0-9]{6,12}$/);
		await page.getByRole('button', { name: 'Cancel' }).click();
		assert.equal((await invoke(page, 'account_get')).value.name, null);
	});

	await step('nothing starts without an account', async () => {
		const [{ id }] = (await list('instances_list')).instances;
		assert.equal((await invoke(page, 'game_start', { id })).error?.code, 'sign_in');
		assert.equal(await game(), undefined);
		const instances = path.join(output, 'home/instances');
		const file = readdirSync(instances, { recursive: true }).find((name) => name.endsWith('frost-native.exe'));
		// Shows a message until it is ended.
		const alone = spawnSync(path.join(instances, file), ['--folder', path.join(output, 'alone')], { encoding: 'utf8', timeout: 5_000 });
		assert.match(alone.stdout + alone.stderr, /Start Frost from the Frost Launcher/);
	});

	if (person) await step('Play opens Frost Native', async () => {
		await signedIn(page);
		await open(page, 'Home');
		await play();
		const begin = Date.now();
		await reached('running');
		console.log(`      a window after ${((Date.now() - begin) / 1000).toFixed(1)} s`);
		await sleep(5_000);
		assert.equal((await game()).state, 'running');
		assert.ok(runs(), "Frost's own program must run, not Minecraft");
		const script = "(Get-CimInstance Win32_Process -Filter \"Name='frost-native.exe'\").CommandLine";
		assert.match(execFileSync('powershell', ['-NoProfile', '-Command', script], { encoding: 'utf8' }), new RegExp(`--version "?${version}.*--banner "?aurora:\\d+`));
		await shot('02-running');
	});

	if (person) await step('Stop closes it in the normal way', async () => {
		await page.getByRole('button', { name: /^Stop/ }).click();
		assert.equal((await reached('closed')).exit_code, 0);
		assert.ok(!runs());
		await shot('03-closed');
	});

	await step('Discover installs, removes and brings back a real mod', async () => {
		await open(page, 'Mods');
		await page.getByLabel('Search mods').fill('fabric api');
		await page.keyboard.press('Enter');
		await page.locator('.hits button', { hasText: 'Fabric API' }).first().click({ timeout: 30_000 });
		await page.getByRole('button', { name: 'Install in Native' }).click();
		await sleep(10_000);
		await shot('04-mod');
		await page.getByRole('button', { name: 'Back to the results' }).click();
		await page.getByRole('tab', { name: 'Installed' }).click();
		const row = page.getByRole('row', { name: /fabric-api/i });
		await row.waitFor({ timeout: 60_000 });
		await shot('05-installed');
		await row.getByRole('button', { name: /^Remove/ }).click();
		await row.waitFor({ state: 'detached' });
		await page.getByRole('button', { name: 'Undo last change' }).click();
		await row.waitFor();
		await open(page, 'Home');
	});

	if (person) await step('it starts a second time, with the mod', async () => {
		const before = (await game()).started_at;
		await play();
		await until('the new game', async () => (await game()).started_at !== before);
		await reached('running');
		await page.getByRole('button', { name: /^Stop/ }).click();
		await reached('closed');
	});

	await step('no page errors were logged', () => assert.deepEqual(problems, []));
	console.log(`\n${passed} steps passed`);
} catch (error) {
	console.error(error);
	const id = (await game().catch(() => null))?.instance_id;
	if (id) {
		console.error(((await invoke(page, 'game_log', { id, after: 0 })).value ?? []).slice(-25).map((line) => line.text).join('\n'));
		await invoke(page, 'game_stop', { id, force: true });
	}
	console.error((await readFile(path.join(output, 'home/logs/launcher.log'), 'utf8').catch(() => '')).split('\n').slice(-10).join('\n'));
	await page.screenshot({ path: path.join(output, 'failure.png') }).catch(() => {});
	process.exitCode = 1;
}
app.child.kill();
process.exit();
