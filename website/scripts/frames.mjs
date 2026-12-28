// Packs the raw frame times of the benchmark into public/ for the flight charts.
// node scripts/frames.mjs <NEWEST or DECEMBER_26> <folder with frost-rd12-0.json and so on, as bench.py writes them>
// Format, a list of numbers: 16 counts for each setup, then every frame in units of 0.02 ms,
// in the order of the series' setups, launch 0 to 3, SCENES of src/data.ts.
import fs from 'node:fs';
import * as data from '../src/data.ts';

const { setups, frames: file } = data[process.argv[2]];

const counts = [];
const frames = [];
for (const { id } of setups) {
	for (let round = 0; round < 4; round++) {
		const run = JSON.parse(fs.readFileSync(`${process.argv[3]}/${id}-rd12-${round}.json`, 'utf8'));
		for (const scene of data.SCENES) {
			const list = run.scenes[scene].frame_ms;
			counts.push(list.length);
			for (const ms of list) {
				if (ms * 50 > 65535) throw new Error(`a frame of ${ms} ms does not fit`);
				frames.push(Math.round(ms * 50));
			}
		}
	}
}
fs.writeFileSync(`public/${file}`, JSON.stringify([...counts, ...frames]));
console.log(`${counts.length} flights, ${frames.length} frames`);
