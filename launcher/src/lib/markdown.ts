// Reads the descriptions of projects. They are written by strangers in Markdown with HTML in it,
// so everything becomes plain data here and nothing is ever used as HTML.

export interface Span {
	text: string;
	look?: 'bold' | 'italic' | 'code' | 'link';
}

export type Block =
	| { kind: 'heading' | 'text' | 'item'; spans: Span[] }
	| { kind: 'code'; text: string }
	| { kind: 'picture'; url: string; title: string };

/** The launcher shows pictures only from here. Others would tell strangers who looks. */
const PICTURES = 'https://cdn.modrinth.com/';

const plain = (text: string) =>
	text
		.replace(/<[^>]*>/g, '')
		.replace(/&nbsp;/g, ' ')
		.replace(/&lt;/g, '<')
		.replace(/&gt;/g, '>')
		.replace(/&quot;/g, '"')
		.replace(/&#39;/g, "'")
		.replace(/&amp;/g, '&');

export function spans(line: string): Span[] {
	const found: Span[] = [];
	const add = (text: string, look?: Span['look']) => {
		if (text) found.push(look ? { text, look } : { text });
	};
	let from = 0;
	// Code, link, bold, italic.
	const marks = /`([^`]+)`|\[([^\]]*)\]\([^)\s]*(?:\s+"[^"]*")?\)|(\*\*|__)(.+?)\3|(?<![\w*])([*_])(\S(?:.*?\S)?)\5(?![\w*])/g;
	const text = plain(line);
	for (const match of text.matchAll(marks)) {
		add(text.slice(from, match.index));
		if (match[1] !== undefined) add(match[1], 'code');
		else if (match[2] !== undefined) add(match[2].replace(/[*_`]/g, ''), 'link');
		else if (match[4] !== undefined) add(match[4].replace(/\[([^\]]*)\]\([^)]*\)/g, '$1'), 'bold');
		else add(match[6] ?? '', 'italic');
		from = match.index + match[0].length;
	}
	add(text.slice(from));
	return found;
}

export function parseMarkdown(source: string): Block[] {
	const blocks: Block[] = [];
	let words: string[] = [];
	let code: string[] | null = null;
	const close = () => {
		const line = words.join(' ').trim();
		words = [];
		const found = spans(line);
		if (found.some((span) => span.text.trim())) blocks.push({ kind: 'text', spans: found });
	};
	const picture = (url: string, title: string) => {
		if (url.startsWith(PICTURES)) blocks.push({ kind: 'picture', url, title: plain(title) });
	};
	const text = source.replace(/\r/g, '').replace(/<!--[\s\S]*?-->/g, '').replace(/<br\s*\/?>/gi, '\n\n');
	for (const raw of text.split('\n')) {
		if (/^\s*(```|~~~)/.test(raw)) {
			close();
			if (code) blocks.push({ kind: 'code', text: code.join('\n') });
			code = code ? null : [];
			continue;
		}
		if (code) {
			code.push(raw);
			continue;
		}
		const pictures = [
			...raw.matchAll(/!\[([^\]]*)\]\(\s*<?([^)\s>]+)[^)]*\)/g),
			...[...raw.matchAll(/<img\b[^>]*?\bsrc=["']?([^"'\s>]+)[^>]*>/gi)].map((m) => [m[0], '', m[1]]),
		];
		// A picture inside a link leaves an empty link behind.
		const line = raw
			.replace(/!\[[^\]]*\]\([^)]*\)/g, '')
			.replace(/<img\b[^>]*>/gi, '')
			.replace(/\[\s*\]\([^)]*\)/g, '')
			.trim();
		const heading = /^#{1,6}\s+(.*?)\s*#*$/.exec(line) ?? /^<h[1-6][^>]*>(.*?)<\/h[1-6]>$/i.exec(line);
		const item = /^(?:[-*+]|\d+[.)])\s+(.*)$/.exec(line) ?? /^<li[^>]*>(.*?)(?:<\/li>)?$/i.exec(line);
		if (line === '' || /^([-*_])(\s*\1){2,}$/.test(line)) close();
		else if (heading || item) {
			close();
			blocks.push({ kind: heading ? 'heading' : 'item', spans: spans((heading ?? item)?.[1] ?? '') });
		} else words.push(line.replace(/^>\s?/, ''));
		if (pictures.length > 0) close();
		for (const [, title, url] of pictures) picture(url ?? '', title ?? '');
	}
	close();
	if (code) blocks.push({ kind: 'code', text: code.join('\n') });
	return blocks;
}
