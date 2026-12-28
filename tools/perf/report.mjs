// Evaluates the launches of run.mjs. The unit of comparison is a launch, not a frame: frames of
// one launch are not independent, and launches of the same setup differ.
//
// Writes next to the launches: report.md (also printed), results.json (everything, machine
// readable), launches.csv (one row per launch and scene), summary.csv and comparisons.csv.
//
// Usage: node tools/perf/report.mjs [build/perf-modules]
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { SETUPS, SUITES } from './setups.mjs';
import { coverage, deviation, holm, mean, paired, sceneMetrics, tQuantile } from './stats.mjs';

const folder = path.resolve(process.argv[2] ?? path.join(import.meta.dirname, '../../build/perf-modules'));
const run = existsSync(path.join(folder, 'run.json')) ? JSON.parse(readFileSync(path.join(folder, 'run.json'), 'utf8')) : {};
// M3C runs wrote no suite name; their setups were those of the m3c suite.
const suite = SUITES[run.suite ?? 'm3c'];

/** Metrics compared between setups, with how to print them. Lower is better unless noted. */
const COMPARED = {
	avgFps: { label: 'Average FPS', digits: 1, higherIsBetter: true },
	meanMs: { label: 'Mean frame time ms', digits: 3 },
	medianMs: { label: 'Median frame time ms', digits: 3 },
	p99Ms: { label: '99th percentile ms', digits: 2 },
	p999Ms: { label: '99.9th percentile ms', digits: 2 },
	low1Fps: { label: '1% low FPS', digits: 1, higherIsBetter: true },
	low01Fps: { label: '0.1% low FPS', digits: 1, higherIsBetter: true },
	stuttersPerMin: { label: 'Stutters per minute', digits: 2 },
	renderCpuMsPerFrame: { label: 'Render thread CPU ms/frame', digits: 3 },
	processCpuCores: { label: 'Process CPU, cores', digits: 3 },
	renderAllocKBPerFrame: { label: 'Allocated KB/frame', digits: 1 },
	gcPerMin: { label: 'GCs per minute', digits: 1 },
	heapUsedMeanMB: { label: 'Heap used MB', digits: 0 },
	workingSetMB: { label: 'Working set MB', digits: 0 },
	privateMB: { label: 'Private memory MB', digits: 0 },
};
const HEADLINE = ['avgFps', 'meanMs', 'p99Ms', 'low1Fps', 'low01Fps', 'stuttersPerMin', 'processCpuCores', 'workingSetMB'];

// ---------------------------------------------------------------- read the launches

const launches = [];
const excluded = [];
const problems = [];
for (const file of readdirSync(folder).sort()) {
	const match = /^r(\d+)-(.+)\.json$/.exec(file);
	if (!match) continue;
	const data = JSON.parse(readFileSync(path.join(folder, file), 'utf8'));
	const setup = data.setup ?? match[2];
	const expected = SETUPS[setup]?.frost ? SETUPS[setup].core : null;
	if (data.frostCore !== undefined && expected && data.frostCore !== expected) {
		problems.push(`${file}: expected the ${expected} core, the log shows ${data.frostCore ?? 'none'}; left out`);
		continue;
	}
	const scenes = {};
	for (const scene of data.scenes) {
		// The agent could miss frames if it were held up; the recorded time must fill the interval.
		const covered = coverage(scene);
		if (covered < 0.98 || covered > 1.02) {
			excluded.push(`${file} ${scene.name}: recorded frames cover ${(covered * 100).toFixed(1)}% of the time`);
			continue;
		}
		scene.process = data.process;
		scenes[scene.name] = sceneMetrics(scene);
	}
	launches.push({ file, round: Number(match[1]), setup, frostCore: data.frostCore ?? null, java: data.java, scenes });
}
if (!launches.length) throw new Error(`no launches in ${folder}`);

const sceneNames = [...new Set(launches.flatMap((launch) => Object.keys(launch.scenes)))];
// M3C's run.json kept the setups as one string.
const planned = typeof run.setups === 'string' ? run.setups.split(',') : run.setups ?? suite.setups;
const setupOrder = [...new Set([...planned, ...launches.map((launch) => launch.setup)])]
	.filter((setup) => launches.some((launch) => launch.setup === setup));
