// 右クリックから行う Git の操作(要求仕様書 §4)。指定はダイアログで選び、終わったら履歴を読み直す
import { invoke } from '@tauri-apps/api/core';
import { save } from '@tauri-apps/plugin-dialog';
import type { Commit } from '../../bindings/Commit';
import type { GitError } from '../../bindings/GitError';
import type { Refs } from '../../bindings/Refs';
import type { Stash } from '../../bindings/Stash';
import type { TagDetails } from '../../bindings/TagDetails';
import { type Field, formDialog, type MenuItem, showMenu, type Values } from './menu';
import { pullRequestUrl, repoSettings, setting } from './settings';
import { errorText, formatTime, h, modal, toast } from './ui';

export interface ActionHost {
	repo(): string | null;
	refs(): Refs | null;
	reload(): void;
}

let host: ActionHost;
export function setupActions(h0: ActionHost) { host = h0; }

const short = (hash: string) => hash.slice(0, 8);
/** SSH 先のリポジトリか。保存先がこの PC になるアーカイブは書き出せない */
const remoteRepo = () => !!host.repo()?.startsWith('ssh://');

/** 現在のブランチの名前。HEAD が切り離されていれば「HEAD」 */
function current(): string {
	const head = host.refs()?.head;
	return head && head.kind !== 'detached' ? head.name : 'HEAD';
}

const remotes = () => host.refs()?.remotes.map(r => r.name) ?? [];
const remoteOptions = (): [string, string][] => remotes().map(r => [r, r]);

/** Git の操作を呼ぶ。競合で止まったら、失敗ではなく案内として伝えて読み直す */
async function git(cmd: string, args: Record<string, unknown>, done: string) {
	try {
		await invoke(cmd, { repo: host.repo(), ...args });
	} catch (e) {
		if ((e as GitError)?.kind === 'conflict') {
			toast('競合したため途中で止まりました。競合を解決してからコミットしてください。', true);
			host.reload();
			return;
		}
		throw e;
	}
	toast(done);
	host.reload();
}

/** 指定の要らない操作。確認してから実行する */
function confirmRun(title: string, message: string, okLabel: string, run: () => Promise<void>, danger = false) {
	formDialog({ title, message, okLabel, danger, run: async () => run() });
}

async function copy(text: string, what: string) {
	try {
		await navigator.clipboard.writeText(text);
		toast(`${what}をコピーしました`);
	} catch (e) {
		toast(`コピーできませんでした: ${e}`, true);
	}
}

// ---------- 共通のダイアログ ----------

const mergeFields = (): Field[] => [
	{ kind: 'check', key: 'noFastForward', label: '早送りしない(必ずマージコミットを作る)', value: setting<boolean>('dialog.merge.noFastForward') },
	{ kind: 'check', key: 'squash', label: 'スカッシュする(1つのコミットにまとめる)' },
	{ kind: 'select', key: 'squashMessage', label: 'スカッシュしたときのメッセージ', options: [['default', '「Merge branch …」'], ['gitSquashMsg', '取り込んだコミットのメッセージの一覧']], value: setting<string>('dialog.squashMessage') },
];

function mergeDialog(target: string, label: string) {
	formDialog({
		title: '現在のブランチにマージ',
		message: `${label} を ${current()} にマージします。`,
		fields: [...mergeFields(), { kind: 'check', key: 'noCommit', label: 'コミットしない(変更を取り込むだけにする)' }],
		okLabel: 'マージする',
		run: v => git('merge', { args: { target, noFastForward: v.noFastForward, squash: v.squash, noCommit: v.noCommit, squashMessage: v.squashMessage, sign: false } }, `${label} をマージしました`),
	});
}

function rebaseDialog(onto: string, label: string) {
	formDialog({
		title: 'リベース',
		message: `${current()} を ${label} の上にリベースします。`,
		fields: [
			{ kind: 'check', key: 'interactive', label: '対話的に行う(ターミナルで git rebase -i を開く)' },
			{ kind: 'check', key: 'ignoreDate', label: '作成日時をリベースした日時にする(対話的に行うときは使わない)' },
		],
		okLabel: 'リベースする',
		run: v => v.interactive
			? invoke('open_terminal', { repo: host.repo(), rebase: onto }).then(() => toast('ターミナルで対話的リベースを始めました'))
			: git('rebase', { onto, ignoreDate: v.ignoreDate, sign: false }, `${label} の上にリベースしました`),
	});
}

