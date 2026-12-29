// Launcher-wide state and the actions that change it.
import { listen } from '@tauri-apps/api/event';
import {
	type Account,
	api,
	type AppError,
	type AppInfo,
	type Catalog,
	type DownloadTask,
	type Game,
	type InstallKind,
	type Instance,
	type Settings,
	toAppError,
} from './api';
import { currentRoute, navigate } from './lib/router';
import { createStore } from './lib/store';

export interface Loaded {
	info: AppInfo;
	catalog: Catalog;
	settings: Settings;
	account: Account;
	instances: Instance[];
	activeId: string | null;
	/** Kept up to date by the backend, four times a second while something runs. */
	tasks: DownloadTask[];
	/** Running games and the last one of each instance. Kept up to date by the backend. */
	games: Game[];
}

/** Filled by `boot` before any page renders, so pages never handle "not loaded yet". */
export const app = createStore<Loaded>({} as Loaded);

export async function boot(): Promise<void> {
	const [info, account, catalog, settings, list, tasks, games] = await Promise.all([
		api.appInfo(),
		api.account(),
		api.catalog(),
		api.settings(),
		api.instances(),
		api.downloads(),
		api.games(),
	]);
	const { instances, active_id: activeId } = list;
	app.set({ info, account, catalog, settings, instances, activeId, tasks, games });
	await listen<DownloadTask[]>('downloads', (event) => showTasks(event.payload));
	await listen<Game[]>('games', (event) => showGames(event.payload));
	// The window is usable with the known versions while this takes its time.
	void refreshCatalog();
}

/** Without network this keeps the versions that are already known. */
export async function refreshCatalog(): Promise<void> {
	try {
		app.set({ catalog: await api.refreshCatalog() });
	} catch (error) {
		console.warn('The version list was not updated', error);
	}
}

function showTasks(tasks: DownloadTask[]) {
	const before = new Map(app.get().tasks.map((task) => [task.id, task.status]));
	app.set({ tasks });
	const changed = tasks.filter((task) => before.get(task.id) !== task.status);
	if (changed.length === 0 && before.size === tasks.length) return;
	// What is installed changes only together with the state of a task.
	void attempt(refreshInstances);
	if (currentRoute() === 'downloads') return;
	for (const task of changed) {
		if (task.status === 'completed') showToast(`${task.name}: ${task.note ?? 'Done.'}`);
		if (task.status === 'failed') showToast(`${task.name}: ${task.error ?? 'Failed.'}`, 'error');
	}
}

/** Makes a new instance from a modpack. It is installed on the Downloads page. */
export async function addModpack(make: () => Promise<Instance | null>): Promise<void> {
	await attempt(async () => {
		if (!(await make())) return;
		await refreshInstances();
		navigate('downloads');
	});
}

/** Puts a task on the Downloads page. */
export const startInstall = (kind: InstallKind, id: string) =>
	attempt(() => api.startInstall(kind, id));

/** The installation of an instance, not the changes of its mods. */
export const useTask = (instanceId: string): DownloadTask | undefined =>
	app.use((state) => state.tasks.find((task) => task.instance_id === instanceId && task.kind !== 'content'));

function showGames(games: Game[]) {
	const before = new Map(app.get().games.map((game) => [game.instance_id, game.state]));
	app.set({ games });
	for (const game of games) {
		// The home page shows the reason itself.
		if (currentRoute() === 'home' && game.instance_id === app.get().activeId) continue;
		if (game.state === 'crashed' && before.get(game.instance_id) !== 'crashed') {
			showToast(`${game.name} crashed. ${game.reason ?? ''}`, 'error');
		}
	}
}

export const useGame = (instanceId: string): Game | undefined =>
	app.use((state) => state.games.find((game) => game.instance_id === instanceId));

/** Dialogs that open from several pages. */
export const dialogs = createStore<{
	/** playNext: the instance to start once somebody is signed in. */
	account: { playNext: string | null } | null;
	/** The instance whose game log is shown. */
	log: string | null;
}>({ account: null, log: null });

export const showAccount = (open: boolean, playNext: string | null = null) =>
	dialogs.set({ account: open ? { playNext } : null });

export const showLog = (instanceId: string | null) => dialogs.set({ log: instanceId });

/** Starts the game, after asking who plays if that is not known yet. */
export async function play(instanceId: string): Promise<void> {
	if (app.get().account.name === null) return showAccount(true, instanceId);
	await attempt(() => api.startGame(instanceId));
	// An account that no longer owns the game was signed out.
	await attempt(async () => app.set({ account: await api.account() }));
	// When it was played last, or that it has to be repaired first.
	await attempt(refreshInstances);
}

export async function refreshInstances(): Promise<void> {
	const list = await api.instances();
	app.set({ instances: list.instances, activeId: list.active_id });
}

export const useActiveInstance = (): Instance | undefined =>
	app.use((state) => state.instances.find((instance) => instance.id === state.activeId));

let lastSave: Promise<unknown> = Promise.resolve();

/**
 * Saves one change on top of the current settings. Saves run one after another: each
 * sends all settings, so two at the same time would undo each other.
 */
export function saveSettings(change: Partial<Settings>): Promise<void> {
	const save = lastSave.then(async () => {
		const settings = await api.updateSettings({ ...app.get().settings, ...change });
		app.set({ settings });
	});
	lastSave = save.catch(() => {});
	return save;
}

export interface Toast {
	id: number;
	kind: 'info' | 'error';
	message: string;
}

export const toasts = createStore<{ list: Toast[] }>({ list: [] });
let nextToast = 1;

export function dismissToast(id: number) {
	toasts.set({ list: toasts.get().list.filter((toast) => toast.id !== id) });
}

export function showToast(message: string, kind: Toast['kind'] = 'info') {
	const id = nextToast++;
	toasts.set({ list: [...toasts.get().list.slice(-2), { id, kind, message }] });
	// Errors stay until dismissed: they usually need to be read twice.
	if (kind === 'info') setTimeout(() => dismissToast(id), 4000);
}

/** Runs an action and shows its error, if any. Returns whether it worked. */
export async function attempt(action: () => Promise<unknown>): Promise<boolean> {
	try {
		await action();
		return true;
	} catch (error) {
		const problem: AppError = toAppError(error);
		showToast(problem.message, 'error');
		return false;
	}
}
