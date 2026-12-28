// The figures of docs/native/FROST_BENCHMARKS.md, computed from the same files as that report, so
// the site cannot say something else than the measurement.
import lightRuns from '../../engine/experiments/horizon-bench/frost-light-runs.json' with { type: 'json' };
import modRuns from '../../engine/experiments/horizon-bench/frost-mods-runs.json' with { type: 'json' };
import ownRuns from '../../engine/experiments/horizon-bench/frost-own-runs.json' with { type: 'json' };
import runs from '../../engine/experiments/horizon-bench/frost-runs.json' with { type: 'json' };

export const SETUPS = [
	{ id: 'vanilla', name: 'Vanilla' },
	{ id: 'sodium', name: 'Sodium' },
	{ id: 'stack', name: 'Sodium + 5 mods' },
	{ id: 'horizon', name: 'Horizon' },
	{ id: 'frost', name: 'Frost Native' },
] as const;
export const SCENES = ['village', 'forest', 'ocean', 'mountain'] as const;
export type Scene = (typeof SCENES)[number];

type Run = Record<string, number | string>;
// Student's t for a 95% interval, by number of launches minus one.
const T = [12.706, 4.303, 3.182];

export interface Result {
	mean: number;
	/** Half of the 95% confidence interval. */
	margin: number;
	/** One value for each launch. */
	launches: number[];
}

/** One figure of one setup. Without a scene: the average of the four scenes of each launch. */
export function result(setup: string, key: string, scene?: Scene, from: Run[] = runs): Result {
	const mine = from.filter((run) => run.setup === setup && (!scene || run.scene === scene));
	const launches = [...new Set(mine.map((run) => run.round))].map((round) => {
		const values = mine.filter((run) => run.round === round).map((run) => run[key] as number);
		return values.reduce((a, b) => a + b, 0) / values.length;
	});
	const n = launches.length;
	const mean = launches.reduce((a, b) => a + b, 0) / n;
	const deviation = Math.sqrt(launches.reduce((a, b) => a + (b - mean) ** 2, 0) / (n - 1));
	return { mean, margin: (T[n - 2] * deviation) / Math.sqrt(n), launches };
}
export const modResult = (setup: 'frost' | 'frost-mods', key: string) => result(setup, key, undefined, modRuns);

/** Programs that were measured in turns. Figures of different series are never put in one chart. */
export interface Series {
	name: string;
	setups: readonly { id: string; name: string }[];
	runs: Run[];
	metrics: Metric[];
	/** Every frame, made by scripts/frames.mjs. */
	frames?: string;
}

export interface Metric {
	id: string;
	name: string;
	unit: string;
	digits: number;
	better: 'higher' | 'lower';
	/** Who is best, and what to know about it. The test checks the first part. */
	best: string;
	title?: string;
	note?: string;
}