function createBranchDialog(at: string, label: string) {
	formDialog({
		title: 'ブランチを作る',
		message: `${label} に新しいブランチを作ります。`,
		fields: [
			{ kind: 'text', key: 'name', label: 'ブランチ名', required: true },
			{ kind: 'check', key: 'checkout', label: '作ったあとチェックアウトする', value: setting<boolean>('dialog.createBranch.checkout') },
			{ kind: 'check', key: 'force', label: '同じ名前のブランチがあれば置き換える' },
		],
		okLabel: 'ブランチを作る',
		run: async v => {
			const name = v.name as string;
			// 同じ名前があれば、置き換えてよいと選んだときだけ置き換える
			const exists = host.refs()?.branches.some(b => b.name === name);
			if (exists && !v.force) throw new Error(`ブランチ ${name} はもうあります。置き換えるなら「同じ名前のブランチがあれば置き換える」を選んでください。`);
			await git('create_branch', { args: { name, at, checkout: v.checkout, force: !!exists } }, `ブランチ ${name} を作りました`);
		},
	});
}

function addTagDialog(at: string, label: string) {
	formDialog({
		title: 'タグを付ける',
		message: `${label} にタグを付けます。`,
		fields: [
			{ kind: 'text', key: 'name', label: 'タグ名', required: true },
			{ kind: 'select', key: 'type', label: '種類', options: [['annotated', '注釈付き(作成者・日時・メッセージを残す)'], ['light', '軽量(名前だけ)']], value: setting<string>('dialog.addTag.type') },
			{ kind: 'text', key: 'message', label: 'メッセージ(注釈付きのとき)', multiline: true },
			...(remotes().length ? [{ kind: 'checks', key: 'pushTo', label: '付けたあとプッシュするリモート', options: remoteOptions() } as Field] : []),
			{ kind: 'check', key: 'force', label: '同じ名前のタグがあれば置き換える' },
		],
		okLabel: 'タグを付ける',
		run: async v => {
			const name = v.name as string;
			const exists = host.refs()?.tags.some(t => t.name === name);
			if (exists && !v.force) throw new Error(`タグ ${name} はもうあります。置き換えるなら「同じ名前のタグがあれば置き換える」を選んでください。`);
			const annotated = v.type === 'annotated';
			await git('add_tag', { args: { name, at, annotated, message: annotated ? (v.message as string) || name : '', force: !!exists, pushTo: v.pushTo ?? [], sign: false } }, `タグ ${name} を付けました`);
		},
	});
}

function archiveDialog(target: string, label: string) {
	formDialog({
		title: 'アーカイブに書き出す',
		message: `${label} の内容をアーカイブに書き出します。`,
		fields: [{ kind: 'select', key: 'format', label: '形式', options: [['zip', 'zip'], ['tar', 'tar']], value: 'zip' }],
		okLabel: '保存先を選ぶ',
		run: async v => {
			const fmt = v.format as string;
			const output = await save({ title: 'アーカイブの保存先', defaultPath: `${label.replace(/[\\/:*?"<>|]/g, '_')}.${fmt}`, filters: [{ name: fmt, extensions: [fmt] }] });
			if (!output) throw new Error('保存先が選ばれていません');
			await invoke('archive', { repo: host.repo(), target, format: fmt, output });
			toast(`${output} に書き出しました`);
		},
	});
}

// ---------- コミット ----------

