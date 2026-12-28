// Charts of the benchmark: bars with every launch and its interval, and every frame of a flight.
import { type Metric, SCENES, type Scene, type Series, result } from './data';
import { isMoving } from './landscape';

const capital = (word: string) => word[0].toUpperCase() + word.slice(1);

/** Rows of bars from zero. A dot is one launch, the line is the 95% interval. */
export function bars(metric: Metric, { setups, runs }: Series, scene?: Scene): string {
	const rows = setups.map((setup) => ({ ...setup, ...result(setup.id, metric.id, scene, runs) }));
	const top = Math.max(...rows.map((row) => Math.max(row.mean + row.margin, ...row.launches))) * 1.02;
	const at = (value: number) => `${((Math.max(0, value) / top) * 100).toFixed(2)}%`;
	const text = (value: number) => value.toLocaleString('en', { minimumFractionDigits: metric.digits, maximumFractionDigits: metric.digits });
	return rows
		.map(({ id, name, mean, margin, launches }) => {
			const tip = `${name}: ${text(mean)} ${metric.unit}, give or take ${text(margin)}. Launches: ${launches.map(text).join(', ')}`;
			return `<div class="bar ${id}" title="${tip}">
				<span class="who">${name}</span>
				<span class="track"><i style="width:${at(mean)}"></i><b style="left:${at(mean - margin)};right:calc(100% - ${at(mean + margin)})"></b>${launches.map((value) => `<u style="left:${at(value)}"></u>`).join('')}</span>
				<span class="value">${text(mean)}<small> ${metric.unit}</small></span></div>`;
		})
		.join('');
}

/** The large chart with a choice of what to compare. */
export function comparison(root: HTMLElement, series: Series) {
	const shown = series.metrics.filter((metric) => metric.title);
	root.innerHTML = `<div class="tabs" role="group" aria-label="What to compare">${shown
		.map(({ id, name }) => `<button type="button" data-id="${id}">${name}</button>`)
		.join('')}</div>
		<div aria-live="polite"><h4></h4><p class="note"></p></div><div class="bars"></div>
		<p class="key"><span><u></u>one launch</span><span><b></b>95% confidence interval</span><span class="direction"></span></p>`;
	const show = (id: string) => {
		const metric = shown.find((entry) => entry.id === id)!;
		for (const button of root.querySelectorAll('button')) button.setAttribute('aria-pressed', String(button.dataset.id === id));
		root.querySelector('h4')!.textContent = metric.title!;
		root.querySelector('.note')!.textContent = metric.note!;
		root.querySelector('.direction')!.textContent = `${capital(metric.better)} is better`;
		root.querySelector('.bars')!.innerHTML = bars(metric, series);
	};
	root.addEventListener('click', (event) => {
		const id = (event.target as HTMLElement).closest('button')?.dataset.id;
		if (id) show(id);
	});
	show('fps');
}

const FLIGHT_MS = 12_000;
const TOP_MS = 80;
const colour = (ms: number) => (ms > 100 / 3 ? '#ff7d72' : ms > 50 / 3 ? '#f2c063' : '#8ccbf0');

interface Lane {
	canvas: HTMLCanvasElement;
	count: HTMLElement;
	longest: HTMLElement;
	/** When each frame ended, and how long it took, in ms. */
	ends: Float64Array;
	frames: Float64Array;
}

