// Pure helpers: what can be combined, and how values are written on screen.
import type {
	Catalog,
	ContentKind,
	DownloadAction,
	DownloadStatus,
	DownloadTask,
	Game,
	InstallKind,
	InstallState,
	Instance,
	InstanceInput,
	Loader,
	LogLine,
	MinecraftVersion,
	Settings,
} from '../api';

export const LOADERS: { id: Loader; label: string }[] = [
	{ id: 'vanilla', label: 'Vanilla' },
	{ id: 'fabric', label: 'Fabric' },
	{ id: 'forge', label: 'Forge' },
	{ id: 'neoforge', label: 'NeoForge' },
	{ id: 'quilt', label: 'Quilt' },
];

export const loaderLabel = (loader: Loader) =>
	LOADERS.find((entry) => entry.id === loader)?.label ?? loader;

export function loaderExists(catalog: Catalog, version: string, loader: Loader): boolean {
	const entry = catalog.versions.find((candidate) => candidate.id === version);
	return entry !== undefined && (loader === 'vanilla' || entry.loaders.includes(loader));
}

/** Frost Native, Frost's own client, plays this instead of Minecraft's. */
export const nativeWorks = (catalog: Catalog, version: string, loader: Loader) =>
	catalog.native_versions.includes(version) && canInstall(loader);

/** Frost's modules are a mod for one version, Frost Native plays others. */
export const frostWorks = (catalog: Catalog, version: string, loader: Loader) =>
	(loader === 'fabric' && version === catalog.frost_version) || nativeWorks(catalog, version, loader);

/** What is switched on and off for an instance. */
export const frostLabel = (catalog: Catalog, version: string) =>
	catalog.native_versions.includes(version) ? 'Frost Native' : 'Frost modules';

/** The loaders the launcher can install. The others come in a later version. */
export const canInstall = (loader: Loader) => loader === 'vanilla' || loader === 'fabric';

/** The versions to choose from. The current one is always among them. */
export function listedVersions(catalog: Catalog, snapshots: boolean, current: string): MinecraftVersion[] {
	const listed = catalog.versions.filter(
		(version) => snapshots || version.kind === 'release' || version.id === current,
	);
	if (listed.some((version) => version.id === current)) return listed;
	return [{ id: current, released: '', kind: 'release', loaders: [] }, ...listed];
}

export interface LoaderStatus {
	/**
	 * supported: Frost's modules exist for it. installable: without them. planned: can be
	 * chosen, but not installed yet. unavailable: cannot be chosen.
	 */
	state: 'supported' | 'installable' | 'planned' | 'unavailable';
	note: string;
}

export function loaderStatus(catalog: Catalog, version: string, loader: Loader): LoaderStatus {
	if (!loaderExists(catalog, version, loader)) {
		return { state: 'unavailable', note: `No build for ${version}` };
	}
	if (nativeWorks(catalog, version, loader)) {
		return { state: 'supported', note: 'Frost Native can play this' };
	}
	if (frostWorks(catalog, version, loader)) {
		return { state: 'supported', note: 'Frost modules are made for this' };
	}
	if (loader === 'fabric') {
		return { state: 'installable', note: `Frost modules need ${catalog.frost_version}` };
	}
	if (loader === 'vanilla') return { state: 'installable', note: 'No mods' };
	return { state: 'planned', note: "Frost can't install it yet" };
}

export const toInput = (instance: Instance): InstanceInput => ({
	name: instance.name,
	minecraft_version: instance.minecraft_version,
	loader: instance.loader,
	loader_version: instance.loader_version,
	java_path: instance.java_path,
	jvm_args: instance.jvm_args,
	memory_mb: instance.memory_mb,
	frost_integration: instance.frost_integration,
	banner: instance.banner,
});

/** The form for a new instance, filled from the user's defaults. */
export const newInput = (settings: Settings, catalog: Catalog, banner: string): InstanceInput => ({
	name: '',
	minecraft_version: settings.default_minecraft_version,
	loader: settings.default_loader,
	loader_version: null,
	java_path: null,
	jvm_args: '',
	memory_mb: settings.default_memory_mb,
	frost_integration:
		settings.default_frost_integration &&
		settings.default_minecraft_version === catalog.frost_version &&
		frostWorks(catalog, settings.default_minecraft_version, settings.default_loader),
	banner,
});

