// node --test tools/perf/test
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { profile, SETUPS, SUITES } from '../setups.mjs';
import { holm, lowFps, paired, percentile, sceneMetrics, stutters, tCdf, tQuantile } from '../stats.mjs';

const close = (actual, expected, tolerance) => assert.ok(Math.abs(actual - expected) <= tolerance, `${actual} is not ${expected} ± ${tolerance}`);

test('t quantiles match the published table', () => {
	// Two-sided 95%: 12.706 (1), 2.571 (5), 2.365 (7), 2.045 (29); 99.9% for 10: 4.587.
	close(tQuantile(0.975, 1), 12.706, 0.001);
	close(tQuantile(0.975, 5), 2.571, 0.001);
	close(tQuantile(0.975, 7), 2.365, 0.001);
	close(tQuantile(0.975, 29), 2.045, 0.001);
	close(tQuantile(0.9995, 10), 4.587, 0.001);
	close(tCdf(0, 4), 0.5, 1e-12);
	close(tCdf(-2.776, 4), 0.025, 1e-4);
});

test('paired differences give the interval and p-value of a paired t test', () => {
	const result = paired([1, 2, 3, 4, 5]);
	// mean 3, sd 1.5811, se 0.7071, t(4) = 2.776
	close(result.mean, 3, 1e-12);
	close(result.high - result.mean, 2.776 * 0.70711, 0.001);
	close(result.p, 0.0132, 0.0003); // t = 4.243 with 4 degrees of freedom
	assert.equal(paired([1, 2]), null, 'two pairs are not enough');
	assert.equal(paired([1, NaN, 2, 3]), null, 'a missing value is not guessed');
	assert.equal(paired([0, 0, 0]).p, 1);
});

test('Holm keeps only what survives all tests together', () => {
	assert.deepEqual(holm([0.01, 0.04, 0.03, 0.005]), [true, false, false, true]);
	assert.deepEqual(holm([0.001, 0.2]), [true, false]);
	assert.deepEqual(holm([]), []);
});

test('percentiles and lows follow Frost Core', () => {
	const sorted = Array.from({ length: 1000 }, (_, i) => (i + 1) * 1e6);
	assert.equal(percentile(sorted, 0.5), 500e6);
	assert.equal(percentile(sorted, 0.99), 990e6);
	assert.equal(percentile(sorted, 0.999), 999e6);
	// Slowest 10 frames: 991..1000 ms, mean 995.5 ms.
	close(lowFps(sorted, 100), 1e9 / 995.5e6, 1e-12);
	close(lowFps(sorted, 1000), 1, 1e-12);
	assert.ok(Number.isNaN(lowFps(sorted.slice(0, 999), 1000)), 'empty below 1000 frames');
});

test('stutters: one run of slow frames counts once, and needs both conditions', () => {
	const ms = 1e6;
	const frames = [...Array(50).fill(10 * ms), 30 * ms, 30 * ms, ...Array(50).fill(10 * ms), 19 * ms, 30 * ms];
	const result = stutters(frames, 10 * ms);
	// 30 ms > 2 × 10 and > 10 + 8: the first two form one stutter. 19 ms is not slow. The last 30 ms
	// counts again, after the reference rose only a little.
	assert.equal(result.count, 2);
	assert.equal(result.nanos, 90 * ms);
	// At 1 ms frames a 2.5 ms frame is twice the reference but not 8 ms longer.
	assert.equal(stutters([...Array(20).fill(ms), 2.5 * ms], ms).count, 0);
});

test('scene metrics from an agent record', () => {
	const scene = { name: 'x', wallNanos: 60e9, frames: Array(6000).fill(10e6), renderCpuNanos: 30e9, renderAllocated: 6000 * 1024,
		processCpuNanos: 90e9, gcCount: 3, gcMillis: 30, heapSamples: [1048576, 3 * 1048576], process: { workingSet: 1024 * 1048576, privateBytes: null } };
	const m = sceneMetrics(scene);
	close(m.avgFps, 100, 1e-9);
	close(m.meanMs, 10, 1e-9);
	close(m.renderCpuMsPerFrame, 5, 1e-9);
	close(m.renderAllocKBPerFrame, 1, 1e-9);
	close(m.processCpuCores, 1.5, 1e-9);
	close(m.gcPerMin, 3, 1e-9);
	close(m.heapUsedMeanMB, 2, 1e-9);
	close(m.heapUsedMaxMB, 3, 1e-9);
	close(m.workingSetMB, 1024, 1e-9);
	assert.ok(Number.isNaN(m.privateMB), 'unknown memory stays unknown');
	assert.equal(m.stuttersPerMin, 0);
});

test('every suite names known setups, and comparisons use only its own setups', () => {
	for (const [name, suite] of Object.entries(SUITES)) {
		for (const setup of suite.setups) assert.ok(SETUPS[setup], `${name}: ${setup}`);
		for (const [a, b] of suite.comparisons) assert.ok(suite.setups.includes(a) && suite.setups.includes(b), `${name}: ${a} − ${b}`);
	}
});

test('profiles name every module, so module defaults never decide', () => {
	const all = profile(SETUPS['frost-all']);
	assert.ok(Object.values(all.modules).every((module) => module.enabled));
	const off = profile(SETUPS['frost-off']);
	assert.ok(Object.values(off.modules).every((module) => !module.enabled));
	const fps = profile(SETUPS['frost-fps']);
	assert.deepEqual(Object.entries(fps.modules).filter(([, module]) => module.enabled).map(([id]) => id), ['fps']);
	assert.equal(SETUPS['frost-all-java'].core, 'java');
	assert.ok(SETUPS['frost-all-java'].properties.includes('-Dfrost.native.disable=true'));
});
