// The modules of Frost Native. Some work in a small imitation of its HUD editor: drag, snap, colours, live keys.
import { isMoving } from './landscape';

// COLORS of engine/client/src/modules.rs, without Coal, which is for light backgrounds.
const COLOURS = { Snow: '#e7eef1', Ice: '#8ccbf0', Mint: '#7ee0c8', Moss: '#96dc82', Amber: '#e9bd6b', Coral: '#f2857c', Violet: '#bea0f0' };
const SNAP = 10;
type Entry = [name: string, about: string, works?: string];
/** Names and descriptions of engine/client/src/modules.rs. The third entry is what the switch here turns on. */
const MODULES: Record<string, Entry[]> = {
	'On your screen': [
		['Frame rate', 'Frames in a second.', 'fps'],
		['Keystrokes', 'The keys that you hold.', 'keys'],
		['Clicks', 'Clicks in a second.', 'clicks'],
		['Clock', 'The time where you are.', 'clock'],
		['Coordinates', 'Where you are.'],
		['Compass', 'A band with the directions.'],
		['Ping', 'How long the server takes to answer.'],
		['Armour', 'What you wear and hold, and how long it lasts.'],
		['Effects', 'Potion effects with the time that they last.'],
		['Looking at', 'Name of the block in front of you.'],
		['Speed', 'Blocks in a second over the ground.'],
		['World time', 'Day and hour in the world.'],
		['Server', 'Its address and the time since you joined.'],
		['Computer', 'Processor and memory that Frost uses.'],
		['Frost Pulse', 'A bar for every frame, and what makes them slow.'],
		['Minecraft’s display', 'Hide the hotbar, hearts or scoreboard, each by itself.'],
	],
	'Your view': [
		['Zoom', 'Brings what is far away closer.', 'zoom'],
		['Time of day', 'The sky stays at one hour. Only you see it.', 'night'],
		['Full brightness', 'Dark places are as bright as day.', 'bright'],
		['Freelook', 'Look around while you walk on. Some servers forbid it.'],
		['Crosshair', 'Your own instead of Minecraft’s.'],
		['Clear weather', 'Rain and snow are not drawn.'],
		['Block outline', 'The lines around the block that you look at.'],
		['Calm camera', 'Damage and speed move the view less.'],
		['Low fire', 'Flames cover less of the view when you burn.'],
		['Chat', 'When each line came, and how dark it is behind them.'],
	],
	Controls: [
		['Toggle sprint', 'One press keeps you sprinting.'],
		['Toggle sneak', 'One press keeps you sneaking.'],
	],
};
const ON = ['fps', 'keys', 'clicks', 'clock'];
const KEYS = ['KeyW', 'KeyA', 'KeyS', 'KeyD', 'Space'];

