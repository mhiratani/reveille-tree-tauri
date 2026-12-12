// リポジトリを追加するダイアログ。この PC のフォルダ・SSH 先のサーバー・URL からのクローンから選ぶ(FR-RP-01、02、09)
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import type { RepoInfo } from '../../bindings/RepoInfo';
import type { SshHost } from '../../bindings/SshHost';
import { githubPanel } from './github';
import { errorText, h, iconButton, modal, spinner } from './ui';

export interface AddRepoHost {
	addLocal(): void;
	/** クローンしてできたリポジトリを一覧に足して開く */
	addedLocal(info: RepoInfo): void;
	/** クローンの保存先の初期値 */
	cloneParent(): string;
	addedSsh(host: SshHost, info: RepoInfo): void;
}

export const ICON_FOLDER = '<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.2h7a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>';
export const ICON_SERVER = '<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><rect x="4" y="4" width="16" height="6.5" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="4" y="13.5" width="16" height="6.5" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><circle cx="8" cy="7.25" r="1.1" fill="currentColor"/><circle cx="8" cy="16.75" r="1.1" fill="currentColor"/><path d="M12 7.25h4.5M12 16.75h4.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>';
const ICON_CLONE = '<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><path d="M7 18.5h-.5a4 4 0 0 1-.6-7.95A5.5 5.5 0 0 1 16.6 9a4.5 4.5 0 0 1 .9 8.9" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/><path d="M12 11.5v8m-3-3 3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>';
const ICON_BACK = '<svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true"><path d="M12.5 4.5 7 10l5.5 5.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>';

