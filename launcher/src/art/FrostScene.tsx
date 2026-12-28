import { useEffect, useRef } from 'react';
import type { Banner } from '../lib/banner';
import { showBanner, useBannerMotion, whileInUse } from './motion';

// Screen pixels at the top and bottom that the window buttons and the play bar cover.
const COVERED = { top: 16, bottom: 168 };
const SNOW_FRAME_MS = 80;

interface Flake {
	x: number;
	y: number;
	speed: number;
	drift: number;
}

/** Screen pixels per art pixel. Larger windows get larger pixels, not a smaller logo. */
const pixelSize = (height: number) => Math.max(3, Math.round(height / 150));

/** The home artwork. It moves and snow falls only while the launcher is the window in use. */
export function FrostScene({ banner: { scene: name, seed } }: { banner: Banner }) {
	const moving = useBannerMotion();
	const frame = useRef<HTMLDivElement>(null);
	const scene = useRef<HTMLCanvasElement>(null);
	const weather = useRef<HTMLCanvasElement>(null);

	useEffect(() => {
		const element = frame.current;
		if (!element) return;
		let painted = '';
		let stop = () => {};
		const resize = () => {
			const pixel = pixelSize(element.clientHeight);
			const width = Math.ceil(element.clientWidth / pixel);
			const height = Math.ceil(element.clientHeight / pixel);
			if (!scene.current || !weather.current || painted === `${width}x${height}`) return;
			painted = `${width}x${height}`;
			stop();
			stop = showBanner(scene.current, width, height, { scene: name, seed }, moving, {
				top: Math.round(COVERED.top / pixel),
				bottom: Math.round(COVERED.bottom / pixel),
			});
			weather.current.width = width;
			weather.current.height = height;
			for (const canvas of [scene.current, weather.current]) {
				canvas.style.width = `${width * pixel}px`;
				canvas.style.height = `${height * pixel}px`;
			}
		};
		resize();
		const observer = new ResizeObserver(resize);
		observer.observe(element);
		return () => {
			observer.disconnect();
			stop();
		};
	}, [name, seed, moving]);

	useEffect(() => {
		const canvas = weather.current;
		const context = canvas?.getContext('2d');
		if (!moving || !canvas || !context) return;
		const flakes: Flake[] = Array.from({ length: 60 }, () => ({
			x: Math.random(),
			y: Math.random(),
			speed: 0.25 + Math.random() * 0.5,
			drift: Math.random() * 6,
		}));
		const draw = () => {
			const { width, height } = canvas;
			context.clearRect(0, 0, width, height);
			for (const flake of flakes) {
				flake.y += flake.speed / height;
				if (flake.y > 1) flake.y = 0;
				const x = flake.x * width + Math.sin(flake.y * 9 + flake.drift) * 4;
				context.fillStyle = flake.speed > 0.5 ? '#d9eef6' : '#7fa3b2';
				context.fillRect(Math.round(x), Math.round(flake.y * height), 1, 1);
			}
		};
		draw();
		const stop = whileInUse(draw, SNOW_FRAME_MS);
		return () => {
			stop();
			context.clearRect(0, 0, canvas.width, canvas.height);
		};
	}, [moving]);

	return (
		<div className="scene" ref={frame} aria-hidden="true">
			<canvas ref={scene} />
			<canvas ref={weather} />
		</div>
	);
}
