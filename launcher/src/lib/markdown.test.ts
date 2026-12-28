import { describe, expect, it } from 'vitest';
import { parseMarkdown, spans } from './markdown';

describe('descriptions', () => {
	it('become plain data', () => {
		const blocks = parseMarkdown(
			'# Big *map*\n\nOne\ntwo **three** and `code` [there](https://example.org).\n\n---\n- a\n2. b\n```\n<b>\n```',
		);
		expect(blocks).toEqual([
			{ kind: 'heading', spans: [{ text: 'Big ' }, { text: 'map', look: 'italic' }] },
			{
				kind: 'text',
				spans: [
					{ text: 'One two ' },
					{ text: 'three', look: 'bold' },
					{ text: ' and ' },
					{ text: 'code', look: 'code' },
					{ text: ' ' },
					{ text: 'there', look: 'link' },
					{ text: '.' },
				],
			},
			{ kind: 'item', spans: [{ text: 'a' }] },
			{ kind: 'item', spans: [{ text: 'b' }] },
			{ kind: 'code', text: '<b>' },
		]);
	});

	it('show pictures only from Modrinth and never HTML', () => {
		const blocks = parseMarkdown(
			'<center><script>evil()</script>Hi</center>\n![a](https://cdn.modrinth.com/a.png)\n[![b](https://track.example/b.png)](https://x.y)\n<img src="https://cdn.modrinth.com/c.png" width=3>',
		);
		expect(blocks).toEqual([
			{ kind: 'text', spans: [{ text: 'evil()Hi' }] },
			{ kind: 'picture', url: 'https://cdn.modrinth.com/a.png', title: 'a' },
			{ kind: 'picture', url: 'https://cdn.modrinth.com/c.png', title: '' },
		]);
	});

	it('leaves names with underscores alone', () => {
		expect(spans('my_mod_name 2 * 3 * 4')).toEqual([{ text: 'my_mod_name 2 * 3 * 4' }]);
	});
});
