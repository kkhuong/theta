// theta app: tournament structures in the preflop form (ported from Classic's hand wizard): pick a
// built-in or saved structure, load one from a file (HRC's JSON or a SharkScope tournament), save
// the form's payouts and bounty as a structure, clear. Operations `structures` and `structure`.
// Custom structures live in the structures library file (Settings; default theta-structures.json in
// the theta folder); the Tools page manages them.
//
//   pickStructure()                 a dialog; resolves to a structure or null
//   loadStructureFile()             asks for a file; resolves to a structure or null
//   saveStructureAs(args)           asks for a name; args as the structure operation takes them
//   structureLibraryPath()

import { run, fs, joinPath } from './api.js';
import { settings } from './settings.js';
import { fileIn } from './files.js';
import { h, clear, fmt, field, dialog, toast } from './ui.js';

export async function structureLibraryPath() {
  const chosen = settings.get('structuresLibrary');
  if (chosen) return chosen;
  const info = await fs.info();
  return joinPath(info.workspace, 'theta-structures.json', info.separator);
}

const bountyText = (s) => ({ ko: 'KO', pko: 'PKO' }[s.bounty_type] || '');

export async function pickStructure() {
  const library = await structureLibraryPath();
  const [builtin, custom] = await Promise.all([
    run('structures', { library: 'builtin' }),
    fs.stat(library).then((s) => (s.exists ? run('structures', { library }) : { structures: [] })).catch(() => ({ structures: [] })),
  ]);
  const all = [...builtin.structures, ...custom.structures.map((s) => ({ ...s, path: `Custom/${s.path}` }))];
  const filter = h('input', { type: 'search', placeholder: 'Type to filter', 'aria-label': 'Filter structures' });
  const list = h('div', { class: 'sp-list', role: 'listbox', 'aria-label': 'Structures' });
  const detail = h('p', { class: 'small muted sp-detail', 'aria-live': 'polite' }, 'Select a structure.');
  let chosen = null;
  let resolveWith = null;

  function draw() {
    const t = filter.value.trim().toLowerCase();
    const groups = new Map();
    for (const s of all) {
      if (t && !s.path.toLowerCase().includes(t)) continue;
      const folder = s.path.endsWith(`/${s.name}`) ? s.path.slice(0, -s.name.length - 1) : '';
      if (!groups.has(folder)) groups.set(folder, []);
      groups.get(folder).push(s);
    }
    const options = [];
    clear(list, [...groups].map(([folder, items]) => h('details', { open: !!t || groups.size <= 3 }, h('summary', null, folder || 'Structures', h('span', { class: 'faint' }, ` ${items.length}`)),
      items.map((s) => {
        const o = h('button', { type: 'button', class: 'sp-item', role: 'option', 'aria-selected': String(chosen === s), title: s.path },
          h('span', null, s.name), h('span', { class: 'num faint' }, `${s.paid_places} paid`), h('span', { class: 'faint' }, bountyText(s)));
        o.addEventListener('click', () => {
          chosen = s;
          for (const x of list.querySelectorAll('.sp-item')) x.setAttribute('aria-selected', String(x === o));
          detail.textContent = `${s.path}: ${s.payouts.map((p) => fmt.num(p, 2)).join(' / ')}${s.problem ? ` (${s.problem})` : ''}`;
        });
        o.addEventListener('dblclick', () => { chosen = s; resolveWith?.(); });
        o.addEventListener('keydown', (e) => {
          const i = options.indexOf(o);
          if (e.key === 'ArrowDown') { options[i + 1]?.focus(); e.preventDefault(); } else if (e.key === 'ArrowUp') { options[i - 1]?.focus(); e.preventDefault(); } else if (e.key === 'Enter') { o.click(); resolveWith?.(); e.preventDefault(); }
        });
        options.push(o);
        return o;
      }))));
    if (!groups.size) list.append(h('p', { class: 'small faint' }, 'Nothing matches.'));
  }
  filter.addEventListener('input', draw);
  draw();
  const body = h('div', { class: 'sp' }, filter, list, detail,
    h('p', { class: 'small faint' }, `${builtin.structures.length} built-in structures${custom.structures.length ? `, ${custom.structures.length} custom from ${library}` : `; saved ones go to ${library}`}.`));
  const p = dialog({ title: 'Pick a structure', body, width: 620, buttons: [['Cancel', null], ['Use this structure', 'use', 'primary']] });
  // Enter or a double-click picks: press the dialog's primary button.
  resolveWith = () => [...document.querySelectorAll('dialog[open] footer button')].find((b) => b.textContent === 'Use this structure')?.click();
  const v = await p;
  if (v !== 'use') return null;
  if (!chosen) { toast('Select a structure, not a folder.', 'error'); return null; }
  return chosen;
}

export async function loadStructureFile() {
  const input = h('input', { type: 'text', class: 'mono', 'aria-label': 'File' });
  const ok = await dialog({ title: 'Load a structure from a file', body: [field('File (a bare name is in the theta folder)', input), h('p', { class: 'small muted' }, 'A structure in HRC\'s JSON form or a SharkScope "CompletedTournament" (.json).')], buttons: [['Cancel', null], ['Load', true, 'primary']] });
  if (!ok || !input.value.trim()) return null;
  const path = await fileIn(input.value.trim());
  const s = await run('structure', { structure: await fs.readText(path) });
  if (s.problem) toast(s.problem);
  return s;
}

export async function saveStructureAs(args) {
  const library = await structureLibraryPath();
  const input = h('input', { type: 'text', 'aria-label': 'Name' });
  const ok = await dialog({ title: 'Save the structure as', body: [field('Name', input, 'A name like "MTT/Sunday/180 Man" makes folders.'), h('p', { class: 'small muted' }, `Saved under Custom in ${library}.`)], buttons: [['Cancel', null], ['Save', true, 'primary']] });
  if (!ok) return null;
  const name = input.value.trim();
  if (name.length < 3 || /[\\'"<>]/.test(name)) { toast('The name needs at least 3 characters and no \\ \' " < >.', 'error'); return null; }
  const saved = await run('structure', { ...args, name, save_to: library });
  toast(`Saved "${saved.name}" to ${library}`);
  return saved;
}
