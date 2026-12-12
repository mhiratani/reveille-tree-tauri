// ReViTree の画面。Git の操作は Rust の command を呼ぶ(Git操作 設計書 §3〜§5)
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import type { CommitPage } from '../../bindings/CommitPage';
import type { GitError } from '../../bindings/GitError';
import type { Head } from '../../bindings/Head';
import type { LogQuery } from '../../bindings/LogQuery';
import type { Refs } from '../../bindings/Refs';
import type { RepoInfo } from '../../bindings/RepoInfo';
import type { Row } from '../../bindings/Row';

const PAGE = 300;
const ROW_H = 24;
const COL_W = 16;
/** グラフの色の並び。番号が並びの数を超えたら最初に戻る(画面 設計書 §2.1) */
const COLORS = ['#7464f0', '#3fa9f5', '#f08a5d', '#2bb673', '#e5536b', '#b27cf8', '#e0b030', '#14b8a6'];

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

// ---------- 保存する状態 ----------

interface Saved { repos: string[]; current: string | null; showRemotes: boolean; sidebar: boolean }
const saved: Saved = { repos: [], current: null, showRemotes: true, sidebar: true, ...JSON.parse(localStorage.getItem('revitree') ?? '{}') };
const save = () => localStorage.setItem('revitree', JSON.stringify(saved));

// ---------- 表示中のリポジトリ ----------

let repo: RepoInfo | null = null;
let refs: Refs | null = null;
let rows: Row[] = [];
let cursor: string | null = null;
let branch = '';
let loading = 0;

