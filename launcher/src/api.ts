// Typed access to the Rust backend. Every type here mirrors a struct in src-tauri/src.
import { invoke } from '@tauri-apps/api/core';

export type Loader = 'vanilla' | 'fabric' | 'forge' | 'neoforge' | 'quilt';

export interface AppInfo {
	version: string;
	notice: string | null;
	memory_total_mb: number;
}

export interface Account {
	/** The player of the account that is signed in and owns Minecraft. */
	name: string | null;
}

/** What to type on Microsoft's page. */
export interface SignInCode {
	code: string;
	page: string;
}

export interface MinecraftVersion {
	id: string;
	released: string;
	kind: 'release' | 'snapshot';
	loaders: Loader[];
}

export interface Catalog {
	/** The date of the list that came with the launcher. */
	generated: string;
	/** live: from Mojang and Fabric just now. saved: from an earlier start. */
	source: 'bundled' | 'saved' | 'live';
	versions: MinecraftVersion[];
	frost_version: string;
	/** The Minecraft version that Frost Native plays. */
	native_versions: string[];
	/** Fabric Loader versions Frost was tested with. */
	frost_loaders: string[];
}

export interface FabricLoader {
	version: string;
	stable: boolean;
	/** Tested with Frost modules. */
	frost: boolean;
}

export interface InstanceInput {
	name: string;
	minecraft_version: string;
	loader: Loader;
	/** Null: the best one for the Minecraft version. */
	loader_version: string | null;
	java_path: string | null;
	jvm_args: string;
	memory_mb: number;
	frost_integration: boolean;
	/** "aurora:412". Null: derived from the id, see lib/banner.ts. */
	banner: string | null;
}

export type InstallState = 'not_installed' | 'installing' | 'installed' | 'repair_required' | 'failed';

/** What Frost installed last. */
export interface Installed {
	minecraft: string;
	loader_version: string | null;
	frost_version: string | null;
	java_major: number;
	/** Null: this Minecraft needs a Java that Frost can't provide. */
	java: string | null;
	/** Downloaded by Frost. */
	java_managed: boolean;
	installed_at: number;
}

export interface Instance extends InstanceInput {
	id: string;
	directory: string;
	created_at: number;
	modified_at: number;
	last_played_at: number | null;
	install_state: InstallState;
	install_error: string | null;
	installed: Installed | null;
}

export interface Settings {
	default_memory_mb: number;
	default_java_path: string | null;
	data_dir: string;
	play_offline: boolean;
	default_minecraft_version: string;
	default_loader: Loader;
	default_frost_integration: boolean;
	show_snapshots: boolean;
	ambient_motion: boolean;
	reduced_motion: 'system' | 'on' | 'off';
	remember_window: boolean;
}

export interface Hardware {
	cpu: { name: string | null; cores: number | null; threads: number };
	gpus: { name: string; dedicated_mb: number; shared_mb: number }[];
	memory_total_mb: number;
	memory_available_mb: number;
	os: string | null;
}

export interface JavaRuntime {
	path: string;
	version: string | null;
	major: number | null;
	vendor: string | null;
	/** "64-bit", "32-bit" or "ARM64". */
	arch: string | null;
	/** Downloaded by Frost. */
	managed: boolean;
}

export type ContentKind = 'mod' | 'modpack' | 'shader' | 'resourcepack';
export type ContentSort = 'relevance' | 'downloads' | 'updated' | 'newest';

export type ContentSource = 'modrinth' | 'curseforge';

export interface ContentQuery {
	source: ContentSource;
	kind: ContentKind;
	text: string;
	category: string | null;
	minecraft_version: string | null;
	loader: Loader | null;
	sort: ContentSort;
	page: number;
}

/** What was really tried in Frost Native, and in which versions. */
export type NativeStatus = 'verified' | 'experimental' | 'untested' | 'incompatible';

export interface Project {
	source: ContentSource;
	id: string;
	title: string;
	author: string;
	summary: string;
	categories: string[];
	downloads: number;
	updated: string;
	icon: string | null;
	/** Only meaningful for mods. */
	native: [NativeStatus, string];
}

