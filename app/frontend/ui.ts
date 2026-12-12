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
		case 'sshFailed': return `SSH でつながりませんでした: ${g.detail}`;
		case 'remoteGitNotFound': return 'つながりましたが、SSH 先に git が見つかりません。';
		case 'notSupportedOverSsh': return 'SSH 先のリポジトリでは、この操作は行えません。';
		case 'invalidInput': return g.detail;
		default: return e instanceof Error ? e.message : String(e);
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
/** 開いているダイアログ。重ねて開いたときは、いちばん上だけが Esc で閉じる */
const modalStack: HTMLElement[] = [];

export function modal(content: HTMLElement, onClose?: () => void): () => void {
	const overlay = h('div', 'overlay');
	overlay.append(content);
	modalStack.push(overlay);
	let closed = false;
	const close = () => {
		if (closed) return;
		closed = true;
		overlay.remove();
		modalStack.splice(modalStack.indexOf(overlay), 1);
		document.removeEventListener('keydown', onKey, true);
		onClose?.();
	};
	const onKey = (ev: KeyboardEvent) => {
		if (ev.key === 'Escape' && modalStack[modalStack.length - 1] === overlay) { ev.stopPropagation(); close(); }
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

let settingsOpener: (focus?: 'diffTool') => void = () => { };
export function setSettingsOpener(open: (focus?: 'diffTool') => void) { settingsOpener = open; }

/** 設定の画面を開く。`focus` を指定すると、その項目を目立たせて開く */
export function openSettings(focus?: 'diffTool') {
	settingsOpener(focus);
}

/** 確認と入力のダイアログの共通部分。OK で `value()` の値、キャンセル・Esc で null を返す */
function ask<T>(title: string, body: HTMLElement[], okLabel: string, value: () => T, danger = false): Promise<T | null> {
	return new Promise(resolve => {
		const box = h('div', 'modal dialog');
		const cancel = h('button', '', 'キャンセル');
		const ok = h('button', danger ? 'danger' : 'primary', okLabel);
		const buttons = h('div', 'buttons');
		buttons.append(cancel, ok);
		box.append(h('h3', '', title), ...body, buttons);
		let result: T | null = null;
		const close = modal(box, () => resolve(result));
		cancel.addEventListener('click', close);
		ok.addEventListener('click', () => { result = value(); close(); });
		box.addEventListener('keydown', ev => {
			if (ev.key === 'Enter' && !(ev.target instanceof HTMLButtonElement)) { ev.preventDefault(); ok.click(); }
		});
		const input = box.querySelector('input');
		(input ?? ok).focus();
		input?.select();
	});
}

/** はい・いいえを聞く。`okLabel` は操作を表す語にする(例:「一覧から外す」) */
export async function confirmDialog(title: string, message: string, okLabel: string, danger = false): Promise<boolean> {
	return (await ask(title, [h('p', 'msg', message)], okLabel, () => true, danger)) === true;
}

/** 1行の文字を入力してもらう。空にして OK したときも、その空の文字を返す */
export function inputDialog(title: string, label: string, initial: string, okLabel: string): Promise<string | null> {
	const input = h('input');
	input.value = initial;
	const field = h('label', 'field');
	field.append(h('span', '', label), input);
	return ask(title, [field], okLabel, () => input.value);
}
