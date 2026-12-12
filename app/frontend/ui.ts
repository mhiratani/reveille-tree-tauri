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
		case 'diffToolNotConfigured': return '差分エディタが設定されていません。';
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

/** 今からどれくらい前かを書く。1週間より前は日付にする */
export function relativeTime(sec: number): string {
	const diff = Date.now() / 1000 - sec;
	if (diff < 60) return 'たった今';
	if (diff < 3600) return `${Math.floor(diff / 60)}分前`;
	if (diff < 86400) return `${Math.floor(diff / 3600)}時間前`;
	if (diff < 86400 * 7) return `${Math.floor(diff / 86400)}日前`;
	return formatTime(sec).slice(0, 10);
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

/** 読み込み中の表示。文字は出さず、跳ねる点だけを置いた領域の真ん中に出す */
export function loadingEl(): HTMLElement {
	const e = h('div', 'loading');
	e.setAttribute('role', 'status');
	e.setAttribute('aria-label', '読み込み中');
	e.append(spinner());
	return e;
}

/** グラフの丸に見立てた3つの点が、順に跳ねる */
export function spinner(): HTMLElement {
	const e = h('span', 'spinner');
	e.append(h('i'), h('i'), h('i'));
	return e;
}

/** アイコンだけのボタン。名前はマウスを乗せたときの説明に出す */
export function iconButton(svg: string, label: string, onClick: () => void): HTMLButtonElement {
	const b = h('button', 'icon-btn');
	b.type = 'button';
	b.title = label;
	b.setAttribute('aria-label', label);
	b.innerHTML = svg;
	b.addEventListener('click', onClick);
	return b;
}

/**
 * アプリの設定ダイアログを開く。`section` は最初に見せる項目
 * TODO: 設定ダイアログは未実装(画面 設計書 §4)。いまは案内だけを出す
 */
export function openSettings(section: 'diffTool') {
	const what = { diffTool: '差分エディタ' }[section];
	toast(`${what}の設定ダイアログは準備中です。いまは Git の diff.guitool か diff.tool を設定してください。`, true);
}
