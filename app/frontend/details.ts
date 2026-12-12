// 選んだ行のすぐ下(次の行との間)に開く詳細(FR-DT-01〜04)。グラフの線はこの間を通り抜ける
import { invoke } from '@tauri-apps/api/core';
import type { ChangeKind } from '../../bindings/ChangeKind';
import type { CommitDetails } from '../../bindings/CommitDetails';
import type { FileChange } from '../../bindings/FileChange';
import type { Stash } from '../../bindings/Stash';
import { showDiff } from './diffView';
import { renderMessage } from './markdown';
import { formDialog, showMenu } from './menu';
import { linkify, repoSettings, setting } from './settings';
import { errorText, h, loadingEl, toast } from './ui';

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
	close(): void;
	/** 詳細の高さが変わったのでグラフを描き直す */
	relayout(): void;
	/** ファイルを戻したあと、履歴を読み直す */
	reload(): void;
}

const KIND_LABEL: Record<ChangeKind, string> = {
	added: '追加', modified: '変更', deleted: '削除', renamed: '名前の変更',
	copied: 'コピー', typeChanged: '種類の変更', untracked: '未追跡', conflicted: '競合',
};

const ICON = {
	close: '<svg viewBox="0 0 20 20" width="18" height="18"><path d="M5 5l10 10M15 5 5 15" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>',
	tree: '<svg viewBox="0 0 20 20" width="18" height="18"><path d="M4 4.5h8M7 8.5h9M7 12.5h9M4 4.5v8h3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>',
	list: '<svg viewBox="0 0 20 20" width="18" height="18"><path d="M4 5h12M4 8.5h12M4 12h12M4 15.5h12" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>',
	file: '<svg viewBox="0 0 16 16" width="14" height="14"><path d="M4 1.5h5.5L13 5v9.5H4z" fill="currentColor" opacity=".55"/></svg>',
	folder: '<svg viewBox="0 0 16 16" width="14" height="14"><path d="M1.5 3.5h5l1.5 1.5h6.5v8.5h-13z" fill="currentColor" opacity=".55"/></svg>',
};

/** 詳細の要素。開くたびに選んだ行の下へ移す */
export const detailsEl = h('div', 'row-details');
const infoEl = h('div', 'dt-info');
const filesEl = h('div', 'dt-files');
const sideEl = h('div', 'dt-side');
const resizer = h('div', 'dt-resizer');
/** 読み込み中は、情報とファイルを空にして、詳細全体の真ん中に跳ねる点を出す */
const loadingBox = loadingEl();
loadingBox.classList.add('dt-loading');
detailsEl.append(infoEl, filesEl, sideEl, resizer, loadingBox);
const setLoading = (on: boolean) => detailsEl.classList.toggle('is-loading', on);

let host: DetailsHost;
let token = 0;
/** いま詳細に出している(または読み込んでいる)ものの印 */
let shownKey = '';
let view: 'tree' | 'list' = localStorage.getItem('revitree.fileView') === 'tree' ? 'tree' : 'list';
/** 表示を切り替えて、ボタンの状態も合わせる(setupDetails で決まる) */
let setView: (v: 'tree' | 'list') => void = () => { };
let current: { list: FileChange[]; base: DiffBase } | null = null;

interface DiffBase { repo: string; from: string | null; to: string | null; label: string }

function sideButton(icon: string, title: string, onClick: () => void): HTMLButtonElement {
	const b = h('button', 'icon-btn');
	b.type = 'button';
	b.title = title;
	b.innerHTML = icon;
	b.addEventListener('click', onClick);
	return b;
}

