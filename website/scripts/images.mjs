// Crops screenshots of the real programs and saves them as WebP: node scripts/images.mjs
// The sources are test pictures that are not in the repository; see docs/WEBSITE.md.
import fs from 'node:fs';
import { chromium } from 'playwright-core';

const W = '../.worktrees';
const L = `${W}/native-engine/launcher/e2e/output/screenshots`;
const PICTURES = {
	mountain: [`${W}/n01/cmp-frost2/130711.png`, 4, 4, 1210, 590],
	pulse: [`${W}/fn/d1.png`],
	modules: [`${W}/fn/d3.png`],
	loaders: [`${W}/fn/proof-loaders.png`],
	discover: [`${L}/07-mods.png`],
	// Without the news below: they are about this test version.
	launcher: [`${L}/05-home.png`, 0, 0, 1180, 452],
};
const browser = await chromium.launch({ channel: 'chrome' });
const page = await browser.newPage();
for (const [name, [file, x = 0, y = 0, w, h]] of Object.entries(PICTURES)) {
	const source = `data:image/png;base64,${fs.readFileSync(file).toString('base64')}`;
	const [url, width, height] = await page.evaluate(async ([source, x, y, w, h]) => {
		const image = new Image();
		image.src = source;
		await image.decode();
		const canvas = document.createElement('canvas');
		canvas.width = w ?? image.width;
		canvas.height = h ?? image.height;
		canvas.getContext('2d').drawImage(image, -x, -y);
		return [canvas.toDataURL('image/webp', 0.86), canvas.width, canvas.height];
	}, [source, x, y, w, h]);
	fs.writeFileSync(`public/img/${name}.webp`, Buffer.from(url.split(',')[1], 'base64'));
	console.log(name, width, height);
}
await browser.close();
