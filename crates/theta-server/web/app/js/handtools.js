// theta app: the Hand menu of the preflop page (tools on the whole solved hand and on the
// decision on screen). The preflop page calls these with its context:
//
//   ctx = {
//     run        solver.current: { spot, session, file, engine, locks, ... } (solve.js)
//     spot       the spot (args = the nash arguments, engine, seats, name)
//     path       the decision on screen ('[R250, F]'), node its view node, nodeName(path) without brackets
//     action     the action selected in the legend (index) or null
//     seats      seat labels; last the solver.view() result
//     handPath() the hand as a path operations take ('live:<id>' for a live Monte Carlo session,
//                or the file), or null
//     show(path, {fresh}) redraw a decision; refresh() the same decision afresh
//     board      the cards chosen for postflop decisions ('' = none)
//   }
//
//   handMenuItems(ctx)   items for the Hand ▾ menu (menu.js format), grouped: Save, Export,
//                        Analyse, Postflop, Tree, Hand history
//   nodeMenuItems(ctx)   items for the node menu (right-click on the grid or a line step)
//   handToolKey(e, ctx)  the tools' keys (Alt+Shift+A add or replace action, Alt+Shift+B bubble
//                        factors, Alt+Shift+E export strategies); true when handled
//
// The dialogs live in exports.js, plots.js, samplers.js, postflopcalc.js and branches.js (loaded
// when first used); handkit.js holds what they share. Bubble factors are the Tools page's
// (bubble.js).

import { run as call, live, fs, splitPath, joinPath } from './api.js';
import { h, field, text, toast, copyText, clear } from './ui.js';
import { whyNot, isMc, isViewer, hasSolve, nameOf, workDialog, extOf, scratchPath, subtreeOf } from './handkit.js';
import { downloadFile } from './filebrowser.js';
import { fileOut, isThere, recent, saidToReplace } from './files.js';

const fail = (e) => toast(e, 'error');
const lazy = (mod, fn, ...args) => () => import(`./${mod}.js`).then((m) => m[fn](...args)).catch(fail);
const item = (label, run, why, extra = {}) => ({ label, run, disabled: !!why, title: why || extra.title, keys: extra.keys });

/** The page's ctx made safe to read before a solve (no last / path yet). */
const ready = (ctx) => ctx && hasSolve(ctx);

