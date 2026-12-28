import { describe, expect, it } from 'vitest';
import type { Catalog, DownloadTask, Game, Instance } from '../api';
import { parseRoute, ROUTES } from './router';
import {
	downloadActions,
	filterInstances,
	formatAge,
	formatBytes,
	formatDuration,
	formatMemory,
	gameLine,
	installStep,
	isPlaying,
	listedVersions,
	loaderStatus,
	logText,
	taskFraction,
	taskLine,
	withGame,
} from './rules';

const catalog: Catalog = {
	generated: '2026-12-12',
	source: 'live',
	frost_version: '1.21.11',
	native_versions: ['26.4.1', '26.1.2'],
	frost_loaders: ['0.20.1'],
	versions: [
		{ id: '26.4.1-rc-1', released: '2026-12-11', kind: 'snapshot', loaders: ['fabric'] },
		{ id: '1.21.11', released: '2025-12-09', kind: 'release', loaders: ['fabric', 'forge', 'neoforge', 'quilt'] },
		{ id: '1.21.10', released: '2025-10-07', kind: 'release', loaders: ['fabric', 'forge', 'neoforge', 'quilt'] },
		{ id: '1.8.9', released: '2015-12-03', kind: 'release', loaders: ['forge'] },
	],
};

const instance = (name: string, change: Partial<Instance> = {}): Instance => ({
	id: name,
	name,
	minecraft_version: '1.21.11',
	loader: 'fabric',
	loader_version: null,
	java_path: null,
	jvm_args: '',
	memory_mb: 4096,
	frost_integration: true,
	banner: null,
	directory: '',
	created_at: 0,
	modified_at: 0,
	last_played_at: null,
	install_state: 'not_installed',
	install_error: null,
	installed: null,
	...change,
});

const task = (change: Partial<DownloadTask> = {}): DownloadTask => ({
	id: '1',
	instance_id: 'a',
	name: 'a',
	kind: 'install',
	subject: null,
	status: 'running',
	stopping: false,
	phase: 'downloading',
	received_bytes: 0,
	total_bytes: null,
	files_done: 0,
	files_total: 0,
	problems: [],
	bytes_per_second: null,
	seconds_left: null,
	note: null,
	finished_at: null,
	...change,
});

describe('loaderStatus', () => {
	it('promises Frost modules only for Fabric on the target version', () => {
		const supported = catalog.versions.flatMap((version) =>
			(['vanilla', 'fabric', 'forge', 'neoforge', 'quilt'] as const)
				.filter((loader) => loaderStatus(catalog, version.id, loader).state === 'supported')
				.map((loader) => `${loader} ${version.id}`),
		);
		expect(supported).toEqual(['fabric 1.21.11']);
	});

	it('marks loaders without a build as unavailable', () => {
		expect(loaderStatus(catalog, '1.8.9', 'fabric').state).toBe('unavailable');
		expect(loaderStatus(catalog, '1.8.9', 'forge').state).toBe('planned');
		expect(loaderStatus(catalog, '1.8.9', 'vanilla').state).toBe('installable');
	});
});

describe('withGame', () => {
	it('falls back to vanilla and turns Frost off when the version has no such loader', () => {
		const next = withGame(instance('a'), catalog, { minecraft_version: '1.8.9' });
		expect([next.loader, next.frost_integration]).toEqual(['vanilla', false]);
	});

	it('drops a loader version that belonged to the old choice', () => {
		const next = withGame(instance('a', { loader_version: '0.20.1' }), catalog, { minecraft_version: '1.21.10' });
		expect(next.loader_version).toBeNull();
	});

	it('offers Frost Native, but never chooses it', () => {
		const native = { ...catalog, versions: [...catalog.versions, { ...catalog.versions[1]!, id: '26.4.1' }] };
		const next = withGame(instance('a'), native, { minecraft_version: '26.4.1' });
		expect([next.loader, next.frost_integration]).toEqual(['fabric', false]);
		const chosen = withGame({ ...next, frost_integration: true }, native, { loader: 'vanilla' });
		expect(chosen.frost_integration).toBe(true);
		expect(withGame(chosen, native, { loader: 'forge' }).frost_integration).toBe(false);
	});

	it('keeps a valid combination', () => {
		const next = withGame(instance('a'), catalog, { minecraft_version: '1.21.10' });
		expect([next.loader, next.frost_integration]).toEqual(['fabric', false]);
	});
});

describe('filterInstances', () => {
	const list = [
		instance('Survival', { modified_at: 1 }),
		instance('PvP', { modified_at: 2, loader: 'forge', minecraft_version: '1.8.9' }),
	];

	it('matches every word against name, version and loader', () => {
		expect(filterInstances(list, 'forge 1.8', 'all', 'name').map((i) => i.name)).toEqual(['PvP']);
		expect(filterInstances(list, 'forge 1.21', 'all', 'name')).toEqual([]);
	});

	it('filters by loader and sorts', () => {
		expect(filterInstances(list, '', 'fabric', 'name').map((i) => i.name)).toEqual(['Survival']);
		expect(filterInstances(list, '', 'all', 'modified').map((i) => i.name)).toEqual(['PvP', 'Survival']);
		expect(filterInstances(list, '', 'all', 'name').map((i) => i.name)).toEqual(['PvP', 'Survival']);
	});
});