/** The metrics with a title have a chart, the others are only in the table of the report. */
export const METRICS: Metric[] = [
	{
		id: 'fps', name: 'Average FPS', unit: 'FPS', digits: 0, better: 'higher', best: 'frost',
		title: 'Frost is first, by a wide margin',
		note: '2.5 times as many frames as vanilla, 1.9 times as many as Sodium, 1.6 times as many as Horizon.',
	},
	{
		id: 'low1', name: '1% low', unit: 'FPS', digits: 0, better: 'higher', best: 'horizon',
		title: 'Horizon is steadier',
		note: 'The average of the slowest 1% of frames. This older build of Frost managed about twice what the Java setups do, but less than Horizon. The newest build is ahead of Horizon, see above.',
	},
	{ id: 'low01', name: '0.1% low', unit: 'FPS', digits: 0, better: 'higher', best: 'horizon' },
	{ id: 'p50', name: 'Median frame', unit: 'ms', digits: 1, better: 'lower', best: 'frost' },
	{ id: 'p99', name: '99th percentile frame', unit: 'ms', digits: 1, better: 'lower', best: 'horizon' },
	{ id: 'max', name: 'Longest frame', unit: 'ms', digits: 0, better: 'lower', best: 'horizon' },
	{
		id: 'title', name: 'Start to title', unit: 's', digits: 1, better: 'lower', best: 'frost',
		title: 'Frost opens in about two seconds',
		note: 'From starting the program to the title screen. Vanilla takes 17 seconds, Horizon 7.',
	},
	{
		id: 'world', name: 'Start to new world', unit: 's', digits: 0, better: 'lower', best: 'horizon',
		title: 'Horizon is in a new world first',
		note: 'From starting the program to playing. Frost’s worlds are made by Minecraft’s own server, which has to start too.',
	},
	{
		id: 'load', name: 'Terrain after teleport', unit: 's', digits: 0, better: 'lower', best: 'horizon',
		title: 'Frost is last here',
		note: 'Seconds until the terrain around a new place is complete. This was the weakest result of this older build. The newest one is above.',
	},
	{
		id: 'rss', name: 'Memory', unit: 'MB', digits: 0, better: 'lower', best: 'horizon',
		title: 'Horizon needs about half the memory',
		note: 'While flying. This older build of Frost needed as much as the Java setups, because Minecraft’s own server runs its worlds. The difference between Frost and vanilla is within the margin of error.',
	},
	{
		id: 'cpu', name: 'CPU', unit: '%', digits: 0, better: 'lower', best: 'horizon',
		title: 'Horizon leaves most of the CPU free',
		note: 'Share of all four cores while flying. Frost uses about as much as the Java setups, for many more frames.',
	},
	{ id: 'gpu', name: 'Graphics card', unit: '%', digits: 0, better: 'lower', best: 'sodium' },
];

const pick = (chosen: Record<string, Partial<Metric>>): Metric[] =>
	Object.entries(chosen).map(([id, own]) => ({ ...METRICS.find((metric) => metric.id === id)!, title: undefined, note: undefined, ...own }));

export const NEWEST: Series = {
	name: 'Newest: Frost and Horizon',
	setups: [
		{ id: 'horizon', name: 'Horizon' },
		{ id: 'frost', name: 'Frost Native' },
		{ id: 'frost-own', name: 'Frost, own server' },
	],
	runs: ownRuns,
	frames: 'frames-newest.json',
	metrics: pick({
		fps: {
			best: 'frost-own', title: 'Frost draws 1.7 times as many frames as Horizon',
			note: 'That is with Minecraft’s own world server. With Frost’s own server it is 1.9 times as many, but that server has less to do.',
		},
		low1: {
			best: 'frost-own', title: 'The slowest frames are fast now too',
			note: 'The average of the slowest 1% of frames. Frost is at about twice Horizon’s figure. Two days earlier it was still behind.',
		},
		low01: { best: 'frost-own' },
		p99: { best: 'frost-own' },
		max: { best: 'frost-own' },
		load: {
			best: 'frost-own', title: 'With Minecraft’s server, Frost still waits longest',
			note: 'Seconds until the terrain around a new place is complete: 25 against Horizon’s 16. Frost’s own server took 9, but it also sent fewer chunks.',
		},
		rss: {
			best: 'frost-own', title: 'Memory depends on the world server',
			note: 'While flying. With Minecraft’s server Frost needs more than Horizon, with its own server less.',
		},
		cpu: {
			best: 'horizon', title: 'Horizon leaves the most CPU free',
			note: 'Share of all four cores while flying. With Minecraft’s server Frost uses more than twice as much as Horizon, and most of it is that server.',
		},
		gpu: { best: 'frost-own' },
	}),
};
export const DECEMBER_26: Series = { name: '26 December: all five', setups: SETUPS, runs, metrics: METRICS, frames: 'frames.json' };
/** The build before the work on memory and slow frames, and the one after it. */
export const PROGRESS: Series = {
	name: 'Before and after',
	setups: [
		{ id: 'frost-old', name: 'Before' },
		{ id: 'frost', name: 'After' },
	],
	runs: lightRuns,
	metrics: pick({
		fps: { best: 'frost' }, low1: { best: 'frost' }, low01: { best: 'frost' }, p99: { best: 'frost' }, max: { best: 'frost' },
		rss: { best: 'frost' }, cpu: { best: 'frost-old' }, load: { best: 'frost' },
	}),
};
