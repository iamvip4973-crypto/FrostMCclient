import { Search } from 'lucide-react';
import { type FormEvent, useEffect, useState } from 'react';
import {
	api,
	type AppError,
	type ContentKind,
	type ContentQuery,
	type ContentSort,
	type ContentSource,
	type Loader,
	type Project,
	type SearchResults,
	toAppError,
} from '../../api';
import { formatAge, formatCount, isNative, loaderExists, loaderLabel, LOADERS } from '../../lib/rules';
import { usePageState } from '../../lib/store';
import { app, useActiveInstance } from '../../state';
import { Button, EmptyState, Segments, Select, Switch } from '../../ui/controls';
import type { KindInfo } from '../Discover';
import { ProjectView } from './ProjectView';
import { StatusTag, useContents } from './shared';

interface Filters {
	source: ContentSource;
	category: string | null;
	/** Only what fits the active instance. Otherwise version and loader count. */
	fits: boolean;
	version: string | null;
	loader: Loader | null;
	sort: ContentSort;
}

const NO_FILTERS: Filters = {
	source: 'modrinth',
	category: null,
	fits: true,
	version: null,
	loader: null,
	sort: 'relevance',
};

/** The last answers, so that coming back to a page asks nothing again. */
const answers = new Map<string, SearchResults>();