export function commitMenu(ev: MouseEvent, c: Commit) {
	const label = short(c.hash);
	const merge = c.parents.length > 1;
	const parentField = (): Field[] => merge ? [{ kind: 'select', key: 'mainline', label: 'マージコミットのどの親との差を使うか', options: c.parents.map((p, i) => [String(i + 1), `${i + 1} 番目の親(${short(p)})`]), value: '1' }] : [];
	const mainline = (v: Values) => merge ? Number(v.mainline) : null;
	const items: MenuItem[] = [
		{ label: 'ブランチを作る…', run: () => createBranchDialog(c.hash, label) },
		{ label: 'タグを付ける…', run: () => addTagDialog(c.hash, label) },
		'separator',
		{ label: 'チェックアウト(HEAD を切り離す)…', run: () => confirmRun('コミットをチェックアウト', `${label} をチェックアウトします。HEAD はブランチから切り離されます。`, 'チェックアウトする', () => git('checkout', { target: c.hash }, `${label} をチェックアウトしました`)) },
		{ label: 'チェリーピック…', run: () => formDialog({
			title: 'チェリーピック', message: `${label} を ${current()} に取り込みます。`,
			fields: [...parentField(), { kind: 'check', key: 'recordOrigin', label: 'メッセージに元のコミットを書き添える(-x)', value: setting<boolean>('dialog.cherryPick.recordOrigin') }, { kind: 'check', key: 'noCommit', label: 'コミットしない(変更を取り込むだけにする)' }],
			okLabel: 'チェリーピックする',
			run: v => git('cherry_pick', { args: { hash: c.hash, recordOrigin: v.recordOrigin, noCommit: v.noCommit, mainline: mainline(v), sign: false } }, `${label} をチェリーピックしました`),
		}) },
		{ label: '打ち消すコミットを作る(リバート)…', run: () => formDialog({
			title: 'リバート', message: `${label} の変更を打ち消すコミットを ${current()} に作ります。`,
			fields: parentField(), okLabel: 'リバートする',
			run: v => git('revert', { hash: c.hash, mainline: mainline(v), sign: false }, `${label} をリバートしました`),
		}) },
		{ label: '現在のブランチにマージ…', run: () => mergeDialog(c.hash, label) },
		{ label: '現在のブランチをここにリベース…', run: () => rebaseDialog(c.hash, label) },
		'separator',
		{ label: 'ここまで戻す(リセット)…', danger: true, run: () => formDialog({
			title: 'リセット', message: `${current()} を ${label} まで戻します。`,
			fields: [{ kind: 'select', key: 'mode', label: '戻し方', options: [['soft', 'ソフト(変更はインデックスに残す)'], ['mixed', 'ミックス(変更は作業中のファイルに残す)'], ['hard', 'ハード(変更をすべて捨てる)']], value: setting<string>('dialog.reset.mode') }],
			okLabel: 'リセットする', danger: true,
			run: v => git('reset', { to: c.hash, mode: v.mode }, `${label} までリセットしました`),
		}) },
		{ label: '現在のブランチから取り除く…', danger: true, run: () => confirmRun('コミットを取り除く', `${label} を ${current()} から取り除きます。後ろのコミットは付け直されます。`, '取り除く', () => git('drop_commit', { hash: c.hash, sign: false }, `${label} を取り除きました`), true) },
		'separator',
		{ label: 'ハッシュをコピー', run: () => copy(c.hash, 'ハッシュ') },
		{ label: '件名をコピー', run: () => copy(c.subject, '件名') },
	];
	showMenu(ev, `コミット ${label}`, items);
}

// ---------- ブランチ・リモート追跡ブランチ・タグ ----------

/** 札をダブルクリックしたときのチェックアウト。確かめてから切り替える。いまのブランチなら何もしない */
export function checkoutByLabel(kind: 'branch' | 'remote' | 'tag', name: string, remote = '') {
	if (kind === 'branch') {
		if (current() === name) return;
		confirmRun('ブランチをチェックアウト', `${name} に切り替えます。`, 'チェックアウトする', () => git('checkout', { target: name }, `${name} に切り替えました`));
	} else if (kind === 'remote') {
		const full = `${remote}/${name}`;
		if (host.refs()?.branches.some(b => b.name === name)) {
			if (current() === name) return;
			confirmRun('ブランチをチェックアウト', `${full} と同じ名前のローカルブランチ ${name} に切り替えます。`, 'チェックアウトする', () => git('checkout', { target: name }, `${name} に切り替えました`));
		} else formDialog({
			title: 'リモートのブランチをチェックアウト', message: `${full} からローカルブランチを作ってチェックアウトします。`,
			fields: [{ kind: 'text', key: 'localName', label: 'ローカルブランチの名前', value: name, required: true }], okLabel: 'チェックアウトする',
			run: v => git('checkout_remote_branch', { remoteBranch: full, localName: v.localName }, `${v.localName} に切り替えました`),
		});
	} else {
		confirmRun('タグをチェックアウト', `タグ ${name} をチェックアウトします。HEAD はブランチから切り離されます。`, 'チェックアウトする', () => git('checkout', { target: `refs/tags/${name}` }, `${name} をチェックアウトしました`));
	}
}

