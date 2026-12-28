import { useReducedMotion } from 'motion/react';
import type { Banner } from '../lib/banner';
import { app } from '../state';
import { type HeroSpace, paintBanner } from './scene';

/** A banner is a loop of six seconds. Each picture is painted once and then only shown again. */
export const FRAMES = 48;
const FRAME_MS = 125;

/** Whether banners move and snow falls: Frost's own setting, and the one for less motion. */
export function useBannerMotion(): boolean {
	const ambient = app.use((state) => state.settings.ambient_motion);
	const preference = app.use((state) => state.settings.reduced_motion);
	const system = useReducedMotion();
	return ambient && !(preference === 'on' || (preference === 'system' && system === true));
}

/** Calls `draw` again and again, but only while the launcher is the window in use. */
export function whileInUse(draw: () => void, milliseconds: number): () => void {
	let timer: number | undefined;
	const update = () => {
		clearInterval(timer);
		timer = document.hasFocus() && !document.hidden ? window.setInterval(draw, milliseconds) : undefined;
	};
	update();
	window.addEventListener('focus', update);
	window.addEventListener('blur', update);
	document.addEventListener('visibilitychange', update);
	return () => {
		clearInterval(timer);
		window.removeEventListener('focus', update);
		window.removeEventListener('blur', update);
		document.removeEventListener('visibilitychange', update);
	};
}

/** Paints a banner into a canvas of `width` by `height` art pixels. Returns how to stop it. */
export function showBanner(
	canvas: HTMLCanvasElement,
	width: number,
	height: number,
	banner: Banner,
	moving: boolean,
	hero?: HeroSpace,
): () => void {
	canvas.width = width;
	canvas.height = height;
	const context = canvas.getContext('2d');
	if (width === 0 || height === 0 || !context) return () => {};
	let frames: ImageData[] = [];
	const show = (frame: number) => {
		frames[frame] ??= new ImageData(paintBanner(width, height, banner, hero, frame / FRAMES).data, width, height);
		context.putImageData(frames[frame], 0, 0);
	};
	show(0);
	if (!moving) return () => {};
	let frame = 0;
	let seen = false;
	const observer = new IntersectionObserver(([entry]) => {
		seen = entry.isIntersecting;
		// A long list keeps only the pictures of the rows on the screen.
		if (!seen) frames = [];
	});
	observer.observe(canvas);
	const stop = whileInUse(() => {
		if (!seen) return;
		frame = (frame + 1) % FRAMES;
		show(frame);
	}, FRAME_MS);
	return () => {
		observer.disconnect();
		stop();
	};
}