const metricsOf = (setup, scene) => launches.filter((launch) => launch.setup === setup && launch.scenes[scene])
	.map((launch) => ({ round: launch.round, ...launch.scenes[scene] }));

// ---------------------------------------------------------------- summarize and compare

const summary = {};
for (const scene of sceneNames) {
	summary[scene] = {};
	for (const setup of setupOrder) {
		const rows = metricsOf(setup, scene);
		summary[scene][setup] = { launches: rows.length };
		for (const metric of Object.keys(COMPARED)) {
			const values = rows.map((row) => row[metric]).filter(Number.isFinite);
			const sd = deviation(values);
			const half = values.length > 1 ? tQuantile(0.975, values.length - 1) * sd / Math.sqrt(values.length) : NaN;
			summary[scene][setup][metric] = values.length
				? { n: values.length, mean: mean(values), sd, ci95: [mean(values) - half, mean(values) + half] }
				: { n: 0, mean: NaN, sd: NaN, ci95: [NaN, NaN] };
		}
	}
}

const comparisons = [];
for (const scene of sceneNames) {
	for (const [a, b, question] of suite.comparisons) {
		const left = new Map(metricsOf(a, scene).map((row) => [row.round, row]));
		const right = new Map(metricsOf(b, scene).map((row) => [row.round, row]));
		const rounds = [...left.keys()].filter((round) => right.has(round));
		for (const metric of Object.keys(COMPARED)) {
			const result = paired(rounds.map((round) => left.get(round)[metric] - right.get(round)[metric]));
			const base = mean(rounds.map((round) => right.get(round)[metric]));
			comparisons.push({ scene, a, b, question, metric, pairs: rounds.length, ...(result ?? { n: rounds.length, mean: NaN, low: NaN, high: NaN, p: NaN }),
				relativePct: result ? (result.mean / base) * 100 : NaN });
		}
	}
}
// Holm–Bonferroni over every test in this report: of 500 tests at 95%, about 25 would look
// different by chance alone.
const tested = comparisons.filter((row) => Number.isFinite(row.p));
holm(tested.map((row) => row.p)).forEach((significant, index) => (tested[index].holm = significant));
for (const row of comparisons) {
	row.verdict = !Number.isFinite(row.p) ? 'not enough data'
		: row.low > 0 ? 'higher' : row.high < 0 ? 'lower' : 'inconclusive';
	row.holm ??= false;
}

// ---------------------------------------------------------------- write

