// Shows how far an instance is installed. Shared by the home, instances and downloads pages.
import type { DownloadTask, Instance } from '../api';
import { INSTALL_STATE, isPlaying, listedVersions, taskFraction } from '../lib/rules';
import { app, useGame } from '../state';

export function StateTag({ instance }: { instance: Instance }) {
	const game = useGame(instance.id);
	if (game && isPlaying(game)) {
		return <span className="state" data-state="installed">Running</span>;
	}
	return <span className="state" data-state={instance.install_state}>{INSTALL_STATE[instance.install_state]}</span>;
}

/** A bar for real progress. Without a measurable amount it only says that work goes on. */
export function TaskBar({ task }: { task: DownloadTask }) {
	const fraction = taskFraction(task);
	return (
		<progress
			aria-label={`Progress of ${task.name}`}
			value={fraction ?? (task.status === 'running' ? undefined : 0)}
			max={1}
		/>
	);
}

export const percent = (task: DownloadTask) => {
	const fraction = taskFraction(task);
	// Rounded down, so 100% means done.
	return fraction === null ? null : `${Math.floor(fraction * 100)}%`;
};

/** The choices of a Minecraft version list. */
export function VersionOptions({ current }: { current: string }) {
	const catalog = app.use((state) => state.catalog);
	const snapshots = app.use((state) => state.settings.show_snapshots);
	return listedVersions(catalog, snapshots, current).map((version) => (
		<option key={version.id} value={version.id}>
			{version.id}
		</option>
	));
}

/** Says when the version lists are not from just now. */
export function CatalogHint() {
	const catalog = app.use((state) => state.catalog);
	if (catalog.source === 'live') return null;
	return (
		<p className="quiet">
			{catalog.source === 'saved'
				? "Frost couldn't reach Mojang or Fabric, so this is the last known list of versions."
				: `This list is from ${catalog.generated}. Newer versions appear once Frost has reached Mojang.`}
		</p>
	);
}
