// ReViTree の画面。Git の操作は Rust の command を呼ぶ(Git操作 設計書 §3〜§5)
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import type { CommitPage } from '../../bindings/CommitPage';
import type { Head } from '../../bindings/Head';
import type { LogQuery } from '../../bindings/LogQuery';
import type { Refs } from '../../bindings/Refs';
import type { CommitOrder } from '../../bindings/CommitOrder';
import type { RepoInfo } from '../../bindings/RepoInfo';
import type { SshHost } from '../../bindings/SshHost';
import type { Row } from '../../bindings/Row';
import { ICON_FOLDER, ICON_SERVER, openAddRepoDialog } from './addRepoDialog';
import { showMenu } from './menu';
import { branchMenu, checkoutByLabel, commitMenu, pushDialog, remoteBranchMenu, setupActions, stashMenu, tagMenu, workingMenu } from './actions';
import { filterLabel, openBranchDialog } from './branchDialog';
import { closeDetails, detailsEl, type Selection, setupDetails, showDetails } from './details';
import { applyColumns, COLUMN_IDS, type ColumnId, graphColor, isShortcut, loadSettings, repoSettings, saveSetting, setting, toggleTheme } from './settings';
import { openSettingsDialog } from './settingsDialog';
import { $, baseName, confirmDialog, errorText, formatTime, h, inputDialog, relativeTime, setSettingsOpener, toast } from './ui';

const ROW_H = 24;
const COL_W = 16;
/** グラフの色の並び。番号が並びの数を超えたら最初に戻る(画面 設計書 §2.1) */

// ---------- 保存する状態 ----------

/** 一覧のリポジトリ。`name` は利用者が付けた表示名(無ければフォルダ名) */
interface RepoEntry { path: string; name?: string; pinned?: boolean }
/** `hideRemotes` はリモートブランチを隠しているリポジトリ。表示の切り替えはリポジトリごとに覚える */
interface Saved { repos: RepoEntry[]; hosts: SshHost[]; current: string | null; hideRemotes: string[]; sidebar: boolean; sideWidth: number }
const saved: Saved = { repos: [], hosts: [], current: null, hideRemotes: [], sidebar: true, sideWidth: 0, ...JSON.parse(localStorage.getItem('revitree') ?? '{}') };
// 以前はパスの文字列だけを保存していた
saved.repos = saved.repos.map(r => typeof r === 'string' ? { path: r } : r);
const showRemotes = () => !!repo && !saved.hideRemotes.includes(repo.root);
const save = () => localStorage.setItem('revitree', JSON.stringify(saved));

// ---------- 表示中のリポジトリ ----------

let repo: RepoInfo | null = null;
let refs: Refs | null = null;
let rows: Row[] = [];
let cursor: string | null = null;
/** 続きの履歴があるか。一番下までスクロールしたら読み込む(FR-HS-07) */
let hasMore = false;
/** 履歴を絞り込んでいるブランチ(FR-HS-05)。空ならすべて */
let branches: string[] = [];
let loading = 0;
/** 選んでいる行(コミットのハッシュ、'*' は未コミットの変更、'stash@{n}' はスタッシュ)と、Ctrl+クリックで比べる相手 */
let selected: string | null = null;
let compareWith: string | null = null;

// ---------- サイドバー ----------

const ICON_HANDLE = '<svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true"><path d="M4.5 6h11M4.5 10h11M4.5 14h11" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>';

function renderRepos() {
	const list = $('repoList');
	list.replaceChildren();
	if (!saved.repos.length) {
		list.append(h('div', 'empty', 'リポジトリが登録されていません。上の ＋ から追加してください。'));
		return;
	}
	const pinned = saved.repos.filter(r => r.pinned);
	const others = saved.repos.filter(r => !r.pinned);
	if (pinned.length) {
		list.append(h('div', 'group', 'お気に入り'), ...pinned.map(repoItem));
		if (others.length) list.append(h('div', 'group', 'すべて'));
	}
	list.append(...others.map(repoItem));
}

function repoItem(r: RepoEntry): HTMLElement {
	const el = h('div', 'repo' + (r.path === saved.current ? ' active' : ''));
	el.title = r.path;
	const ssh = isSsh(r.path);
	const body = h('div', 'body');
	body.append(h('div', 'name', r.name || baseName(r.path)), h('div', 'sub', ssh ? r.path.slice('ssh://'.length) : r.path));
	const togglePin = () => { r.pinned = !r.pinned; save(); renderRepos(); };
	const icon = h('span', 'icon' + (ssh ? ' ssh' : ''));
	icon.innerHTML = ssh ? ICON_SERVER : ICON_FOLDER;
	icon.title = ssh ? 'SSH 先のリポジトリ' : 'この PC のリポジトリ';
	const handle = h('span', 'handle');
	handle.innerHTML = ICON_HANDLE;
	handle.title = 'ドラッグで並べ替える';
	handle.addEventListener('pointerdown', ev => dragRepo(ev, el));
	handle.addEventListener('click', ev => ev.stopPropagation());
	el.dataset.path = r.path;
	el.dataset.group = r.pinned ? 'pinned' : 'others';
	el.append(icon, body, handle);
	el.addEventListener('click', () => { if (r.path !== saved.current) openRepo(r.path); });
	el.addEventListener('contextmenu', ev => showMenu(ev, r.name || baseName(r.path), [
		{ label: 'リポジトリの設定…', run: () => { (r.path === saved.current ? Promise.resolve() : openRepo(r.path)).then(() => showSettings('repo')); } },
		{ label: 'エクスプローラーで開く', disabled: ssh, run: () => invoke('open_folder', { path: r.path }).catch(e => toast(errorText(e), true)) },
		{ label: 'フルパスをコピー', run: () => navigator.clipboard.writeText(r.path).then(() => toast('フルパスをコピーしました'), e => toast(`コピーできませんでした: ${e}`, true)) },
		{ label: '表示名を変更…', run: () => renameRepo(r) },
		{ label: r.pinned ? 'お気に入りから外す' : 'お気に入りに追加', run: togglePin },
		'separator',
		{ label: '連携解除…', danger: true, run: () => removeRepo(r) },
	]));
	return el;
}

