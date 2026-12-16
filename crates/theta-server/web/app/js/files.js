// theta app: the Save and Open dialogs of the preflop and postflop pages, and the recent files.
//
// Save writes theta's own format (.theta) by default: smaller and faster to open than HRC's
// .hrcz or Pio's .cfr, exact with precision f32, or about 3x smaller again with strategy16 (the
// average strategies in 16 bits, for viewing). The other format of each page stays one click
// away: .hrcz (HRC) for a preflop hand, .cfr (Pio) for a postflop tree.
// Open takes any of .theta, .hrcz, .hrcv (HRC's viewer save) and .cfr; a file of the other page
// opens there (open() routes it). Paths are on the machine that runs theta-server; a bare name is
// in the theta folder.

import { run, fs, joinPath, splitPath } from './api.js';
import { h, clear, field, segmented, dialog, store, toast } from './ui.js';
import { seatLabels } from './spot.js';

const FORMATS = {
  preflop: [
    ['theta', 'theta (.theta)', 'theta\'s own format: the whole hand, about a quarter of the size of a .hrcz, opens a node without reading the rest.'],
    ['hrcz', 'HRC (.hrcz)', 'HRC\'s complete save: opens in HRC; about 4x larger.'],
  ],
  postflop: [
    ['theta', 'theta (.theta)', 'theta\'s own format: the settings, every regret and strategy sum and the locks; exact, can be solved further.'],
    ['cfr', 'Pio (.cfr)', 'PioSOLVER\'s format (strategies in 16 bits) with the settings beside it (<file>.theta.json).'],
  ],
};

export const OPEN_EXTS = ['theta', 'hrcz', 'hrcv', 'cfr', 'json'];

// ---------- recent files (this browser) ----------

const KEY = 'app.recent';

export const recent = {
  list: () => store.get(KEY, []),
  add(entry) {
    const list = recent.list().filter((e) => e.path !== entry.path);
    list.unshift({ ...entry, at: Date.now() });
    store.set(KEY, list.slice(0, 12));
  },
  remove(path) { store.set(KEY, recent.list().filter((e) => e.path !== path)); },
};

/** A path the user typed: absolute as it is, a bare name in the theta folder. */
export async function fileIn(name) {
  const info = await fs.info();
  return /^(\/|[A-Za-z]:)/.test(name) ? name : joinPath(info.workspace, name, info.separator);
}

const extOf = (path) => splitPath(path).ext.toLowerCase();

/**
 * The Save dialog of a page (`kind` "preflop" or "postflop"): file name, format (.theta by
 * default) and, for .theta, the precision. Resolves to { path, format, precision } or null.
 */
export async function saveDialog({ kind, name, title = 'Save', note = null }) {
  const formats = FORMATS[kind];
  let format = store.get(`app.saveFormat.${kind}`, 'theta');
  if (!formats.some(([id]) => id === format)) format = 'theta';
  let precision = store.get('app.savePrecision', 'f32');
  const base = name.replace(/\.[A-Za-z0-9]+$/, '');
  const input = h('input', { type: 'text', class: 'mono', value: `${base}.${format}`, spellcheck: 'false', autocomplete: 'off' });
  const hint = h('p', { class: 'small muted' });
  const precRow = h('div');
  const precSeg = segmented([['f32', 'Exact (f32)', 'Every regret and strategy sum: exact, can be solved further'], ['strategy16', 'Small (strategy16)', 'The average strategies in 16 bits: about a third of the size, for viewing']], precision, (v) => { precision = v; sync(); }, { label: 'Precision' });
  const precHint = h('small', { class: 'fld-h' });
  precRow.append(field('Precision', precSeg), precHint);
  const fmtSeg = segmented(formats.map(([id, label]) => [id, label]), format, (v) => {
    format = v;
    input.value = input.value.replace(/\.[A-Za-z0-9]+$/, '') + `.${v}`;
    sync();
  }, { label: 'Format' });
  function sync() {
    clear(hint, formats.find(([id]) => id === format)[2]);
    precRow.hidden = format !== 'theta';
    clear(precHint, precision === 'f32' ? 'Exact: continue solving after opening it.' : 'For viewing: strategies within 1/65535, about a third of the size; solving on starts from them.');
  }
  sync();
  const ok = await dialog({
    title,
    body: [field('Format', fmtSeg), hint, field('File (a bare name is in the theta folder)', input), precRow, note ? h('p', { class: 'small muted' }, note) : null],
    buttons: [['Cancel', null], ['Save', true, 'primary']],
  });
  if (!ok || !input.value.trim()) return null;
  store.set(`app.saveFormat.${kind}`, format);
  if (format === 'theta') store.set('app.savePrecision', precision);
  let path = await fileIn(input.value.trim());
  if (!extOf(path)) path += `.${format}`;
  return { path, format: extOf(path), precision: extOf(path) === 'theta' ? precision : null };
}

/**
 * The Open dialog: a path, or a recent file. Resolves to the path or null. Every format either
 * page reads is accepted here; open() sends it to its page.
 */
