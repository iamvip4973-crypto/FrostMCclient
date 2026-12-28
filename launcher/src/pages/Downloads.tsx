import { api, type DownloadAction, type DownloadTask } from '../api';
import { downloadActions, formatAge, formatBytes, formatDuration, isOpen, taskLine } from '../lib/rules';
import { navigate } from '../lib/router';
import { app, attempt } from '../state';
import { Button, EmptyState } from '../ui/controls';
import { percent, TaskBar } from '../ui/install';

const KIND: Record<DownloadTask['kind'], string> = {
	install: 'Installation',
	repair: 'Repair',
	check: 'File check',
	content: 'Mods and packs',
};

const ACTION: Record<DownloadAction, string> = {
	pause: 'Pause',
	resume: 'Resume',
	cancel: 'Cancel',
	retry: 'Retry',
};

export function Downloads() {
	const tasks = app.use((state) => state.tasks);
	const open = tasks.filter(isOpen);
	const finished = tasks.filter((task) => !isOpen(task)).reverse();

	return (
		<>
			<header className="page-header" data-tauri-drag-region>
				<div>
					<h1>Downloads</h1>
					{tasks.length > 0 && <p>One task at a time, several files at once</p>}
				</div>
				{finished.length > 0 && (
					<Button onClick={() => attempt(api.clearDownloads)}>Clear finished</Button>
				)}
			</header>
			{tasks.length === 0 ? (
				<EmptyState
					sprite="download"
					title="Nothing to download"
					action={<Button onClick={() => navigate('instances')}>Go to instances</Button>}
				>
					Install an instance or a mod and its progress shows here. Frost downloads Minecraft from
					Mojang, the Fabric loader from Fabric, and mods and packs from Modrinth.
				</EmptyState>
			) : (
				<div className="downloads">
					{open.length > 0 && (
						<ul aria-label="In progress">
							{open.map((task) => (
								<Task key={task.id} task={task} />
							))}
						</ul>
					)}
					{finished.length > 0 && (
						<section>
							<h2>Finished</h2>
							<ul>
								{finished.map((task) => (
									<Task key={task.id} task={task} />
								))}
							</ul>
						</section>
					)}
				</div>
			)}
		</>
	);
}

function Task({ task }: { task: DownloadTask }) {
	const running = task.status === 'running';
	const left = [
		task.bytes_per_second !== null && `${formatBytes(task.bytes_per_second)}/s`,
		task.seconds_left !== null && `${formatDuration(task.seconds_left)} left`,
	].filter(Boolean);
	return (
		<li className={`task ${task.status}`}>
			<div className="task-title">
				<strong>{task.name}</strong>
				<span>{task.subject ?? KIND[task.kind]}</span>
				{running && <output>{percent(task)}</output>}
				{task.finished_at !== null && <time>{formatAge(task.finished_at)}</time>}
			</div>
			<div className="task-actions">
				{downloadActions(task.status).map((action) => (
					<Button
						key={action}
						look={action === 'retry' || action === 'resume' ? 'plain' : 'quiet'}
						disabled={task.stopping}
						aria-label={`${ACTION[action]} ${task.name}`}
						onClick={() => attempt(() => api.downloadAction(task.id, action))}
					>
						{ACTION[action]}
					</Button>
				))}
			</div>
			{running && <TaskBar task={task} />}
			<p className="task-line">
				<span>{taskLine(task)}</span>
				{left.length > 0 && <span>{left.join(', ')}</span>}
			</p>
			{task.problems.length > 0 && (
				<details>
					<summary>
						{task.problems.length === 1 ? '1 file had a problem' : `${task.problems.length} files had problems`}
					</summary>
					<ul className="problems">
						{task.problems.map((problem) => (
							<li key={problem}>{problem}</li>
						))}
					</ul>
				</details>
			)}
		</li>
	);
}