/** つまみを掴んでいるあいだ、同じ見出し(お気に入り・すべて)の中で、指の高さに合わせて行を入れ替えていく。離したら並び順を保存する */
function dragRepo(ev: PointerEvent, el: HTMLElement) {
	if (ev.button !== 0) return;
	ev.preventDefault();
	ev.stopPropagation();
	const list = $('repoList');
	const peers = () => [...list.querySelectorAll<HTMLElement>(`.repo[data-group="${el.dataset.group}"]`)];
	const before = peers().map(x => x.dataset.path).join('\n');
	el.classList.add('dragging');
	list.classList.add('sorting');
	const move = (e: PointerEvent) => {
		if (e.pointerId !== ev.pointerId || !el.isConnected) return;
		// 一覧の上下の端に近づいたら、そちらへ流す
		const box = list.getBoundingClientRect();
		if (e.clientY < box.top + 32) list.scrollTop -= 12;
		else if (e.clientY > box.bottom - 32) list.scrollTop += 12;
		const others = peers().filter(x => x !== el);
		const next = others.find(x => { const b = x.getBoundingClientRect(); return e.clientY < b.top + b.height / 2; });
		if (next) { if (el.nextElementSibling !== next) next.before(el); }
		else if (others.length) others[others.length - 1].after(el);
	};
	// 行を DOM の中で動かすと掴みが外れるので、動きと離したことは window で受ける
	const end = (e: PointerEvent) => {
		if (e.pointerId !== ev.pointerId) return;
		window.removeEventListener('pointermove', move);
		window.removeEventListener('pointerup', end);
		window.removeEventListener('pointercancel', end);
		el.classList.remove('dragging');
		list.classList.remove('sorting');
		// 離した場所が行の上だと、そのリポジトリを開くクリックになってしまうので、直後のクリックを捨てる
		const swallow = (c: MouseEvent) => { c.stopPropagation(); c.preventDefault(); };
		window.addEventListener('click', swallow, { capture: true, once: true });
		setTimeout(() => window.removeEventListener('click', swallow, { capture: true }), 0);
		if (!el.isConnected || peers().map(x => x.dataset.path).join('\n') === before) return;
		// 画面の並び(お気に入り、すべての順)をそのまま保存の順にする
		const order = [...list.querySelectorAll<HTMLElement>('.repo')].map(x => x.dataset.path);
		saved.repos = order.map(p => repoEntry(p!)).filter((r): r is RepoEntry => !!r);
		save();
	};
	window.addEventListener('pointermove', move);
	window.addEventListener('pointerup', end);
	window.addEventListener('pointercancel', end);
}

async function renameRepo(r: RepoEntry) {
	const name = await inputDialog('表示名を変更', '一覧に出す名前(空にするとフォルダ名に戻ります)', r.name || baseName(r.path), '変更');
	if (name === null) return;
	r.name = name.trim() || undefined;
	save();
	renderRepos();
	if (r.path === saved.current) renderTopbar();
}

async function removeRepo(r: RepoEntry) {
	const ok = await confirmDialog('連携解除', `「${r.name || baseName(r.path)}」を ReViTree の一覧から外します。\nフォルダやリポジトリ自体は削除されません。`, '連携解除', true);
	if (!ok) return;
	saved.repos = saved.repos.filter(x => x.path !== r.path);
	if (saved.current === r.path) closeRepo();
	save();
	renderRepos();
}

const repoEntry = (path: string) => saved.repos.find(r => r.path === path);

/** サイドバーの右端をドラッグして幅を変える。幅は保存して次回も使う */
function setupSidebarResize() {
	const side = $('sidebar');
	if (saved.sideWidth >= 160) side.style.width = `${saved.sideWidth}px`;
	$('sideResizer').addEventListener('mousedown', down => {
		down.preventDefault();
		$('sideResizer').classList.add('drag');
		const move = (e: MouseEvent) => { side.style.width = `${Math.max(160, Math.min(e.clientX, window.innerWidth * .6))}px`; };
		const up = () => {
			document.removeEventListener('mousemove', move);
			document.removeEventListener('mouseup', up);
			$('sideResizer').classList.remove('drag');
			saved.sideWidth = Math.round(side.getBoundingClientRect().width);
			save();
		};
		document.addEventListener('mousemove', move);
		document.addEventListener('mouseup', up);
	});
}

const isSsh = (path: string) => path.startsWith('ssh://');

function addRepo() {
	openAddRepoDialog({
		addLocal,
		addedLocal: info => {
			if (!repoEntry(info.root)) saved.repos.push({ path: info.root });
			save();
			openRepo(info.root);
		},
		// 開いているリポジトリがこの PC にあれば、その隣に置く
		cloneParent: () => repo && !isSsh(repo.root) ? repo.root.replace(/[\\/][^\\/]+$/, '') : '',
		addedSsh: (host, info) => {
			saved.hosts = [...saved.hosts.filter(x => x.id !== host.id), host];
			if (!repoEntry(info.root)) saved.repos.push({ path: info.root });
			save();
			openRepo(info.root);
		},
	});
}

/** 日付の列。設定の形式で出し、マウスを乗せると日付と時刻を出す */
function showTime(sec: number): string {
	const f = setting<string>('date.format');
	if (f === 'relative') return relativeTime(sec);
	return f === 'date' ? formatTime(sec).slice(0, 10) : formatTime(sec);
}

function showSettings(focus?: 'diffTool' | 'repo') {
	openSettingsDialog({
		repo: repo?.root ?? null,
		repoName: repo ? (repoEntry(repo.root)?.name || baseName(repo.root)) : '',
		focus,
		saved: () => { renderRows(); loadHistory(false); },
	});
}

