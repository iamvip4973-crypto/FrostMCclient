// Everything around a running game: starting, stopping, its log, and the offline player.
import { Copy, Download, FolderOpen, Play as PlayIcon, ScrollText, Square, Wrench } from 'lucide-react';
import { type FormEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { api, type AppError, type Game, type Instance, type LogLine, toAppError } from '../api';
import { navigate } from '../lib/router';
import { gameLine, installStep, isPlaying, loaderLabel, logText } from '../lib/rules';
import {
	app,
	attempt,
	choosePlayer,
	dialogs,
	play,
	saveSettings,
	showLog,
	showToast,
	startInstall,
	useGame,
	useTask,
} from '../state';
import { Button, Dialog, Field, Segments } from '../ui/controls';
import { percent } from '../ui/install';

/** The dialogs about playing. They open from several pages, so they live beside them. */
export function PlayDialogs() {
	const player = dialogs.use((state) => state.player);
	const log = dialogs.use((state) => state.log);
	return (
		<>
			{player && <PlayerDialog playNext={player.playNext} />}
			{log && <LogDialog instanceId={log} />}
		</>
	);
}

/** The big button of the home page: the next step for this instance. */
export function MainAction({ instance }: { instance: Instance }) {
	const task = useTask(instance.id);
	const game = useGame(instance.id);
	const { busy, start } = useStart(instance);
	const canForce = useCanForce(game);
	if (game && isPlaying(game)) {
		const stopping = game.state === 'stopping';
		return (
			<button
				type="button"
				className="play running"
				disabled={stopping && !canForce}
				onClick={() => void attempt(() => api.stopGame(instance.id, stopping))}
			>
				<Square />
				<span>
					<strong>{!stopping ? 'Stop' : canForce ? 'End now' : 'Stopping'}</strong>
					<small>
						{!stopping
							? gameLine(game)
							: canForce
								? 'Unsaved progress is lost'
								: 'Saving and closing'}
					</small>
				</span>
			</button>
		);
	}
	if (instance.install_state === 'installing') {
		return (
			<button type="button" className="play" onClick={() => navigate('downloads')}>
				<Download />
				<span>
					<strong>Installing</strong>
					<small>{task?.status === 'paused' ? 'Paused' : ((task && percent(task)) ?? 'Show progress')}</small>
				</span>
			</button>
		);
	}
	const step = installStep(instance);
	if (step && step.kind !== 'check') {
		return (
			<button type="button" className="play" onClick={() => void startInstall(step.kind, instance.id)}>
				{step.kind === 'repair' ? <Wrench /> : <Download />}
				<span>
					<strong>{step.label}</strong>
					<small>
						{loaderLabel(instance.loader)} {instance.minecraft_version}
					</small>
				</span>
			</button>
		);
	}
	const installed = instance.install_state === 'installed';
	return (
		<button type="button" className="play" disabled={!installed || busy} onClick={start}>
			<PlayIcon />
			<span>
				<strong>{busy ? 'Starting' : 'Play'}</strong>
				<small>{installed ? 'Offline mode' : `No ${loaderLabel(instance.loader)} support yet`}</small>
			</span>
		</button>
	);
}

function useStart(instance: Instance) {
	const [busy, setBusy] = useState(false);
	const start = async () => {
		setBusy(true);
		await play(instance.id);
		setBusy(false);
	};
	return { busy, start: () => void start() };
}

/** Saving a large world takes a while, so ending the game by force is not offered at once. */
function useCanForce(game: Game | undefined) {
	const [ready, setReady] = useState(false);
	const stopping = game?.state === 'stopping';
	useEffect(() => {
		if (!stopping) return;
		const timer = setTimeout(() => setReady(true), 10_000);
		return () => {
			clearTimeout(timer);
			setReady(false);
		};
	}, [stopping]);
	return stopping && ready;
}

/** The last game of an instance: how it ended, and its log. */
export function GameNote({ instance }: { instance: Instance }) {
	const game = useGame(instance.id);
	if (!game) return null;
	return (
		<div className="game-note">
			{game.state === 'crashed' && (
				<p role="alert">
					<strong>Minecraft crashed.</strong> {game.reason}
				</p>
			)}
			<Button onClick={() => showLog(instance.id)}>
				<ScrollText />
				Game log
			</Button>
		</div>
	);
}

/** The same actions as on the home page, as normal buttons. */
export function PlayButtons({ instance }: { instance: Instance }) {
	const game = useGame(instance.id);
	const { busy, start } = useStart(instance);
	const canForce = useCanForce(game);
	const stopping = game?.state === 'stopping';
	return (
		<>
			{game && isPlaying(game) ? (
				<Button
					disabled={stopping && !canForce}
					onClick={() => void attempt(() => api.stopGame(instance.id, stopping))}
				>
					<Square />
					{!stopping ? 'Stop' : canForce ? 'End now, without saving' : 'Saving and closing'}
				</Button>
			) : (
				instance.install_state === 'installed' && (
					<Button look="primary" disabled={busy} onClick={start}>
						<PlayIcon />
						{busy ? 'Starting' : 'Play offline'}
					</Button>
				)
			)}
			<GameNote instance={instance} />
		</>
	);
}

export function OfflineNote() {
	return (
		<>
			<p>
				Signing in with Microsoft isn't available yet, so Minecraft starts without an account.
				Singleplayer works. Realms and servers that check accounts, which most public ones do, will
				refuse you, and your own skin isn't shown.
			</p>
			<p>Offline mode doesn't replace the game: you still need to own Minecraft: Java Edition.</p>
		</>
	);
}

function PlayerDialog({ playNext }: { playNext: string | null }) {
	const saved = app.use((state) => state.settings.player_name);
	const [name, setName] = useState(saved);
	const [error, setError] = useState<AppError | null>(null);
	const close = () => choosePlayer(false);

	const submit = async (event: FormEvent) => {
		event.preventDefault();
		try {
			// An unchanged name is not checked when it is saved, and the first one is empty.
			if (name === '') throw { code: 'invalid', message: 'Choose a name first.', field: 'player_name' };
			await saveSettings({ player_name: name });
			close();
			if (playNext) await play(playNext);
		} catch (problem) {
			setError(toAppError(problem));
		}
	};

	return (
		<Dialog narrow title={saved ? 'Change player name' : 'Play in offline mode'} onClose={close}>
			<form onSubmit={submit}>
				<div className="dialog-body">
					<OfflineNote />
					<Field label="Player name" error={error?.message}>
						{(ids) => (
							<input
								{...ids}
								type="text"
								className="text"
								autoFocus
								autoComplete="off"
								spellCheck={false}
								maxLength={16}
								value={name}
								onChange={(event) => setName(event.target.value)}
							/>
						)}
					</Field>
					<p className="quiet">
						{saved
							? 'Minecraft takes another name, or other capital letters, for another player. Inventories and progress can stay with the old name.'
							: '3 to 16 letters, digits or underscores. Worlds remember you by this name.'}
					</p>
				</div>
				<footer>
					<Button look="quiet" onClick={close}>
						Cancel
					</Button>
					<Button look="primary" type="submit">
						{playNext ? 'Save and play' : 'Save'}
					</Button>
				</footer>
			</form>
		</Dialog>
	);
}

const MAX_LINES = 5_000;

/** The log of a game, read twice a second while this is open. */
function useLog(game: Game | undefined): LogLine[] {
	const [lines, setLines] = useState<LogLine[]>([]);
	const id = game?.instance_id;
	const started = game?.started_at;
	useEffect(() => {
		if (id === undefined || started === undefined) return;
		let current = true;
		let last = 0;
		let timer: ReturnType<typeof setTimeout>;
		setLines([]);
		const read = async () => {
			const more = await api.gameLog(id, last).catch(() => []);
			if (!current) return;
			if (more.length > 0) {
				last = more[more.length - 1].id;
				setLines((lines) => [...lines, ...more].slice(-MAX_LINES));
			}
			timer = setTimeout(read, 500);
		};
		void read();
		return () => {
			current = false;
			clearTimeout(timer);
		};
	}, [id, started]);
	return lines;
}

type Filter = 'all' | 'problems';

function LogDialog({ instanceId }: { instanceId: string }) {
	const game = useGame(instanceId);
	const lines = useLog(game);
	const [filter, setFilter] = useState<Filter>('all');
	const box = useRef<HTMLDivElement>(null);
	const atEnd = useRef(true);
	const shown =
		filter === 'all' ? lines : lines.filter((line) => line.level === 'warn' || line.level === 'error');

	// Follows the newest line unless the user scrolled up to read something.
	useLayoutEffect(() => {
		if (box.current && atEnd.current) box.current.scrollTop = box.current.scrollHeight;
	});

	const close = () => showLog(null);
	const copy = () =>
		attempt(async () => {
			await navigator.clipboard.writeText(shown.map(logText).join('\n'));
			showToast('Copied the log.');
		});
	if (!game) return null;
	return (
		<Dialog wide title={`Game log of ${game.name}`} onClose={close}>
			<div className="log-head">
				<p role="status">
					{gameLine(game)}
					{game.reason && <span>{game.reason}</span>}
					{game.report && <span className="path">{game.report}</span>}
				</p>
				<Segments<Filter>
					label="Lines to show"
					value={filter}
					options={[
						{ value: 'all', label: 'Everything' },
						{ value: 'problems', label: 'Problems' },
					]}
					onChange={setFilter}
				/>
			</div>
			<div
				ref={box}
				className="log"
				role="log"
				aria-live="off"
				tabIndex={0}
				onScroll={({ currentTarget: element }) => {
					atEnd.current = element.scrollHeight - element.scrollTop - element.clientHeight < 24;
				}}
			>
				{shown.map((line) => (
					<p key={line.id} data-level={line.level}>
						{logText(line)}
					</p>
				))}
				{shown.length === 0 && (
					<p>{filter === 'all' ? 'Nothing was printed yet.' : 'No warnings or errors.'}</p>
				)}
			</div>
			<footer>
				<Button onClick={() => attempt(() => api.openInstanceFolder(instanceId))}>
					<FolderOpen />
					Open folder
				</Button>
				<Button disabled={shown.length === 0} onClick={copy}>
					<Copy />
					Copy
				</Button>
				<Button look="primary" onClick={close}>
					Close
				</Button>
			</footer>
		</Dialog>
	);
}
