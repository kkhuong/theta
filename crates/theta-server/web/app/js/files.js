// theta app: the Save and Open dialogs of the preflop and postflop pages, and the recent files.
//
// Save writes theta's own format (.theta) by default: smaller and faster to open than HRC's
// .hrcz, exact with precision f32, or about 3x smaller again with strategy16 (the
// average strategies in 16 bits, for viewing). HRC's .hrcz stays one click away for a
// preflop hand. PioSOLVER's .cfr is parked (docs/reference/cfr-parked.md): not offered, and a typed or dropped one is refused by the server in its words.
// Open takes any of .theta, .hrcz and .hrcv (HRC's viewer save); a file of the other page
// opens there (open() routes it). Paths are on the machine that runs theta-website; a bare name is
// in the theta folder.
//
// In the desktop app (desktop.js) Save and Open are the system's own panels: theta's choices (format,
// precision) come first in a small sheet, then the panel names the file; saved and opened files are
// the app's recent files (File > Open Recent, the Start page), and finished solves are saved on their
// own into the Sims folder (autosave()). In a browser the in-page dialogs below stay.

import { UNTIL_SETTLED, SOLVER } from './defaults.js';
import { run, fs, joinPath, splitPath } from './api.js';
import { h, askToReplace, clear, field, named, segmented, dialog, store, toast } from './ui.js';
import { about, Problem } from './problem.js';
import { gameKind } from './spot.js';
import { seatLabels } from './positions.js';
import { fileBrowser, downloadWhenWritten } from './filebrowser.js';
import * as desktop from './desktop.js';

const FORMATS = {
  preflop: [
    ['theta', 'theta (.theta)', 'theta\'s own format: the whole hand, about a quarter of the size of a .hrcz, opens a node without reading the rest.'],
    ['hrcz', 'HRC (.hrcz)', 'HRC\'s complete save: opens in HRC; about 4x larger.'],
  ],
  // A push/fold or other enumerated solve: HRC's format has no place for its results.
  preflop_exact: [
    ['theta', 'theta (.theta)', 'The whole solve: opens at once with the same numbers and can be solved further.'],
    ['json', 'Setup (.json)', 'Only the setup (HRC\'s hand config): opening it solves the spot again.'],
  ],
  postflop: [
    ['theta', 'theta (.theta)', 'theta\'s own format: the settings, every regret and strategy sum and the locks; exact, can be solved further.'],
  ],
  multiway: [['theta', 'theta (.theta)', 'theta\'s own format: the settings, every regret and strategy sum and the nodelocks; exact, can be solved further.']],
  setup: [['json', 'Setup (.json)', 'The spot\'s settings (HRC\'s hand config): opens in the form, solves again.']],
};
/** Kinds whose .theta files have a precision (Exact or Small). */
const WITH_PRECISION = ['preflop', 'postflop', 'multiway'];

export const OPEN_EXTS = ['theta', 'hrcz', 'hrcv', 'json'];

// ---------- recent files (this browser) ----------

const KEY = 'app.recent';

export const recent = {
  list: () => store.get(KEY, []),
  add(entry) {
    const list = recent.list().filter((e) => e.path !== entry.path);
    list.unshift({ ...entry, at: Date.now() });
    store.set(KEY, list.slice(0, 12));
    // The desktop app keeps its own list (Open Recent, the Start page), across runs.
    desktop.noteRecent({ path: entry.path, kind: entry.kind || '', detail: detailOf(entry) });
  },
  remove(path) {
    store.set(KEY, recent.list().filter((e) => e.path !== path));
    return desktop.isDesktop() ? desktop.forgetRecent(path).catch(() => {}) : Promise.resolve();
  },
  /** A file that was renamed or moved stays on the list under its new name. */
  moved(path, to) {
    const entry = recent.list().find((e) => e.path === path);
    recent.remove(path);
    if (entry) store.set(KEY, [{ ...entry, path: to }, ...recent.list()]);
  },
  /** The list to show: the desktop app's (kept by the shell), else this browser's. No reports: they are not opened from files for now. */
  async shown() {
    if (!desktop.isDesktop()) return recent.list().filter((e) => e.kind !== 'report');
    return (await desktop.recentFiles().catch(() => [])).map((e) => ({ path: e.path, kind: e.kind, format: e.detail, at: e.at * 1000 }));
  },
};