// ---------- 列(FR-HS-09) ----------

const COLUMN_LABEL: Record<ColumnId, string> = { date: 'Date', author: 'Author', commit: 'Commit' };

/** 見出しの右クリックで表示する列を選び、境界のドラッグで幅を変える */
function setupColumns() {
	$('columns').addEventListener('contextmenu', ev => showMenu(ev, '表示する列', COLUMN_IDS.map(c => ({
		label: COLUMN_LABEL[c],
		checked: setting<boolean>(`columns.${c}`),
		run: () => { saveSetting(`columns.${c}`, !setting<boolean>(`columns.${c}`)).then(redrawGraph).catch(e => toast(String(e), true)); },
	}))));
	for (const handle of $('columns').querySelectorAll<HTMLElement>('.col-resize')) {
		handle.addEventListener('mousedown', down => {
			down.preventDefault();
			down.stopPropagation();
			// Description の右の境界は、その右の列の幅を変える(Description は残りの幅を使うため)。ほかは境界の左の列の幅を変える
			const after = handle.dataset.after as 'desc' | ColumnId;
			const shown = COLUMN_IDS.filter(c => setting<boolean>(`columns.${c}`));
			const target: ColumnId | undefined = after === 'desc' ? shown[0] : after;
			if (!target) return;
			const sign = after === 'desc' ? -1 : 1;
			const start = setting<number>(`columns.${target}.width`);
			let width = start;
			handle.classList.add('drag');
			const move = (e: MouseEvent) => {
				width = Math.round(Math.max(60, Math.min(600, start + sign * (e.clientX - down.clientX))));
				applyColumns({ [target]: width });
			};
			const up = () => {
				document.removeEventListener('mousemove', move);
				document.removeEventListener('mouseup', up);
				handle.classList.remove('drag');
				if (width !== start) saveSetting(`columns.${target}.width`, width).catch(e => toast(String(e), true));
			};
			document.addEventListener('mousemove', move);
			document.addEventListener('mouseup', up);
		});
	}
}

async function addLocal() {
	const dir = await open({ directory: true, title: 'リポジトリのフォルダを選ぶ' });
	if (typeof dir !== 'string') return;
	try {
		const info = await invoke<RepoInfo>('open_repo', { path: dir });
		if (!repoEntry(info.root)) saved.repos.push({ path: info.root });
		save();
		await openRepo(info.root);
	} catch (e) {
		toast(errorText(e), true);
	}
}

function setSidebar(open: boolean) {
	saved.sidebar = open;
	save();
	$('sidebar').classList.toggle('collapsed', !open);
	$('sidebarToggle').setAttribute('aria-expanded', String(open));
}

// ---------- トップバー ----------

function renderTopbar() {
	$('repoName').textContent = repo ? (repoEntry(repo.root)?.name || baseName(repo.root)) : 'ReViTree';
	const el = $('headBranch');
	el.hidden = !repo;
	$('switchBranchBtn').hidden = !repo;
	// リモートが無ければ、リモートブランチの切り替えとフェッチは出さない
	const hasRemotes = !!refs && refs.remotes.length > 0;
	$('remoteToggle').hidden = !hasRemotes;
	$('fetchBtn').hidden = !hasRemotes;
	$('pushBtn').hidden = !hasRemotes;
	$('refreshBtn').hidden = !repo;
	$('findBtn').hidden = !repo;
	$('terminalBtn').hidden = !repo;
	renderRemoteToggle();
	if (!repo) return;
	const head: Head = refs?.head ?? repo.head;
	const [label, name, note] = head.kind === 'branch' ? ['現在のブランチ', head.name, '']
		: head.kind === 'unborn' ? ['現在のブランチ', head.name, '(コミットなし)']
		: ['HEAD', head.hash.slice(0, 8), '(ブランチから切り離し中)'];
	el.replaceChildren(h('span', 'hb-label', `${label}:`), h('span', 'hb-name', name));
	if (note) el.append(h('span', 'hb-note', note));
}

// ---------- ボトムバー ----------

/** 履歴を絞り込んでいるときだけ、ボトムバーの左に「表示: 名前 ✕」を出す。クリックで絞り込みをやめる */
function renderBranchFilter() {
	if (branches.length && refs) {
		// 絞り込んでいたブランチが消えたら、絞り込みから外す
		branches = branches.filter(v => v.startsWith('refs/remotes/')
			? refs!.remoteBranches.some(r => `refs/remotes/${r.remote}/${r.name}` === v)
			: refs!.branches.some(b => b.name === v));
	}
	const el = $<HTMLButtonElement>('branchFilter');
	el.hidden = !branches.length;
	const names = branches.map(filterLabel);
	const label = names.length > 2 ? `${names.slice(0, 2).join(', ')} ほか${names.length - 2}件` : names.join(', ');
	el.replaceChildren(h('span', 'muted', '表示:'), h('b', '', label), h('span', 'x', '✕'));
	el.title = 'クリックで、すべてのブランチの表示に戻す';
}

function setBranchFilter(values: string[]) {
	branches = values;
	$('history').scrollTop = 0;
	loadHistory(false);
}

function showBranchDialog() {
	if (!repo) return;
	openBranchDialog({
		repo: repo.root,
		headName: refs?.head.kind === 'branch' ? refs.head.name : null,
		filter: [...branches],
		onSwitched: () => loadHistory(false),
		onFilter: setBranchFilter,
	});
}

function renderRemoteToggle() {
	const btn = $('remoteToggle');
	btn.setAttribute('aria-pressed', String(showRemotes()));
	btn.querySelector('.label')!.textContent = showRemotes() ? 'リモートブランチを隠す' : 'リモートブランチを表示';
}

// ---------- 履歴 ----------

