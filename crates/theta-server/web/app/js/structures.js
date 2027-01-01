// theta app: tournament structures. The Structures tool (the manager of the custom library, the
// built-in ones read-only) and a picker any form can use.
//
//   structuresTool()      the Tools page tab: { el, focus }
//   await pickStructure() a dialog: the built-in and custom structures, filter, Enter picks;
//                         resolves to { name, path, payouts, paid_places, bounty_type, bounty,
//                         progressive_factor, chips } or null

import { run, fs } from './api.js';
import { h, clear, fmt, dialog } from './ui.js';
import { libraryManager, libraryFile } from './libmanager.js';

/** @import { Answers } from '#types/operations' */
/** @typedef {Answers['structures']['structures'][number]} Structure */

export function structuresTool() {
  const m = libraryManager('structures');
  const el = h('div', { class: 'tl-one' },
    h('p', { class: 'small muted' }, 'Tournament structures: the prizes per place and the bounty rules. The built-in ones come with theta (HRC\'s list); your own are kept in a library file in HRC\'s format and can be picked wherever payouts are entered.'),
    m.el);
  return { el, focus: m.focus };
}

/** @type {{ structures: Structure[] }} */
const NONE = { structures: [] };
export async function pickStructure() {
  const file = await libraryFile('structures');
  const [builtin, custom] = await Promise.all([
    run('structures', { library: 'builtin' }),
    fs.stat(file).then((s) => (s.exists ? run('structures', { library: file }) : NONE)).catch(() => NONE),
  ]);
  const all = [...custom.structures.map((s) => ({ ...s, path: `Custom/${s.path}` })), ...builtin.structures];
  const filter = h('input', { type: 'search', placeholder: 'Type to filter', 'aria-label': 'Filter structures' });
  const list = h('div', { class: 'lm-tree tl-pick', role: 'listbox', 'aria-label': 'Structures', tabindex: 0 });
  const detail = h('p', { class: 'small muted', role: 'status' }, 'Select a structure.');
  /** @type {Structure[]} */
  let shown = [];
  let at = 0;
  /** @type {(() => void) | null} */
  let resolveWith = null;
  /** @param {Structure} s */
  const bounty = (s) => (s.bounty_type === 'ko' ? ', KO' : s.bounty_type === 'pko' ? ', PKO' : '');
  function draw() {
    const q = filter.value.trim().toLowerCase();
    shown = all.filter((s) => !q || s.path.toLowerCase().includes(q));
    at = Math.min(at, Math.max(0, shown.length - 1));
    clear(list);
    /** @type {string | null} */
    let lastFolder = null;
    shown.forEach((s, i) => {
      const folder = s.path.endsWith(`/${s.name}`) ? s.path.slice(0, -s.name.length - 1) : '';
      if (folder !== lastFolder) { list.append(h('div', { class: 'lib-cat', role: 'presentation' }, folder || 'Structures')); lastFolder = folder; }
      const row = h('div', { class: `lm-row${i === at ? ' on' : ''}`, role: 'option', 'aria-selected': String(i === at), id: `tlpick-${i}` },
        h('span', { class: 'lm-name' }, s.name), h('span', { class: 'lm-c num faint' }, `${s.paid_places} paid${bounty(s)}`));
      row.addEventListener('click', () => { at = i; draw(); });
      row.addEventListener('dblclick', () => { at = i; resolveWith?.(); });
      list.append(row);
    });
    if (!shown.length) list.append(h('p', { class: 'small muted', style: { padding: '8px' } }, 'Nothing matches.'));
    list.setAttribute('aria-activedescendant', shown.length ? `tlpick-${at}` : '');
    const s = shown[at];
    detail.textContent = s ? `${s.path}: ${s.payouts.map((p) => fmt.num(p, 2)).join(' / ')}${s.problem ? ` (${s.problem})` : ''}` : 'Select a structure.';
    list.querySelector('.lm-row.on')?.scrollIntoView?.({ block: 'nearest' });
  }
  /** @param {KeyboardEvent} e */
  const keys = (e) => {
    if (e.key === 'ArrowDown') { at = Math.min(shown.length - 1, at + 1); draw(); e.preventDefault(); } else if (e.key === 'ArrowUp') { at = Math.max(0, at - 1); draw(); e.preventDefault(); } else if (e.key === 'Enter') { e.preventDefault(); resolveWith?.(); }
  };
  list.addEventListener('keydown', keys);
  filter.addEventListener('keydown', keys);
  filter.addEventListener('input', () => { at = 0; draw(); });
  draw();
  const body = [filter, list, detail, h('p', { class: 'small faint' }, `${builtin.structures.length} built-in structures${custom.structures.length ? `, ${custom.structures.length} of yours from ${file}` : `; yours go to ${file} (Tools › Structures)`}.`)];
  const p = dialog({ title: 'Pick a structure', body, width: 560, buttons: [['Cancel', null], ['Use this structure', 'use', 'primary']] });
  resolveWith = () => list.closest('dialog')?.querySelector(/** @type {'button'} */ ('footer .primary'))?.click();
  const v = await p;
  return v === 'use' ? shown[at] || null : null;
}
