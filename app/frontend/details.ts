// 下に固定して開く詳細(FR-DT-01〜03)。コミット・スタッシュ・未コミットの変更・2つのコミットの比較を表示する
import { invoke } from '@tauri-apps/api/core';
import type { CommitDetails } from '../../bindings/CommitDetails';
import type { FileChange } from '../../bindings/FileChange';
import type { ChangeKind } from '../../bindings/ChangeKind';
import type { Stash } from '../../bindings/Stash';
import { showDiff } from './diffView';
import { $, errorText, formatTime, h } from './ui';

/** 詳細に表示するもの */
export type Selection =
	| { kind: 'commit'; hash: string }
	| { kind: 'stash'; stash: Stash }
	| { kind: 'working'; head: string | null }
	| { kind: 'compare'; from: string; to: string | null; fromLabel: string; toLabel: string };

export interface DetailsHost {
	repo(): string | null;
	/** 親のハッシュをクリックしたとき、そのコミットを選ぶ */
	select(hash: string): void;
	refLabels(hash: string): HTMLElement[];
}

const KIND_MARK: Record<ChangeKind, [string, string]> = {
	added: ['A', '追加'], modified: ['M', '変更'], deleted: ['D', '削除'], renamed: ['R', '名前の変更'],
	copied: ['C', 'コピー'], typeChanged: ['T', '種類の変更'], untracked: ['U', '未追跡'], conflicted: ['!', '競合'],
};

let token = 0;

export function closeDetails() {
	token++;
	$('details').hidden = true;
}

export function isOpen() {
	return !$('details').hidden;
}

export async function showDetails(host: DetailsHost, sel: Selection) {
	const repo = host.repo();
	if (!repo) return;
	const my = ++token;
	const panel = $('details');
	const info = $('dtInfo');
	const files = $('dtFiles');
	panel.hidden = false;
	try {
		switch (sel.kind) {
			case 'commit':
			case 'stash': {
				const hash = sel.kind === 'commit' ? sel.hash : sel.stash.hash;
				const d = await invoke<CommitDetails>('commit_details', { repo, hash, mailmap: false, signature: false });
				if (my !== token) return;
				$('dtTitle').textContent = sel.kind === 'commit' ? 'コミット' : `スタッシュ stash@{${sel.stash.index}}`;
				info.replaceChildren(...commitInfo(host, d));
				renderFiles(files, d.files, { repo, from: d.commit.parents[0] ?? null, to: d.commit.hash, label: d.commit.hash.slice(0, 8) });
				break;
			}
			case 'working': {
				const list = await invoke<FileChange[]>('working_changes', { repo, untracked: true });
				if (my !== token) return;
				$('dtTitle').textContent = '未コミットの変更';
				info.replaceChildren(h('div', 'dt-note', list.length ? 'HEAD と作業中のファイルを比べています' : '未コミットの変更はありません'));
				renderFiles(files, list, { repo, from: sel.head, to: null, label: 'HEAD ↔ 作業中のファイル' });
				break;
			}
			case 'compare': {
				const list = await invoke<FileChange[]>('compare', { repo, from: sel.from, to: sel.to });
				if (my !== token) return;
				$('dtTitle').textContent = '比較';
				info.replaceChildren(h('div', 'dt-note', `${sel.fromLabel} → ${sel.toLabel}`), h('div', 'dt-note muted', `変更されたファイルは ${list.length} 件です`));
				renderFiles(files, list, { repo, from: sel.from, to: sel.to, label: `${sel.fromLabel} ↔ ${sel.toLabel}` });
				break;
			}
		}
	} catch (e) {
		if (my !== token) return;
		info.replaceChildren(h('div', 'err', errorText(e)));
		files.replaceChildren();
	}
}

function commitInfo(host: DetailsHost, d: CommitDetails): HTMLElement[] {
	const c = d.commit;
	const out: HTMLElement[] = [];
	const subject = h('div', 'dt-subject');
	subject.append(...host.refLabels(c.hash), document.createTextNode(c.subject));
	out.push(subject);
	const grid = h('dl', 'dt-meta');
	const item = (label: string, value: Node | string) => {
		grid.append(h('dt', '', label));
		const dd = h('dd');
		dd.append(value);
		grid.append(dd);
	};
	item('コミット', h('span', 'mono', c.hash));
	if (c.parents.length) {
		const ps = h('span');
		c.parents.forEach((p, i) => {
			if (i) ps.append(', ');
			const a = h('a', 'mono link', p.slice(0, 8));
			a.title = p;
			a.addEventListener('click', () => host.select(p));
			ps.append(a);
		});
		item('親', ps);
	}
	item('作成者', `${c.authorName} <${c.authorEmail}>`);
	item('作成日時', formatTime(c.authorTime));
	if (c.committerName !== c.authorName || c.committerEmail !== c.authorEmail || c.commitTime !== c.authorTime) {
		item('コミッター', `${c.committerName} <${c.committerEmail}>`);
		item('コミット日時', formatTime(c.commitTime));
	}
	if (d.signer) item('署名', d.signer);
	out.push(grid);
	// 件名は上に出したので、本文だけを出す
	const body = d.body.split('\n').slice(1).join('\n').trim();
	if (body) out.push(h('pre', 'dt-body', body));
	return out;
}

function renderFiles(box: HTMLElement, list: FileChange[], base: { repo: string; from: string | null; to: string | null; label: string }) {
	box.replaceChildren();
	if (!list.length) {
		box.append(h('div', 'dt-note muted', '変更されたファイルはありません'));
		return;
	}
	box.append(h('div', 'dt-files-head', `変更されたファイル(${list.length})`));
	for (const f of list) {
		const row = h('div', 'dt-file');
		const [mark, label] = KIND_MARK[f.kind];
		const m = h('span', `kind k-${f.kind}`, mark);
		m.title = label;
		const dir = f.path.includes('/') ? f.path.slice(0, f.path.lastIndexOf('/') + 1) : '';
		const name = h('span', 'name', f.path.slice(dir.length));
		row.append(m, name, h('span', 'dir', f.oldPath ? `${f.oldPath} → ${dir}` : dir));
		row.title = f.oldPath ? `${f.oldPath} → ${f.path}` : f.path;
		row.addEventListener('click', () => showDiff({
			repo: base.repo,
			// 未追跡のファイルはどのリビジョンにも無いので、何もない状態と比べる
			from: f.kind === 'untracked' ? null : base.from,
			to: base.to,
			path: f.path,
			oldPath: f.oldPath,
			label: base.label,
		}));
		box.append(row);
	}
}

/** 上端をドラッグして高さを変える。高さは保存して次回も使う */
export function setupResizer() {
	const panel = $('details');
	const saved = Number(localStorage.getItem('revitree.detailsHeight'));
	if (saved > 0) panel.style.height = `${saved}px`;
	$('detailsResizer').addEventListener('mousedown', ev => {
		ev.preventDefault();
		const startY = ev.clientY;
		const startH = panel.getBoundingClientRect().height;
		const move = (e: MouseEvent) => {
			const hgt = Math.min(window.innerHeight * .8, Math.max(120, startH + startY - e.clientY));
			panel.style.height = `${hgt}px`;
		};
		const up = () => {
			document.removeEventListener('mousemove', move);
			document.removeEventListener('mouseup', up);
			localStorage.setItem('revitree.detailsHeight', String(Math.round(panel.getBoundingClientRect().height)));
		};
		document.addEventListener('mousemove', move);
		document.addEventListener('mouseup', up);
	});
}
