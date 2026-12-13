// アプリの設定(FR-AP-01〜06)。保存は JSON ファイル(NFR-03)で、既定値と違う設定だけを書く
import { invoke } from '@tauri-apps/api/core';

export type SettingValue = string | number | boolean;

export type AppItem =
	| { type: 'boolean'; key: string; label: string; hint?: string; def: boolean }
	| { type: 'select'; key: string; label: string; hint?: string; def: string; options: [string, string][] }
	| { type: 'number'; key: string; label: string; hint?: string; def: number; min: number; max: number }
	| { type: 'font'; key: string; label: string; hint?: string; def: string; mono: boolean }
	| { type: 'shortcut'; key: string; label: string; hint?: string; def: string };

export interface AppSection { id: string; title: string; items: AppItem[] }

/** アプリの設定の項目。キーは設定のファイルにそのまま書く */
export const APP_SETTINGS: AppSection[] = [
	{ id: 'general', title: '一般', items: [
		{ type: 'select', key: 'theme', label: 'テーマ', hint: 'ボトムバーの太陽・月のボタンでも切り替えられる', def: 'system', options: [['system', 'OS に合わせる'], ['light', 'ライト'], ['dark', 'ダーク']] },
		{ type: 'select', key: 'date.format', label: '日付の形式', hint: '履歴の Date の列の出し方', def: 'datetime', options: [['datetime', '日付と時刻(2026/12/12 09:30)'], ['date', '日付だけ(2026/12/12)'], ['relative', 'いまからの時間(3時間前)']] },
		{ type: 'select', key: 'date.type', label: '表示する日付', def: 'author', options: [['author', '作成した日時'], ['commit', 'コミットした日時']] },
		{ type: 'boolean', key: 'details.markdown', label: 'メッセージの Markdown を整形する', hint: '見出し、箇条書き、コード、太字、リンクなど', def: true },
		{ type: 'select', key: 'details.fileView', label: '詳細のファイルの表示', hint: '詳細の右のボタンで、その場で切り替えられる', def: 'last', options: [['last', '前回の表示'], ['tree', 'ツリー'], ['list', '一覧']] },
		{ type: 'font', key: 'font.ui', label: '画面のフォント', hint: '空なら Segoe UI / Yu Gothic UI', def: '', mono: false },
		{ type: 'font', key: 'font.mono', label: '等幅フォント', hint: 'ハッシュと差分に使う。空なら Consolas', def: '', mono: true },
	] },
	{ id: 'columns', title: '列', items: [
		{ type: 'boolean', key: 'columns.date', label: 'Date の列を表示する', hint: '列の見出しの右クリックでも切り替えられる', def: true },
		{ type: 'number', key: 'columns.date.width', label: 'Date の列の幅(px)', hint: '列の見出しの境界のドラッグでも変えられる', def: 130, min: 60, max: 600 },
		{ type: 'boolean', key: 'columns.author', label: 'Author の列を表示する', def: true },
		{ type: 'number', key: 'columns.author.width', label: 'Author の列の幅(px)', def: 150, min: 60, max: 600 },
		{ type: 'boolean', key: 'columns.commit', label: 'Commit の列を表示する', def: true },
		{ type: 'number', key: 'columns.commit.width', label: 'Commit の列の幅(px)', def: 76, min: 60, max: 600 },
	] },
	{ id: 'graph', title: 'グラフ', items: [
		{ type: 'select', key: 'graph.style', label: '列が変わる線の形', def: 'rounded', options: [['rounded', '曲線'], ['angular', '直線']] },
		{ type: 'select', key: 'graph.palette', label: '線と札の色', def: 'default', options: [['default', '標準'], ['vivid', 'はっきりした色'], ['muted', '落ち着いた色']] },
		{ type: 'number', key: 'graph.lineWidth', label: '線の太さ(px)', def: 2, min: 1, max: 4 },
		{ type: 'select', key: 'labels.position', label: 'ブランチ・タグの札の位置', def: 'before', options: [['before', '件名の前'], ['after', '件名の後ろ'], ['right', '右端に寄せる']] },
	] },
	{ id: 'history', title: '履歴', items: [
		{ type: 'select', key: 'history.order', label: 'コミットの並び順', def: 'date', options: [['date', 'コミットした日時'], ['authorDate', '作成した日時'], ['topo', '親子の順(枝ごとにまとめる)']] },
		{ type: 'number', key: 'history.pageSize', label: '1回に読み込むコミットの数', hint: '下までスクロールすると続きを読み込む', def: 300, min: 50, max: 5000 },
		{ type: 'boolean', key: 'history.tags', label: 'タグを表示する', def: true },
		{ type: 'boolean', key: 'history.stashes', label: 'スタッシュを表示する', def: true },
		{ type: 'boolean', key: 'history.workingChanges', label: '未コミットの変更を表示する', def: true },
		{ type: 'boolean', key: 'history.untracked', label: '未追跡のファイルも未コミットの変更に含める', def: true },
		{ type: 'boolean', key: 'history.dimUnrelated', label: '関係の薄いコミットを薄く表示する', hint: 'マージコミットと、HEAD の祖先でないコミット', def: false },
		{ type: 'boolean', key: 'history.mailmap', label: '.mailmap で作成者の名前をそろえる', def: false },
		{ type: 'boolean', key: 'history.signature', label: 'コミットの署名の状態を調べる', hint: '署名の確かめに時間がかかることがある', def: false },
		{ type: 'boolean', key: 'history.commitGraph', label: '履歴を速く読むための索引(commit-graph)を作る', hint: 'リポジトリの .git の中に作り、ブランチやタグが動いたら足す。Git が gc で作るものと同じ', def: true },
	] },
	{ id: 'keys', title: 'ショートカットキー', items: [
		{ type: 'shortcut', key: 'keys.find', label: '検索', hint: '欄をクリックしてキーを押す。Backspace で使わないにする', def: 'Ctrl+F' },
		{ type: 'shortcut', key: 'keys.refresh', label: '再読み込み', hint: 'F5 はいつでも使える', def: 'Ctrl+R' },
		{ type: 'shortcut', key: 'keys.head', label: 'HEAD のコミットへ移動', def: 'Ctrl+H' },
		{ type: 'shortcut', key: 'keys.nextStash', label: '次のスタッシュへ移動', def: 'Ctrl+S' },
	] },
	{ id: 'dialogs', title: 'ダイアログの初期値', items: [
		{ type: 'boolean', key: 'dialog.merge.noFastForward', label: 'マージで早送りしない', def: true },
		{ type: 'boolean', key: 'dialog.cherryPick.recordOrigin', label: 'チェリーピックで元のコミットを書き添える(-x)', def: false },
		{ type: 'boolean', key: 'dialog.createBranch.checkout', label: 'ブランチを作ったあとチェックアウトする', def: true },
		{ type: 'boolean', key: 'dialog.stash.includeUntracked', label: 'スタッシュに未追跡のファイルも含める', def: true },
		{ type: 'boolean', key: 'dialog.deleteBranch.force', label: 'マージされていないブランチも削除する', def: false },
		{ type: 'select', key: 'dialog.addTag.type', label: 'タグの種類', def: 'annotated', options: [['annotated', '注釈付き'], ['light', '軽量']] },
		{ type: 'select', key: 'dialog.squashMessage', label: 'マージ・プルでスカッシュしたときのメッセージ', def: 'default', options: [['default', '「Merge branch …」'], ['gitSquashMsg', '取り込んだコミットのメッセージの一覧']] },
		{ type: 'select', key: 'dialog.reset.mode', label: 'リセットの戻し方', def: 'mixed', options: [['soft', 'ソフト(変更はインデックスに残す)'], ['mixed', 'ミックス(変更は作業中のファイルに残す)'], ['hard', 'ハード(変更をすべて捨てる)']] },
		{ type: 'select', key: 'dialog.discard.mode', label: '未コミットの変更の取り消し方', def: 'mixed', options: [['mixed', 'ステージだけ取り消す'], ['hard', 'すべて捨てる']] },
	] },
];