export function Browse({ kind, info }: { kind: ContentKind; info: KindInfo }) {
	const catalog = app.use((state) => state.catalog);
	const active = useActiveInstance();
	const { contents } = useContents(active?.id, kind);
	const [text, setText] = usePageState(`${kind}.text`, '');
	/** The text that was searched for, which is not always the one in the field. */
	const [asked, setAsked] = usePageState(`${kind}.asked`, '');
	const [filters, setFilters] = usePageState<Filters>(`${kind}.filters`, NO_FILTERS);
	const [page, setPage] = usePageState(`${kind}.page`, 0);
	const [selected, setSelected] = usePageState<Project | null>(`${kind}.selected`, null);
	const [again, setAgain] = useState(0);
	const [answer, setAnswer] = useState<{ key: string; results?: SearchResults; error?: AppError } | null>(null);

	// A modpack makes an instance of its own, so the active one does not matter.
	const fits = filters.fits && active !== undefined && kind !== 'modpack';
	const loader = fits ? active.loader : filters.loader;
	const query: ContentQuery = {
		source: filters.source,
		kind,
		text: asked,
		category: filters.category,
		minecraft_version: fits ? active.minecraft_version : filters.version,
		loader: info.loaders && loader !== 'vanilla' ? loader : null,
		sort: filters.sort,
		page,
	};
	const key = JSON.stringify(query);

	useEffect(() => {
		const known = answers.get(key);
		if (known) {
			setAnswer({ key, results: known });
			return;
		}
		let current = true;
		api.searchContent(JSON.parse(key) as ContentQuery).then(
			(results) => {
				if (answers.size > 50) answers.clear();
				answers.set(key, results);
				if (current) setAnswer({ key, results });
			},
			(problem: unknown) => {
				if (current) setAnswer({ key, error: toAppError(problem) });
			},
		);
		return () => {
			current = false;
		};
	}, [key, again]);

	const change = (part: Partial<Filters>) => {
		const next = { ...filters, ...part };
		if (next.version && next.loader && !loaderExists(catalog, next.version, next.loader)) {
			next.loader = null;
		}
		setFilters(next);
		setPage(0);
	};
	const search = (event: FormEvent) => {
		event.preventDefault();
		setAsked(text.trim());
		setPage(0);
		setAgain(again + 1);
	};

	if (selected) {
		return <ProjectView project={selected} kind={kind} contents={contents} onBack={() => setSelected(null)} />;
	}

	const native = kind === 'mod' && active !== undefined && isNative(catalog, active);
	const waiting = answer?.key !== key;
	const results = answer?.results;
	const error = waiting ? undefined : answer?.error;
	const pages = results ? Math.ceil(results.total / results.per_page) : 0;
	return (
		<form className="discover" onSubmit={search}>
			<aside className="filters" aria-label="Filters">
				<Segments
					label="Source"
					value={filters.source}
					options={[
						{ value: 'modrinth', label: 'Modrinth' },
						{ value: 'curseforge', label: 'CurseForge' },
					]}
					onChange={(source) => change({ source })}
				/>
				{kind !== 'modpack' && active && (
					<div className="filter-switch">
						<label htmlFor="fits">
							Only for {active.name}
							<small>
								{active.minecraft_version}
								{info.loaders && `, ${loaderLabel(active.loader)}`}
							</small>
						</label>
						<Switch id="fits" checked={filters.fits} onChange={(on) => change({ fits: on })} />
					</div>
				)}
				{!fits && (
					<label>
						<span>Minecraft version</span>
						<Select
							value={filters.version ?? ''}
							onChange={(event) => change({ version: event.target.value || null })}
						>
							<option value="">Any version</option>
							{catalog.versions
								.filter((version) => version.kind === 'release')
								.map((version) => (
									<option key={version.id}>{version.id}</option>
								))}
						</Select>
					</label>
				)}
				{!fits && info.loaders && (
					<label>
						<span>Mod loader</span>
						<Select
							value={filters.loader ?? ''}
							onChange={(event) => change({ loader: (event.target.value || null) as Loader | null })}
						>
							<option value="">Any loader</option>
							{LOADERS.filter((entry) => entry.id !== 'vanilla').map((entry) => (
								<option
									key={entry.id}
									value={entry.id}
									disabled={filters.version !== null && !loaderExists(catalog, filters.version, entry.id)}
								>
									{entry.label}
								</option>
							))}
						</Select>
					</label>
				)}
				<fieldset>
					<legend>Category</legend>
					{[[null, 'All'] as const, ...Object.entries(info.categories)].map(([id, label]) => (
						<label key={label}>
							<input
								type="radio"
								name="category"
								checked={filters.category === id}
								onChange={() => change({ category: id })}
							/>
							{label}
						</label>
					))}
				</fieldset>
				<Button look="quiet" onClick={() => change(NO_FILTERS)}>
					Reset filters
				</Button>
			</aside>
			<div className="results" aria-busy={waiting}>
				<div className="toolbar">
					<label className="search">
						<Search />
						<input
							type="search"
							maxLength={100}
							placeholder={`Search ${info.many}`}
							aria-label={`Search ${info.many}`}
							value={text}
							onChange={(event) => setText(event.target.value)}
						/>
					</label>
					<Select
						aria-label="Sort by"
						value={filters.sort}
						onChange={(event) => change({ sort: event.target.value as ContentSort })}
					>
						<option value="relevance">Best match</option>
						<option value="downloads">Most downloads</option>
						<option value="updated">Recently updated</option>
						<option value="newest">Newest</option>
					</Select>
					<Button type="submit">Search</Button>
				</div>
				{error ? (
					<EmptyState
						sprite={kind}
						title={error.code === 'unavailable' ? 'Not connected' : 'The search did not work'}
						action={
							error.code !== 'unavailable' && <Button onClick={() => setAgain(again + 1)}>Try again</Button>
						}
					>
						{error.message}
					</EmptyState>
				) : !results ? (
					<p className="quiet" role="status">
						Searching…
					</p>
				) : results.found.length === 0 ? (
					<EmptyState sprite={kind} title={`No ${info.many} found`}>
						Try other words or fewer filters.
					</EmptyState>
				) : (
					<>
						<ul className="hits" data-waiting={waiting || undefined}>
							{results.found.map((project) => (
								<li key={project.id}>
									<button type="button" onClick={() => setSelected(project)}>
										<Icon project={project} />
										<span className="hit-text">
											<strong>{project.title}</strong>
											<span className="quiet"> by {project.author}</span>
											<span className="hit-summary">{project.summary}</span>
										</span>
										<span className="hit-facts">
											{contents?.files.some((file) => file.project === project.id) ? (
												<span className="state" data-state="installed">
													Installed
												</span>
											) : (
												native && <StatusTag status={project.native[0]} note={project.native[1]} />
											)}
											<span className="quiet">{formatCount(project.downloads)} downloads</span>
											<span className="quiet">{formatAge(Date.parse(project.updated))}</span>
										</span>
									</button>
								</li>
							))}
						</ul>
						<nav className="toolbar pages" aria-label="Pages">
							<p className="quiet">
								{results.total.toLocaleString('en')} {results.total === 1 ? info.one : info.many}
							</p>
							<Button disabled={page === 0} onClick={() => setPage(page - 1)}>
								Previous
							</Button>
							<span>
								{page + 1} of {pages}
							</span>
							<Button disabled={page + 1 >= pages} onClick={() => setPage(page + 1)}>
								Next
							</Button>
						</nav>
					</>
				)}
			</div>
		</form>
	);
}

/** The first letter stands in for a missing picture. */
export function Icon({ project }: { project: Project }) {
	const [broken, setBroken] = useState(false);
	return project.icon && !broken ? (
		<img className="icon" src={project.icon} alt="" loading="lazy" onError={() => setBroken(true)} />
	) : (
		<span className="icon" aria-hidden>
			{project.title.slice(0, 1)}
		</span>
	);
}