/** Every frame of one 12 second flight, for all programs of a series, played at real speed. */
export async function flights(root: HTMLElement, all: Series[]) {
	const choice = (name: string, label: string, options: string[]) =>
		`<fieldset><legend>${label}</legend>${options
			.map((option, i) => `<label><input type="radio" name="${name}" value="${i}"${i ? '' : ' checked'}><span>${option}</span></label>`)
			.join('')}</fieldset>`;
	root.innerHTML = `<div class="choices">${choice('series', 'Series', all.map(({ name }) => name))}${choice('scene', 'Flight over', SCENES.map(capital))}${choice('launch', 'Launch', ['1', '2', '3', '4'])}<button type="button" class="button">Play again</button></div>
		<div class="lanes"></div>
		<p class="key"><span><i style="background:#8ccbf0"></i>up to 16.7 ms</span><span><i style="background:#f2c063"></i>up to 33.3 ms</span><span><i style="background:#ff7d72"></i>longer: a visible hitch</span><span>All charts end at ${TOP_MS} ms. The lines are at 16.7 and 33.3 ms.</span></p>
		<p class="tip" aria-hidden="true" hidden></p>`;
	const tip = root.querySelector<HTMLElement>('.tip')!;
	let data: { frames: Uint16Array; starts: number[] }[];
	try {
		data = await Promise.all(all.map(async ({ setups, frames: file }) => {
			const response = await fetch(new URL(file!, document.baseURI));
			if (!response.ok) throw new Error(String(response.status));
			const frames = Uint16Array.from((await response.json()) as number[]);
			const count = setups.length * 16;
			const starts = [count];
			for (let i = 0; i < count; i++) starts.push(starts[i] + frames[i]);
			return { frames, starts };
		}));
	} catch {
		root.innerHTML = '<p>The recorded frames could not be loaded. Reload the page to try again.</p>';
		return;
	}

	let lanes: Lane[] = [];
	let time = FLIGHT_MS;
	let clock = 0;
	const draw = () => {
		for (const { canvas, count, longest, ends, frames } of lanes) {
			const ratio = Math.min(2, devicePixelRatio);
			const width = Math.round(canvas.clientWidth * ratio);
			const height = Math.round(canvas.clientHeight * ratio);
			if (canvas.width !== width || canvas.height !== height) Object.assign(canvas, { width, height });
			const context = canvas.getContext('2d')!;
			context.clearRect(0, 0, width, height);
			// Several frames share a column. The longest one is shown, so no hitch is hidden.
			const columns = new Float64Array(width);
			let drawn = 0;
			let worst = 0;
			for (let i = 0; i < frames.length; i++) {
				const from = Math.floor(((ends[i] - frames[i]) / FLIGHT_MS) * width);
				const to = Math.min(width - 1, Math.max(from, Math.ceil((ends[i] / FLIGHT_MS) * width) - 1));
				for (let x = from; x <= to; x++) columns[x] = Math.max(columns[x], frames[i]);
				if (ends[i] <= time || time >= FLIGHT_MS) {
					drawn++;
					worst = Math.max(worst, frames[i]);
				}
			}
			const now = (time / FLIGHT_MS) * width;
			for (let x = 0; x < width; x++) {
				const tall = Math.min(1, columns[x] / TOP_MS) * height;
				context.globalAlpha = x <= now ? 1 : 0.22;
				context.fillStyle = colour(columns[x]);
				context.fillRect(x, height - tall, 1, tall);
			}
			context.globalAlpha = 0.28;
			context.fillStyle = '#e7eef1';
			for (const line of [50 / 3, 100 / 3]) context.fillRect(0, Math.round(height * (1 - line / TOP_MS)), width, 1);
			context.globalAlpha = 1;
			if (time < FLIGHT_MS) context.fillRect(now, 0, ratio, height);
			count.textContent = drawn.toLocaleString('en');
			longest.textContent = worst.toFixed(0);
		}
	};
	let started = 0;
	const step = (now: number) => {
		started ||= now;
		time = Math.min(FLIGHT_MS, now - started);
		draw();
		if (time < FLIGHT_MS) clock = requestAnimationFrame(step);
	};
	const play = () => {
		cancelAnimationFrame(clock);
		started = 0;
		time = isMoving() ? 0 : FLIGHT_MS;
		draw();
		if (isMoving()) clock = requestAnimationFrame(step);
	};
	const load = () => {
		const picked = (name: string) => Number(root.querySelector<HTMLInputElement>(`input[name=${name}]:checked`)!.value);
		const [series, scene, launch] = [picked('series'), picked('scene'), picked('launch')];
		const { setups } = all[series];
		const { frames: recorded, starts } = data[series];
		root.querySelector('.lanes')!.innerHTML = setups
			.map(({ id, name }) => `<div class="lane ${id}"><div><strong>${name}</strong><span><b class="count">0</b> frames</span><span>longest <b class="longest">0</b> ms</span></div><canvas role="img"></canvas></div>`)
			.join('');
		lanes = [...root.querySelectorAll<HTMLElement>('.lane')].map((lane, setup) => {
			const flight = setup * 16 + launch * 4 + scene;
			const frames = Float64Array.from(recorded.subarray(starts[flight], starts[flight + 1]), (value) => value / 50);
			let sum = 0;
			const canvas = lane.querySelector('canvas')!;
			canvas.setAttribute('aria-label', `${setups[setup].name}, ${SCENES[scene]}, launch ${launch + 1}: ${frames.length} frames in 12 seconds, the longest ${Math.max(...frames).toFixed(0)} ms`);
			return {
				canvas, frames, ends: frames.map((ms) => (sum += ms)),
				count: lane.querySelector<HTMLElement>('.count')!, longest: lane.querySelector<HTMLElement>('.longest')!,
			};
		});
	};
	load();
	draw();
	root.addEventListener('change', () => {
		load();
		play();
	});
	root.querySelector('button')!.addEventListener('click', play);
	new ResizeObserver(draw).observe(root);
	const once = new IntersectionObserver(([entry]) => {
		if (!entry.isIntersecting) return;
		once.disconnect();
		play();
	}, { threshold: 0.35 });
	once.observe(root.querySelector('.lanes')!);
	root.addEventListener('pointermove', (event) => {
		const lane = lanes.find(({ canvas }) => canvas === event.target);
		tip.hidden = !lane;
		if (!lane) return;
		const at = (event.offsetX / lane.canvas.clientWidth) * FLIGHT_MS;
		// The longest frame within three pixels, because that is the one that can be seen.
		const near = (3 / lane.canvas.clientWidth) * FLIGHT_MS;
		let found = 0;
		lane.ends.forEach((end, i) => {
			if (end >= at - near && end - lane.frames[i] <= at + near) found = Math.max(found, lane.frames[i]);
		});
		tip.textContent = `${(at / 1000).toFixed(1)} s: ${found.toFixed(1)} ms`;
		const box = root.getBoundingClientRect();
		tip.style.left = `${Math.min(event.clientX - box.left + 12, box.width - 130)}px`;
		tip.style.top = `${event.clientY - box.top - 40}px`;
	});
	root.addEventListener('pointerleave', () => (tip.hidden = true));
}
