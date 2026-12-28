import { useEffect, useState } from 'react';
import { api, type Hardware, type JavaRuntime, toAppError } from '../api';
import { formatMemory, isRiskyMemory, MEMORY_PRESETS, toInput } from '../lib/rules';
import { usePageState } from '../lib/store';
import { app, attempt, refreshInstances, saveSettings, showToast, useActiveInstance } from '../state';
import { Button, MemoryControl, Select } from '../ui/controls';

export function Performance() {
	return (
		<>
			<header className="page-header" data-tauri-drag-region>
				<h1>Performance</h1>
			</header>
			<div className="performance">
				<Memory />
				<ThisPc />
				<JavaRuntimes />
			</div>
		</>
	);
}

function Memory() {
	const active = useActiveInstance();
	const defaultMemory = app.use((state) => state.settings.default_memory_mb);
	const total = app.use((state) => state.info.memory_total_mb);
	const [target, setTarget] = usePageState<'active' | 'default'>('performance.target', 'active');
	const forInstance = target === 'active' && active !== undefined;
	const saved = forInstance ? active.memory_mb : defaultMemory;
	const [draft, setDraft] = useState<{ of: string; value: number } | null>(null);
	const key = forInstance ? active.id : 'default';
	// A draft belongs to one target, so switching targets shows that target's own value.
	const value = draft?.of === key ? draft.value : saved;

	const apply = () =>
		attempt(async () => {
			if (forInstance) {
				await api.updateInstance(active.id, { ...toInput(active), memory_mb: value });
				await refreshInstances();
				showToast(`${active.name} now uses ${formatMemory(value)}.`);
			} else {
				await saveSettings({ default_memory_mb: value });
				showToast(`New instances now start with ${formatMemory(value)}.`);
			}
			setDraft(null);
		});

	return (
		<section className="memory-panel">
			<h2>Memory for Minecraft</h2>
			<div className="presets">
				{MEMORY_PRESETS.map((preset) => (
					<button
						key={preset.id}
						type="button"
						aria-pressed={value === preset.memory_mb}
						disabled={isRiskyMemory(preset.memory_mb, total)}
						onClick={() => setDraft({ of: key, value: preset.memory_mb })}
					>
						<strong>{preset.label}</strong>
						<span>{formatMemory(preset.memory_mb)}</span>
						<small>{preset.use}</small>
					</button>
				))}
			</div>
			<MemoryControl value={value} onChange={(next) => setDraft({ of: key, value: next })} />
			<div className="buttons">
				<Select
					aria-label="Apply memory to"
					value={forInstance ? 'active' : 'default'}
					onChange={(event) => setTarget(event.target.value as 'active' | 'default')}
				>
					{active && <option value="active">{active.name}</option>}
					<option value="default">New instances</option>
				</Select>
				<Button look="primary" disabled={value === saved} onClick={apply}>
					Apply
				</Button>
			</div>
			<p className="quiet">
				Presets only set memory. They are starting points, not measured results. Automatic tuning comes
				in a later version.
			</p>
		</section>
	);
}

function ThisPc() {
	const [hardware, setHardware] = useState<Hardware | null>(null);
	const [error, setError] = useState<string | null>(null);
	useEffect(() => {
		api.hardware().then(setHardware, (problem: unknown) => setError(toAppError(problem).message));
	}, []);

	const rows: [string, string, string?][] = hardware
		? [
				[
					'Processor',
					hardware.cpu.name ?? 'Unknown',
					`${hardware.cpu.cores ? `${hardware.cpu.cores} cores, ` : ''}${hardware.cpu.threads} threads`,
				],
				...(hardware.gpus.length > 0
					? hardware.gpus.map((gpu): [string, string, string] => [
							'Graphics',
							gpu.name,
							// Integrated graphics reserve only a little memory of their own.
							gpu.dedicated_mb >= 512
								? `${formatMemory(gpu.dedicated_mb)} graphics memory`
								: `Shares up to ${formatMemory(gpu.shared_mb)} of system memory`,
						])
					: [['Graphics', 'Could not be read'] as [string, string]]),
				[
					'Memory',
					formatMemory(hardware.memory_total_mb),
					`${formatMemory(hardware.memory_available_mb)} free right now`,
				],
				['System', hardware.os ?? 'Unknown'],
			]
		: [];
	return (
		<section>
			<h2>This PC</h2>
			{error && <p className="field-error">{error}</p>}
			<dl className="specs">
				{rows.map(([term, value, extra], index) => (
					<div key={`${term}-${index}`}>
						<dt>{term}</dt>
						<dd>
							{value}
							{extra && <span>{extra}</span>}
						</dd>
					</div>
				))}
			</dl>
		</section>
	);
}

function JavaRuntimes() {
	const chosen = app.use((state) => state.settings.default_java_path);
	const [runtimes, setRuntimes] = useState<JavaRuntime[] | null>(null);
	useEffect(() => {
		void attempt(async () => setRuntimes(await api.javaRuntimes()));
	}, []);
	const listed = runtimes?.some((runtime) => runtime.path === chosen);
	return (
		<section className="wide">
			<h2>Java</h2>
			{runtimes?.length === 0 && (
				<p className="quiet">
					No Java was found in the usual places. Frost downloads the right one when you install an
					instance.
				</p>
			)}
			{chosen && runtimes && !listed && <p className="quiet">Default: {chosen}</p>}
			{runtimes && runtimes.length > 0 && (
				<table className="java-runtimes">
					<thead>
						<tr>
							<th>Version</th>
							<th>Type</th>
							<th>Vendor</th>
							<th>Location</th>
							<th>
								<span className="visually-hidden">Default</span>
							</th>
						</tr>
					</thead>
					<tbody>
						{runtimes.map((runtime) => (
							<tr key={runtime.path}>
								<td>{runtime.version ? `Java ${runtime.version}` : 'Unknown'}</td>
								<td>{runtime.arch ?? 'Unknown'}</td>
								<td>
									{runtime.vendor ?? 'Unknown'}
									{runtime.managed && ', from Frost'}
								</td>
								<td className="path">{runtime.path}</td>
								<td className="number">
									{runtime.path === chosen ? (
										<span className="tag">Default</span>
									) : (
										<Button
											look="quiet"
											onClick={() => attempt(() => saveSettings({ default_java_path: runtime.path }))}
										>
											Use as default
										</Button>
									)}
								</td>
							</tr>
						))}
					</tbody>
				</table>
			)}
		</section>
	);
}
