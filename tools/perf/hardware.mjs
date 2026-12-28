// Describes the PC a measurement ran on, so results from different contributors can be told
// apart. Every field comes from the operating system; what it does not say is null, not guessed.
//
// Usage on its own: node tools/perf/hardware.mjs
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import os from 'node:os';

const run = (command, args) => {
	try {
		return execFileSync(command, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], timeout: 30_000 }).trim();
	} catch {
		return null;
	}
};

function windows() {
	const script = [
		'$ErrorActionPreference = "SilentlyContinue"',
		'$os = Get-CimInstance Win32_OperatingSystem',
		'$cs = Get-CimInstance Win32_ComputerSystem',
		'$power = (powercfg /getactivescheme) -join " "',
		'[pscustomobject]@{',
		'  os = "$($os.Caption) $($os.Version) build $($os.BuildNumber)"',
		'  model = "$($cs.Manufacturer) $($cs.Model)"',
		'  cpu = @(Get-CimInstance Win32_Processor | ForEach-Object { [pscustomobject]@{ name = $_.Name.Trim(); cores = $_.NumberOfCores; threads = $_.NumberOfLogicalProcessors; maxMHz = $_.MaxClockSpeed } })',
		'  gpu = @(Get-CimInstance Win32_VideoController | ForEach-Object { [pscustomobject]@{ name = $_.Name; driver = $_.DriverVersion; memoryMB = [math]::Round($_.AdapterRAM / 1MB); mode = "$($_.CurrentHorizontalResolution)x$($_.CurrentVerticalResolution) $($_.CurrentRefreshRate) Hz" } })',
		'  memory = @(Get-CimInstance Win32_PhysicalMemory | ForEach-Object { [pscustomobject]@{ sizeGB = [math]::Round($_.Capacity / 1GB, 1); speedMHz = $_.ConfiguredClockSpeed } })',
		'  powerPlan = $power',
		'} | ConvertTo-Json -Depth 4 -Compress',
	].join('\n');
	const text = run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script]);
	if (!text) return {};
	const data = JSON.parse(text);
	return { os: data.os, model: data.model, cpu: data.cpu, gpu: data.gpu, memoryModules: data.memory, powerPlan: data.powerPlan };
}

function linux() {
	const release = (() => {
		try {
			return /PRETTY_NAME="([^"]+)"/.exec(readFileSync('/etc/os-release', 'utf8'))?.[1] ?? null;
		} catch {
			return null;
		}
	})();
	const gpu = run('lspci', [])?.split('\n').filter((line) => /VGA|3D|Display/.test(line)).map((line) => ({ name: line.replace(/^\S+\s+/, '') }));
	const renderer = run('glxinfo', ['-B'])?.match(/OpenGL renderer string: (.+)/)?.[1];
	return { os: `${release ?? 'Linux'} (kernel ${os.release()})`, gpu: renderer ? [{ name: renderer }] : gpu ?? null };
}

function mac() {
	const text = run('system_profiler', ['SPDisplaysDataType', '-json']);
	const gpu = text ? JSON.parse(text).SPDisplaysDataType?.map((entry) => ({ name: entry.sppci_model ?? entry._name })) : null;
	return { os: `macOS ${run('sw_vers', ['-productVersion']) ?? os.release()}`, gpu };
}

export function hardware() {
	const cpus = os.cpus();
	const common = {
		collected: new Date().toISOString(),
		platform: `${process.platform}-${process.arch}`,
		os: `${os.type()} ${os.release()}`,
		cpu: [{ name: cpus[0]?.model.trim() ?? null, threads: cpus.length }],
		gpu: null,
		memoryGB: Math.round((os.totalmem() / 2 ** 30) * 10) / 10,
	};
	const specific = process.platform === 'win32' ? windows() : process.platform === 'darwin' ? mac() : linux();
	return Object.fromEntries(Object.entries({ ...common, ...specific }).map(([key, value]) => [key, value ?? common[key] ?? null]));
}

if (import.meta.main) console.log(JSON.stringify(hardware(), null, '\t'));
