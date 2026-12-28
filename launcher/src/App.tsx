import { domMax, LazyMotion, m, MotionConfig } from 'motion/react';
import { useEffect, useLayoutEffect, useRef } from 'react';
import type { AppError } from './api';
import { Logo } from './art/BrandLogo';
import { type Route, useRoute } from './lib/router';
import { Discover } from './pages/Discover';
import { Downloads } from './pages/Downloads';
import { Home } from './pages/Home';
import { Instances } from './pages/Instances';
import { Performance } from './pages/Performance';
import { PlayDialogs } from './pages/Play';
import { Settings } from './pages/Settings';
import { Sidebar, WindowControls } from './shell/Shell';
import { app, showToast } from './state';
import { Toasts } from './ui/controls';

const PAGES: Record<Route, () => React.ReactNode> = {
	home: () => <Home />,
	instances: () => <Instances />,
	mods: () => <Discover kind="mod" />,
	modpacks: () => <Discover kind="modpack" />,
	shaders: () => <Discover kind="shader" />,
	'resource-packs': () => <Discover kind="resourcepack" />,
	performance: () => <Performance />,
	downloads: () => <Downloads />,
	settings: () => <Settings />,
};

const scrollPositions = new Map<Route, number>();

export function App() {
	const route = useRoute();
	const reducedMotion = app.use((state) => state.settings.reduced_motion);
	const notice = app.use((state) => state.info.notice);

	// CSS transitions read this attribute; Motion reads MotionConfig below.
	useLayoutEffect(() => {
		document.documentElement.dataset.motion = reducedMotion;
	}, [reducedMotion]);

	useEffect(() => {
		if (notice) showToast(notice, 'error');
	}, [notice]);

	return (
		<LazyMotion features={domMax} strict>
			<MotionConfig
				reducedMotion={{ system: 'user', on: 'always', off: 'never' }[reducedMotion] as 'user'}
			>
				<div className="shell">
					<Sidebar />
					<Page key={route} route={route} />
					<WindowControls />
				</div>
				<PlayDialogs />
				<Toasts />
			</MotionConfig>
		</LazyMotion>
	);
}

/** One page. Keyed by route, so each visit fades in and gets its scroll position back. */
function Page({ route }: { route: Route }) {
	const ref = useRef<HTMLElement>(null);
	useLayoutEffect(() => {
		const element = ref.current;
		if (!element) return;
		element.scrollTop = scrollPositions.get(route) ?? 0;
		return () => void scrollPositions.set(route, element.scrollTop);
	}, [route]);
	return (
		<m.main
			ref={ref}
			className={`page page-${route}`}
			initial={{ opacity: 0, y: 6 }}
			animate={{ opacity: 1, y: 0 }}
			transition={{ duration: 0.14, ease: 'easeOut' }}
		>
			{PAGES[route]()}
		</m.main>
	);
}

/** Shown instead of the launcher when its own data cannot be opened. */
export function StartupFailure({ error }: { error: AppError }) {
	return (
		<div className="shell failure">
			<main className="page" role="alert">
				<Logo className="brand-full" />
				<h1>Frost couldn't start</h1>
				<p>{error.message}</p>
				<p>Your instances and worlds were not changed.</p>
			</main>
			<WindowControls />
		</div>
	);
}
