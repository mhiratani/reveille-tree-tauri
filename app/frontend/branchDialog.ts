// ブランチの一覧(FR-BR-02、FR-BR-03、FR-HS-05)。最後のコミットを添えて新しい順に並べ(main と master は先頭に固定)、クリックで切り替える
import { invoke } from '@tauri-apps/api/core';
import type { BranchSummary } from '../../bindings/BranchSummary';
import { errorText, h, iconButton, loadingEl, modal, relativeTime, formatTime, toast } from './ui';

export interface BranchDialogHost {
	repo: string;
	/** 現在のブランチ。HEAD が切り離されていれば null */
	headName: string | null;
	/** 履歴の表示を絞り込んでいるブランチ(`main` や `refs/remotes/origin/x`)。絞り込んでいなければ空。複数選べる */
	filter: string[];
	onSwitched(): void;
	onFilter(values: string[]): void;
}

const ICON = {
	branch: '<svg viewBox="0 0 16 16" width="14" height="14"><circle cx="5" cy="3.5" r="1.6"/><circle cx="5" cy="12.5" r="1.6"/><circle cx="11.5" cy="5.5" r="1.6"/><path d="M5 5.1v5.8M11.5 7.1c0 2.6-6.5 1.8-6.5 4" fill="none"/></svg>',
	filter: '<svg viewBox="0 0 20 20" width="16" height="16"><path d="M3.5 4.5h13l-5 6v5l-3-1.5v-3.5z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/></svg>',
	close: '<svg viewBox="0 0 20 20" width="18" height="18"><path d="M5 5l10 10M15 5 5 15" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>',
};

/** 絞り込みの値。ローカルはブランチ名、リモートは参照名 */
export const filterValue = (b: BranchSummary) => b.remote ? `refs/remotes/${b.remote}/${b.name}` : b.name;
/** 絞り込みの値を、画面に出す名前にする */
export const filterLabel = (value: string) => value.replace(/^refs\/remotes\//, '');

/** 一覧の先頭に固定するブランチ。リモートは同じ名前のものをリモートの中で先頭に置く */
const PINNED = ['main', 'master'];

export function openBranchDialog(host: BranchDialogHost) {
	const box = h('div', 'modal branch-dialog');
	const head = h('header');
	const search = h('input');
	search.type = 'search';
	search.placeholder = 'ブランチ名・件名で探す';
	head.append(h('span', 't', 'ブランチ'), search, iconButton(ICON.close, '閉じる(Esc)', () => close()));
	const list = h('div', 'br-list');
	list.append(loadingEl());
	box.append(head, list);
	const close = modal(box);
	search.focus();

	let all: BranchSummary[] = [];
	const render = () => {
		const q = search.value.trim().toLowerCase();
		const hit = (b: BranchSummary) => !q || `${b.remote ?? ''}/${b.name}`.toLowerCase().includes(q) || b.subject.toLowerCase().includes(q);
		list.replaceChildren();
		const section = (title: string, items: BranchSummary[]) => {
			if (!items.length) return;
			list.append(h('div', 'br-section', `${title}(${items.length})`));
			for (const b of items) list.append(row(b));
		};
		section('ローカル', all.filter(b => !b.remote && hit(b)));
		section('リモート', all.filter(b => b.remote && hit(b)));
		if (!list.childElementCount) list.append(h('div', 'br-empty muted', q ? '見つかりません' : 'ブランチがありません'));
	};

	const row = (b: BranchSummary): HTMLElement => {
		const current = !b.remote && b.name === host.headName;
		const r = h('div', 'br-row' + (current ? ' current' : '') + (b.remote ? ' remote' : ''));
		const icon = h('span', 'br-icon');
		icon.innerHTML = ICON.branch;
		const main = h('div', 'br-main');
		const line1 = h('div', 'br-line1');
		line1.append(h('span', 'br-name', b.remote ? `${b.remote}/${b.name}` : b.name));
		if (current) line1.append(h('span', 'br-badge', '現在'));
		if (b.upstream) line1.append(h('span', 'br-up', `↔ ${b.upstream}`));
		main.append(line1, h('div', 'br-subject', b.subject));
		const meta = h('div', 'br-meta');
		const when = h('div', '', relativeTime(b.commitTime));
		when.title = formatTime(b.commitTime);
		meta.append(h('div', 'br-author', b.authorName), when);
		const value = filterValue(b);
		// 絞り込みは複数選べるので、押してもダイアログは閉じずに、選んだかどうかだけを切り替える
		const on = () => host.filter.includes(value);
		const filter = iconButton(ICON.filter, '', () => {
			host.filter = on() ? host.filter.filter(x => x !== value) : [...host.filter, value];
			host.onFilter(host.filter);
			paint();
		});
		const paint = () => {
			filter.classList.toggle('on', on());
			filter.querySelector('.label')?.replaceChildren(on() ? '絞り込みから外す' : '履歴の絞り込みに加える');
			filter.setAttribute('aria-label', on() ? '絞り込みから外す' : '履歴の絞り込みに加える');
			filter.title = on() ? '絞り込みから外す' : '履歴の絞り込みに加える(複数選べる)';
		};
		filter.classList.add('br-filter');
		paint();
		filter.addEventListener('click', ev => ev.stopPropagation());
		r.append(icon, main, meta, filter);
		r.title = current ? '現在のブランチです' : b.remote ? `${b.name} として切り替える` : `${b.name} に切り替える`;
		if (!current) r.addEventListener('click', () => switchTo(b, r));
		return r;
	};

	const switchTo = async (b: BranchSummary, r: HTMLElement) => {
		if (list.classList.contains('busy')) return;
		list.classList.add('busy');
		r.classList.add('working');
		r.querySelector('.br-meta')!.replaceChildren(loadingEl());
		const localExists = all.some(x => !x.remote && x.name === b.name);
		try {
			// リモート追跡ブランチは、同じ名前のローカルブランチがあればそちらへ、無ければ作って切り替える
			if (b.remote && !localExists) {
				await invoke('checkout_remote_branch', { repo: host.repo, remoteBranch: `${b.remote}/${b.name}`, localName: b.name });
			} else {
				await invoke('checkout', { repo: host.repo, target: b.name });
			}
			toast(`${b.name} に切り替えました`);
			close();
			host.onSwitched();
		} catch (e) {
			toast(errorText(e), true);
			list.classList.remove('busy');
			render();
		}
	};

	search.addEventListener('input', render);
	invoke<BranchSummary[]>('list_branch_summaries', { repo: host.repo })
		// 新しい順を崩さないように、main と master だけを前へ出す(sort は安定)
		.then(b => { all = [...b].sort((x, y) => Number(PINNED.includes(y.name)) - Number(PINNED.includes(x.name))); render(); })
		.catch(e => list.replaceChildren(h('div', 'err', errorText(e))));
}
