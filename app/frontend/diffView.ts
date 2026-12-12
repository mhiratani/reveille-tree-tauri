// ファイルの差分を左右に並べて表示する(FR-DT-05、FR-DT-07)
import { invoke } from '@tauri-apps/api/core';
import type { FileDiff } from '../../bindings/FileDiff';
import type { DiffLine } from '../../bindings/DiffLine';
import { errorText, h, loadingEl, modal } from './ui';

export interface DiffTarget {
	repo: string;
	/** 変更前のリビジョン。null なら何もない状態 */
	from: string | null;
	/** 変更後のリビジョン。null なら作業ツリー */
	to: string | null;
	path: string;
	oldPath: string | null;
	/** 見出しに出す、比べているものの説明 */
	label: string;
}

const CONTEXT = 3;
const WHOLE = 1_000_000;

export function showDiff(t: DiffTarget) {
	const box = h('div', 'modal viewer');
	const head = h('header');
	const title = h('span', 't', t.oldPath ? `${t.oldPath} → ${t.path}` : t.path);
	const sub = h('span', 'sub', t.label);
	const whole = h('button', '', 'ファイル全体');
	const closeBtn = h('button', '', '閉じる');
	head.append(title, sub, whole, closeBtn);
	const content = h('div', 'content');
	box.append(head, content);
	const close = modal(box);
	closeBtn.addEventListener('click', close);

	let context = CONTEXT;
	const load = async () => {
		whole.textContent = context === CONTEXT ? 'ファイル全体' : '変更の周りだけ';
		whole.disabled = true;
		content.replaceChildren(loadingEl('差分を読み込んでいます…'));
		try {
			const d = await invoke<FileDiff>('file_diff', { repo: t.repo, from: t.from, to: t.to, path: t.path, oldPath: t.oldPath, context });
			content.replaceChildren(render(d));
		} catch (e) {
			content.replaceChildren(h('div', 'err', errorText(e)));
		}
		whole.disabled = false;
	};
	whole.addEventListener('click', () => { context = context === CONTEXT ? WHOLE : CONTEXT; load(); });
	load();
}

/** 削除の並びと追加の並びを左右に組にして、1行ずつの表にする */
function render(d: FileDiff): HTMLElement {
	if (d.binary) return h('div', 'note', 'バイナリのファイルなので差分を表示できません');
	if (d.hunks.length === 0) return h('div', 'note', '差分はありません');
	const table = h('table', 'diff');
	d.hunks.forEach((hunk, i) => {
		if (i > 0) {
			const tr = h('tr', 'skip');
			const td = h('td', '', '⋯');
			td.colSpan = 4;
			tr.append(td);
			table.append(tr);
		}
		let removed: DiffLine[] = [];
		let added: DiffLine[] = [];
		const flush = () => {
			for (let k = 0; k < Math.max(removed.length, added.length); k++) {
				table.append(pair(removed[k], added[k]));
			}
			removed = [];
			added = [];
		};
		for (const line of hunk.lines) {
			if (line.kind === 'removed') removed.push(line);
			else if (line.kind === 'added') added.push(line);
			else { flush(); table.append(pair(line, line)); }
		}
		flush();
	});
	return table;
}

function pair(left: DiffLine | undefined, right: DiffLine | undefined): HTMLElement {
	const tr = h('tr');
	const side = (l: DiffLine | undefined, which: 'l' | 'r') => {
		const no = which === 'l' ? l?.old : l?.new;
		const changed = l && l.kind !== 'context';
		tr.append(h('td', 'ln', no == null ? '' : String(no)));
		tr.append(h('td', `code ${which}` + (changed ? (which === 'l' ? ' del' : ' add') : '') + (l ? '' : ' none'), l?.text ?? ''));
	};
	side(left, 'l');
	side(right, 'r');
	return tr;
}