/** ブランチのプッシュ先と指定を選んでプッシュする(FR-BR-08) */
export function pushDialog(name: string) {
	const upstream = host.refs()?.branches.find(b => b.name === name)?.upstream ?? null;
	formDialog({
		title: 'プッシュ', message: `${name} をリモートにプッシュします。`,
		fields: [
			{ kind: 'checks', key: 'remotes', label: 'プッシュ先', options: remoteOptions(), value: [upstream?.split('/')[0] ?? remotes()[0]] },
			{ kind: 'check', key: 'setUpstream', label: '上流ブランチとして設定する', value: !upstream },
			{ kind: 'select', key: 'force', label: '強制プッシュ', options: [['none', 'しない'], ['withLease', 'リモートが変わっていなければ強制する(--force-with-lease)'], ['force', '強制する(--force)']], value: 'none' },
		],
		okLabel: 'プッシュする',
		run: v => git('push_branch', { args: { name, remotes: v.remotes, setUpstream: v.setUpstream, force: v.force } }, `${name} をプッシュしました`),
	});
}

export function branchMenu(ev: MouseEvent, name: string) {
	const isCurrent = current() === name;
	const upstream = host.refs()?.branches.find(b => b.name === name)?.upstream ?? null;
	const items: MenuItem[] = [
		{ label: 'チェックアウト', disabled: isCurrent, run: () => git('checkout', { target: name }, `${name} に切り替えました`).catch(e => toast(errorText(e), true)) },
		{ label: '名前を変える…', run: () => formDialog({
			title: 'ブランチ名を変える', fields: [{ kind: 'text', key: 'name', label: '新しい名前', value: name, required: true }], okLabel: '名前を変える',
			run: v => git('rename_branch', { old: name, new: v.name }, `${name} を ${v.name} に変えました`),
		}) },
		{ label: '削除…', danger: true, disabled: isCurrent, run: () => formDialog({
			title: 'ブランチを削除', message: `ブランチ ${name} を削除します。`, danger: true,
			fields: [
				{ kind: 'check', key: 'force', label: 'マージされていなくても削除する', value: setting<boolean>('dialog.deleteBranch.force') },
				...(remotes().length ? [{ kind: 'checks', key: 'alsoOnRemotes', label: 'リモートのブランチも削除する', options: remoteOptions(), value: upstream ? [upstream.split('/')[0]] : [] } as Field] : []),
			],
			okLabel: '削除する',
			run: v => git('delete_branch', { name, force: v.force, alsoOnRemotes: v.alsoOnRemotes ?? [] }, `${name} を削除しました`),
		}) },
		'separator',
		{ label: '現在のブランチにマージ…', disabled: isCurrent, run: () => mergeDialog(name, name) },
		{ label: '現在のブランチをここにリベース…', disabled: isCurrent, run: () => rebaseDialog(name, name) },
		{ label: 'プッシュ…', disabled: !remotes().length, run: () => pushDialog(name) },
		{ label: 'アーカイブに書き出す…', disabled: remoteRepo(), run: () => archiveDialog(name, name) },
		...pullRequestItem(upstream ? upstream.slice(upstream.indexOf('/') + 1) : name),
		'separator',
		{ label: '名前をコピー', run: () => copy(name, 'ブランチ名') },
	];
	showMenu(ev, `ブランチ ${name}`, items);
}

/** プルリクエストを作る画面をブラウザで開く(FR-BR-12)。リポジトリの設定でサービスを選んでいなければ出さない */
function pullRequestItem(source: string): MenuItem[] {
	const repo = host.repo();
	const pr = repo ? repoSettings(repo).pullRequest : null;
	if (!pr || pr.service === 'none') return [];
	const target = pr.target || current() || 'main';
	const url = pullRequestUrl(pr, source, target);
	return [{
		label: 'プルリクエストを作る…',
		disabled: !url || source === target,
		run: () => { invoke('open_url', { url }).catch(e => toast(String(e), true)); },
	}];
}