/** `loaded` は読み込み済みの行。続きを読むときは、その次から読む */
function query(r: Refs | null, loaded: Row[], from: string | null): LogQuery {
	const rs = repoSettings(repo!.root);
	return {
		maxCount: setting<number>('history.pageSize'), skip: loaded.filter(x => x.item.kind === 'commit').length, order: setting<CommitOrder>('history.order'),
		branches,
		remotes: showRemotes() ? (r?.remotes.map(x => x.name).filter(n => !rs.hiddenRemotes.includes(n)) ?? []) : [],
		tags: setting<boolean>('history.tags'), reflog: rs.reflog, firstParent: rs.firstParent, mailmap: setting<boolean>('history.mailmap'), signature: setting<boolean>('history.signature'),
		workingChanges: setting<boolean>('history.workingChanges'), untracked: setting<boolean>('history.untracked'), stashes: setting<boolean>('history.stashes'), cursor: from
	};
}

/** 読み込み中は進捗バーを流し、まだ1行も無ければ真ん中に読み込み中を出す */
function setBusy(busy: boolean) {
	$('progress').hidden = !busy;
	$('refreshBtn').classList.toggle('working', busy);
	$('initialLoading').hidden = !(busy && rows.length === 0);
}

async function loadHistory(more: boolean) {
	if (!repo) return;
	const token = ++loading;
	const path = repo.root;
	setBusy(true);
	// 読み直しても、新しい履歴が届くまでは今の表示をそのまま残す(読み直しが重なっても空にならない)
	try {
		const nextRefs = more ? refs : await invoke<Refs>('list_refs', { repo: path });
		const base = more ? rows : [];
		const page = await invoke<CommitPage>('list_commits', { repo: path, query: query(nextRefs, base, more ? cursor : null) });
		if (token !== loading) return;
		refs = nextRefs;
		rows = base.concat(page.rows);
		cursor = page.cursor;
		hasMore = page.hasMore;
	} catch (e) {
		// 失敗したら続きは読みに行かない(スクロールのたびに同じ失敗を繰り返さない)
		if (token === loading) { hasMore = false; toast(errorText(e), true); }
	}
	if (token !== loading) return;
	setBusy(false);
	renderTopbar();
	renderBranchFilter();
	renderRows();
	if (!more) {
		refreshDetails();
		if (refs) updateCommitGraph(path, refs);
	}
	loadMoreIfNeeded();
}

/** commit-graph を、リポジトリごとに最後に作ったときの参照の位置(FR-HS-20) */
const graphWritten = new Map<string, string>();
let graphWriting = false;

/** 参照が前に作ったときから動いていれば、commit-graph を裏で作り直す。失敗しても履歴は読めるので知らせない */
function updateCommitGraph(path: string, r: Refs) {
	if (!setting<boolean>('history.commitGraph') || graphWriting) return;
	const mark = JSON.stringify([r.head, r.branches.map(b => b.hash), r.remoteBranches.map(b => b.hash), r.tags.map(t => t.hash)]);
	if (graphWritten.get(path) === mark) return;
	graphWriting = true;
	invoke('write_commit_graph', { repo: path })
		.then(() => { graphWritten.set(path, mark); })
		.catch(() => {})
		.finally(() => { graphWriting = false; });
}

/** 下の端に近づいたら続きを読み込む。読み込んだ行が画面に収まってスクロールできないときも続けて読む */
function loadMoreIfNeeded() {
	const el = $('history');
	if (hasMore && $('progress').hidden && el.scrollTop + el.clientHeight >= el.scrollHeight - ROW_H * 4) loadHistory(true);
}

const REF_ICON = {
	branch: '<svg viewBox="0 0 16 16" width="11" height="11"><circle cx="5" cy="3.5" r="1.6"/><circle cx="5" cy="12.5" r="1.6"/><circle cx="11.5" cy="5.5" r="1.6"/><path d="M5 5.1v5.8M11.5 7.1c0 2.6-6.5 1.8-6.5 4" fill="none"/></svg>',
	tag: '<svg viewBox="0 0 16 16" width="11" height="11"><path d="M2.5 2.5h5.2l6 6-5.2 5.2-6-6z" fill="none" stroke-linejoin="round"/><circle cx="5.4" cy="5.4" r="1"/></svg>',
	stash: '<svg viewBox="0 0 16 16" width="11" height="11"><path d="M2.5 6.5h11v6.5h-11zM4 3.5h8" fill="none" stroke-linejoin="round"/></svg>',
};

/** ブランチ・タグ・スタッシュの札。左の印をそのコミットの線の色で塗り、札全体も同じ色で薄く塗る */
function refPill(icon: keyof typeof REF_ICON, name: string, color: string, extra: string[] = [], cls = '', onMenu?: (ev: MouseEvent) => void, onOpen?: () => void): HTMLElement {
	const el = h('span', `ref ref-${icon}${cls ? ' ' + cls : ''}`);
	if (onMenu) el.addEventListener('contextmenu', onMenu);
	if (onOpen) {
		// ダブルクリックの2回目のクリックで行の詳細が閉じないよう、行へ伝えない
		el.addEventListener('click', ev => { if (ev.detail > 1) ev.stopPropagation(); });
		el.addEventListener('dblclick', ev => { ev.stopPropagation(); onOpen(); });
	}
	el.style.setProperty('--c', color);
	const mark = h('span', 'ref-icon');
	mark.innerHTML = REF_ICON[icon];
	el.append(mark, h('span', 'ref-name', name));
	for (const x of extra) el.append(h('span', 'ref-remote', x));
	el.title = extra.length ? `${name}(${extra.map(r => `${r}/${name}`).join('、')} と同じ位置)` : name;
	return el;
}

