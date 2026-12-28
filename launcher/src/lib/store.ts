import { useCallback, useState, useSyncExternalStore } from 'react';

export interface Store<T> {
	get: () => T;
	set: (change: Partial<T>) => void;
	/** Re-renders the component only when the selected value changes. */
	use: <S>(select: (state: T) => S) => S;
}

/** A minimal external store. Selectors must return a stored value, not a new object. */
export function createStore<T extends object>(initial: T): Store<T> {
	let state = initial;
	const listeners = new Set<() => void>();
	const subscribe = (listener: () => void) => {
		listeners.add(listener);
		return () => listeners.delete(listener);
	};
	return {
		get: () => state,
		set: (change) => {
			state = { ...state, ...change };
			for (const listener of listeners) listener();
		},
		use: (select) => useSyncExternalStore(subscribe, () => select(state)),
	};
}

const pageState = new Map<string, unknown>();

/**
 * Like useState, but the value is still there when the user comes back to the page.
 * Used for searches, filters and selections. Lasts until the launcher closes.
 */
export function usePageState<T>(key: string, initial: T): [T, (value: T) => void] {
	const [value, setValue] = useState<T>(() => (pageState.has(key) ? (pageState.get(key) as T) : initial));
	const update = useCallback(
		(next: T) => {
			pageState.set(key, next);
			setValue(next);
		},
		[key],
	);
	return [value, update];
}
