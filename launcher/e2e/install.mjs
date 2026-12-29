// Installs real Minecraft through the built launcher, from the official servers, and tries
// to break it: pause, cancel, a killed launcher, damaged files, no network.
//
// Downloads about 1 GB to e2e/output-install, which Git ignores. Not part of CI.
//
// Usage: npm run frost:stage, npm run app:build, then npm run e2e:install
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync } from 'node:fs';
import { mkdir, readdir, readFile, rm, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { invoke, launcher, open, passed, problems, shot as capture, sleep, start, step, until } from './driver.mjs';
import { verify } from './verify.mjs';

const output = path.join(launcher, 'e2e/output-install');
const library = path.join(output, 'home/library');
const shots = path.join(output, 'screenshots');
const shot = (page, name) => capture(page, path.join(shots, `${name}.png`));
const LONG = 40 * 60_000;

await rm(output, { recursive: true, force: true });
await mkdir(shots, { recursive: true });

let app = await start(output);
let { page } = app;

const instanceOf = async (name) => {
	const { value } = await invoke(page, 'instances_list');
	return value.instances.find((instance) => instance.name === name);
};
const taskOf = async (name) => (await invoke(page, 'downloads_list')).value.find((task) => task.name === name);
/** Waits for a task to end and fails early when it ends differently. */
const finished = async (name, status = 'completed') => {
	const task = await until(
		`${name} to be ${status}`,
		async () => {
			const now = await taskOf(name);
			return now && !['queued', 'running'].includes(now.status) ? now : null;
		},
		LONG,
	);
	assert.equal(task.status, status, JSON.stringify(task));
	return task;
};
const received = (name, share) =>
	until(
		`${share * 100}% of ${name}`,
		async () => {
			const task = await taskOf(name);
			assert.ok(task.status === 'running', JSON.stringify(task));
			return task.phase === 'downloading' && task.received_bytes > share * task.total_bytes ? task : null;
		},
		LONG,
	);
const create = async (name, version, vanilla) => {
	await open(page, 'Instances');
	await page.getByRole('button', { name: 'New instance' }).click();
	await page.getByLabel('Name', { exact: true }).fill(name);
	if (version) await page.getByLabel('Minecraft version').selectOption(version);
	if (vanilla) await page.getByRole('radio', { name: /^Vanilla/ }).check();
};
const save = async (name) => {
	await page.getByRole('button', { name: 'Create instance' }).click();
	await page.getByRole('heading', { level: 2, name }).waitFor();
};
const sha256 = async (file) => createHash('sha256').update(await readFile(file)).digest('hex');
const report = (result) =>
	console.log(`      ${result.files} game files and ${result.javaFiles} Java files, ${(result.bytes / 1e6).toFixed(1)} MB hashed`);

try {
	await step('the version list comes from Mojang and Fabric', async () => {
		const catalog = await until('the live list', async () => {
			const { value } = await invoke(page, 'catalog');
			return value.source === 'live' && value;
		}, 60_000);
		const releases = catalog.versions.filter((version) => version.kind === 'release');
		console.log(`      ${catalog.versions.length} versions, ${releases.length} releases, newest ${releases[0].id}`);
		const { value: runtimes } = await invoke(page, 'java_runtimes');
		console.log(`      Java on this PC: ${runtimes.map((java) => `${java.version} ${java.arch}`).join(', ') || 'none'}`);
	});

	await step('snapshots are offered only when wanted', async () => {
		const offered = () => page.getByLabel('Minecraft version').locator('option').count();
		await open(page, 'Settings');
		const before = await offered();
		await page.getByRole('switch', { name: 'Show snapshots' }).click();
		await until('more versions', async () => (await offered()) > before + 100);
		await page.getByRole('switch', { name: 'Show snapshots' }).click();
		await until('fewer versions', async () => (await offered()) === before);
	});

	await step('the editor offers tested Fabric versions', async () => {
		await create('Frost');
		const loader = page.getByLabel('Fabric Loader');
		await until('the loader list', async () => (await loader.locator('option').count()) === 2);
		await loader.scrollIntoViewIfNeeded();
		await shot(page, '01-editor');
		await save('Frost');
		await shot(page, '02-not-installed');
	});

	await step('an installation can be paused and resumed', async () => {
		await page.getByRole('button', { name: 'Install', exact: true }).click();
		await received('Frost', 0.01);
		await shot(page, '03-installing-details');
		await open(page, 'Home');
		await shot(page, '04-installing-home');
		await page.getByRole('button', { name: /^Installing/ }).click();
		await received('Frost', 0.1);
		await sleep(1_500);
		await shot(page, '05-downloading');
		await page.getByRole('button', { name: 'Pause Frost' }).click();
		const paused = await finished('Frost', 'paused');
		await sleep(2_000);
		assert.equal((await taskOf('Frost')).received_bytes, paused.received_bytes, 'a paused task stands still');
		await shot(page, '06-paused');
		// What it is working on stays as it is, also without the interface.
		const instance = await instanceOf('Frost');
		assert.equal(instance.install_state, 'installing');
		const edited = { ...instance, minecraft_version: '1.21.10', frost_integration: false };
		assert.equal((await invoke(page, 'instance_update', { id: instance.id, input: edited })).error.code, 'busy');
		const gone = await invoke(page, 'instance_delete', { id: instance.id, keepFiles: true });
		assert.equal(gone.error.code, 'busy');
		await page.getByRole('button', { name: 'Resume Frost' }).click();
	});

	await step('a cancelled installation keeps its finished files', async () => {
		const before = await received('Frost', 0.2);
		await page.getByRole('button', { name: 'Cancel Frost' }).click();
		await finished('Frost', 'cancelled');
		await shot(page, '07-cancelled');
		assert.equal((await instanceOf('Frost')).install_state, 'not_installed');
		await page.getByRole('button', { name: 'Retry Frost' }).click();
		const after = await received('Frost', 0);
		console.log(`      left before: ${before.files_total - before.files_done} files, after: ${after.files_total}`);
		assert.ok(after.files_total < before.files_total, 'finished files are not downloaded again');
		assert.ok(after.total_bytes < before.total_bytes);
	});

	await step('Minecraft 1.21.11 with Fabric and Frost is installed', async () => {
		const begin = Date.now();
		const task = await finished('Frost');
		console.log(`      ${((Date.now() - begin) / 1000).toFixed(0)} s for the rest: ${task.note}`);
		const instance = await instanceOf('Frost');
		console.log(`      ${JSON.stringify(instance.installed)}`);
		assert.equal(instance.install_state, 'installed');
		assert.equal(instance.installed.loader_version, '0.20.1');
		assert.equal(instance.installed.java_major, 21);
		assert.ok(instance.installed.java);
		await shot(page, '08-done');
		await open(page, 'Instances');
		await shot(page, '09-installed');
		await open(page, 'Home');
		await sleep(4_200);
		await shot(page, '10-home-installed');
		assert.ok(await page.getByRole('button', { name: /^Play.*Sign in first/ }).isEnabled());
	});

	await step('every file matches the official hashes', async () => {
		const { directory } = await instanceOf('Frost');
		const result = await verify(directory, '1.21.11', '0.20.1');
		report(result);
		assert.deepEqual(result.problems, []);
		assert.deepEqual(result.leftovers, []);
		const mods = path.join(directory, 'mods');
		for (const name of await readdir(mods)) console.log(`      ${name} ${await sha256(path.join(mods, name))}`);
		const staged = JSON.parse(await readFile(path.join(launcher, 'src-tauri/frost/frost-client.json'), 'utf8'));
		assert.equal(await sha256(path.join(mods, `frost-client-${staged.version}.jar`)), staged.sha256);
	});

	await step('damaged and missing files are found and only those are repaired', async () => {
		const { directory } = await instanceOf('Frost');
		const jar = path.join(library, 'versions/1.21.11/1.21.11.jar');
		const bytes = await readFile(jar);
		bytes[bytes.length >> 1] ^= 1; // one bit, the same size
		await writeFile(jar, bytes);
		const index = JSON.parse(await readFile(path.join(library, 'assets/indexes/29.json'), 'utf8'));
		const { hash } = Object.values(index.objects)[0];
		const asset = path.join(library, 'assets/objects', hash.slice(0, 2), hash);
		await rm(asset);
		const mods = path.join(directory, 'mods');
		const frost = (await readdir(mods)).find((name) => name.startsWith('frost-client'));
		await writeFile(path.join(mods, frost), 'damaged');
		await writeFile(path.join(mods, 'my-own.jar'), 'mine');
		const { mtimeMs } = await stat(path.join(library, 'assets/indexes/29.json'));

		await open(page, 'Instances');
		await page.getByRole('button', { name: 'Check files' }).click();
		console.log(`      ${(await finished('Frost')).note}`);
		const broken = await instanceOf('Frost');
		assert.equal(broken.install_state, 'repair_required');
		assert.equal(broken.install_error, '1 file is missing, 2 files are damaged.');
		await page.getByText(broken.install_error).first().waitFor();
		await shot(page, '11-repair-required');
		await page.getByRole('button', { name: 'Repair', exact: true }).click();
		const repaired = await finished('Frost');
		console.log(`      ${repaired.note}`);
		assert.equal((await instanceOf('Frost')).install_state, 'installed');
		const result = await verify(directory, '1.21.11', '0.20.1');
		assert.deepEqual(result.problems, []);
		assert.equal(await readFile(path.join(mods, 'my-own.jar'), 'utf8'), 'mine');
		assert.equal((await stat(path.join(library, 'assets/indexes/29.json'))).mtimeMs, mtimeMs, 'good files stay untouched');
	});

	await step('a second instance shares the files and stays separate', async () => {
		await create('Plain', null, true);
		await save('Plain');
		const begin = Date.now();
		await page.getByRole('button', { name: 'Install', exact: true }).click();
		const task = await finished('Plain');
		console.log(`      ${((Date.now() - begin) / 1000).toFixed(1)} s, downloaded ${task.received_bytes} bytes`);
		const { directory } = await instanceOf('Plain');
		assert.deepEqual(await readdir(path.join(directory, 'mods')), [], 'vanilla has no mods');
		assert.equal((await instanceOf('Frost')).install_state, 'installed');
		assert.deepEqual((await verify(directory, '1.21.11')).problems, []);
	});

	await step('a launcher that was killed says so, and the next try goes on', async () => {
		await create('Classic', '1.8.9', true);
		await save('Classic');
		await page.getByRole('button', { name: 'Install', exact: true }).click();
		await received('Classic', 0.2);
		app.child.kill();
		await sleep(2_000);
		app = await start(output);
		page = app.page;
		const instance = await instanceOf('Classic');
		assert.equal(instance.install_state, 'failed');
		assert.match(instance.install_error, /closed before this was finished/);
		await open(page, 'Instances');
		await page.getByRole('button', { name: /^Classic/ }).click();
		await shot(page, '12-interrupted');
		await page.getByRole('button', { name: 'Try again' }).click();
		console.log(`      ${(await finished('Classic')).note}`);
		const natives = await readdir(path.join(instance.directory, 'natives'));
		console.log(`      natives: ${natives.join(', ')}`);
		assert.ok(natives.includes('lwjgl64.dll'));
		const result = await verify(instance.directory, '1.8.9');
		report(result);
		assert.deepEqual(result.problems, []);
		assert.deepEqual(result.leftovers, []);
		await shot(page, '13-old-version');
	});

	await step('Frost downloads the Java that is missing on this PC', async () => {
		const { value: runtimes } = await invoke(page, 'java_runtimes');
		// One of these needs a Java nobody has installed here.
		const choice = [['1.16.5', 8], ['1.17.1', 16], ['1.20.1', 17], ['1.21.11', 21]].find(
			([, major]) => major !== 8 && !runtimes.some((java) => java.major === major),
		);
		assert.ok(choice, 'this PC has every Java');
		await create('Java', choice[0], true);
		await save('Java');
		await page.getByRole('button', { name: 'Install', exact: true }).click();
		console.log(`      ${choice[0]}: ${(await finished('Java')).note}`);
		const instance = await instanceOf('Java');
		console.log(`      ${JSON.stringify(instance.installed)}`);
		assert.equal(instance.installed.java_managed, true);
		const result = await verify(instance.directory, choice[0]);
		report(result);
		assert.ok(result.javaFiles > 0);
		assert.deepEqual(result.problems, []);
		await open(page, 'Performance');
		await page.getByText(/from Frost/).first().waitFor();
		await shot(page, '14-java');
	});
	await open(page, 'Downloads');
	await shot(page, '15-finished');
	await app.quit();

	// A proxy nobody listens on is the same as no network for the launcher.
	app = await start(output, { HTTPS_PROXY: 'http://127.0.0.1:9', HTTP_PROXY: 'http://127.0.0.1:9' });
	page = app.page;
	await step('without network, installed instances can be checked and others fail clearly', async () => {
		await until('the saved list', async () => (await invoke(page, 'catalog')).value.source === 'saved', 60_000);
		assert.equal((await instanceOf('Frost')).install_state, 'installed');
		await open(page, 'Instances');
		await page.getByRole('button', { name: /^Frost/ }).click();
		await page.getByRole('button', { name: 'Check files' }).click();
		assert.equal((await finished('Frost')).note, 'All files are complete and correct.');
		await create('Offline', '1.20.4', true);
		await page.getByText("Frost couldn't reach Mojang").waitFor();
		await save('Offline');
		await page.getByRole('button', { name: 'Install', exact: true }).click();
		console.log(`      ${(await finished('Offline', 'failed')).error}`);
		await page.getByRole('button', { name: 'Try again' }).waitFor();
		await shot(page, '16-failed');
		await open(page, 'Downloads');
		await shot(page, '17-failed-download');
	});
	await app.quit();

	await step('no page errors were logged', () => assert.deepEqual(problems, []));
	assert.ok(!existsSync(path.join(output, 'home/instances/library')));
	console.log(`\n${passed} steps passed`);
} catch (error) {
	console.error(error);
	await page.screenshot({ path: path.join(output, 'failure.png') }).catch(() => {});
	app.child.kill();
	process.exitCode = 1;
}
process.exit();