export function handMenuItems(ctx) {
  const none = ready(ctx) ? null : 'Solve or open a hand first';
  const any = (o) => none || whyNot(ctx, o);
  const mc = { mc: true };
  const mcFull = { mc: true, complete: true };
  const enumOnly = { enumerated: true };
  const postflopWhole = () => {
    const w = any(mcFull);
    if (w) return w;
    if (subtreeOf(ctx)) return 'For a whole hand, not a postflop calculation';
    if (!ctx.spot.args.postflop || ctx.spot.args.postflop.type === 'off') return 'The hand has no betting after the flop';
    return null;
  };
  return [
    { group: 'Save' },
    item('Viewer save (.hrcv)…', () => saveViewer(ctx).catch(fail), any(mc), { title: 'HRC\'s viewer file: the strategies to look at, smaller than a complete save' }),
    item('Setup (.json)…', () => saveSetup(ctx).catch(fail), none, { title: 'The spot\'s settings (HRC hand config): opening it solves it again' }),
    item('Download to this computer', () => download(ctx).catch(fail), none, { title: 'A full tree as .theta, a push/fold spot as its setup (.json)' }),
    item('Rename…', () => rename(ctx).catch(fail), none, { title: 'The hand\'s name, and its file if it was saved' }),
    { group: 'Export' },
    item('Copy as CSV', lazy('exports', 'copyCsv', ctx), any({}), { title: '"Hand,Played,EV" of the selected action' }),
    item('Grid…', lazy('exports', 'exportGrid', ctx), any({}), { title: 'The grid as a PNG image, HRC\'s HTML chart or CSV' }),
    item('Range…', lazy('exports', 'exportRange', ctx), any(mc), { title: 'This decision as HRC\'s HTML chart or CSV, with title, unit and board' }),
    item('Strategies…', lazy('exports', 'exportStrategies', ctx), any(mc), { keys: 'Alt+Shift+E', title: 'The tree\'s strategies as a zip of JSON files, or the preflop ranges as text' }),
    item('To Pio…', lazy('exports', 'pioExport', ctx), none || whyNot(ctx, {}) || (subtreeOf(ctx) ? 'Not for a postflop calculation' : null), { title: 'A two-player flop as the spot a postflop solver starts from' }),
    item('Self-play hand histories…', lazy('exports', 'handHistories', ctx), any(mcFull), { title: 'Hands played by the solved strategies, as PokerStars histories in a zip' }),
    { group: 'Analyse' },
    item('Quick graph…', lazy('plots', 'quickGraph', ctx), none || whyNot(ctx, { preflopNode: true }), { title: 'The hands of an action ordered by EV, with the cumulative EV' }),
    item('Plot: hot/cold equity…', lazy('plots', 'nodePlot', ctx, 'hot_cold'), any(enumOnly), { title: 'Each player\'s range after the action by hot/cold equity (two or more players in the pot)' }),
    item('Plot: range vs player equities…', lazy('plots', 'nodePlot', ctx, 'range_vs_players'), any(enumOnly)),
    item('Plot: range vs hand equities…', lazy('plots', 'nodePlot', ctx, 'range_vs_hands'), any(enumOnly)),
    item('Plot: range vs best response…', lazy('plots', 'nodePlot', ctx, 'range_vs_best_response'), any(enumOnly)),
    item('Line EV sampling…', lazy('samplers', 'nodeDetails', ctx, 'line'), any(mcFull), { title: 'Deal hands that reach a decision and play them out: each line\'s EV and HRC\'s stats' }),
    item('Bunching…', lazy('samplers', 'nodeDetails', ctx, 'bunching'), any(mc) || (ready(ctx) && (ctx.node?.street ?? 0) > 0 ? 'For a decision before the flop' : null), { title: 'What the preflop actions say about the cards left in the deck' }),
    item('Bubble factors…', () => bubble(ctx), none || ((ctx.spot?.args?.stacks || []).length < 2 ? 'Needs two or more players' : null), { keys: 'Alt+Shift+B', title: 'ICM bubble factors and risk premiums of every player against every other' }),
    { group: 'Postflop' },
    item('Create postflop calculation…', lazy('postflopcalc', 'createPostflopCalc', ctx), any(mcFull), { title: 'A new calculation from a street after the flop, on a board, with the ranges that reach it here' }),
    item('Change postflop abstraction…', lazy('postflopcalc', 'changeAbstraction', ctx), postflopWhole(), { title: 'Other bucket counts for flop, turn or river' }),
    item('Add postflop strategy data…', lazy('postflopcalc', 'addPostflopData', ctx), postflopWhole(), { title: 'Averaged strategies per bucket after the flop, for a better display of mixes' }),
    { group: 'Tree' },
    item('Add or replace action…', lazy('branches', 'addBranch', ctx), any(mcFull), { keys: 'Alt+Shift+A', title: 'One more action at this decision, or another size, with a tree below it' }),
    item('Solve selected branch…', lazy('branches', 'solveBranch', ctx), any(mcFull), { title: 'Sample only deals that reach this decision and update the tree from here down' }),
    { sep: true },
    item('Hand history…', () => handHistory(ctx).catch(fail), none, { title: 'The played hand this calculation is about, kept with it' }),
  ];
}

/** The node menu's tools on the decision on screen (the page adds them after its own commands). */
export function nodeMenuItems(ctx) {
  if (!ready(ctx)) return [];
  const any = (o) => whyNot(ctx, o);
  return [
    { group: 'Tools' },
    item('Copy as CSV', lazy('exports', 'copyCsv', ctx), any({})),
    item('Export grid…', lazy('exports', 'exportGrid', ctx), any({})),
    item('Export range…', lazy('exports', 'exportRange', ctx), any({ mc: true })),
    item('Export to Pio…', lazy('exports', 'pioExport', ctx), any({}) || (subtreeOf(ctx) ? 'Not for a postflop calculation' : null)),
    isMc(ctx) ? item('Line EV sampling…', lazy('samplers', 'nodeDetails', ctx, 'line'), any({ mc: true, complete: true })) : item('Plot: range vs player equities…', lazy('plots', 'nodePlot', ctx, 'range_vs_players'), any({ enumerated: true })),
    item('Quick graph…', lazy('plots', 'quickGraph', ctx), any({ preflopNode: true })),
    item('Solve selected branch…', lazy('branches', 'solveBranch', ctx), any({ mc: true, complete: true })),
    item('Add or replace action…', lazy('branches', 'addBranch', ctx), any({ mc: true, complete: true })),
    item('Create postflop calculation…', lazy('postflopcalc', 'createPostflopCalc', ctx), any({ mc: true, complete: true })),
  ];
}

