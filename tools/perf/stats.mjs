// Statistics for tools/perf. Pure functions without I/O, tested by tools/perf/test/stats.test.mjs.
//
// Frame metrics use the definitions of Frost Core (docs/PERFORMANCE.md section 1), so a number
// from this report and one from /frost perf mean the same thing.

export const sum = (values) => values.reduce((total, value) => total + value, 0);
export const mean = (values) => sum(values) / values.length;
export const deviation = (values) => {
	if (values.length < 2) return 0;
	const centre = mean(values);
	return Math.sqrt(sum(values.map((value) => (value - centre) ** 2)) / (values.length - 1));
};

/** Nearest rank on an ascending array: the value at position ceil(p × n). */
export const percentile = (sorted, p) => sorted[Math.max(0, Math.ceil(sorted.length * p) - 1)];

/** Mean of the slowest ceil(n / divisor) frames as FPS, or NaN below `divisor` frames. */
export const lowFps = (sorted, divisor) => {
	if (sorted.length < divisor) return NaN;
	const slowest = sorted.slice(-Math.ceil(sorted.length / divisor));
	return 1e9 / mean(slowest);
};

/**
 * Stutters as Frost Core counts them (JavaFrameAnalytics): a run of frames that are each longer
 * than 2 × reference and longer than reference + 8 ms. The reference starts at the median and
 * follows every frame with weight 1/16, each input limited to 4 × the reference.
 */
export function stutters(frames, median) {
	let reference = median;
	let count = 0;
	let nanos = 0;
	let inStutter = false;
	for (const frame of frames) {
		const slow = frame > reference * 2 && frame > reference + 8e6;
		if (slow) {
			nanos += frame;
			if (!inStutter) count++;
		}
		inStutter = slow;
		reference += (Math.min(frame, reference * 4) - reference) / 16;
	}
	return { count, nanos };
}

/**
 * Every metric of one scene of one launch. `scene` is what FrameAgent writes. Values that cannot
 * be computed (too few frames, a counter the platform lacks) are NaN, never guessed.
 */
export function sceneMetrics(scene) {
	const frames = scene.frames;
	const sorted = Float64Array.from(frames).sort();
	const total = sum(frames);
	const minutes = scene.wallNanos / 6e10;
	const median = percentile(sorted, 0.5);
	const stutter = stutters(frames, median);
	const heap = scene.heapSamples ?? [];
	const counted = (value) => (typeof value === 'number' && value >= 0 ? value : NaN);
	return {
		frames: frames.length,
		avgFps: (frames.length * 1e9) / total,
		meanMs: total / frames.length / 1e6,
		medianMs: median / 1e6,
		p95Ms: percentile(sorted, 0.95) / 1e6,
		p99Ms: percentile(sorted, 0.99) / 1e6,
		p999Ms: percentile(sorted, 0.999) / 1e6,
		maxMs: sorted[sorted.length - 1] / 1e6,
		low1Fps: lowFps(sorted, 100),
		low01Fps: lowFps(sorted, 1000),
		stuttersPerMin: stutter.count / minutes,
		stutterTimePct: (stutter.nanos / total) * 100,
		renderCpuMsPerFrame: counted(scene.renderCpuNanos) / 1e6 / frames.length,
		renderAllocKBPerFrame: counted(scene.renderAllocated) / 1024 / frames.length,
		processCpuCores: counted(scene.processCpuNanos) / scene.wallNanos,
		gcPerMin: counted(scene.gcCount) / minutes,
		gcMsPerMin: counted(scene.gcMillis) / minutes,
		heapUsedMeanMB: heap.length ? mean(heap) / 1048576 : NaN,
		heapUsedMaxMB: heap.length ? Math.max(...heap) / 1048576 : NaN,
		// Measured once per launch, after the last scene, by run.mjs.
		workingSetMB: counted(scene.process?.workingSet) / 1048576,
		privateMB: counted(scene.process?.privateBytes) / 1048576,
	};
}

/** Share of the measured interval that the recorded frames cover; 1 when no frame was missed. */
export const coverage = (scene) => sum(scene.frames) / scene.wallNanos;