const ITEMS = new Map(APP_SETTINGS.flatMap(s => s.items).map(i => [i.key, i]));

/** 既定値と違う設定だけを持つ(ファイルの中身と同じ) */
let stored: Record<string, unknown> = {};

export function defaults(): Record<string, SettingValue> {
	return Object.fromEntries([...ITEMS.values()].map(i => [i.key, i.def]));
}

/** 設定の値。ファイルの値の型が違えば既定値にする */
export function setting<T extends SettingValue>(key: string): T {
	const item = ITEMS.get(key);
	const v = stored[key];
	if (!item) return v as T;
	return (typeof v === typeof item.def ? v : item.def) as T;
}

export function allSettings(): Record<string, SettingValue> {
	return Object.fromEntries([...ITEMS.keys()].map(k => [k, setting(k)]));
}

export async function loadSettings() {
	stored = await invoke<Record<string, unknown>>('read_settings');
	applySettings();
}

/** 値を保存する。既定値と同じ設定はファイルから消し、既定値が変わったときに追従させる。項目に無いキー(手で書いたもの)は残す */
export async function saveSettings(values: Record<string, SettingValue>) {
	const next: Record<string, unknown> = Object.fromEntries(Object.entries(stored).filter(([k]) => !ITEMS.has(k)));
	for (const [k, v] of Object.entries(values)) if (ITEMS.has(k) && v !== ITEMS.get(k)!.def) next[k] = v;
	await invoke('write_settings', { settings: next });
	stored = next;
	applySettings();
}