export function remoteBranchMenu(ev: MouseEvent, remote: string, name: string) {
	const full = `${remote}/${name}`;
	const local = host.refs()?.branches.some(b => b.name === name);
	const items: MenuItem[] = [
		{ label: 'チェックアウト…', run: () => local
			? git('checkout', { target: name }, `${name} に切り替えました`).catch(e => toast(errorText(e), true))
			: formDialog({
				title: 'リモートのブランチをチェックアウト', message: `${full} からローカルブランチを作ってチェックアウトします。`,
				fields: [{ kind: 'text', key: 'localName', label: 'ローカルブランチの名前', value: name, required: true }], okLabel: 'チェックアウトする',
				run: v => git('checkout_remote_branch', { remoteBranch: full, localName: v.localName }, `${v.localName} に切り替えました`),
			}) },
		{ label: '現在のブランチにマージ…', run: () => mergeDialog(full, full) },
		{ label: '現在のブランチにプル…', run: () => formDialog({
			title: 'プル', message: `${full} を ${current()} にプルします。`, fields: mergeFields(), okLabel: 'プルする',
			run: v => git('pull', { args: { remote, name, noFastForward: v.noFastForward, squash: v.squash, squashMessage: v.squashMessage, sign: false } }, `${full} をプルしました`),
		}) },
		{ label: `ローカルブランチ ${name} にフェッチ…`, disabled: current() === name, run: () => formDialog({
			title: 'ローカルブランチにフェッチ', message: `${full} を、ローカルブランチ ${name} にフェッチします。`,
			fields: [{ kind: 'check', key: 'force', label: '早送りできなくても上書きする' }], okLabel: 'フェッチする',
			run: v => git('fetch_into_branch', { remote, name, force: v.force }, `${name} にフェッチしました`),
		}) },
		...pullRequestItem(name),
		'separator',
		{ label: 'リモートのブランチを削除…', danger: true, run: () => confirmRun('リモートのブランチを削除', `リモート ${remote} のブランチ ${name} を削除します。ほかの人にも影響します。`, '削除する', () => git('delete_remote_branch', { remote, name }, `${full} を削除しました`), true) },
		'separator',
		{ label: '名前をコピー', run: () => copy(full, 'ブランチ名') },
	];
	showMenu(ev, `リモートブランチ ${full}`, items);
}

export function tagMenu(ev: MouseEvent, name: string, annotated: boolean) {
	const items: MenuItem[] = [
		{ label: '詳細を表示', disabled: !annotated, run: () => showTag(name) },
		{ label: 'プッシュ…', disabled: !remotes().length, run: () => formDialog({
			title: 'タグをプッシュ', fields: [{ kind: 'checks', key: 'remotes', label: 'プッシュ先', options: remoteOptions(), value: remotes().slice(0, 1) }], okLabel: 'プッシュする',
			run: v => git('push_tag', { name, remotes: v.remotes }, `タグ ${name} をプッシュしました`),
		}) },
		{ label: 'アーカイブに書き出す…', disabled: remoteRepo(), run: () => archiveDialog(name, name) },
		'separator',
		{ label: '削除…', danger: true, run: () => formDialog({
			title: 'タグを削除', message: `タグ ${name} を削除します。`, danger: true,
			fields: remotes().length ? [{ kind: 'checks', key: 'alsoOnRemotes', label: 'リモートのタグも削除する', options: remoteOptions() }] : [],
			okLabel: '削除する',
			run: v => git('delete_tag', { name, alsoOnRemotes: v.alsoOnRemotes ?? [] }, `タグ ${name} を削除しました`),
		}) },
		'separator',
		{ label: '名前をコピー', run: () => copy(name, 'タグ名') },
	];
	showMenu(ev, `タグ ${name}`, items);
}

