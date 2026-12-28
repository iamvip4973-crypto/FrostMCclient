import { useSyncExternalStore } from 'react';

export const ROUTES = [
	'home',
	'instances',
	'mods',
	'modpacks',
	'shaders',
	'resource-packs',
	'performance',
	'downloads',
	'settings',
] as const;

export type Route = (typeof ROUTES)[number];

export function parseRoute(hash: string): Route {
	const name = hash.replace(/^#\/?/, '');
	return ROUTES.find((route) => route === name) ?? 'home';
}

export const currentRoute = () => parseRoute(window.location.hash);

export function navigate(route: Route) {
	window.location.hash = `/${route}`;
}

const subscribe = (listener: () => void) => {
	window.addEventListener('hashchange', listener);
	return () => window.removeEventListener('hashchange', listener);
};

/** Routes live in the URL hash, so Alt+Left and the mouse back button work. */
export function useRoute(): Route {
	return useSyncExternalStore(subscribe, currentRoute);
}
