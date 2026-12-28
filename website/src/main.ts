import '@fontsource/chakra-petch/latin-600.css';
import '@fontsource/chakra-petch/latin-700.css';
import '@fontsource/ibm-plex-sans/latin-400.css';
import '@fontsource/ibm-plex-sans/latin-500.css';
import '@fontsource/ibm-plex-sans/latin-600.css';
import './style.css';
import rawNewest from '../../engine/experiments/horizon-bench/frost-own-runs.json?url';
import rawRuns from '../../engine/experiments/horizon-bench/frost-runs.json?url';
import { FULL_BOX, LOGO, MARK_BOX, toPath } from '../../launcher/src/art/logo';
import { SCENES as LANDSCAPES, newSeed, type SceneId } from '../../launcher/src/lib/banner';
import { bars, comparison, flights } from './charts';
import { DECEMBER_26, METRICS, NEWEST, PROGRESS, SCENES, type Series, modResult, result } from './data';
import { hud } from './hud';
import { GROUND, isMoving, landscape, onMotion, setMoving, snow } from './landscape';

const all = <T extends HTMLElement>(selector: string) => [...document.querySelectorAll<T>(selector)];
const one = <T extends HTMLElement>(selector: string) => document.querySelector<T>(selector);

for (const place of all('[data-logo]')) {
	const full = place.dataset.logo === 'full';
	const parts = (['mark', 'shard', ...(full ? ['wordmark', 'client'] : [])] as (keyof typeof LOGO)[])
		.map((part) => `<path class="logo-${part}" fill-rule="evenodd" d="${toPath(LOGO[part])}"/>`)
		.join('');
	place.innerHTML = `<svg viewBox="${(full ? FULL_BOX : MARK_BOX).join(' ')}" aria-hidden="true">${parts}</svg>`;
}

// Landscapes: the large one can be changed, the strips between sections are fixed.
for (const canvas of all<HTMLCanvasElement>('canvas[data-scene]')) {
	landscape(canvas, canvas.dataset.scene as SceneId, Number(canvas.dataset.seed ?? 0), canvas.dataset.withLogo !== undefined);
}
const hero = one<HTMLCanvasElement>('#hero-scene');
if (hero) {
	let index = LANDSCAPES.findIndex(({ id }) => id === 'aurora');
	let seed = 0;
	const change = landscape(hero, 'aurora');
	const show = () => {
		const { id, label } = LANDSCAPES[index];
		change(id, seed);
		one('#scene-name')!.textContent = label;
		one('#top')!.style.setProperty('--ground', GROUND[id]);
	};
	const turn = (by: number) => () => {
		index = (index + by + LANDSCAPES.length) % LANDSCAPES.length;
		show();
	};
	one('#scene-back')!.addEventListener('click', turn(-1));
	one('#scene-next')!.addEventListener('click', turn(1));
	one('#scene-new')!.addEventListener('click', () => {
		seed = newSeed();
		show();
	});
	snow(one<HTMLCanvasElement>('#hero-snow')!);
}
const gallery = one('#gallery');
if (gallery) {
	gallery.innerHTML = LANDSCAPES.map(({ label }) => `<li><button type="button"><canvas data-small aria-hidden="true"></canvas><span>${label}</span></button></li>`).join('');
	[...gallery.children].forEach((item, i) => {
		const change = landscape(item.querySelector('canvas')!, LANDSCAPES[i].id);
		item.querySelector('button')!.addEventListener('click', () => change(LANDSCAPES[i].id, newSeed()));
	});
}

// The number in the headline climbs from vanilla's to Frost's. The page itself already says 207.
const climb = one('#climb');
if (climb && isMoving()) {
	const [from, to] = [82, 207];
	const begin = performance.now();
	const step = (now: number) => {
		const part = Math.min(1, (now - begin) / 1100);
		climb.textContent = String(Math.round(from + (to - from) * (1 - (1 - part) ** 3)));
		if (part < 1) requestAnimationFrame(step);
	};
	requestAnimationFrame(step);
}

const newest = one('#newest');
if (newest) comparison(newest, NEWEST);
const compare = one('#compare');
if (compare) comparison(compare, DECEMBER_26);
const flight = one('#flight');
if (flight) flights(flight, [NEWEST, DECEMBER_26]);
const editor = one('#hud');
if (editor) hud(editor);

// The report.
const scenes = one('#scenes');
if (scenes) {
	const fps = METRICS[0];
	scenes.innerHTML = SCENES.map((scene) => `<div><h3>${scene[0].toUpperCase() + scene.slice(1)}</h3><div class="bars">${bars(fps, DECEMBER_26, scene)}</div></div>`).join('');
}
const number = (value: number, digits: number) => value.toLocaleString('en', { minimumFractionDigits: digits, maximumFractionDigits: digits });
const label = ({ name, unit }: { name: string; unit: string }) => (name.endsWith(unit) ? name : `${name}, ${unit}`);
const averages = (table: HTMLElement | null, { setups, runs, metrics }: Series) => {
	if (!table) return;
	table.innerHTML = `<thead><tr><th scope="col">Figure</th>${setups.map(({ id, name }) => `<th scope="col" class="${id}">${name}</th>`).join('')}</tr></thead><tbody>${metrics.map((metric) => {
		const digits = metric.unit === 'MB' || metric.unit === '%' ? 0 : 1;
		// How busy the graphics card is has no good or bad direction.
		const best = metric.id === 'gpu' ? '' : metric.best;
		const cells = setups.map(({ id }) => {
			const { mean, margin } = result(id, metric.id, undefined, runs);
			return `<td class="${id}${id === best ? ' best' : ''}">${number(mean, digits)} <small>± ${number(margin, digits)}</small></td>`;
		});
		return `<tr><th scope="row">${label(metric)}</th>${cells.join('')}</tr>`;
	}).join('')}</tbody>`;
};
averages(one('#averages'), DECEMBER_26);
averages(one('#averages-newest'), NEWEST);
averages(one('#averages-progress'), PROGRESS);
const mods = one('#mods');
if (mods) {
	mods.innerHTML = `<thead><tr><th scope="col">Frost Native</th><th scope="col">Without mods</th><th scope="col">With mods</th></tr></thead><tbody>${['fps', 'low1', 'p99', 'cpu', 'rss']
		.map((key) => {
			const { name, unit } = METRICS.find(({ id }) => id === key)!;
			const digits = unit === 'MB' || unit === '%' ? 0 : 1;
			const cell = (setup: 'frost' | 'frost-mods') => {
				const { mean, margin } = modResult(setup, key);
				return `<td>${number(mean, digits)} <small>± ${number(margin, digits)}</small></td>`;
			};
			return `<tr><th scope="row">${label({ name, unit })}</th>${cell('frost')}${cell('frost-mods')}</tr>`;
		})
		.join('')}</tbody>`;
}
const raw = one<HTMLAnchorElement>('#raw');
if (raw) {
	raw.href = rawRuns;
	one<HTMLAnchorElement>('#raw-newest')!.href = rawNewest;
}

// Bars grow when they come into view.
const grow = new IntersectionObserver((entries) => {
	for (const { target, isIntersecting } of entries) if (isIntersecting) target.classList.add('grown');
}, { threshold: 0.2 });
for (const chart of all('.compare, #scenes > div')) grow.observe(chart);

const motion = one<HTMLButtonElement>('#motion')!;
const showMotion = () => {
	motion.textContent = isMoving() ? 'Pause animations' : 'Play animations';
	document.documentElement.classList.toggle('still', !isMoving());
};
motion.addEventListener('click', () => setMoving(!isMoving()));
onMotion(showMotion);
showMotion();
