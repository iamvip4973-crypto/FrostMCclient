// Opens the built site in Chrome and uses it: npm run build && npm run check. Pictures go to shots/.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { chromium } from 'playwright-core';
import { preview } from 'vite';

fs.mkdirSync('shots', { recursive: true });
const server = await preview({ preview: { port: 4179, strictPort: true }, logLevel: 'warn' });
const browser = await chromium.launch({ channel: 'chrome' });
const url = (page) => `http://localhost:4179/${page}.html`;
const problems = [];

async function open(page, width, height, reducedMotion) {
	const context = await browser.newContext({ viewport: { width, height }, reducedMotion });
	const tab = await context.newPage();
	tab.on('console', (message) => ['error', 'warning'].includes(message.type()) && problems.push(`${page}: ${message.text()}`));
	tab.on('pageerror', (error) => problems.push(`${page}: ${error}`));
	tab.on('response', (response) => response.status() >= 400 && problems.push(`${response.status()} ${response.url()}`));
	await tab.goto(url(page), { waitUntil: 'networkidle' });
	return tab;
}

async function look(page, width, height) {
	const tab = await open(page, width, height, 'reduce');
	for (let y = 0; y < (await tab.evaluate(() => document.body.scrollHeight)); y += height * 0.8) {
		await tab.evaluate((top) => scrollTo(0, top), y);
		await tab.waitForTimeout(60);
	}
	const wide = await tab.evaluate(() => document.documentElement.scrollWidth - innerWidth);
	assert.ok(wide <= 0, `${page} at ${width} is ${wide} px too wide`);
	await tab.evaluate(() => scrollTo(0, 0));
	await tab.waitForTimeout(150);
	await tab.screenshot({ path: `shots/${page}-${width}.png`, fullPage: true });
	await tab.context().close();
}

async function use() {
	const tab = await open('index', 1366, 768, 'no-preference');
	await tab.waitForFunction(() => document.querySelector('#climb').textContent === '207');
	const picture = () => tab.evaluate(() => document.querySelector('#hero-scene').toDataURL());
	const before = await picture();
	await tab.waitForTimeout(400);
	assert.notEqual(await picture(), before, 'the landscape moves');
	await tab.click('#scene-next');
	assert.equal(await tab.textContent('#scene-name'), 'First light');
	await tab.screenshot({ path: 'shots/hero-dawn.png' });

	await tab.locator('.lanes').scrollIntoViewIfNeeded();
	await tab.waitForTimeout(2500);
	await tab.screenshot({ path: 'shots/flight-playing.png' });
	await tab.check('input[name=scene][value="3"]');
	await tab.waitForTimeout(12_400);
	const frames = Number((await tab.textContent('.lane.frost .count')).replace(',', ''));
	assert.ok(frames > 2600 && frames < 2900, `${frames} frames of Frost over the mountain`);
	assert.equal(await tab.locator('.lane').count(), 3);
	await tab.check('input[name=series][value="1"]');
	assert.equal(await tab.locator('.lane').count(), 5);

	await tab.click('#compare >> text=Terrain after teleport');
	assert.equal(await tab.textContent('#compare h4'), 'Frost is last here');

	await tab.locator('.stage').scrollIntoViewIfNeeded();
	await tab.uncheck('input[value=clock]');
	assert.equal(await tab.isVisible('.part.clock'), false);
	await tab.check('input[value=night]');
	await tab.check('input[value=zoom]');
	await tab.waitForTimeout(600);
	await tab.locator('.stage').screenshot({ path: 'shots/hud-night.png' });
	await tab.uncheck('input[value=night]');
	await tab.uncheck('input[value=zoom]');
	await tab.locator('.stage').scrollIntoViewIfNeeded();
	const part = tab.locator('.part.fps');
	const [stage, box] = [await tab.locator('.stage').boundingBox(), await part.boundingBox()];
	await tab.mouse.move(box.x + 5, box.y + 5);
	await tab.mouse.down();
	await tab.mouse.move(stage.x + stage.width / 2 - box.width / 2 + 9, stage.y + 200, { steps: 6 });
	const middle = await part.boundingBox();
	assert.ok(Math.abs(middle.x + middle.width / 2 - stage.x - stage.width / 2) < 1, 'the part snaps to the middle');
	await tab.keyboard.down('w');
	await tab.locator('.stage').screenshot({ path: 'shots/hud.png' });
	assert.equal(await tab.locator('kbd.down').textContent(), 'W');
	await tab.keyboard.up('w');
	await tab.mouse.up();

	await tab.click('#motion');
	const paused = await picture();
	await tab.waitForTimeout(400);
	assert.equal(await picture(), paused, 'the pause button stops the landscapes');
	await tab.context().close();
}

const results = await Promise.allSettled([
	...[1440, 768, 390].flatMap((width) => ['index', 'benchmarks'].map((page) => look(page, width, width === 390 ? 844 : 900))),
	use(),
]);
await browser.close();
await server.close();
problems.push(...results.filter(({ status }) => status === 'rejected').map(({ reason }) => String(reason)));
console.log(problems.length ? problems.join('\n') : 'all checks passed');
process.exit(problems.length ? 1 : 0);
