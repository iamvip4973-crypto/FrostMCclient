// What tools/perf compares. Shared by run.mjs (what to start) and report.mjs (what to compare).

/** Frost's modules, all of which can be on together (none declares a conflict). */
export const MODULES = ['fps', 'cps', 'coordinates', 'keystrokes', 'fullbright'];

/**
 * One setup per way of starting the game.
 * - loader: 'vanilla' (no loader) or 'fabric' (Fabric Loader and Fabric API)
 * - frost: whether the Frost jar is installed
 * - modules: Frost modules switched on; all others are written as off
 * - monitor: whether Frost Core measures (it starts only when something uses it)
 * - properties: extra JVM properties
 * - jar: 'baseline' to install the earlier Frost build given by --frost-baseline instead of --frost
 * - core: the Frost core the log must name ('rust' or 'java'), checked by report.mjs; only where
 *   the setup is about the core, since without the monitor no module calls native code
 */
const frost = (modules, extra = {}) => ({ loader: 'fabric', frost: true, modules, monitor: false, properties: [], ...extra });
export const SETUPS = {
	vanilla: { loader: 'vanilla', frost: false, describe: 'Minecraft without a loader' },
	fabric: { loader: 'fabric', frost: false, describe: 'Fabric Loader and Fabric API' },
	'frost-off': frost([], { describe: 'Frost installed, every module off, nothing measured' }),
	...Object.fromEntries(MODULES.map((id) => [`frost-${id}`, frost([id], { describe: `Frost with only the ${id} module on` })])),
	'frost-all': frost(MODULES, { describe: 'Frost with every module on' }),
	'frost-all-rust': frost(MODULES, {
		monitor: true, properties: ['-Dfrost.perf.log=20'], core: 'rust',
		describe: 'every module on and Frost Core measuring, with the Rust native core',
	}),
	'frost-all-java': frost(MODULES, {
		monitor: true, properties: ['-Dfrost.perf.log=20', '-Dfrost.native.disable=true'], core: 'java',
		describe: 'every module on and Frost Core measuring, native core switched off (the Java fallback)',
	}),
	// M3D (2026-12-14): finding where the render thread allocates. Flight Recorder changes what it
	// measures, so these setups are for recordings only and are in no comparison. A recording covers
	// the three scenes of a default run and is written to <out>/game/<setup>.jfr; read it with
	// tools/perf/JfrAlloc.java. Only the last launch's game folder is kept.
	...Object.fromEntries([['frost-all-jfr', MODULES], ['frost-off-jfr', []]].map(([name, modules]) => [name, frost(modules, {
		properties: [
			'-XX:FlightRecorderOptions:stackdepth=128',
			`-XX:StartFlightRecording:delay=65s,duration=110s,filename=${name}.jfr,settings=profile`,
		],
		describe: `${modules.length ? 'every module on' : 'every module off'}, with Java Flight Recorder sampling allocations (profiling only)`,
	})])),
	// M3D (2026-12-14): the same setup with the Frost build from before the render-thread work.
	'frost-all-m3c': frost(MODULES, { jar: 'baseline', describe: 'every module on, Frost as built before M3D (--frost-baseline)' }),
	// M3E (2026-12-14): where Minecraft itself spends its time. The agent records the measured scenes
	// with Flight Recorder (settings "profile") into <out>/<launch>.jfr; read it with
	// tools/perf/JfrHot.java. Flight Recorder costs time, so these are in no comparison.
	'fabric-jfr': { loader: 'fabric', frost: false, jfr: true, properties: ['-XX:FlightRecorderOptions:stackdepth=96'],
		describe: 'Fabric Loader and Fabric API, with Flight Recorder (profiling only)' },
	'frost-m3e-jfr': frost(['particle_physics'], { m3e: true, jfr: true, properties: ['-XX:FlightRecorderOptions:stackdepth=96'],
		describe: 'Frost with particle_physics on, with Flight Recorder (profiling only): where the shortcut does not answer' }),
	'optimised-jfr': { loader: 'fabric', frost: false, mods: 'optimised', jfr: true, properties: ['-XX:FlightRecorderOptions:stackdepth=96'],
		describe: 'Fabric with Sodium, Lithium, FerriteCore and ImmediatelyFast, with Flight Recorder (profiling only)' },
	// M3E (2026-12-14): particles skip block collision in empty space (ADR-0029), with and without
	// Sodium, Lithium, FerriteCore and ImmediatelyFast (--optimised-mods).
	'frost-m3e-off': frost([], { m3e: true, describe: 'Frost, every module off, particle_physics included and off' }),
	'frost-m3e': frost(['particle_physics'], { m3e: true, describe: 'Frost with only particle_physics on' }),
	optimised: { loader: 'fabric', frost: false, mods: 'optimised', describe: 'Fabric with Sodium, Lithium, FerriteCore and ImmediatelyFast' },
	'optimised-frost-off': frost([], { m3e: true, mods: 'optimised', describe: 'the optimised mods and Frost, every module off' }),
	'optimised-frost': frost(['particle_physics'], { m3e: true, mods: 'optimised', describe: 'the optimised mods and Frost with only particle_physics on' }),
	// The M3C setups (2026-12-13), kept so that run can be repeated.
	'frost-java': frost([], { monitor: true, properties: ['-Dfrost.perf.log=20', '-Dfrost.perf.engine=java'], describe: 'Frost Core measuring in Java, Rust loaded' }),
	'frost-rust': frost([], { monitor: true, properties: ['-Dfrost.perf.log=20', '-Dfrost.perf.engine=rust'], core: 'rust', describe: 'Frost Core measuring in Rust' }),
};

