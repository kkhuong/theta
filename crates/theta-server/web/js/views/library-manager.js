// The two library managers of the Tools menu: HRC's Structure Manager and the
// manager of saved (bookmarked) ranges. Both are a tree of categories with the
// same commands (new category, new item, edit, rename, delete, copy, cut,
// paste, drag and drop, import, export, save), done by the library_edit
// operation on a library file in HRC's format; the structures also list the
// built-in ones, which cannot be changed.
//
//   registerTool({ id: 'structures', .., init: libraryTool('structures') })
//
// A node of the custom library is addressed as library_edit does: "" the root,
// "0.2" a folder, "0.2#1" an item in it. Addresses shift with every change, so
// every action ends by redrawing the tree from the result.

import { fs, run, splitPath } from '../api.js';
import { h, clear, copyText, debounce, field, pct, plain, showError, uid } from '../dom.js';
import { createGrid, CLASS_INDEX, CLASS_NAMES } from '../widgets/grid.js';
import { pickFile } from '../widgets/filepicker.js';
import { popupMenu } from '../widgets/menu.js';
import { confirmDialog, openModal, promptDialog } from '../widgets/modal.js';
import { parseNumberList } from '../widgets/schema-form.js';
import { toast } from '../widgets/toast.js';
import { createTree } from '../widgets/tree.js';
import { createRangeWarnings } from '../widgets/rangewarn.js';
import { openPreferences, rangesLibraryPath, structuresLibraryPath } from './preferences.js';
import { registerKeys } from '../commands.js';

// The keys handled below (the tree's own are the tree widget's), for Help > Keyboard Shortcuts.
registerKeys('Structure Manager and Saved Ranges', [['Enter or double click', 'Edit'], ['F2', 'Rename'], ['Delete', 'Delete'], ['Ctrl+C / Ctrl+X / Ctrl+V', 'Copy / Cut / Paste'], ['Alt+↑ / Alt+↓', 'move up / down'], ['Space', 'mark the entry'], ['Ctrl+F', 'type to filter'], ['Ctrl+S', 'Save (rewrite the library file)']], 50);

const KINDS = {
  structures: {
    title: 'Structure Manager', item: 'structure', Item: 'Structure', items: 'structures', libraryPath: structuresLibraryPath,
    filters: [{ label: 'Structure libraries', ext: ['json'] }], exportName: 'structures.json',
  },
  ranges: {
    title: 'Saved Ranges', item: 'range', Item: 'Range', items: 'ranges', libraryPath: rangesLibraryPath,
    filters: [{ label: 'Ranges libraries', ext: ['json'] }], exportName: 'ranges.json',
  },
};