/** コミットに付く札。同じ位置にある同じ名前のリモートブランチは、ローカルブランチの札にリモート名だけを添える */
function refLabels(hash: string, color: string): HTMLElement[] {
	if (!refs) return [];
	const out: HTMLElement[] = [];
	const headName = refs.head.kind === 'branch' ? refs.head.name : null;
	const hidden = repo ? repoSettings(repo.root).hiddenRemotes : [];
	const remotes = showRemotes() ? refs.remoteBranches.filter(r => r.hash === hash && r.name !== 'HEAD' && !hidden.includes(r.remote)) : [];
	const merged = new Set<string>();
	for (const b of refs.branches) {
		if (b.hash !== hash) continue;
		const same = remotes.filter(r => r.name === b.name);
		same.forEach(r => merged.add(`${r.remote}/${r.name}`));
		out.push(refPill('branch', b.name, color, same.map(r => r.remote), b.name === headName ? 'head' : '', ev => branchMenu(ev, b.name), () => checkoutByLabel('branch', b.name)));
	}
	for (const r of remotes) {
		if (!merged.has(`${r.remote}/${r.name}`)) out.push(refPill('branch', `${r.remote}/${r.name}`, color, [], 'remote', ev => remoteBranchMenu(ev, r.remote, r.name), () => checkoutByLabel('remote', r.name, r.remote)));
	}
	for (const t of refs.tags) if (t.hash === hash) out.push(refPill('tag', t.name, color, [], '', ev => tagMenu(ev, t.name, t.annotated), () => checkoutByLabel('tag', t.name)));
	return out;
}

function renderRows() {
	const box = $('rows');
	const svg = $('graphSvg') as unknown as SVGSVGElement;
	box.replaceChildren(svg);
	$('emptyMessage').hidden = !!repo;
	if (!repo) { svg.replaceChildren(); return; }
	const headHash = refs?.head.kind === 'branch' ? refs.branches.find(b => refs!.head.kind === 'branch' && b.name === refs!.head.name)?.hash
		: refs?.head.kind === 'detached' ? refs.head.hash : undefined;

	const related = setting<boolean>('history.dimUnrelated') ? ancestorsOf(headHash) : null;
	const frag = document.createDocumentFragment();
	rows.forEach((row, i) => {
		const el = document.createElement('div');
		// 1行おきに薄く色を付ける。詳細を間に挟んでも縞がずれないよう、番号で決める
		el.className = i % 2 ? 'row stripe' : 'row';
		const cells = ['c-graph', 'c-desc', 'c-date', 'c-author', 'c-hash'].map(c => {
			const d = document.createElement('div');
			d.className = c;
			el.append(d);
			return d;
		});
		const [, desc, date, author, hash] = cells;
		const item = row.item;
		if (item.kind === 'commit') {
			const c = item.commit;
			const color = graphColor(row.graph.color);
			if (c.hash === headHash) {
				el.classList.add('head');
				// HEAD のコミットには、札の前に線の色の輪を付ける
				const ring = h('span', 'head-mark');
				ring.style.setProperty('--c', color);
				ring.title = 'HEAD';
				desc.append(ring);
			}
			// マージコミットは件名を薄くする(FR-HS-19)
			if (c.parents.length > 1) el.classList.add('merge');
			// 関係の薄いコミット(マージコミットと、HEAD の祖先でないコミット)を薄くする(FR-HS-19)
			if (related && (c.parents.length > 1 || !related.has(c.hash))) el.classList.add('dim');
			const subject = h('span', 'subject', c.subject);
			const labels = refLabels(c.hash, color);
			if (setting<string>('labels.position') === 'before') desc.append(...labels, subject); else desc.append(subject, ...labels);
			desc.title = c.subject;
			const time = setting<string>('date.type') === 'commit' ? c.commitTime : c.authorTime;
			date.textContent = showTime(time);
			date.title = formatTime(time);
			author.textContent = c.authorName;
			author.title = c.authorEmail;
			hash.textContent = c.hash.slice(0, 8);
			hash.title = c.hash;
		} else if (item.kind === 'workingChanges') {
			el.classList.add('uncommitted');
			desc.textContent = `未コミットの変更(${item.fileCount})`;
			hash.textContent = '*';
		} else {
			el.classList.add('uncommitted');
			desc.append(refPill('stash', `stash@{${item.stash.index}}`, graphColor(row.graph.color)), h('span', 'subject', item.stash.message));
			date.textContent = showTime(item.stash.time);
			date.title = formatTime(item.stash.time);
			hash.textContent = item.stash.hash.slice(0, 8);
			hash.title = item.stash.hash;
		}
		const key = rowKey(row);
		el.dataset.key = key;
		if (key === selected || key === compareWith) el.classList.add('selected');
		// 右クリックでも左クリックと同じく、その行を選んで詳細を開く。札の右クリックより先に動くよう、捕捉の段階で選ぶ。
		// メニューはスクロールで閉じるので、詳細を見せるためのスクロールはしない
		el.addEventListener('contextmenu', () => { if (key !== selected && key !== compareWith) select(key, false, false); }, true);
		el.addEventListener('contextmenu', ev => {
			if (item.kind === 'commit') commitMenu(ev, item.commit);
			else if (item.kind === 'stash') stashMenu(ev, item.stash);
			else workingMenu(ev);
		});
		el.addEventListener('click', ev => {
			if (ev.ctrlKey && selected && selected !== key) compare(key);
			// 開いている行をもう一度クリックしたら閉じる
			else if (!ev.ctrlKey && key === selected && !compareWith) unselect();
			else select(key);
		});
		frag.append(el);
	});
	box.append(frag);
	applyFind(false);
	drawGraph(svg, headHash);
}

/** 読み込んだコミットの中で、HEAD とその祖先のハッシュ */
function ancestorsOf(head: string | undefined): Set<string> {
	const parents = new Map<string, string[]>();
	for (const r of rows) if (r.item.kind === 'commit') parents.set(r.item.commit.hash, r.item.commit.parents);
	const seen = new Set<string>();
	const stack = head ? [head] : [];
	while (stack.length) {
		const h0 = stack.pop()!;
		if (seen.has(h0)) continue;
		seen.add(h0);
		for (const p of parents.get(h0) ?? []) stack.push(p);
	}
	return seen;
}

