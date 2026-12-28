import { api, type ContentKind } from '../api';
import { usePageState } from '../lib/store';
import { addModpack } from '../state';
import { Button } from '../ui/controls';
import { Browse } from './discover/Browse';
import { Installed } from './discover/Installed';

export interface KindInfo {
	title: string;
	one: string;
	many: string;
	/** Modrinth category ids, with the names shown here. */
	categories: Record<string, string>;
	/** Shaders and resource packs do not depend on a mod loader. */
	loaders: boolean;
}

const KINDS: Record<ContentKind, KindInfo> = {
	mod: {
		title: 'Mods',
		one: 'mod',
		many: 'mods',
		loaders: true,
		categories: {
			optimization: 'Performance',
			utility: 'Utility',
			adventure: 'Adventure',
			decoration: 'Decoration',
			technology: 'Technology',
			magic: 'Magic',
			worldgen: 'World generation',
			library: 'Libraries',
		},
	},
	modpack: {
		title: 'Modpacks',
		one: 'modpack',
		many: 'modpacks',
		loaders: true,
		categories: {
			adventure: 'Adventure',
			challenging: 'Challenging',
			combat: 'Combat',
			lightweight: 'Lightweight',
			multiplayer: 'Multiplayer',
			optimization: 'Performance',
			quests: 'Quests',
			technology: 'Technology',
		},
	},
	shader: {
		title: 'Shaders',
		one: 'shader pack',
		many: 'shader packs',
		loaders: false,
		categories: {
			'vanilla-like': 'Close to vanilla',
			'semi-realistic': 'Semi-realistic',
			realistic: 'Realistic',
			fantasy: 'Fantasy',
			cartoon: 'Cartoon',
		},
	},
	resourcepack: {
		title: 'Resource packs',
		one: 'resource pack',
		many: 'resource packs',
		loaders: false,
		categories: {
			'vanilla-like': 'Close to vanilla',
			simplistic: 'Simple',
			realistic: 'Realistic',
			themed: 'Themed',
			combat: 'Combat',
			utility: 'Utility',
			tweaks: 'Tweaks',
		},
	},
};

export function Discover({ kind }: { kind: ContentKind }) {
	const info = KINDS[kind];
	const [tab, setTab] = usePageState<'browse' | 'installed'>(`${kind}.tab`, 'browse');
	return (
		<>
			<header className="page-header" data-tauri-drag-region>
				<h1>{info.title}</h1>
				<div className="tabs" role="tablist" aria-label={info.title}>
					{(kind === 'modpack' ? (['browse'] as const) : (['browse', 'installed'] as const)).map((name) => (
						<button
							key={name}
							type="button"
							role="tab"
							aria-selected={tab === name}
							onClick={() => setTab(name)}
						>
							{name === 'browse' ? 'Browse' : 'Installed'}
						</button>
					))}
				</div>
				{kind === 'modpack' && (
					<Button onClick={() => void addModpack(api.importModpack)}>Import a file…</Button>
				)}
			</header>
			{tab === 'browse' || kind === 'modpack' ? <Browse kind={kind} info={info} /> : <Installed kind={kind} info={info} />}
		</>
	);
}