/** HRC's name rule for categories, ranges and structures. */
const nameProblem = (text) => (text.trim().length < 1 || text.trim().length > 100 ? 'The name must have 1 to 100 characters.' : /[\\'"<>]/.test(text) ? 'The name contains invalid characters.' : null);
const bountyText = (type) => ({ ko: 'KO', pko: 'PKO' }[type] || '');
const parentOf = (id) => (id.includes('#') ? id.slice(0, id.indexOf('#')) : id.includes('.') ? id.slice(0, id.lastIndexOf('.')) : '');
const isItem = (id) => id.includes('#');

/** The dialog of a structure: name, prizes per place, bounty type and amount, chips. Resolves to HRC's JSON form or null. */
async function editStructure(existing) {
  const s = existing?.structure || {};
  const name = h('input', { type: 'text', value: existing?.name || '', spellcheck: false, autocomplete: 'off', maxLength: 100 });
  const prizes = h('textarea', { rows: 8, spellcheck: false, placeholder: 'One prize per place: 50, 30, 20', value: (existing?.payouts || []).join('\n') });
  const type = h('select', null, h('option', { value: 'none' }, 'No bounties'), h('option', { value: 'ko' }, 'Knockout (KO)'), h('option', { value: 'pko' }, 'Progressive knockout (PKO)'));
  type.value = existing?.bounty_type || 'none';
  const bounty = h('input', { type: 'number', min: 0, step: 'any', value: s.bounty ?? '' });
  const factor = h('input', { type: 'number', min: 0, max: 100, step: 'any', value: (s.progressiveFactor ?? 0.5) * 100 });
  const chips = h('input', { type: 'number', min: 0, step: 'any', value: s.chips ?? '' });
  const summary = h('p', { class: 'hint', role: 'status' });
  const bountyField = field('Bounty per player', bounty, 'In the unit of the prizes.');
  const factorField = field('Share paid out directly (%)', factor, 'The rest of a bounty goes onto the winner\'s own bounty. HRC\'s default is 50.');

  const args = () => {
    const list = parseNumberList(prizes.value);
    if (!list.length) throw new Error('Enter the prizes, one per place.');
    const a = { structure: list.join(','), name: name.value.trim(), bounty_type: type.value };
    if (type.value === 'ko') a.bounty = Number(bounty.value) || 0;
    if (type.value === 'pko') a.progressive_factor = (Number(factor.value) || 0) / 100;
    if (chips.value.trim() !== '') a.chips = Number(chips.value);
    return a;
  };
  const describe = debounce(async () => {
    bountyField.hidden = type.value !== 'ko';
    factorField.hidden = type.value !== 'pko';
    try {
      const checked = await run('structure', args());
      summary.textContent = checked.problem || checked.description.replace(/\s*\n\s*/g, '; ').replace(/^Structure:; /, '');
    } catch (e) {
      summary.textContent = e.message;
    }
  }, 150);
  for (const el of [prizes, type, bounty, factor, chips]) el.addEventListener('input', describe);
  describe();
  bountyField.hidden = type.value !== 'ko';
  factorField.hidden = type.value !== 'pko';

  return (await openModal({
    title: existing ? `Edit ${existing.name}` : 'New Structure', width: 560,
    body: h('div', null, field('Name', name), field('Prizes, from first place down', prizes, 'One per line or separated by commas, in any unit ($ or percent).'),
      h('div', { class: 'field-row two' }, field('Bounties', type), field('Chips in play (optional)', chips, 'For the MTT stack generator.')), bountyField, factorField, summary),
    buttons: [{ label: 'Cancel', value: null }, {
      label: existing ? 'Save' : 'Create', primary: true,
      async onClick(m) {
        const problem = nameProblem(name.value);
        if (problem) { m.showError(problem); name.focus(); return false; }
        const checked = await run('structure', args());
        if (checked.problem) { m.showError(checked.problem); return false; }
        return checked.structure;
      },
    }],
  }).result) ?? null;
}

/** The dialog of a saved range: name, notation, and the grid to check it on. Resolves to { name, range } or null. */
async function editRange(existing) {
  const name = h('input', { type: 'text', value: existing?.name || '', spellcheck: false, autocomplete: 'off', maxLength: 100 });
  const text = h('textarea', { rows: 3, spellcheck: false, value: existing?.range || '', placeholder: '22+, A2s+, KTo+, 76s:0.5' });
  const info = h('p', { class: 'range-info', role: 'status' });
  const warnings = createRangeWarnings();
  const grid = createGrid({ label: 'Hands of the range', onToggle: toggle });
  let weights = new Float64Array(169);
  let notation = existing?.range || '';
  let sequence = 0;

  async function parse(rewrite) {
    const mine = ++sequence;
    try {
      const result = text.value.trim() ? await run('range', { range: text.value }) : { fraction: 0, combos: 0, notation: '', hands: {} };
      if (mine !== sequence) return;
      weights = new Float64Array(169);
      for (const [hand, weight] of Object.entries(result.hands)) weights[CLASS_INDEX.get(hand)] = weight;
      notation = result.notation;
      if (rewrite) text.value = notation;
      info.textContent = `${pct(result.fraction)} of hands, ${plain(result.combos, 1)} combos`;
      warnings.show(result);
      grid.paint((i) => (weights[i] > 0 ? { fraction: weights[i], color: 'var(--range-fill)', on: 'var(--on-series-1)', describe: `${CLASS_NAMES[i]}: weight ${pct(weights[i])}` } : null));
    } catch (e) {
      if (mine === sequence) { notation = null; info.textContent = e.message; warnings.clear(); }
    }
  }
  function toggle(index) {
    const next = Array.from(weights);
    next[index] = next[index] > 0 ? 0 : 1;
    text.value = next.map((w, i) => (w > 0 ? (w === 1 ? CLASS_NAMES[i] : `${CLASS_NAMES[i]}:${w}`) : null)).filter(Boolean).join(', ');
    parse(true);
  }
  text.addEventListener('input', debounce(() => parse(false), 200));
  parse(false);

  return (await openModal({
    title: existing ? `Edit ${existing.name}` : 'New Range', width: 620,
    body: h('div', null, field('Name', name), field('Range', text, 'HRC notation. Click hands on the grid to add or remove them.'), warnings.el, info, grid.el),
    buttons: [{ label: 'Cancel', value: null }, {
      label: existing ? 'Save' : 'Create', primary: true,
      async onClick(m) {
        const problem = nameProblem(name.value);
        if (problem) { m.showError(problem); name.focus(); return false; }
        const checked = await run('range', { range: text.value });
        if (!(checked.combos > 0)) { m.showError('The range is empty.'); return false; }
        return { name: name.value.trim(), range: checked.notation };
      },
    }],
  }).result) ?? null;
}

export function libraryTool(kind) {
  const K = KINDS[kind];
  return (operations, root) => {
    const missing = ['library_edit', kind === 'structures' ? 'structures' : 'range'].filter((name) => !operations.some((op) => op.name === name));
    if (missing.length) {
      root.append(h('div', { class: 'error' }, `This server lacks the operations: ${missing.join(', ')}.`));
      return;
    }
    let file = null;
    /** The custom library as library_edit lists it, and the built-in structures as folders. */
    let custom = { id: '', name: 'Custom', folders: [], [K.items]: [] };
    let builtin = null;
    let selected = null;
    /** Addresses ticked in the Mark column: what Delete, Copy, Cut, Export and drag act on. */
    const marked = new Set();
    let clipboard = '';

    const error = h('div', { class: 'error', role: 'alert', hidden: true });
    const filter = h('input', { type: 'search', placeholder: 'Type to filter (Ctrl+F)', 'aria-label': `Filter ${K.items}`, class: 'library-filter' });
    const where = h('p', { class: 'hint library-file' });
    const detail = h('div', { class: 'library-detail' });
    const status = h('span', { class: 'hint', role: 'status' });

    // ---- the tree ----
    const matches = (node) => {
      const text = filter.value.trim().toLowerCase();
      if (!text) return true;
      if (node.folder) return kidsOf(node).length > 0 || node.name.toLowerCase().includes(text);
      return node.name.toLowerCase().includes(text) || (node.range || '').toLowerCase().includes(text);
    };
    function wrap(folder, readOnly, trail) {
      return { folder: true, readOnly, id: folder.id, name: folder.name, trail, raw: folder, root: trail === folder.name };
    }
    function kidsOf(node) {
      if (!node.folder) return [];
      const trail = node.trail;
      const folders = (node.raw.folders || []).map((f) => wrap(f, node.readOnly, `${trail}/${f.name}`));
      const items = (node.raw[K.items] || []).map((item, i) => ({ ...item, folder: false, readOnly: node.readOnly, trail: `${trail}/${item.name}#${i}` }));
      return [...folders, ...items].filter(matches);
    }
    const keyOf = (node) => (node.folder ? `d:${node.trail}` : `i:${node.trail}`);
    const targets = () => (marked.size ? [...marked] : selected && !selected.readOnly && !selected.root ? [selected.id] : []);

    const mark = (node) => {
      if (node.readOnly || node.root) return null;
      const box = h('input', { type: 'checkbox', checked: marked.has(node.id), 'aria-label': `Mark ${node.name}`, tabIndex: -1 });
      box.addEventListener('click', (e) => e.stopPropagation());
      box.addEventListener('change', () => { if (box.checked) marked.add(node.id); else marked.delete(node.id); drawButtons(); });
      return box;
    };
    const columns = kind === 'structures'
      ? [{ title: 'Name', render: (n) => n.name }, { title: 'Paid', class: 'numeric', render: (n) => (n.folder ? '' : String(n.paid ?? n.paid_places ?? '')) },
        { title: 'Bounty', render: (n) => (n.folder ? '' : bountyText(n.bounty_type)) }, { title: 'Mark', class: 'library-mark', render: mark }]
      : [{ title: 'Name', render: (n) => n.name }, { title: 'Range', class: 'range-cell', render: (n) => (n.folder ? '' : n.range) }, { title: 'Mark', class: 'library-mark', render: mark }];
    const tree = createTree({
      label: K.title, columns, key: keyOf, children: kidsOf, emptyText: 'Nothing matches the filter.',
      rowClass: (n) => (n.readOnly ? 'library-builtin' : ''),
      onSelect(node) { selected = node; drawDetail(); drawButtons(); },
      onActivate(node) {
        if (node.folder) { tree.expand(keyOf(node), !tree.isExpanded(keyOf(node))); tree.refresh(); } else if (!node.readOnly) act(editItem);
      },
      onContext: (node, e) => popupMenu(menuItems(), { x: e.clientX, y: e.clientY, label: `${node.name}: commands` }),
    });

    function roots() {
      const list = [wrap(custom, false, 'Custom')];
      if (builtin) list.unshift(wrap(builtin, true, 'Built-in'));
      return list;
    }
    function redraw() {
      for (const id of [...marked]) if (!find(id)) marked.delete(id);
      tree.setRoots(roots());
      if (filter.value.trim()) tree.expandAll();
      // The selection is kept by key; what it points at may have changed or gone.
      selected = lookup(tree.selectedKey());
      drawDetail();
      drawButtons();
    }
    function lookup(key) {
      const walk = (nodes) => {
        for (const node of nodes) {
          if (keyOf(node) === key) return node;
          const hit = walk(kidsOf(node));
          if (hit) return hit;
        }
        return null;
      };
      return key ? walk(roots()) : null;
    }
    /** The node of the custom library at an address. */
    function find(id) {
      const walk = (node) => {
        if (node.id === id) return node;
        for (const kid of kidsOf(node)) {
          if (kid.id === id && !kid.readOnly) return kid;
          if (kid.folder) { const hit = walk(kid); if (hit) return hit; }
        }
        return null;
      };
      return walk(wrap(custom, false, 'Custom'));
    }
    /** Selects the node at an address of the custom library and opens the way to it. */
    function reveal(id) {
      const node = find(id);
      if (!node) return;
      const ancestors = [];
      let at = wrap(custom, false, 'Custom');
      ancestors.push(keyOf(at));
      for (;;) {
        const next = kidsOf(at).find((k) => k.folder && (id === k.id || id.startsWith(`${k.id}.`) || id.startsWith(`${k.id}#`)));
        if (!next || next.id === id) break;
        ancestors.push(keyOf(next));
        at = next;
      }
      tree.select(keyOf(node), { ancestors, focus: false });
      selected = node;
      drawDetail();
      drawButtons();
    }

    // ---- the operations ----
    const edit = (args) => run('library_edit', { file, kind, ...args });
    /** Runs a change, redraws from its result and shows what went wrong. */
    async function act(fn) {
      showError(error, '');
      try {
        const result = await fn();
        if (result?.tree) {
          custom = result.tree;
          // Addresses shift with every change: marks made before it would point at other entries.
          if (result.saved) marked.clear();
          redraw();
          if (result.saved) drawWhere();
          if (result.created != null) reveal(result.created);
        }
        return result;
      } catch (e) {
        showError(error, e.message);
        return null;
      }
    }
    /** The folder a new node goes into: the selected folder, the folder of the selected item, else the root. */
    const currentFolder = () => (selected && !selected.readOnly ? (selected.folder ? selected.id : parentOf(selected.id)) : '');

    async function drawWhere() {
      const exists = (await fs.stat(file).catch(() => ({}))).exists;
      clear(where).append(`Library file: ${file}${exists ? '' : ' (not written yet)'}. `,
        h('button', { type: 'button', class: 'link', onclick: async () => { if (await openPreferences('directories')) load(); } }, 'Change...'));
    }

    async function load() {
      showError(error, '');
      try {
        file = await K.libraryPath();
        const [list, shipped] = await Promise.all([
          edit({ action: 'list' }),
          kind === 'structures' ? run('structures', { library: 'builtin' }) : null,
        ]);
        custom = list.tree;
        if (shipped) builtin = foldersOf(shipped.structures);
        await drawWhere();
        redraw();
        tree.expand('d:Custom');
        tree.refresh();
      } catch (e) {
        showError(error, e.message);
      }
    }
    /** The built-in structures come as a flat list with paths; make folders of them. */
    function foldersOf(list) {
      const top = { id: 'builtin', name: 'Built-in', folders: [], structures: [] };
      for (const s of list) {
        const folders = s.path.endsWith(`/${s.name}`) ? s.path.slice(0, -s.name.length - 1).split('/') : [];
        let at = top;
        for (const name of folders) {
          let next = at.folders.find((f) => f.name === name);
          if (!next) { next = { id: `builtin/${name}`, name, folders: [], structures: [] }; at.folders.push(next); }
          at = next;
        }
        at.structures.push({ ...s, id: `builtin:${s.path}`, paid: s.paid_places });
      }
      return top;
    }

    async function newCategory() {
      const name = await promptDialog({ title: 'New Category', label: 'Name', value: 'New Category', okLabel: 'Create', validate: nameProblem });
      if (name) await act(() => edit({ action: 'new_category', selected: currentFolder(), name: name.trim() }));
    }
    async function newItem() {
      const made = kind === 'structures' ? await editStructure(null) : await editRange(null);
      if (!made) return;
      await act(() => edit(kind === 'structures' ? { action: 'add', selected: currentFolder(), structure: made } : { action: 'add', selected: currentFolder(), name: made.name, range: made.range }));
    }
    /** library_edit has no "replace": the changed item is added, moved to the place of the old one, and the old one deleted. */
    async function editItem() {
      if (!selected || selected.readOnly) return null;
      if (selected.folder) return rename();
      const old = selected;
      const made = kind === 'structures' ? await editStructure(old) : await editRange(old);
      if (!made) return null;
      const folder = parentOf(old.id);
      const added = await edit(kind === 'structures' ? { action: 'add', selected: folder, structure: made } : { action: 'add', selected: folder, name: made.name, range: made.range });
      await edit({ action: 'move', items: [added.created], target: old.id, position: 'before' });
      const index = Number(old.id.slice(old.id.indexOf('#') + 1));
      const result = await edit({ action: 'delete', items: [`${folder}#${index + 1}`] });
      return { ...result, created: old.id };
    }
    async function rename() {
      if (!selected || selected.readOnly || selected.root) return null;
      const id = selected.id;
      const name = await promptDialog({ title: `Rename ${selected.name}`, label: 'Name', value: selected.name, okLabel: 'Rename', validate: nameProblem });
      if (!name || name.trim() === selected.name) return null;
      const result = await edit({ action: 'rename', selected: id, name: name.trim() });
      return { ...result, created: id };
    }
    async function remove() {
      const items = targets();
      if (!items.length) return null;
      const names = items.map((id) => find(id)?.name).filter(Boolean);
      const what = names.length === 1 ? `"${names[0]}"` : `${names.length} entries`;
      if (!(await confirmDialog(`Delete ${what}? A category is deleted with everything in it.`, { title: 'Delete', okLabel: 'Delete', danger: true }))) return null;
      marked.clear();
      return edit({ action: 'delete', items });
    }
    async function copy(cut) {
      const items = targets();
      if (!items.length) return null;
      const result = await edit({ action: cut ? 'cut' : 'copy', items });
      clipboard = result.clipboard || '';
      if (cut) marked.clear();
      await copyText(clipboard);
      status.textContent = `${items.length} ${items.length === 1 ? 'entry' : 'entries'} ${cut ? 'cut' : 'copied'}; Paste puts ${items.length === 1 ? 'it' : 'them'} into the selected category.`;
      return result;
    }
    async function paste() {
      let text = clipboard;
      if (!text) {
        try { text = await navigator.clipboard.readText(); } catch { text = ''; }
      }
      if (!text) throw new Error(kind === 'ranges' ? 'Nothing to paste: copy a saved range here first, or a range in HRC notation.' : 'Nothing to paste: copy a structure or a category here first.');
      return edit({ action: 'paste', selected: currentFolder(), text });
    }
    /** Moves the selection one place up or down among its siblings: drag and drop for the keyboard. */
    async function nudge(by) {
      if (!selected || selected.readOnly || selected.root) return null;
      const id = selected.id;
      const parent = find(parentOf(id));
      const siblings = kidsOf({ ...parent, raw: parent.raw }).filter((k) => k.folder === selected.folder);
      const at = siblings.findIndex((k) => k.id === id);
      const other = siblings[at + by];
      if (!other) return null;
      const result = await edit({ action: 'move', items: [id], target: other.id, position: by < 0 ? 'before' : 'after' });
      return { ...result, created: other.id };
    }
    async function moveTo() {
      const items = targets();
      if (!items.length) return null;
      const folders = [];
      const walk = (node, depth) => {
        folders.push([node.id, `${'  '.repeat(depth)}${node.name}`]);
        for (const kid of kidsOf(node)) if (kid.folder && !items.includes(kid.id)) walk(kid, depth + 1);
      };
      walk(wrap(custom, false, 'Custom'), 0);
      const select = h('select', { size: Math.min(12, Math.max(4, folders.length)), class: 'library-folders' }, folders.map(([id, text]) => h('option', { value: id }, text)));
      select.value = '';
      const target = await openModal({ title: 'Move to category', width: 420, body: field('Category', select), buttons: [{ label: 'Cancel', value: null }, { label: 'Move', primary: true, onClick: () => select.value }] }).result;
      if (target == null) return null;
      marked.clear();
      return edit({ action: 'move', items, target, position: 'on' });
    }
    async function importFile() {
      const picked = await pickFile({ title: `Import ${K.Item}s`, filters: K.filters, multiple: kind === 'structures' });
      if (!picked) return null;
      const from = [].concat(picked);
      const result = await edit({ action: 'import', from });
      toast(result?.message || `Imported ${from.map((p) => splitPath(p).name).join(', ')}`);
      return result;
    }
    async function exportFile() {
      const items = targets();
      const args = { action: 'export', items };
      if (items.length > 1) {
        const name = await promptDialog({ title: `Export ${K.Item}s`, label: `Name of the folder the ${items.length} entries are put under`, value: 'Custom Folder', okLabel: 'Next', validate: nameProblem });
        if (!name) return null;
        args.name = name.trim();
        if (kind === 'structures') args.gather = true;
      }
      const to = await pickFile({ mode: 'save', title: items.length ? `Export Selected ${K.Item}s` : `Export all ${K.items}`, filters: K.filters, name: K.exportName });
      if (!to) return null;
      await edit({ ...args, to });
      toast(`Exported ${items.length ? `${items.length} ${items.length === 1 ? 'entry' : 'entries'}` : `every ${K.item}`} to ${to}`);
      return null;
    }
    async function save() {
      const result = await edit({ action: 'save' });
      status.textContent = `Saved ${file}.`;
      toast(`Saved ${splitPath(file).name}`);
      return result;
    }

    // ---- buttons, menu, keys ----
    const COMMANDS = [
      ['New Category', '', newCategory, () => true],
      [`New ${K.Item}`, '', newItem, () => true],
      ['Edit', 'Enter', editItem, () => !!selected && !selected.readOnly && !selected.root],
      ['Rename', 'F2', rename, () => !!selected && !selected.readOnly && !selected.root],
      ['Delete', 'Delete', remove, () => targets().length > 0],
      'separator',
      ['Copy', 'Ctrl+C', () => copy(false), () => targets().length > 0],
      ['Cut', 'Ctrl+X', () => copy(true), () => targets().length > 0],
      ['Paste', 'Ctrl+V', paste, () => true],
      'separator',
      ['Move up', 'Alt+↑', () => nudge(-1), () => !!selected && !selected.readOnly && !selected.root],
      ['Move down', 'Alt+↓', () => nudge(1), () => !!selected && !selected.readOnly && !selected.root],
      ['Move to...', '', moveTo, () => targets().length > 0],
      'separator',
      [`Import ${K.Item}s...`, '', importFile, () => true],
      [() => (targets().length ? `Export Selected ${K.Item}s...` : `Export all ${K.items}...`), '', exportFile, () => true],
      ['Save', 'Ctrl+S', save, () => true],
    ];
    const label = (c) => (typeof c[0] === 'function' ? c[0]() : c[0]);
    const menuItems = () => COMMANDS.map((c) => (c === 'separator' ? c : { label: label(c), keys: c[1], disabled: !c[3](), onSelect: () => act(c[2]) }));
    const buttons = h('div', { class: 'tool-row library-buttons', role: 'toolbar', 'aria-label': `${K.title} commands` });
    function drawButtons() {
      clear(buttons).append(...COMMANDS.map((c) => (c === 'separator' ? h('span', { class: 'toolbar-gap' })
        : h('button', { type: 'button', class: 'small', disabled: !c[3](), title: c[1] || null, onclick: () => act(c[2]) }, label(c)))));
    }

    const panel = h('div', { class: 'library-tree tree-scroll' }, tree.el);
    panel.addEventListener('keydown', (e) => {
      const ctrl = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      const hit = e.key === 'F2' ? rename : e.key === 'Delete' ? remove
        : ctrl && key === 'c' ? () => copy(false) : ctrl && key === 'x' ? () => copy(true) : ctrl && key === 'v' ? paste
          : e.altKey && e.key === 'ArrowUp' ? () => nudge(-1) : e.altKey && e.key === 'ArrowDown' ? () => nudge(1)
            : e.key === ' ' ? () => { if (selected && !selected.readOnly && !selected.root) { if (marked.has(selected.id)) marked.delete(selected.id); else marked.add(selected.id); tree.refresh(); drawButtons(); } return null; } : null;
      if (!hit) return;
      e.preventDefault();
      e.stopPropagation();
      act(hit);
    }, true);
    root.addEventListener('keydown', (e) => {
      const ctrl = e.ctrlKey || e.metaKey;
      if (ctrl && e.key.toLowerCase() === 'f') { e.preventDefault(); e.stopPropagation(); filter.focus(); filter.select(); }
      if (ctrl && !e.altKey && e.key.toLowerCase() === 's') { e.preventDefault(); e.stopPropagation(); act(save); }
    });

    // ---- drag and drop: rows are made draggable as the mouse goes down on them ----
    let dragging = null;
    const nodeAt = (target) => lookup(target.closest?.('tr[data-key]')?.dataset.key);
    const dropPosition = (e, node) => {
      const box = e.target.closest('tr').getBoundingClientRect();
      const y = (e.clientY - box.top) / box.height;
      if (node.root) return 'on';
      if (node.folder) return y < 0.25 ? 'before' : y > 0.75 ? 'after' : 'on';
      return y < 0.5 ? 'before' : 'after';
    };
    const clearDrop = () => { for (const tr of panel.querySelectorAll('.drop-on, .drop-before, .drop-after')) tr.classList.remove('drop-on', 'drop-before', 'drop-after'); };
    panel.addEventListener('mousedown', (e) => {
      const tr = e.target.closest?.('tr[data-key]');
      const node = tr && lookup(tr.dataset.key);
      if (tr && node && !node.readOnly && !node.root && e.target.tagName !== 'INPUT') tr.draggable = true;
    });
    panel.addEventListener('dragstart', (e) => {
      const node = nodeAt(e.target);
      if (!node || node.readOnly || node.root) return e.preventDefault();
      dragging = marked.has(node.id) ? [...marked] : [node.id];
      e.dataTransfer.effectAllowed = 'move';
      e.dataTransfer.setData('text/plain', node.name);
      return undefined;
    });
    panel.addEventListener('dragover', (e) => {
      const node = dragging && nodeAt(e.target);
      clearDrop();
      if (!node || node.readOnly || dragging.some((id) => node.id === id || node.id.startsWith(`${id}.`) || node.id.startsWith(`${id}#`))) return;
      e.preventDefault();
      e.target.closest('tr').classList.add(`drop-${dropPosition(e, node)}`);
    });
    panel.addEventListener('dragleave', clearDrop);
    panel.addEventListener('dragend', () => { dragging = null; clearDrop(); });
    panel.addEventListener('drop', (e) => {
      const node = dragging && nodeAt(e.target);
      const items = dragging;
      dragging = null;
      clearDrop();
      if (!node || node.readOnly) return;
      e.preventDefault();
      const position = dropPosition(e, node);
      marked.clear();
      act(() => edit({ action: 'move', items, target: node.id, position }));
    });

    // ---- the selected entry ----
    let detailSequence = 0;
    async function drawDetail() {
      const mine = ++detailSequence;
      clear(detail);
      const node = selected;
      if (!node) {
        detail.append(h('p', { class: 'hint' }, `Select a ${K.item} or a category. Double-click or Enter edits a ${K.item}; the Mark column chooses several entries for Delete, Copy, Cut, Move to and Export.`));
        return;
      }
      if (node.folder) {
        const count = (n) => (n.raw[K.items] || []).length + (n.raw.folders || []).reduce((a, f) => a + count({ raw: f }), 0);
        detail.append(h('h3', null, node.name), h('p', { class: 'hint' }, `Category with ${count(node)} ${K.items}${node.readOnly ? '. Built-in structures cannot be changed; copy one into Custom with "Copy to Custom".' : '.'}`));
        return;
      }
      detail.append(h('h3', null, node.name));
      if (kind === 'ranges') {
        const grid = createGrid({ label: `Hands of ${node.name}` });
        const info = h('p', { class: 'range-info' });
        const warnings = createRangeWarnings();
        detail.append(h('p', { class: 'mono library-range' }, node.range), warnings.el, info, grid.el,
          h('div', { class: 'tool-row' }, h('button', { type: 'button', class: 'small', onclick: async () => toast((await copyText(node.range)) ? 'Range copied' : 'The browser refused to copy', 'info') }, 'Copy range as text')));
        try {
          const result = await run('range', { range: node.range });
          if (mine !== detailSequence) return;
          info.textContent = `${pct(result.fraction)} of hands, ${plain(result.combos, 1)} combos`;
          warnings.show(result);
          grid.paint((i) => {
            const w = result.hands[CLASS_NAMES[i]] || 0;
            return w > 0 ? { fraction: w, color: 'var(--range-fill)', on: 'var(--on-series-1)', describe: `${CLASS_NAMES[i]}: weight ${pct(w)}` } : null;
          });
        } catch (e) {
          info.textContent = e.message;
        }
        return;
      }
      const payouts = node.payouts || [];
      const total = payouts.reduce((a, b) => a + b, 0);
      const s = node.structure || {};
      const facts = [`${payouts.length} place${payouts.length === 1 ? '' : 's'} paid`, `${plain(total, 2)} in regular prizes`];
      if (node.bounty_type === 'ko') facts.push(`KO bounty ${plain(node.bounty ?? s.bounty ?? 0, 2)}`);
      if (node.bounty_type === 'pko') facts.push(`PKO, ${plain((node.progressive_factor ?? s.progressiveFactor ?? 0.5) * 100, 0)}% paid out`);
      if (node.chips ?? s.chips) facts.push(`${plain(node.chips ?? s.chips, 0)} chips in play`);
      detail.append(h('p', { class: 'hint' }, facts.join(', ') + (node.problem ? `. ${node.problem}` : '.')),
        h('div', { class: 'table-wrap library-prizes' }, h('table', { class: 'data' },
          h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Place'), h('th', { scope: 'col', class: 'numeric' }, 'Prize'), h('th', { scope: 'col', class: 'numeric' }, 'Share'))),
          h('tbody', null, payouts.map((p, i) => h('tr', null, h('th', { scope: 'row' }, String(i + 1)), h('td', { class: 'numeric' }, plain(p, 2)), h('td', { class: 'numeric' }, total > 0 ? pct(p / total) : '')))))),
        h('div', { class: 'tool-row' },
          node.readOnly ? h('button', {
            type: 'button', class: 'small', title: 'Add this built-in structure to the selected custom category',
            onclick: () => act(async () => {
              const made = await run('structure', { structure: node.path, name: node.name });
              return edit({ action: 'add', selected: '', structure: made.structure });
            }),
          }, 'Copy to Custom') : h('button', { type: 'button', class: 'small', onclick: () => act(editItem) }, 'Edit...'),
          h('button', { type: 'button', class: 'small', onclick: async () => toast((await copyText(payouts.join(', '))) ? 'Prizes copied' : 'The browser refused to copy') }, 'Copy prizes')));
    }

    filter.addEventListener('input', debounce(redraw, 120));
    const filterId = uid('lib');
    filter.id = filterId;
    root.append(h('div', { class: 'panel library' },
      h('div', { class: 'panel-head' }, h('h2', null, K.title), h('span', { class: 'spacer' }), h('label', { class: 'offscreen', for: filterId }, 'Filter'), filter),
      where, buttons, error,
      h('div', { class: 'library-main' }, panel, detail),
      h('p', { class: 'hint library-status' }, status),
      h('p', { class: 'hint' }, 'Every change is written to the library file at once; Save rewrites it in HRC\'s form. Drag entries onto a category or between entries to move them; with the keyboard use Alt+Up, Alt+Down and "Move to...". Space marks the selected entry.')));
    drawButtons();
    drawDetail();
    load();
  };
}
