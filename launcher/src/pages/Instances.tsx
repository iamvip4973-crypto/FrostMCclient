import {
	Check,
	Copy,
	Download,
	FolderOpen,
	Pencil,
	Plus,
	Search,
	ShieldCheck,
	Trash2,
	Wrench,
} from 'lucide-react';
import { memo, useMemo, useState } from 'react';
import { api, type AppError, type Instance, type Loader, toAppError } from '../api';
import { BannerArt } from '../art/BannerArt';
import { bannerOf } from '../lib/banner';
import {
	canInstall,
	filterInstances,
	formatAge,
	formatDate,
	formatMemory,
	type InstanceSort,
	installStep,
	isOpen,
	isPlaying,
	LOADERS,
	loaderLabel,
	taskLine,
	frostLabel,
} from '../lib/rules';
import { navigate } from '../lib/router';
import { usePageState } from '../lib/store';
import { app, attempt, refreshInstances, showToast, startInstall, useGame, useTask } from '../state';
import { Button, Dialog, EmptyState, Select } from '../ui/controls';
import { percent, StateTag, TaskBar } from '../ui/install';
import { InstanceEditor } from './InstanceEditor';
import { PlayButtons } from './Play';

type Open = { kind: 'create' } | { kind: 'edit' | 'delete'; instance: Instance } | null;

export function Instances() {
	const instances = app.use((state) => state.instances);
	const activeId = app.use((state) => state.activeId);
	const [search, setSearch] = usePageState('instances.search', '');
	const [loader, setLoader] = usePageState<Loader | 'all'>('instances.loader', 'all');
	const [sort, setSort] = usePageState<InstanceSort>('instances.sort', 'modified');
	const [selectedId, setSelectedId] = usePageState<string | null>('instances.selected', activeId);
	const [open, setOpen] = useState<Open>(null);

	const visible = useMemo(
		() => filterInstances(instances, search, loader, sort),
		[instances, search, loader, sort],
	);
	const selected = visible.find((instance) => instance.id === selectedId) ?? visible[0];

	const createButton = (
		<Button look="primary" onClick={() => setOpen({ kind: 'create' })}>
			<Plus />
			New instance
		</Button>
	);

	return (
		<>
			<header className="page-header" data-tauri-drag-region>
				<div>
					<h1>Instances</h1>
					{instances.length > 0 && (
						<p>
							{instances.length} {instances.length === 1 ? 'setup' : 'setups'}, each with its own mods,
							worlds and settings
						</p>
					)}
				</div>
				{instances.length > 0 && createButton}
			</header>
			{instances.length === 0 ? (
				<EmptyState sprite="instance" title="No instances yet" action={createButton}>
					An instance is a separate Minecraft setup with its own version, mods, worlds and settings.
				</EmptyState>
			) : (
				<div className="instances">
					<div className="instances-list">
						<div className="toolbar">
							<label className="search">
								<Search />
								<input
									type="search"
									placeholder="Search instances"
									aria-label="Search instances"
									value={search}
									onChange={(event) => setSearch(event.target.value)}
								/>
							</label>
							<Select
								aria-label="Filter by mod loader"
								value={loader}
								onChange={(event) => setLoader(event.target.value as Loader | 'all')}
							>
								<option value="all">All loaders</option>
								{LOADERS.map((entry) => (
									<option key={entry.id} value={entry.id}>
										{entry.label}
									</option>
								))}
							</Select>
							<Select
								aria-label="Sort by"
								value={sort}
								onChange={(event) => setSort(event.target.value as InstanceSort)}
							>
								<option value="modified">Last changed</option>
								<option value="created">Newest</option>
								<option value="name">Name</option>
							</Select>
						</div>
						{visible.length === 0 ? (
							<p className="quiet no-match">
								No instance matches.{' '}
								<Button
									look="quiet"
									onClick={() => {
										setSearch('');
										setLoader('all');
									}}
								>
									Clear search
								</Button>
							</p>
						) : (
							<ul className="rows">
								{visible.map((instance) => (
									<InstanceRow
										key={instance.id}
										instance={instance}
										active={instance.id === activeId}
										selected={instance === selected}
										onSelect={setSelectedId}
									/>
								))}
							</ul>
						)}
					</div>
					{selected && (
						<InstanceDetails
							key={selected.id}
							instance={selected}
							active={selected.id === activeId}
							onEdit={() => setOpen({ kind: 'edit', instance: selected })}
							onDelete={() => setOpen({ kind: 'delete', instance: selected })}
							onDuplicated={setSelectedId}
						/>
					)}
				</div>
			)}
			{open?.kind === 'create' && (
				<InstanceEditor onClose={() => setOpen(null)} onSaved={(saved) => setSelectedId(saved.id)} />
			)}
			{open?.kind === 'edit' && <InstanceEditor instance={open.instance} onClose={() => setOpen(null)} />}
			{open?.kind === 'delete' && <DeleteDialog instance={open.instance} onClose={() => setOpen(null)} />}
		</>
	);
}