export interface SearchResults {
	found: Project[];
	total: number;
	page: number;
	per_page: number;
}

export interface Release {
	id: string;
	name: string;
	number: string;
	channel: 'release' | 'beta' | 'alpha';
	published: string;
	minecraft_versions: string[];
	loaders: string[];
}

export interface ProjectPage {
	id: string;
	title: string;
	summary: string;
	/** Markdown, written by strangers. See lib/markdown.ts. */
	body: string;
	license: string;
	gallery: { url: string; title: string }[];
	minecraft_versions: string[];
	loaders: string[];
	/** The page in the browser. */
	address: string;
	/** The newest first. Only those that fit, if an instance was given. */
	releases: Release[];
}

export interface InstalledFile {
	name: string;
	title: string;
	version: string;
	size_bytes: number;
	enabled: boolean;
	source: ContentSource | null;
	project: string | null;
	/** Another mod needed it. */
	brought: boolean;
	/** The installation put it there and keeps it. */
	fixed: boolean;
	/** Only for mods in Frost Native. */
	status: NativeStatus | null;
	note: string | null;
	problem: { level: 'stop' | 'warning' | 'note'; what: string; help: string } | null;
}

export interface Contents {
	files: InstalledFile[];
	can_undo: boolean;
}

export interface ContentUpdate {
	file: string;
	title: string;
	from: string;
	to: string;
}

export type ContentChange =
	| { do: 'add'; kind: ContentKind; project: string; release: string | null }
	/** These files, or all if there are none. */
	| { do: 'update'; files: string[] };

export type DownloadStatus = 'queued' | 'running' | 'paused' | 'completed' | 'cancelled' | 'failed';

export type DownloadAction = 'pause' | 'resume' | 'cancel' | 'retry';

export type InstallKind = 'install' | 'repair' | 'check';

export interface DownloadTask {
	id: string;
	instance_id: string;
	name: string;
	kind: InstallKind | 'content';
	/** What is installed, such as "Sodium". */
	subject: string | null;
	status: DownloadStatus;
	error?: string;
	/** A pause or cancel takes effect in a moment. */
	stopping: boolean;
	phase: 'preparing' | 'checking' | 'downloading' | 'finishing';
	received_bytes: number;
	total_bytes: number | null;
	files_done: number;
	files_total: number;
	/** Files that could not be downloaded, with the reason. */
	problems: string[];
	bytes_per_second: number | null;
	seconds_left: number | null;
	/** The result in one sentence. */
	note: string | null;
	finished_at: number | null;
}

/** starting: no window yet. stopping: asked to save and close. */
export type GameState = 'starting' | 'running' | 'stopping' | 'closed' | 'crashed';

/** The running or last game of an instance. */
export interface Game {
	instance_id: string;
	name: string;
	player: string;
	state: GameState;
	started_at: number;
	ended_at: number | null;
	exit_code: number | null;
	/** Why it crashed, in words. */
	reason: string | null;
	/** The crash report, inside the instance folder. */
	report: string | null;
}

export interface LogLine {
	/** Counts up from 1 for each game. */
	id: number;
	at: number | null;
	level: 'debug' | 'info' | 'warn' | 'error';
	thread: string | null;
	text: string;
}

export interface AppError {
	code:
		| 'invalid'
		| 'not_found'
		| 'unsafe'
		| 'unavailable'
		| 'database'
		| 'io'
		| 'network'
		| 'install'
		| 'launch'
		| 'busy'
		| 'cancelled'
		| 'startup'
		| 'unknown';
	message: string;
	field: string | null;
}

/** Commands reject with an AppError. Anything else is a bug and gets wrapped. */
export function toAppError(error: unknown): AppError {
	if (typeof error === 'object' && error !== null && 'code' in error && 'message' in error) {
		return error as AppError;
	}
	return { code: 'unknown', message: String(error), field: null };
}

