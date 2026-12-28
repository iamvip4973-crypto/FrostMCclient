import { ArrowLeft } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import {
	api,
	type ContentKind,
	type Contents,
	type Project,
	type ProjectPage,
	type Release,
	toAppError,
} from '../../api';
import { type Block, parseMarkdown } from '../../lib/markdown';
import { contentBlocked, formatAge, formatCount, isNative, isOpen, loaderLabel } from '../../lib/rules';
import { addModpack, app, attempt, useActiveInstance } from '../../state';
import { Button, Select } from '../../ui/controls';
import { Icon } from './Browse';
import { StatusTag } from './shared';

const CHANNEL: Record<Release['channel'], string> = { release: '', beta: ' (beta)', alpha: ' (alpha)' };

interface Props {
	project: Project;
	kind: ContentKind;
	contents: Contents | null;
	onBack: () => void;
}

export function ProjectView({ project, kind, contents, onBack }: Props) {
	const catalog = app.use((state) => state.catalog);
	const active = useActiveInstance();
	const target = kind === 'modpack' ? undefined : active;
	const [page, setPage] = useState<ProjectPage | null>(null);
	const [error, setError] = useState<string | null>(null);
	const [release, setRelease] = useState('');
	const [starting, setStarting] = useState(false);
	const working = app.use((state) =>
		state.tasks.some(
			(task) => isOpen(task) && task.instance_id === target?.id && task.subject === project.title,
		),
	);

	useEffect(() => {
		let current = true;
		setPage(null);
		setError(null);
		setRelease('');
		api.project(project.source, project.id, kind, target?.id ?? null).then(
			(found) => {
				if (current) setPage(found);
			},
			(problem: unknown) => {
				if (current) setError(toAppError(problem).message);
			},
		);
		return () => {
			current = false;
		};
	}, [project.source, project.id, kind, target?.id]);

	const blocks = useMemo(() => parseMarkdown(page?.body ?? ''), [page]);
	const installed = contents?.files.find((file) => file.project === project.id);
	// A finished one if there is one, like the backend chooses.
	const best = page?.releases.find((one) => one.channel === 'release') ?? page?.releases[0];
	const chosen = page?.releases.find((one) => one.id === release) ?? best;
	const same = installed !== undefined && installed.version === chosen?.number;
	const native = kind === 'mod' && target !== undefined && isNative(catalog, target);

	let blocked: string | null = null;
	if (kind !== 'modpack' && !target) blocked = 'Create an instance first. Then this can be installed into it.';
	else if (target) blocked = contentBlocked(kind, target);
	if (!blocked && page && !chosen && target) {
		const loader = kind === 'mod' ? ` with ${loaderLabel(target.loader)}` : '';
		blocked = `There is no version for Minecraft ${target.minecraft_version}${loader}.`;
	}

	const install = async () => {
		if (!chosen) return;
		setStarting(true);
		if (target) {
			const change = { do: 'add', kind, project: project.id, release: chosen.id } as const;
			await attempt(() => api.changeContent(target.id, project.title, change));
		} else {
			await addModpack(() => api.installModpack(chosen.id));
		}
		setStarting(false);
	};

	let label = target ? `Install in ${target.name}` : 'Install as a new instance';
	if (installed) label = same ? 'Installed' : `Change to ${chosen?.number ?? ''}`;
	if (working) label = 'Installing…';
	return (
		<article className="project">
			<Button look="quiet" onClick={onBack}>
				<ArrowLeft />
				Back to the results
			</Button>
			<header>
				<Icon project={project} />
				<div>
					<h2>{project.title}</h2>
					<p className="quiet">by {project.author}</p>
				</div>
				<div className="project-install">
					{page && page.releases.length > 0 && (
						<Select
							aria-label="Version"
							value={chosen?.id ?? ''}
							onChange={(event) => setRelease(event.target.value)}
						>
							{page.releases.slice(0, 100).map((one) => (
								<option key={one.id} value={one.id}>
									{one.number}
									{CHANNEL[one.channel]}
									{kind === 'modpack' && ` for ${one.minecraft_versions.at(-1) ?? '?'}`}
								</option>
							))}
						</Select>
					)}
					<Button
						look="primary"
						disabled={!chosen || blocked !== null || working || starting || same}
						onClick={() => void install()}
					>
						{label}
					</Button>
				</div>
			</header>
			{blocked && <p className="notice">{blocked}</p>}
			{native && (
				<p className="notice">
					<StatusTag status={project.native[0]} note={null} /> {project.native[1]}
				</p>
			)}
			{kind === 'shader' && !blocked && (
				<p className="notice">
					{target && isNative(catalog, target)
						? 'Turn it on in the game, under Settings and Shaders. It needs a strong graphics card, and some packs do not work yet.'
						: 'Shader packs need the mod Iris. You find it under Mods.'}
				</p>
			)}
			{error && (
				<p className="notice" role="alert">
					{error}
				</p>
			)}
			<div className="project-columns">
				<div className="project-text">
					<p className="lead">{project.summary}</p>
					{page && page.gallery.length > 0 && (
						<ul className="gallery" aria-label="Pictures">
							{page.gallery.map((shot) => (
								<li key={shot.url}>
									<img src={shot.url} alt={shot.title} loading="lazy" />
								</li>
							))}
						</ul>
					)}
					{!page && !error && (
						<p className="quiet" role="status">
							Loading the page…
						</p>
					)}
					<Description blocks={blocks} />
				</div>
				<dl>
					<div>
						<dt>Downloads</dt>
						<dd>{formatCount(project.downloads)}</dd>
					</div>
					<div>
						<dt>Updated</dt>
						<dd>{formatAge(Date.parse(project.updated))}</dd>
					</div>
					{page && (
						<>
							<div>
								<dt>Licence</dt>
								<dd>{page.license.replace(/^LicenseRef-/, '').replaceAll('-', ' ') || 'Not stated'}</dd>
							</div>
							<div>
								<dt>Minecraft</dt>
								<dd>{finishedVersions(page.minecraft_versions).slice(0, 6).join(', ')}</dd>
							</div>
							{kind === 'mod' && (
								<div>
									<dt>Loaders</dt>
									<dd>{page.loaders.join(', ')}</dd>
								</div>
							)}
							<div>
								<dt>Page</dt>
								<dd>{page.address}</dd>
							</div>
						</>
					)}
				</dl>
			</div>
		</article>
	);
}

/** Without test versions, the newest first. */
function finishedVersions(all: string[]): string[] {
	const finished = all.filter((version) => /^\d+(\.\d+)+$/.test(version));
	return finished.sort((a, b) => b.localeCompare(a, 'en', { numeric: true }));
}

function Description({ blocks }: { blocks: Block[] }) {
	return (
		<div className="description">
			{blocks.map((block, index) => {
				// The text never changes, so its place is a fine key.
				const key = `${index}`;
				if (block.kind === 'picture') return <img key={key} src={block.url} alt={block.title} loading="lazy" />;
				if (block.kind === 'code') return <pre key={key}>{block.text}</pre>;
				const spans = block.spans.map((span, at) => (
					<span key={`${at}`} data-look={span.look}>
						{span.text}
					</span>
				));
				if (block.kind === 'heading') return <h3 key={key}>{spans}</h3>;
				return (
					<p key={key} className={block.kind === 'item' ? 'item' : undefined}>
						{spans}
					</p>
				);
			})}
		</div>
	);
}
