// theta app: what the hand tools share (exports.js, plots.js, samplers.js, postflopcalc.js,
// branches.js, handtools.js): the decision on screen and its actions, reading the solved hand
// (a live session, or the file it is shown from), the path operations take, results as a
// download or a file in the theta folder, a board field, an action picker, a run on the live
// session with progress and Stop.
//
// ctx is the preflop page's (see handtools.js).

import { live, run as call, fs, joinPath, splitPath, unique } from './api.js';
import { handTree } from './hand.js';
import { actionsOf, fakeHand, lineOf } from './handdata.js';
import { decorate } from './actions.js';
import { h, clear, field, select, button, toast, dialog, copyText, progressBar, fmt, icon, ICONS, showProblem, clearProblem, checked } from './ui.js';
import { settings, displayArg } from './settings.js';
import { fileOut } from './files.js';
import { Problem, problemOf } from './problem.js';
import { boardCards, WRITE_BOARD } from './boardtext.js';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- the hand ----------

export const isMc = (ctx) => (ctx.run?.engine || ctx.spot?.engine) === 'monte_carlo';
export const hasSolve = (ctx) => !!ctx.run && (!!ctx.run.session || !!ctx.run.file) && !!ctx.last && !!ctx.path;
const extOf = (p) => (/\.([A-Za-z0-9]+)$/.exec(p || '')?.[1] || '').toLowerCase();
/** A hand opened from a viewer save (.hrcv): the tree of its first street only, no sampling. */
export const isViewer = (ctx) => !ctx.run?.session && extOf(ctx.run?.file) === 'hrcv';
export const isBusy = (ctx) => !!ctx.run && ['starting', 'building', 'running'].includes(ctx.run.state);
/** The postflop calculation (nash `subtree`) a hand is, or null. */
export const subtreeOf = (ctx) => ctx.spot?.args?.subtree || null;
export const nodeRef = (path) => String(path || '[]').slice(1, -1);
export const nameOf = (ctx) => (ctx.spot?.name || 'hand').replace(/[\\/:*?"<>|]+/g, ' ').trim() || 'hand';

/** Why a tool cannot run now (a title for its disabled menu item), or null. */
export function whyNot(ctx, { mc = false, enumerated = false, complete = false, idle = true, preflopNode = false } = {}) {
  if (!hasSolve(ctx)) return 'Solve or open a hand first';
  if (idle && isBusy(ctx)) return 'Wait for the solve to finish (or stop it)';
  if (mc && !isMc(ctx)) return 'For full-tree (Monte Carlo) hands';
  if (enumerated && isMc(ctx)) return 'For push/fold (enumerated) hands';
  if (complete && isViewer(ctx)) return 'A viewer save (.hrcv) holds the first street only: open the complete save';
  if (preflopNode && (ctx.node?.street ?? 0) > 0) return 'For a decision before the flop';
  return null;
}

/** The decision on screen: { node, tree, acts (actionsOf), deco (display order, colours), seats, street }. */
export function decisionOf(ctx, path = ctx.path) {
  const { spot, last } = ctx;
  const node = last.nodes.get(path);
  if (!node) throw new Error('This decision is not on screen.');
  const tree = handTree(fakeHand(spot, last, path));
  const acts = actionsOf(spot, tree, node, last.nodes);
  const deco = decorate(acts.map((a) => ({
    kind: a.series === 'allin' ? 'allin' : a.series.startsWith('bet') ? 'raise' : a.series,
    size: a.series === 'allin' ? 1e9 : Number(a.series.slice(3)) || 0,
    label: a.label, frequency: a.frequency, ev: a.evAvg, token: a.token,
  })));
  return { node, tree, acts, deco, seats: ctx.seats, street: node.street ?? 0 };
}

/** "SB Raise 2.2 › BB Call": the line to a decision (and its action `upTo`, if given). */
export function lineText(ctx, path = ctx.path, upTo = null) {
  const { last, seats, spot } = ctx;
  const steps = lineOf(last.nodes, last.root, path);
  const parts = [];
  for (const st of steps) {
    const take = st.taken ?? (st.node.path === path ? upTo : null);
    if (take == null) continue;
    const acts = actionsOf(spot, handTree(fakeHand(spot, last, st.node.path)), st.node, last.nodes);
    parts.push(`${seats[st.node.player] || `Seat ${st.node.player + 1}`} ${acts[take]?.label || st.node.actions[take]?.action}`);
  }
  return parts.length ? parts.join(' › ') : 'the first decision';
}

/** The action a tool works on: the one selected on the page, else the first one that is not a fold (or the first). */
export function defaultAction(ctx, acts) {
  if (ctx.action != null && acts[ctx.action]) return ctx.action;
  const i = acts.findIndex((a) => a.word?.toLowerCase() !== 'fold');
  return i > 0 ? i : 0;
}

/** A select of the decision's actions (value = action index). */
export function actionSelect(acts, value, { label = 'Action', include = () => true } = {}) {
  return select(acts.filter(include).map((a) => [a.index, `${a.label} (${fmt.pct1(a.frequency)})`]), value, null, { label });
}

/** Reads the solved hand: a live session's result, or load of the file it is shown from. */
export async function query(ctx, extra) {
  const run = ctx.run;
  if (run?.session) return (await live.result(run.session, { nodes: { open: [], depth: 0 }, ...extra })).result;
  if (run?.file) return call('load', { path: run.file, lazy: true, nodes: { open: [], depth: 0 }, ...extra });
  throw new Error('Solve or open a hand first.');
}

/** How exports name a decision: Monte Carlo hands with brackets, enumerated without. */
export const exportNode = (ctx, path = ctx.path) => (isMc(ctx) ? path : nodeRef(path));

/** The path the operations that read a hand take ("live:<id>", or the file it is shown from). */
export function handPathOf(ctx) {
  const p = ctx.handPath?.();
  if (!p) throw new Error('This hand has no session or file the server can read: solve it as a full tree, or open a saved hand.');
  return p;
}

/** The unit of exports (they take only table_equity or regular_prizes): the setting, prize money as table equity. */
export const displayOf = () => (displayArg() === 'regular_prizes' ? 'regular_prizes' : 'table_equity');
export const chipEv = (ctx) => (ctx.spot?.args?.equity?.model || 'chip_ev') === 'chip_ev';

/**
 * Makes sure a Monte Carlo hand shown from its file has a live session (a work copy in the
 * server's memory), as operations that change the hand need. Resolves to the session id.
 */
export async function ensureSession(ctx, onStatus) {
  const run = ctx.run;
  if (run.session) return run.session;
  if (!run.file) throw new Error('Nothing is open.');
  const info = await fs.info();
  run.spot.work = run.spot.work || joinPath(info.work, `preflop-${unique()}.theta`, info.separator);
  onStatus?.('Reading the whole hand into memory…');
  const id = await live.create({ path: run.file, work: run.spot.work, autosave_seconds: autosave() });
  for (;;) {
    const s = await live.status(id);
    if (s.state === 'failed') throw problemOf(s);
    if (s.state === 'idle') { run.revision = s.revision; run.deals = s.deals; break; }
    await sleep(250);
  }
  run.session = id;
  return id;
}

export const autosave = () => Math.max(0, Math.round(Number(settings.get('autosaveMinutes') ?? 5) * 60));

/** The working file of the live session, written now (operations that work on the file read it). */
export async function flushWork(ctx) {
  const id = await ensureSession(ctx);
  const saved = await live.save(id, {});
  if (saved?.path) ctx.run.spot.work = saved.path;
  return saved?.path || ctx.run.spot.work;
}

/** After an operation rewrote the working file: a new session reads it, the page shows it afresh. */
export async function reopen(ctx, work) {
  const run = ctx.run;
  if (run.session) await live.close(run.session);
  run.session = null;
  const id = await live.create({ path: work, work, autosave_seconds: autosave() });
  for (;;) {
    const s = await live.status(id);
    if (s.state === 'failed') throw problemOf(s);
    if (s.state === 'idle') { run.revision = s.revision; run.deals = s.deals; break; }
    await sleep(250);
  }
  run.session = id;
  run.file = null;
  run.spot.work = work;
  await ctx.refresh();
}

/**
 * A run on the hand's live session (load's arguments: solve_branch, add_branch, steps, …) in a
 * dialog with progress and Stop. Resolves to the run's answer ({ result, revision, deals, … }).
 */
export async function liveRun(ctx, args, title) {
  const id = await ensureSession(ctx);
  const pb = progressBar();
  pb.set(null, 'Starting…');
  let stopped = false;
  const stop = button('Stop', async () => { stopped = true; stop.disabled = true; pb.set(null, 'Stopping; what is done is kept…'); await live.cancel(id).catch(() => {}); }, { ico: 'stop' });
  const box = h('dialog', { class: 'dlg ht-run', 'aria-label': title },
    h('header', null, h('h2', null, title)), h('div', { class: 'dlg-body' }, pb.el), h('footer', null, stop));
  document.body.append(box);
  box.showModal();
  box.addEventListener('cancel', (e) => e.preventDefault());
  let finished = false;
  const request = live.run(id, { nodes: { open: [], depth: 0 }, ...args, wait: true });
  request.then(() => { finished = true; }, () => { finished = true; });
  const t0 = Date.now();
  try {
    let wait = 150;
    while (!finished) {
      await Promise.race([request.catch(() => {}), sleep(wait)]);
      wait = Math.min(wait + 100, 600);
      if (finished) break;
      const s = await live.status(id).catch(() => null);
      const p = s?.progress;
      if (p && !stopped) pb.set(p.fraction ?? null, `${p.status || 'Working…'}, ${Math.round((Date.now() - t0) / 1000)} s`);
    }
    const answer = await request;
    ctx.run.revision = answer.revision;
    if (answer.deals != null) ctx.run.deals = answer.deals;
    return answer;
  } finally {
    box.close();
    box.remove();
  }
}

// ---------- results as files ----------

export function downloadBlob(name, content, type = 'text/plain') {
  const blob = content instanceof Blob ? content : new Blob([content], { type });
  const url = URL.createObjectURL(blob);
  const a = h('a', { href: url, download: name, hidden: true });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

/** Fetches a file of the server through the browser (a download of /api/fs/download). */
export function downloadServerFile(path) {
  const a = h('a', { href: fs.downloadUrl(path), download: splitPath(path).name, hidden: true });
  document.body.append(a);
  a.click();
  a.remove();
}

/** A path in a folder of its own in the server's work directory: a result fetched as a download. */
export async function scratchPath(name) {
  const info = await fs.info();
  const dir = await fs.mkdir(joinPath(info.work, `out-${unique()}`, info.separator));
  return joinPath(dir.path || dir, name.replace(/[\\/:*?"<>|]+/g, ' '), info.separator);
}

/**
 * Where a written file goes: Download to this computer, or a file in the theta folder (a bare
 * name; a full path is taken as it is). { el, resolve(name) -> { path, download } | null, deliver(r) }
 */
export function outputTarget(defaultName) {
  let where = 'download';
  const name = h('input', { type: 'text', class: 'mono', value: defaultName, 'aria-label': 'File name on the server', spellcheck: 'false' });
  name.disabled = true;
  const seg = h('div', { class: 'seg seg-sm', role: 'radiogroup', 'aria-label': 'Where the file goes' });
  const opts = [['download', 'Download'], ['server', 'File in the theta folder']].map(([v, t]) => {
    const b = h('button', { type: 'button', role: 'radio', 'aria-checked': String(v === where), 'data-value': v, tabindex: v === where ? 0 : -1 }, t);
    b.addEventListener('click', () => { where = v; name.disabled = v !== 'server'; for (const x of opts) { x.setAttribute('aria-checked', String(x === b)); x.tabIndex = x === b ? 0 : -1; } });
    return b;
  });
  seg.append(...opts);
  seg.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    const i = opts.findIndex((b) => b.dataset.value === where);
    const j = (i + 1) % 2;
    opts[j].click();
    opts[j].focus();
  });
  return {
    el: h('div', { class: 'ht-out' }, h('span', { class: 'fld-l' }, 'Result'), seg, name),
    setName(n) { name.value = n; },
    async resolve(fileName = defaultName) {
      if (where === 'download') return { path: await scratchPath(fileName), download: true, name: fileName };
      const typed = name.value.trim() || fileName;
      return { path: await fileOut(typed), download: false, name: splitPath(typed).name };
    },
    deliver(r) {
      if (r.download) {
        downloadServerFile(r.path);
        setTimeout(() => fs.remove(r.path), 120000);
        toast(`Downloading ${r.name}`);
      } else toast(`Saved ${r.path}`);
    },
  };
}

/** A read-only text with Copy, Download and Save in the theta folder. */
export function textResult(text, { name = 'export.txt', rows = 12, type = 'text/plain' } = {}) {
  const area = h('textarea', { class: 'mono ht-text', readonly: true, rows, spellcheck: 'false', 'aria-label': 'Result' });
  area.value = text;
  const saveAs = async () => {
    const input = h('input', { type: 'text', class: 'mono', value: name });
    const ok = await dialog({ title: 'Save in the theta folder', body: field('File (a bare name is in the theta folder)', input), buttons: [['Cancel', null], ['Save', true, 'primary']] });
    if (!ok) return;
    try {
      const path = await fileOut(input.value.trim() || name);
      await fs.write(path, area.value, true);
      toast(`Saved ${path}`);
    } catch (e) { toast(e, 'error'); }
  };
  return {
    el: h('div', { class: 'ht-result' }, area, h('div', { class: 'row' },
      button('Copy', () => copyText(area.value), { kind: 'sm', ico: 'copy' }),
      button('Download', () => downloadBlob(name, area.value, type), { kind: 'sm', ico: 'download' }),
      button('Save…', saveAs, { kind: 'sm' }))),
    set(v) { area.value = v; },
    get: () => area.value,
  };
}

// ---------- boards ----------

/** A board text field with its cards shown as faces. { el, input, get(), set(text) }; get() refuses what is no board. */
export function boardField({ value = '', placeholder = 'e.g. Kh7d2c', label = 'Board' } = {}) {
  const input = h('input', { type: 'text', class: 'mono', value, placeholder, spellcheck: 'false', autocomplete: 'off', 'aria-label': label });
  const faces = h('span', { class: 'ht-cards', 'aria-hidden': 'true' });
  const draw = () => clear(faces, boardCards(input.value).map((c) => h('span', { class: `ht-card s-${c[1]}` }, c[0], { s: '♠', h: '♥', d: '♦', c: '♣' }[c[1]])));
  input.addEventListener('input', draw);
  const wrong = (t) => (t.trim() && !boardCards(t).length ? WRITE_BOARD : null);
  checked(input, wrong);
  draw();
  return { el: h('span', { class: 'ht-board' }, input, faces), input, set(t) { input.value = boardCards(t).join(''); input.dispatchEvent(new Event('input')); },
    get() {
      const why = wrong(input.value);
      if (why) throw new Problem(why);
      return boardCards(input.value).join('');
    },
  };
}

/** Cards a decision's street needs (flop 3, turn 4, river 5; none before the flop). */
export const cardsNeeded = (street) => (street > 0 ? street + 2 : 0);
export const STREET_NAMES = ['preflop', 'flop', 'turn', 'river'];

// ---------- a choice of an action anywhere on the line ----------

/**
 * The actions of the decisions on screen (the line and one step below it) as options
 * "SB at [F] · Raise 3.5", value "path|index". `allow(node, index)` filters.
 */
export function lineActions(ctx, { allow = (n, i) => i > 0, preflopOnly = true } = {}) {
  const out = [];
  for (const node of ctx.last.nodes.values()) {
    if (preflopOnly && (node.street ?? 0) > 0) continue;
    let acts;
    try { acts = actionsOf(ctx.spot, handTree(fakeHand(ctx.spot, ctx.last, node.path)), node, ctx.last.nodes); } catch { continue; }
    acts.forEach((a, i) => { if (allow(node, i)) out.push({ value: `${node.path}|${i}`, label: `${ctx.seats[node.player] || `Seat ${node.player + 1}`} at ${lineText(ctx, node.path)}: ${a.label}`, node, index: i }); });
  }
  return out;
}

/** A modal that shows an error in its body instead of closing. { body, error(msg), el } */
export function errorLine() {
  const el = h('div', { class: 'err', role: 'alert', hidden: true });
  return { el, show(m) { if (m) showProblem(el, m); else clearProblem(el); } };
}

/**
 * A dialog that stays open while its buttons work: buttons [[label, async fn(close) | null, kind]].
 * fn returns nothing to stay open; close(v) closes. Resolves with the value given to close.
 */
export function workDialog({ title, body, buttons, width = 640, onClose }) {
  return new Promise((resolve) => {
    const err = errorLine();
    const d = h('dialog', { class: 'dlg', style: { width: `min(${width}px, calc(100vw - 32px))` } });
    const close = (v) => { if (!d.open) return; d.close(); d.remove(); onClose?.(); resolve(v ?? null); };
    const footer = h('footer');
    for (const [label, fn, kind] of buttons) {
      const b = h('button', { type: 'button', class: `btn ${kind || ''}`.trim() }, label);
      b.addEventListener('click', async () => {
        if (!fn) { close(null); return; }
        err.show('');
        b.disabled = true;
        try { await fn(close, err); } catch (e) { err.show(e); } finally { b.disabled = false; }
      });
      footer.append(b);
    }
    d.append(h('header', null, h('h2', null, title), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: () => close(null) }, icon(ICONS.close))),
      h('div', { class: 'dlg-body' }, body, err.el), footer);
    d.addEventListener('cancel', (e) => { e.preventDefault(); close(null); });
    document.body.append(d);
    d.showModal();
    d.querySelector('.dlg-body input, .dlg-body select, .dlg-body textarea')?.focus({ preventScroll: true });
    d.err = err;
  });
}

export const busyNote = () => h('p', { class: 'small muted', role: 'status', 'aria-live': 'polite' });
