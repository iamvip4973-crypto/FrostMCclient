// The banners: original winter landscapes, drawn pixel by pixel at low resolution. No image
// files and no Minecraft assets are involved. `seed` moves and reshapes each landscape, and
// odd seeds are mirrored, so two instances with the same scene still look different.
import type { Banner, SceneId } from '../lib/banner';
import { type Colour, dither, noise, Painter, random, rgb } from './painter';
import { drawLogo } from './pixelLogo';

const BACKGROUND = rgb('#0f1214'); // --bg in styles/base.css
const MOON = rgb('#d6ecf3');
const MOON_SHADE = rgb('#a8cbd8');
const STAR = rgb('#b4d2de');
const PINE_SNOW = rgb('#78a0b0');

const palette = (...colours: string[]) => colours.map(rgb);

interface Stage {
	painter: Painter;
	width: number;
	height: number;
	seed: number;
	/** Small random numbers for this picture. */
	next: () => number;
	/** A fraction moved by up to `by`. Seed 0 keeps the original composition. */
	move: (value: number, by: number) => number;
	/** Size of a moon, a tree and so on, compared with the home page. */
	scale: number;
}

interface Scene {
	draw: (stage: Stage) => void;
	/** The dark hill in front, on banners that do not fade into the page. */
	ground: Colour;
	pineSnow: Colour;
	/** Snow falls in it. */
	snow?: boolean;
}

type Range = Record<'snowLit' | 'snowDark' | 'rockLit' | 'rockDark', Colour>;

const range = (snowLit: string, snowDark: string, rockLit: string, rockDark: string): Range => ({
	snowLit: rgb(snowLit),
	snowDark: rgb(snowDark),
	rockLit: rgb(rockLit),
	rockDark: rgb(rockDark),
});

/** x and y of the summit as fractions of the picture, and the width to height ratio. */
type Peak = [number, number, number];

function peaks(stage: Stage, list: Peak[], colours: Range, base: number, salt: number) {
	const { painter, width, height, seed, move } = stage;
	list.forEach(([px, py, spread], index) => {
		const wobble = noise(salt + index + seed * 31);
		const rough = noise(salt + index + 500 + seed * 31);
		const summitX = Math.round(move(px, 0.05) * width);
		const summitY = Math.round(move(py, 0.05) * height);
		const tall = base - summitY;
		for (let y = Math.max(0, summitY); y < base; y++) {
			const down = y - summitY;
			const left = summitX - down * spread + wobble(y / 5) * Math.min(6, down * 0.35);
			const right = summitX + down * spread * 1.08 + wobble(y / 4 + 90) * Math.min(7, down * 0.35);
			// The ridge between the lit side and the shaded side runs down in a zigzag.
			const ridge = summitX - down * 0.16 + wobble(y / 7 + 40) * Math.min(9, down * 0.4);
			for (let x = Math.round(left); x <= Math.round(right); x++) {
				const lit = x > ridge;
				const snowline = tall * 0.46 + rough(x / 3) * tall * 0.17 + rough(x / 1.3 + 30) * 3;
				const gully = rough((x - down * (lit ? 0.75 : -0.6)) / 4 + 120) > 0.5;
				const snow = down < snowline && !(gully && down > tall * 0.14);
				const streak = !snow && down < snowline * 1.75 && rough((x - down * 0.8) / 2.5 + 60) > 0.5;
				if (snow || streak) painter.put(x, y, lit ? colours.snowLit : colours.snowDark);
				else painter.put(x, y, lit ? colours.rockLit : colours.rockDark);
			}
		}
	});
}

function moon({ painter, width, height, move, scale }: Stage, px: number, py: number) {
	const radius = Math.round(9 * scale);
	const centreX = Math.round(move(px, 0.06) * width);
	const centreY = Math.round(move(py, 0.04) * height);
	const k = 9 / radius;
	for (let y = -radius; y <= radius; y++) {
		for (let x = -radius; x <= radius; x++) {
			if (x * x + y * y > radius * radius + radius * 0.45) continue;
			const crater = (x * k + 3) ** 2 + (y * k + 2) ** 2 < 7 || (x * k - 4) ** 2 + (y * k - 4) ** 2 < 5;
			const edge = (x * k + 2) ** 2 + (y * k + 1) ** 2 > 81;
			painter.put(centreX + x, centreY + y, crater || edge ? MOON_SHADE : MOON);
		}
	}
}

/** A row of small trees along a shore. */
function treeline({ painter, width, next, scale }: Stage, foot: number, colour: Colour) {
	for (let x = -2; x < width; x += 2 + Math.floor(next() * 3)) {
		painter.pine(x, foot, Math.round((5 + next() * 6) * scale), colour, null);
	}
}

