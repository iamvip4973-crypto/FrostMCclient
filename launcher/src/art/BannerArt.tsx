import { memo, useEffect, useRef } from 'react';
import type { Banner } from '../lib/banner';
import { showBanner, useBannerMotion } from './motion';

const PIXEL = 2; // one art pixel covers 2x2 screen pixels

/**
 * The banner of an instance. It fills the box that the style sheet gives it, and is
 * painted at that size, so its pixels are always square. Decoration only.
 */
export const BannerArt = memo(
	function BannerArt({ banner, className = '' }: { banner: Banner; className?: string }) {
		const frame = useRef<HTMLDivElement>(null);
		const { scene, seed } = banner;
		const moving = useBannerMotion();
		useEffect(() => {
			const element = frame.current;
			const canvas = element?.querySelector('canvas');
			if (!element || !canvas) return;
			let painted = '';
			let stop = () => {};
			const paint = () => {
				const width = Math.ceil(element.clientWidth / PIXEL);
				const height = Math.ceil(element.clientHeight / PIXEL);
				if (painted === `${width}x${height}`) return;
				painted = `${width}x${height}`;
				canvas.style.width = `${width * PIXEL}px`;
				canvas.style.height = `${height * PIXEL}px`;
				stop();
				stop = showBanner(canvas, width, height, { scene, seed }, moving);
			};
			paint();
			const observer = new ResizeObserver(paint);
			observer.observe(element);
			return () => {
				observer.disconnect();
				stop();
			};
		}, [scene, seed, moving]);
		return (
			<div className={`banner ${className}`} ref={frame} aria-hidden="true" data-banner={`${scene}:${seed}`}>
				<canvas />
			</div>
		);
	},
	(a, b) =>
		a.banner.scene === b.banner.scene && a.banner.seed === b.banner.seed && a.className === b.className,
);
