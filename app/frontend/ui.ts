// 画面のどこからでも使う小さな道具
import type { GitError } from '../../bindings/GitError';

export const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

/** 要素を作る。`text` は textContent に入れる */
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text?: string): HTMLElementTagNameMap[K] {
	const e = document.createElement(tag);
	if (cls) e.className = cls;
	if (text !== undefined) e.textContent = text;
	return e;
}

export function errorText(e: unknown): string {
	const g = e as GitError;
	switch (g?.kind) {
		case 'gitNotFound': return 'Git が見つかりません。Git をインストールしてください。';
		case 'unsupportedGitVersion': return `Git ${g.found} は古すぎます。2.40 以降にしてください。`;
		case 'notARepository': return 'Git のリポジトリではありません。';
		case 'failed': case 'conflict': return g.stderr;
		case 'parse': case 'io': return g.detail;
		default: return String(e);
	}
}

export function toast(text: string, error = false) {
	const e = h('div', 'toast' + (error ? ' error' : ''), text);
	$('toasts').append(e);
	setTimeout(() => e.remove(), error ? 8000 : 3000);
}

const pad = (n: number) => String(n).padStart(2, '0');
export function formatTime(sec: number): string {
	const d = new Date(sec * 1000);
	return `${d.getFullYear()}/${pad(d.getMonth() + 1)}/${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export const baseName = (p: string) => p.replace(/[\\/]+$/, '').split(/[\\/]/).pop() ?? p;

/** 重ねて出すダイアログ。閉じるときに呼ぶ関数を返す */
export function modal(content: HTMLElement, onClose?: () => void): () => void {
	const overlay = h('div', 'overlay');
	overlay.append(content);
	const close = () => {
		overlay.remove();
		document.removeEventListener('keydown', onKey, true);
		onClose?.();
	};
	const onKey = (ev: KeyboardEvent) => {
		if (ev.key === 'Escape') { ev.stopPropagation(); close(); }
	};
	overlay.addEventListener('mousedown', ev => { if (ev.target === overlay) close(); });
	document.addEventListener('keydown', onKey, true);
	document.body.append(overlay);
	return close;
}

/** 読み込み中の表示(スピナーと文言) */
export function loadingEl(text = '読み込んでいます…'): HTMLElement {
	const e = h('div', 'loading');
	e.append(spinner(), h('span', '', text));
	return e;
}

/** グラフの丸に見立てた3つの点が、線の上で順に跳ねる */
export function spinner(): HTMLElement {
	const e = h('span', 'spinner');
	e.append(h('i'), h('i'), h('i'));
	return e;
}
