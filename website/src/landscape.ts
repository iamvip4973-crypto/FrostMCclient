// The moving pixel landscapes of the launcher and of Frost Native, painted by the launcher's own code.
import { type HeroSpace, paintBanner, paintScene } from '../../launcher/src/art/scene';
import type { SceneId } from '../../launcher/src/lib/banner';

const FRAMES = 48;
const FRAME_MS = 125;

/** The hill in front of each landscape, so the page below goes on in the same colour. */
export const GROUND: Record<SceneId, string> = {
	peaks: '#11191e', aurora: '#0b1a20', dawn: '#1c1626', spires: '#0d1930', cabin: '#0e1a24',
	icebergs: '#0a1a24', eclipse: '#150d18', cavern: '#0a1822', citadel: '#10142a', blizzard: '#1c2a33',
};

const saved = () => {
	try {
		return localStorage.getItem('motion');
	} catch {
		return null; // storage can be forbidden
	}
};
const less = matchMedia('(prefers-reduced-motion: reduce)');
let moving = saved() ? saved() === 'on' : !less.matches;
const listeners: (() => void)[] = [];
export const isMoving = () => moving;
export const onMotion = (listener: () => void) => listeners.push(listener);
export function setMoving(on: boolean) {
	moving = on;
	try {
		localStorage.setItem('motion', on ? 'on' : 'off');
	} catch {
		// then it holds for this visit only
	}
	for (const listener of listeners) listener();
}

const ticks = new Set<() => void>();
setInterval(() => {
	if (moving && !document.hidden) for (const tick of ticks) tick();
}, FRAME_MS);

/** Shows a landscape in a canvas and moves it while it is on the screen. Returns how to change it. */
export function landscape(canvas: HTMLCanvasElement, scene: SceneId, seed = 0, logo = false) {
	const context = canvas.getContext('2d')!;
	let frames: ImageData[] = [];
	let frame = 0;
	const show = () => {
		const { width, height } = canvas;
		if (!width || !height) return;
		if (!frames[frame]) {
			const time = frame / FRAMES;
			const space: HeroSpace = { top: 0, bottom: Math.round(height * 0.22) };
			const painted = logo
				? paintBanner(width, height, { scene, seed }, space, time)
				: paintScene(width, height, { scene, seed }, false, time);
			frames[frame] = new ImageData(painted.data, width, height);
		}
		context.putImageData(frames[frame], 0, 0);
	};
	const tick = () => {
		frame = (frame + 1) % FRAMES;
		show();
	};
	const resize = () => {
		const { clientWidth, clientHeight } = canvas;
		// Large pictures get larger pixels, as in the launcher.
		const pixel = Math.max(canvas.dataset.small === undefined ? 3 : 2, Math.round(clientHeight / 150));
		const width = Math.ceil(clientWidth / pixel);
		const height = Math.ceil(clientHeight / pixel);
		if (width === canvas.width && height === canvas.height && frames.length) return;
		canvas.width = width;
		canvas.height = height;
		frames = [];
		show();
	};
	new ResizeObserver(resize).observe(canvas);
	new IntersectionObserver(([entry]) => {
		if (entry.isIntersecting) ticks.add(tick);
		else {
			ticks.delete(tick);
			frames = []; // 48 pictures are several megabytes
		}
	}).observe(canvas);
	return (next: SceneId, nextSeed: number) => {
		scene = next;
		seed = nextSeed;
		frames = [];
		show();
	};
}

/** Falling snow in front of a landscape. */
export function snow(canvas: HTMLCanvasElement) {
	const context = canvas.getContext('2d')!;
	const flakes = Array.from({ length: 90 }, () => ({
		x: Math.random(), y: Math.random(), speed: 0.25 + Math.random() * 0.6, drift: Math.random() * 6,
	}));
	const tick = () => {
		const pixel = Math.max(3, Math.round(canvas.clientHeight / 150));
		canvas.width = Math.ceil(canvas.clientWidth / pixel);
		canvas.height = Math.ceil(canvas.clientHeight / pixel);
		for (const flake of flakes) {
			flake.y = (flake.y + (flake.speed * 1.5) / canvas.height) % 1;
			context.fillStyle = flake.speed > 0.55 ? '#e7f6fc' : '#7fb3c4';
			const x = flake.x * canvas.width + Math.sin(flake.y * 9 + flake.drift) * 4;
			context.fillRect(Math.round(x), Math.round(flake.y * canvas.height), 1, 1);
		}
	};
	tick();
	new IntersectionObserver(([entry]) => {
		if (entry.isIntersecting) ticks.add(tick);
		else ticks.delete(tick);
	}).observe(canvas);
}
