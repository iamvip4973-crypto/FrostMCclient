import { FolderOpen, RefreshCw, Trash2, Undo2 } from 'lucide-react';
import { useState } from 'react';
import { api, type ContentKind, type ContentUpdate, type InstalledFile } from '../../api';
import { navigate } from '../../lib/router';
import { formatBytes } from '../../lib/rules';
import { attempt, showToast, useActiveInstance } from '../../state';
import { Button, Dialog, EmptyState, Switch } from '../../ui/controls';
import type { KindInfo } from '../Discover';
import { StatusTag, useContents } from './shared';

const FOLDER = { mod: 'mods', shader: 'shaderpacks', resourcepack: 'resourcepacks', modpack: '' };

export function Installed({ kind, info }: { kind: ContentKind; info: KindInfo }) {
	const active = useActiveInstance();
	const { contents, error, refresh } = useContents(active?.id, kind);
	/** For one instance: a switch of it makes them old. */
	const [updates, setUpdates] = useState<{ id: string; list: ContentUpdate[] } | null>(null);
	const [looking, setLooking] = useState(false);
	/** A file that others need, and who they are. */
	const [asking, setAsking] = useState<{ file: InstalledFile; needed: string[] } | null>(null);

	if (!active) {
		return (
			<EmptyState
				sprite={kind}
				title="No active instance"
				action={<Button onClick={() => navigate('instances')}>Go to instances</Button>}
			>
				Installed {info.many} belong to an instance. Create one first.
			</EmptyState>
		);
	}
	if (error) {
		return (
			<EmptyState sprite={kind} title="Frost can't read this instance">
				{error}
			</EmptyState>
		);
	}
	if (!contents) return null;
	const { files, can_undo: canUndo } = contents;
	const waiting = (updates?.id === active.id ? updates.list : []).filter((update) =>
		files.some((file) => file.name.replace(/\.disabled$/, '') === update.file && file.version === update.from),
	);

	const look = async () => {
		setLooking(true);
		await attempt(async () => {
			const list = await api.contentUpdates(active.id);
			setUpdates({ id: active.id, list });
			const own = list.filter((update) => files.some((file) => file.name.startsWith(update.file)));
			if (own.length === 0) showToast(`All ${info.many} from Modrinth are up to date.`);
			// Files that were added by hand have names now.
			refresh();
		});
		setLooking(false);
	};
	const update = (list: ContentUpdate[]) =>
		attempt(() =>
			api.changeContent(active.id, list.length === 1 ? (list[0]?.title ?? null) : `${list.length} updates`, {
				do: 'update',
				files: list.map((one) => one.file),
			}),
		);
	const remove = (file: InstalledFile, force: boolean) =>
		attempt(async () => {
			const needed = await api.removeContent(active.id, kind, file.name, force);
			setAsking(needed.length > 0 ? { file, needed } : null);
			if (needed.length === 0) showToast(`Removed ${file.title}. Undo brings it back.`);
			refresh();
		});
	const flip = (file: InstalledFile, on: boolean) =>
		attempt(async () => {
			await api.switchContent(active.id, kind, file.name, on);
			refresh();
		});
	const undo = () =>
		attempt(async () => {
			await api.undoContent(active.id);
			showToast('The last change was taken back.');
			refresh();
		});

	return (
		<div className="installed">
			<div className="toolbar">
				<p>
					{files.length} {files.length === 1 ? info.one : info.many} in {active.name}
				</p>
				{canUndo && (
					<Button look="quiet" onClick={() => void undo()}>
						<Undo2 />
						Undo last change
					</Button>
				)}
				{files.length > 0 &&
					(waiting.length > 0 ? (
						<Button look="primary" onClick={() => void update(waiting)}>
							{waiting.length === 1 ? 'Install 1 update' : `Install ${waiting.length} updates`}
						</Button>
					) : (
						<Button disabled={looking} onClick={() => void look()}>
							<RefreshCw />
							{looking ? 'Looking…' : 'Look for updates'}
						</Button>
					))}
				<Button onClick={() => void attempt(() => api.openInstanceFolder(active.id))}>
					<FolderOpen />
					Open instance folder
				</Button>
			</div>
			{files.length === 0 ? (
				<EmptyState sprite={kind} title={`No ${info.many} in this instance`}>
					Find some under Browse, or put files in its {FOLDER[kind]} folder.
				</EmptyState>
			) : (
				<div className="installed-files">
					<table>
						<thead>
							<tr>
								<th>Name</th>
								<th>Version</th>
								<th className="number">Size</th>
								<th>On</th>
								<th aria-label="Remove" />
							</tr>
						</thead>
						<tbody>
							{files.map((file) => {
								const next = waiting.find((one) => one.file === file.name.replace(/\.disabled$/, ''));
								return (
									<tr key={file.name} data-off={!file.enabled || undefined}>
										<td>
											<strong>{file.title}</strong>
											{file.status && <StatusTag status={file.status} note={file.note} />}
											{file.title !== file.name && <small>{file.name}</small>}
											{file.problem && (
												<p className="file-problem" data-level={file.problem.level}>
													{file.problem.what} {file.problem.help}
												</p>
											)}
										</td>
										<td>
											{file.version || '–'}
											{next && (
												<Button look="quiet" onClick={() => void update([next])}>
													Update to {next.to}
												</Button>
											)}
										</td>
										<td className="number">{formatBytes(file.size_bytes)}</td>
										<td>
											<Switch
												label={`${file.title} is on`}
												checked={file.enabled}
												disabled={file.fixed}
												onChange={(on) => void flip(file, on)}
											/>
										</td>
										<td>
											{file.fixed ? (
												<small title="The installation of the instance needs it.">Part of Frost</small>
											) : (
												<button
													type="button"
													className="icon-button"
													aria-label={`Remove ${file.title}`}
													onClick={() => void remove(file, false)}
												>
													<Trash2 />
												</button>
											)}
										</td>
									</tr>
								);
							})}
						</tbody>
					</table>
				</div>
			)}
			{asking && (
				<Dialog title={`Remove ${asking.file.title}?`} narrow onClose={() => setAsking(null)}>
					<div className="dialog-body">
						<p>
							{asking.needed.join(', ')} {asking.needed.length === 1 ? 'needs' : 'need'} it, and the game may not
							start without it.
						</p>
					</div>
					<footer>
						<Button onClick={() => setAsking(null)}>Keep it</Button>
						<Button look="danger" onClick={() => void remove(asking.file, true)}>
							Remove anyway
						</Button>
					</footer>
				</Dialog>
			)}
		</div>
	);
}