/** Colours of a crystal or iceberg. */
type Ice = Record<'light' | 'middle' | 'dark' | 'edge', Colour>;
const ice = (light: string, middle: string, dark: string, edge: string): Ice => ({
	light: rgb(light),
	middle: rgb(middle),
	dark: rgb(dark),
	edge: rgb(edge),
});

interface Crystal {
	x: number;
	foot: number;
	tall: number;
	wide: number;
	lean: number;
}

/** A tall pointed ice crystal with a lit, a middle and a dark face. */
function crystal(painter: Painter, { x, foot, tall, wide, lean }: Crystal, colours: Ice) {
	const tip: [number, number] = [x + lean, foot - tall];
	const neck = (side: number): [number, number] => [
		x + lean * 0.78 + side * wide,
		foot - tall * (0.78 - Math.abs(side) * 0.07),
	];
	const base = (side: number): [number, number] => [x + side * wide * 0.9, foot];
	painter.shape([tip, neck(0.15), base(0.1), base(-1), neck(-1)], colours.dark);
	painter.shape([tip, neck(1), base(1), base(0.1), neck(0.15)], colours.middle);
	painter.shape([tip, neck(1), base(1), base(0.62), neck(0.6)], colours.light);
	// The front edge, from the tip to the neck to the foot.
	const bend = neck(0.15);
	const end = base(0.1);
	for (let y = Math.round(tip[1]); y < foot; y++) {
		const above = y < bend[1];
		const [from, to] = above ? [tip, bend] : [bend, end];
		const along = (y - from[1]) / Math.max(1, to[1] - from[1]);
		painter.put(Math.round(from[0] + (to[0] - from[0]) * along), y, colours.edge);
	}
}

