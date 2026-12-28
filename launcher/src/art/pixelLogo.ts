// The official logo as pixel art. The mark is sampled from the original outlines on a
// coarse grid. The two words are set by hand, because letters need whole pixels.
import { coverage, LOGO, MARK_BOX } from './logo';
import { type Painter, rgb } from './painter';

const WHITE = rgb('#f2f6f9');
const WHITE_LOW = rgb('#c9dce8');
const BLUE = rgb('#8ccbf0');
const BLUE_LOW = rgb('#5f9fca');
const EDGE = rgb('#080a12'); // the background of the original

// The letters of the original: cut corners, wide spacing, a short middle arm on the F.
const FROST = [
	'##########........#########.........#########.........##########........##########',
	'##########........##########.......###########.......###########........##########',
	'##................##......##.......##.......##.......##.....................##....',
	'########..........##......##.......##.......##.......##########.............##....',
	'########..........##########.......##.......##........##########............##....',
	'##................#########........##.......##................##............##....',
	'##................##....##.........##.......##................##............##....',
	'##................##.....##........###########.......###########............##....',
	'##................##......##........#########........##########.............##....',
];
const CLIENT = [
	'................###...#.....#..####..#...#..#####...............',
	'...............#......#.....#..#.....##..#....#.................',
	'##########.....#......#.....#..###...#.#.#....#.......##########',
	'...............#......#.....#..#.....#..##....#.................',
	'................###...####..#..####..#...#....#.................',
];

/** 1 for the white part, 2 for the blue part, 0 for nothing. */
type Cells = number[][];

const marks = new Map<number, Cells>();

/** The mark on a grid whose squares are `unit` pixels of the original picture. */
function mark(unit: number): Cells {
	const known = marks.get(unit);
	if (known) return known;
	const [left, top, width, height] = MARK_BOX;
	const cells = Array.from({ length: Math.round(height / unit) }, (_, y) =>
		Array.from({ length: Math.round(width / unit) }, (_, x) => {
			const at = [left + x * unit, top + y * unit, unit] as const;
			if (coverage(LOGO.mark, ...at) >= 0.5) return 1;
			return coverage(LOGO.shard, ...at) >= 0.5 ? 2 : 0;
		}),
	);
	marks.set(unit, cells);
	return cells;
}

const letters = (rows: string[], value: number): Cells =>
	rows.map((row) => [...row].map((cell) => (cell === '#' ? value : 0)));

/** Draws cells with a dark edge and a drop shadow, so they read on any background. */
function stamp(painter: Painter, cells: Cells, left: number, top: number, depth: number) {
	const each = (draw: (x: number, y: number, value: number) => void) =>
		cells.forEach((row, y) => row.forEach((value, x) => value && draw(x, y, value)));
	// Words are thin, so a soft shade around them keeps bright snow from showing through.
	if (depth === 1) {
		const shade = new Set<string>();
		each((x, y) => {
			for (let dy = -3; dy <= 3; dy++) {
				for (let dx = -4; dx <= 4; dx++) shade.add(`${left + x + dx},${top + y + dy}`);
			}
		});
		for (const spot of shade) {
			const [x, y] = spot.split(',').map(Number);
			painter.tint(x, y, EDGE, 0.5);
		}
	}
	each((x, y) => {
		for (let dy = -1; dy <= depth; dy++) {
			for (let dx = -1; dx <= 1; dx++) painter.put(left + x + dx, top + y + dy, EDGE);
		}
	});
	each((x, y, value) => {
		// The lowest row of every part is in its own shade.
		const low = depth > 1 && !cells[y + 1]?.[x];
		const colour = value === 1 ? (low ? WHITE_LOW : WHITE) : low ? BLUE_LOW : BLUE;
		painter.put(left + x, top + y, colour);
	});
}

/** Draws the logo in the middle of the rows from `top` to `bottom`. */
export function drawLogo(painter: Painter, top: number, bottom: number, full: boolean) {
	const space = bottom - top;
	const parts: { cells: Cells; gap: number; depth: number }[] = [];
	if (full && space >= 56) {
		parts.push({ cells: mark(6.4), gap: 6, depth: 2 });
		parts.push({ cells: letters(FROST, 1), gap: 4, depth: 1 });
		if (space >= 64) parts.push({ cells: letters(CLIENT, 2), gap: 0, depth: 1 });
	} else {
		const unit = [8, 9, 10, 12, 14].find((size) => MARK_BOX[3] / size <= space * 0.62) ?? 16;
		parts.push({ cells: mark(unit), gap: 0, depth: 2 });
	}
	const tall = parts.reduce((sum, part) => sum + part.cells.length + part.gap, 0) - (parts.at(-1)?.gap ?? 0);
	let y = Math.round(top + (space - tall) / 2);
	for (const { cells, gap, depth } of parts) {
		stamp(painter, cells, Math.round((painter.width - cells[0].length) / 2), y, depth);
		y += cells.length + gap;
	}
}
