// The official Frost Client logo as outlines. They were measured from the owner's picture,
// assets/brand/frost-client-logo.png, so the launcher can draw it sharply at any size and
// as pixel art. The shapes must stay those of the original.
import outlines from './logo.json' with { type: 'json' };

export type Outline = number[][];

export const LOGO = outlines as unknown as Record<
	'mark' | 'shard' | 'wordmark' | 'client',
	Outline[]
>;

/** The part of the original picture that holds each version: x, y, width, height. */
export const MARK_BOX = [653, 309, 272.5, 234] as const;
export const FULL_BOX = [472, 309, 593, 395] as const;

export const toPath = (shapes: Outline[]) =>
	shapes.map((points) => `M${points.map((point) => point.join(' ')).join('L')}Z`).join('');

/** Even-odd test, so the holes in R and O stay open. */
function covers(shapes: Outline[], x: number, y: number): boolean {
	let inside = false;
	for (const points of shapes) {
		for (let i = 0, j = points.length - 1; i < points.length; j = i++) {
			const [ax, ay] = points[i];
			const [bx, by] = points[j];
			if (ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax) inside = !inside;
		}
	}
	return inside;
}

/** How much of a square is covered, from 0 to 1. */
export function coverage(shapes: Outline[], x: number, y: number, size: number, steps = 4): number {
	let hits = 0;
	for (let row = 0; row < steps; row++) {
		for (let column = 0; column < steps; column++) {
			if (covers(shapes, x + ((column + 0.5) * size) / steps, y + ((row + 0.5) * size) / steps)) hits++;
		}
	}
	return hits / (steps * steps);
}
