// Starts the built launcher and drives its window. Used by run.mjs and install.mjs.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

export const launcher = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
export const executable =
	process.env.FROST_LAUNCHER_EXE ?? path.join(launcher, 'src-tauri/target/release/frost-launcher.exe');
const PORT = 9333;

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Waits until `check` returns something truthy. */
export async function until(what, check, timeout = 10_000) {
	const end = Date.now() + timeout;
	for (;;) {
		const value = await check();
		if (value) return value;
		if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
		await sleep(50);
	}
}

export let passed = 0;
export async function step(name, run) {
	try {
		await run();
		passed++;
		console.log(`ok    ${name}`);
	} catch (error) {
		console.log(`FAIL  ${name}`);
		throw error;
	}
}

/** Errors in the page. A test ends by checking that there were none. */
export const problems = [];

/** Starts the launcher with its data in `output`/home and connects to its window. */
export async function start(output, env = {}) {
	const child = spawn(executable, {
		env: {
			...process.env,
			...env,
			FROST_LAUNCHER_HOME: path.join(output, 'home'),
			WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
			// A browser profile of its own, so the test never meets a normal launcher's.
			WEBVIEW2_USER_DATA_FOLDER: path.join(output, 'webview'),
		},
		stdio: 'ignore',
	});
	const exited = new Promise((resolve) => child.once('exit', resolve));
	const browser = await until(
		'the DevTools connection',
		() => chromium.connectOverCDP(`http://127.0.0.1:${PORT}`).catch(() => null),
		30_000,
	);
	const page = await until('the page', () => browser.contexts()[0]?.pages()[0]);
	page.setDefaultTimeout(20_000);
	page.on('pageerror', (error) => problems.push(`page error: ${error.message}`));
	page.on('console', (message) => {
		if (message.type() === 'error') problems.push(`console: ${message.text()}`);
	});
	await page.locator('.sidebar, .failure').first().waitFor({ timeout: 30_000 }); // the first start after a build is slow
	const quit = async () => {
		await page.getByRole('button', { name: 'Close', exact: true }).last().click();
		const closed = await Promise.race([exited.then(() => true), sleep(8_000)]);
		assert.ok(closed, 'the close button must end the process');
		await browser.close().catch(() => {});
	};
	return { page, quit, child };
}

export const shot = async (page, file) => {
	await page.mouse.move(700, 8);
	await sleep(350); // let transitions finish
	const scrolled = await page.evaluate(() =>
		Math.max(...[...document.querySelectorAll('html, body, #root, .shell')].map((box) => box.scrollTop)),
	);
	assert.equal(scrolled, 0, 'only pages may scroll, not the window');
	await page.screenshot({ path: file });
};

export const open = (page, name) =>
	page.getByRole('navigation', { name: 'Pages' }).getByRole('link', { name, exact: true }).click();

export const invoke = (page, command, args) =>
	page.evaluate(
		([name, input]) =>
			window.__TAURI_INTERNALS__.invoke(name, input).then(
				(value) => ({ value }),
				(error) => ({ error }),
			),
		[command, args],
	);

/** Games need an account that owns Minecraft, so a person signs in in the launcher's window. */
export async function signedIn(page) {
	const name = async () => (await invoke(page, 'account_get')).value.name;
	if (!(await name())) {
		await page.getByRole('button', { name: 'Sign in', exact: true }).click();
		console.log('      Sign in with Microsoft in the window of the launcher. Waiting up to 10 minutes.');
	}
	return until('a person to sign in', name, 10 * 60_000);
}
