import { describe, expect, it } from 'vitest';
import { paintBanner, paintScene } from '../art/scene';
import { bannerOf, bannerText, parseBanner, SCENES, suggestBanner } from './banner';

const ids = Array.from({ length: 200 }, (_, index) => `0b1f6c1e-27a4-4d0e-9a55-${index.toString(16).padStart(12, '0')}`);

describe('bannerOf', () => {
	it('always gives the same id the same banner, and spreads ids over all scenes', () => {
		const banners = ids.map((id) => bannerOf({ id, banner: null }));
		expect(ids.map((id) => bannerOf({ id, banner: null }))).toEqual(banners);
		expect(new Set(banners.map((banner) => banner.scene)).size).toBe(SCENES.length);
		expect(new Set(banners.map(bannerText)).size).toBeGreaterThan(190);
	});

	it('prefers a chosen banner and ignores one it does not know', () => {
		expect(bannerOf({ id: ids[0], banner: 'dawn:7' })).toEqual({ scene: 'dawn', seed: 7 });
		expect(bannerOf({ id: ids[0], banner: 'volcano:7' })).toEqual(bannerOf({ id: ids[0], banner: null }));
		for (const bad of ['', 'dawn', 'dawn:', 'dawn:-1', 'dawn:1000', 'Dawn:1']) expect(parseBanner(bad)).toBeNull();
	});
});

describe('suggestBanner', () => {
	it('uses every scene once before any scene twice', () => {
		const instances: { id: string; banner: string }[] = [];
		for (let index = 0; index < SCENES.length; index++) {
			instances.push({ id: String(index), banner: bannerText(suggestBanner(instances)) });
		}
		expect(new Set(instances.map((entry) => bannerOf(entry).scene)).size).toBe(SCENES.length);
	});
});

describe('paintBanner', () => {
	it.each(SCENES.map((scene) => scene.id))('paints %s completely, repeatably and with the logo', (scene) => {
		for (const [width, height, hero] of [
			[148, 56, undefined],
			[54, 23, undefined],
			[328, 145, { top: 5, bottom: 56 }],
		] as const) {
			const one = paintBanner(width, height, { scene, seed: 12 }, hero).data;
			expect(paintBanner(width, height, { scene, seed: 12 }, hero).data).toEqual(one);
			expect(paintBanner(width, height, { scene, seed: 13 }, hero).data).not.toEqual(one);
			let holes = 0;
			let blue = 0;
			for (let at = 0; at < one.length; at += 4) {
				if (one[at + 3] !== 255) holes++;
				if (one[at] === 0x8c && one[at + 1] === 0xcb && one[at + 2] === 0xf0) blue++;
			}
			expect(holes).toBe(0);
			expect(blue).toBeGreaterThan(5);
		}
	});
});

// Frost Native paints the same scenes and compares them with the same file. After a change
// here: `npx vitest run -u`, then change engine/client/src/backdrop.rs until its test passes.
it('paints what Frost Native paints, and every scene moves', async () => {
	const sums = SCENES.flatMap(({ id: scene }) =>
		[
			[0, 0],
			[413, 5 / 48],
			[88, 0.5],
		].map(([seed, time]) => {
			const { data } = paintScene(160, 90, { scene, seed }, false, time);
			let sum = 0x811c9dc5;
			for (const part of data) sum = Math.imul(sum ^ part, 0x01000193);
			return [scene, seed, time, sum >>> 0] as const;
		}),
	);
	await expect(`[\n${sums.map((line) => JSON.stringify(line)).join(',\n')}\n]\n`).toMatchFileSnapshot('../art/scene.check.json');
	for (const { id: scene } of SCENES) {
		const at = (time: number) => paintScene(148, 56, { scene, seed: 12 }, false, time).data;
		expect(at(0.3)).not.toEqual(at(0));
	}
});