const SCENES: Record<SceneId, Scene> = {
	peaks: {
		ground: rgb('#11191e'),
		pineSnow: PINE_SNOW,
		snow: true,
		draw(stage) {
			const { painter, width, height, seed } = stage;
			const shore = Math.round(height * 0.68);
			const sky = palette('#0f1214', '#12191e', '#16232b', '#1c303b', '#264250', '#385c6c');
			painter.sky(sky, shore);
			painter.stars(random(3 + seed), width / 5, shore * 0.5, STAR, sky[5]);
			moon(stage, 0.79, 0.2);
			const far: Peak[] = [
				[0.08, 0.36, 1.2],
				[0.31, 0.29, 1.15],
				[0.56, 0.4, 1.3],
				[0.93, 0.33, 1.2],
			];
			const near: Peak[] = [
				[0.2, 0.43, 1.05],
				[0.47, 0.35, 0.95],
				[0.69, 0.16, 0.88],
				[0.88, 0.45, 1.1],
			];
			peaks(stage, far, range('#8eb8c8', '#567c8d', '#3e5e6d', '#304c5a'), shore, 40);
			peaks(stage, near, range('#cde7ef', '#6893a5', '#314651', '#1e2d36'), shore, 70);
			treeline(stage, shore + 1, rgb('#1b2b33'));
			painter.lake(21 + seed, shore);
		},
	},

	aurora: {
		ground: rgb('#0b1a20'),
		pineSnow: rgb('#4f9c97'),
		draw(stage) {
			const { painter, width, height, seed, scale } = stage;
			const shore = Math.round(height * 0.72);
			painter.sky(palette('#080d1a', '#0b1526', '#0e2133', '#12323f', '#17474c'), shore, 1.1);
			painter.stars(random(5 + seed), width / 3, shore * 0.8, STAR, rgb('#4d7186'));
			// Height of the lower edge, length of the rays, colour below and above.
			const curtains: [number, number, Colour, Colour][] = [
				[0.5, 0.34, rgb('#3f6fb5'), rgb('#6d4fa8')],
				[0.4, 0.42, rgb('#37c6a0'), rgb('#2f7fa0')],
				[0.58, 0.3, rgb('#7cf0bd'), rgb('#37a6a0')],
			];
			curtains.forEach(([at, length, low, high], index) => {
				const wave = noise(seed * 7 + index * 13 + 1);
				const sway = painter.wave(1, index * 0.3) * 0.35;
				const flow = painter.wave(1, index * 0.3 + 0.25) * 0.8;
				for (let x = 0; x < width; x++) {
					const u = x / scale;
					const foot = height * (at + wave(u / 34 + sway) * 0.17 + wave(u / 9 + 50 + flow) * 0.03);
					const tall = height * length * (0.75 + wave(u / 5 + 90 + flow) * 0.3 + wave(u / 1.7 + 120 + flow) * 0.15);
					const bright = 0.55 + wave(u / 40 + 150 + sway * 2) * 0.5;
					for (let part = 0; part < tall; part++) {
						const y = Math.round(foot - part);
						if (y >= shore) continue;
						// Bright just above the lower edge, fading out upwards.
						const shape = Math.min(1, (part + 1) / (9 * scale)) * (1 - part / tall) ** 1.4;
						const steps = shape * bright * 6;
						const strength = (Math.floor(steps) + (steps % 1 > dither(x, y) ? 1 : 0)) / 5;
						if (strength > 0) painter.tint(x, y, part / tall > 0.45 ? high : low, Math.min(0.85, strength));
					}
				}
			});
			const low: Peak[] = [
				[0.12, 0.5, 1.7],
				[0.38, 0.56, 1.9],
				[0.66, 0.53, 1.7],
				[0.9, 0.46, 1.5],
			];
			peaks(stage, low, range('#4d8d96', '#24505e', '#1a3947', '#122a36'), shore, 140);
			treeline(stage, shore + 1, rgb('#0b1a22'));
			painter.lake(31 + seed, shore, [4, 12, 16], 0.62);
		},
	},

	dawn: {
		ground: rgb('#1c1626'),
		pineSnow: rgb('#b98296'),
		draw(stage) {
			const { painter, width, height, seed, move, scale } = stage;
			const shore = Math.round(height * 0.7);
			painter.sky(
				palette('#161a33', '#2a2549', '#4b335f', '#7d4468', '#b75f69', '#e58e70', '#f6c48b'),
				shore,
				1.05,
			);
			painter.stars(random(8 + seed), width / 9, shore * 0.35, rgb('#d9c9dc'), rgb('#6b5c86'));
			const sunX = Math.round(move(0.73, 0.06) * width);
			const sunY = Math.round(height * 0.5);
			painter.disc(sunX, sunY, Math.round(15 * scale), rgb('#f6b184'));
			painter.disc(sunX, sunY, Math.round(12 * scale), rgb('#ffe9bd'));
			const cloud = noise(60 + seed);
			const drift = painter.wave(1) * 0.16;
			for (let y = Math.round(height * 0.12); y < shore * 0.7; y += 2 + Math.round(5 * scale)) {
				for (let x = 0; x < width; x++) {
					if (cloud(x / (24 * scale) + y * 7 + drift) > 0.42) painter.tint(x, y, rgb('#f2a58a'), 0.42);
					if (cloud(x / (24 * scale) + y * 7 + 0.15 + drift) > 0.5) painter.tint(x, y + 1, rgb('#7a4a76'), 0.5);
				}
			}
			const far: Peak[] = [
				[0.1, 0.4, 1.4],
				[0.34, 0.45, 1.5],
				[0.92, 0.42, 1.4],
			];
			const near: Peak[] = [
				[0.24, 0.3, 1],
				[0.5, 0.5, 1.2],
				[0.98, 0.5, 1.1],
			];
			peaks(stage, far, range('#e7a596', '#8a5a7c', '#6d4a72', '#523b63'), shore, 240);
			peaks(stage, near, range('#ffd9c0', '#8d6a94', '#4a365a', '#2e2543'), shore, 270);
			treeline(stage, shore + 1, rgb('#251d36'));
			painter.lake(41 + seed, shore, [14, 8, 20], 0.66);
		},
	},

	spires: {
		ground: rgb('#0d1930'),
		pineSnow: rgb('#6fa6df'),
		snow: true,
		draw(stage) {
			const { painter, width, height, seed, next, scale } = stage;
			const floor = Math.round(height * 0.8);
			painter.sky(palette('#0a0f22', '#101a3a', '#172a56', '#21407a', '#33609c'), height * 0.9, 1.2);
			painter.stars(random(11 + seed), width / 4, floor * 0.6, rgb('#cfe0ff'), rgb('#4a69a6'));
			moon(stage, 0.3, 0.2);
			const distant = ice('#4a7dbb', '#33609c', '#26497f', '#5b90cb');
			for (let index = 0; index < 13; index++) {
				const tall = height * (0.2 + next() * 0.26);
				const x = ((index + next() * 0.7) / 12.5) * width;
				crystal(
					painter,
					{ x, foot: floor, tall, wide: (5 + next() * 4) * scale, lean: (next() - 0.5) * 14 * scale },
					distant,
				);
			}
			painter.ridge(80 + seed, height * 0.79, height * 0.03, 30 * scale, rgb('#1b3766'), rgb('#4f86bf'));
			// Low in the middle, so the logo has room, and tall at the sides.
			const close = Array.from({ length: 12 }, (_, index): Crystal => {
				const px = (index + 0.2 + next() * 0.6) / 12;
				const side = Math.abs(px - 0.5) * 2;
				const tall = height * (0.12 + side * (0.4 + next() * 0.34));
				return {
					x: px * width,
					foot: height * (0.86 + next() * 0.1),
					tall,
					wide: Math.max(2, tall * (0.1 + next() * 0.06)),
					lean: (px - 0.5) * tall * 0.55 + (next() - 0.5) * 6 * scale,
				};
			}).sort((a, b) => a.foot - b.foot);
			const bright = ice('#d8f2ff', '#86c4ee', '#3f74b4', '#f4fcff');
			close.forEach((each, index) => {
				crystal(painter, each, bright);
				painter.glint(Math.round(each.x + each.lean), Math.round(each.foot - each.tall), index * 0.618);
			});
			painter.ridge(90 + seed, height * 0.91, height * 0.03, 22 * scale, rgb('#142a50'), rgb('#9fd2f2'));
		},
	},

	cabin: {
		ground: rgb('#0e1a24'),
		pineSnow: rgb('#8fb6cb'),
		snow: true,
		draw(stage) {
			const { painter, width, height, seed, next, move, scale } = stage;
			painter.sky(
				palette('#0c1322', '#121f33', '#1b3047', '#29465c', '#3f6273', '#5b7f8a'),
				height * 0.75,
				1.1,
			);
			painter.stars(random(17 + seed), width / 5, height * 0.4, STAR, rgb('#5a7c90'));
			moon(stage, 0.2, 0.2);
			painter.ridge(100 + seed, height * 0.5, height * 0.13, 46 * scale, rgb('#3c5c6d'), rgb('#86a9b5'), 2);
			const hill = painter.ridge(
				110 + seed,
				height * 0.62,
				height * 0.09,
				34 * scale,
				rgb('#2a4656'),
				rgb('#6f97a6'),
				2,
			);
			for (let x = -2; x < width; x += 3 + Math.floor(next() * 4 * scale)) {
				painter.pine(x, hill(x) + 2, Math.round((9 + next() * 9) * scale), rgb('#1d3543'), null);
			}
			const snow = painter.ridge(
				120 + seed,
				height * 0.78,
				height * 0.05,
				50 * scale,
				rgb('#7ba2b6'),
				rgb('#dff1f7'),
				2,
			);
			for (let x = 0; x < width; x++) {
				for (let y = snow(x) + 2; y < height; y++) {
					if ((y - snow(x)) / (height * 0.2) < dither(x, y)) painter.put(x, y, rgb('#a9cbd9'));
				}
			}
			const homeX = Math.round(move(0.76, 0.06) * width);
			for (let x = Math.round(3 * scale); x < width; x += Math.round((9 + next() * 16) * scale)) {
				if (Math.abs(x - homeX) < 22 * scale || Math.abs(x / width - 0.5) < 0.16) continue;
				painter.pine(x, snow(x) + 3, Math.round((20 + next() * 16) * scale), rgb('#142733'), rgb('#cfe6ee'));
			}
			cabin(stage, homeX, snow(homeX) + 3);
		},
	},

	icebergs: {
		ground: rgb('#0a1a24'),
		pineSnow: rgb('#5fb0bd'),
		draw(stage) {
			const { painter, width, height, seed, next, scale } = stage;
			const sea = Math.round(height * 0.6);
			painter.sky(
				palette('#0d1c2b', '#123044', '#1b4a5c', '#2d6d7b', '#58979b', '#9cc4b8'),
				sea,
				1.15,
			);
			painter.stars(random(23 + seed), width / 8, sea * 0.4, STAR, rgb('#4d7e90'));
			const distant = ice('#9fcdce', '#7cb2b8', '#568e99', '#b3dcda');
			for (const px of [0.06, 0.28, 0.48, 0.66, 0.94]) {
				iceberg(stage, px, sea, height * (0.07 + next() * 0.1), (12 + next() * 12) * scale, distant);
			}
			const bright = ice('#e6f7f7', '#a5d8df', '#4f93a6', '#f7ffff');
			iceberg(stage, 0.17, sea, height * 0.42, 34 * scale, bright);
			iceberg(stage, 0.84, sea, height * 0.34, 40 * scale, bright);
			iceberg(stage, 0.6, sea, height * 0.12, 18 * scale, bright);
			painter.lake(51 + seed, sea, [2, 20, 30], 0.56);
			const waves = noise(140 + seed);
			for (let y = sea + 2; y < height; y += 2) {
				const depth = (y - sea) / (height - sea);
				const swell = painter.wave(1, y * 0.09) * 0.5;
				for (let x = 0; x < width; x++) {
					if (waves(x / ((3 + depth * 9) * scale) + y * 5 + swell) > 0.62) {
						painter.tint(x, y, rgb('#a6dbe0'), 0.5 - depth * 0.3);
					}
				}
			}
			for (let floe = 0; floe < 7; floe++) {
				const y = Math.round(sea + (0.2 + next() * 0.6) * (height - sea));
				const x = Math.round(next() * width + painter.wave(1, floe * 0.3) * 1.6 * scale);
				const half = Math.round((3 + next() * 7) * scale);
				for (let part = -half; part <= half; part++) {
					painter.put(x + part, y, rgb('#d6f0f1'));
					if (Math.abs(part) < half) painter.put(x + part, y + 1, rgb('#5f9fae'));
				}
			}
		},
	},

	eclipse: {
		ground: rgb('#150d18'),
		pineSnow: rgb('#8c4a5c'),
		draw(stage) {
			const { painter, width, height, seed, scale } = stage;
			const shore = Math.round(height * 0.74);
			painter.sky(palette('#0b0812', '#150d1f', '#25122c', '#421a38', '#6d2a43', '#a3484a'), shore, 1.5);
			painter.stars(random(29 + seed), width / 4, shore * 0.7, rgb('#e6cfe0'), rgb('#6d4468'));
			// In the middle, so the ring frames the logo.
			const centreX = Math.round(width / 2);
			const centreY = Math.round(height * 0.42);
			const radius = height * 0.36;
			const rim = Math.max(1.4, 2.2 * scale);
			const flare = noise(150 + seed);
			const slow = painter.wave(1) * 0.3;
			const fast = painter.wave(2, 0.2) * 0.5;
			for (let y = 0; y < shore; y++) {
				for (let x = 0; x < width; x++) {
					const distance = Math.hypot(x - centreX, y - centreY);
					const turn = Math.atan2(y - centreY, x - centreX);
					const reach = radius * (0.45 + flare(turn * 5 + 20 + slow) * 0.32 + flare(turn * 17 + 60 + fast) * 0.14);
					const glow = 1 - (distance - radius) / reach;
					if (distance < radius) painter.put(x, y, rgb('#07050c'));
					else if (distance < radius + rim) painter.put(x, y, rgb('#ffe6cf'));
					else if (glow * 0.95 > dither(x, y)) {
						painter.tint(x, y, glow > 0.55 ? rgb('#f4a27c') : rgb('#b4505a'), 0.75);
					}
				}
			}
			const list: Peak[] = [
				[0.06, 0.4, 1],
				[0.24, 0.55, 1.2],
				[0.78, 0.52, 1.1],
				[0.95, 0.36, 1],
			];
			peaks(stage, list, range('#d9787a', '#57304a', '#3a2036', '#241528'), shore, 340);
			treeline(stage, shore + 1, rgb('#1a0f1f'));
			painter.lake(61 + seed, shore, [8, 3, 10], 0.6);
		},
	},

	cavern: {
		ground: rgb('#0a1822'),
		pineSnow: rgb('#4fa3bd'),
		draw(stage) {
			const { painter, width, height, seed, next, scale } = stage;
			const shore = Math.round(height * 0.7);
			painter.sky(palette('#12344a', '#1d5069', '#2f7489', '#56a0ac', '#93cdcb'), shore, 1.1);
			const outside: Peak[] = [
				[0.36, 0.44, 1.2],
				[0.62, 0.38, 1.1],
			];
			peaks(stage, outside, range('#d5f0f2', '#6ca9b8', '#4a8497', '#37697d'), shore, 440);
			painter.lake(71 + seed, shore, [2, 22, 32], 0.6);
			// Everything outside a rough opening is cave wall, in bands that darken outwards.
			const rough = noise(160 + seed);
			const facet = noise(170 + seed);
			const walls = palette('#8ad3e4', '#3f93b0', '#256a88', '#174a65', '#103449', '#0b2432');
			for (let y = 0; y < height; y++) {
				for (let x = 0; x < width; x++) {
					const dx = (x / width - 0.5) / 0.4;
					const dy = (y / height - 0.46) / 0.5;
					const turn = Math.atan2(dy, dx);
					const edge = 1 + rough(turn * 4 + 20) * 0.13 + rough(turn * 13 + 70) * 0.06;
					const out = (Math.hypot(dx, dy) - edge) / 0.95;
					if (out < 0) continue;
					const block = Math.floor((x - y) / scale / 13) * 3.7;
					const cut = facet((x + y * 0.7) / scale / 9 + block) * 0.11;
					const level = out < 0.035 ? 0 : Math.max(1, 1 + (out + cut) * 6);
					const band = Math.floor(level) + (level % 1 > dither(x, y) ? 1 : 0);
					painter.put(x, y, walls[Math.min(5, band)]);
				}
			}
			for (let x = 0; x < width; x += Math.round((5 + next() * 9) * scale)) {
				const side = Math.abs(x / width - 0.5) * 2;
				const tall = height * (0.06 + next() * 0.12 + side * 0.16);
				const half = Math.max(1.5, tall * 0.13);
				painter.shape([[x - half, -1], [x, tall], [x + half, -1]], rgb('#2f7c9a'));
				painter.shape([[x, -1], [x, tall], [x + half, -1]], rgb('#8fd6e8'));
				painter.glint(x, Math.floor(tall), x * 0.618);
			}
			const bright = ice('#d2f6ff', '#69c5e0', '#2b7d9e', '#f2fdff');
			for (const px of [0.05, 0.12, 0.19, 0.83, 0.9, 0.97]) {
				const tall = height * (0.2 + next() * 0.24);
				const lean = (0.5 - px) * tall * 0.5;
				crystal(painter, { x: px * width, foot: height, tall, wide: tall * 0.14, lean }, bright);
				painter.glint(Math.round(px * width + lean), Math.round(height - tall), px * 7);
			}
		},
	},

	citadel: {
		ground: rgb('#10142a'),
		pineSnow: rgb('#7f8fd0'),
		snow: true,
		draw(stage) {
			const { painter, width, height, seed, next, scale } = stage;
			painter.sky(
				palette('#0c0d20', '#151736', '#222552', '#363b78', '#565b9d', '#8285bd'),
				height * 0.78,
				1.25,
			);
			painter.stars(random(37 + seed), width / 4, height * 0.5, rgb('#dfe2ff'), rgb('#6167a6'));
			const middle = Math.round(width / 2);
			painter.disc(middle, Math.round(height * 0.42), Math.round(height * 0.34), rgb('#494e8c'));
			painter.disc(middle, Math.round(height * 0.42), Math.round(height * 0.31), rgb('#7278b8'));
			painter.ridge(180 + seed, height * 0.64, height * 0.1, 40 * scale, rgb('#3a3f7a'), rgb('#7c82c0'), 2);
			const foot = Math.round(height * 0.84);
			for (let x = Math.round(width * 0.04); x < width * 0.96; x++) {
				const top = Math.round(foot - height * 0.1) - (Math.floor(x / 3) % 2 ? 2 : 0);
				for (let y = top; y < height; y++) {
					const joint = (y + (Math.floor(x / 4) % 2) * 2) % 4 === 0;
					painter.put(x, y, y === top ? rgb('#cddafc') : joint ? rgb('#2f376c') : rgb('#414c8c'));
				}
			}
			// Position, height and half width as shares, and whether it has a roof.
			const towers: [number, number, number, boolean][] = [
				[0.07, 0.3, 6, true],
				[0.16, 0.5, 8, true],
				[0.26, 0.26, 5, false],
				[0.76, 0.28, 6, false],
				[0.86, 0.44, 7, true],
				[0.95, 0.24, 5, true],
			];
			for (const [px, tall, half, roof] of towers) {
				tower(stage, px, foot, (tall + next() * 0.12) * height, Math.max(2, Math.round(half * scale)), roof);
			}
		},
	},

	blizzard: {
		ground: rgb('#1c2a33'),
		pineSnow: rgb('#b9cfd8'),
		draw(stage) {
			const { painter, width, height, seed, next, scale } = stage;
			painter.sky(palette('#2a3a45', '#3b505d', '#506976', '#6b8591', '#8aa2ab'), height * 0.8, 1);
			const layers = [
				{ base: 0.46, hill: '#728c98', cap: '#8ba4ae', pine: '#5f7986', snow: null },
				{ base: 0.57, hill: '#5b7581', cap: '#8da6b0', pine: '#48616e', snow: null },
				{ base: 0.69, hill: '#435c69', cap: '#9bb3bc', pine: '#2c434f', snow: rgb('#bfd2da') },
			];
			layers.forEach(({ base, hill, cap, pine, snow }, index) => {
				const length = (40 - index * 6) * scale;
				const salt = 190 + index * 9 + seed;
				const top = painter.ridge(salt, height * base, height * 0.12, length, rgb(hill), rgb(cap), 2);
				for (let x = 0; x < width; x += Math.max(2, Math.round((4 + next() * 7) * scale))) {
					painter.pine(x, top(x) + 2, Math.round((7 + index * 5 + next() * 7) * scale), rgb(pine), snow);
				}
			});
			painter.ridge(230 + seed, height * 0.84, height * 0.05, 40 * scale, rgb('#a9bec7'), rgb('#dbe8ec'), 2);
			const gust = noise(240 + seed);
			const rise = painter.wave(1) * 0.5;
			const rush = painter.wave(1, 0.25) * 0.6;
			for (let y = 0; y < height; y++) {
				for (let x = 0; x < width; x++) {
					const band =
						gust((y + x * 0.35) / (13 * scale) + rise) * 0.5 + gust((x - y * 0.5) / (37 * scale) + 80 + rush) * 0.5;
					if ((band - 0.1) * 1.3 > dither(x, y)) painter.tint(x, y, rgb('#b4c8d0'), 0.45);
				}
			}
			const flake = rgb('#eef6f8');
			for (let count = 0; count < (width * height) / 90; count++) {
				// Against the slope of the streaks: once across and twice down in a loop.
				const x = Math.floor(((next() + 1 - painter.time) % 1) * width);
				const y = Math.floor(((next() + painter.time * 2) % 1) * height);
				const long = next() > 0.6 ? 3 : 1;
				for (let part = 0; part < long; part++) {
					painter.put(x + part * 2, y - part, flake);
					if (long > 1) painter.tint(x + part * 2 + 1, y - part, flake, 0.6);
				}
			}
		},
	},
};

