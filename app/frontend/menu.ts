// 右クリックのメニューと、操作の指定を選ぶダイアログ
import { errorText, h, modal } from './ui';

/** `checked` を指定すると、選んでいるかどうかを印で示す項目になる */
export type MenuItem = { label: string; run: () => void; danger?: boolean; disabled?: boolean; checked?: boolean } | 'separator';

let openMenu: HTMLElement | null = null;

export function closeMenu() {
	openMenu?.remove();
	openMenu = null;
}

/** マウスの位置にメニューを出す。画面からはみ出すときは内側へずらす */
export function showMenu(ev: MouseEvent, title: string, items: MenuItem[]) {
	ev.preventDefault();
	ev.stopPropagation();
	closeMenu();
	const menu = h('div', 'ctx-menu');
	menu.setAttribute('role', 'menu');
	menu.append(h('div', 'ctx-title', title));
	for (const item of items) {
		if (item === 'separator') { menu.append(h('div', 'ctx-sep')); continue; }
		const b = h('button', 'ctx-item' + (item.danger ? ' danger' : ''));
		if (item.checked !== undefined) {
			b.classList.add('check');
			b.setAttribute('role', 'menuitemcheckbox');
			b.setAttribute('aria-checked', String(item.checked));
			b.append(h('span', 'mark', item.checked ? '✓' : ''));
		}
		b.append(item.label);
		b.type = 'button';
		if (item.checked === undefined) b.setAttribute('role', 'menuitem');
		b.disabled = !!item.disabled;
		b.addEventListener('click', () => { closeMenu(); item.run(); });
		menu.append(b);
	}
	document.body.append(menu);
	const r = menu.getBoundingClientRect();
	menu.style.left = `${Math.max(4, Math.min(ev.clientX, window.innerWidth - r.width - 4))}px`;
	menu.style.top = `${Math.max(4, Math.min(ev.clientY, window.innerHeight - r.height - 4))}px`;
	openMenu = menu;
}

document.addEventListener('mousedown', ev => { if (openMenu && !openMenu.contains(ev.target as Node)) closeMenu(); }, true);
document.addEventListener('keydown', ev => { if (openMenu && ev.key === 'Escape') { ev.stopPropagation(); closeMenu(); } }, true);
window.addEventListener('blur', closeMenu);
window.addEventListener('resize', closeMenu);
document.addEventListener('scroll', closeMenu, true);

export type Field =
	| { kind: 'text'; key: string; label: string; value?: string; placeholder?: string; required?: boolean; multiline?: boolean }
	| { kind: 'check'; key: string; label: string; value?: boolean; hint?: string }
	| { kind: 'select'; key: string; label: string; options: [string, string][]; value?: string }
	| { kind: 'checks'; key: string; label: string; options: [string, string][]; value?: string[] }
	| { kind: 'note'; text: string };

export type Values = Record<string, string | boolean | string[]>;

export interface FormSpec {
	title: string;
	/** ダイアログの上に出す説明。何に対する操作かを書く */
	message?: string;
	fields?: Field[];
	/** 実行のボタンの文言。操作を表す語にする(例:「ブランチを作る」) */
	okLabel: string;
	danger?: boolean;
	/** 実行する。失敗したらダイアログに理由を出して開いたままにする */
	run(values: Values): Promise<void>;
}

/** 操作の指定を選んで実行するダイアログ。実行中はボタンを押せなくし、終わったら閉じる */
export function formDialog(spec: FormSpec) {
	const box = h('div', 'modal dialog form');
	box.append(h('h3', '', spec.title));
	if (spec.message) box.append(h('p', 'msg', spec.message));
	const getters: (() => [string, string | boolean | string[]] | null)[] = [];
	const requiredInputs: HTMLInputElement[] = [];
	for (const f of spec.fields ?? []) {
		if (f.kind === 'note') { box.append(h('p', 'note', f.text)); continue; }
		if (f.kind === 'check') {
			const label = h('label', 'check');
			const input = h('input');
			input.type = 'checkbox';
			input.checked = !!f.value;
			label.append(input, h('span', '', f.label));
			if (f.hint) label.append(h('span', 'hint', f.hint));
			box.append(label);
			getters.push(() => [f.key, input.checked]);
			continue;
		}
		const field = h('label', 'field');
		field.append(h('span', '', f.label));
		if (f.kind === 'text') {
			const input = f.multiline ? h('textarea') : h('input');
			input.value = f.value ?? '';
			if (f.placeholder) input.placeholder = f.placeholder;
			if (f.required && input instanceof HTMLInputElement) requiredInputs.push(input);
			field.append(input);
			getters.push(() => [f.key, input.value]);
		} else if (f.kind === 'select') {
			const sel = h('select');
			for (const [v, l] of f.options) sel.append(new Option(l, v));
			if (f.value !== undefined) sel.value = f.value;
			field.append(sel);
			getters.push(() => [f.key, sel.value]);
		} else {
			const group = h('div', 'checks');
			const inputs = f.options.map(([v, l]) => {
				const lab = h('label', 'check');
				const input = h('input');
				input.type = 'checkbox';
				input.value = v;
				input.checked = (f.value ?? []).includes(v);
				lab.append(input, h('span', '', l));
				group.append(lab);
				return input;
			});
			field.append(group);
			getters.push(() => [f.key, inputs.filter(i => i.checked).map(i => i.value)]);
		}
		box.append(field);
	}
	const err = h('div', 'err');
	const cancel = h('button', '', 'キャンセル');
	const ok = h('button', spec.danger ? 'danger' : 'primary', spec.okLabel);
	const buttons = h('div', 'buttons');
	buttons.append(cancel, ok);
	box.append(err, buttons);
	let busy = false;
	const close = modal(box);
	const closeIfIdle = () => { if (!busy) close(); };
	cancel.addEventListener('click', closeIfIdle);
	const refreshOk = () => { ok.disabled = busy || requiredInputs.some(i => !i.value.trim()); };
	requiredInputs.forEach(i => i.addEventListener('input', refreshOk));
	refreshOk();
	ok.addEventListener('click', async () => {
		if (ok.disabled) return;
		const values: Values = {};
		for (const g of getters) { const kv = g(); if (kv) values[kv[0]] = typeof kv[1] === 'string' ? kv[1].trim() : kv[1]; }
		busy = true;
		refreshOk();
		cancel.disabled = true;
		box.classList.add('running');
		err.textContent = '';
		try {
			await spec.run(values);
			busy = false;
			close();
		} catch (e) {
			busy = false;
			cancel.disabled = false;
			box.classList.remove('running');
			refreshOk();
			err.textContent = errorText(e);
		}
	});
	box.addEventListener('keydown', ev => {
		if (ev.key === 'Enter' && !(ev.target instanceof HTMLTextAreaElement) && !(ev.target instanceof HTMLButtonElement)) { ev.preventDefault(); ok.click(); }
	});
	const first = box.querySelector<HTMLElement>('input:not([type=checkbox]), textarea, select');
	(first ?? ok).focus();
	if (first instanceof HTMLInputElement) first.select();
}
