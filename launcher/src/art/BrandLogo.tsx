import { FULL_BOX, LOGO, MARK_BOX, type Outline, toPath } from './logo';

const path = (name: 'mark' | 'shard' | 'wordmark' | 'client', shapes: Outline[] = LOGO[name]) => (
	<path className={`logo-${name}`} d={toPath(shapes)} fillRule="evenodd" />
);

/** The whole official logo: mark, FROST and CLIENT. */
export function Logo({ className }: { className?: string }) {
	return (
		<svg className={className} viewBox={FULL_BOX.join(' ')} role="img" aria-label="Frost Client">
			{path('mark')}
			{path('shard')}
			{path('wordmark')}
			{path('client')}
		</svg>
	);
}

/** Only the F with its ice shard, for small places. */
export function LogoMark({ className }: { className?: string }) {
	return (
		<svg className={className} viewBox={MARK_BOX.join(' ')} role="img" aria-label="Frost Client">
			{path('mark')}
			{path('shard')}
		</svg>
	);
}