function errorText(e: unknown): string {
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

function toast(text: string, error = false) {
	const el = document.createElement('div');
	el.className = 'toast' + (error ? ' error' : '');
	el.textContent = text;
	$('toasts').append(el);
	setTimeout(() => el.remove(), error ? 8000 : 3000);
}

const baseName = (p: string) => p.replace(/[\\/]+$/, '').split(/[\\/]/).pop() ?? p;

// ---------- サイドバー ----------

function renderRepos() {
	const list = $('repoList');
	list.replaceChildren();
	for (const path of saved.repos) {
		const el = document.createElement('div');
		el.className = 'repo' + (path === saved.current ? ' active' : '');
		el.innerHTML = '<span class="icon">📁</span><div class="body"><div class="name"></div><div class="sub"></div></div><button class="rm" title="一覧から外す">✕</button>';
		el.querySelector('.name')!.textContent = baseName(path);
		el.querySelector('.sub')!.textContent = path;
		el.addEventListener('click', () => openRepo(path));
		el.querySelector('.rm')!.addEventListener('click', ev => {
			ev.stopPropagation();
			saved.repos = saved.repos.filter(p => p !== path);
			if (saved.current === path) closeRepo();
			save();
			renderRepos();
		});
		list.append(el);
	}
}

async function addLocal() {
	const dir = await open({ directory: true, title: 'リポジトリのフォルダを選ぶ' });
	if (typeof dir !== 'string') return;
	try {
		const info = await invoke<RepoInfo>('open_repo', { path: dir });
		if (!saved.repos.includes(info.root)) saved.repos.push(info.root);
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
	$('repoName').textContent = repo ? baseName(repo.root) : 'ReViTree';
	const el = $('headBranch');
	el.hidden = !repo;
	if (!repo) return;
	const head: Head = refs?.head ?? repo.head;
	el.classList.toggle('detached', head.kind === 'detached');
	el.textContent = head.kind === 'branch' ? `⎇ ${head.name}`
		: head.kind === 'unborn' ? `⎇ ${head.name}(コミットなし)`
		: `HEAD ${head.hash.slice(0, 8)}`;
}

// ---------- ボトムバー ----------

function renderBranchSelect() {
	const sel = $<HTMLSelectElement>('branchSelect');
	sel.replaceChildren(new Option('すべて', ''));
	for (const b of refs?.branches ?? []) sel.append(new Option(b.name, b.name));
	if (saved.showRemotes) {
		for (const r of refs?.remoteBranches ?? []) {
			if (r.name !== 'HEAD') sel.append(new Option(`${r.remote}/${r.name}`, `refs/remotes/${r.remote}/${r.name}`));
		}
	}
	if (![...sel.options].some(o => o.value === branch)) branch = '';
	sel.value = branch;
}

function renderRemoteToggle() {
	const btn = $('remoteToggle');
	btn.setAttribute('aria-pressed', String(saved.showRemotes));
	btn.querySelector('.label')!.textContent = saved.showRemotes ? 'リモートブランチを隠す' : 'リモートブランチを表示';
}

// ---------- 履歴 ----------

function query(): LogQuery {
	return {
		maxCount: PAGE, skip: rows.filter(r => r.item.kind === 'commit').length, order: 'date',
		branches: branch ? [branch] : [],
		remotes: saved.showRemotes ? (refs?.remotes.map(r => r.name) ?? []) : [],
		tags: true, reflog: false, firstParent: false, mailmap: false, signature: false,
		workingChanges: true, untracked: true, stashes: true, cursor
	};
}

async function loadHistory(more: boolean) {
	if (!repo) return;
	const token = ++loading;
	const path = repo.root;
	try {
		if (!more) {
			refs = await invoke<Refs>('list_refs', { repo: path });
			rows = [];
			cursor = null;
		}
		const page = await invoke<CommitPage>('list_commits', { repo: path, query: query() });
		if (token !== loading) return;
		rows = rows.concat(page.rows);
		cursor = page.cursor;
		$('more').hidden = !page.hasMore;
	} catch (e) {
		if (token === loading) toast(errorText(e), true);
	}
	if (token !== loading) return;
	renderTopbar();
	renderBranchSelect();
	renderRows();
}

function refLabels(hash: string): HTMLElement[] {
	if (!refs) return [];
	const out: HTMLElement[] = [];
	const pill = (text: string, cls: string) => {
		const el = document.createElement('span');
		el.className = 'ref ' + cls;
		el.textContent = text;
		out.push(el);
	};
	const headName = refs.head.kind === 'branch' ? refs.head.name : null;
	for (const b of refs.branches) if (b.hash === hash) pill(b.name, b.name === headName ? 'head' : 'branch');
	if (saved.showRemotes) for (const r of refs.remoteBranches) if (r.hash === hash && r.name !== 'HEAD') pill(`${r.remote}/${r.name}`, 'remote');
	for (const t of refs.tags) if (t.hash === hash) pill(t.name, 'tag');
	return out;
}

const pad = (n: number) => String(n).padStart(2, '0');
function formatTime(sec: number): string {
	const d = new Date(sec * 1000);
	return `${d.getFullYear()}/${pad(d.getMonth() + 1)}/${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function renderRows() {
	const box = $('rows');
	const svg = $('graphSvg') as unknown as SVGSVGElement;
	box.replaceChildren(svg);
	$('emptyMessage').hidden = !!repo;
	if (!repo) { svg.replaceChildren(); return; }
	const headHash = refs?.head.kind === 'branch' ? refs.branches.find(b => refs!.head.kind === 'branch' && b.name === refs!.head.name)?.hash
		: refs?.head.kind === 'detached' ? refs.head.hash : undefined;

	const frag = document.createDocumentFragment();
	for (const row of rows) {
		const el = document.createElement('div');
		el.className = 'row';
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
			if (c.hash === headHash) el.classList.add('head');
			const subject = document.createElement('span');
			subject.className = 'subject';
			subject.textContent = c.subject;
			desc.append(...refLabels(c.hash), subject);
			desc.title = c.subject;
			date.textContent = formatTime(c.authorTime);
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
			desc.append(Object.assign(document.createElement('span'), { className: 'ref', textContent: `stash@{${item.stash.index}}` }), item.stash.message);
			date.textContent = formatTime(item.stash.time);
			hash.textContent = item.stash.hash.slice(0, 8);
			hash.title = item.stash.hash;
		}
		el.addEventListener('click', () => {
			box.querySelector('.row.selected')?.classList.remove('selected');
			el.classList.add('selected');
		});
		frag.append(el);
	}
	box.append(frag);
	drawGraph(svg, headHash);
}

/** 各行の丸と、次の行への線を描く(画面 設計書 §2.1) */
function drawGraph(svg: SVGSVGElement, headHash: string | undefined) {
	const NS = 'http://www.w3.org/2000/svg';
	const x = (col: number) => col * COL_W + COL_W / 2;
	const y = (i: number) => i * ROW_H + ROW_H / 2;
	const color = (n: number) => COLORS[n % COLORS.length];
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
			p.setAttribute('d', x1 === x2 ? `M${x1} ${y1}V${y2}` : `M${x1} ${y1}C${x1} ${y1 + ROW_H * .6} ${x2} ${y2 - ROW_H * .6} ${x2} ${y2}`);
			p.setAttribute('stroke', color(l.color));
			p.setAttribute('stroke-width', '2');
			p.setAttribute('fill', 'none');
			if (l.dashed) p.setAttribute('stroke-dasharray', '3 3');
			lines.push(p);
		}
		const c = document.createElementNS(NS, 'circle');
		const item = row.item;
		const hollow = item.kind !== 'commit' || item.commit.hash === headHash;
		c.setAttribute('cx', String(x(g.column)));
		c.setAttribute('cy', String(y(i)));
		c.setAttribute('r', item.kind === 'commit' ? '4.5' : '3.5');
		c.setAttribute('stroke', color(g.color));
		c.setAttribute('stroke-width', '2');
		c.setAttribute('fill', hollow ? 'var(--bg)' : color(g.color));
		dots.push(c);
	});
	const width = Math.max(48, (maxCol + 1) * COL_W + 8);
	document.documentElement.style.setProperty('--graph-w', `${width}px`);
	svg.setAttribute('width', String(width));
	svg.setAttribute('height', String(rows.length * ROW_H));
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
	branch = '';
	renderRepos();
	renderTopbar();
	$('history').scrollTop = 0;
	await invoke('watch_repo', { path: repo.root }).catch(e => toast(String(e), true));
	await loadHistory(false);
}

function closeRepo() {
	repo = null;
	refs = null;
	rows = [];
	saved.current = null;
	renderTopbar();
	renderBranchSelect();
	renderRows();
	$('more').hidden = true;
}

async function fetchAll() {
	if (!repo) return;
	const btn = $<HTMLButtonElement>('fetchBtn');
	btn.disabled = true;
	try {
		await invoke('fetch', { repo: repo.root, remote: null, prune: false, pruneTags: false });
		toast('フェッチしました');
	} catch (e) {
		toast(errorText(e), true);
	} finally {
		btn.disabled = false;
	}
	await loadHistory(false);
}

// ---------- 起動 ----------

$('addLocalBtn').addEventListener('click', addLocal);
$('sidebarToggle').addEventListener('click', () => setSidebar(!saved.sidebar));
$('refreshBtn').addEventListener('click', () => loadHistory(false));
$('fetchBtn').addEventListener('click', fetchAll);
$('moreBtn').addEventListener('click', () => loadHistory(true));
$('remoteToggle').addEventListener('click', () => {
	saved.showRemotes = !saved.showRemotes;
	save();
	renderRemoteToggle();
	loadHistory(false);
});
$<HTMLSelectElement>('branchSelect').addEventListener('change', ev => {
	branch = (ev.target as HTMLSelectElement).value;
	loadHistory(false);
});
document.addEventListener('keydown', ev => {
	if (ev.ctrlKey && ev.key.toLowerCase() === 'b') { ev.preventDefault(); setSidebar(!saved.sidebar); }
	if (ev.key === 'F5') { ev.preventDefault(); loadHistory(false); }
});
listen<string>('repo-changed', ev => {
	if (repo && ev.payload === repo.root) loadHistory(false);
});

setSidebar(saved.sidebar);
renderRemoteToggle();
renderRepos();
renderTopbar();
renderRows();
if (saved.current) openRepo(saved.current);
