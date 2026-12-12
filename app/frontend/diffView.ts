// ファイルの差分を左右に並べて表示する(FR-DT-05、FR-DT-07)
import { invoke } from '@tauri-apps/api/core';
import type { FileDiff } from '../../bindings/FileDiff';
import type { DiffLine } from '../../bindings/DiffLine';
import type { GitError } from '../../bindings/GitError';
import { errorText, h, iconButton, loadingEl, modal, openSettings, toast } from './ui';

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

const ICON = {
	expand: '<svg viewBox="0 0 20 20" width="18" height="18"><path d="M10 2.5v15M6.5 6 10 2.5 13.5 6M6.5 14 10 17.5 13.5 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>',
	collapse: '<svg viewBox="0 0 20 20" width="18" height="18"><path d="M10 2.5v5M10 12.5v5M6.5 4 10 7.5 13.5 4M6.5 16 10 12.5 13.5 16M4 10h12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>',
	external: '<svg viewBox="0 0 20 20" width="18" height="18"><path d="M9 4H5.5A1.5 1.5 0 0 0 4 5.5v9A1.5 1.5 0 0 0 5.5 16h9a1.5 1.5 0 0 0 1.5-1.5V11M11.5 4H16v4.5M16 4l-7 7" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>',
	edit: '<svg viewBox="0 0 20 20" width="18" height="18"><path d="M10.5 3.5H5.5A1.5 1.5 0 0 0 4 5v10a1.5 1.5 0 0 0 1.5 1.5h9A1.5 1.5 0 0 0 16 15V9.5M14.6 2.9a1.6 1.6 0 0 1 2.3 2.3L10.5 11.6 7.5 12.5l.9-3z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>',
	close: '<svg viewBox="0 0 20 20" width="18" height="18"><path d="M5 5l10 10M15 5 5 15" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>',
};

export function showDiff(t: DiffTarget) {
	const box = h('div', 'modal viewer');
	const head = h('header');
	const title = h('span', 't', t.oldPath ? `${t.oldPath} → ${t.path}` : t.path);
	const sub = h('span', 'sub', t.label);
	const content = h('div', 'content');
	let context = CONTEXT;

	const whole = iconButton(ICON.expand, 'ファイル全体を表示', () => { context = context === CONTEXT ? WHOLE : CONTEXT; load(); });
	const external = iconButton(ICON.external, '差分エディタで開く', async () => {
		try {
			// ツールを閉じるまで戻らないので、待たずにダイアログはそのままにする
			await invoke('open_diff_tool', { repo: t.repo, from: t.from, to: t.to, path: t.path, oldPath: t.oldPath });
		} catch (e) {
			if ((e as GitError)?.kind === 'diffToolNotConfigured') openSettings('diffTool');
			else toast(errorText(e), true);
		}
	});
	// 未追跡のファイルは比べる相手が無いので、差分エディタでは開けない
	// SSH 先のリポジトリのファイルは、この PC のツールやエディタでは開けない
	const remote = t.repo.startsWith('ssh://');
	external.disabled = remote || (t.from === null && t.to === null);
	const edit = iconButton(ICON.edit, '既定のエディタで開く', async () => {
		try {
			await invoke('open_in_editor', { repo: t.repo, path: t.path });
		} catch (e) {
			toast(errorText(e), true);
		}
	});
	edit.disabled = remote;
	const closeBtn = iconButton(ICON.close, '閉じる(Esc)', () => close());
	head.append(title, sub, whole, external, edit, closeBtn);
	box.append(head, content);
	const close = modal(box);

	const load = async () => {
		const showingWhole = context !== CONTEXT;
		whole.innerHTML = showingWhole ? ICON.collapse : ICON.expand;
		whole.title = showingWhole ? '変更の周りだけを表示' : 'ファイル全体を表示';
		whole.disabled = true;
		content.replaceChildren(loadingEl());
		try {
			const d = await invoke<FileDiff>('file_diff', { repo: t.repo, from: t.from, to: t.to, path: t.path, oldPath: t.oldPath, context });
			content.replaceChildren(render(d));
		} catch (e) {
			content.replaceChildren(h('div', 'err', errorText(e)));
		}
		whole.disabled = false;
	};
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
