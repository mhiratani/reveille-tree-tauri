// GitHub にログインし、自分のリポジトリを選んでクローンの URL に入れる欄(FR-GH-01〜03)
import { invoke } from '@tauri-apps/api/core';
import { errorText, h, spinner, toast } from './ui';

interface DeviceCode { deviceCode: string; userCode: string; verificationUri: string; expiresIn: number; interval: number }
type LoginState = { kind: 'pending'; interval: number | null } | { kind: 'done'; login: string };
interface GithubRepo { fullName: string; cloneUrl: string; sshUrl: string; private: boolean; description: string | null; pushedAt: string | null }

/** クローンの画面に置く GitHub の欄。リポジトリを選ぶと pick に URL とフォルダ名を渡す */
export function githubPanel(pick: (url: string, name: string) => void): HTMLElement {
	const box = h('div', 'gh-box');
	const alive = () => box.isConnected;
	/** 横に並べる行 */
	const row = (...items: (Node | string)[]) => { const r = h('div', 'gh-row'); r.append(...items); return r; };
	const note = (text: string) => h('span', 'gh-note', text);

	const showError = (e: unknown) => {
		const err = h('div', 'err', errorText(e));
		box.append(err);
	};

	const showLoggedOut = () => {
		const btn = h('button', '', 'GitHub にログイン');
		btn.type = 'button';
		btn.addEventListener('click', startLogin);
		box.replaceChildren(row(note('GitHub にログインすると、自分のリポジトリから選べます'), btn));
	};

	const startLogin = async () => {
		box.replaceChildren(row(spinner(), note('GitHub に接続しています…')));
		let code: DeviceCode;
		try {
			code = await invoke<DeviceCode>('github_login_start');
		} catch (e) {
			showLoggedOut();
			showError(e);
			return;
		}
		if (!alive()) return;
		const open = h('button', 'primary', 'コードをコピーしてブラウザを開く');
		open.type = 'button';
		open.addEventListener('click', async () => {
			await navigator.clipboard.writeText(code.userCode).catch(() => { });
			invoke('open_url', { url: code.verificationUri }).catch(e => toast(errorText(e), true));
		});
		const cancel = h('button', '', 'やめる');
		cancel.type = 'button';
		let stopped = false;
		cancel.addEventListener('click', () => { stopped = true; showLoggedOut(); });
		box.replaceChildren(
			h('div', 'gh-note', 'ブラウザで開く GitHub の画面に、このコードを入れてください。入れ終わると、ここに一覧が出ます。'),
			h('div', 'gh-code', code.userCode),
			row(open, cancel),
		);
		// 指定の間隔をあけて、コードが入れられたかを確かめる
		let interval = code.interval;
		const until = Date.now() + code.expiresIn * 1000;
		while (!stopped && alive() && Date.now() < until) {
			await new Promise(r => setTimeout(r, interval * 1000));
			if (stopped || !alive()) return;
			try {
				const s = await invoke<LoginState>('github_login_check', { deviceCode: code.deviceCode });
				if (s.kind === 'done') { showRepos(s.login); return; }
				if (s.interval) interval = s.interval;
			} catch (e) {
				if (stopped || !alive()) return;
				showLoggedOut();
				showError(e);
				return;
			}
		}
		if (!stopped && alive()) { showLoggedOut(); showError('コードの期限が切れました。もう一度ログインしてください'); }
	};

	const showRepos = async (login: string) => {
		const logout = h('button', 'gh-link', 'ログアウト');
		logout.type = 'button';
		logout.addEventListener('click', async () => {
			try { await invoke('github_logout'); showLoggedOut(); } catch (e) { showError(e); }
		});
		const head = row(note(`GitHub: ${login}`), logout);
		const filter = h('input');
		filter.placeholder = 'リポジトリを絞り込む';
		filter.spellcheck = false;
		// 絞り込みの Enter でクローンを始めない
		filter.addEventListener('keydown', ev => { if (ev.key === 'Enter') { ev.preventDefault(); ev.stopPropagation(); } });
		const list = h('div', 'gh-list');
		list.append(row(spinner(), note('一覧を読み込んでいます…')));
		box.replaceChildren(head, filter, list);
		let repos: GithubRepo[];
		try {
			repos = await invoke<GithubRepo[]>('github_repos');
		} catch (e) {
			if (!alive()) return;
			list.replaceChildren();
			showError(e);
			return;
		}
		const render = () => {
			const q = filter.value.trim().toLowerCase();
			const shown = repos.filter(r => !q || r.fullName.toLowerCase().includes(q) || (r.description ?? '').toLowerCase().includes(q));
			list.replaceChildren(...shown.map(r => {
				const item = h('button', 'gh-repo');
				item.type = 'button';
				item.append(h('span', 'gh-name', r.fullName));
				if (r.private) item.append(h('span', 'gh-private', '非公開'));
				if (r.description) item.title = r.description;
				item.addEventListener('click', () => {
					list.querySelectorAll('.gh-repo.sel').forEach(x => x.classList.remove('sel'));
					item.classList.add('sel');
					pick(r.cloneUrl, r.fullName.split('/').pop() ?? '');
				});
				return item;
			}));
			if (!shown.length) list.append(h('div', 'gh-note', repos.length ? '合うリポジトリがありません' : 'リポジトリがありません'));
		};
		filter.addEventListener('input', render);
		render();
	};

	box.replaceChildren(row(spinner(), note('GitHub のログインを確かめています…')));
	invoke<string | null>('github_user').then(login => {
		if (login) showRepos(login); else showLoggedOut();
	}).catch(e => { showLoggedOut(); showError(e); });
	return box;
}