/**
 * Changes version or loader and keeps the rest valid: the loader falls back to vanilla
 * when it has no build, Frost is switched off where its modules cannot run, and a chosen
 * loader version is dropped because it belonged to the old choice.
 */
export function withGame<
	T extends Pick<InstanceInput, 'minecraft_version' | 'loader' | 'loader_version' | 'frost_integration'>,
>(
	input: T,
	catalog: Catalog,
	change: Partial<Pick<InstanceInput, 'minecraft_version' | 'loader'>>,
): T {
	const next = { ...input, ...change, loader_version: null };
	if (!loaderExists(catalog, next.minecraft_version, next.loader)) next.loader = 'vanilla';
	// Frost Native is new, so nobody gets it without asking for it.
	const asked = next.minecraft_version === input.minecraft_version || next.minecraft_version === catalog.frost_version;
	if (!asked || !frostWorks(catalog, next.minecraft_version, next.loader)) next.frost_integration = false;
	return next;
}

export const formatMemory = (mb: number) =>
	`${Number((mb / 1024).toFixed(mb < 10240 ? 1 : 0))} GB`;

export function formatBytes(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	const units = ['KB', 'MB', 'GB'];
	let value = bytes / 1024;
	let unit = 0;
	while (value >= 1024 && unit < units.length - 1) {
		value /= 1024;
		unit++;
	}
	return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}

/** "950", "12.3K", "4.5M". */
export const formatCount = (count: number) =>
	new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 }).format(count);