/** A log cabin with light in its windows and smoke from its chimney. */
function cabin({ painter, scale, seed }: Stage, x: number, foot: number) {
	const wide = Math.round(13 * scale);
	const wall = Math.round(9 * scale);
	const roof = Math.round(9 * scale);
	for (let y = 0; y < wall; y++) {
		for (let part = -wide; part <= wide; part++) {
			painter.put(x + part, foot - y, y % 3 === 0 ? rgb('#2b2226') : rgb('#4a3533'));
		}
	}
	for (let y = 0; y <= roof; y++) {
		const half = Math.round((wide + 3) * (1 - (y / roof) * 0.75));
		for (let part = -half; part <= half; part++) {
			const colour = y === 0 ? '#6d93a8' : part > half * 0.3 ? '#f1fafd' : '#b9d7e3';
			painter.put(x + part, foot - wall - y, rgb(colour));
		}
	}
	const fire = painter.wave(5) + painter.wave(3, 0.4) > 0.7 ? 0.5 : 0.38;
	const pane = Math.max(1, Math.round(3 * scale));
	for (const side of [-0.55, 0.45]) {
		const left = x + Math.round(side * wide);
		for (let across = 0; across < pane; across++) {
			for (let y = 0; y < pane; y++) {
				painter.put(left + across, foot - Math.round(wall * 0.35) - y, rgb('#ffd27a'));
			}
			// Light on the snow in front.
			for (let y = 1; y < 5 * scale; y++) painter.tint(left + across, foot + y, rgb('#ffc56a'), fire);
		}
	}
	const drift = noise(130 + seed);
	const long = 26 * scale;
	for (let part = 0; part < long; part++) {
		const at = x + Math.round(wide * 0.4 + drift(part / 6) * part * 0.22 + part * 0.2 + painter.wave(2, -part / 16) * part * 0.09);
		const y = foot - wall - roof - part;
		painter.tint(at, y, rgb('#c9dbe2'), 0.65 - (part / long) * 0.5);
		painter.tint(at + 1, y, rgb('#c9dbe2'), 0.4 - (part / long) * 0.35);
	}
}