interface RowProps {
	instance: Instance;
	active: boolean;
	selected: boolean;
	onSelect: (id: string) => void;
}

const InstanceRow = memo(function InstanceRow({ instance, active, selected, onSelect }: RowProps) {
	return (
		<li>
			<button type="button" aria-pressed={selected} onClick={() => onSelect(instance.id)}>
				<BannerArt banner={bannerOf(instance)} />
				<span className="row-text">
					<strong>{instance.name}</strong>
					{active && <span className="tag">Active</span>}
				</span>
				<span className="row-text">
					<span>
						{loaderLabel(instance.loader)} {instance.minecraft_version}
					</span>
					{instance.install_state === 'not_installed' ? (
						<span>{formatAge(instance.modified_at)}</span>
					) : (
						<StateTag instance={instance} />
					)}
				</span>
			</button>
		</li>
	);
});

interface DetailsProps {
	instance: Instance;
	active: boolean;
	onEdit: () => void;
	onDelete: () => void;
	onDuplicated: (id: string) => void;
}

function InstanceDetails({ instance, active, onEdit, onDelete, onDuplicated }: DetailsProps) {
	const catalog = app.use((state) => state.catalog);
	const defaultJava = app.use((state) => state.settings.default_java_path);
	const [duplicating, setDuplicating] = useState(false);
	const task = useTask(instance.id);
	const game = useGame(instance.id);
	const busy = (task !== undefined && isOpen(task)) || (game !== undefined && isPlaying(game));
	// In the other states the choices may have changed, and then this describes the old files.
	const installed = ['installed', 'repair_required'].includes(instance.install_state)
		? instance.installed
		: null;

	const duplicate = async () => {
		setDuplicating(true);
		await attempt(async () => {
			const copy = await api.duplicateInstance(instance.id);
			await refreshInstances();
			onDuplicated(copy.id);
			showToast(`Created ${copy.name}.`);
		});
		setDuplicating(false);
	};

	const facts: [string, string][] = [
		[frostLabel(catalog, instance.minecraft_version), instance.frost_integration ? 'On' : 'Off'],
		['Memory', formatMemory(instance.memory_mb)],
		[
			'Java',
			installed
				? (installed.java ?? `Needs Java ${installed.java_major}`) + (installed.java_managed ? ' from Mojang' : '')
				: (instance.java_path ?? defaultJava ?? 'Chosen when installing'),
		],
		...(installed?.loader_version
			? [['Fabric Loader', installed.loader_version] as [string, string]]
			: []),
		...(installed ? [['Installed', formatDate(installed.installed_at)] as [string, string]] : []),
		['Created', formatDate(instance.created_at)],
		['Last changed', formatDate(instance.modified_at)],
		['Last played', instance.last_played_at ? formatDate(instance.last_played_at) : 'Never'],
	];
	return (
		<section className="details" aria-label={instance.name}>
			<header>
				<BannerArt banner={bannerOf(instance)} />
				<h2>{instance.name}</h2>
				<p>
					{loaderLabel(instance.loader)} {instance.minecraft_version}
				</p>
			</header>
			<InstallPanel instance={instance} />
			<div className="details-actions">
				<Button
					disabled={active}
					onClick={() =>
						attempt(async () => {
							await api.activateInstance(instance.id);
							await refreshInstances();
						})
					}
				>
					<Check />
					{active ? 'Active instance' : 'Set as active'}
				</Button>
				<Button onClick={onEdit}>
					<Pencil />
					Edit
				</Button>
				<Button disabled={duplicating || busy} onClick={duplicate}>
					<Copy />
					{duplicating ? 'Copying…' : 'Duplicate'}
				</Button>
				<Button onClick={() => attempt(() => api.openInstanceFolder(instance.id))}>
					<FolderOpen />
					Open folder
				</Button>
				<Button look="danger" disabled={busy} onClick={onDelete}>
					<Trash2 />
					Delete
				</Button>
			</div>
			<dl>
				{facts.map(([term, value]) => (
					<div key={term}>
						<dt>{term}</dt>
						<dd>{value}</dd>
					</div>
				))}
				<div className="folder">
					<dt>Folder</dt>
					<dd>{instance.directory}</dd>
				</div>
			</dl>
		</section>
	);
}

