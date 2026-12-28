import { useState } from 'react';
import { api, type AppError, type Loader, type Settings as Values, toAppError } from '../api';
import { frostWorks, LOADERS, loaderExists } from '../lib/rules';
import { app, attempt, choosePlayer, saveSettings, showToast } from '../state';
import { Button, Dialog, Field, MemoryControl, Segments, Select, Switch } from '../ui/controls';
import { CatalogHint, VersionOptions } from '../ui/install';

const REDUCE_MOTION: { value: Values['reduced_motion']; label: string }[] = [
	{ value: 'system', label: 'Like Windows' },
	{ value: 'on', label: 'On' },
	{ value: 'off', label: 'Off' },
];

export function Settings() {
	const settings = app.use((state) => state.settings);
	const catalog = app.use((state) => state.catalog);
	const [memory, setMemory] = useState(settings.default_memory_mb);
	const [error, setError] = useState<AppError | null>(null);
	const [resetting, setResetting] = useState(false);

	/** Every change is checked and saved at once. A rejected one leaves the old value. */
	const save = async (change: Partial<Values>) => {
		try {
			await saveSettings(change);
			setError(null);
		} catch (problem) {
			setError(toAppError(problem));
		}
	};
	const errorFor = (field: keyof Values) => (error?.field === field ? error.message : null);

	const saveGame = (change: { default_minecraft_version?: string; default_loader?: Loader }) => {
		const version = change.default_minecraft_version ?? settings.default_minecraft_version;
		const loader = change.default_loader ?? settings.default_loader;
		return save({
			default_minecraft_version: version,
			default_loader: loaderExists(catalog, version, loader) ? loader : 'vanilla',
		});
	};

	const reset = () =>
		attempt(async () => {
			const values = await api.resetSettings();
			app.set({ settings: values });
			setMemory(values.default_memory_mb);
			setError(null);
			setResetting(false);
			showToast('Settings are back to their defaults.');
		});

	return (
		<>
			<header className="page-header" data-tauri-drag-region>
				<div>
					<h1>Settings</h1>
					<p>Every change is saved at once</p>
				</div>
				<Button onClick={() => setResetting(true)}>Reset to defaults…</Button>
			</header>
			{error && error.field === null && (
				<p className="field-error" role="alert">
					{error.message}
				</p>
			)}
			<div className="settings">
				<section>
					<header>
						<h2>Player</h2>
						<p>Who you are in offline mode, until Frost can sign you in with Microsoft.</p>
					</header>
					<div className="panel">
						<Field
							label="Player name"
							help={settings.player_name || 'None chosen. Frost asks before the first game.'}
						>
							{({ id }) => (
								<Button id={id} onClick={() => choosePlayer(true)}>
									{settings.player_name ? 'Change name…' : 'Choose a name…'}
								</Button>
							)}
						</Field>
					</div>
				</section>
				<section>
					<header>
						<h2>New instances</h2>
						<p>What a new instance starts with. Existing ones are not changed.</p>
						<CatalogHint />
					</header>
					<div className="panel">
					<Field label="Minecraft version" error={errorFor('default_minecraft_version')}>
						{(ids) => (
							<Select
								{...ids}
								value={settings.default_minecraft_version}
								onChange={(event) => void saveGame({ default_minecraft_version: event.target.value })}
							>
								<VersionOptions current={settings.default_minecraft_version} />
							</Select>
						)}
					</Field>
					<Field label="Show snapshots" help="Test versions of Minecraft, in every version list.">
						{({ id }) => (
							<Switch
								id={id}
								checked={settings.show_snapshots}
								onChange={(value) => void save({ show_snapshots: value })}
							/>
						)}
					</Field>
					<Field label="Mod loader" error={errorFor('default_loader')}>
						{(ids) => (
							<Select
								{...ids}
								value={settings.default_loader}
								onChange={(event) => void saveGame({ default_loader: event.target.value as Loader })}
							>
								{LOADERS.map((loader) => (
									<option
										key={loader.id}
										value={loader.id}
										disabled={!loaderExists(catalog, settings.default_minecraft_version, loader.id)}
									>
										{loader.label}
									</option>
								))}
							</Select>
						)}
					</Field>
					<Field
						label="Frost modules"
						help={
							settings.default_minecraft_version === catalog.frost_version &&
							frostWorks(catalog, settings.default_minecraft_version, settings.default_loader)
								? 'On for new instances that can run them.'
								: `No effect with the choices above: they need Fabric on ${catalog.frost_version}.`
						}
					>
						{({ id }) => (
							<Switch
								id={id}
								checked={settings.default_frost_integration}
								onChange={(value) => void save({ default_frost_integration: value })}
							/>
						)}
					</Field>
					<Field label="Memory" error={errorFor('default_memory_mb')}>
						{({ id }) => (
							<MemoryControl
								id={id}
								value={memory}
								onChange={setMemory}
								onCommit={(value) => {
									if (value !== settings.default_memory_mb) void save({ default_memory_mb: value });
								}}
							/>
						)}
					</Field>
					</div>
				</section>
				<section>
					<header>
						<h2>Files</h2>
						<p>Where Frost finds Java and keeps your instances.</p>
					</header>
					<div className="panel">
					<Field
						label="Java"
						help={
							settings.default_java_path ? (
								<span className="path">{settings.default_java_path}</span>
							) : (
								'None chosen. Frost finds or downloads the right one for each version.'
							)
						}
						error={errorFor('default_java_path')}
					>
						{({ id }) => (
							<div className="buttons">
								<Button
									id={id}
									onClick={async () => {
										const path = await api.pickJava();
										if (path) await save({ default_java_path: path });
									}}
								>
									Choose Java…
								</Button>
								{settings.default_java_path && (
									<Button look="quiet" onClick={() => void save({ default_java_path: null })}>
										Clear
									</Button>
								)}
							</div>
						)}
					</Field>
					<Field
						label="Folder for instances"
						help={
							<>
								<span className="path">{settings.data_dir}</span>
								<br />
								Existing instances and their shared game files stay where they are.
							</>
						}
						error={errorFor('data_dir')}
					>
						{({ id }) => (
							<Button
								id={id}
								onClick={async () => {
									const path = await api.pickDataDir();
									if (path) await save({ data_dir: path });
								}}
							>
								Choose folder…
							</Button>
						)}
					</Field>
					</div>
				</section>
				<section>
					<header>
						<h2>Motion and window</h2>
						<p>How the launcher moves and opens.</p>
					</header>
					<div className="panel">
					<Field label="Moving banners and snow" help="Pauses when you use another window.">
						{({ id }) => (
							<Switch
								id={id}
								checked={settings.ambient_motion}
								onChange={(value) => void save({ ambient_motion: value })}
							/>
						)}
					</Field>
					<Field label="Reduce motion" help="Turns off transitions, moving banners and snow.">
						{({ id }) => (
							<Segments
								id={id}
								label="Reduce motion"
								value={settings.reduced_motion}
								options={REDUCE_MOTION}
								onChange={(value) => void save({ reduced_motion: value })}
							/>
						)}
					</Field>
					<Field label="Remember window size and position">
						{({ id }) => (
							<Switch
								id={id}
								checked={settings.remember_window}
								onChange={(value) => void save({ remember_window: value })}
							/>
						)}
					</Field>
					</div>
				</section>
			</div>
			{resetting && (
				<Dialog narrow title="Reset all settings?" onClose={() => setResetting(false)}>
					<div className="dialog-body">
						<p>
							Every setting on this page except your player name goes back to its default. Your
							instances are not changed.
						</p>
					</div>
					<footer>
						<Button look="quiet" autoFocus onClick={() => setResetting(false)}>
							Cancel
						</Button>
						<Button look="danger" onClick={reset}>
							Reset settings
						</Button>
					</footer>
				</Dialog>
			)}
		</>
	);
}
