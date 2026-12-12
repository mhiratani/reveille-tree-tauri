// コミットのメッセージの Markdown を整形する(FR-DT-13)。メッセージは HTML として解釈せず、要素を組み立てて出す
import { type IssueLink, linkify } from './settings';
import { h } from './ui';

/** 整形したメッセージ。リンクのクリックで `open` に URL を渡す */
export function renderMessage(text: string, links: IssueLink[], open: (url: string) => void): HTMLElement {
	const root = h('div', 'dt-message md');
	const lines = text.replace(/\r\n?/g, '\n').split('\n');
	let para: string[] = [];
	let list: HTMLElement | null = null;
	const flushPara = () => {
		if (!para.length) return;
		const p = h('p');
		p.append(...inline(para.join('\n'), links, open));
		root.append(p);
		para = [];
	};
	const endList = () => { list = null; };
	for (let i = 0; i < lines.length; i++) {
		const line = lines[i];
		// コードの囲み。閉じていなければ最後までをコードにする
		const fence = /^\s*(```|~~~)/.exec(line);
		if (fence) {
			flushPara(); endList();
			const body: string[] = [];
			while (++i < lines.length && !lines[i].trimStart().startsWith(fence[1])) body.push(lines[i]);
			const pre = h('pre');
			pre.append(h('code', '', body.join('\n')));
			root.append(pre);
			continue;
		}
		const heading = /^(#{1,6})\s+(.*)$/.exec(line);
		if (heading) {
			flushPara(); endList();
			const el = h('div', `md-h md-h${Math.min(heading[1].length, 3)}`);
			el.append(...inline(heading[2], links, open));
			root.append(el);
			continue;
		}
		const item = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/.exec(line);
		if (item) {
			flushPara();
			const ordered = /\d/.test(item[2]);
			if (!list || (list.tagName === 'OL') !== ordered) {
				list = ordered ? h('ol') : h('ul');
				root.append(list);
			}
			const li = h('li');
			if (item[1].length >= 2) li.classList.add('md-nested');
			li.append(...inline(item[3], links, open));
			list.append(li);
			continue;
		}
		if (!line.trim()) { flushPara(); endList(); continue; }
		// 箇条書きの次の行が字下げされていれば、同じ項目の続きにする
		if (list && /^\s{2,}\S/.test(line) && list.lastElementChild) {
			list.lastElementChild.append('\n', ...inline(line.trim(), links, open));
			continue;
		}
		endList();
		para.push(line);
	}
	flushPara();
	return root;
}

const INLINE = /(`+)([\s\S]*?[^`])\1(?!`)|\*\*([^*\n]+)\*\*|__([^_\n]+)__|(?<![\w*])\*([^*\s][^*\n]*?)\*(?![\w*])|(?<![\w_])_([^_\s][^_\n]*?)_(?![\w_])|\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)|(https?:\/\/[^\s<>()]+[^\s<>().,;:!?'"])/g;

/** 1行(か1段落)の中の整形。コード、太字、斜体、リンク、URL。それ以外の文字は Issue へのリンクの規則に通す */
function inline(text: string, links: IssueLink[], open: (url: string) => void): Node[] {
	const out: Node[] = [];
	const plain = (s: string) => {
		for (const part of linkify(s, links)) {
			out.push(typeof part === 'string' ? document.createTextNode(part) : anchor(part.text, part.url, open));
		}
	};
	let last = 0;
	for (const m of text.matchAll(INLINE)) {
		plain(text.slice(last, m.index));
		last = m.index! + m[0].length;
		if (m[2] != null) out.push(h('code', '', m[2].replace(/^ (.*) $/, '$1')));
		else if (m[3] != null || m[4] != null) { const b = h('strong'); b.append(...inline(m[3] ?? m[4], links, open)); out.push(b); }
		else if (m[5] != null || m[6] != null) { const e = h('em'); e.append(...inline(m[5] ?? m[6], links, open)); out.push(e); }
		else if (m[7] != null) out.push(anchor(m[7], m[8], open));
		else out.push(anchor(m[9], m[9], open));
	}
	plain(text.slice(last));
	return out;
}

function anchor(text: string, url: string, open: (url: string) => void): HTMLElement {
	const a = h('a', 'link', text);
	a.title = url;
	a.addEventListener('click', () => open(url));
	return a;
}