/** ファイルから読み込んだ設定に置き換える */
export function replaceSettings(next: Record<string, unknown>) {
	stored = next;
	applySettings();
}

export const DEFAULT_UI_FONT = '"Segoe UI", "Yu Gothic UI", "Meiryo UI", system-ui, sans-serif';
export const DEFAULT_MONO_FONT = 'Consolas, "Courier New", monospace';

/** フォント名を先頭に置き、見つからないときのために既定のフォントを続ける。CSS を壊す記号は取り除く */
export function fontFamily(name: string, fallback: string) {
	const safe = name.replace(/["'\;{}<>]/g, '').trim();
	return safe ? `"${safe}", ${fallback}` : fallback;
}

/** いま表示しているテーマ。「OS に合わせる」なら OS の設定から決める */
export function effectiveTheme(): 'light' | 'dark' {
	const t = setting<string>('theme');
	if (t === 'light' || t === 'dark') return t;
	return matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}

/** ライトとダークを入れ替えて保存する */
export async function toggleTheme() {
	await saveSettings({ ...allSettings(), theme: effectiveTheme() === 'dark' ? 'light' : 'dark' });
}

function applySettings() {
	const t = setting<string>('theme');
	if (t === 'light' || t === 'dark') document.documentElement.dataset.theme = t;
	else delete document.documentElement.dataset.theme;
	document.documentElement.dataset.effectiveTheme = effectiveTheme();
	applyColumns();
	const root = document.documentElement.style;
	root.setProperty('--ui-font', fontFamily(setting<string>('font.ui'), DEFAULT_UI_FONT));
	root.setProperty('--mono', fontFamily(setting<string>('font.mono'), DEFAULT_MONO_FONT));
	document.documentElement.dataset.labels = setting<string>('labels.position');
}

/** グラフの線と札の色(FR-AP-03) */
const PALETTES: Record<string, string[]> = {
	default: ['#7464f0', '#3fa9f5', '#f08a5d', '#2bb673', '#e5536b', '#b27cf8', '#e0b030', '#14b8a6'],
	vivid: ['#5b45ff', '#0094ff', '#ff6a1a', '#00b050', '#ff2d55', '#a83cff', '#f2b200', '#00bfae'],
	muted: ['#8a82c9', '#7aa6c6', '#c69b7d', '#7cab8c', '#c4808c', '#a58dc4', '#bfa763', '#6ea7a0'],
};
export function graphColor(n: number): string {
	const p = PALETTES[setting<string>('graph.palette')] ?? PALETTES.default;
	return p[n % p.length];
}

/** キーの組み合わせの名前。「Ctrl+Shift+F」の形。修飾キーだけのときは空 */
export function keyName(ev: KeyboardEvent): string {
	if (['Control', 'Shift', 'Alt', 'Meta'].includes(ev.key)) return '';
	const key = ev.key === ' ' ? 'Space' : ev.key.length === 1 ? ev.key.toUpperCase() : ev.key;
	return [ev.ctrlKey && 'Ctrl', ev.altKey && 'Alt', ev.shiftKey && 'Shift', key].filter(Boolean).join('+');
}

/** 押したキーが、設定のショートカットキー(FR-AP-05)か */
export function isShortcut(ev: KeyboardEvent, settingKey: string): boolean {
	const want = setting<string>(settingKey);
	return !!want && keyName(ev) === want;
}

export type ColumnId = 'date' | 'author' | 'commit';
export const COLUMN_IDS: ColumnId[] = ['date', 'author', 'commit'];

/** 列の並び(FR-HS-09)。表示しない列は並びから外し、その列のセルを隠す */
export function applyColumns(widths?: Partial<Record<ColumnId, number>>) {
	const root = document.documentElement;
	const parts = ['var(--graph-w)', 'minmax(200px, 1fr)'];
	for (const c of COLUMN_IDS) {
		const shown = setting<boolean>(`columns.${c}`);
		root.toggleAttribute(`data-hide-${c}`, !shown);
		if (shown) parts.push(`${widths?.[c] ?? setting<number>(`columns.${c}.width`)}px`);
	}
	root.style.setProperty('--cols', parts.join(' '));
}

/** 設定を1つだけ変えて保存する */
export async function saveSetting(key: string, value: SettingValue) {
	await saveSettings({ ...allSettings(), [key]: value });
}

// ---------- リポジトリの設定(FR-CF-03〜05、FR-HS-10、11、FR-RM-07) ----------

/** メッセージの中の Issue 番号を URL に変える規則。`url` の $1 などは `pattern` のグループで置き換える */
export interface IssueLink { pattern: string; url: string }

/** プルリクエストを作る画面を開くサービス(FR-CF-04)。custom の `url` は {source} と {target} を置き換える URL の型 */
export type PrService = 'none' | 'github' | 'gitlab' | 'bitbucket' | 'custom';
export interface PullRequestSetting { service: PrService; url: string; target: string }

export interface RepoSettings {
	pullRequest: PullRequestSetting;
	firstParent: boolean;
	reflog: boolean;
	/** 履歴に出さないリモート */
	hiddenRemotes: string[];
	issueLinks: IssueLink[];
}

/** リポジトリの設定。設定のファイルの `repositories` に、リポジトリのキーごとに置く。形の違う値は既定値にする */
export function repoSettings(root: string): RepoSettings {
	const all = stored.repositories;
	return toRepoSettings(all && typeof all === 'object' ? (all as Record<string, unknown>)[root] : null);
}

/** JSON の値をリポジトリの設定として読む。形の違う値は既定値にする */
export function toRepoSettings(v: unknown): RepoSettings {
	const r = (v && typeof v === 'object' ? v : null) as Partial<RepoSettings> | null;
	const list = <T>(v: unknown, ok: (x: unknown) => x is T): T[] => Array.isArray(v) ? v.filter(ok) : [];
	const pr = (r?.pullRequest && typeof r.pullRequest === 'object' ? r.pullRequest : {}) as Partial<PullRequestSetting>;
	const str = (x: unknown) => typeof x === 'string' ? x : '';
	return {
		pullRequest: {
			service: (['github', 'gitlab', 'bitbucket', 'custom'] as const).find(s => s === pr.service) ?? 'none',
			url: str(pr.url),
			target: str(pr.target),
		},
		firstParent: r?.firstParent === true,
		reflog: r?.reflog === true,
		hiddenRemotes: list(r?.hiddenRemotes, (x): x is string => typeof x === 'string'),
		issueLinks: list(r?.issueLinks, (x): x is IssueLink => !!x && typeof (x as IssueLink).pattern === 'string' && typeof (x as IssueLink).url === 'string'),
	};
}

export async function saveRepoSettings(root: string, rs: RepoSettings) {
	const all = { ...(stored.repositories && typeof stored.repositories === 'object' ? stored.repositories as Record<string, unknown> : {}) };
	const empty = rs.pullRequest.service === 'none' && !rs.firstParent && !rs.reflog && !rs.hiddenRemotes.length && !rs.issueLinks.length;
	if (empty) delete all[root]; else all[root] = rs;
	const next: Record<string, unknown> = { ...stored, repositories: all };
	if (!Object.keys(all).length) delete next.repositories;
	await invoke('write_settings', { settings: next });
	stored = next;
}

/** リモートの URL(https、ssh、scp の形)から、ブラウザで開くリポジトリの URL を作る。作れなければ空 */
export function webUrlOf(remoteUrl: string): string {
	const u = remoteUrl.trim().replace(/\.git$/, '').replace(/\/+$/, '');
	const scp = /^(?:[^@/]+@)?([^:/]+):(?!\/)(.+)$/.exec(u);
	if (scp && scp[1].length > 1 && !/^[a-z]+:\/\//i.test(u)) return `https://${scp[1]}/${scp[2]}`;
	const m = /^(?:https?|ssh|git):\/\/(?:[^@/]+@)?([^/:]+)(?::\d+)?\/(.+)$/i.exec(u);
	return m ? `https://${m[1]}/${m[2]}` : '';
}

/** URL のホストから、プルリクエストのサービスを推し量る */
export function guessService(webUrl: string): PrService {
	const host = /^https?:\/\/([^/]+)/.exec(webUrl)?.[1]?.toLowerCase() ?? '';
	return host === 'github.com' ? 'github' : host === 'gitlab.com' ? 'gitlab' : host === 'bitbucket.org' ? 'bitbucket' : 'none';
}

/**
 * プルリクエストを作る画面の URL。GitHub は作成先(target)も入れる。GitLab と Bitbucket は作成元だけを渡し、作成先はサービスの既定に任せる
 * (公式の文書で確かめられたのが作成元の指定だけのため)
 */
export function pullRequestUrl(pr: PullRequestSetting, source: string, target: string): string | null {
	const enc = (s: string) => encodeURIComponent(s).replace(/%2F/g, '/');
	const base = pr.url.trim().replace(/\/+$/, '');
	if (!base) return null;
	switch (pr.service) {
		case 'github': return `${base}/compare/${enc(target)}...${enc(source)}?quick_pull=1`;
		case 'gitlab': return `${base}/-/merge_requests/new?merge_request%5Bsource_branch%5D=${encodeURIComponent(source)}`;
		case 'bitbucket': return `${base}/pull-requests/new?source=${encodeURIComponent(source)}`;
		case 'custom': return base.replace(/\{source\}/g, encodeURIComponent(source)).replace(/\{target\}/g, encodeURIComponent(target));
		default: return null;
	}
}

/** メッセージを、Issue へのリンクを含む部品の並びにする。規則の正規表現が正しくなければ、その規則は使わない */
export function linkify(text: string, links: IssueLink[]): (string | { text: string; url: string })[] {
	const rules = links.flatMap(l => { try { return l.pattern ? [{ re: new RegExp(l.pattern, 'g'), url: l.url }] : []; } catch { return []; } });
	let parts: (string | { text: string; url: string })[] = [text];
	for (const { re, url } of rules) {
		parts = parts.flatMap(p => {
			if (typeof p !== 'string') return [p];
			const out: (string | { text: string; url: string })[] = [];
			let last = 0;
			for (const m of p.matchAll(re)) {
				if (!m[0]) continue;
				out.push(p.slice(last, m.index));
				out.push({ text: m[0], url: url.replace(/\$(\d)/g, (_, n) => m[Number(n)] ?? '') });
				last = m.index! + m[0].length;
			}
			out.push(p.slice(last));
			return out.filter(x => x !== '');
		});
	}
	return parts;
}

// ここより上の定義をすべて使うので、読み込みの最後に当てる。
// 「OS に合わせる」のとき、OS のテーマが変わったらボタンの絵も合わせる
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', applySettings);
applySettings();