/** The line under a recent file's name: the format and the precision ("theta Exact", "HRC"). */
function detailOf(entry) {
  const f = String(entry.format || '');
  if (/strategy16/.test(f)) return 'theta Small';
  if (/theta/.test(f)) return 'theta Exact';
  return { hrcz: 'HRC', hrcv: 'HRC viewer', json: 'Setup' }[f] || f;
}

const FORMAT_LABEL = { theta: 'theta (.theta)', hrcz: 'HRC (.hrcz)', json: 'Setup (.json)' };

/**
 * The desktop app's Save: theta's choices first (Format when the kind has two, Precision for .theta),
 * then the system's Save panel. `format` given (Export): no format choice. Resolves like saveDialog.
 */
async function desktopSave({ kind, name, title, format: fixed = null }) {
  const formats = (FORMATS[kind] || [['theta']]).map(([id]) => id);
  let format = fixed || store.get(`app.saveFormat.${kind}`, formats[0]);
  if (!formats.includes(format)) format = formats[0];
  let precision = store.get('app.savePrecision', 'f32');
  const choose = !fixed && formats.length > 1;
  const precise = WITH_PRECISION.includes(kind);
  if (choose || (format === 'theta' && precise)) {
    const precRow = h('div');
    const precSeg = segmented([['f32', 'Exact', 'The same numbers; can keep solving'], ['strategy16', 'Small', 'Strategies only, several times smaller']], precision, (v) => { precision = v; }, { label: 'Precision' });
    precRow.append(field('Precision', precSeg));
    const fmtSeg = choose ? segmented(formats.map((id) => [id, FORMAT_LABEL[id]]), format, (v) => { format = v; precRow.hidden = v !== 'theta'; }, { label: 'Format' }) : null;
    precRow.hidden = format !== 'theta';
    const ok = await dialog({ title, width: 440, body: [fmtSeg ? field('Format', fmtSeg) : null, precRow], buttons: [['Cancel', null], ['Save…', true, 'primary']] });
    if (!ok) return null;
  }
  const picked = await desktop.savePanel({ kind: kind.split('_')[0], format, name: splitPath(name).name || name, title });
  if (!picked) return null;
  const { path, asked } = picked;
  if (!fixed) store.set(`app.saveFormat.${kind}`, format);
  if (format === 'theta' && precise) store.set('app.savePrecision', precision);
  return { path, format, precision: format === 'theta' && precise ? precision : null, download: false, overwrite: asked };
}

/**
 * Saves a finished solve on its own (desktop app only): into `path` when the solve has its autosave
 * file already, else a new file in the Sims folder. `write(path)` writes it. Resolves to the path, or
 * null in a browser or when it failed (the solve stays on screen, unsaved).
 */
export async function autosave({ kind, name, path = null, write, detail = 'theta Exact' }) {
  if (!desktop.isDesktop()) return null;
  try {
    const target = path || await desktop.autosavePath({ kind, format: 'theta', name });
    await write(target);
    desktop.noteRecent({ path: target, kind, detail });
    return target;
  } catch (e) {
    toast(about('Not saved to the Sims folder', e), 'error');
    return null;
  }
}

/** A path the user typed: absolute as it is, a bare name in the theta folder. */
export async function fileIn(name) {
  const info = await fs.info();
  return /^(\/|[A-Za-z]:)/.test(name) ? name : joinPath(info.workspace, name, info.separator);
}

/** The same for a file that will be written: its folder is made where it is missing. A new theta folder has none of its own, and the
 *  suggested names have one ("postflop/Kh7d2c", "hands/Final table"). A folder that cannot be made is said by the save. */
export async function fileOut(name) {
  const path = await fileIn(name);
  const { dir } = splitPath(path);
  if (dir) await fs.mkdir(dir).catch(() => {});
  return path;
}

