import { getCurrentWindow } from '@tauri-apps/api/window';
import {
	Boxes,
	Copy,
	Download,
	Gauge,
	House,
	type LucideIcon,
	Minus,
	Package,
	Palette,
	Puzzle,
	Settings as SettingsIcon,
	Square,
	Sun,
	UserRound,
	X,
} from 'lucide-react';
import { m } from 'motion/react';
import { useEffect, useRef, useState } from 'react';
import { Logo, LogoMark } from '../art/BrandLogo';
import { navigate, type Route, ROUTES, useRoute } from '../lib/router';
import { OfflineNote } from '../pages/Play';
import { app, choosePlayer } from '../state';
import { Button } from '../ui/controls';

const GROUPS: { route: Route; label: string; icon: LucideIcon }[][] = [
	[
		{ route: 'home', label: 'Home', icon: House },
		{ route: 'instances', label: 'Instances', icon: Boxes },
	],
	[
		{ route: 'mods', label: 'Mods', icon: Puzzle },
		{ route: 'modpacks', label: 'Modpacks', icon: Package },
		{ route: 'shaders', label: 'Shaders', icon: Sun },
		{ route: 'resource-packs', label: 'Resource packs', icon: Palette },
	],
	[
		{ route: 'performance', label: 'Performance', icon: Gauge },
		{ route: 'downloads', label: 'Downloads', icon: Download },
		{ route: 'settings', label: 'Settings', icon: SettingsIcon },
	],
];

export function Sidebar() {
	const current = useRoute();

	useEffect(() => {
		// Ctrl+1 to Ctrl+9 open the pages in the order they are listed.
		const onKey = (event: KeyboardEvent) => {
			const route = ROUTES[Number(event.key) - 1];
			if (!event.ctrlKey || event.altKey || event.shiftKey || !route) return;
			event.preventDefault();
			navigate(route);
		};
		window.addEventListener('keydown', onKey);
		return () => window.removeEventListener('keydown', onKey);
	}, []);

	return (
		<aside className="sidebar">
			<div className="brand" data-tauri-drag-region>
				<Logo className="brand-full" />
				<LogoMark className="brand-mark" />
			</div>
			<nav aria-label="Pages">
				{GROUPS.map((group) => (
					<ul key={group[0].route}>
						{group.map(({ route, label, icon: Icon }) => (
							<li key={route}>
								<a
									href={`#/${route}`}
									title={label}
									aria-current={current === route ? 'page' : undefined}
									draggable={false}
								>
									{current === route && (
										<m.i
											className="nav-marker"
											layoutId="nav-marker"
											transition={{ duration: 0.18, ease: 'easeOut' }}
										/>
									)}
									<Icon />
									<span>{label}</span>
								</a>
							</li>
						))}
					</ul>
				))}
			</nav>
			<Account />
		</aside>
	);
}

function Account() {
	const version = app.use((state) => state.info?.version);
	const player = app.use((state) => state.settings.player_name);
	const panel = useRef<HTMLDivElement>(null);
	return (
		<div className="account">
			<button type="button" popoverTarget="account-panel" title="Account">
				<UserRound />
				<span>{player || 'Offline mode'}</span>
			</button>
			<div id="account-panel" popover="auto" ref={panel}>
				<h2>{player ? `Offline as ${player}` : 'Offline mode'}</h2>
				<OfflineNote />
				<Button
					onClick={() => {
						panel.current?.hidePopover();
						choosePlayer(true);
					}}
				>
					{player ? 'Change name…' : 'Choose a name…'}
				</Button>
			</div>
			<p className="version">Launcher {version}</p>
		</div>
	);
}

const appWindow = getCurrentWindow();

export function WindowControls() {
	const [maximized, setMaximized] = useState(false);
	useEffect(() => {
		const update = () => void appWindow.isMaximized().then(setMaximized);
		update();
		window.addEventListener('resize', update);
		return () => window.removeEventListener('resize', update);
	}, []);
	return (
		<div className="titlebar" data-tauri-drag-region>
			<button type="button" aria-label="Minimize" onClick={() => void appWindow.minimize()}>
				<Minus />
			</button>
			<button
				type="button"
				aria-label={maximized ? 'Restore' : 'Maximize'}
				onClick={() => void appWindow.toggleMaximize()}
			>
				{maximized ? <Copy className="restore" /> : <Square className="maximize" />}
			</button>
			<button type="button" className="close" aria-label="Close" onClick={() => void appWindow.close()}>
				<X />
			</button>
		</div>
	);
}