/** Comparisons as [a, b, question]: the report gives a − b within each round. */
const moduleQuestions = MODULES.map((id) => [`frost-${id}`, 'frost-off', `cost of the ${id} module`]);
export const SUITES = {
	// M3C.1: everything the owner asked for on 2026-12-13.
	modules: {
		setups: ['vanilla', 'fabric', 'frost-off', ...MODULES.map((id) => `frost-${id}`), 'frost-all', 'frost-all-rust', 'frost-all-java'],
		comparisons: [
			['fabric', 'vanilla', 'cost of Fabric Loader and Fabric API'],
			['frost-off', 'fabric', 'cost of Frost with every module off'],
			['frost-off', 'vanilla', 'Frost with every module off against unmodified Minecraft'],
			...moduleQuestions,
			['frost-all', 'frost-off', 'cost of every module together'],
			['frost-all-rust', 'frost-all', 'cost of Frost Core measuring with Rust'],
			['frost-all-java', 'frost-all', 'cost of Frost Core measuring with the Java fallback'],
			['frost-all-rust', 'frost-all-java', 'Rust native core against the Java fallback'],
		],
	},
	// A short check that everything starts, about 15 minutes per round.
	quick: {
		setups: ['fabric', 'frost-off', 'frost-all', 'frost-all-rust', 'frost-all-java'],
		comparisons: [
			['frost-off', 'fabric', 'cost of Frost with every module off'],
			['frost-all', 'frost-off', 'cost of every module together'],
			['frost-all-rust', 'frost-all-java', 'Rust native core against the Java fallback'],
		],
	},
	// M3D: the render-thread work against the build before it, under the M3C.1 conditions.
	m3d: {
		setups: ['fabric', 'frost-off', 'frost-all-m3c', 'frost-all'],
		comparisons: [
			['frost-all', 'frost-all-m3c', 'every module on: M3D against the build before it'],
			['frost-all-m3c', 'frost-off', 'cost of every module together, before M3D'],
			['frost-all', 'frost-off', 'cost of every module together, after M3D'],
			['frost-off', 'fabric', 'cost of Frost with every module off'],
			['frost-all', 'fabric', 'Frost with every module on against Fabric'],
		],
	},
	// M3E: the particle shortcut, plain and optimised (docs/PERFORMANCE.md section 8).
	m3e: {
		setups: ['fabric', 'frost-m3e-off', 'frost-m3e', 'optimised', 'optimised-frost-off', 'optimised-frost'],
		comparisons: [
			['frost-m3e', 'frost-m3e-off', 'particle_physics on against off, Fabric'],
			['optimised-frost', 'optimised-frost-off', 'particle_physics on against off, optimised mods'],
			['frost-m3e-off', 'fabric', 'cost of Frost with every module off, Fabric'],
			['optimised-frost-off', 'optimised', 'cost of Frost with every module off, optimised mods'],
			['frost-m3e', 'fabric', 'Frost with particle_physics against Fabric'],
			['optimised-frost', 'optimised', 'Frost with particle_physics against the optimised mods'],
			['optimised', 'fabric', 'the optimised mods against Fabric'],
		],
	},
	// M3E: profiles of Minecraft itself under the workloads (docs/PERFORMANCE.md section 8).
	workloads: { setups: ['fabric-jfr', 'optimised-jfr'], comparisons: [] },
	// M3D: one recording of where the render thread allocates. Not for comparisons.
	profile: { setups: ['frost-all-jfr'], comparisons: [] },
	// M3C (2026-12-13), docs/PERFORMANCE.md section 4.
	m3c: {
		setups: ['vanilla', 'fabric', 'frost-off', 'frost-java', 'frost-rust'],
		comparisons: [
			['fabric', 'vanilla', 'cost of Fabric'],
			['frost-off', 'fabric', 'cost of Frost with every module off'],
			['frost-java', 'frost-off', 'cost of measuring in Java'],
			['frost-rust', 'frost-off', 'cost of measuring in Rust'],
			['frost-rust', 'frost-java', 'Rust against Java'],
		],
	},
};

/** The Frost profile a setup starts with: every module named, so defaults never decide. */
export const profile = (setup) => ({
	schema: 1,
	name: 'Default',
	// M3E setups also name particle_physics; earlier builds do not have it.
	modules: Object.fromEntries([...MODULES, ...(setup.m3e ? ['particle_physics'] : [])]
		.map((id) => [id, { enabled: setup.modules.includes(id), settings: {} }])),
});
