// What browsing and the installed files have in common.
import { useEffect, useState } from 'react';
import { api, type ContentKind, type Contents, type NativeStatus, toAppError } from '../../api';
import { isOpen } from '../../lib/rules';
import { app } from '../../state';

const STATUS: Record<NativeStatus, string> = {
	verified: 'Verified',
	experimental: 'Experimental',
	untested: 'Untested',
	incompatible: 'Incompatible',
};

/** How a mod does in Frost Native. The reason shows on hover and in the details. */
export function StatusTag({ status, note }: { status: NativeStatus; note: string | null }) {
	return (
		<span className="state" data-status={status} title={note ?? undefined}>
			{STATUS[status]}
		</span>
	);
}

/** The files of an instance. They are read again after every task that changed them. */
export function useContents(id: string | undefined, kind: ContentKind) {
	const [contents, setContents] = useState<Contents | null>(null);
	const [error, setError] = useState<string | null>(null);
	const [visit, setVisit] = useState(0);
	const done = app.use((state) =>
		state.tasks
			.filter((task) => task.instance_id === id && !isOpen(task))
			.map((task) => `${task.id}:${task.finished_at}`)
			.join(),
	);
	useEffect(() => {
		if (!id || kind === 'modpack') return;
		let current = true;
		api.installedContent(id, kind).then(
			(found) => {
				if (!current) return;
				setContents(found);
				setError(null);
			},
			(problem: unknown) => {
				if (current) setError(toAppError(problem).message);
			},
		);
		return () => {
			current = false;
		};
	}, [id, kind, visit, done]);
	return { contents, error, refresh: () => setVisit((count) => count + 1) };
}