// ---------------------------------------------------------------- Student's t

function logGamma(x) {
	// Lanczos approximation, g = 7, n = 9. Accurate to about 1e-15 for x > 0.
	const c = [0.99999999999980993, 676.5203681218851, -1259.1392167224028, 771.32342877765313,
		-176.61502916214059, 12.507343278686905, -0.13857109526572012, 9.9843695780195716e-6, 1.5056327351493116e-7];
	if (x < 0.5) return Math.log(Math.PI / Math.sin(Math.PI * x)) - logGamma(1 - x);
	x -= 1;
	let a = c[0];
	const t = x + 7.5;
	for (let i = 1; i < 9; i++) a += c[i] / (x + i);
	return 0.5 * Math.log(2 * Math.PI) + (x + 0.5) * Math.log(t) - t + Math.log(a);
}

/** Regularized incomplete beta I_x(a, b), by its continued fraction (Numerical Recipes 6.4). */
function incompleteBeta(x, a, b) {
	if (x <= 0) return 0;
	if (x >= 1) return 1;
	const front = Math.exp(logGamma(a + b) - logGamma(a) - logGamma(b) + a * Math.log(x) + b * Math.log(1 - x));
	if (x > (a + 1) / (a + b + 2)) return 1 - incompleteBeta(1 - x, b, a);
	let f = 1;
	let c = 1;
	let d = 1 - ((a + b) * x) / (a + 1);
	d = Math.abs(d) < 1e-300 ? 1e-300 : d;
	d = 1 / d;
	f = d;
	for (let m = 1; m <= 300; m++) {
		for (const numerator of [
			(m * (b - m) * x) / ((a + 2 * m - 1) * (a + 2 * m)),
			(-(a + m) * (a + b + m) * x) / ((a + 2 * m) * (a + 2 * m + 1)),
		]) {
			d = 1 + numerator * d;
			d = Math.abs(d) < 1e-300 ? 1e-300 : d;
			c = 1 + numerator / c;
			c = Math.abs(c) < 1e-300 ? 1e-300 : c;
			d = 1 / d;
			f *= d * c;
		}
		if (Math.abs(d * c - 1) < 1e-15) break;
	}
	return (front * f) / a;
}

/** P(T ≤ t) for Student's t with `df` degrees of freedom. */
export function tCdf(t, df) {
	const tail = 0.5 * incompleteBeta(df / (df + t * t), df / 2, 0.5);
	return t >= 0 ? 1 - tail : tail;
}

/** The t with P(T ≤ t) = p, by bisection. */
export function tQuantile(p, df) {
	let low = -1e4;
	let high = 1e4;
	for (let i = 0; i < 200; i++) {
		const middle = (low + high) / 2;
		if (tCdf(middle, df) < p) low = middle;
		else high = middle;
	}
	return (low + high) / 2;
}

/**
 * Paired comparison of launches from the same rounds: mean difference a − b, its 95% confidence
 * interval and the two-sided p-value of the paired t test. Needs at least 3 pairs.
 */
export function paired(differences, confidence = 0.95) {
	const n = differences.length;
	if (n < 3 || differences.some((value) => !Number.isFinite(value))) return null;
	const centre = mean(differences);
	const error = deviation(differences) / Math.sqrt(n);
	const half = tQuantile(1 - (1 - confidence) / 2, n - 1) * error;
	const p = error === 0 ? (centre === 0 ? 1 : 0) : 2 * (1 - tCdf(Math.abs(centre / error), n - 1));
	return { n, mean: centre, low: centre - half, high: centre + half, p };
}

/**
 * Holm–Bonferroni: marks which of the p-values stay significant at `alpha` when all of them are
 * tested together. Many comparisons at 95% find about 1 in 20 "differences" by chance alone.
 */
export function holm(pValues, alpha = 0.05) {
	const order = pValues.map((p, index) => ({ p, index })).sort((a, b) => a.p - b.p);
	const result = new Array(pValues.length).fill(false);
	for (let rank = 0; rank < order.length; rank++) {
		if (order[rank].p > alpha / (order.length - rank)) break;
		result[order[rank].index] = true;
	}
	return result;
}