export function hud(root: HTMLElement) {
	const part = (id: string, name: string, html: string, style: string) =>
		`<div class="part ${id}" tabindex="0" role="group" aria-label="${name}. Move it with the arrow keys." style="${style}">${html}</div>`;
	root.innerHTML = `<div class="stage"><img src="img/mountain.webp" width="1210" height="590" alt="Snowy mountains in Minecraft, drawn by Frost Native" draggable="false">
		<i class="guide x" hidden></i><i class="guide y" hidden></i>
		${part('fps', 'Frame rate', '<b>60</b> <small>FPS</small>', 'left:3%;top:6%')}
		${part('clock', 'Clock', '<b></b>', 'left:88%;top:6%')}
		${part('clicks', 'Clicks', '<b>0</b> <small>CPS</small>', 'left:3%;top:20%')}
		${part('keys', 'Keystrokes', '<kbd data-key="KeyW">W</kbd><kbd data-key="KeyA">A</kbd><kbd data-key="KeyS">S</kbd><kbd data-key="KeyD">D</kbd><kbd data-key="Space">Space</kbd>', 'left:80%;top:62%')}
		</div><fieldset class="swatches"><legend>Colour</legend>${Object.entries(COLOURS)
			.map(([name, hex], i) => `<label style="--c:${hex}"><input type="radio" name="colour" value="${hex}"${i === 1 ? ' checked' : ''}><span>${name}</span></label>`)
			.join('')}</fieldset>
		<p class="hint">The modules with a switch work in the picture above. The rest are in the client.</p>
		<div class="modules">${Object.entries(MODULES)
			.map(([group, list]) => `<div><h3>${group}</h3><ul>${list
				.map(([name, about, works]) => {
					const text = `<span><strong>${name}</strong>${about}</span>`;
					return `<li>${works ? `<label>${text}<input type="checkbox" role="switch" value="${works}"${ON.includes(works) ? ' checked' : ''}></label>` : text}</li>`;
				})
				.join('')}</ul></div>`)
			.join('')}</div>`;
	const stage = root.querySelector<HTMLElement>('.stage')!;
	const [guideX, guideY] = root.querySelectorAll<HTMLElement>('.guide');

	const place = (part: HTMLElement, x: number, y: number, snap: boolean) => {
		const right = stage.clientWidth - part.offsetWidth;
		const bottom = stage.clientHeight - part.offsetHeight;
		const near = (value: number, target: number) => snap && Math.abs(value - target) < SNAP;
		// The middle of the picture attracts first, then its edges with a margin.
		const pull = (value: number, end: number) => [end / 2, SNAP, end - SNAP].find((target) => near(value, target)) ?? value;
		const left = Math.max(0, Math.min(right, pull(x, right)));
		const top = Math.max(0, Math.min(bottom, pull(y, bottom)));
		guideX.hidden = !snap || left !== right / 2;
		guideY.hidden = !snap || top !== bottom / 2;
		part.style.left = `${(left / stage.clientWidth) * 100}%`;
		part.style.top = `${(top / stage.clientHeight) * 100}%`;
	};
	const parts = root.querySelectorAll<HTMLElement>('.part');
	for (const part of parts) {
		part.addEventListener('pointerdown', (event) => {
			const [dx, dy] = [event.clientX - part.offsetLeft, event.clientY - part.offsetTop];
			part.setPointerCapture(event.pointerId);
			const move = (to: PointerEvent) => place(part, to.clientX - dx, to.clientY - dy, true);
			part.addEventListener('pointermove', move);
			part.addEventListener('lostpointercapture', () => {
				part.removeEventListener('pointermove', move);
				guideX.hidden = guideY.hidden = true;
			}, { once: true });
		});
		part.addEventListener('keydown', (event) => {
			const step = { ArrowLeft: [-8, 0], ArrowRight: [8, 0], ArrowUp: [0, -8], ArrowDown: [0, 8] }[event.key];
			if (!step) return;
			event.preventDefault();
			place(part, part.offsetLeft + step[0], part.offsetTop + step[1], false);
		});
	}
	// A narrower window makes the picture smaller, but not the parts.
	new ResizeObserver(() => parts.forEach((part) => place(part, part.offsetLeft, part.offsetTop, false))).observe(stage);

	const press = (event: KeyboardEvent, down: boolean) => {
		if (!KEYS.includes(event.code)) return;
		root.querySelector(`[data-key=${event.code}]`)!.classList.toggle('down', down);
		if (event.code === 'Space' && stage.contains(document.activeElement)) event.preventDefault();
	};
	addEventListener('keydown', (event) => press(event, true));
	addEventListener('keyup', (event) => press(event, false));
	addEventListener('blur', () => root.querySelectorAll('.down').forEach((key) => key.classList.remove('down')));

	let clicks: number[] = [];
	const count = root.querySelector('.clicks b')!;
	stage.addEventListener('pointerdown', () => clicks.push(performance.now()));
	root.addEventListener('change', ({ target }) => {
		const { type, value, checked } = target as HTMLInputElement;
		if (type === 'radio') stage.style.setProperty('--part', value);
		else if (ON.includes(value)) stage.querySelector<HTMLElement>(`.${value}`)!.hidden = !checked;
		else stage.classList.toggle(value, checked);
	});

	const fps = root.querySelector('.fps b')!;
	const clock = root.querySelector('.clock b')!;
	let frames = 0;
	let since = performance.now();
	let seen = false;
	const tick = () => {
		if (!seen) return;
		frames++;
		requestAnimationFrame(tick);
	};
	new IntersectionObserver(([entry]) => {
		const was = seen;
		seen = entry.isIntersecting;
		frames = 0;
		since = performance.now();
		if (seen && !was) requestAnimationFrame(tick);
	}).observe(stage);
	const update = () => {
		clock.textContent = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
		const now = performance.now();
		clicks = clicks.filter((at) => now - at < 1000);
		count.textContent = String(clicks.length);
		if (!seen || now - since < 900 || !isMoving()) return;
		fps.textContent = String(Math.round((frames * 1000) / (now - since)));
		frames = 0;
		since = now;
	};
	update();
	setInterval(update, 200);
}