// ---------- 検索(FR-HS-13) ----------

/** 見つかった行の印と、いま見ている番号 */
let findKeys: string[] = [];
let findIndex = -1;

function openFind() {
	if (!repo) return;
	$('findBar').hidden = false;
	const input = $<HTMLInputElement>('findInput');
	input.focus();
	input.select();
	applyFind(true);
}

function closeFind() {
	$('findBar').hidden = true;
	findKeys = [];
	findIndex = -1;
	markFind();
}

/** 読み込んだ行から、件名・作成者・ハッシュの先頭が合う行を探す。`jump` なら最初の候補へ移動する */
function applyFind(jump: boolean) {
	const q = $<HTMLInputElement>('findInput').value.trim().toLowerCase();
	const prev = findKeys[findIndex];
	findKeys = [];
	if (!$('findBar').hidden && q) {
		for (const row of rows) {
			const item = row.item;
			const hit = item.kind === 'commit'
				? item.commit.subject.toLowerCase().includes(q) || item.commit.authorName.toLowerCase().includes(q) || item.commit.hash.startsWith(q)
				: item.kind === 'stash' ? item.stash.message.toLowerCase().includes(q) || item.stash.hash.startsWith(q) : false;
			if (hit) findKeys.push(rowKey(row));
		}
	}
	// 読み直しても、見ていた行が残っていればそこを指したままにする
	const keep = prev ? findKeys.indexOf(prev) : -1;
	findIndex = keep >= 0 && !jump ? keep : findKeys.length ? 0 : -1;
	markFind();
	if (jump) scrollToFind();
}

function stepFind(delta: number) {
	if (!findKeys.length) return;
	findIndex = (findIndex + delta + findKeys.length) % findKeys.length;
	markFind();
	scrollToFind();
}

function markFind() {
	const hits = new Set(findKeys);
	const current = findKeys[findIndex];
	for (const e of $('rows').querySelectorAll<HTMLElement>('.row')) {
		e.classList.toggle('find-hit', hits.has(e.dataset.key!));
		e.classList.toggle('find-current', e.dataset.key === current);
	}
	const q = $<HTMLInputElement>('findInput').value.trim();
	$('findCount').textContent = !q ? '' : findKeys.length ? `${findIndex + 1} / ${findKeys.length}` : '見つかりません';
	$('findBar').classList.toggle('none', !!q && !findKeys.length);
}

function scrollToFind() {
	const key = findKeys[findIndex];
	if (!key) return;
	$('rows').querySelector<HTMLElement>(`.row[data-key="${CSS.escape(key)}"]`)?.scrollIntoView({ block: 'center' });
}

// ---------- 選択と詳細 ----------

function rowKey(row: Row): string {
	const item = row.item;
	return item.kind === 'commit' ? item.commit.hash : item.kind === 'stash' ? `stash@{${item.stash.index}}` : '*';
}


function headHash(): string | null {
	const head = refs?.head;
	if (!head) return null;
	if (head.kind === 'detached') return head.hash;
	if (head.kind === 'branch') return refs!.branches.find(b => b.name === head.name)?.hash ?? null;
	return null;
}

/** HEAD のコミットを選んで見える位置に出す(FR-HS-14) */
function jumpToHead() {
	const head = headHash();
	if (!head) { toast('HEAD にはまだコミットがありません'); return; }
	if (!rows.some(r => rowKey(r) === head)) { toast('HEAD のコミットはまだ読み込まれていません'); return; }
	select(head, true);
}

/** いま選んでいる行より下の、次のスタッシュを選ぶ。最後のスタッシュの次は最初に戻る(FR-HS-14) */
function jumpToNextStash() {
	const stashes = rows.map((r, i) => ({ key: rowKey(r), i, stash: r.item.kind === 'stash' })).filter(x => x.stash);
	if (!stashes.length) { toast('スタッシュはありません'); return; }
	const now = rows.findIndex(r => rowKey(r) === selected);
	select((stashes.find(x => x.i > now) ?? stashes[0]).key, true);
}

function selectionFor(key: string): Selection | null {
	const row = rows.find(r => rowKey(r) === key);
	if (!row) return null;
	const item = row.item;
	if (item.kind === 'commit') return { kind: 'commit', hash: item.commit.hash };
	if (item.kind === 'stash') return { kind: 'stash', stash: item.stash };
	return { kind: 'working', head: headHash() };
}

function markSelected(scroll: boolean) {
	for (const e of $('rows').querySelectorAll<HTMLElement>('.row')) {
		const on = e.dataset.key === selected || e.dataset.key === compareWith;
		e.classList.toggle('selected', on);
		if (on && scroll && e.dataset.key === selected) e.scrollIntoView({ block: 'nearest' });
	}
}

/** `reveal` が false なら、詳細を見せるためのスクロールをしない(再読み込みのあと) */
function select(key: string, scroll = false, reveal = true) {
	const sel = selectionFor(key);
	if (!sel) { toast('そのコミットはまだ読み込まれていません'); return; }
	selected = key;
	compareWith = null;
	markSelected(scroll);
	placeDetails(reveal);
	showDetails(sel);
}

/** 選んでいる行と、Ctrl+クリックした行を比べる。下の行(古い方)を変更前にする */
function compare(key: string, reveal = true) {
	const ia = rows.findIndex(r => rowKey(r) === selected);
	const ib = rows.findIndex(r => rowKey(r) === key);
	if (ia < 0 || ib < 0) return;
	const [older, newer] = ia > ib ? [rows[ia], rows[ib]] : [rows[ib], rows[ia]];
	const rev = (r: Row) => r.item.kind === 'commit' ? r.item.commit.hash : r.item.kind === 'stash' ? r.item.stash.hash : null;
	const label = (r: Row) => r.item.kind === 'commit' ? r.item.commit.hash.slice(0, 8) : r.item.kind === 'stash' ? `stash@{${r.item.stash.index}}` : '作業中のファイル';
	const from = rev(older);
	if (!from) return;
	compareWith = key;
	markSelected(false);
	placeDetails(reveal);
	showDetails({ kind: 'compare', from, to: rev(newer), fromLabel: label(older), toLabel: label(newer) });
}

