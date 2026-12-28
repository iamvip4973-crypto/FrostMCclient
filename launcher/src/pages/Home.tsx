import { Plus } from 'lucide-react';
import { useId, useState } from 'react';
import { api, type Instance, type Loader } from '../api';
import { FrostScene } from '../art/FrostScene';
import { BannerArt } from '../art/BannerArt';
import { bannerOf, HOME_BANNER } from '../lib/banner';
import { navigate } from '../lib/router';
import {
	formatAge,
	formatMemory,
	isPlaying,
	LOADERS,
	loaderLabel,
	loaderStatus,
	toInput,
	withGame,
	frostLabel,
} from '../lib/rules';
import { app, attempt, refreshInstances, showToast, useActiveInstance, useGame } from '../state';
import { Button, Select } from '../ui/controls';
import { StateTag, VersionOptions } from '../ui/install';
import { InstanceEditor } from './InstanceEditor';
import { GameNote, MainAction } from './Play';

export function Home() {
	const active = useActiveInstance();
	const [creating, setCreating] = useState(false);

	return (
		<>
			<section className="hero" aria-label="Play">
				<FrostScene banner={active ? bannerOf(active) : HOME_BANNER} />
				{active ? (
					<LaunchBar instance={active} />
				) : (
					<div className="launch">
						<div className="launch-title">
							<h1>Set up your first instance</h1>
							<p>Choose a Minecraft version, a mod loader and a banner.</p>
						</div>
						<Button look="primary" className="big" onClick={() => setCreating(true)}>
							<Plus />
							Create instance
						</Button>
					</div>
				)}
			</section>
			<div className="home-columns">
				<RecentlyPlayed />
				<News />
			</div>
			{creating && <InstanceEditor onClose={() => setCreating(false)} />}
		</>
	);
}

function LaunchBar({ instance }: { instance: Instance }) {
	const catalog = app.use((state) => state.catalog);
	const instances = app.use((state) => state.instances);
	const ids = useId();
	const game = useGame(instance.id);
	// The files are in use, so version and loader have to stay as they are.
	const busy = instance.install_state === 'installing' || (game !== undefined && isPlaying(game));

	const changeGame = (change: { minecraft_version?: string; loader?: Loader }) =>
		attempt(async () => {
			const input = withGame(toInput(instance), catalog, change);
			await api.updateInstance(instance.id, input);
			await refreshInstances();
			const lost = [];
			if (!change.loader && input.loader !== instance.loader) {
				lost.push(`${loaderLabel(instance.loader)} has no build for ${input.minecraft_version}, so this instance is now vanilla.`);
			}
			if (instance.frost_integration && !input.frost_integration) {
				lost.push(frostLabel(catalog, instance.minecraft_version) + ' is off for this choice.');
			}
			if (lost.length > 0) showToast(lost.join(' '));
		});

	return (
		<div className="launch">
			<div className="launch-title">
				<h1>{instance.name}</h1>
				<p>
					{formatMemory(instance.memory_mb)} memory
					<span aria-hidden="true"> / </span>
					{frostLabel(catalog, instance.minecraft_version)} {instance.frost_integration ? 'on' : 'off'}
					<span aria-hidden="true"> / </span>
					<StateTag instance={instance} />
				</p>
			</div>
			<GameNote instance={instance} />
			<div className="launch-bar">
				<div className="launch-field wide">
					<label htmlFor={`${ids}-instance`}>Instance</label>
					<Select
						id={`${ids}-instance`}
						value={instance.id}
						onChange={(event) => {
							const { value } = event.target;
							void attempt(async () => {
								await api.activateInstance(value);
								await refreshInstances();
							});
						}}
					>
						{instances.map((entry) => (
							<option key={entry.id} value={entry.id}>
								{entry.name}
							</option>
						))}
					</Select>
				</div>
				<div className="launch-field">
					<label htmlFor={`${ids}-version`}>Minecraft</label>
					<Select
						id={`${ids}-version`}
						value={instance.minecraft_version}
						disabled={busy}
						onChange={(event) => void changeGame({ minecraft_version: event.target.value })}
					>
						<VersionOptions current={instance.minecraft_version} />
					</Select>
				</div>
				<div className="launch-field">
					<label htmlFor={`${ids}-loader`}>Mod loader</label>
					<Select
						id={`${ids}-loader`}
						value={instance.loader}
						disabled={busy}
						onChange={(event) => void changeGame({ loader: event.target.value as Loader })}
					>
						{LOADERS.map((loader) => {
							const status = loaderStatus(catalog, instance.minecraft_version, loader.id);
							return (
								<option key={loader.id} value={loader.id} disabled={status.state === 'unavailable'}>
									{loader.label}
									{status.state === 'unavailable' ? ` (no ${instance.minecraft_version} build)` : ''}
								</option>
							);
						})}
					</Select>
				</div>
				<MainAction instance={instance} />
			</div>
		</div>
	);
}

function RecentlyPlayed() {
	const instances = app.use((state) => state.instances);
	const played = instances
		.filter((instance) => instance.last_played_at !== null)
		.sort((a, b) => (b.last_played_at ?? 0) - (a.last_played_at ?? 0))
		.slice(0, 4);
	return (
		<section>
			<h2>Recently played</h2>
			{played.length === 0 ? (
				<p className="quiet">
					Nothing has been played through Frost yet. Instances appear here after their first start.
				</p>
			) : (
				<ul className="recent">
					{played.map((instance) => (
						<li key={instance.id}>
							<BannerArt banner={bannerOf(instance)} />
							<span>{instance.name}</span>
							<time>{formatAge(instance.last_played_at ?? 0)}</time>
						</li>
					))}
				</ul>
			)}
			<Button look="quiet" onClick={() => navigate('instances')}>
				{instances.length === 0
					? 'Go to instances'
					: `Manage ${instances.length} ${instances.length === 1 ? 'instance' : 'instances'}`}
			</Button>
		</section>
	);
}

function News() {
	const version = app.use((state) => state.info.version);
	return (
		<section>
			<h2>News and updates</h2>
			<p className="quiet">
				You have launcher {version}. Frost has no news feed or update check yet.
			</p>
			<h3>In this version</h3>
			<ul className="changes">
				<li>Play installed instances in offline mode, under a name you choose.</li>
				<li>Stop the game from here. It saves your world first.</li>
				<li>Read the game log while you play. After a crash, Frost shows the reason it found.</li>
				<li>Install Minecraft from Mojang's servers, with Fabric and the Frost modules if you like.</li>
			</ul>
		</section>
	);
}
