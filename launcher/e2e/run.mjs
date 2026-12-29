// End-to-end test of the real desktop app on Windows.
//
// Starts the built launcher with its own empty data folder, connects to its WebView2 over
// the DevTools protocol, and clicks through it like a person would. Restarts it to check
// what was saved. Screenshots go to e2e/output.
//
// Usage: npm run app:build, then npm run e2e
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { executable, invoke, launcher, open, passed, problems, shot as capture, sleep, start, step, until } from './driver.mjs';

const output = path.join(launcher, 'e2e/output');
const home = path.join(output, 'home');
const shots = path.join(output, 'screenshots');
const shot = (page, name) => capture(page, path.join(shots, `${name}.png`));

/** Asks Windows, because a WebView2 page is not told that its window is minimized. */
function isMinimized() {
	// Looks at the window of this test only: the user may have a launcher of their own open.
	const script = `
		Add-Type -Name Win -Namespace Frost -MemberDefinition '
			[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string type, string title);
			[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
			[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);'
		$window = [IntPtr]::Zero
		do {
			$window = [Frost.Win]::FindWindowEx([IntPtr]::Zero, $window, 'Tauri Window', 'Frost Launcher')
			$owner = [uint32]0
			[void][Frost.Win]::GetWindowThreadProcessId($window, [ref]$owner)
		} until ($window -eq [IntPtr]::Zero -or $owner -eq ${app.child.pid})
		[Frost.Win]::IsIconic($window)`;
	return execFileSync('powershell.exe', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim() === 'True';
}

const viewport = (page) => page.evaluate(() => [window.innerWidth, window.innerHeight]);

const instanceFolders = () => readdir(path.join(home, 'instances')).catch(() => []);

await rm(output, { recursive: true, force: true });
await mkdir(shots, { recursive: true });
if (!existsSync(executable)) throw new Error(`Build the app first: ${executable} is missing`);

let app = await start(output);
try {
	let { page } = app;

	await step('first start creates the database and shows an empty home page', async () => {
		assert.ok(existsSync(path.join(home, 'launcher.db')));
		await page.getByRole('button', { name: 'Create instance' }).waitFor();
		await shot(page, '01-first-start');
	});

	await step('every page opens, also with Ctrl+number', async () => {
		const pages = [
			['Home', null],
			['Instances', 'Instances'],
			['Mods', 'Mods'],
			['Modpacks', 'Modpacks'],
			['Shaders', 'Shaders'],
			['Resource packs', 'Resource packs'],
			['Performance', 'Performance'],
			['Downloads', 'Downloads'],
			['Settings', 'Settings'],
		];
		for (const [link, heading] of pages) {
			await open(page, link);
			if (heading) await page.getByRole('heading', { level: 1, name: heading }).waitFor();
		}
		for (const [index, [, heading]] of pages.entries()) {
			await page.keyboard.press(`Control+${index + 1}`);
			if (heading) await page.getByRole('heading', { level: 1, name: heading }).waitFor();
		}
	});

	await step('without an account there is nothing but the sign-in', async () => {
		assert.deepEqual((await invoke(page, 'account_get')).value, { name: null });
		await page.getByRole('button', { name: 'Sign in', exact: true }).click();
		await page.getByRole('heading', { name: 'Sign in with Microsoft' }).waitFor();
		await shot(page, '22-account');
		await page.getByRole('button', { name: 'Cancel' }).click();
	});

	await step('signing in shows the code, the player and offline play', async () => {
		// Stand-ins for the backend: a real sign-in needs a person with an account.
		await page.evaluate(() => {
			const real = window.fetch;
			const typed = new Promise((resolve) => (window.typed = resolve));
			const answers = {
				account_begin: () => ({ code: 'ABCD1234', page: 'https://www.microsoft.com/link' }),
				account_finish: () => typed.then(() => ({ name: 'Snowy_2' })),
				account_get: () => ({ name: 'Snowy_2' }),
				account_sign_out: () => ({ name: null }),
			};
			window.fetch = async (...request) => {
				const answer = answers[String(request[0]).split('ipc.localhost/')[1]];
				if (!answer) return real(...request);
				const headers = { 'Content-Type': 'application/json', 'Tauri-Response': 'ok' };
				return new Response(JSON.stringify(await answer()), { headers });
			};
			window.standIn = () => (window.fetch = real);
		});
		await page.getByRole('button', { name: 'Sign in', exact: true }).click();
		await page.getByRole('button', { name: 'Get a code' }).click();
		await page.getByText('ABCD1234').waitFor();
		await shot(page, '27-sign-in');
		await page.evaluate(() => window.typed());
		await page.getByRole('button', { name: 'Snowy_2' }).click();
		await page.getByRole('switch', { name: 'Play offline' }).click();
		await until('the choice', async () => (await invoke(page, 'settings_get')).value.play_offline);
		await shot(page, '28-signed-in');
		await page.getByRole('switch', { name: 'Play offline' }).click();
		await page.getByRole('button', { name: 'Sign out' }).click();
		await page.getByRole('button', { name: 'Sign in', exact: true }).waitFor();
		await page.evaluate(() => window.standIn());
	});

	await step('an empty name is refused with a message at the field', async () => {
		await open(page, 'Instances');
		await page.getByRole('button', { name: 'New instance' }).click();
		await page.getByRole('button', { name: 'Create instance' }).click();
		await page.getByRole('alert').getByText('Give the instance a name.').waitFor();
		assert.deepEqual(await instanceFolders(), []);
	});

	await step('creating an instance makes its folders', async () => {
		await page.getByLabel('Name', { exact: true }).fill('Survival');
		await shot(page, '02-new-instance');
		await page.getByRole('button', { name: 'Create instance' }).click();
		await page.getByRole('heading', { level: 2, name: 'Survival' }).waitFor();
		const [folder] = await instanceFolders();
		assert.match(folder, /^survival-[0-9a-f]{8}$/);
		const inside = (await readdir(path.join(home, 'instances', folder))).sort();
		assert.deepEqual(inside, [
			'.frost-instance',
			'config',
			'logs',
			'mods',
			'resourcepacks',
			'saves',
			'shaderpacks',
		]);
	});

	await step('loaders without a build cannot be chosen', async () => {
		await page.getByRole('button', { name: 'New instance' }).click();
		await page.getByLabel('Name', { exact: true }).fill('Classic PvP');
		await page.getByLabel('Minecraft version').selectOption('1.8.9');
		assert.ok(await page.getByRole('radio', { name: /^Fabric/ }).isDisabled());
		assert.ok(await page.getByRole('radio', { name: /^Vanilla/ }).isChecked());
		assert.ok(await page.getByRole('switch', { name: 'Frost modules' }).isDisabled());
		await page.getByRole('radio', { name: /^Forge/ }).check();
		await shot(page, '03-loader-support');
		await page.getByRole('button', { name: 'Create instance' }).click();
		await page.getByRole('heading', { level: 2, name: 'Classic PvP' }).waitFor();
	});

	await step('a duplicate has its own copy of the files', async () => {
		const folder = (await instanceFolders()).find((name) => name.startsWith('survival'));
		const mods = path.join(home, 'instances', folder, 'mods');
		await writeFile(path.join(mods, 'example.jar'), 'not a real mod');
		await page.getByRole('button', { name: /^Survival/ }).click();
		await page.getByRole('button', { name: 'Duplicate' }).click();
		await page.getByRole('heading', { level: 2, name: 'Survival copy' }).waitFor();
		const copy = (await instanceFolders()).find((name) => name.startsWith('survival-copy'));
		assert.equal(
			await readFile(path.join(home, 'instances', copy, 'mods/example.jar'), 'utf8'),
			'not a real mod',
		);
	});

	await step('every instance wears its own banner, and it can be changed', async () => {
		const worn = () => page.locator('.rows .banner').evaluateAll((all) => all.map((one) => one.dataset.banner));
		const before = await worn();
		assert.equal(new Set(before).size, 3, before.join(', '));
		await page.getByRole('button', { name: 'Edit', exact: true }).click();
		await page.getByRole('button', { name: 'Change banner' }).click();
		assert.equal(await page.locator('.banner-choices label').count(), 10);
		await page.getByText('Eclipse', { exact: true }).click();
		await page.getByRole('button', { name: 'New landscape' }).click();
		await shot(page, '24-banner-picker');
		const chosen = await page.locator('.banner-preview .banner').getAttribute('data-banner');
		assert.match(chosen, /^eclipse:\d+$/);
		await page.getByRole('button', { name: 'Save changes' }).click();
		await page.getByRole('dialog').waitFor({ state: 'detached' });
		assert.equal(await page.locator('.details .banner').getAttribute('data-banner'), chosen);
		const { value } = await invoke(page, 'instances_list');
		assert.equal(value.instances.find((instance) => instance.name === 'Survival copy').banner, chosen);
	});

	await step('renaming and editing are saved', async () => {
		await page.getByRole('button', { name: 'Edit', exact: true }).click();
		await page.getByLabel('Name', { exact: true }).fill('Building');
		await page.getByRole('button', { name: 'Save changes' }).click();
		await page.getByRole('heading', { level: 2, name: 'Building' }).waitFor();
		await page.getByRole('button', { name: 'Set as active' }).click();
		await page.getByRole('button', { name: 'Active instance' }).waitFor();
	});

	await step('a name that is taken is refused', async () => {
		await page.getByRole('button', { name: 'Edit', exact: true }).click();
		await page.getByLabel('Name', { exact: true }).fill('survival');
		await page.getByRole('button', { name: 'Save changes' }).click();
		await page.getByRole('alert').getByText('Another instance already has this name.').waitFor();
		await page.keyboard.press('Escape');
		await page.getByRole('dialog').waitFor({ state: 'detached' });
		await shot(page, '04-instances');
		const sideways = await page.locator('.details').evaluate((box) => box.scrollWidth - box.clientWidth);
		assert.equal(sideways, 0, 'the details scroll sideways');
	});

	await step('search and filters work and are kept between pages', async () => {
		const rows = page.locator('.rows li');
		await page.getByLabel('Search instances').fill('forge');
		assert.equal(await rows.count(), 1);
		await open(page, 'Home');
		await open(page, 'Instances');
		assert.equal(await page.getByLabel('Search instances').inputValue(), 'forge');
		await page.getByLabel('Search instances').fill('zzz');
		await page.getByRole('button', { name: 'Clear search' }).click();
		assert.equal(await rows.count(), 3);
	});

	await step('home shows the active instance and offers to install it', async () => {
		await open(page, 'Home');
		await page.getByRole('heading', { level: 1, name: 'Building' }).waitFor();
		await page.getByRole('button', { name: 'Dismiss' }).first().click().catch(() => {});
		// Nothing is installed here. e2e/install.mjs goes on from this button.
		await page.getByRole('button', { name: /^Install.*Fabric 1\.21\.11/ }).waitFor();
		await sleep(4_200); // the last message leaves by itself
		await shot(page, '05-home');
	});

	await step('version and loader can be changed on the home page', async () => {
		await page.getByLabel('Minecraft', { exact: true }).click();
		await shot(page, '23-version-list');
		await page.keyboard.press('Escape');
		await page.getByLabel('Minecraft', { exact: true }).selectOption('1.21.10');
		await page.getByText('Frost modules off').first().waitFor();
		await page.getByLabel('Mod loader').selectOption('quilt');
		await until('the change to be saved', async () => {
			const { value } = await invoke(page, 'instances_list');
			const building = value.instances.find((instance) => instance.name === 'Building');
			return building.loader === 'quilt' && building.minecraft_version === '1.21.10';
		});
		// Frost can't install this loader, and the button doesn't pretend.
		assert.ok(await page.getByRole('button', { name: /^Play.*No Quilt support yet/ }).isDisabled());
		await shot(page, '06-play');
		const { value } = await invoke(page, 'instances_list');
		const refused = await invoke(page, 'game_start', { id: value.active_id });
		assert.equal(refused.error.code, 'sign_in');
		assert.match(refused.error.message, /Sign in with Microsoft first/);
		await page.getByLabel('Instance', { exact: true }).selectOption({ label: 'Survival' });
		await page.getByRole('heading', { level: 1, name: 'Survival' }).waitFor();
	});

	// Asks the real Modrinth, but downloads nothing except its pictures.
	await step('Discover searches Modrinth and shows a project', async () => {
		await open(page, 'Mods');
		await page.getByLabel('Search mods').fill('fabric api');
		await page.keyboard.press('Enter');
		const hit = page.locator('.hits button', { hasText: 'Fabric API' }).first();
		await hit.waitFor({ timeout: 30_000 });
		await sleep(2_000); // its pictures
		await shot(page, '07-mods');
		await hit.click();
		await page.getByRole('heading', { level: 2, name: 'Fabric API' }).waitFor();
		await page.locator('.description p').first().waitFor({ timeout: 30_000 });
		assert.ok(await page.getByRole('button', { name: 'Install in Survival' }).isEnabled());
		await sleep(1_000);
		await shot(page, '07-project');
		await page.getByRole('button', { name: 'Back to the results' }).click();
		await page.getByText('CurseForge', { exact: true }).click();
		await page.getByText('Frost has none yet.').waitFor();
		await page.getByRole('button', { name: 'Reset filters' }).click();
	});

	await step('installed files are listed, switched off, removed and brought back', async () => {
		await page.getByRole('tab', { name: 'Installed' }).click();
		const row = page.getByRole('row', { name: /example\.jar/ });
		await row.waitFor();
		await shot(page, '08-mods-installed');
		await row.getByRole('switch').click();
		await page.getByRole('switch', { name: 'example.jar is on', checked: false }).waitFor();
		await page.getByRole('button', { name: 'Remove example.jar' }).click();
		await page.getByRole('heading', { name: 'No mods in this instance' }).waitFor();
		await page.getByRole('button', { name: 'Undo last change' }).click();
		await row.getByRole('switch').click();
		await page.getByRole('switch', { name: 'example.jar is on', checked: true }).waitFor();
	});

	await step('the other kinds open', async () => {
		for (const [name, file] of [
			['Modpacks', '09-modpacks'],
			['Shaders', '10-shaders'],
			['Resource packs', '11-resource-packs'],
			['Downloads', '12-downloads'],
		]) {
			await open(page, name);
			if (name !== 'Downloads') await page.locator('.hits').waitFor({ timeout: 30_000 });
			await sleep(1_000);
			await shot(page, file);
		}
	});

	await step('performance shows this PC and applies a preset', async () => {
		await open(page, 'Performance');
		await page.getByText('Processor').waitFor();
		const { value } = await invoke(page, 'hardware_info');
		assert.ok(value.cpu.name && value.memory_total_mb > 0);
		console.log(`      ${JSON.stringify(value)}`);
		await page.getByRole('button', { name: /^Light/ }).click();
		await page.getByRole('button', { name: 'Apply' }).click();
		await page.getByText('Survival now uses 2 GB.').waitFor();
		await shot(page, '13-performance');
	});

	await step('settings are saved at once', async () => {
		await open(page, 'Settings');
		await page.getByRole('switch', { name: 'Moving banners and snow' }).click();
		await page.getByRole('radiogroup', { name: 'Reduce motion' }).getByText('On', { exact: true }).click();
		const slider = page.getByRole('slider', { name: 'Memory' });
		await slider.focus();
		await page.keyboard.press('ArrowRight');
		await until('the settings to be saved', async () => {
			const { value } = await invoke(page, 'settings_get');
			return !value.ambient_motion && value.reduced_motion === 'on' && value.default_memory_mb === 4608;
		});
		await shot(page, '14-settings');
	});

	await step('the backend refuses bad input even without the interface', async () => {
		const { value: settings } = await invoke(page, 'settings_get');
		const rejected = async (command, args, field) => {
			const { error } = await invoke(page, command, args);
			assert.equal(error?.field, field, JSON.stringify(error));
		};
		const set = (change) => ({ settings: { ...settings, ...change } });
		await rejected('settings_update', set({ default_memory_mb: 1 }), 'default_memory_mb');
		const { value: list } = await invoke(page, 'instances_list');
		const [first] = list.instances;
		await rejected('instance_update', { id: first.id, input: { ...first, banner: '../../x' } }, 'banner');
		await rejected('settings_update', set({ data_dir: 'C:\\Windows\\Frost' }), 'data_dir');
		await rejected('settings_update', set({ data_dir: '..\\..' }), 'data_dir');
		await rejected('settings_update', set({ default_java_path: 'C:\\Windows\\explorer.exe' }), 'default_java_path');
		await rejected('instance_update', { id: first.id, input: { ...first, loader_version: '../x' } }, 'loader_version');
		for (const command of ['instance_install', 'instance_repair', 'instance_check']) {
			const unknown = await invoke(page, command, { id: '../../x' });
			assert.equal(unknown.error.code, 'not_found', command);
		}
		const { error: escaped } = await invoke(page, 'content_project', { source: 'modrinth', project: '../x', kind: 'mod', id: null });
		assert.equal(escaped.code, 'not_found');
		const outside = { id: first.id, kind: 'mod', name: '../launcher.db', force: true };
		assert.equal((await invoke(page, 'content_remove', outside)).error.code, 'install');
		assert.equal((await invoke(page, 'downloads_act', { id: '1', action: 'pause' })).error.code, 'not_found');
		const missing = await invoke(page, 'instance_delete', { id: '../../x', keepFiles: false });
		assert.equal(missing.error.code, 'not_found');
		for (const command of ['plugin:dialog|open', 'plugin:window|set_fullscreen', 'plugin:webview|internal_toggle_devtools']) {
			const denied = await invoke(page, command, {});
			assert.match(String(denied.error), /not allowed/, command);
		}
	});

	await step('an edited folder path is never deleted', async () => {
		// The unit tests edit the database. Here the marker file is taken away instead.
		const { value } = await invoke(page, 'instances_list');
		const victim = value.instances.find((instance) => instance.name === 'Building');
		const marker = path.join(victim.directory, '.frost-instance');
		const text = await readFile(marker, 'utf8');
		await rm(marker);
		await open(page, 'Instances');
		await page.getByRole('button', { name: /^Building/ }).click();
		await page.getByRole('button', { name: 'Delete', exact: true }).click();
		await page.getByRole('button', { name: 'Delete instance' }).click();
		await page.getByRole('alert').getByText('Frost did not touch').waitFor();
		assert.ok(existsSync(victim.directory));
		await writeFile(marker, text);
		await page.getByRole('button', { name: 'Cancel' }).click();
	});

	await step('deleting asks first and then uses the Recycle Bin', async () => {
		await page.getByRole('button', { name: 'Delete', exact: true }).click();
		await shot(page, '15-delete');
		await page.getByRole('button', { name: 'Delete instance' }).click();
		await page.getByText('Moved Building to the Recycle Bin.').waitFor();
		assert.equal((await instanceFolders()).length, 2);
		assert.equal(await page.locator('.rows li').count(), 2);
	});

	await step('the window controls work', async () => {
		const normal = await viewport(page);
		await page.getByRole('button', { name: 'Maximize' }).click();
		await page.getByRole('button', { name: 'Restore' }).waitFor();
		const big = await viewport(page);
		assert.ok(big[0] > normal[0], `${big} should be larger than ${normal}`);
		await open(page, 'Home');
		await shot(page, '16-home-maximized');
		await open(page, 'Instances');
		await shot(page, '25-instances-maximized');
		await open(page, 'Settings');
		await shot(page, '26-settings-maximized');
		await open(page, 'Home');
		await page.getByRole('button', { name: 'Restore' }).click();
		await page.getByRole('button', { name: 'Maximize' }).waitFor();
		assert.deepEqual(await viewport(page), normal);
		await page.getByRole('button', { name: 'Minimize' }).click();
		await until('the window to minimize', isMinimized, 20_000);
	});

	// A minimized launcher can still be closed, for example from the taskbar.
	await app.quit();

	// Pretend the user had left the window small and near the corner.
	const windowFile = path.join(home, 'window.json');
	const saved = JSON.parse(await readFile(windowFile, 'utf8'));
	console.log(`      saved window: ${JSON.stringify(saved.main)}`);
	Object.assign(saved.main, { width: 940, height: 580, x: 60, y: 40, prev_x: 60, prev_y: 40, maximized: false });
	await writeFile(windowFile, JSON.stringify(saved));

	app = await start(output);
	page = app.page;
	await step('the window opens at its saved size and position', async () => {
		const scale = await page.evaluate(() => window.devicePixelRatio);
		assert.deepEqual(await viewport(page), [Math.round(940 / scale), Math.round(580 / scale)]);
		const at = await page.evaluate(() => [window.screenX, window.screenY]);
		// Windows counts an invisible resize border of up to 8 pixels.
		const off = Math.max(Math.abs(at[0] - 60 / scale), Math.abs(at[1] - 40 / scale));
		assert.ok(off <= 8, `opened at ${at}`);
	});

	await step('nothing is cut off at the smallest window size', async () => {
		for (const [name, file] of [
			['Home', '17-small-home'],
			['Instances', '18-small-instances'],
			['Mods', '19-small-mods'],
			['Performance', '20-small-performance'],
			['Settings', '21-small-settings'],
		]) {
			await open(page, name);
			await shot(page, file);
			const sideways = await page.evaluate(() => {
				const boxes = document.querySelectorAll('main, .details, .rows');
				return Math.max(...[...boxes].map((box) => box.scrollWidth - box.clientWidth));
			});
			assert.equal(sideways, 0, `${name} scrolls sideways`);
		}
		await open(page, 'Home');
	});

	await step('instances and settings are still there after a restart', async () => {
		const { value: list } = await invoke(page, 'instances_list');
		assert.deepEqual(
			list.instances.map((instance) => [instance.name, instance.loader, instance.memory_mb]),
			[
				['Survival', 'fabric', 2048],
				['Classic PvP', 'forge', 4096],
			],
		);
		const { value: settings } = await invoke(page, 'settings_get');
		assert.equal(settings.default_memory_mb, 4608);
		assert.equal(settings.reduced_motion, 'on');
		assert.equal(await page.evaluate(() => document.documentElement.dataset.motion), 'on');
		await page.getByRole('heading', { level: 1, name: 'Survival' }).waitFor();
	});

	await step('resetting settings keeps the instances', async () => {
		await open(page, 'Settings');
		await page.getByRole('button', { name: 'Reset to defaults…' }).click();
		await page.getByRole('button', { name: 'Reset settings' }).click();
		await page.getByText('Settings are back to their defaults.').waitFor();
		const { value: settings } = await invoke(page, 'settings_get');
		assert.equal(settings.reduced_motion, 'system');
		assert.equal((await invoke(page, 'instances_list')).value.instances.length, 2);
	});
	await app.quit();

	await writeFile(path.join(home, 'launcher.db'), 'broken'.repeat(500));
	app = await start(output);
	page = app.page;
	await step('a damaged database is kept aside and explained', async () => {
		await page.getByText('The launcher database was damaged').waitFor();
		const files = await readdir(home);
		assert.ok(files.some((file) => file.startsWith('launcher.db.corrupt-')), files.join(', '));
		assert.equal((await instanceFolders()).length, 2);
	});
	await app.quit();

	await step('no page errors were logged', () => assert.deepEqual(problems, []));
	console.log(`\n${passed} steps passed`);
} catch (error) {
	console.error(error);
	await app.page.screenshot({ path: path.join(output, 'failure.png') }).catch(() => {});
	app.child.kill();
	process.exitCode = 1;
}
process.exit();
