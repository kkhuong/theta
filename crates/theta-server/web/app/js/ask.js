// theta app: small question dialogs shared by the tools.
//
//   await askText({ title, label, value, ok, validate(text) -> problem | null, hint })  -> text | null
//   await askPath({ title, label, value, ok, hint, multiple })  -> absolute path (or [paths]) | null
//     a bare name or a relative path is in the theta folder (the server's root)
//   await confirmAsk(message, { title, ok, danger })  -> true | false
//   await fullPath(p)  the absolute path of a name in the theta folder

import { h, dialog, field } from './ui.js';
import { fs, joinPath } from './api.js';

export async function askText({ title, label, value = '', ok = 'OK', validate = null, hint = null, mono = false }) {
  for (;;) {
    const input = h('input', { type: 'text', value, spellcheck: 'false', autocomplete: 'off', class: mono ? 'mono' : null });
    input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); input.closest('dialog')?.querySelector('footer .primary')?.click(); } });
    const got = await dialog({ title, body: [field(label, input, hint)], buttons: [['Cancel', null], [ok, true, 'primary']], width: 460 });
    if (!got) return null;
    const problem = validate?.(input.value);
    if (!problem) return input.value;
    value = input.value;
    await dialog({ title, body: h('p', { class: 'err' }, problem) });
  }
}

export async function fullPath(p) {
  const t = String(p || '').trim();
  if (!t) return '';
  if (t.startsWith('/') || /^[A-Za-z]:[\\/]/.test(t) || t.startsWith('\\\\')) return t;
  const info = await fs.info();
  return joinPath(info.workspace, t, info.separator);
}

export async function askPath({ title, label = 'File', value = '', ok = 'OK', hint = 'A bare name or a relative path is in the theta folder.', multiple = false }) {
  const input = multiple
    ? h('textarea', { class: 'mono', rows: 3, spellcheck: 'false' }, value)
    : h('input', { type: 'text', class: 'mono', value, spellcheck: 'false', autocomplete: 'off' });
  if (multiple) input.value = value;
  if (!multiple) input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); input.closest('dialog')?.querySelector('footer .primary')?.click(); } });
  const got = await dialog({ title, body: [field(multiple ? `${label} (one per line)` : label, input, hint)], buttons: [['Cancel', null], [ok, true, 'primary']], width: 520 });
  if (!got) return null;
  if (multiple) {
    const list = input.value.split(/\n+/).map((x) => x.trim()).filter(Boolean);
    return list.length ? Promise.all(list.map(fullPath)) : null;
  }
  return input.value.trim() ? fullPath(input.value) : null;
}

export async function confirmAsk(message, { title = 'Are you sure?', ok = 'OK', danger = false } = {}) {
  return !!(await dialog({ title, body: h('p', null, message), buttons: [['Cancel', null], [ok, true, danger ? 'danger' : 'primary']], width: 440 }));
}
