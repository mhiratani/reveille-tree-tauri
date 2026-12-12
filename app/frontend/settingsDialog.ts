// 設定の画面。「Git の設定」と「アプリの設定」をタブで切り替える。
// Git の設定は全体(--global)とこのリポジトリ(--local)を切り替えて、Git の設定ファイルに書く。アプリの設定は settings.json に書く
import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import type { ConfigChange } from '../../bindings/ConfigChange';
import type { ConfigScope } from '../../bindings/ConfigScope';
import type { DiffTool } from '../../bindings/DiffTool';
import type { Refs } from '../../bindings/Refs';
import type { Remote } from '../../bindings/Remote';
import { formDialog } from './menu';
import { APP_SETTINGS, type AppItem, allSettings, DEFAULT_MONO_FONT, DEFAULT_UI_FONT, defaults, fontFamily, guessService, type PrService, type RepoSettings, repoSettings, replaceSettings, saveRepoSettings, saveSettings, type SettingValue, toRepoSettings, keyName, webUrlOf } from './settings';
import { errorText, h, modal, toast } from './ui';

type GitKind = 'text' | 'bool' | 'select' | 'difftool';
interface GitItem { key: string; label: string; hint?: string; kind: GitKind; options?: [string, string][]; placeholder?: string; globalOnly?: boolean }

/** Git の設定の項目。キーは Git の設定の名前(大文字と小文字は区別されない) */
const GIT_SETTINGS: { title: string; items: GitItem[] }[] = [
	{ title: 'ユーザー', items: [
		{ key: 'user.name', label: 'ユーザー名', hint: 'コミットの作成者として記録される名前', kind: 'text', placeholder: '例: 山田 太郎' },
		{ key: 'user.email', label: 'メールアドレス', kind: 'text', placeholder: '例: taro@example.com' },
	] },
	{ title: '差分エディタ', items: [
		{ key: 'diff.guitool', label: '差分エディタ', hint: '差分のダイアログの外向きの矢印で開くツール(diff.guitool)', kind: 'difftool' },
	] },
	{ title: 'フェッチとプッシュ', items: [
		{ key: 'fetch.prune', label: 'フェッチのとき、リモートに無いブランチを消す', hint: 'fetch.prune', kind: 'bool' },
		{ key: 'fetch.pruneTags', label: 'フェッチのとき、リモートに無いタグも消す', hint: 'fetch.pruneTags', kind: 'bool' },
		{ key: 'push.autoSetupRemote', label: '上流の無いブランチをプッシュしたら、上流として設定する', hint: 'push.autoSetupRemote', kind: 'bool' },
	] },
	{ title: '署名', items: [
		{ key: 'commit.gpgSign', label: 'コミットに署名する', hint: 'マージ・リベース・チェリーピックで作るコミットにも署名する(commit.gpgSign)', kind: 'bool' },
		{ key: 'tag.gpgSign', label: '注釈付きタグに署名する', hint: 'tag.gpgSign', kind: 'bool' },
		{ key: 'gpg.format', label: '署名の形式', hint: 'gpg.format', kind: 'select', options: [['openpgp', 'OpenPGP(GnuPG)'], ['ssh', 'SSH の鍵'], ['x509', 'X.509']] },
		{ key: 'user.signingKey', label: '署名に使う鍵', hint: 'user.signingKey。SSH の形式なら公開鍵のファイルのパス', kind: 'text' },
	] },
	{ title: '改行と既定のブランチ', items: [
		{ key: 'core.autocrlf', label: '改行コードの変換', hint: 'core.autocrlf', kind: 'select', options: [['true', 'チェックアウトで CRLF、コミットで LF にする(true)'], ['input', 'コミットで LF にするだけ(input)'], ['false', '変換しない(false)']] },
		{ key: 'init.defaultBranch', label: '新しいリポジトリの最初のブランチ名', hint: 'init.defaultBranch', kind: 'text', placeholder: '例: main', globalOnly: true },
	] },
];

type Scope = ConfigScope;
type ConfigMap = Record<string, string>;