function iceberg(
	{ painter, width, next, move }: Stage,
	px: number,
	sea: number,
	tall: number,
	wide: number,
	colours: Ice,
) {
	const x = move(px, 0.05) * width;
	const peak = x + (next() - 0.4) * wide * 0.5;
	const step = sea - tall * (0.45 + next() * 0.2);
	type Point = [number, number];
	const left: Point[] = [[x - wide, sea + 1], [x - wide * 0.8, step + tall * 0.2], [peak - wide * 0.2, sea - tall]];
	const shoulder: Point[] = [[x + wide * 0.4, step], [x + wide * 0.85, step + tall * 0.12]];
	const top: Point = [peak + wide * 0.12, sea - tall * 0.92];
	painter.shape([...left, top, ...shoulder, [x + wide, sea + 1]], colours.middle);
	painter.shape([...left, [peak - wide * 0.05, step], [x - wide * 0.2, sea + 1]], colours.dark);
	painter.shape([left[2], top, shoulder[0], [x + wide * 0.16, step + tall * 0.16]], colours.light);
	painter.shape([...shoulder, [x + wide * 0.9, step + tall * 0.2], [x + wide * 0.3, step + tall * 0.2]], colours.edge);
}

function tower(
	{ painter, width, height, scale }: Stage,
	px: number,
	foot: number,
	tall: number,
	half: number,
	roofed: boolean,
) {
	const x = Math.round(px * width);
	const top = Math.round(foot - tall);
	for (let y = top; y < height; y++) {
		for (let part = -half; part <= half; part++) {
			const joint = (y + (Math.floor((part + half) / 3) % 2)) % 4 === 0;
			painter.put(x + part, y, part > half * 0.35 ? rgb('#9fb6ec') : joint ? rgb('#39437f') : rgb('#4c5a9c'));
		}
	}
	for (let part = -half - 1; part <= half + 1; part++) {
		painter.put(x + part, top, rgb('#e2edff'));
		painter.put(x + part, top - 1, rgb('#e2edff'));
		if ((part + half + 1) % 3 !== 2) painter.put(x + part, top - 2, rgb('#c3d3fb'));
	}
	if (roofed) {
		const tip: [number, number] = [x + 0.5, top - 2 - half * 3.2];
		painter.shape([[x - half - 1, top - 2], tip, [x + half + 2, top - 2]], rgb('#5f86d8'));
		painter.shape([[x + 0.5, top - 2], tip, [x + half + 2, top - 2]], rgb('#b9dcff'));
	}
	const window = x - Math.round(half * 0.3);
	for (let y = top + Math.round(5 * scale) + 2; y < foot - 2; y += Math.max(5, Math.round(9 * scale))) {
		const lit = painter.wave(1, y * 0.37 + px * 5) < 0.8;
		painter.put(window, y, rgb(lit ? '#ffe2a0' : '#c99a5e'));
		painter.put(window, y + 1, rgb(lit ? '#ffc871' : '#a87748'));
	}
}