export const api = {
	appInfo: () => invoke<AppInfo>('app_info'),
	account: () => invoke<Account>('account_get'),
	beginSignIn: () => invoke<SignInCode>('account_begin'),
	openSignInPage: () => invoke<void>('account_open_page'),
	/** Waits until the code was typed on Microsoft's page. */
	finishSignIn: () => invoke<Account>('account_finish'),
	cancelSignIn: () => invoke<void>('account_cancel'),
	signOut: () => invoke<Account>('account_sign_out'),
	catalog: () => invoke<Catalog>('catalog'),
	refreshCatalog: () => invoke<Catalog>('catalog_refresh'),
	fabricLoaders: (minecraftVersion: string) =>
		invoke<FabricLoader[]>('fabric_loaders', { minecraftVersion }),
	instances: () => invoke<{ instances: Instance[]; active_id: string | null }>('instances_list'),
	createInstance: (input: InstanceInput) => invoke<Instance>('instance_create', { input }),
	updateInstance: (id: string, input: InstanceInput) =>
		invoke<Instance>('instance_update', { id, input }),
	duplicateInstance: (id: string) => invoke<Instance>('instance_duplicate', { id }),
	deleteInstance: (id: string, keepFiles: boolean) =>
		invoke<void>('instance_delete', { id, keepFiles }),
	activateInstance: (id: string) => invoke<void>('instance_activate', { id }),
	startInstall: (kind: InstallKind, id: string) => invoke<void>(`instance_${kind}`, { id }),
	openInstanceFolder: (id: string) => invoke<void>('instance_open_folder', { id }),
	settings: () => invoke<Settings>('settings_get'),
	updateSettings: (settings: Settings) => invoke<Settings>('settings_update', { settings }),
	resetSettings: () => invoke<Settings>('settings_reset'),
	pickJava: () => invoke<string | null>('settings_pick_java'),
	pickDataDir: () => invoke<string | null>('settings_pick_data_dir'),
	hardware: () => invoke<Hardware>('hardware_info'),
	javaRuntimes: () => invoke<JavaRuntime[]>('java_runtimes'),
	searchContent: (query: ContentQuery) => invoke<SearchResults>('content_search', { query }),
	/** With an instance, only the releases that fit it. */
	project: (source: ContentSource, project: string, kind: ContentKind, id: string | null) =>
		invoke<ProjectPage>('content_project', { source, project, kind, id }),
	changeContent: (id: string, subject: string | null, change: ContentChange) =>
		invoke<void>('content_change', { id, subject, change }),
	contentUpdates: (id: string) => invoke<ContentUpdate[]>('content_updates', { id }),
	/** Without `force`, returns the mods that need the file and changes nothing if there are any. */
	removeContent: (id: string, kind: ContentKind, name: string, force: boolean) =>
		invoke<string[]>('content_remove', { id, kind, name, force }),
	switchContent: (id: string, kind: ContentKind, name: string, on: boolean) =>
		invoke<void>('content_switch', { id, kind, name, on }),
	undoContent: (id: string) => invoke<void>('content_undo', { id }),
	installModpack: (release: string) => invoke<Instance>('modpack_install', { release }),
	/** Null when the user cancels the file picker. */
	importModpack: () => invoke<Instance | null>('modpack_import'),
	installedContent: (id: string, kind: ContentKind) =>
		invoke<Contents>('content_installed', { id, kind }),
	downloads: () => invoke<DownloadTask[]>('downloads_list'),
	downloadAction: (id: string, action: DownloadAction) => invoke<void>('downloads_act', { id, action }),
	clearDownloads: () => invoke<void>('downloads_clear'),
	games: () => invoke<Game[]>('games_list'),
	startGame: (id: string) => invoke<void>('game_start', { id }),
	/** `force` ends the game without saving. */
	stopGame: (id: string, force: boolean) => invoke<void>('game_stop', { id, force }),
	gameLog: (id: string, after: number) => invoke<LogLine[]>('game_log', { id, after }),
};