/** "8 s", "3 min", "1 h 5 min". Rounded up, so it never says 0 while work is left. */
export function formatDuration(seconds: number): string {
	if (seconds < 60) return `${Math.max(1, Math.ceil(seconds))} s`;
	const minutes = Math.ceil(seconds / 60);
	if (minutes < 60) return `${minutes} min`;
	return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
export const formatDate = (millis: number) => dateFormat.format(millis);

const DAY = 86_400_000;

/** "Just now", "12 min ago", "3 h ago", "5 days ago", then a date. */
export function formatAge(millis: number, now = Date.now()): string {
	const elapsed = Math.max(0, now - millis);
	if (elapsed < 60_000) return 'Just now';
	if (elapsed < 3_600_000) return `${Math.floor(elapsed / 60_000)} min ago`;
	if (elapsed < DAY) return `${Math.floor(elapsed / 3_600_000)} h ago`;
	const days = Math.floor(elapsed / DAY);
	if (days <= 30) return days === 1 ? 'Yesterday' : `${days} days ago`;
	return new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' }).format(millis);
}

export type InstanceSort = 'modified' | 'name' | 'created';

export function filterInstances(
	instances: Instance[],
	search: string,
	loader: Loader | 'all',
	sort: InstanceSort,
): Instance[] {
	const words = search.toLowerCase().split(/\s+/).filter(Boolean);
	const matches = instances.filter((instance) => {
		const text = `${instance.name} ${instance.minecraft_version} ${loaderLabel(instance.loader)}`;
		return (
			(loader === 'all' || instance.loader === loader) &&
			words.every((word) => text.toLowerCase().includes(word))
		);
	});
	return matches.sort((a, b) => {
		if (sort === 'name') return a.name.localeCompare(b.name);
		return sort === 'created' ? b.created_at - a.created_at : b.modified_at - a.modified_at;
	});
}

export const INSTALL_STATE: Record<InstallState, string> = {
	not_installed: 'Not installed',
	installing: 'Installing',
	installed: 'Installed',
	repair_required: 'Repair required',
	failed: 'Installation failed',
};

/** The next useful step for an instance, or null when there is none right now. */
export function installStep(
	instance: Pick<Instance, 'install_state' | 'loader'>,
): { kind: InstallKind; label: string } | null {
	switch (instance.install_state) {
		case 'installing':
			return null;
		case 'installed':
			return { kind: 'check', label: 'Check files' };
		case 'repair_required':
			return { kind: 'repair', label: 'Repair' };
		case 'failed':
			return canInstall(instance.loader) ? { kind: 'install', label: 'Try again' } : null;
		case 'not_installed':
			return canInstall(instance.loader) ? { kind: 'install', label: 'Install' } : null;
	}
}

export const isOpen = (task: DownloadTask) => ['queued', 'running', 'paused'].includes(task.status);

/** How far the current phase is, from 0 to 1. Null while there is nothing to measure. */
export function taskFraction(task: DownloadTask): number | null {
	if (task.phase === 'downloading' && task.total_bytes) {
		return Math.min(1, task.received_bytes / task.total_bytes);
	}
	if (task.phase === 'checking' && task.files_total > 0) return task.files_done / task.files_total;
	return null;
}

/** What a task is doing, in words. */
export function taskLine(task: DownloadTask): string {
	const files = `${task.files_done} of ${task.files_total} files`;
	if (task.stopping) return 'Stopping';
	switch (task.status) {
		case 'queued':
			return 'Waiting for its turn';
		case 'paused':
			return 'Paused. Finished files are kept.';
		case 'cancelled':
			return 'Cancelled. Finished files are kept for the next try.';
		case 'failed':
			return task.error ?? 'Failed';
		case 'completed':
			return task.note ?? 'Done';
		case 'running':
			break;
	}
	switch (task.phase) {
		case 'preparing':
			return task.kind === 'content' ? 'Looking up what is needed' : 'Reading the official file lists';
		case 'checking':
			return `Checking the files on this PC, ${files}`;
		case 'finishing':
			return 'Finishing the instance';
		case 'downloading':
			return `${formatBytes(task.received_bytes)} of ${formatBytes(task.total_bytes ?? 0)}, ${files}`;
	}
}

/** Which buttons a download shows. Mirrors State::after in downloads.rs. */
export function downloadActions(status: DownloadStatus): DownloadAction[] {
	switch (status) {
		case 'queued':
		case 'running':
			return ['pause', 'cancel'];
		case 'paused':
			return ['resume', 'cancel'];
		case 'failed':
		case 'cancelled':
			return ['retry'];
		case 'completed':
			return [];
	}
}

/** Whether the game's program still runs. */
export const isPlaying = (game: Game) => ['starting', 'running', 'stopping'].includes(game.state);

/** What a game is doing, in words. */
export function gameLine(game: Game): string {
	switch (game.state) {
		case 'starting':
			return 'Minecraft is starting';
		case 'running':
			return 'Minecraft is running';
		case 'stopping':
			return 'Saving and closing';
		case 'closed':
			return 'Minecraft was closed';
		case 'crashed':
			return game.exit_code === null
				? 'Minecraft crashed'
				: `Minecraft crashed with exit code ${game.exit_code}`;
	}
}

const timeFormat = new Intl.DateTimeFormat(undefined, { timeStyle: 'medium', hourCycle: 'h23' });

/** One log line as text, like in Minecraft's own log files. */
export function logText(line: LogLine): string {
	const time = line.at === null ? '' : `[${timeFormat.format(line.at)}] `;
	const source = line.thread === null ? '' : `[${line.thread}/${line.level.toUpperCase()}]: `;
	return time + source + line.text;
}

export interface MemoryPreset {
	id: string;
	label: string;
	use: string;
	memory_mb: number;
}

export const MEMORY_PRESETS: MemoryPreset[] = [
	{ id: 'light', label: 'Light', use: 'Vanilla', memory_mb: 2048 },
	{ id: 'standard', label: 'Standard', use: 'A few mods', memory_mb: 4096 },
	{ id: 'modded', label: 'Modded', use: 'Medium modpacks', memory_mb: 6144 },
	{ id: 'heavy', label: 'Heavy', use: 'Large modpacks', memory_mb: 8192 },
];

/** Above this share, Windows and other programs run short and the game stutters. */
export const isRiskyMemory = (memoryMb: number, totalMb: number) => memoryMb > totalMb * 0.75;

/** Whether Frost Native plays an instance instead of Minecraft's own client. */
export const isNative = (catalog: Catalog, instance: Pick<Instance, 'frost_integration' | 'minecraft_version'>) =>
	instance.frost_integration && catalog.native_versions.includes(instance.minecraft_version);

/** Why something of this kind can't be added to an instance, or null. */
export function contentBlocked(kind: ContentKind, instance: Instance): string | null {
	if (kind === 'mod' && instance.loader === 'vanilla') {
		return `${instance.name} has no mod loader. Choose Fabric for it to use mods.`;
	}
	return null;
}