describe('formatting', () => {
	it('writes sizes', () => {
		expect(formatMemory(4096)).toBe('4 GB');
		expect(formatMemory(2560)).toBe('2.5 GB');
		expect(formatMemory(8147)).toBe('8 GB');
		expect(formatMemory(16295)).toBe('16 GB');
		expect(formatBytes(500)).toBe('500 B');
		expect(formatBytes(1_572_864)).toBe('1.5 MB');
	});

	it('writes ages', () => {
		const now = 1_000_000_000_000;
		expect(formatAge(now - 5_000, now)).toBe('Just now');
		expect(formatAge(now - 120_000, now)).toBe('2 min ago');
		expect(formatAge(now - 86_400_000, now)).toBe('Yesterday');
		expect(formatAge(now + 5_000, now)).toBe('Just now');
	});
});

describe('routes', () => {
	it('reads known routes and sends unknown ones home', () => {
		for (const route of ROUTES) expect(parseRoute(`#/${route}`)).toBe(route);
		expect(parseRoute('')).toBe('home');
		expect(parseRoute('#/../evil')).toBe('home');
	});
});

describe('downloadActions', () => {
	it('offers only what makes sense', () => {
		expect(downloadActions('running')).toEqual(['pause', 'cancel']);
		expect(downloadActions('failed')).toEqual(['retry']);
		expect(downloadActions('completed')).toEqual([]);
	});
});

describe('listedVersions', () => {
	const ids = (snapshots: boolean, current: string) =>
		listedVersions(catalog, snapshots, current).map((version) => version.id);

	it('hides snapshots unless they are wanted or in use', () => {
		expect(ids(false, '1.21.11')).toEqual(['1.21.11', '1.21.10', '1.8.9']);
		expect(ids(true, '1.21.11')).toHaveLength(4);
		expect(ids(false, '26.4.1-rc-1')).toHaveLength(4);
	});

	it('keeps a version that left the list', () => {
		expect(ids(false, '0.0.1')[0]).toBe('0.0.1');
	});
});

describe('installStep', () => {
	it('offers one next step for every state', () => {
		const kind = (change: Partial<Instance>) => installStep(instance('a', change))?.kind;
		expect(kind({ install_state: 'not_installed' })).toBe('install');
		expect(kind({ install_state: 'failed' })).toBe('install');
		expect(kind({ install_state: 'repair_required' })).toBe('repair');
		expect(kind({ install_state: 'installed' })).toBe('check');
		expect(kind({ install_state: 'installing' })).toBeUndefined();
	});

	it('offers nothing for loaders Frost cannot install', () => {
		expect(installStep(instance('a', { loader: 'forge' }))).toBeNull();
		expect(installStep(instance('a', { loader: 'quilt', install_state: 'failed' }))).toBeNull();
	});
});

describe('task progress', () => {
	it('never invents a fraction', () => {
		expect(taskFraction(task({ phase: 'preparing' }))).toBeNull();
		expect(taskFraction(task({ total_bytes: 200, received_bytes: 50 }))).toBe(0.25);
		expect(taskFraction(task({ phase: 'checking', files_done: 1, files_total: 4 }))).toBe(0.25);
		expect(taskFraction(task({ phase: 'finishing' }))).toBeNull();
	});

	it('says what is going on', () => {
		const line = taskLine(task({ received_bytes: 1024, total_bytes: 2048, files_done: 1, files_total: 2 }));
		expect(line).toBe('1.0 KB of 2.0 KB, 1 of 2 files');
		expect(taskLine(task({ status: 'failed', error: 'No network' }))).toBe('No network');
		expect(taskLine(task({ stopping: true }))).toBe('Stopping');
	});

	it('writes durations', () => {
		expect(formatDuration(0)).toBe('1 s');
		expect(formatDuration(61)).toBe('2 min');
		expect(formatDuration(3900)).toBe('1 h 5 min');
	});
});

describe('a game', () => {
	const game: Game = {
		instance_id: 'a',
		name: 'Survival',
		player: 'Frosty',
		state: 'running',
		started_at: 1,
		ended_at: null,
		exit_code: null,
		reason: null,
		report: null,
	};

	it('occupies its instance until it has ended', () => {
		const playing = (['starting', 'running', 'stopping', 'closed', 'crashed'] as const).filter((state) =>
			isPlaying({ ...game, state }),
		);
		expect(playing).toEqual(['starting', 'running', 'stopping']);
	});

	it('says how it ended', () => {
		expect(gameLine({ ...game, state: 'closed', exit_code: 0 })).toBe('Minecraft was closed');
		expect(gameLine({ ...game, state: 'crashed', exit_code: -1 })).toBe('Minecraft crashed with exit code -1');
	});

	it('has a log with and without details', () => {
		const line = { id: 1, at: null, level: 'warn', thread: null, text: 'plain' } as const;
		expect(logText(line)).toBe('plain');
		expect(logText({ ...line, at: 0, thread: 'main' })).toMatch(/^\[\d\d:\d\d:\d\d\] \[main\/WARN\]: plain$/);
	});
});
