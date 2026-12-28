// Draws the application icon from the official logo outlines: the Frost mark on the logo's
// own near-black. Run it again only if src/art/logo.json changes.
//
// Usage: node scripts/make-icon.mjs (Node 22.18 or newer, which reads TypeScript)
import { mkdir, writeFile } from 'node:fs/promises';
import { crc32, deflateSync } from 'node:zlib';
import { coverage, LOGO, MARK_BOX } from '../src/art/logo.ts';

const BACKGROUND = [8, 10, 18];
const WHITE = [238, 238, 240];
const BLUE = [125, 181, 219];

const chunk = (type, data) => {
	const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
	const out = Buffer.alloc(body.length + 8);
	out.writeUInt32BE(data.length, 0);
	body.copy(out, 4);
	out.writeUInt32BE(crc32(body), body.length + 4);
	return out;
};

const png = (size) => {
	// Small icons use more of the square, so the mark stays readable in the taskbar.
	const [left, top, width, height] = MARK_BOX;
	const unit = width / (size * (size <= 32 ? 0.86 : 0.72));
	const startX = left - (size * unit - width) / 2;
	const startY = top - (size * unit - height) / 2;
	const rows = [];
	for (let y = 0; y < size; y++) {
		rows.push(0); // no PNG filter for this row
		for (let x = 0; x < size; x++) {
			const at = [startX + x * unit, startY + y * unit, unit, 8];
			const white = coverage(LOGO.mark, ...at);
			const blue = coverage(LOGO.shard, ...at);
			const mix = (part) =>
				Math.round(WHITE[part] * white + BLUE[part] * blue + BACKGROUND[part] * (1 - white - blue));
			rows.push(mix(0), mix(1), mix(2), 255);
		}
	}
	const header = Buffer.alloc(13);
	header.writeUInt32BE(size, 0);
	header.writeUInt32BE(size, 4);
	header.set([8, 6, 0, 0, 0], 8); // 8 bits per channel, RGBA
	return Buffer.concat([
		Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
		chunk('IHDR', header),
		chunk('IDAT', deflateSync(Buffer.from(rows), { level: 9 })),
		chunk('IEND', Buffer.alloc(0)),
	]);
};

const ico = (sizes) => {
	const images = sizes.map(png);
	const head = Buffer.alloc(6 + 16 * sizes.length);
	head.writeUInt16LE(1, 2);
	head.writeUInt16LE(sizes.length, 4);
	let offset = head.length;
	images.forEach((image, index) => {
		const at = 6 + 16 * index;
		head.writeUInt8(sizes[index] % 256, at); // 0 means 256
		head.writeUInt8(sizes[index] % 256, at + 1);
		head.writeUInt16LE(1, at + 4);
		head.writeUInt16LE(32, at + 6);
		head.writeUInt32LE(image.length, at + 8);
		head.writeUInt32LE(offset, at + 12);
		offset += image.length;
	});
	return Buffer.concat([head, ...images]);
};

const folder = new URL('../src-tauri/icons/', import.meta.url);
await mkdir(folder, { recursive: true });
await writeFile(new URL('icon.ico', folder), ico([16, 20, 24, 32, 40, 48, 64, 128, 256]));
await writeFile(new URL('icon.png', folder), png(256));