const number = (value, digits) => (Number.isFinite(value) ? value.toFixed(digits) : 'n/a');
const signed = (value, digits) => (Number.isFinite(value) ? (value >= 0 ? '+' : '') + value.toFixed(digits) : 'n/a');
const lines = [];
const say = (text = '') => lines.push(text);
const hw = run.hardware;
say(`# Frost performance report`);
say();
say(`Folder \`${path.basename(folder)}\`, suite \`${run.suite ?? 'm3c'}\`, started ${run.started ?? 'unknown'}, Frost commit ${run.frostCommit ?? 'unknown'}.`);
if (hw) {
	say(`PC: ${hw.cpu?.map((cpu) => `${cpu.name} (${cpu.cores ?? '?'} cores, ${cpu.threads} threads)`).join(', ')}; `
		+ `GPU ${hw.gpu?.map((gpu) => `${gpu.name}${gpu.driver ? ` (driver ${gpu.driver})` : ''}`).join(', ') ?? 'unknown'}; `
		+ `${hw.memoryGB} GB RAM; ${hw.os}${hw.powerPlan ? `; ${hw.powerPlan.replace(/.*\(/, 'power plan (')}` : ''}.`);
}
if (run.scenes) {
	say(`Scenes \`${run.scenes}\`, ${run.warmupSeconds ?? run.warmup} s warm-up, ${run.measureSeconds ?? run.measure} s measured per scene, `
		+ `${run.rounds} rounds, window ${run.window ?? '1280x720'}, ${run.jvmArgs ?? '-Xms2G -Xmx2G'}.`);
}
say();
say(`${launches.length} launches read. Left out: ${excluded.length + problems.length}.`);
for (const line of [...problems, ...excluded]) say(`- ${line}`);
for (const scene of sceneNames) {
	say();
	say(`## ${scene}: mean ± standard deviation over launches`);
	say();
	say(`| Setup | Launches | ${HEADLINE.map((metric) => COMPARED[metric].label).join(' | ')} |`);
	say(`|---|---|${HEADLINE.map(() => '---').join('|')}|`);
	for (const setup of setupOrder) {
		const row = summary[scene][setup];
		say(`| ${setup} | ${row.launches} | ${HEADLINE.map((metric) => `${number(row[metric].mean, COMPARED[metric].digits)} ± ${number(row[metric].sd, COMPARED[metric].digits)}`).join(' | ')} |`);
	}
	say();
	say(`### ${scene}: differences within the same round (a − b), 95% interval`);
	say();
	say(`Marked **bold** when the interval excludes 0; ★ when that also holds after Holm's correction over all ${tested.length} tests.`);
	say();
	say(`| Question | ${HEADLINE.map((metric) => COMPARED[metric].label).join(' | ')} |`);
	say(`|---|${HEADLINE.map(() => '---').join('|')}|`);
	for (const [a, b, question] of suite.comparisons) {
		const cells = HEADLINE.map((metric) => {
			const row = comparisons.find((entry) => entry.scene === scene && entry.a === a && entry.b === b && entry.metric === metric);
			if (!row || !Number.isFinite(row.p)) return 'n/a';
			const digits = COMPARED[metric].digits + 1;
			const text = `${signed(row.mean, digits)} (${signed(row.low, digits)} to ${signed(row.high, digits)})`;
			return row.verdict === 'inconclusive' ? text : `**${text}**${row.holm ? ' ★' : ''}`;
		});
		say(`| ${a} − ${b}: ${question} | ${cells.join(' | ')} |`);
	}
}
say();
say('All metrics of all comparisons: comparisons.csv. Every launch: launches.csv. Everything: results.json.');
const report = lines.join('\n');
console.log(report);

const csv = (rows) => rows.map((row) => row.map((cell) => {
	const text = typeof cell === 'number' ? (Number.isFinite(cell) ? String(cell) : '') : String(cell ?? '');
	return /[",\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
}).join(',')).join('\n') + '\n';
const metricNames = Object.keys(sceneMetrics({ frames: [1], wallNanos: 1 }));
writeFileSync(path.join(folder, 'report.md'), report + '\n');
writeFileSync(path.join(folder, 'launches.csv'), csv([
	['round', 'setup', 'scene', 'frostCore', ...metricNames],
	...launches.flatMap((launch) => Object.entries(launch.scenes).map(([scene, values]) =>
		[launch.round, launch.setup, scene, launch.frostCore, ...metricNames.map((name) => values[name])])),
]));
writeFileSync(path.join(folder, 'summary.csv'), csv([
	['scene', 'setup', 'metric', 'launches', 'mean', 'sd', 'ci95Low', 'ci95High'],
	...Object.entries(summary).flatMap(([scene, setups]) => Object.entries(setups).flatMap(([setup, row]) =>
		Object.keys(COMPARED).map((metric) => [scene, setup, metric, row[metric].n, row[metric].mean, row[metric].sd, ...row[metric].ci95]))),
]));
writeFileSync(path.join(folder, 'comparisons.csv'), csv([
	['scene', 'a', 'b', 'question', 'metric', 'pairs', 'meanDifference', 'ci95Low', 'ci95High', 'relativePct', 'p', 'verdict', 'holdsAfterHolm'],
	...comparisons.map((row) => [row.scene, row.a, row.b, row.question, row.metric, row.pairs, row.mean, row.low, row.high, row.relativePct, row.p, row.verdict, row.holm]),
]));
writeFileSync(path.join(folder, 'results.json'), JSON.stringify({
	run, metrics: COMPARED, excluded, problems, summary, comparisons,
	launches: launches.map(({ file, round, setup, frostCore, java, scenes }) => ({ file, round, setup, frostCore, java, scenes })),
}, (key, value) => (typeof value === 'number' && !Number.isFinite(value) ? null : value), '\t'));