export interface SettingsTarget {
	/** 開いているリポジトリのキーと表示名。無ければ Git の設定は全体だけ */
	repo: string | null;
	repoName: string;
	/** 最初に開く場所 */
	focus?: 'diffTool' | 'repo';
	/** 保存したあと(表示を作り直す) */
	saved(): void;
}

export async function openSettingsDialog(t: SettingsTarget) {
	const box = h('div', 'modal settings-dialog');
	const close = modal(box);

	// ---------- 読み込み ----------
	const stored: Record<Scope, ConfigMap> = { global: {}, local: {} };
	let effective: ConfigMap = {};
	/** 差分ツールの一覧。調べるのに時間がかかるので、画面を出してから後で差し込む */
	let tools: DiffTool[] | null = null;
	const toolSlots: (() => void)[] = [];
	const loadGit = async () => {
		const [g, l, e] = await Promise.all([
			invoke<ConfigMap>('read_git_config', { repo: null, scope: 'global' }),
			t.repo ? invoke<ConfigMap>('read_git_config', { repo: t.repo, scope: 'local' }) : Promise.resolve({}),
			invoke<ConfigMap>('read_git_config', { repo: t.repo, scope: null }),
		]);
		stored.global = g;
		stored.local = l;
		effective = e;
	};
	let remotes: Remote[] = [];
	/** 現在のブランチ。HEAD が切り離されているか、まだコミットが無ければ null */
	let headBranch: string | null = null;
	const loadRemotes = async () => {
		if (!t.repo) return;
		const refs = await invoke<Refs>('list_refs', { repo: t.repo });
		remotes = refs.remotes;
		headBranch = refs.head.kind === 'branch' ? refs.head.name : null;
	};
	try {
		await Promise.all([loadGit(), loadRemotes()]);
	} catch (e) {
		toast(errorText(e), true);
		close();
		return;
	}

	/** 編集中の値。Git の設定は範囲ごとに、空文字は「設定しない(消す)」 */
	const gitEdits: Record<Scope, Map<string, string>> = { global: new Map(), local: new Map() };
	const app: Record<string, SettingValue> = allSettings();
	const lower = (k: string) => k.toLowerCase();
	const gitValue = (scope: Scope, key: string) => gitEdits[scope].get(key) ?? stored[scope][lower(key)] ?? '';

	let mainTab: 'git' | 'app' | 'repo' = t.focus === 'repo' && t.repo ? 'repo' : 'git';
	/** 編集中のリポジトリの設定 */
	let repoEdit: RepoSettings | null = t.repo ? repoSettings(t.repo) : null;
	const repoBefore = JSON.stringify(repoEdit);
	let scope: Scope = t.focus || !t.repo ? 'global' : 'local';
	let appTab = APP_SETTINGS[0].id;

	// ---------- 部品 ----------
	const row = (label: string, hint: string | undefined, control: HTMLElement, cls = '') => {
		const l = h('div', 'sd-label');
		l.append(h('div', '', label));
		if (hint) l.append(h('div', 'sd-hint', hint));
		const c = h('div', 'sd-control');
		c.append(control);
		const r = h('div', 'sd-row' + (cls ? ' ' + cls : ''));
		r.append(l, c);
		return r;
	};
	const select = (value: string, options: [string, string][], onChange: (v: string) => void) => {
		const s = h('select');
		const items = options.slice();
		// 選択肢に無い値(手で書いた値など)も、選んだままにする
		if (!items.some(([v]) => v === value)) items.splice(1, 0, [value, value]);
		for (const [v, l] of items) s.append(new Option(l, v));
		s.value = value;
		s.addEventListener('change', () => onChange(s.value));
		return s;
	};
	const toggle = (checked: boolean, onChange: (v: boolean) => void) => {
		const label = h('label', 'sd-switch');
		const input = h('input');
		input.type = 'checkbox';
		input.checked = checked;
		input.addEventListener('change', () => onChange(input.checked));
		label.append(input, h('span', 'sd-mark'));
		return label;
	};
	const segmented = <T extends string>(items: [T, string, boolean?][], value: T, onChange: (v: T) => void, cls: string) => {
		const wrap = h('div', 'sd-seg ' + cls);
		wrap.setAttribute('role', 'tablist');
		for (const [v, label, disabled] of items) {
			const b = h('button', v === value ? 'active' : '', label);
			b.type = 'button';
			b.setAttribute('role', 'tab');
			b.setAttribute('aria-selected', String(v === value));
			b.disabled = !!disabled;
			b.addEventListener('click', () => onChange(v));
			wrap.append(b);
		}
		return wrap;
	};

	// ---------- Git の設定 ----------
	const gitControl = (item: GitItem): HTMLElement => {
		const value = gitValue(scope, item.key);
		const set = (v: string) => gitEdits[scope].set(item.key, v);
		const unset = '設定しない';
		switch (item.kind) {
			case 'text': {
				const input = h('input');
				input.type = 'text';
				input.spellcheck = false;
				input.value = value;
				input.placeholder = item.placeholder ?? '';
				input.addEventListener('input', () => set(input.value.trim()));
				return input;
			}
			case 'bool':
				return select(value, [['', unset], ['true', 'する'], ['false', 'しない']], set);
			case 'select':
				return select(value, [['', unset], ...item.options!], set);
			case 'difftool': {
				const slot = h('div', 'sd-tool');
				const build = () => {
					const v = gitValue(scope, item.key);
					const ok = (tools ?? []).filter(x => x.available).map(x => [x.name, `${x.name}  ${x.description}`] as [string, string]);
					const ng = (tools ?? []).filter(x => !x.available).map(x => [x.name, `${x.name}(この PC に見つからない)`] as [string, string]);
					const s = select(v, [['', unset], ...ok, ...ng], set);
					slot.replaceChildren(s);
					if (!tools) slot.append(h('div', 'sd-hint', 'この PC にあるツールを調べています…'));
				};
				build();
				toolSlots.push(build);
				return slot;
			}
		}
	};
	const renderGit = (pane: HTMLElement) => {
		const scopes = segmented<Scope>([['global', '全体(この PC のユーザー)'], ['local', t.repo ? `このリポジトリ(${t.repoName})` : 'このリポジトリ(開いていません)', !t.repo]], scope, v => { scope = v; render(); }, 'sd-scope');
		pane.append(scopes, h('p', 'sd-note', scope === 'global'
			? 'すべてのリポジトリに効く設定です。ユーザーのフォルダの .gitconfig に保存します。'
			: 'このリポジトリだけに効く設定です。リポジトリの .git/config に保存し、全体の設定より優先されます。'));
		for (const section of GIT_SETTINGS) {
			const items = section.items.filter(i => !(i.globalOnly && scope === 'local'));
			if (!items.length) continue;
			const card = h('section', 'sd-section');
			card.append(h('h4', '', section.title));
			for (const item of items) {
				const now = effective[lower(item.key)];
				const hint = [item.hint, `いま有効な値: ${now === undefined ? '(Git の既定)' : now || '(空)'}`].filter(Boolean).join(' / ');
				const r = row(item.label, hint, gitControl(item), item.key === 'diff.guitool' ? 'sd-difftool' : '');
				card.append(r);
			}
			pane.append(card);
		}
	};

	// ---------- アプリの設定 ----------
	let fonts: { name: string; label: string; mono: boolean }[] | null = null;
	const fontControl = (item: AppItem & { type: 'font' }) => {
		const fallback = item.mono ? DEFAULT_MONO_FONT : DEFAULT_UI_FONT;
		const wrap = h('div', 'sd-font');
		const preview = h('div', 'sd-font-preview', item.mono ? '4884bb52  main -> origin/main  0O 1lI' : 'ReViTree でコミットの履歴を見る 0123');
		const build = () => {
			const v = String(app[item.key]);
			const options: [string, string][] = [['', item.mono ? '既定(Consolas)' : '既定(Segoe UI / Yu Gothic UI)'],
				...(fonts ?? []).filter(f => !item.mono || f.mono).map(f => [f.name, f.label === f.name ? f.name : `${f.label}(${f.name})`] as [string, string])];
			const s = select(v, options, nv => { app[item.key] = nv; preview.style.fontFamily = fontFamily(nv, fallback); });
			preview.style.fontFamily = fontFamily(v, fallback);
			wrap.replaceChildren(s, preview);
		};
		build();
		if (!fonts) {
			invoke<typeof fonts>('list_fonts').then(list => { fonts = list ?? []; if (wrap.isConnected) build(); }).catch(() => { fonts = []; });
		}
		return wrap;
	};
	const appControl = (item: AppItem): HTMLElement => {
		switch (item.type) {
			case 'boolean': return toggle(app[item.key] === true, v => { app[item.key] = v; });
			case 'select': return select(String(app[item.key]), item.options, v => { app[item.key] = v; });
			case 'number': {
				const input = h('input');
				input.type = 'number';
				input.min = String(item.min);
				input.max = String(item.max);
				input.step = '1';
				input.value = String(app[item.key]);
				input.addEventListener('change', () => {
					const n = Math.floor(Number(input.value));
					// 数でない・範囲の外の値は、入力前の値に戻す
					if (!Number.isFinite(n) || n < item.min || n > item.max) input.value = String(app[item.key]);
					else app[item.key] = n;
				});
				return input;
			}
			case 'font': return fontControl(item);
			case 'shortcut': {
				// 押したキーの組み合わせをそのまま入れる。Ctrl か Alt を含むか、F1〜F12 だけを受け付ける
				const input = h('input', 'sd-key');
				input.type = 'text';
				input.readOnly = true;
				input.value = String(app[item.key]) || '使わない';
				input.addEventListener('keydown', ev => {
					if (ev.key === 'Escape' || ev.key === 'Tab') return;
					ev.preventDefault();
					ev.stopPropagation();
					if (ev.key === 'Backspace' || ev.key === 'Delete') { app[item.key] = ''; input.value = '使わない'; return; }
					const name = keyName(ev);
					if (!name || !(ev.ctrlKey || ev.altKey || /^F\d{1,2}$/.test(ev.key))) return;
					app[item.key] = name;
					input.value = name;
				});
				return input;
			}
		}
	};
	const renderApp = (pane: HTMLElement) => {
		pane.append(segmented(APP_SETTINGS.map(s => [s.id, s.title] as [string, string]), appTab, v => { appTab = v; render(); }, 'sd-subtabs'));
		const section = APP_SETTINGS.find(s => s.id === appTab)!;
		const card = h('section', 'sd-section');
		for (const item of section.items) card.append(row(item.label, item.hint, appControl(item), 'sd-' + item.type));
		pane.append(card);
	};

	// ---------- リポジトリの設定 ----------
	const smallButton = (label: string, run: () => void, cls = '') => {
		const b = h('button', 'sd-small' + (cls ? ' ' + cls : ''), label);
		b.type = 'button';
		b.addEventListener('click', run);
		return b;
	};
	/** リモートの操作はその場で Git に行い、終わったら一覧と履歴を読み直す */
	const remoteOp = (spec: Parameters<typeof formDialog>[0]) => formDialog({
		...spec,
		run: async v => {
			await spec.run(v);
			await loadRemotes();
			render();
			t.saved();
		},
	});
	/** GitHub にリポジトリを作り、リモートに足して、現在のブランチを push する(FR-RM-09)。ログインは Git Credential Manager に任せる */
	const githubButton = () => {
		const repo = t.repo!;
		const ssh = repo.startsWith('ssh://');
		const b = smallButton('＋ GitHub に作って追加', () => remoteOp({
			title: 'GitHub に作って追加',
			message: 'ログインしている GitHub のアカウントに空のリポジトリを作り、リモートに足します。ログインしていなければ、Git のログインの画面が開きます。',
			okLabel: '作って追加する',
			fields: [
				{ kind: 'text', key: 'repoName', label: 'GitHub のリポジトリ名', value: repo.replace(/[\\/]+$/, '').split(/[\\/]/).pop() ?? '', required: true },
				{ kind: 'text', key: 'description', label: '説明(省略できます)' },
				{ kind: 'check', key: 'private', label: '非公開にする', value: true },
				{ kind: 'text', key: 'remote', label: 'リモートの名前', value: remotes.some(r => r.name === 'origin') ? 'github' : 'origin', required: true },
				headBranch
					? { kind: 'check', key: 'push', label: `${headBranch} を push して、上流ブランチにする`, value: true }
					: { kind: 'note', text: '現在のブランチが無いので、push はしません。' },
			],
			run: async v => {
				const remote = String(v.remote).trim();
				if (remotes.some(r => r.name === remote)) throw new Error(`リモート ${remote} はもうあります`);
				const created = await invoke<{ fullName: string; cloneUrl: string; htmlUrl: string }>('github_create_repo', { name: v.repoName, description: v.description ?? '', private: !!v.private });
				// GitHub に作れたあとの失敗は、もう一度押すと作り直しになるので、ダイアログを閉じて通知で知らせる
				try {
					await invoke('add_remote', { repo, name: remote, fetchUrl: created.cloneUrl, pushUrl: null, fetchNow: false });
				} catch (e) {
					toast(`GitHub に ${created.fullName} を作りましたが、リモートに足せませんでした: ${errorText(e)}`, true);
					return;
				}
				if (!headBranch || !v.push) {
					toast(`GitHub に ${created.fullName} を作り、リモート ${remote} に足しました`);
					return;
				}
				try {
					await invoke('push_branch', { repo, args: { name: headBranch, remotes: [remote], setUpstream: true, force: 'none' } });
					toast(`GitHub に ${created.fullName} を作り、${headBranch} を push しました`);
				} catch (e) {
					toast(`GitHub に ${created.fullName} を作り、リモート ${remote} に足しましたが、push できませんでした: ${errorText(e)}`, true);
				}
			},
		}));
		if (ssh) { b.disabled = true; b.title = 'SSH 先のリポジトリでは使えません'; }
		return b;
	};
	const remoteRow = (r: Remote) => {
		const rs = repoEdit!;
		const l = h('div', 'sd-label');
		l.append(h('div', 'sd-remote-name', r.name), h('div', 'sd-hint', `フェッチ: ${r.fetchUrl}`));
		if (r.pushUrl) l.append(h('div', 'sd-hint', `プッシュ: ${r.pushUrl}`));
		const shown = toggle(!rs.hiddenRemotes.includes(r.name), v => { rs.hiddenRemotes = v ? rs.hiddenRemotes.filter(x => x !== r.name) : [...rs.hiddenRemotes, r.name]; });
		shown.title = '履歴にこのリモートのブランチを出す';
		const buttons = h('div', 'sd-remote-actions');
		buttons.append(
			shown,
			smallButton('フェッチ', () => remoteOp({
				title: 'リモートからフェッチ', message: `${r.name} からフェッチします。`, okLabel: 'フェッチする',
				fields: [{ kind: 'check', key: 'prune', label: 'リモートに無いブランチを消す(--prune)' }, { kind: 'check', key: 'pruneTags', label: 'リモートに無いタグも消す(--prune-tags)' }],
				run: v => invoke('fetch', { repo: t.repo, remote: r.name, prune: v.prune, pruneTags: v.pruneTags }),
			})),
			smallButton('編集', () => remoteOp({
				title: 'リモートを編集', okLabel: '変更する',
				fields: [
					{ kind: 'text', key: 'name', label: '名前', value: r.name, required: true },
					{ kind: 'text', key: 'fetchUrl', label: 'フェッチ用の URL', value: r.fetchUrl, required: true },
					{ kind: 'text', key: 'pushUrl', label: 'プッシュ用の URL(空ならフェッチ用と同じ)', value: r.pushUrl ?? '' },
				],
				run: async v => {
					await invoke('edit_remote', { repo: t.repo, old: r.name, new: v.name, fetchUrl: v.fetchUrl, pushUrl: (v.pushUrl as string) || null });
					if (v.name !== r.name && rs.hiddenRemotes.includes(r.name)) rs.hiddenRemotes = rs.hiddenRemotes.map(x => x === r.name ? v.name as string : x);
				},
			})),
			smallButton('プルーン', () => remoteOp({
				title: 'リモート追跡ブランチを整理', message: `${r.name} にもう無いリモート追跡ブランチを消します。`, okLabel: 'プルーンする',
				run: () => invoke('prune_remote', { repo: t.repo, name: r.name }),
			})),
			smallButton('削除', () => remoteOp({
				title: 'リモートを削除', message: `リモート ${r.name} を削除します。リモート追跡ブランチも消えます。`, okLabel: '削除する', danger: true,
				run: async () => {
					await invoke('remove_remote', { repo: t.repo, name: r.name });
					rs.hiddenRemotes = rs.hiddenRemotes.filter(x => x !== r.name);
				},
			}), 'danger-text'),
		);
		const row = h('div', 'sd-row sd-remote');
		row.append(l, buttons);
		return row;
	};
	const textBox = (value: string, placeholder: string, onInput: (v: string) => void) => {
		const input = h('input');
		input.type = 'text';
		input.spellcheck = false;
		input.value = value;
		input.placeholder = placeholder;
		input.addEventListener('input', () => onInput(input.value.trim()));
		return input;
	};
	/** プルリクエスト(FR-CF-04)。サービスを選ぶと、リモートの URL からリポジトリの URL を入れる */
	const prSection = (rs: RepoSettings) => {
		const pr = rs.pullRequest;
		const card = h('section', 'sd-section');
		card.append(h('h4', '', 'プルリクエスト'));
		card.append(row('サービス', 'ブランチの右クリックの「プルリクエストを作る」で開く画面', select(pr.service, [
			['none', '使わない'], ['github', 'GitHub'], ['gitlab', 'GitLab'], ['bitbucket', 'Bitbucket'], ['custom', 'URL の型を自分で書く'],
		], v => {
			pr.service = v as PrService;
			if (pr.service !== 'none' && pr.service !== 'custom' && !pr.url) pr.url = remotes.map(r => webUrlOf(r.fetchUrl)).find(Boolean) ?? '';
			render();
		})));
		if (pr.service === 'none') {
			// リモートの URL からサービスが分かれば、選べることを知らせる
			const guess = remotes.map(r => webUrlOf(r.fetchUrl)).find(u => guessService(u) !== 'none');
			if (guess) card.append(h('div', 'sd-row sd-hint', `リモートは ${guess} です。サービスを選ぶと、ブランチからプルリクエストを作る画面を開けます。`));
			return card;
		}
		const custom = pr.service === 'custom';
		card.append(row(custom ? 'URL の型' : 'リポジトリの URL',
			custom ? '{source} を作成元のブランチ、{target} を作成先のブランチに置き換えて開く' : 'ブラウザで開くリポジトリのトップの URL',
			textBox(pr.url, custom ? '例: https://example.com/repo/compare?from={source}&to={target}' : '例: https://github.com/owner/repo', v => { pr.url = v; })));
		if (pr.service === 'github' || custom) {
			card.append(row('作成先のブランチ', '空なら、作るときに現在のブランチを作成先にする', textBox(pr.target, '例: main', v => { pr.target = v; })));
		} else {
			card.append(h('div', 'sd-row sd-hint', '作成先のブランチは、開いた画面でサービスの既定から選び直せます。'));
		}
		return card;
	};
	const renderRepo = (pane: HTMLElement) => {
		const rs = repoEdit!;
		pane.append(h('p', 'sd-note', `${t.repoName} だけに効く、ReViTree が覚える設定です。リモートの操作はボタンを押したときに実行します。`));

		const rcard = h('section', 'sd-section');
		rcard.append(h('h4', '', 'リモート'));
		if (!remotes.length) rcard.append(h('div', 'sd-row sd-hint', 'リモートはありません'));
		for (const r of remotes) rcard.append(remoteRow(r));
		const add = smallButton('＋ リモートを追加', () => remoteOp({
			title: 'リモートを追加', okLabel: '追加する',
			fields: [
				{ kind: 'text', key: 'name', label: '名前', value: remotes.length ? '' : 'origin', required: true },
				{ kind: 'text', key: 'fetchUrl', label: 'フェッチ用の URL', required: true, placeholder: '例: https://github.com/owner/repo.git' },
				{ kind: 'text', key: 'pushUrl', label: 'プッシュ用の URL(空ならフェッチ用と同じ)' },
				{ kind: 'check', key: 'fetchNow', label: '追加したらフェッチする', value: true },
			],
			run: v => invoke('add_remote', { repo: t.repo, name: v.name, fetchUrl: v.fetchUrl, pushUrl: (v.pushUrl as string) || null, fetchNow: v.fetchNow }),
		}));
		const addRow = h('div', 'sd-row sd-add');
		addRow.append(add, githubButton());
		rcard.append(addRow);
		pane.append(rcard);

		pane.append(prSection(rs));

		const hcard = h('section', 'sd-section');
		hcard.append(h('h4', '', '履歴'));
		hcard.append(row('最初の親だけをたどって表示する', 'マージで取り込んだ側のコミットを出さない(--first-parent)', toggle(rs.firstParent, v => { rs.firstParent = v; }), 'sd-boolean'));
		hcard.append(row('reflog にだけ残っているコミットも表示する', '消したブランチや書き換える前のコミットも出す(--reflog)', toggle(rs.reflog, v => { rs.reflog = v; }), 'sd-boolean'));
		pane.append(hcard);

		const icard = h('section', 'sd-section');
		icard.append(h('h4', '', 'Issue へのリンク'));
		icard.append(h('div', 'sd-hint sd-pad', 'コミットのメッセージで正規表現に合った部分を、URL へのリンクにします。URL の $1 は1つめの ( ) に合った文字に置き換えます。例: #(\\d+) → https://github.com/owner/repo/issues/$1'));
		rs.issueLinks.forEach((link, i) => {
			const r = h('div', 'sd-row sd-link');
			const pat = h('input');
			pat.type = 'text';
			pat.placeholder = '正規表現(例: #(\\d+))';
			pat.value = link.pattern;
			pat.spellcheck = false;
			const check = () => { try { new RegExp(pat.value); pat.classList.remove('bad'); } catch { pat.classList.add('bad'); } };
			pat.addEventListener('input', () => { link.pattern = pat.value; check(); });
			check();
			const url = h('input');
			url.type = 'text';
			url.placeholder = 'URL(例: https://…/issues/$1)';
			url.value = link.url;
			url.spellcheck = false;
			url.addEventListener('input', () => { link.url = url.value; });
			r.append(pat, h('span', 'sd-arrow', '→'), url, smallButton('✕', () => { rs.issueLinks.splice(i, 1); render(); }, 'danger-text'));
			icard.append(r);
		});
		const addLink = h('div', 'sd-row sd-add');
		addLink.append(smallButton('＋ 規則を追加', () => { rs.issueLinks.push({ pattern: '', url: '' }); render(); }));
		icard.append(addLink);
		pane.append(icard);
	};

	// ---------- 枠 ----------
	const body = h('div', 'sd-body');
	const err = h('div', 'err sd-err');
	const head = h('header', 'sd-head');
	const foot = h('footer', 'sd-foot');
	const render = () => {
		toolSlots.length = 0;
		head.replaceChildren(h('h3', '', '設定'), segmented<'git' | 'app' | 'repo'>([['git', 'Git の設定'], ['app', 'アプリの設定'], ['repo', 'リポジトリの設定', !t.repo]], mainTab, v => { mainTab = v; render(); }, 'sd-main'));
		const keepScroll = body.scrollTop;
		body.replaceChildren();
		if (mainTab === 'git') renderGit(body); else if (mainTab === 'app') renderApp(body); else renderRepo(body);
		body.scrollTop = keepScroll;
		const button = (label: string, title: string, run: () => void) => {
			const b = h('button', '', label);
			b.type = 'button';
			b.title = title;
			b.addEventListener('click', run);
			return b;
		};
		const left: HTMLElement[] = mainTab === 'app' ? [
			button('すべて既定に戻す', 'アプリの設定をすべて既定の値にする(保存するまで反映しない)', () => { Object.assign(app, defaults()); render(); }),
			button('書き出す', '保存してあるアプリの設定を JSON ファイルに書き出す', exportSettings),
			button('読み込む', 'JSON ファイルの内容でアプリの設定を置き換える', importSettings),
			button('ファイルを開く', 'アプリの設定のファイル(settings.json)を既定のエディタで開く', () => { invoke('open_settings_file').catch(e => toast(String(e), true)); }),
		] : mainTab === 'repo' ? [
			button('書き出す', 'このリポジトリの設定を JSON ファイルに書き出す(保存していない変更も含む)', exportRepo),
			button('読み込む', 'JSON ファイルの内容でこのリポジトリの設定を置き換える(保存するまで反映しない)', importRepo),
		] : [];
		const cancel = button('キャンセル', '', close);
		const ok = h('button', 'primary', '保存');
		ok.addEventListener('click', () => saveAll(ok));
		foot.replaceChildren(...left, h('span', 'spacer'), cancel, ok);
	};

	const exportSettings = async () => {
		const path = await save({ title: 'アプリの設定の書き出し先', defaultPath: 'revitree-settings.json', filters: [{ name: 'JSON', extensions: ['json'] }] });
		if (!path) return;
		try {
			await invoke('export_settings', { path });
			toast(`${path} に書き出しました`);
		} catch (e) {
			err.textContent = String(e);
		}
	};
	const importSettings = async () => {
		const path = await open({ title: '読み込むアプリの設定', filters: [{ name: 'JSON', extensions: ['json'] }] });
		if (typeof path !== 'string') return;
		try {
			replaceSettings(await invoke<Record<string, unknown>>('import_settings', { path }));
			Object.assign(app, allSettings());
			render();
			t.saved();
			toast('アプリの設定を読み込みました');
		} catch (e) {
			err.textContent = String(e);
		}
	};

	const exportRepo = async () => {
		const path = await save({ title: 'リポジトリの設定の書き出し先', defaultPath: `${t.repoName || 'repository'}-revitree.json`, filters: [{ name: 'JSON', extensions: ['json'] }] });
		if (!path) return;
		try {
			await invoke('write_json_file', { path, value: repoEdit });
			toast(`${path} に書き出しました`);
		} catch (e) {
			err.textContent = String(e);
		}
	};
	const importRepo = async () => {
		const path = await open({ title: '読み込むリポジトリの設定', filters: [{ name: 'JSON', extensions: ['json'] }] });
		if (typeof path !== 'string') return;
		try {
			repoEdit = toRepoSettings(await invoke<Record<string, unknown>>('read_json_file', { path }));
			render();
			toast('読み込みました。「保存」で反映します');
		} catch (e) {
			err.textContent = String(e);
		}
	};

	const saveAll = async (ok: HTMLButtonElement) => {
		ok.disabled = true;
		err.textContent = '';
		try {
			for (const sc of ['global', 'local'] as Scope[]) {
				const changes: ConfigChange[] = [];
				for (const [key, v] of gitEdits[sc]) {
					if (v === (stored[sc][lower(key)] ?? '')) continue;
					changes.push({ key, value: v === '' ? null : v });
				}
				if (changes.length) await invoke('write_git_config', { repo: sc === 'local' ? t.repo : null, scope: sc, changes });
			}
			await saveSettings(app);
			if (t.repo && repoEdit && JSON.stringify(repoEdit) !== repoBefore) {
				repoEdit.issueLinks = repoEdit.issueLinks.filter(l => l.pattern.trim());
				await saveRepoSettings(t.repo, repoEdit);
			}
			close();
			t.saved();
			toast('設定を保存しました');
		} catch (e) {
			ok.disabled = false;
			err.textContent = errorText(e);
		}
	};

	box.append(head, body, err, foot);
	render();
	invoke<DiffTool[]>('list_diff_tools').then(x => { tools = x; }).catch(() => { tools = []; }).finally(() => {
		for (const build of toolSlots) build();
	});
	if (t.focus === 'diffTool') {
		const target = body.querySelector<HTMLElement>('.sd-difftool');
		target?.classList.add('sd-focus');
		target?.scrollIntoView({ block: 'center' });
		target?.querySelector('select')?.focus();
	}
}