/** The tools' keys on the preflop page; the page calls this from its onKey. */
export function handToolKey(e, ctx) {
  if (!e.altKey || !e.shiftKey || e.metaKey || e.ctrlKey || !ready(ctx)) return false;
  const k = (e.code || '').replace('Key', '').toLowerCase() || e.key.toLowerCase();
  if (k === 'a' && !whyNot(ctx, { mc: true, complete: true })) { lazy('branches', 'addBranch', ctx)(); return true; }
  if (k === 'e' && !whyNot(ctx, { mc: true })) { lazy('exports', 'exportStrategies', ctx)(); return true; }
  if (k === 'b') { bubble(ctx); return true; }
  return false;
}

function bubble(ctx) {
  // The spot's settings are enough (and quicker than reading the hand); a hand without them is read from its file.
  const args = ctx.spot?.args;
  let path = null;
  if (!(args?.stacks || []).length) { try { path = ctx.handPath?.() || null; } catch { path = null; } }
  import('./bubble.js')
    .then((m) => m.bubbleDialog(path ? { path } : { args }))
    // A module that cannot be loaded is a TypeError.
    .catch((e) => toast(e instanceof TypeError ? 'The bubble factors tool is not available in this build.' : e, 'error'));
}

// ---------- Save ----------

const stemOf = (ctx) => `hands/${nameOf(ctx)}`;

/** Asks for a file name (a bare name is in the theta folder); resolves to the full path or null. */
async function askPath(title, value, note) {
  const input = text(value, { label: 'File', mono: true });
  const path = await workDialog({
    title, width: 520,
    body: [field('File (a bare name is in the theta folder)', input), note ? h('p', { class: 'small muted' }, note) : null],
    buttons: [['Cancel', null], ['Save', async (close) => {
      const v = input.value.trim();
      if (!v) throw new Error('Enter a file name.');
      close(await fileOut(v));
    }, 'primary']],
  });
  return path;
}

export async function saveViewer(ctx) {
  const path = await askPath('Viewer save (.hrcv)', `${stemOf(ctx)}.hrcv`, 'HRC\'s viewer file: the hand\'s strategies to look at (its first street\'s, for a postflop calculation), not for further solving.');
  if (!path) return;
  const target = extOf(path) === 'hrcv' ? path : `${path}.hrcv`;
  const run = ctx.run;
  const overwrite = await isThere(target);
  if (overwrite && !await saidToReplace(target)) return;
  if (run.session) await live.save(run.session, { path: target, viewer: true, overwrite });
  else if (extOf(run.file) === 'hrcv') await call('duplicate_hand', { path: run.file, to: target, overwrite });
  else await call('load', { path: run.file, save_viewer: target, overwrite });
  recent.add({ path: target, kind: 'preflop', name: ctx.spot.name, format: 'hrcv' });
  toast(`Saved ${target}`);
}

export async function saveSetup(ctx) {
  const path = await askPath('Setup (.json)', `${stemOf(ctx)}.json`, 'The spot\'s settings as HRC\'s hand config: opening it builds and solves the spot again.');
  if (!path) return;
  const target = extOf(path) === 'json' ? path : `${path}.json`;
  await call('hand_config', { nash: ctx.spot.args, save: target });
  recent.add({ path: target, kind: 'preflop', name: ctx.spot.name, format: 'json' });
  toast(`Saved ${target}`);
}

