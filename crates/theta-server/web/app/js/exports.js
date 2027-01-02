// theta app: the exports of the Hand menu (ported from Classic's node commands and Hand menu):
//   copyCsv(ctx)          "Hand,Played,EV" of an action to the clipboard     (export csv)
//   exportGrid(ctx)       the grid as PNG (drawn here), HRC's HTML chart or CSV
//   exportRange(ctx)      HTML / CSV of a decision with title, unit, board, combo or class lines
//   exportStrategies(ctx) the tree's strategies as a zip of JSON or as text  (job json_export)
//   pioExport(ctx)        the spot of a two-player flop for a postflop solver (pio_export)
//   handHistories(ctx)    self-play hand histories                         (job hand_histories)

import { APP, SOLVER } from './defaults.js';
import { run as call, live, fs } from './api.js';
import { h, clear, field, num, select, text, toast, copyText, runJob, progressBar, fmt, button } from './ui.js';
import {
  decisionOf, defaultAction, actionSelect, query, exportNode, handPathOf, displayOf, chipEv, isMc, subtreeOf, lineText,
  nameOf, outputTarget, textResult, boardField, cardsNeeded, STREET_NAMES, downloadBlob, workDialog, busyNote, nodeRef,
} from './handkit.js';
import { gridPng, cellsOf } from './gridpng.js';
import { boardCards } from './boardtext.js';
import { joinPath as childPath } from './hand.js';
import { fileOut } from './files.js';