async function showTag(name: string) {
	try {
		const t = await invoke<TagDetails | null>('tag_details', { repo: host.repo(), name });
		if (!t) return;
		const box = h('div', 'modal dialog');
		const meta = h('div', 'dt-meta');
		for (const [k, v] of [['タグ', t.name], ['コミット', t.targetHash], ['作成者', `${t.taggerName} <${t.taggerEmail}>`], ['日時', formatTime(t.time)], ['署名', t.signed ? 'あり' : 'なし']]) {
			const line = h('div');
			line.append(h('b', '', `${k}: `), v);
			meta.append(line);
		}
		const closeBtn = h('button', 'primary', '閉じる');
		const buttons = h('div', 'buttons');
		buttons.append(closeBtn);
		box.append(h('h3', '', 'タグの詳細'), meta, h('div', 'dt-message', t.message), buttons);
		const close = modal(box);
		closeBtn.addEventListener('click', close);
		closeBtn.focus();
	} catch (e) {
		toast(errorText(e), true);
	}
}

// ---------- スタッシュと未コミットの変更 ----------

export function stashMenu(ev: MouseEvent, s: Stash) {
	const label = `stash@{${s.index}}`;
	const restore: Field[] = [{ kind: 'check', key: 'restoreIndex', label: 'インデックス(ステージした状態)も戻す' }];
	const items: MenuItem[] = [
		{ label: '適用…', run: () => formDialog({ title: 'スタッシュを適用', message: `${label} を作業中のファイルに適用します。スタッシュは残ります。`, fields: restore, okLabel: '適用する',
			run: v => git('stash_apply', { index: s.index, restoreIndex: v.restoreIndex }, `${label} を適用しました`) }) },
		{ label: 'ポップ…', run: () => formDialog({ title: 'スタッシュをポップ', message: `${label} を作業中のファイルに適用し、スタッシュを削除します。`, fields: restore, okLabel: 'ポップする',
			run: v => git('stash_pop', { index: s.index, restoreIndex: v.restoreIndex }, `${label} をポップしました`) }) },
		{ label: 'ブランチを作る…', run: () => formDialog({ title: 'スタッシュからブランチを作る', message: `${label} を作ったときのコミットからブランチを作り、スタッシュを適用します。`,
			fields: [{ kind: 'text', key: 'name', label: 'ブランチ名', required: true }], okLabel: 'ブランチを作る',
			run: v => git('stash_branch', { index: s.index, name: v.name }, `ブランチ ${v.name} を作りました`) }) },
		'separator',
		{ label: '削除…', danger: true, run: () => confirmRun('スタッシュを削除', `${label}「${s.message}」を削除します。`, '削除する', () => git('stash_drop', { index: s.index }, `${label} を削除しました`), true) },
		'separator',
		{ label: 'ハッシュをコピー', run: () => copy(s.hash, 'ハッシュ') },
	];
	showMenu(ev, `スタッシュ ${label}`, items);
}

export function workingMenu(ev: MouseEvent) {
	const items: MenuItem[] = [
		{ label: 'スタッシュする…', run: () => formDialog({ title: 'スタッシュ', message: '未コミットの変更をスタッシュに退避します。',
			fields: [{ kind: 'text', key: 'message', label: 'メッセージ(省略できます)' }, { kind: 'check', key: 'includeUntracked', label: '未追跡のファイルも含める', value: setting<boolean>('dialog.stash.includeUntracked') }],
			okLabel: 'スタッシュする',
			run: v => git('stash_push', { message: v.message, includeUntracked: v.includeUntracked }, 'スタッシュしました') }) },
		'separator',
		{ label: '変更を取り消す…', danger: true, run: () => formDialog({ title: '未コミットの変更を取り消す', danger: true,
			fields: [{ kind: 'select', key: 'mode', label: '取り消し方', options: [['mixed', 'ステージだけ取り消す(作業中のファイルは残す)'], ['hard', 'すべて捨てる(作業中のファイルも HEAD に戻す)']], value: setting<string>('dialog.discard.mode') }],
			okLabel: '取り消す',
			run: v => git('reset', { to: 'HEAD', mode: v.mode }, '変更を取り消しました') }) },
		{ label: '未追跡のファイルを削除…', danger: true, run: () => formDialog({ title: '未追跡のファイルを削除', message: 'Git が追跡していないファイルを削除します。元に戻せません。', danger: true,
			fields: [{ kind: 'check', key: 'directories', label: '未追跡のフォルダも削除する' }], okLabel: '削除する',
			run: v => git('clean_untracked', { directories: v.directories }, '未追跡のファイルを削除しました') }) },
	];
	showMenu(ev, '未コミットの変更', items);
}