/** The hand to this computer: a full tree as .theta, a push/fold spot as its setup. */
export async function download(ctx) {
  const run = ctx.run;
  if (isMc(ctx)) {
    if (isViewer(ctx)) { downloadFile(run.file); return; }
    const file = await scratchPath(`${nameOf(ctx)}.theta`);
    if (run.session) await live.save(run.session, { path: file });
    else if (extOf(run.file) === 'theta') { downloadFile(run.file); return; } else await call('convert', { input: run.file, output: file });
    downloadFile(file);
    setTimeout(() => fs.remove(file), 120000);
  } else {
    const file = await scratchPath(`${nameOf(ctx)}.json`);
    await call('hand_config', { nash: ctx.spot.args, save: file });
    downloadFile(file);
    setTimeout(() => fs.remove(file), 120000);
  }
  toast(`Downloading ${nameOf(ctx)}`);
}

export async function rename(ctx) {
  const spot = ctx.spot;
  const saved = spot.file || (ctx.run.file && !ctx.run.session ? ctx.run.file : null);
  const input = text(spot.name || '', { label: 'Name' });
  const name = await workDialog({
    title: 'Rename', width: 480,
    body: [field('Name', input), saved ? h('p', { class: 'small muted' }, `The file is renamed with it, in its folder: ${saved}`) : h('p', { class: 'small muted' }, 'The hand is not saved yet: only its name changes.')],
    buttons: [['Cancel', null], ['Rename', async (close) => {
      const v = input.value.trim();
      if (!v) throw new Error('Enter a name.');
      if (/[\\/:*?"<>|]/.test(v)) throw new Error('A name cannot hold \\ / : * ? " < > |');
      if (saved && v !== spot.name) {
        const { dir, ext } = splitPath(saved);
        const info = await fs.info();
        const there = await fs.stat(joinPath(dir, `${v}.${ext}`, info.separator)).catch(() => null);
        if (there?.exists) throw new Error('A file with this name exists already.');
      }
      close(v);
    }, 'primary']],
  });
  if (!name || name === spot.name) return;
  if (saved) {
    const renamed = await call('rename_hand', { path: saved, name });
    recent.remove(saved);
    recent.add({ path: renamed.path, kind: 'preflop', name, format: extOf(renamed.path) });
    if (spot.file === saved) spot.file = renamed.path;
    if (ctx.run.file === saved) ctx.run.file = renamed.path;
    if (spot.open === saved) spot.open = renamed.path;
  }
  spot.name = name;
  toast(`Renamed to ${name}`);
  await ctx.refresh();
}

// ---------- Hand history ----------

export async function handHistory(ctx) {
  const spot = ctx.spot;
  const body = h('div', { class: 'ht-hh' });
  const draw = () => {
    const hist = spot.history;
    if (!hist?.text) {
      clear(body, h('p', { class: 'small muted' }, 'This hand was not set up from a hand history. Paste the played hand to keep it with its calculation.'));
      return;
    }
    const players = (hist.players || []).map((p) => `${p.name} (${p.stack})${p.cards ? ` [${p.cards}]` : ''}`).join(', ');
    clear(body, h('p', { class: 'small muted' }, `${hist.name ? `Hand ${hist.name}. ` : ''}${players ? `Players: ${players}.` : ''}`),
      h('pre', { class: 'ht-hhtext mono', tabindex: 0, 'aria-label': 'Hand history' }, hist.text));
  };
  draw();
  const attach = async () => {
    const area = h('textarea', { rows: 12, class: 'mono', spellcheck: 'false', placeholder: 'Paste the hand history of this hand here', 'aria-label': 'Hand history text' });
    const read = await workDialog({
      title: 'Attach a hand history', width: 680, body: area,
      buttons: [['Cancel', null], ['Attach', async (close) => {
        const r = await call('import_hands', { text: area.value, include_text: true });
        const first = (r.hands || [])[0];
        if (!first) throw new Error('No hand was recognised in this text.');
        close(first);
      }, 'primary']],
    });
    if (!read) return;
    spot.history = { text: read.text || area.value, name: read.name || read.id || '', players: read.players || [] };
    draw();
    toast('Hand history attached');
  };
  return workDialog({
    title: `Hand history: ${nameOf(ctx)}`, width: 720, body,
    buttons: [
      ['Remove', async () => { spot.history = null; draw(); }, 'danger'],
      ['Copy', async () => { if (spot.history?.text) await copyText(spot.history.text, 'Hand history copied'); }],
      ['Attach / replace…', () => attach()],
      ['Close', null, 'primary'],
    ],
  });
}