const fileSafe = (s) => String(s).replace(/[\\/:*?"<>|]+/g, ' ').replace(/\s+/g, ' ').trim() || 'range';

/** The board a postflop decision's export needs (the page's, or the postflop calculation's own). */
function boardFor(ctx, street, given) {
  const fixed = subtreeOf(ctx)?.board || '';
  const cards = boardCards(given ?? (ctx.board || fixed));
  const need = cardsNeeded(street);
  if (cards.length < need) throw new Error(`This decision is on the ${STREET_NAMES[street]}: choose a board of at least ${need} cards first.`);
  return cards.join('');
}

/** The export spec of one decision and action. */
function spec(ctx, format, { action, title, board, detail, path = ctx.path } = {}) {
  const d = decisionOf(ctx, path);
  const s = { format, node: exportNode(ctx, path) };
  if (action != null) s.action = action;
  if (title) s.title = title;
  if (!chipEv(ctx)) s.display = displayOf();
  if (d.street > 0) {
    if (!isMc(ctx)) throw new Error('Decisions after the flop belong to full-tree (Monte Carlo) hands.');
    const b = boardFor(ctx, d.street, board);
    if (b !== (subtreeOf(ctx)?.board || '')) s.board = b;
    if (format === 'csv') s.detail = detail || 'class';
  }
  return s;
}

async function exportContent(ctx, s) {
  const r = await query(ctx, { export: s });
  const content = r.export?.content ?? (typeof r.export === 'string' ? r.export : null);
  if (content == null) throw new Error('The export came back empty.');
  return content;
}

// ---------- Copy as CSV ----------

/** The csv of one action with that action's name over its frequencies. (Its head says whose numbers they are.)
 *  @param {string} csv @param {string} action */
export function withAction(csv, action) {
  const name = /[,"]/.test(action) ? `"${action.replaceAll('"', '""')}"` : action;
  return csv.replace(/^Hand,Played,EV/, `Hand,${name},EV`);
}

export async function copyCsv(ctx) {
  const { acts } = decisionOf(ctx);
  const action = defaultAction(ctx, acts);
  if (action === 0 && !isMc(ctx)) throw new Error('The first action (usually the fold) has no EVs against itself: select another action.');
  const content = await exportContent(ctx, spec(ctx, 'csv', { action }));
  await copyText(withAction(content, acts[action].label), `Copied ${content.trim().split('\n').length - 1} hands of ${acts[action].label} as CSV`);
  return content;
}

// ---------- Export grid ----------

export async function exportGrid(ctx) {
  const d = decisionOf(ctx);
  const action = defaultAction(ctx, d.acts);
  const who = d.seats[d.node.player] || 'Player';
  const name = text(`${who} ${d.acts[action].label} at ${lineText(ctx)}`, { label: 'Range name' });
  let format = 'png';
  const fmtSeg = h('div', { class: 'seg', role: 'radiogroup', 'aria-label': 'Format' });
  const fmts = [['png', 'PNG image', 'The grid as the page draws it: every action, mixes as splits'], ['html', 'HTML chart', 'HRC\'s page with the 13x13 table of one action (frequency, hand, EV)'], ['csv', 'CSV', 'Hand,Played,EV of one action']];
  const hint = h('p', { class: 'small muted' });
  const actSel = actionSelect(d.acts, action);
  const actField = field('Action (HTML and CSV)', actSel);
  const out = outputTarget('grid.png');
  const buttons = fmts.map(([v, t, tip]) => {
    const b = h('button', { type: 'button', role: 'radio', 'data-value': v }, t);
    b.addEventListener('click', () => set(v));
    b.title = tip;
    return b;
  });
  fmtSeg.append(...buttons);
  function set(v) {
    format = v;
    for (const b of buttons) { const on = b.dataset.value === v; b.setAttribute('aria-checked', String(on)); b.tabIndex = on ? 0 : -1; }
    hint.textContent = fmts.find((f) => f[0] === v)[2];
    actField.hidden = v === 'png';
    out.setName(`${fileSafe(name.value)}.${v}`);
  }
  fmtSeg.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    const i = fmts.findIndex((f) => f[0] === format);
    const j = (i + (e.key === 'ArrowRight' ? 1 : 2)) % 3;
    set(fmts[j][0]);
    buttons[j].focus();
  });
  set('png');
  name.addEventListener('input', () => out.setName(`${fileSafe(name.value)}.${format}`));
  return workDialog({
    title: 'Export grid', width: 560,
    body: [field('Range name', name), h('div', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Format'), fmtSeg, hint), actField, out.el],
    buttons: [['Cancel', null], ['Export', async (close) => {
      const title = name.value.trim() || `${who} at ${lineText(ctx)}`;
      const file = `${fileSafe(title)}.${format}`;
      let content;
      if (format === 'png') content = await gridPng({ cells: cellsOf(d), actions: d.deco, title });
      else content = await exportContent(ctx, spec(ctx, format, { action: Number(actSel.value), title }));
      const r = await out.resolve(file);
      if (r.download && format !== 'png') { downloadBlob(file, content, format === 'html' ? 'text/html' : 'text/csv'); toast(`Exported ${file}`); close(true); return; }
      if (r.download) { downloadBlob(file, content, 'image/png'); toast(`Exported ${file}`); close(true); return; }
      await fs.write(r.path, content);
      toast(`Saved ${r.path}`);
      close(true);
    }, 'primary']],
  });
}

// ---------- Export range ----------

export async function exportRange(ctx) {
  const d = decisionOf(ctx);
  const postflop = d.street > 0;
  const fixed = subtreeOf(ctx)?.board || '';
  const format = select([['html', 'HTML chart (HRC\'s page with the 13x13 table)'], ['csv', 'CSV']], 'html', null, { label: 'Format' });
  const actOpts = [['', 'Every action but the first (HTML only)'], ...d.acts.slice(1).map((a) => [a.index, a.label])];
  const first = defaultAction(ctx, d.acts);
  const action = select(actOpts, first > 0 ? first : '', null, { label: 'Action' });
  const title = text(`${nameOf(ctx)}: ${lineText(ctx, ctx.path, first > 0 ? first : null)}`, { label: 'Range name' });
  const display = select([['table_equity', '% of the table\'s equity'], ['regular_prizes', '% of the regular prizes']], displayOf(), null, { label: 'Display unit' });
  display.disabled = chipEv(ctx);
  const detail = select([['combo', 'A line per combo on the board (hand, class, reach, strategy, played, EV)'], ['class', 'A line per hand class (hand, played, EV)']], 'class', null, { label: 'CSV lines' });
  const board = boardField({ value: ctx.board || fixed });
  const fDetail = field('CSV lines', detail);
  const fBoard = field(`Board (at least ${cardsNeeded(d.street)} cards)`, board.el, fixed ? 'The postflop calculation\'s board; later cards can be added.' : null);
  const out = h('div', { class: 'ht-exportout' });
  const sync = () => { fDetail.hidden = !(postflop && format.value === 'csv'); fBoard.hidden = !postflop; title.disabled = action.value === ''; };
  format.addEventListener('change', sync);
  action.addEventListener('change', sync);
  sync();
  return workDialog({
    title: 'Export range', width: 820,
    body: [h('p', { class: 'small muted' }, `${d.seats[d.node.player] || ''} to act at ${lineText(ctx)}, ${STREET_NAMES[d.street]}`),
      h('div', { class: 'grid2' }, field('Format', format), field('Action', action)), field('Range name (the page\'s heading)', title),
      field('Display unit of the EVs', display, chipEv(ctx) ? 'Chip EV is always in big blinds.' : null), fBoard, fDetail, out],
    buttons: [['Close', null], ['Export', async () => {
      if (action.value === '' && format.value === 'csv') throw new Error('CSV holds one action: choose it.');
      const s = { format: format.value, node: exportNode(ctx) };
      if (action.value !== '') { s.action = Number(action.value); if (title.value.trim()) s.title = title.value.trim(); }
      if (!chipEv(ctx)) s.display = display.value;
      if (postflop) {
        const b = boardFor(ctx, d.street, board.get());
        if (b !== fixed) s.board = b;
        if (format.value === 'csv') s.detail = detail.value;
      }
      const content = await exportContent(ctx, s);
      const ext = format.value;
      clear(out);
      if (ext === 'html') out.append(h('iframe', { class: 'ht-preview', sandbox: '', srcdoc: content, title: 'Preview of the exported page' }));
      out.append(textResult(content, { name: `${fileSafe(s.title || nameOf(ctx))}.${ext}`, rows: 8, type: ext === 'html' ? 'text/html' : 'text/csv' }).el);
    }, 'primary']],
  });
}

// ---------- Export strategies ----------

export async function exportStrategies(ctx) {
  const here = lineText(ctx);
  const scope = select([
    ['all', 'Everything: every decision the filter lets through'],
    ['depth', 'Up to a depth: decisions at most N actions deep'],
    ['through', `Lines through this decision (${here})`],
    ['selected', `Only this decision (${here}), unfiltered`],
  ], 'all', null, { label: 'Scope' });
  const depth = num(0, { min: 0, step: 1, label: 'Depth' });
  const threshold = num(0.1, { min: 0, max: 100, step: 'any', label: 'Node filter threshold %' });
  const pretty = h('input', { type: 'checkbox' });
  const format = select([['json', 'Zip of JSON files (.zip)'], ['text', 'Plain text (.txt)']], 'json', null, { label: 'Format' });
  const fixed = subtreeOf(ctx)?.board || '';
  const board = boardField({ value: fixed ? (ctx.board || fixed) : '' });
  const out = outputTarget(`${nameOf(ctx)}.zip`);
  const fDepth = field('Depth', depth, '0 is no limit. Folds before the flop do not count.');
  const summary = h('div', { class: 'ht-exportout' });
  const status = busyNote();
  const sync = () => {
    fDepth.hidden = !['depth', 'through'].includes(scope.value);
    threshold.disabled = scope.value === 'selected';
    pretty.disabled = format.value === 'text';
    out.setName(`${nameOf(ctx)}.${format.value === 'json' ? 'zip' : 'txt'}`);
  };
  scope.addEventListener('change', sync);
  format.addEventListener('change', sync);
  sync();
  return workDialog({
    title: `Export strategies: ${nameOf(ctx)}`, width: 620,
    body: [field('Scope', scope), fDepth,
      h('div', { class: 'grid2' }, field('Node filter threshold %', threshold, 'Lines a player enters with fewer combos than this share are left out; 0 keeps all.'), field('Format', format)),
      h('label', { class: 'check' }, pretty, 'Pretty-printed JSON (line breaks)'),
      field('Board', board.el, fixed ? 'A postflop calculation is exported down to its board; add the turn or river to go further.' : 'Only for a selected decision after the flop: its hands are the combos on this board.'),
      out.el, status, summary],
    buttons: [['Close', null], ['Export', async () => {
      const args = { path: handPathOf(ctx), scope: scope.value, format: format.value, pretty: pretty.checked };
      if (!threshold.disabled) {
        const t = Number(threshold.value);
        if (!Number.isFinite(t) || t < 0 || t > 100) throw new Error('Node filter threshold %: a number from 0 to 100.');
        args.threshold = t;
      }
      if (!fDepth.hidden) {
        const dd = Number(depth.value);
        if (!Number.isInteger(dd) || dd < 0) throw new Error('Depth: a whole number, 0 for no limit.');
        args.depth = dd;
      }
      if (scope.value === 'through') args.node = nodeRef(ctx.path);
      if (scope.value === 'selected') args.nodes = [nodeRef(ctx.path)];
      const cards = board.get();
      if (cards && cards !== fixed) args.board = cards;
      const ext = format.value === 'json' ? 'zip' : 'txt';
      const r = await out.resolve(`${nameOf(ctx)}.${ext}`);
      status.textContent = `Exporting ${r.name}…`;
      try {
        const result = await runJob('json_export', { ...args, output: r.path }, (p) => { status.textContent = p.status || 'Exporting…'; }).promise;
        out.deliver(r);
        const count = result.nodes?.length ?? 0;
        clear(summary, h('p', { class: 'small' }, format.value === 'json'
          ? `Exported ${fmt.num(count, 0)} decision${count === 1 ? '' : 's'} (settings.json${chipEv(ctx) ? '' : ', equity.json'}, nodes/N.json).`
          : 'Exported the ranges of every action before the flop as text.'));
      } finally { status.textContent = ''; }
    }, 'primary']],
  });
}

// ---------- Pio export ----------

export async function pioExport(ctx) {
  const d = decisionOf(ctx);
  const action = defaultAction(ctx, d.acts);
  const actSel = actionSelect(d.acts, action, { label: 'The action that leads to the flop' });
  const info = h('div');
  const out = h('div', { class: 'ht-exportout' });
  const listBox = h('div');
  let agreed = false;
  const mc = isMc(ctx);
  async function exportNode(nodePath) {
    clear(out, h('p', { class: 'small muted' }, 'Exporting…'));
    clear(info);
    let result;
    if (mc) result = await call('pio_export', { path: handPathOf(ctx), node: nodePath });
    else result = (await live.result(ctx.run.session, { pio_export: { node: nodePath, output: null }, nodes: { open: [], depth: 0 } })).result.pio_export;
    clear(out);
    if (result.replaced_model && !agreed) {
      const question = ctx.spot.args.equity?.model === 'fgs' ? 'This export does not support FGS: export ICM equities instead?' : 'Raked hands cannot be exported: export unraked values instead?';
      const yes = await workDialog({ title: 'Pio export', body: h('p', null, question), width: 460, buttons: [['Cancel', null], ['Export', (close) => close(true), 'primary']] });
      if (!yes) { info.append(h('p', { class: 'small muted' }, 'Not exported.')); return; }
      agreed = true;
    }
    info.append(h('p', { class: 'small muted' }, `Exported spot: the flop after ${nodeRef(result.export_path || result.path || nodePath)}.`));
    if (result.replaced_model) info.append(h('p', { class: 'small warn' }, typeof result.replaced_model === 'string' ? `The equity model was replaced for the export: ${result.replaced_model}.` : 'The hand\'s equity model is not supported by the export; ICM (for FGS) or unraked values were exported.'));
    out.append(textResult(result.text, { name: 'pioexport.json', rows: 14, type: 'application/json' }).el);
  }
  const listBtn = button('List every spot that can be exported', async () => {
    listBtn.disabled = true;
    clear(listBox, h('p', { class: 'small muted' }, 'Looking at every node…'));
    try {
      const all = await call('pio_export', { path: handPathOf(ctx), all: true });
      const good = all.nodes.filter((n) => !n.error);
      const spots = new Map();
      for (const n of good) if (!spots.has(n.export_path ?? n.path)) spots.set(n.export_path ?? n.path, n);
      clear(listBox, h('p', { class: 'small muted' }, `${spots.size} spot${spots.size === 1 ? '' : 's'} can be exported (${good.length} of ${all.nodes.length} nodes lead to one).`),
        h('div', { class: 'ht-scroll' }, h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Actions before the flop'), h('th', null))),
          h('tbody', null, [...spots.entries()].map(([spot, n]) => h('tr', null, h('td', { class: 'mono' }, nodeRef(spot)), h('td', null, button('Export', () => exportNode(nodeRef(n.path)).catch((e) => toast(e, 'error')), { kind: 'sm' }))))))));
    } catch (e) { clear(listBox); toast(e, 'error'); } finally { listBtn.disabled = false; }
  }, { kind: 'sm' });
  listBtn.disabled = !mc;
  if (!mc) listBtn.title = 'Full-tree (Monte Carlo) hands';
  return workDialog({
    title: 'Export to Pio', width: 760,
    body: [h('p', { class: 'small muted' }, 'HRC\'s spot export for a postflop solver: the pot when the flop is dealt, both players with stacks and ranges, and the value of final stacks under the hand\'s equity model. For pots with exactly two players at the flop.'),
      field('Action', actSel, `The spot below this action of ${d.seats[d.node.player] || 'the player'} at ${lineText(ctx)}`), info, out, h('div', { class: 'row' }, listBtn), listBox],
    buttons: [['Close', null], ['Export', async () => {
      const a = d.acts[Number(actSel.value)];
      await exportNode(nodeRef(childPath(ctx.path, a.token)));
    }, 'primary']],
  });
}

// ---------- Self-play hand histories ----------

export async function handHistories(ctx) {
  const d = decisionOf(ctx);
  const action = defaultAction(ctx, d.acts);
  const seats = ctx.seats;
  const fixed = subtreeOf(ctx)?.board || '';
  const raked = chipEv(ctx) && !!ctx.spot.args.equity?.rake;
  const filter = select([['full', 'Full hand: every hand of the calculation'], ['before', `Hands that reach this decision (${lineText(ctx)})`], ['after', 'Hands that reach the decision after an action here']], 'full', null, { label: 'Filter' });
  const actSel = actionSelect(d.acts, action, { label: 'After this action' });
  const fAct = field('Action', actSel);
  const board = boardField({ value: fixed });
  const total = num(APP.exportHands, { needs: true, int: true, min: 1, step: 1, label: 'Total hands' });
  const batch = num(SOLVER.handsPerFile, { needs: true, int: true, min: 500, max: 50000, step: 1, label: 'Hands per file' });
  const format = select([['tournament', 'Tournament'], ['cash', 'Cash game']], raked ? 'cash' : 'tournament', null, { label: 'History format' });
  const prefix = text('', { label: 'Player prefix', mono: true });
  const postfix = text('', { label: 'Player postfix', mono: true });
  const firstHand = num('', { min: 1, step: 1, label: 'First hand number', placeholder: 'from the clock' });
  const date = text('', { label: 'Date in the headers', mono: true, placeholder: '2026/01/02 03:04:05 UTC' });
  const preview = h('p', { class: 'small muted mono' });
  const drawPreview = () => { preview.textContent = `Players: ${seats.map((s) => `${prefix.value}${s}${postfix.value}`).join(', ')}`; };
  prefix.addEventListener('input', drawPreview);
  postfix.addEventListener('input', drawPreview);
  drawPreview();
  const sync = () => { fAct.hidden = filter.value !== 'after'; };
  filter.addEventListener('change', sync);
  sync();
  const out = outputTarget(`${nameOf(ctx)} selfplay.zip`);
  const summary = h('div', { class: 'ht-exportout' });
  const pb = progressBar();
  pb.el.hidden = true;
  const argsOf = (hands) => {
    if (/[\t\n\v\f\r]/.test(prefix.value + postfix.value)) throw new Error('Prefix and postfix must not contain tabs or line breaks.');
    const args = { path: handPathOf(ctx), hands, format: format.value, prefix: prefix.value, postfix: postfix.value };
    if (firstHand.value !== '') {
      const x = Number(firstHand.value);
      if (!Number.isSafeInteger(x) || x < 1) throw new Error('First hand number: a whole number of at least 1, or blank.');
      args.first_hand = x;
    }
    if (date.value.trim()) args.date = date.value.trim();
    if (filter.value === 'before') args.from = nodeRef(ctx.path);
    if (filter.value === 'after') {
      const a = d.acts[Number(actSel.value)];
      args.from = nodeRef(childPath(ctx.path, a.token));
    }
    const cards = board.get();
    if (cards && cards !== fixed) args.board = cards;
    return args;
  };
  const sample = button('Show three sample hands', async () => {
    try {
      const r = await call('hand_histories', argsOf(3));
      clear(summary, textResult(r.text, { name: 'sample.txt', rows: 12 }).el);
    } catch (e) { toast(e, 'error'); }
  }, { kind: 'sm' });
  return workDialog({
    title: `Self-play hand histories: ${nameOf(ctx)}`, width: 700,
    body: [h('p', { class: 'small muted' }, 'Hands are dealt and every player follows the solved strategy for his cards; they are written as PokerStars hand histories, text files in a zip.'),
      field('Filter', filter), fAct, field('Board', board.el, fixed ? 'The postflop calculation\'s board; the turn or river can be added.' : 'Optional: every hand gets these cards, the rest is dealt.'),
      h('div', { class: 'grid3' }, field('Total hands', total), field('Hands per file', batch, '500 to 50,000'), field('History format', format)),
      h('div', { class: 'grid2' }, field('Player prefix', prefix), field('Player postfix', postfix)), h('div', { class: 'grid2' }, field('First hand number', firstHand, 'blank: from the clock'), field('Date in the headers', date, 'blank: now')), preview, out.el, h('div', { class: 'row' }, sample), pb.el, summary],
    buttons: [['Close', null], ['Generate', async () => {
      const hands = Number(total.value);
      const size = Number(batch.value);
      if (!Number.isInteger(hands) || hands < 1) throw new Error('Total hands: a whole number of at least 1.');
      if (!Number.isInteger(size) || size < 500 || size > 50000) throw new Error('Hands per file: 500 to 50,000.');
      const args = { ...argsOf(hands), batch_size: size };
      const r = await out.resolve(`${nameOf(ctx)} selfplay.zip`);
      pb.el.hidden = false;
      pb.set(null, 'Playing hands…');
      const t0 = Date.now();
      try {
        const result = await runJob('hand_histories', { ...args, output: r.path }, (p) => pb.set(p.fraction ?? null, p.status || 'Playing hands…')).promise;
        out.deliver(r);
        clear(summary, h('p', { class: 'small' }, `Wrote ${fmt.num(result.hands, 0)} hands in ${result.files.length} file${result.files.length === 1 ? '' : 's'} in ${fmt.num((Date.now() - t0) / 1000, 1)} s.`));
      } finally { pb.el.hidden = true; }
    }, 'primary']],
  });
}

/** Writes text to a file in the theta folder (a bare name) after asking for the name. */
export async function saveText(name, content) {
  const path = await fileOut(name);
  await fs.write(path, content);
  return path;
}
