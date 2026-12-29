// Everything around a running game: starting, stopping, its log, and who plays.
import { Copy, Download, FolderOpen, Play as PlayIcon, ScrollText, Square, Wrench } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import {
	api,
	type Game,
	type Instance,
	type LogLine,
	type SignInCode,
	toAppError,
} from '../api';
import { navigate } from '../lib/router';
import { gameLine, installStep, isPlaying, loaderLabel, logText } from '../lib/rules';
import {
	app,
	attempt,
	dialogs,
	play,
	saveSettings,
	showAccount,
	showLog,
	showToast,
	startInstall,
	useGame,
	useTask,
} from '../state';
import { Button, Dialog, Field, Segments, Switch } from '../ui/controls';
import { percent } from '../ui/install';

/** The dialogs about playing. They open from several pages, so they live beside them. */
export function PlayDialogs() {
	const account = dialogs.use((state) => state.account);
	const log = dialogs.use((state) => state.log);
	return (
		<>
			{account && <AccountDialog playNext={account.playNext} />}
			{log && <LogDialog instanceId={log} />}
		</>
	);
}

/** The big button of the home page: the next step for this instance. */
export function MainAction({ instance }: { instance: Instance }) {
	const task = useTask(instance.id);
	const game = useGame(instance.id);
	const { busy, start } = useStart(instance);
	const mode = useMode();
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
				<small>{installed ? mode : `No ${loaderLabel(instance.loader)} support yet`}</small>
			</span>
		</button>
	);
}

/** What pressing Play does, in a few words. */
function useMode(): string {
	const account = app.use((state) => state.account);
	const offline = app.use((state) => state.settings.play_offline);
	if (account.name === null) return 'Sign in first';
	return offline ? `Offline as ${account.name}` : `As ${account.name}`;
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
	const offline = useMode().startsWith('Offline');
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
						{busy ? 'Starting' : offline ? 'Play offline' : 'Play'}
					</Button>
				)
			)}
			<GameNote instance={instance} />
		</>
	);
}

function AccountDialog({ playNext }: { playNext: string | null }) {
	const name = app.use((state) => state.account.name);
	return name === null ? <SignIn playNext={playNext} /> : <SignedIn name={name} />;
}

function SignedIn({ name }: { name: string }) {
	const offline = app.use((state) => state.settings.play_offline);
	const close = () => showAccount(false);
	const signOut = () =>
		attempt(async () => {
			app.set({ account: await api.signOut() });
			close();
		});
	return (
		<Dialog narrow title={name} onClose={close}>
			<div className="dialog-body">
				<p>Signed in with Microsoft. This account owns Minecraft: Java Edition.</p>
				<Field
					label="Play offline"
					help="Starts without internet. Singleplayer works, servers that check accounts don't."
				>
					{({ id }) => (
						<Switch
							id={id}
							checked={offline}
							onChange={(play_offline) => void attempt(() => saveSettings({ play_offline }))}
						/>
					)}
				</Field>
			</div>
			<footer>
				<Button onClick={() => void signOut()}>Sign out</Button>
				<Button look="primary" onClick={close}>
					Done
				</Button>
			</footer>
		</Dialog>
	);
}

function SignIn({ playNext }: { playNext: string | null }) {
	const [code, setCode] = useState<SignInCode | null>(null);
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);
	const closed = useRef(false);
	const close = () => {
		closed.current = true;
		void api.cancelSignIn();
		showAccount(false);
	};

	const begin = async () => {
		setBusy(true);
		setError(null);
		try {
			const next = await api.beginSignIn();
			// Closed while the code was on its way.
			if (closed.current) return void api.cancelSignIn();
			setCode(next);
			const account = await api.finishSignIn();
			app.set({ account });
			showAccount(false);
			showToast(`Signed in as ${account.name}`);
			if (playNext) await play(playNext);
		} catch (problem) {
			if (!closed.current) setError(toAppError(problem).message);
		} finally {
			setCode(null);
			setBusy(false);
		}
	};

	const openPage = () =>
		attempt(async () => {
			await navigator.clipboard.writeText(code?.code ?? '');
			await api.openSignInPage();
		});

	return (
		<Dialog narrow title="Sign in with Microsoft" onClose={close}>
			<div className="dialog-body">
				{code ? (
					<div role="status">
						<p>Type this code on Microsoft's page and sign in there:</p>
						<p className="sign-in-code">{code.code}</p>
						<p className="quiet">{code.page}. Frost goes on by itself once you are done.</p>
					</div>
				) : (
					<>
						<p>
							Use the account that owns Minecraft: Java Edition. You sign in on Microsoft's page in your
							browser, so Frost never sees your password.
						</p>
						<p>After signing in once, you can also play offline.</p>
					</>
				)}
				{error && (
					<p className="field-error" role="alert">
						{error}
					</p>
				)}
			</div>
			<footer>
				<Button look="quiet" onClick={close}>
					Cancel
				</Button>
				{code ? (
					<Button look="primary" onClick={() => void openPage()}>
						Copy code and open page
					</Button>
				) : (
					<Button look="primary" disabled={busy} onClick={() => void begin()}>
						{busy ? 'Asking Microsoft' : error ? 'Try again' : 'Get a code'}
					</Button>
				)}
			</footer>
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