export function setupDetails(h0: DetailsHost) {
	host = h0;
	const treeBtn = sideButton(ICON.tree, 'ツリーで表示', () => setView('tree'));
	const listBtn = sideButton(ICON.list, '一覧で表示', () => setView('list'));
	setView = (v: 'tree' | 'list') => {
		view = v;
		localStorage.setItem('revitree.fileView', v);
		treeBtn.classList.toggle('on', v === 'tree');
		listBtn.classList.toggle('on', v === 'list');
		if (current) renderFiles(current.list, current.base);
	};
	sideEl.append(sideButton(ICON.close, '閉じる(Esc)', () => host.close()), h('span', 'gap'), treeBtn, listBtn);
	setView(view);

	// 高さは中身に合わせ、上限だけを決める。下端のドラッグで上限を変えて保存する
	const saved = Number(localStorage.getItem('revitree.detailsMaxHeight'));
	if (saved > 0) detailsEl.style.setProperty('--dt-max', `${saved}px`);
	resizer.addEventListener('mousedown', ev => {
		ev.preventDefault();
		const startY = ev.clientY;
		const startH = detailsEl.getBoundingClientRect().height;
		let max = startH;
		const move = (e: MouseEvent) => {
			max = Math.round(Math.min(window.innerHeight * .8, Math.max(96, startH + e.clientY - startY)));
			detailsEl.style.setProperty('--dt-max', `${max}px`);
		};
		const up = () => {
			document.removeEventListener('mousemove', move);
			document.removeEventListener('mouseup', up);
			localStorage.setItem('revitree.detailsMaxHeight', String(max));
		};
		document.addEventListener('mousemove', move);
		document.addEventListener('mouseup', up);
	});
}

// 中身を読み込んだり上限を変えたりして高さが変わったら、下の行のグラフをずらし直す
let pending = false;
new ResizeObserver(() => {
	if (pending || !host) return;
	pending = true;
	requestAnimationFrame(() => {
		pending = false;
		if (detailsEl.isConnected) host.relayout();
	});
}).observe(detailsEl);

export function closeDetails() {
	token++;
	shownKey = '';
	current = null;
	detailsEl.remove();
}

export async function showDetails(sel: Selection) {
	const repo = host.repo();
	if (!repo) return;
	const my = ++token;
	const showLoading = () => {
		infoEl.replaceChildren();
		filesEl.replaceChildren();
		setLoading(true);
	};
	// 別の行を開くときは、前の行の内容が一瞬見えないよう、すぐに読み込み中にする。
	// 同じ行の読み直し(フォルダの変化など)は今の内容を残し、時間がかかったときだけ読み込み中にする
	const key = JSON.stringify(sel);
	const same = key === shownKey;
	shownKey = key;
	if (!same) {
		// 設定で表示を決めていれば、別の行を開くたびにその表示から始める
		const pref = setting<string>('details.fileView');
		if ((pref === 'tree' || pref === 'list') && pref !== view) setView(pref);
		showLoading();
	}
	const timer = same ? setTimeout(() => { if (my === token) showLoading(); }, 300) : 0;
	try {
		switch (sel.kind) {
			case 'commit':
			case 'stash': {
				const hash = sel.kind === 'commit' ? sel.hash : sel.stash.hash;
				const d = await invoke<CommitDetails>('commit_details', { repo, hash, mailmap: setting<boolean>('history.mailmap'), signature: setting<boolean>('history.signature') });
				if (my !== token) return;
				infoEl.replaceChildren(...commitInfo(d, sel.kind === 'stash' ? `stash@{${sel.stash.index}}` : null));
				renderFiles(d.files, { repo, from: d.commit.parents[0] ?? null, to: d.commit.hash, label: d.commit.hash.slice(0, 8) });
				break;
			}
			case 'working': {
				const list = await invoke<FileChange[]>('working_changes', { repo, untracked: true });
				if (my !== token) return;
				infoEl.replaceChildren(h('div', 'dt-title', '未コミットの変更'), h('div', 'muted', 'HEAD と作業中のファイルを比べています'));
				renderFiles(list, { repo, from: sel.head, to: null, label: 'HEAD ↔ 作業中のファイル' });
				break;
			}
			case 'compare': {
				const list = await invoke<FileChange[]>('compare', { repo, from: sel.from, to: sel.to });
				if (my !== token) return;
				infoEl.replaceChildren(h('div', 'dt-title', '比較'), meta([['変更前', sel.fromLabel], ['変更後', sel.toLabel]]));
				renderFiles(list, { repo, from: sel.from, to: sel.to, label: `${sel.fromLabel} ↔ ${sel.toLabel}` });
				break;
			}
		}
	} catch (e) {
		if (my !== token) return;
		infoEl.replaceChildren(h('div', 'err', errorText(e)));
		filesEl.replaceChildren();
	} finally {
		clearTimeout(timer);
		if (my === token) setLoading(false);
	}
}

