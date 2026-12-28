// The brushes every banner is painted with. Pictures are small grids of pixels that the
// page scales up without smoothing.

export type Colour = readonly [number, number, number];

/** "#0f1214" as numbers. */
export const rgb = (hex: string): Colour => [
	Number.parseInt(hex.slice(1, 3), 16),
	Number.parseInt(hex.slice(3, 5), 16),
	Number.parseInt(hex.slice(5, 7), 16),
];

// 4x4 ordered dithering, the classic way to blend two colours of a small palette.
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((value) => (value + 0.5) / 16);

export const dither = (x: number, y: number) => BAYER[(y & 3) * 4 + (x & 3)];

/** Small seeded generator, so a picture is the same on every start. */
export function random(seed: number) {
	let state = seed;
	return () => {
		state = (state + 0x6d2b79f5) | 0;
		let t = Math.imul(state ^ (state >>> 15), 1 | state);
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

/** Smooth one-dimensional noise between -1 and 1. */
export function noise(seed: number) {
	const next = random(seed);
	const values = Array.from({ length: 256 }, () => next() * 2 - 1);
	return (x: number) => {
		const cell = Math.floor(x);
		const part = x - cell;
		const blend = part * part * (3 - 2 * part);
		return values[cell & 255] * (1 - blend) + values[(cell + 1) & 255] * blend;
	};
}

export class Painter {
	readonly width: number;
	readonly height: number;
	readonly data: Uint8ClampedArray<ArrayBuffer>;
	/** Where in its loop a moving picture is, from 0 to 1. */
	readonly time: number;

	constructor(width: number, height: number, time = 0) {
		this.time = time;
		this.width = width;
		this.height = height;
		this.data = new Uint8ClampedArray(width * height * 4);
	}

	/** Swings between -1 and 1, `rounds` times in a loop, so that the end meets the start. */
	wave(rounds: number, own = 0) {
		return Math.sin((this.time * rounds + own) * Math.PI * 2);
	}

	/** Ice that catches the light for a moment. */
	glint(x: number, y: number, own: number) {
		const light = this.wave(1, own);
		if (light < 0.86) return;
		this.put(x, y, [255, 255, 255]);
		if (light < 0.95) return;
		for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) this.tint(x + dx, y + dy, [255, 255, 255], 0.6);
	}

	/** Loose snow. Every flake falls to where the next one below it began. */
	snow(seed: number) {
		const next = random(seed);
		for (let column = 0; column < this.width / 7; column++) {
			const x = next() * this.width;
			const near = next() > 0.5;
			const gap = near ? 44 : 26;
			const own = next();
			for (let y = (own + this.time - 1) * gap; y < this.height; y += gap) {
				const colour: Colour = near ? [217, 238, 246] : [127, 163, 178];
				this.put(Math.floor(x + this.wave(1, own) * 1.5), Math.floor(y), colour);
			}
		}
	}

	put(x: number, y: number, colour: Colour) {
		if (x < 0 || y < 0 || x >= this.width || y >= this.height) return;
		const at = (y * this.width + x) * 4;
		this.data[at] = colour[0];
		this.data[at + 1] = colour[1];
		this.data[at + 2] = colour[2];
		this.data[at + 3] = 255;
	}

	/** Puts part of a colour over what is already there. */
	tint(x: number, y: number, colour: Colour, strength: number) {
		if (x < 0 || y < 0 || x >= this.width || y >= this.height) return;
		const at = (y * this.width + x) * 4;
		for (let part = 0; part < 3; part++) {
			this.data[at + part] += (colour[part] - this.data[at + part]) * strength;
		}
	}

	/** A dithered blend of colours from the top down to the horizon. */
	sky(colours: Colour[], horizon: number, curve = 1.3) {
		const steps = colours.length - 1;
		for (let y = 0; y < horizon; y++) {
			const position = (y / horizon) ** curve * steps;
			const band = Math.min(steps - 1, Math.floor(position));
			for (let x = 0; x < this.width; x++) {
				this.put(x, y, colours[position - band > dither(x, y) ? band + 1 : band]);
			}
		}
	}

	stars(next: () => number, count: number, depth: number, bright: Colour, faint: Colour) {
		for (let star = 0; star < count; star++) {
			const x = Math.floor(next() * this.width);
			const y = Math.floor(next() * depth);
			const shine = this.wave(1 + (star % 3), star * 0.618);
			this.put(x, y, shine > (next() > 0.7 ? -0.6 : 0.93) ? bright : faint);
		}
	}

	disc(centreX: number, centreY: number, radius: number, colour: Colour) {
		for (let y = -radius; y <= radius; y++) {
			for (let x = -radius; x <= radius; x++) {
				if (x * x + y * y <= radius * radius + radius * 0.45) this.put(centreX + x, centreY + y, colour);
			}
		}
	}

	/** Fills an outline. */
	shape(points: [number, number][], colour: Colour) {
		const rows = points.map((point) => point[1]);
		for (let y = Math.floor(Math.min(...rows)); y <= Math.max(...rows); y++) {
			const middle = y + 0.5;
			const crossings: number[] = [];
			for (let i = 0, j = points.length - 1; i < points.length; j = i++) {
				const [ax, ay] = points[i];
				const [bx, by] = points[j];
				if (ay > middle !== by > middle) crossings.push(((bx - ax) * (middle - ay)) / (by - ay) + ax);
			}
			crossings.sort((a, b) => a - b);
			for (let pair = 0; pair + 1 < crossings.length; pair += 2) {
				for (let x = Math.round(crossings[pair]); x < Math.round(crossings[pair + 1]); x++) {
					this.put(x, y, colour);
				}
			}
		}
	}

	/** A hill line with everything below it filled. Returns the height of the line at x. */
	ridge(seed: number, base: number, amount: number, length: number, colour: Colour, cap = colour, deep = 1) {
		const big = noise(seed);
		const small = noise(seed + 1);
		const top = (x: number) =>
			Math.round(base - big(x / length + 40) * amount - small(x / (length / 4) + 40) * amount * 0.28);
		for (let x = 0; x < this.width; x++) {
			const from = top(x);
			for (let y = from; y < this.height; y++) this.put(x, y, y < from + deep ? cap : colour);
		}
		return top;
	}

	/** A pine from its foot upwards: stacked tiers, with snow on the lit edge. */
	pine(x: number, foot: number, tall: number, body: Colour, snow: Colour | null) {
		const tier = Math.max(3, Math.round(tall / 4));
		for (let row = 0; row < tall; row++) {
			const inTier = row % tier;
			const half = Math.floor(row * 0.24 + inTier * 0.55);
			const y = foot - tall + row;
			for (let offset = -half; offset <= half; offset++) this.put(x + offset, y, body);
			if (snow && inTier === tier - 1 && half > 1) {
				this.put(x + half, y, snow);
				this.put(x + half - 1, y, snow);
				if (half > 3) this.put(x - half + 2, y, snow);
			}
		}
		this.put(x, foot, body);
		this.put(x, foot + 1, body);
	}

	/** Ice or water: the picture above the shore, darker and broken into strips. */
	lake(seed: number, shore: number, tint: Colour = [6, 10, 14], strength = 0.5) {
		const shift = noise(seed);
		const { width, height, data } = this;
		for (let y = shore; y < height; y++) {
			const depth = y - shore + 1;
			const source = Math.max(0, shore - Math.round(depth * 1.5));
			const slide = Math.round(shift(y * 0.9 + this.wave(1, y * 0.07) * 0.7) * Math.min(4, depth * 0.4));
			const part = shift(y * 3.1 + 70 + this.wave(1, y * 0.11) * 0.4) > 0.62 ? strength + 0.22 : strength;
			for (let x = 0; x < width; x++) {
				const from = (source * width + Math.min(width - 1, Math.max(0, x + slide))) * 4;
				this.put(x, y, [
					Math.round(data[from] * part + tint[0]),
					Math.round(data[from + 1] * part + tint[1]),
					Math.round(data[from + 2] * part + tint[2]),
				]);
			}
		}
	}

	/** Swaps left and right. */
	mirror() {
		const pixels = new Uint32Array(this.data.buffer);
		for (let y = 0; y < this.height; y++) {
			pixels.subarray(y * this.width, (y + 1) * this.width).reverse();
		}
	}
}