function unselect() {
	selected = null;
	compareWith = null;
	markSelected(false);
	closeDetails();
	redrawGraph();
}

/** 再読み込みのあと、選んでいた行がまだあれば詳細を読み直す */
function refreshDetails() {
	if (!selected) return;
	if (!rows.some(r => rowKey(r) === selected)) { unselect(); return; }
	if (compareWith) {
		const other = compareWith;
		if (rows.some(r => rowKey(r) === other)) compare(other, false); else select(selected, false, false);
	} else {
		select(selected, false, false);
	}
}

/** 上下の矢印キーで隣の行を選ぶ */
function moveSelection(delta: number) {
	if (!rows.length) return;
	const i = selected ? rows.findIndex(r => rowKey(r) === selected) : -1;
	const next = rows[Math.min(rows.length - 1, Math.max(0, i < 0 ? 0 : i + delta))];
	select(rowKey(next), true);
}

/** 詳細を選んだ行のすぐ下に置き、グラフを描き直す */
function placeDetails(reveal: boolean) {
	const anchor = $('rows').querySelector<HTMLElement>(`.row[data-key="${CSS.escape(selected ?? '')}"]`);
	if (!anchor) return;
	if (anchor.nextElementSibling !== detailsEl) anchor.after(detailsEl);
	redrawGraph();
	// 詳細が画面の外にはみ出すなら、見える位置までスクロールする
	if (reveal) requestAnimationFrame(() => detailsEl.scrollIntoView({ block: 'nearest' }));
}

function redrawGraph() {
	drawGraph($('graphSvg') as unknown as SVGSVGElement, headHash() ?? undefined);
}

/** 各行の丸と、次の行への線を描く(画面 設計書 §2.1) */
function drawGraph(svg: SVGSVGElement, headHash: string | undefined) {
	const NS = 'http://www.w3.org/2000/svg';
	const x = (col: number) => col * COL_W + COL_W / 2;
	// 詳細を開いている行より下は、詳細の高さの分だけ下にずれる
	const open = detailsEl.isConnected ? rows.findIndex(r => rowKey(r) === selected) : -1;
	const extra = open >= 0 ? detailsEl.offsetHeight : 0;
	const y = (i: number) => i * ROW_H + ROW_H / 2 + (open >= 0 && i > open ? extra : 0);
	const color = graphColor;
	const angular = setting<string>('graph.style') === 'angular';
	const width = String(setting<number>('graph.lineWidth'));
	let maxCol = 0;
	const lines: SVGElement[] = [];
	const dots: SVGElement[] = [];
	rows.forEach((row, i) => {
		const g = row.graph;
		maxCol = Math.max(maxCol, g.column, ...g.lines.flatMap(l => [l.from, l.to]));
		for (const l of g.lines) {
			const p = document.createElementNS(NS, 'path');
			const x1 = x(l.from), y1 = y(i), x2 = x(l.to), y2 = y(i + 1);
			// 列が変わる線は曲線でつなぐ
			// 列が変わる線は最初の1行分で曲がり、あとは真下へ伸ばす(詳細を開いた行の下でも形が変わらない)
			const bend = y1 + ROW_H;
			p.setAttribute('d', x1 === x2 ? `M${x1} ${y1}V${y2}`
				: angular ? `M${x1} ${y1}L${x2} ${bend}V${y2}`
				: `M${x1} ${y1}C${x1} ${y1 + ROW_H * .6} ${x2} ${bend - ROW_H * .6} ${x2} ${bend}V${y2}`);
			p.setAttribute('stroke', color(l.color));
			p.setAttribute('stroke-width', width);
			p.setAttribute('fill', 'none');
			if (l.dashed) p.setAttribute('stroke-dasharray', '3 3');
			lines.push(p);
		}
		const c = document.createElementNS(NS, 'circle');
		const item = row.item;
		const hollow = item.kind !== 'commit' || item.commit.hash === headHash;
		c.setAttribute('cx', String(x(g.column)));
		c.setAttribute('cy', String(y(i)));
		c.setAttribute('r', item.kind === 'commit' ? '4' : '3');
		c.setAttribute('stroke', color(g.color));
		c.setAttribute('stroke-width', '1.5');
		c.setAttribute('fill', hollow ? 'var(--bg)' : color(g.color));
		dots.push(c);
	});
	const graphW = Math.max(48, (maxCol + 1) * COL_W + 8);
	document.documentElement.style.setProperty('--graph-w', `${graphW}px`);
	svg.setAttribute('width', String(graphW));
	svg.setAttribute('height', String(rows.length * ROW_H + extra));
	svg.replaceChildren(...lines, ...dots);
}

// ---------- リポジトリを開く・閉じる ----------

async function openRepo(path: string) {
	try {
		repo = await invoke<RepoInfo>('open_repo', { path });
	} catch (e) {
		toast(errorText(e), true);
		return;
	}
	saved.current = repo.root;
	save();
	branches = [];
	unselect();
	// 別のリポジトリの履歴は残さず、読み込み中を出す
	refs = null;
	rows = [];
	cursor = null;
	renderRows();
	renderRepos();
	renderTopbar();
	$('history').scrollTop = 0;
	await invoke('watch_repo', { path: repo.root }).catch(e => toast(String(e), true));
	await loadHistory(false);
}

function closeRepo() {
	unselect();
	closeFind();
	repo = null;
	refs = null;
	rows = [];
	saved.current = null;
	renderTopbar();
	renderBranchFilter();
	renderRows();
	hasMore = false;
}