const extOf = (path) => splitPath(path).ext.toLowerCase();
/** The endings of files Theta writes. In "BTN vs BB 12.5bb" nothing is one: ".5bb" is part of the name. */
const ENDINGS = [...new Set(Object.values(FORMATS).flat().map(([id]) => id))];
/** A file's name without such an ending. */
const bare = (name) => (ENDINGS.includes(extOf(name)) ? name.slice(0, name.lastIndexOf('.')) : name);

/**
 * The Save dialog of a page (`kind` "preflop" or "postflop"): format (.theta by default), the
 * folder (a browser of the theta folder: New folder, Upload), the file name and, for .theta, the
 * precision; asks before replacing a file; "Also download a copy" sends the file to this computer
 * once the page has written it. `write({ path, format, precision, download, overwrite })` writes the file; refused, the dialog stays with what was typed. Resolves to the
 * same or null. `overwrite`: the person said here that the one there goes (false: none was there, and one that is by then is asked about).
 */
export async function saveDialog({ kind, name, title = 'Save', note = null, format: fixed = null, write }) {
  if (desktop.isDesktop()) {
    const target = await desktopSave({ kind, name, title, format: fixed });
    if (target) await write(target);
    return target;
  }
  const formats = fixed ? FORMATS[kind].filter(([id]) => id === fixed) : FORMATS[kind];
  let format = store.get(`app.saveFormat.${kind}`, formats[0][0]);
  if (!formats.some(([id]) => id === format)) format = formats[0][0];
  let precision = store.get('app.savePrecision', 'f32');
  const info = await fs.info();
  // The default name may carry a folder ("hands/x"): start the browser there when it exists.
  let base = bare(name);
  let start = store.get('app.lastDir', null);
  const sub = splitPath(base);
  if (sub.dir && !/^(\/|[A-Za-z]:)/.test(base)) {
    const d = joinPath(info.workspace, sub.dir, info.separator);
    try { if ((await fs.stat(d)).exists) { start = d; base = sub.name; } } catch { /* keep the relative name */ }
  }
  const input = h('input', { type: 'text', class: 'mono', value: `${base}.${format}`, spellcheck: 'false', autocomplete: 'off', 'aria-label': 'File name' });
  const hint = h('p', { class: 'small muted' });
  const precRow = h('div');
  const precSeg = segmented([['f32', 'Exact', 'Every regret and strategy sum: exact, can be solved further'], ['strategy16', 'Small', 'The average strategies in 16 bits: about a third of the size, for viewing']], precision, (v) => { precision = v; sync(); }, { label: 'Precision' });
  const precHint = h('small', { class: 'fld-h' });
  precRow.append(field('Precision', precSeg), precHint);
  const fmtSeg = segmented(formats.map(([id, label]) => [id, label]), format, (v) => {
    format = v;
    input.value = `${bare(input.value)}.${v}`;
    sync();
  }, { label: 'Format' });
  const fb = fileBrowser({ start, exts: formats.map(([id]) => id), onFile: (e) => { input.value = e.name; } });
  const dl = h('input', { type: 'checkbox', checked: store.get('app.saveDownload', false) });
  function sync() {
    clear(hint, formats.find(([id]) => id === format)[2]);
    precRow.hidden = format !== 'theta' || !WITH_PRECISION.includes(kind);
    clear(precHint, precision === 'f32' ? 'Exact: continue solving after opening it.' : 'For viewing: strategies within 1/65535, about a third of the size; solving on starts from them.');
  }
  sync();
  let target = null;
  /** Writes the file named in the dialog; throws why not, for the dialog to say. */
  async function save() {
    const typed = input.value.trim();
    if (!typed) throw new Problem('The file has no name.', { fix: 'Enter one.', field: 'file' });
    const full = /^(\/|[A-Za-z]:)/.test(typed) ? typed : joinPath(fb.dir || info.workspace, typed, info.separator);
    const path = formats.some(([id]) => id === extOf(full)) ? full : `${full}.${format}`;
    // The pages' own solves are cleared from here (the server refuses it too, for the desktop's own Save panel and other programs).
    if (info.open && `${path}${info.separator}`.startsWith(`${info.open}${info.separator}`)) throw new Problem(`${info.open} is Theta's own folder for solves nobody saved, and it is cleared.`, { fix: 'Choose another folder.', field: 'file' });
    // (Outside the folder: the server says so when it is written.)
    const exists = await fs.stat(path).then((s) => !!s.exists, () => false);
    if (exists && !await askToReplace(`${splitPath(path).name} exists already.`, 'Choose another name')) throw new Problem(`${splitPath(path).name} exists already.`, { fix: 'Choose another name.', field: 'file' });
    const precise = extOf(path) === 'theta' && WITH_PRECISION.includes(kind);
    const to = { path, format: extOf(path), precision: precise ? precision : null, download: dl.checked, overwrite: exists };
    if (!exists) await fileOut(path);
    const asked = Date.now() / 1000 - 1;
    await write(to);
    store.set(`app.saveFormat.${kind}`, format);
    if (precise) store.set('app.savePrecision', precision);
    store.set('app.saveDownload', dl.checked);
    if (dl.checked) downloadWhenWritten(path, asked);
    target = to;
  }
  await dialog({
    title,
    width: 640,
    dirty: true, // the name typed: a click outside asks first
    body: [field('Format', fmtSeg), hint, h('div', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Folder'), fb.el), named('file', field('File name (in the folder above, or a full path)', input)), precRow,
      h('label', { class: 'chk small' }, dl, ' Also download a copy to this computer'),
      note ? h('p', { class: 'small muted' }, note) : null],
    buttons: [['Cancel', null], ['Save', true, 'primary']],
    accept: save,
  });
  return target;
}

/** A recent file as a row: pick it, or × to take it off the list. */
function recentRow(e, onPick, onRemoved) {
  const label = e.kind === 'postflop' ? 'Postflop' : e.kind === 'multiway' ? '3-way' : 'Preflop';
  const remove = h('button', { type: 'button', class: 'btn ghost sm fr-x', 'aria-label': `Remove ${splitPath(e.path).name} from the recent files`, title: 'Remove from the list (the file stays)' }, '×');
  remove.addEventListener('click', (ev) => { ev.stopPropagation(); ev.preventDefault(); recent.remove(e.path); onRemoved?.(); });
  const pick = h('button', { type: 'button', class: 'recent-item', role: 'option', title: e.path, onclick: () => onPick(e) },
    h('span', { class: 'recent-k' }, label), h('span', { class: 'recent-n mono' }, splitPath(e.path).name), h('span', { class: 'recent-f faint small' }, e.format || extOf(e.path)));
  return h('div', { class: 'fr-row' }, pick, remove);
}

/**
 * The Open dialog: browse the theta folder (Upload brings a file from this computer), type a path,
 * or pick a recent file. Resolves to the path or null. Every format either page reads is accepted
 * here; routeOpen() sends it to its page.
 */
export async function openDialog({ kind }) {
  // The desktop app: the system's Open panel (the shell lets the server read the file picked).
  if (desktop.isDesktop()) return desktop.openPanel();
  const input = h('input', { type: 'text', class: 'mono', placeholder: kind === 'postflop' ? 'postflop/Kh7d2c.theta' : 'hands/final-table.theta', spellcheck: 'false', autocomplete: 'off', 'aria-label': 'File' });
  let clickOpen = null;
  const fb = fileBrowser({ exts: OPEN_EXTS, onFile: (e) => { input.value = e.path; }, onOpen: (e) => { input.value = e.path; clickOpen?.(); } });
  const recentEl = h('div', { class: 'recent-list', role: 'listbox', 'aria-label': 'Recent files' });
  const drawRecent = () => {
    const list = recent.list();
    clear(recentEl, list.length ? list.map((e) => recentRow(e, (x) => { input.value = x.path; input.focus(); }, drawRecent)) : h('p', { class: 'small muted' }, 'Files you save or open are listed here.'));
  };
  drawRecent();
  const p = dialog({
    title: 'Open',
    width: 640,
    body: [
      fb.el,
      field('File (a bare name is in the theta folder)', input),
      h('p', { class: 'small muted' }, 'theta (.theta) and HRC (.hrcz complete, .hrcv viewer, .json setup) files; a preflop hand opens on the Preflop page, a postflop tree on the Postflop page.'),
      h('div', { class: 'sec-t' }, 'Recent'), recentEl,
    ],
    buttons: [['Cancel', null], ['Open', true, 'primary']],
  });
  setTimeout(() => { const d = [...document.querySelectorAll('dialog')].pop(); const b = d?.querySelector('footer .primary'); clickOpen = () => b?.click(); }, 0);
  const ok = await p;
  if (!ok) return null;
  const typed = input.value.trim();
  if (!typed) return null;
  const path = await fileIn(typed);
  if (!OPEN_EXTS.includes(extOf(path)) && extOf(path) !== 'cfr') {
    toast(new Problem(`Theta does not open ${splitPath(path).name}.`, { fix: 'Open a .theta, .hrcz, .hrcv or .json file.' }), 'error');
    return null;
  }
  return path;
}

/**
 * Which page a file belongs to: "preflop" (.hrcz, .hrcv, .json, a preflop .theta), "postflop"
 * (a postflop .theta of two players; a .cfr, whose refusal is said there) or "multiway" (one of more players, read with
 * postflop_load_multiway: the 3-way page).
 */
export async function kindOf(path) {
  // The file's own header (file_kind); one it does not know goes by its extension, and its page says what is wrong with it.
  const k = await run('file_kind', { path }).catch(() => ({}));
  if (k.kind === 'setup') return 'preflop';
  if (k.kind === 'postflop' && k.players > 2) return 'multiway';
  return k.kind || (['cfr', 'theta'].includes(extOf(path)) ? 'postflop' : 'preflop');
}

/**
 * Opens a file on its page: the page itself calls `here(path, kind)` when it is its kind.
 */
export async function routeOpen(path, page, here) {
  const kind = await kindOf(path);
  if (kind === page && here) { await here(path, kind); return; }
  store.set('app.pendingOpen', { path, kind, as: kind });
  if (location.hash.replace(/^#\/?/, '').split(/[/?]/)[0] === kind) window.dispatchEvent(new CustomEvent('theta-pending-open'));
  else location.hash = `#/${kind}`;
}

/** A file another page asked this page to open (routeOpen), taken once. */
export function pendingOpen(kind) {
  return pendingOpenEntry(kind)?.path || null;
}

/** As pendingOpen, with what the file is: { path, as }. */
export function pendingOpenEntry(kind) {
  const p = store.get('app.pendingOpen', null);
  if (!p || p.kind !== kind) return null;
  store.set('app.pendingOpen', null);
  return { path: p.path, as: p.as || p.kind };
}

// ---------- opening a preflop hand (moved from Studio) ----------

/** A spot made from nash arguments alone (a file that is not one of ours). */
export function spotFromArgs(args, name, path) {
  const model = args.equity?.model || 'chip_ev';
  const payouts = args.equity?.payouts || [];
  const flat = payouts.length > 1 && payouts.every((p) => p === payouts[0]);
  const bounties = args.equity?.bounty?.bounties || [];
  return {
    kind: gameKind(args), name, args, file: path,
    engine: args.engine === 'monte_carlo' ? 'monte_carlo' : 'enumerated',
    iterations: args.engine === 'monte_carlo' ? UNTIL_SETTLED : SOLVER.iterations,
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
    // An enumerated hand's own file is opened whole, no iteration run; HRC's formats hold Monte Carlo hands only.
    if (ext !== 'theta') spot.engine = 'monte_carlo';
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
    // A setup fills the form (to edit and solve again); a push/fold setup also solves at once
    // (seconds), a full tree waits for Solve.
    const cfg = await run('hand_config', { path });
    const spot = spotFromArgs(cfg.nash, stem, path);
    openSpot(spot.kind, { nash: cfg.nash, name: stem });
    if (spot.engine === 'monte_carlo') toast(`${stem}: the setup is in the form; press Solve`);
    else startSolve(spot);
    return;
  }
  throw new Error('Open a solved hand (.theta, .hrcz, .hrcv) or a spot (.json).');
}