/** 最初に、どこのリポジトリを追加するかをカードで選ぶ */
export function openAddRepoDialog(host: AddRepoHost) {
	const box = h('div', 'modal dialog add-repo');
	let busy = false;
	const close = modal(box);
	const closeIfIdle = () => { if (!busy) close(); };
	// 入力欄で Enter を押したら、いま出ている画面の実行ボタンを押す。画面を切り替えるたびに差し替える
	let onEnter: (() => void) | null = null;
	box.addEventListener('keydown', ev => { if (ev.key === 'Enter' && onEnter && ev.target instanceof HTMLInputElement) { ev.preventDefault(); onEnter(); } });

	const card = (icon: string, title: string, desc: string, run: () => void) => {
		const b = h('button', 'add-card');
		b.type = 'button';
		const i = h('span', 'ac-icon');
		i.innerHTML = icon;
		const text = h('span', 'ac-text');
		text.append(h('span', 'ac-title', title), h('span', 'ac-desc', desc));
		b.append(i, text, h('span', 'ac-arrow', '›'));
		b.addEventListener('click', run);
		return b;
	};

	const showChoice = () => {
		onEnter = null;
		const cancel = h('button', '', 'キャンセル');
		cancel.addEventListener('click', closeIfIdle);
		const buttons = h('div', 'buttons');
		buttons.append(cancel);
		const local = card(ICON_FOLDER, 'この PC のフォルダ', 'パソコンにある Git のリポジトリのフォルダを選びます', () => { close(); host.addLocal(); });
		const ssh = card(ICON_SERVER, 'SSH 先のサーバー', 'ssh でつながるサーバーにあるリポジトリを開きます', showSsh);
		const clone = card(ICON_CLONE, 'URL からクローン', 'GitHub や GitLab などのリポジトリを、この PC にクローンします', showClone);
		const cards = h('div', 'add-cards');
		cards.append(local, ssh, clone);
		box.replaceChildren(h('h3', '', 'リポジトリを追加'), cards, buttons);
		local.focus();
	};

	const showSsh = () => {
		const head = h('div', 'add-head');
		head.append(iconButton(ICON_BACK, '戻る', () => { if (!busy) showChoice(); }), h('h3', '', 'SSH 先のリポジトリを追加'));
		const field = (label: string, placeholder: string) => {
			const f = h('label', 'field');
			const input = h('input');
			input.placeholder = placeholder;
			input.autocomplete = 'off';
			input.spellcheck = false;
			f.append(h('span', '', label), input);
			return { f, input };
		};
		const hostF = field('ホスト名 / ~/.ssh/config の Host 名', '例: myserver または 192.0.2.10');
		const list = h('datalist');
		list.id = 'sshHostList';
		hostF.input.setAttribute('list', list.id);
		invoke<string[]>('list_ssh_config_hosts').then(hosts => list.replaceChildren(...hosts.map(x => new Option(x)))).catch(() => { });
		const userF = field('ユーザー(省略できます)', '例: ubuntu');
		const portF = field('ポート(省略できます)', '22');
		portF.input.inputMode = 'numeric';
		const keyF = field('秘密鍵のパス(省略できます)', '例: C:\\Users\\you\\.ssh\\id_ed25519');
		const browse = h('button', '', '参照…');
		browse.type = 'button';
		browse.addEventListener('click', async ev => {
			ev.preventDefault();
			const p = await open({ title: '秘密鍵のファイルを選ぶ' });
			if (typeof p === 'string') keyF.input.value = p;
		});
		const keyRow = h('div', 'inline');
		keyRow.append(keyF.input, browse);
		keyF.f.append(keyRow);
		const pathF = field('リモートのリポジトリのフォルダ', '例: /home/ubuntu/project または ~/project');
		const row = h('div', 'two');
		row.append(userF.f, portF.f);
		const err = h('div', 'err');
		const cancel = h('button', '', 'キャンセル');
		cancel.addEventListener('click', closeIfIdle);
		const ok = h('button', 'primary', '接続して追加');
		const buttons = h('div', 'buttons');
		buttons.append(cancel, ok);
		const refresh = () => { ok.disabled = busy || !hostF.input.value.trim() || !pathF.input.value.trim(); };
		hostF.input.addEventListener('input', refresh);
		pathF.input.addEventListener('input', refresh);
		refresh();
		ok.addEventListener('click', async () => {
			if (ok.disabled) return;
			const port = portF.input.value.trim();
			if (port && !/^\d{1,5}$/.test(port)) { err.textContent = 'ポート番号は数字で入力してください'; return; }
			busy = true;
			refresh();
			cancel.disabled = true;
			err.textContent = '';
			ok.replaceChildren(spinner(), '接続中…');
			try {
				const r = await invoke<{ host: SshHost; info: RepoInfo }>('add_ssh_repo', {
					host: hostF.input.value, user: userF.input.value, port: port ? Number(port) : null, identityFile: keyF.input.value, path: pathF.input.value,
				});
				busy = false;
				close();
				host.addedSsh(r.host, r.info);
			} catch (e) {
				busy = false;
				cancel.disabled = false;
				ok.textContent = '接続して追加';
				refresh();
				err.textContent = errorText(e);
			}
		});
		onEnter = () => ok.click();
		box.replaceChildren(
			head,
			h('p', 'note', '鍵ファイルはパスだけを保存し、中身やパスフレーズは保存しません。パスフレーズ付きの鍵は ssh-agent に登録してください(この画面では入力できません)。'),
			hostF.f, list, row, keyF.f, pathF.f, err, buttons,
		);
		hostF.input.focus();
	};

	const showClone = () => {
		const head = h('div', 'add-head');
		head.append(iconButton(ICON_BACK, '戻る', () => { if (!busy) showChoice(); }), h('h3', '', 'URL からクローン'));
		const field = (label: string, placeholder: string, value = '') => {
			const f = h('label', 'field');
			const input = h('input');
			input.placeholder = placeholder;
			input.value = value;
			input.autocomplete = 'off';
			input.spellcheck = false;
			f.append(h('span', '', label), input);
			return { f, input };
		};
		const urlF = field('リポジトリの URL', '例: https://github.com/owner/repo.git');
		const parentF = field('保存先のフォルダ', '例: C:\\Users\\you\\src', host.cloneParent());
		const browse = h('button', '', '参照…');
		browse.type = 'button';
		browse.addEventListener('click', async ev => {
			ev.preventDefault();
			const p = await open({ directory: true, title: '保存先のフォルダを選ぶ', defaultPath: parentF.input.value || undefined });
			if (typeof p === 'string') { parentF.input.value = p; refresh(); }
		});
		const parentRow = h('div', 'inline');
		parentRow.append(parentF.input, browse);
		parentF.f.append(parentRow);
		const nameF = field('フォルダ名', 'URL から決めます');
		// フォルダ名を自分で変えるまでは、URL の最後の部分に合わせる
		let nameEdited = false;
		nameF.input.addEventListener('input', () => { nameEdited = !!nameF.input.value; refresh(); });
		urlF.input.addEventListener('input', () => { if (!nameEdited) nameF.input.value = repoNameOf(urlF.input.value); refresh(); });
		parentF.input.addEventListener('input', () => refresh());
		// GitHub の一覧から選んだら、URL とフォルダ名を入れる
		const gh = githubPanel((url, name) => {
			urlF.input.value = url;
			nameF.input.value = name;
			nameEdited = false;
			refresh();
		});
		const err = h('div', 'err');
		const cancel = h('button', '', 'キャンセル');
		cancel.addEventListener('click', closeIfIdle);
		const ok = h('button', 'primary', 'クローンして追加');
		const buttons = h('div', 'buttons');
		buttons.append(cancel, ok);
		function refresh() { ok.disabled = busy || !urlF.input.value.trim() || !parentF.input.value.trim() || !nameF.input.value.trim(); }
		refresh();
		ok.addEventListener('click', async () => {
			if (ok.disabled) return;
			busy = true;
			refresh();
			cancel.disabled = true;
			err.textContent = '';
			ok.replaceChildren(spinner(), 'クローン中…');
			try {
				const info = await invoke<RepoInfo>('clone_repo', { url: urlF.input.value.trim(), parent: parentF.input.value.trim(), name: nameF.input.value.trim() });
				busy = false;
				close();
				host.addedLocal(info);
			} catch (e) {
				busy = false;
				cancel.disabled = false;
				ok.textContent = 'クローンして追加';
				refresh();
				err.textContent = errorText(e);
			}
		});
		onEnter = () => ok.click();
		box.replaceChildren(
			head,
			h('p', 'note', 'ログインが要るリポジトリは、Git の認証(Git Credential Manager)の画面が開きます。SSH の URL は、ssh-agent に登録した鍵を使います。'),
			gh, urlF.f, parentF.f, nameF.f, err, buttons,
		);
		urlF.input.focus();
	};

	showChoice();
}

/** URL の最後の部分からフォルダ名を決める(https://host/owner/repo.git、git@host:owner/repo.git → repo) */
export function repoNameOf(url: string): string {
	const last = url.trim().replace(/[\\/]+$/, '').split(/[\\/:]/).pop() ?? '';
	return last.replace(/\.git$/i, '');
}