/** 現在のブランチを上流ブランチへプッシュする。上流ブランチが無いか名前が違えば、プッシュ先を選ぶダイアログを出す */
async function pushCurrent() {
	if (!repo || !refs) return;
	const btn = $<HTMLButtonElement>('pushBtn');
	if (btn.classList.contains('working')) return;
	if (refs.head.kind !== 'branch') { toast('ブランチをチェックアウトしていないので、プッシュできません', true); return; }
	const name = refs.head.name;
	const upstream = refs.branches.find(b => b.name === name)?.upstream;
	const remote = upstream ? refs.remotes.map(r => r.name).find(r => upstream === `${r}/${name}`) : undefined;
	if (!remote) { pushDialog(name); return; }
	const root = repo.root;
	btn.classList.add('working');
	btn.querySelector('.label')!.textContent = 'プッシュ中…';
	try {
		await invoke('push_branch', { repo: root, args: { name, remotes: [remote], setUpstream: false, force: 'none' } });
		toast(`${name} を ${remote} にプッシュしました`);
	} catch (e) {
		toast(errorText(e), true);
	} finally {
		btn.classList.remove('working');
		btn.querySelector('.label')!.textContent = '現在のブランチをプッシュ';
	}
	if (repo?.root === root) await loadHistory(false);
}

async function fetchAll() {
	if (!repo) return;
	const btn = $<HTMLButtonElement>('fetchBtn');
	if (btn.classList.contains('working')) return;
	btn.classList.add('working');
	btn.querySelector('.label')!.textContent = 'フェッチ中…';
	try {
		await invoke('fetch', { repo: repo.root, remote: null, prune: false, pruneTags: false });
		toast('フェッチしました');
	} catch (e) {
		toast(errorText(e), true);
	} finally {
		btn.classList.remove('working');
		btn.querySelector('.label')!.textContent = 'すべてのリモートからフェッチ';
	}
	await loadHistory(false);
}

// ---------- 起動 ----------

$('addRepoBtn').addEventListener('click', addRepo);
$('emptyAddBtn').addEventListener('click', addRepo);
$('sidebarToggle').addEventListener('click', () => setSidebar(!saved.sidebar));
$('refreshBtn').addEventListener('click', () => loadHistory(false));
$('fetchBtn').addEventListener('click', fetchAll);
$('pushBtn').addEventListener('click', pushCurrent);
// 一番下までスクロールしたら続きを読み込む(FR-HS-07)
$('history').addEventListener('scroll', loadMoreIfNeeded);
$('remoteToggle').addEventListener('click', () => {
	if (!repo) return;
	const root = repo.root;
	saved.hideRemotes = showRemotes() ? [...saved.hideRemotes, root] : saved.hideRemotes.filter(p => p !== root);
	save();
	renderRemoteToggle();
	loadHistory(false);
});
$('branchFilter').addEventListener('click', () => setBranchFilter([]));
$('findBtn').addEventListener('click', () => ($('findBar').hidden ? openFind() : closeFind()));
$('findInput').addEventListener('input', () => applyFind(true));
$('findInput').addEventListener('keydown', ev => {
	if (ev.key === 'Enter') { ev.preventDefault(); stepFind(ev.shiftKey ? -1 : 1); }
	if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); closeFind(); }
});
$('findPrev').addEventListener('click', () => stepFind(-1));
$('findNext').addEventListener('click', () => stepFind(1));
$('findClose').addEventListener('click', closeFind);
$('terminalBtn').addEventListener('click', () => {
	if (repo) invoke('open_terminal', { repo: repo.root }).catch(e => toast(String(e), true));
});
$('switchBranchBtn').addEventListener('click', showBranchDialog);
$('settingsBtn').addEventListener('click', () => showSettings());
$('themeBtn').addEventListener('click', () => { toggleTheme().catch(e => toast(String(e), true)); });
setSettingsOpener(showSettings);
document.addEventListener('keydown', ev => {
	if (ev.ctrlKey && ev.key.toLowerCase() === 'b') { ev.preventDefault(); setSidebar(!saved.sidebar); }
	if (ev.key === 'F5' || isShortcut(ev, 'keys.refresh')) { ev.preventDefault(); loadHistory(false); return; }
	if (isShortcut(ev, 'keys.find') && !document.querySelector('.overlay')) { ev.preventDefault(); openFind(); return; }
	if (ev.ctrlKey && ev.key === ',' && !document.querySelector('.overlay')) { ev.preventDefault(); showSettings(); }
	if (document.querySelector('.overlay') || (ev.target as HTMLElement).closest('input, select, textarea')) return;
	if (ev.key === 'Escape') unselect();
	if (isShortcut(ev, 'keys.head')) { ev.preventDefault(); jumpToHead(); return; }
	if (isShortcut(ev, 'keys.nextStash')) { ev.preventDefault(); jumpToNextStash(); return; }
	if (ev.key === 'ArrowDown') { ev.preventDefault(); moveSelection(1); }
	if (ev.key === 'ArrowUp') { ev.preventDefault(); moveSelection(-1); }
});
listen<string>('repo-changed', ev => {
	if (repo && ev.payload === repo.root) loadHistory(false);
});

setSidebar(saved.sidebar);
setupSidebarResize();
setupColumns();
setupActions({
	repo: () => repo?.root ?? null,
	refs: () => refs,
	reload: () => loadHistory(false),
});
setupDetails({
	repo: () => repo?.root ?? null,
	select: (hash: string) => select(hash, true),
	close: unselect,
	relayout: redrawGraph,
	reload: () => loadHistory(false),
});
renderRemoteToggle();
renderRepos();
renderTopbar();
renderRows();
// 設定を読み、SSH の接続先を登録してから、前回のリポジトリを開く
Promise.all([
	loadSettings().catch(e => toast(`アプリの設定を読めませんでした。既定の値で動きます: ${e}`, true)),
	invoke('set_ssh_hosts', { hosts: saved.hosts }).catch(e => toast(String(e), true)),
]).finally(() => { if (saved.current) openRepo(saved.current); });