const STEP_ICON = { install: Download, repair: Wrench, check: ShieldCheck };

/** Where the installation stands and the next step. */
function InstallPanel({ instance }: { instance: Instance }) {
	const task = useTask(instance.id);
	if (task && isOpen(task)) {
		return (
			<div className="install">
				<p className="install-state">
					<strong>{task.kind === 'check' ? 'Checking files' : 'Installing'}</strong>
					<span>{percent(task)}</span>
				</p>
				<TaskBar task={task} />
				<p className="quiet">{taskLine(task)}</p>
				<Button onClick={() => navigate('downloads')}>Show in Downloads</Button>
			</div>
		);
	}
	const step = installStep(instance);
	const Icon = step && STEP_ICON[step.kind];
	const installed = instance.install_state === 'installed';
	return (
		<div className="install">
			<p className="install-state">
				<StateTag instance={instance} />
			</p>
			{instance.install_error && <p className="install-error">{instance.install_error}</p>}
			{installed && instance.installed?.java === null && (
				<p className="install-error">
					This version needs Java {instance.installed.java_major}, which Frost can't download. Install it
					and choose it under Edit.
				</p>
			)}
			{!canInstall(instance.loader) && (
				<p className="quiet">Frost can't install {loaderLabel(instance.loader)} yet. Fabric and vanilla work.</p>
			)}
			<PlayButtons instance={instance} />
			{step && Icon && (
				<Button
					look={installed ? 'plain' : 'primary'}
					onClick={() => void startInstall(step.kind, instance.id)}
				>
					<Icon />
					{step.label}
				</Button>
			)}
		</div>
	);
}

function DeleteDialog({ instance, onClose }: { instance: Instance; onClose: () => void }) {
	const [keepFiles, setKeepFiles] = useState(false);
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<AppError | null>(null);

	const remove = async () => {
		setBusy(true);
		try {
			await api.deleteInstance(instance.id, keepFiles);
			await refreshInstances();
			showToast(
				keepFiles
					? `Removed ${instance.name}. Its folder is still on disk.`
					: `Moved ${instance.name} to the Recycle Bin.`,
			);
			onClose();
		} catch (problem) {
			setError(toAppError(problem));
			setBusy(false);
		}
	};

	return (
		<Dialog narrow title={`Delete ${instance.name}?`} onClose={onClose}>
			<div className="dialog-body">
				<p>
					{keepFiles
						? 'Frost forgets this instance. Its folder stays where it is.'
						: 'Its folder, with all worlds, mods and settings, moves to the Recycle Bin.'}
				</p>
				<p className="path">{instance.directory}</p>
				<label className="check">
					<input
						type="checkbox"
						checked={keepFiles}
						onChange={(event) => setKeepFiles(event.target.checked)}
					/>
					Keep the files on disk
				</label>
				{error && (
					<p className="field-error" role="alert">
						{error.message}
					</p>
				)}
			</div>
			<footer>
				<Button look="quiet" autoFocus onClick={onClose}>
					Cancel
				</Button>
				<Button look="danger" disabled={busy} onClick={remove}>
					{keepFiles ? 'Remove instance' : 'Delete instance'}
				</Button>
			</footer>
		</Dialog>
	);
}