/** A dark hill in front. On the home page it has the window's own colour, so no hard edge. */
function foreground({ painter, width, height, seed, scale }: Stage, colour: Colour, snow: Colour) {
	const hill = noise(33 + seed);
	const next = random(12 + seed);
	const top = (x: number) => {
		const side = Math.abs(x / width - 0.56) * 2;
		return Math.round(height * 0.97 - side ** 1.7 * height * 0.2 + hill(x / (26 * scale)) * 3 * scale);
	};
	const pine: Colour = [colour[0] + 2, colour[1] + 9, colour[2] + 12];
	for (let x = -4; x < width + 4; x += Math.max(2, Math.round((4 + Math.floor(next() * 7)) * scale))) {
		const side = Math.abs(x / width - 0.56) * 2;
		if (side < 0.34) continue;
		const tall = Math.round(height * (0.08 + side * 0.2 * (0.6 + next() * 0.6)));
		painter.pine(x, top(x) + 2, tall, pine, snow);
	}
	for (let x = 0; x < width; x++) {
		for (let y = top(x); y < height; y++) painter.put(x, y, colour);
	}
}

/** On the home page the window buttons and the play bar cover these rows. */
export interface HeroSpace {
	top: number;
	bottom: number;
}

/**
 * Paints a banner. With `hero` it fades into the page below and carries the full logo.
 * `time` from 0 to 1 is the place in its loop. Frost Native paints the same scenes in
 * engine/client/src/backdrop.rs, and tests on both sides compare them with scene.check.json.
 */
export function paintBanner(width: number, height: number, banner: Banner, hero?: HeroSpace, time = 0) {
	const painter = paintScene(width, height, banner, hero !== undefined, time);
	if (hero) drawLogo(painter, hero.top, height - hero.bottom, true);
	else drawLogo(painter, 0, height, false);
	return painter;
}

/** The picture without the logo. */
export function paintScene(width: number, height: number, { scene, seed }: Banner, hero: boolean, time: number) {
	const painter = new Painter(width, height, time);
	const next = random(seed * 977 + 5);
	const stage: Stage = {
		painter,
		width,
		height,
		seed,
		next,
		move: (value, by) => (seed === 0 ? value : value + (next() - 0.5) * 2 * by),
		scale: Math.max(0.3, Math.min(1.4, height / 145)),
	};
	const { draw, ground, pineSnow, snow } = SCENES[scene];
	draw(stage);
	if (hero) foreground(stage, BACKGROUND, pineSnow);
	else if (scene !== 'cavern' && scene !== 'cabin') foreground(stage, ground, pineSnow);
	// The home page has its own snow, in front of the logo.
	if (snow && !hero) painter.snow(55 + seed);
	if (seed % 2 === 1) painter.mirror();
	return painter;
}
