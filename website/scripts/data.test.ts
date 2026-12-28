import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import { DECEMBER_26, NEWEST, PROGRESS, SCENES, modResult, result } from '../src/data.ts';

const report = fs.readFileSync(new URL('../../docs/native/FROST_BENCHMARKS.md', import.meta.url), 'utf8');

/** The part of the report under a heading, because the same rows appear in several tables. */
const part = (heading: string) => report.slice(report.indexOf(`\n## ${heading}`) + 1).split('\n## ')[0];

test('the site computes the averages of the published report', () => {
	const rows: Record<string, string> = {
		fps: 'FPS', low1: '1% low, FPS', low01: '0.1% low, FPS', p50: 'Median frame, ms',
		p99: '99th percentile frame, ms', title: 'Start to title screen, s',
		world: 'Start to playing in a new world, s', load: 'Terrain after a teleport, s',
	};
	rows.max = 'Longest frame, ms';
	const tables = [
		{ series: DECEMBER_26, heading: 'Averages over the four scenes', not: ['max'] },
		{ series: NEWEST, heading: 'With Frost', not: ['p50', 'title', 'world'] },
		{ series: PROGRESS, heading: 'After the work on memory', not: ['p50', 'title', 'world'] },
	];
	for (const { series, heading, not } of tables) {
		for (const [key, label] of Object.entries(rows)) {
			if (not.includes(key)) continue;
			const line = part(heading).split('\n').find((row) => row.startsWith(`| ${label} |`))?.replaceAll('*', '');
			const site = series.setups.map(({ id }) => {
				const { mean, margin } = result(id, key, undefined, series.runs);
				return `${mean.toFixed(1)} ± ${margin.toFixed(1)}`;
			});
			assert.ok(line?.startsWith(`| ${label} | ${site.join(' | ')} |`), `${heading}, ${label}: ${line} ${site}`);
		}
	}
	// The report and JavaScript round a half differently, so memory is compared by its mean only.
	const memory = (series: typeof NEWEST) => series.setups.map(({ id }) => Math.round(result(id, 'rss', undefined, series.runs).mean));
	assert.deepEqual([memory(NEWEST), memory(PROGRESS)], [[1135, 1459, 867], [2146, 1366]]);
	assert.equal(modResult('frost-mods', 'fps').mean.toFixed(1), '202.5');
});

test('each metric names the setup that is really best', () => {
	for (const { name, setups, runs, metrics } of [DECEMBER_26, NEWEST, PROGRESS]) {
		for (const { id, better, best } of metrics) {
			const order = setups.map((setup) => ({ id: setup.id, mean: result(setup.id, id, undefined, runs).mean }));
			order.sort((a, b) => (better === 'higher' ? b.mean - a.mean : a.mean - b.mean));
			assert.equal(order[0].id, best, `${name}: ${id}`);
		}
	}
});

test('the recorded frames are those of the measured flights', () => {
	let total = 0;
	for (const [series, long] of [[DECEMBER_26, [401, 363, 329, 8, 35]], [NEWEST, [7, 0, 0]]] as const) {
		const all: number[] = JSON.parse(fs.readFileSync(new URL(`../public/${series.frames}`, import.meta.url), 'utf8'));
		const first = series.setups.length * 16;
		let at = first;
		let flight = 0;
		const hitches: number[] = [];
		for (const { id } of series.setups) {
			hitches.push(0);
			for (let round = 0; round < 4; round++) {
				for (const scene of SCENES) {
					const frames = all.slice(at, (at += all[flight++]));
					const fps = (frames.length * 50_000) / frames.reduce((a, b) => a + b, 0);
					hitches[hitches.length - 1] += frames.filter((value) => value / 50 > 100 / 3).length;
					const measured = result(id, 'fps', scene, series.runs).launches[round];
					assert.ok(Math.abs(fps / measured - 1) < 0.002, `${id} ${round} ${scene}: ${fps} ${measured}`);
				}
			}
		}
		assert.equal(at, all.length);
		total += all.length - first;
		assert.deepEqual(hitches, long, 'the counts in the text of both pages');
	}
	assert.equal(total, 235_661, 'the number of frames in the text of the report');
});