/** 「ラベル: 値」を1行ずつ並べる */
function meta(items: [string, Node | string][]): HTMLElement {
	const box = h('div', 'dt-meta');
	for (const [label, value] of items) {
		const line = h('div');
		line.append(h('b', '', `${label}: `), value);
		box.append(line);
	}
	return box;
}

/** 日時をタイムゾーンつきで書く。例:2026/12/11 11:15:15 (UTC+09:00) */
function fullTime(sec: number): string {
	const d = new Date(sec * 1000);
	const p = (n: number) => String(n).padStart(2, '0');
	const off = -d.getTimezoneOffset();
	const tz = `UTC${off >= 0 ? '+' : '-'}${p(Math.floor(Math.abs(off) / 60))}:${p(Math.abs(off) % 60)}`;
	return `${d.getFullYear()}/${p(d.getMonth() + 1)}/${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())} (${tz})`;
}

function commitInfo(d: CommitDetails, stash: string | null): HTMLElement[] {
	const c = d.commit;
	const items: [string, Node | string][] = [];
	if (stash) items.push(['スタッシュ', stash]);
	items.push(['コミット', c.hash]);
	if (c.parents.length) {
		const ps = h('span');
		c.parents.forEach((p, i) => {
			if (i) ps.append(', ');
			const a = h('a', 'link', p);
			a.addEventListener('click', () => host.select(p));
			ps.append(a);
		});
		items.push(['親', ps]);
	}
	items.push(['作成者', `${c.authorName} <${c.authorEmail}>`]);
	items.push(['コミッター', `${c.committerName} <${c.committerEmail}>`]);
	items.push(['日時', fullTime(c.authorTime)]);
	if (d.signer) items.push(['署名', d.signer]);
	const out = [meta(items)];
	if (d.body) {
		// Markdown を整形し、リポジトリの設定の規則で Issue 番号を Issue へのリンクにする(FR-DT-13)
		const repo = host.repo();
		const links = repo ? repoSettings(repo).issueLinks : [];
		const open = (url: string) => { invoke('open_url', { url }).catch(e => toast(String(e), true)); };
		if (setting<boolean>('details.markdown')) {
			out.push(renderMessage(d.body, links, open));
		} else {
			const msg = h('div', 'dt-message');
			for (const part of linkify(d.body, links)) {
				if (typeof part === 'string') { msg.append(part); continue; }
				const a = h('a', 'link', part.text);
				a.title = part.url;
				a.addEventListener('click', () => open(part.url));
				msg.append(a);
			}
			out.push(msg);
		}
	}
	return out;
}

function fileRow(f: FileChange, base: DiffBase, name: string, depth: number): HTMLElement {
	const row = h('div', `dt-file k-${f.kind}`);
	row.style.paddingLeft = `${8 + depth * 16}px`;
	const icon = h('span', 'ficon');
	icon.innerHTML = ICON.file;
	row.append(icon, h('span', 'fname', name));
	if (f.additions != null && f.deletions != null) {
		const st = h('span', 'fstat');
		st.append('( ', h('span', 'plus', `+${f.additions}`), ' | ', h('span', 'minus', `-${f.deletions}`), ' )');
		row.append(st);
	} else if (f.kind === 'untracked') {
		row.append(h('span', 'fstat muted', '(未追跡)'));
	}
	row.title = `${KIND_LABEL[f.kind]}: ${f.oldPath ? `${f.oldPath} → ` : ''}${f.path}`;
	const open = () => showDiff({
		repo: base.repo,
		// 未追跡のファイルはどのリビジョンにも無いので、何もない状態と比べる
		from: f.kind === 'untracked' ? null : base.from,
		to: base.to,
		path: f.path,
		oldPath: f.oldPath,
		label: base.label,
	});
	row.addEventListener('click', open);
	row.addEventListener('contextmenu', ev => fileMenu(ev, f, base, open));
	return row;
}