export async function openDialog({ kind }) {
  const input = h('input', { type: 'text', class: 'mono', placeholder: kind === 'postflop' ? 'postflop/Kh7d2c.theta' : 'hands/final-table.theta', spellcheck: 'false', autocomplete: 'off' });
  let chosen = null;
  const list = recent.list();
  const rows = list.length
    ? h('div', { class: 'recent-list', role: 'listbox', 'aria-label': 'Recent files' }, list.map((e) => h('button', {
      type: 'button', class: 'recent-item', role: 'option', title: e.path,
      onclick: () => { input.value = e.path; chosen = e.path; input.focus(); },
    }, h('span', { class: 'recent-k' }, e.kind === 'postflop' ? 'Postflop' : e.kind === 'multiway' ? 'Multiway' : 'Preflop'), h('span', { class: 'recent-n mono' }, splitPath(e.path).name), h('span', { class: 'recent-f faint small' }, e.format || extOf(e.path)))))
    : h('p', { class: 'small muted' }, 'Files you save or open are listed here.');
  const ok = await dialog({
    title: 'Open',
    body: [
      field('File (a bare name is in the theta folder)', input),
      h('p', { class: 'small muted' }, 'theta (.theta), HRC (.hrcz complete, .hrcv viewer) and Pio (.cfr) files; a preflop hand opens on the Preflop page, a postflop tree on the Postflop page.'),
      h('div', { class: 'sec-t' }, 'Recent'), rows,
    ],
    buttons: [['Cancel', null], ['Open', true, 'primary']],
  });
  if (!ok) return null;
  const typed = input.value.trim() || chosen;
  if (!typed) return null;
  const path = await fileIn(typed);
  if (!OPEN_EXTS.includes(extOf(path))) {
    toast(`Open a .theta, .hrcz, .hrcv or .cfr file (${splitPath(path).name})`, 'error');
    return null;
  }
  return path;
}

/**
 * Which page a file belongs to: "preflop" (.hrcz, .hrcv, .json, a preflop .theta), "postflop"
 * (.cfr, a heads-up postflop .theta) or "multiway" (a multiway .theta, read with
 * postflop_load_multiway; the app has no multiway page yet).
 */
export async function kindOf(path) {
  const ext = extOf(path);
  if (ext === 'cfr') return 'postflop';
  if (ext !== 'theta') return 'preflop';
  try {
    await run('hand_config', { path });
    return 'preflop';
  } catch (e) {
    const m = e.message || '';
    if (/multiway/.test(m)) return 'multiway';
    return 'postflop';
  }
}

/** Opens a file on its page: the page itself calls `here(path)` when it is its kind. */
export async function routeOpen(path, page, here) {
  const kind = await kindOf(path);
  if (kind === 'multiway') {
    toast('A multiway game: open it with postflop_load_multiway (theta call, MCP or HTTP); the app has no multiway page yet.', 'error');
    return;
  }
  if (kind === page) { await here(path); return; }
  store.set('app.pendingOpen', { path, kind });
  location.hash = `#/${kind}`;
}

/** A file another page asked this page to open (routeOpen), taken once. */
export function pendingOpen(kind) {
  const p = store.get('app.pendingOpen', null);
  if (!p || p.kind !== kind) return null;
  store.set('app.pendingOpen', null);
  return p.path;
}

// ---------- opening a preflop hand (moved from Studio) ----------

/** A spot made from nash arguments alone (a file that is not one of ours). */
export function spotFromArgs(args, name, path) {
  const model = args.equity?.model || 'chip_ev';
  const payouts = args.equity?.payouts || [];
  const flat = payouts.length > 1 && payouts.every((p) => p === payouts[0]);
  const bounties = args.equity?.bounty?.bounties || [];
  return {
    kind: model === 'chip_ev' ? 'cash' : 'tournament', name, args, file: path,
    engine: args.engine === 'monte_carlo' ? 'monte_carlo' : 'enumerated',
    iterations: args.engine === 'monte_carlo' ? 10_000_000 : 300,
    seats: seatLabels(args.stacks.length), bb: args.big_blind,
    model: model === 'chip_ev' ? 'chip' : model === 'fgs' ? 'fgs' : flat ? 'satellite' : 'icm',
    form: flat ? { satValue: payouts[0] } : null,
    prizePool: model === 'chip_ev' ? null : payouts.reduce((a, b) => a + b, 0) + bounties.reduce((a, b) => a + b, 0),
  };
}

/** Opens a file: a solved hand shows its results, a spot setup opens in its form. */
export async function openFile(path, { openSpot, startSolve, entry }) {
  const { ext, stem } = splitPath(path);
  if (ext === 'hrcz' || ext === 'theta' || ext === 'hrcv') {
    const cfg = await run('hand_config', { path });
    const spot = spotFromArgs(cfg.nash, entry?.name || stem, path);
    spot.engine = 'monte_carlo';
    spot.open = path;
    if (entry?.form) spot.form = entry.form;
    startSolve(spot);
    return;
  }
  if (ext === 'json') {
    if (entry?.form) {
      openSpot(entry.kind, entry.form);
      return;
    }
    const cfg = await run('hand_config', { path });
    const spot = spotFromArgs(cfg.nash, stem, path);
    startSolve(spot);
    return;
  }
  throw new Error('Open a solved hand (.theta, .hrcz, .hrcv) or a spot (.json).');
}