/** ファイルの右クリック(FR-DT-08、09、14) */
function fileMenu(ev: MouseEvent, f: FileChange, base: DiffBase, open: () => void) {
	const remote = base.repo.startsWith('ssh://');
	const short = (rev: string) => rev.length === 40 ? rev.slice(0, 8) : rev;
	const copy = (text: string, what: string) => navigator.clipboard.writeText(text).then(() => toast(`${what}をコピーしました`), e => toast(`コピーできませんでした: ${e}`, true));
	const restore = (rev: string, path: string, title: string, message: string) => formDialog({
		title, message: `${message}\n作業中のファイルの変更は失われます。`, okLabel: '戻す', danger: true,
		run: async () => {
			await invoke('restore_file', { repo: base.repo, rev, path });
			toast(`${path} を戻しました`);
			host.reload();
		},
	});
	// 比べている2つのうち、新しい側(作業中のファイルなら HEAD)と古い側。そのリビジョンにファイルがあるときだけ戻せる
	const toRev = base.to;
	const fromRev = base.from;
	const oldPath = f.oldPath ?? f.path;
	showMenu(ev, f.path, [
		{ label: '差分を表示', run: open },
		{ label: '既定のエディタで開く', disabled: remote || f.kind === 'deleted', run: () => { invoke('open_in_editor', { repo: base.repo, path: f.path }).catch(e => toast(errorText(e), true)); } },
		'separator',
		...(toRev
			? [{ label: `${short(toRev)} の内容に戻す…`, danger: true, disabled: f.kind === 'deleted', run: () => restore(toRev, f.path, 'ファイルを戻す', `${f.path} を ${short(toRev)} の内容に戻します。`) }]
			: []),
		{ label: toRev ? `${short(fromRev ?? '')} の内容に戻す…` : '変更を取り消す(HEAD の内容に戻す)…', danger: true,
			disabled: !fromRev || f.kind === 'added' || f.kind === 'untracked',
			run: () => restore(fromRev!, oldPath, toRev ? 'ファイルを戻す' : '変更を取り消す', `${oldPath} を ${toRev ? short(fromRev!) : 'HEAD'} の内容に戻します。`) },
		'separator',
		{ label: 'パスをコピー', run: () => copy(f.path, 'パス') },
		{ label: 'フルパスをコピー', run: () => copy(`${base.repo.replace(/[\\/]+$/, '')}/${f.path}`, 'フルパス') },
	]);
}

interface Folder { folders: Map<string, Folder>; files: FileChange[] }

function renderFiles(list: FileChange[], base: DiffBase) {
	current = { list, base };
	filesEl.replaceChildren();
	if (!list.length) {
		filesEl.append(h('div', 'muted', '変更されたファイルはありません'));
		return;
	}
	if (view === 'list') {
		for (const f of list) filesEl.append(fileRow(f, base, f.oldPath ? `${f.oldPath} → ${f.path}` : f.path, 0));
		return;
	}
	const root: Folder = { folders: new Map(), files: [] };
	for (const f of list) {
		const parts = f.path.split('/');
		let node = root;
		for (const dir of parts.slice(0, -1)) {
			if (!node.folders.has(dir)) node.folders.set(dir, { folders: new Map(), files: [] });
			node = node.folders.get(dir)!;
		}
		node.files.push(f);
	}
	const walk = (node: Folder, depth: number, parent: HTMLElement) => {
		for (const [name, child] of [...node.folders].sort(([a], [b]) => a.localeCompare(b))) {
			// 子が1つのフォルダだけなら「a/b」とまとめて1行にする
			let label = name;
			let c = child;
			while (c.files.length === 0 && c.folders.size === 1) {
				const [n2, c2] = [...c.folders][0];
				label += `/${n2}`;
				c = c2;
			}
			const row = h('div', 'dt-folder');
			row.style.paddingLeft = `${8 + depth * 16}px`;
			const icon = h('span', 'ficon');
			icon.innerHTML = ICON.folder;
			row.append(h('span', 'twisty', '▾'), icon, h('span', 'fname', label));
			const box = h('div');
			row.addEventListener('click', () => {
				box.hidden = !box.hidden;
				row.querySelector('.twisty')!.textContent = box.hidden ? '▸' : '▾';
			});
			parent.append(row, box);
			walk(c, depth + 1, box);
		}
		for (const f of node.files) parent.append(fileRow(f, base, f.path.split('/').pop()!, depth));
	};
	walk(root, 0, filesEl);
}
