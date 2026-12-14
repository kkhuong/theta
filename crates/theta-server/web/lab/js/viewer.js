// The solution viewer of the Lab interface: the line of decisions along the top, the action
// totals and the 13x13 matrix on the left, the table with its seats and action buttons and
// the hand details on the right. It reads the same live session as Studio's results page
// (../../studio/js/solve.js) and shares its helpers.

import { handTree, joinPath as childPath, STREETS } from '../../js/hand.js';
import { CLASS_NAMES, combosOf, createHandGrid } from '../../studio/js/hgrid.js';
import { actionsOf, averageCombos, fakeHand, lineOf, rangesAlong } from '../../studio/js/results.js';
import * as solver from '../../studio/js/solve.js';
import { clear, fmt, h, put, select, textInput, toast } from '../../studio/js/ui.js';
import { cardFace, cardsOf, parseBoard, pickBoard } from './board.js';
import { duration, flopArgs } from './dynamic.js';
import { dynamicPanel, openDynamicDialog } from './dynamicui.js';
import { icon } from './icons.js';
import { saveCurrent } from './library.js';

const MODEL_TITLE = { icm: 'ICM', fgs: 'FGS', satellite: 'Satellite', chip: 'Chip EV' };
const SUITS = { s: '♠', h: '♥', d: '♦', c: '♣' };

/** Seat k around the table, clockwise from the small blind on the left: which player sits there. */
function playerAt(k, n) {
  if (n === 2) return k;
  if (k === 0) return n - 2;
  if (k === 1) return n - 1;
  return k - 2;
}

/** A board as four-colour cards. */
function boardCards(text, size = 'm') {
  return cardsOf(text).map((c) => cardFace(c, { size }));
}

/** The text of a range for a solver or a notes file: "AA,AKs:0.5,...". */
function rangeText(weights) {
  const parts = [];
  for (let k = 168; k >= 0; k--) {
    const w = weights[k];
    if (w > 0.0005) parts.push(w > 0.9995 ? CLASS_NAMES[k] : `${CLASS_NAMES[k]}:${w.toFixed(3).replace(/0+$/, '')}`);
  }
  return parts.join(',');
}

export function viewerPage({ onChangeSolution, onSolve } = {}) {
  const el = h('div', { class: 'lab-viewer' });
  let path = null;
  let last = null;
  let terminal = null;
  let focus = null;
  let hover = null;
  let pinned = null;
  let tab = 'strategy';
  let board = solver.current?.spot.args.subtree?.board || '';
  let boardData = null;
  let compareOn = false;
  let weighted = true;
  let askedBoard = null;
  let failedBoard = null;
  const boardCache = new Map();
  let token = 0;
  let lookedAt = 0;
  let acts = [];
  let node = null;

  // ---- skeleton ----
  const status = h('div', { class: 'lab-status' });
  const turnsHead = h('div', { class: 'lab-turns-head' });
  const turns = h('div', { class: 'lab-turns', role: 'list', 'aria-label': 'Decisions of the hand' });
  const tabs = h('div', { class: 'lab-tabs', role: 'tablist' });
  const legend = h('div', { class: 'lab-legend' });
  const boardBox = h('div', { class: 'lab-boardpick', hidden: true });
  const grid = createHandGrid({
    label: 'Strategy by hand',
    onHover: (k) => { hover = k; drawDetails(); },
    onSelect: (k) => { pinned = pinned === k ? null : k; drawDetails(); },
  });
  grid.el.classList.add('lab-matrix-grid');
  const matrix = h('div', { class: 'lab-panel lab-matrix' }, grid.el);
  const ranges = h('div', { class: 'lab-panel lab-ranges', hidden: true });
  const compare = h('div', { class: 'lab-panel lab-compare', hidden: true });
  const left = h('div', { class: 'lab-left' }, tabs, legend, boardBox, matrix, ranges, compare);

  const tools = h('div', { class: 'lab-tools' });
  const table = h('div', { class: 'lab-panel lab-table' });
  const details = h('div', { class: 'lab-details' });
  const seatsPanel = h('div', { class: 'lab-panel lab-seats' });
  const dynBox = h('div');
  const right = h('div', { class: 'lab-right' }, tools, table, details, dynBox, seatsPanel);

  const body = h('div', { class: 'lab-cols' }, left, right);
  const empty = h('div', { class: 'lab-empty', hidden: true });
  el.append(status, h('div', { class: 'lab-turns-wrap' }, turnsHead, turns), body, empty);

  // ---- status and run controls ----

  function drawStatus() {
    const run = solver.current;
    clear(status);
    if (!run) {
      body.hidden = true;
      turns.parentElement.hidden = true;
      empty.hidden = false;
      clear(empty).append(
        h('h1', { class: 'lab-title' }, 'Solutions'),
        h('div', { class: 'lab-panel lab-hero-empty' },
          h('h2', null, 'Nothing solved yet'),
          h('p', null, 'Set up a tournament spot or a cash game and solve it. The solution opens here.'),
          h('div', { class: 'row' },
            h('a', { class: 'btn', href: '#/spot' }, 'Tournament spot'),
            h('a', { class: 'btn secondary', href: '#/cash' }, 'Cash game'))));
      return;
    }
    empty.hidden = true;
    const spot = run.spot;
    const model = spot.kind === 'cash' ? 'Cash, chip EV with rake' : spot.model === 'satellite' && spot.form?.satFgs ? 'Satellite, FGS' : MODEL_TITLE[spot.model] || 'ICM';
    const engine = spot.engine === 'monte_carlo' ? 'Full hand' : spot.args.tree && spot.args.tree.type !== 'push_fold' ? 'Preflop' : 'Push or fold';
    const name = h('div', { class: 'lab-status-name' }, h('strong', null, spot.name), h('span', null, `${spot.args.stacks.length} players, ${model}, ${engine}`));
    const right = h('div', { class: 'lab-status-actions' });
    let line;
    if (solver.busy()) {
      const p = run.progress || {};
      const mc = spot.engine === 'monte_carlo' && p.total > 0 && !p.building;
      const frac = mc && !run.userTarget ? p.deals / (run.stopAt || p.total) : typeof p.fraction === 'number' ? p.fraction : null;
      const bar = h('div', { class: `lab-progress ${frac == null ? 'indeterminate' : ''}` }, h('div'));
      if (frac != null) bar.firstChild.style.width = `${Math.round(frac * 100)}%`;
      let text = run.loading ? 'Reading the whole hand into memory to sample it further; the solution stays on screen' : run.state === 'building' || p.building ? (p.status || 'Building the tree') : (p.status || 'Solving');
      if (mc) {
        const rate = p.deals_per_second || 0;
        const target = run.stopAt || p.total;
        const left = rate > 0 ? (target - p.deals) / rate : null;
        text = `${fmt.num(p.deals / 1e6, 1)} of ${fmt.num(target / 1e6, target < 1e7 ? 1 : 0)} million samples` + (p.ci != null ? `, CI ${fmt.num(p.ci, 2)}` : '')
          + (left != null && left > 1 && !run.userTarget ? `, ${duration(left)} left` : '');
      }
      line = h('div', { class: 'lab-status-run' }, bar, h('span', { role: 'status' }, text));
      const stop = h('button', { type: 'button', class: 'lab-btn danger' }, icon('stop', 14), 'Stop');
      stop.addEventListener('click', () => solver.cancel());
      right.append(stop);
    } else if (run.state === 'failed') {
      line = h('div', { class: 'error-box', role: 'alert' }, run.error);
    } else {
      line = h('span', { class: 'lab-status-done' }, convergenceText(run));
      if (spot.engine === 'monte_carlo') {
        const more = select([[2_000_000, '+2 million'], [10_000_000, '+10 million'], [50_000_000, '+50 million']], 10_000_000);
        more.setAttribute('aria-label', 'Samples to add');
        more.className = 'lab-select';
        const go = h('button', { type: 'button', class: 'lab-btn' }, 'Continue');
        go.addEventListener('click', () => solver.cont(Number(more.value)));
        right.append(more, go);
      }
      const save = h('button', { type: 'button', class: 'lab-btn' }, icon('save', 14), spot.engine === 'monte_carlo' ? 'Save hand' : 'Save spot');
      save.addEventListener('click', () => saveCurrent().catch((e) => toast(e.message, 'error')));
      right.append(save);
    }
    status.append(name, line, right);
    body.hidden = !last;
    turns.parentElement.hidden = !last;
    empty.hidden = !!last || run.state === 'failed';
    if (!last && run.state !== 'failed') clear(empty).append(h('div', { class: 'lab-panel lab-hero-empty' }, h('h2', null, run.spot.open ? 'Opening the hand' : 'Solving'), h('p', null, run.spot.open ? 'A big hand takes a while to read. The matrix and the table open here when it is in memory.' : 'The matrix and the table open here as soon as there is a strategy to show.')));
  }

  function convergenceText(run) {
    const r = last?.result;
    if (run.spot.engine === 'monte_carlo') {
      const deals = run.deals ?? r?.iterations;
      const ci = run.ci ?? r?.ci;
      const parts = [];
      if (deals != null) parts.push(`${fmt.num(deals / 1e6, 1)} million samples`);
      if (ci != null && Number.isFinite(ci)) parts.push(`CI ${fmt.num(ci, 2)}`);
      if (run.cancelled) parts.push('stopped early');
      return parts.join(', ') || 'Ready';
    }
    const ex = r?.exploitability;
    if (Array.isArray(ex)) {
      const max = Math.max(...ex);
      const unit = r.unit?.symbol === '$' ? fmt.money(max, 4) : `${fmt.num(max, 4)} ${r.unit?.symbol || ''}`;
      return `${r.iterations} iterations, exploitability ${unit}${run.cancelled ? ', stopped early' : ''}`;
    }
    return 'Ready';
  }

  // ---- loading ----

  async function load(fresh = false) {
    const run = solver.current;
    if (!run || !(run.session || run.file) || run.state === 'failed' || (solver.busy() && run.state === 'building')) return;
    const mine = ++token;
    try {
      let view = await solver.view(path || '[]', 'main', { fresh });
      if (mine !== token) return;
      if (!path || !view.nodes.has(path)) {
        path = view.root;
        view = await solver.view(path);
        if (mine !== token || !view.nodes.has(path)) return;
      }
      last = view;
      // A flop solve's board is part of it (also when the page was opened after it started).
      const own = solver.current?.spot.args.subtree?.board;
      if (own && !board.startsWith(own)) board = own;
      drawAll();
    } catch (e) {
      if (mine !== token) return;
      clear(turns).append(h('div', { class: 'error-box' }, solver.lostSession(e) ? 'The server no longer has this solution in memory. Solve the spot again, or open the saved hand.' : e.message));
    }
  }

  /**
   * Clicking a seat: the players before him fold (or check where nobody has bet) until he is
   * to act. When that cannot reach him (he has folded, or the hand would end first), back to
   * his last decision on the line.
   */
  async function jumpTo(target) {
    const spot = solver.current?.spot;
    if (!spot || !last) return;
    const mine = token;
    const n = spot.args.stacks.length;
    let at = path;
    let atNode = node;
    let forward = terminal == null;
    for (let guard = 0; forward && guard < n * 2; guard++) {
      if (atNode.player === target) break;
      const i = atNode.actions.findIndex((a) => a.action.trim() === 'F');
      const j = i >= 0 ? i : atNode.actions.findIndex((a) => a.action.trim() === 'X');
      if (j < 0) { forward = false; break; }
      const next = childPath(at, atNode.actions[j].action);
      const view = await solver.view(next);
      if (mine !== token) return;
      const child = view.nodes.get(next);
      if (!child) { forward = false; break; }
      at = next;
      atNode = child;
    }
    if (forward && atNode.player === target) { go(at); return; }
    const steps = lineOf(last.nodes, last.root, path);
    for (let k = steps.length - 1; k >= 0; k--) {
      if (steps[k].node.player === target && steps[k].taken != null) { go(steps[k].node.path); return; }
    }
    toast(`${(spot.seats || [])[target] || 'That player'} cannot be reached by folding from here.`);
  }

  function go(newPath, term = null) {
    path = newPath;
    terminal = term;
    focus = null;
    boardData = null;
    load();
  }

  function drawAll() {
    if (!last) return;
    const spot = solver.current.spot;
    const tree = handTree(fakeHand(spot, last, path));
    node = last.nodes.get(path);
    acts = actionsOf(spot, tree, node);
    drawStatus();
    drawTurns(tree);
    drawTabs();
    drawLegend();
    drawBoardPicker();
    paint();
    drawTools();
    drawTable(tree);
    drawDetails();
    drawSeats();
    drawDynamic();
    if (tab === 'ranges') drawRanges(tree);
    drawCompare();
  }

  // ---- money and units ----

  const isCash = () => solver.current?.spot.kind === 'cash';
  function amount(chips, d = 1) {
    const spot = solver.current.spot;
    if (isCash()) return fmt.money(chips, Number.isInteger(chips) ? 0 : 2);
    return fmt.num(chips / spot.args.big_blind, chips / spot.args.big_blind < 10 ? d : 0).replace(/\.0$/, '');
  }
  function evText(value, { signed = true } = {}) {
    const run = solver.current;
    const unit = last?.result?.unit;
    if (value == null || !Number.isFinite(value)) return '';
    if (run.spot.kind === 'cash' || unit?.kind === 'big_blinds' || unit?.symbol === 'BB' || unit?.symbol === 'bb') return `${signed ? fmt.signed(value, 2) : fmt.num(value, 2)}`;
    if (unit?.symbol === '%') return `${signed ? fmt.signed(value, 2) : fmt.num(value, 2)}%`;
    return signed ? (value < 0 ? '−' : '+') + fmt.money(Math.abs(value), 2) : fmt.money(value, 2);
  }

  /** An EV short enough for a cell: no currency sign, fewer decimals as it grows. */
  function cellEv(v) {
    const a = Math.abs(v);
    const d = a >= 100 ? 0 : a >= 10 ? 1 : 2;
    return (v < 0 ? '−' : '') + a.toLocaleString('en-US', { minimumFractionDigits: d, maximumFractionDigits: d });
  }

  // ---- the line of decisions ----

  function drawTurns(tree) {
    const spot = solver.current.spot;
    const seats = spot.seats || spot.args.stacks.map((_, i) => `P${i + 1}`);
    const steps = lineOf(last.nodes, last.root, path);
    const state = tree.stateOf(path);
    const street = node.street ?? 0;
    clear(turnsHead).append(`${STREETS[street]} (${state ? (isCash() ? fmt.money(state.pot, 0) : `${amount(state.pot)}bb`) : ''}):`);
    clear(turns);
    steps.forEach(({ node: n, taken }, k) => {
      const st = tree.stateOf(n.path);
      const list = actionsOf(spot, tree, n);
      const current = taken == null;
      const chip = h('button', { type: 'button', class: `lab-turn ${current ? 'current' : ''}`, role: 'listitem' },
        h('span', { class: 'top' }, h('span', { class: 'who' }, seats[n.player]), h('span', { class: 'stk' }, st ? amount(st.stacks[n.player]) : '')),
        current
          ? (terminal != null ? h('span', { class: 'act' }, list[terminal]?.label || '') : h('span', { class: 'dots' }, h('i'), h('i'), h('i')))
          : h('span', { class: 'act' }, list[taken]?.label || ''));
      if (!current) chip.addEventListener('click', () => go(n.path));
      if ((n.street ?? 0) > 0 && (k === 0 || (steps[k - 1].node.street ?? 0) !== n.street)) {
        const cards = cardsOf(board);
        const mine = n.street === 1 ? cards.slice(0, 3) : cards.slice(n.street + 1, n.street + 2);
        const group = h('button', { type: 'button', class: 'lab-street', title: `Change the ${STREETS[n.street].toLowerCase()}` },
          h('span', null, STREETS[n.street]), mine.length ? mine.map((c) => cardFace(c, { size: 's' })) : h('span', { class: 'q' }, '?'));
        group.addEventListener('click', () => chooseBoard(n.street));
        turns.append(group);
      }
      turns.append(chip);
    });
    requestAnimationFrame(() => { turns.scrollLeft = turns.scrollWidth; });
  }

  // ---- tabs, legend, matrix ----

  function drawTabs() {
    clear(tabs);
    const items = [['strategy', 'Strategy'], ['ev', 'EV'], ['ranges', 'Ranges']];
    if (solver.current.spot.kind !== 'cash' && solver.current.spot.model !== 'chip') items.push(['compare', 'vs Chip EV']);
    for (const [id, label] of items) {
      const b = h('button', { type: 'button', role: 'tab', class: 'lab-tab', 'aria-selected': String(tab === id) }, label);
      b.addEventListener('click', () => {
        tab = id;
        if (id === 'compare' && !compareOn) { compareOn = true; solver.startCompare(); }
        drawAll();
      });
      tabs.append(b);
    }
    const sw = h('label', { class: 'lab-switch', title: 'Fill each hand only as high as its weight in the range' }, h('span', null, 'Weighted'),
      h('input', { type: 'checkbox', role: 'switch', checked: weighted }), h('i', { 'aria-hidden': 'true' }));
    sw.querySelector('input').addEventListener('change', (e) => { weighted = e.target.checked; paint(); });
    tabs.append(h('span', { class: 'grow' }), sw);
    matrix.hidden = tab === 'ranges' || tab === 'compare';
    legend.hidden = tab === 'ranges' || tab === 'compare';
    ranges.hidden = tab !== 'ranges';
    compare.hidden = tab !== 'compare';
  }

  function stratOf(a, k) {
    if (boardData) return boardData.actions[a.index]?.[k] ?? 0;
    return a.strategy ? a.strategy[k] : 0;
  }
  function reachOf(k) {
    if (boardData) return boardData.reach[k];
    return Array.isArray(node?.reach) ? node.reach[k] : 1;
  }
  function evOf(a, k) {
    if (boardData) return boardData.ev[a.index]?.[k] ?? null;
    return a.ev ? a.ev[k] : null;
  }
  /** The hand's EV with the solved mix, against the first action (fold or check). */
  function handEv(k) {
    let sum = 0;
    let any = false;
    for (const a of acts) {
      const s = stratOf(a, k);
      const e = a.index === 0 ? 0 : evOf(a, k);
      if (e == null) continue;
      sum += s * e;
      if (a.index > 0) any = true;
    }
    return any ? sum : null;
  }

  /** A decision after the flop whose strategy depends on the board, not shown yet. */
  const waitingForBoard = () => (node?.street ?? 0) > 0 && acts.length && acts.every((a) => !a.strategy) && !boardData;

  function drawLegend() {
    clear(legend);
    if (!acts.length) return;
    if (waitingForBoard()) {
      const need = (node.street ?? 0) + 2;
      const have = cardsOf(board).length >= need;
      const pick = h('button', { type: 'button', class: 'lab-btn accent' }, `Select the ${need === 3 ? 'flop' : need === 4 ? 'turn' : 'river'}`);
      pick.addEventListener('click', () => chooseBoard(node.street));
      legend.append(h('div', { class: 'lab-wait' }, have
        ? h('span', { class: 'lab-status-run' }, h('div', { class: 'lab-progress indeterminate' }, h('div')), h('span', null, `Loading the strategy on ${cardsOf(board).slice(0, need).join(' ')}`))
        : h('span', null, `The strategy depends on the ${need === 3 ? 'flop' : need === 4 ? 'turn card' : 'river card'}.`), have ? null : pick));
      return;
    }
    if (boardData) {
      for (const a of acts) {
        let combos = 0;
        for (let k = 0; k < 169; k++) combos += reachOf(k) * stratOf(a, k) * combosOf(k);
        a.combos = combos;
      }
    }
    const total = acts.reduce((s, a) => s + a.combos, 0) || 1;
    const boxes = h('div', { class: 'lab-actions' });
    // A fold where checking is free: offered by the tree, never taken; left out as a study site does.
    const freeCheck = acts.some((a) => a.token.trim() === 'X');
    for (const a of acts) {
      if (freeCheck && a.token.trim() === 'F' && !(a.frequency > 0.0005)) continue;
      const share = boardData ? a.combos / total : a.frequency;
      const copy = h('button', { type: 'button', class: 'lab-copy', title: `Copy the ${a.label} range` }, icon('copy', 14));
      copy.addEventListener('click', (e) => {
        e.stopPropagation();
        const weights = Array.from({ length: 169 }, (_, k) => reachOf(k) * stratOf(a, k));
        navigator.clipboard?.writeText(rangeText(weights)).then(() => toast(`${a.label} range copied`), () => toast('The browser refused the clipboard.', 'error'));
      });
      const box = h('div', { class: `lab-action ${focus === a.index ? 'focused' : ''} ${focus != null && focus !== a.index ? 'muted' : ''}`, role: 'button', tabIndex: 0, title: 'Show this action alone' },
        h('div', { class: 'row1' }, h('span', { class: 'nm' }, a.label), copy),
        h('div', { class: 'row2' }, h('span', { class: 'pc' }, fmt.pct(share, 1)), h('span', { class: 'cb' }, h('b', null, a.strategy || boardData ? fmt.num(a.combos, 2) : ''), h('br'), 'Combos')));
      box.style.background = a.color;
      const pick = () => { focus = focus === a.index ? null : a.index; drawLegend(); paint(); };
      box.addEventListener('click', pick);
      box.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick(); } });
      boxes.append(box);
    }
    const bar = h('div', { class: 'lab-bar', role: 'img', 'aria-label': acts.map((a) => `${a.label} ${fmt.pct(a.frequency, 1)}`).join(', ') });
    for (const a of acts) {
      const share = boardData ? a.combos / total : a.frequency;
      if (share <= 0.0005) continue;
      const i = h('i');
      i.style.width = `${share * 100}%`;
      i.style.background = a.color;
      bar.append(i);
    }
    legend.append(boxes, bar);
  }

  function paint() {
    const spot = solver.current?.spot;
    const any = (acts.some((a) => a.strategy) || boardData) && !waitingForBoard();
    grid.el.classList.toggle('ev-mode', tab === 'ev');
    if (tab === 'ev') {
      const values = [];
      for (let k = 0; k < 169; k++) if (reachOf(k) > 1e-9) { const v = handEv(k); if (v != null) values.push(Math.abs(v)); }
      const scale = Math.max(1e-9, ...values);
      grid.paint((k) => {
        if (!(reachOf(k) > 1e-9) || !any) return { empty: true, describe: `${CLASS_NAMES[k]}: not in range` };
        const v = handEv(k);
        if (v == null) return { empty: true };
        const t = Math.min(1, Math.abs(v) / scale);
        const color = v >= 0 ? `color-mix(in srgb, var(--a-call) ${Math.round(25 + 75 * t)}%, var(--lab-cell-empty))` : `color-mix(in srgb, var(--a-bet2) ${Math.round(25 + 75 * t)}%, var(--lab-cell-empty))`;
        return { segments: [{ fraction: 1, color }], hero: spot?.hero === k, describe: `${CLASS_NAMES[k]}: EV ${evText(v)}` };
      });
      for (const cell of grid.el.querySelectorAll('.hg-cell')) {
        const k = Number(cell.dataset.index);
        let ev = cell.querySelector('.ev');
        if (!ev) { ev = h('span', { class: 'ev' }); cell.append(ev); }
        const v = reachOf(k) > 1e-9 ? handEv(k) : null;
        ev.textContent = v == null || Math.abs(v) < scale * 1e-4 ? '' : cellEv(v);
      }
      return;
    }
    for (const ev of grid.el.querySelectorAll('.ev')) ev.remove();
    grid.paint((k) => {
      const r = reachOf(k);
      if (!(r > 1e-9) || !any) return { empty: true, describe: `${CLASS_NAMES[k]}: not in range` };
      const list = focus == null ? acts : acts.filter((a) => a.index === focus);
      return {
        segments: list.map((a) => ({ fraction: stratOf(a, k), color: a.color })),
        hero: spot?.hero === k,
        hot: pinned === k,
        fill: weighted ? Math.min(1, r) : null,
        describe: `${CLASS_NAMES[k]}: ${acts.map((a) => `${a.label} ${fmt.pct(stratOf(a, k), 0)}`).join(', ')}`,
      };
    });
  }

  // ---- postflop: the board ----

  /** Shows this decision on `cards` (its street's cards). A board that goes on with the same
   *  cards keeps its later ones, so going back to the flop does not forget the turn. */
  async function applyBoard(cards) {
    if (!board.startsWith(cards)) board = cards;
    boardData = null;
    const at = path;
    const key = `${solver.current?.session || solver.current?.file}|${solver.current?.revision}|${at}|${cards}`;
    try {
      if (!boardCache.has(key)) boardCache.set(key, averageCombos(await solver.boardView(at, acts, cards)));
      if (boardCache.size > 300) boardCache.delete(boardCache.keys().next().value);
      // Moved on while it loaded: that decision draws its own.
      if (path !== at) return;
      boardData = boardCache.get(key);
    } catch (e) {
      failedBoard = `${path}|${cards}`;
      toast(e.message, 'error');
    }
    drawAll();
  }

  /** The card picker for `street` (1 flop, 2 turn, 3 river): the earlier streets' cards stay. */
  async function chooseBoard(street = node.street ?? 1) {
    const need = street + 2;
    const cards = cardsOf(board);
    const fixed = street === 1 ? [] : cards.slice(0, street + 1);
    const chosen = await pickBoard({ need, fixed, current: cards.slice(0, need), title: `Select ${street === 1 ? 'the flop' : street === 2 ? 'the turn' : 'the river'}` });
    if (!chosen) return;
    // A new flop or turn: the later cards no longer fit the line.
    board = chosen;
    await applyBoard(chosen);
  }

  function drawBoardPicker() {
    const street = node.street ?? 0;
    const needs = street > 0 && acts.every((a) => !a.strategy);
    boardBox.hidden = !needs;
    if (!needs) return;
    const need = street + 2;
    const have = cardsOf(board);
    const input = textInput(have.join(''), need === 3 ? 'e.g. K72r' : need === 4 ? 'e.g. 5c' : 'e.g. 9h');
    input.dataset.ownEnter = '1';
    input.className = 'lab-input';
    const pick = h('button', { type: 'button', class: 'lab-btn accent' }, 'Select board');
    pick.addEventListener('click', () => chooseBoard(street));
    const note = h('span', { class: 'lab-note' }, need === 3 ? 'Type a flop (Jh9d3d, J84dcs, K72r, K72tt, K72m) and press Enter.' : `Type the ${need === 4 ? 'turn' : 'river'} card and press Enter.`);
    function apply() {
      let r = parseBoard(input.value, need);
      if (r.error && have.length && need > 3) {
        const more = parseBoard(have.slice(0, need - 1).join('') + input.value.replace(/\s+/g, ''), need);
        if (!more.error) r = more;
      }
      if (r.error) { toast(r.error, 'error'); return; }
      board = r.cards.join('');
      applyBoard(board);
    }
    input.addEventListener('keydown', (e) => { if (e.key === 'Enter') apply(); });
    clear(boardBox).append(h('label', { class: 'lab-boardlbl' }, 'Board', input), pick, note);
    if (have.length >= need && !boardData && failedBoard !== `${path}|${have.slice(0, need).join('')}`) {
      applyBoard(have.slice(0, need).join(''));
    } else if (have.length < need && askedBoard !== path) {
      // As on a study site: arriving at a street without its cards opens the picker.
      askedBoard = path;
      chooseBoard(street);
    }
  }

  // ---- tools and the table ----

  function drawTools() {
    clear(tools);
    const back = h('button', { type: 'button', class: 'lab-icon', title: 'One decision back' }, icon('back'));
    const steps = lineOf(last.nodes, last.root, path);
    back.disabled = steps.length < 2 && terminal == null;
    back.addEventListener('click', () => {
      if (terminal != null) { terminal = null; drawAll(); return; }
      if (steps.length >= 2) go(steps[steps.length - 2].node.path);
    });
    const restart = h('button', { type: 'button', class: 'lab-icon', title: 'Back to the first decision' }, icon('restart'));
    restart.addEventListener('click', () => go(last.root));
    const change = h('button', { type: 'button', class: 'lab-outline' }, 'Change Solution');
    change.addEventListener('click', () => onChangeSolution?.(solver.current?.spot));
    tools.append(back, restart, change);
    const source = dynamicSource();
    if (source) {
      const dyn = h('button', { type: 'button', class: 'lab-outline', title: 'Solve this flop with the bet sizes chosen for it' }, source.flop ? 'Dynamic sizing' : 'Solve a flop');
      dyn.addEventListener('click', () => startDynamic(source).catch((e) => toast(e.message, 'error')));
      tools.append(dyn);
    }
  }

  function drawTable(tree) {
    const spot = solver.current.spot;
    const seats = spot.seats || spot.args.stacks.map((_, i) => `P${i + 1}`);
    const n = spot.args.stacks.length;
    const state = tree.stateOf(path);
    const steps = lineOf(last.nodes, last.root, path);
    // What each player last did on this street, for the tag over his seat.
    const street = node.street ?? 0;
    const lastWord = new Array(n).fill(null);
    for (const { node: s, taken } of steps) {
      if (taken == null || (s.street ?? 0) !== street) continue;
      lastWord[s.player] = actionsOf(spot, tree, s)[taken]?.word || null;
    }
    const felt = h('div', { class: 'lab-felt' });
    const ring = h('div', { class: 'lab-oval' });
    felt.append(ring);
    const center = h('div', { class: 'lab-center' });
    if (street > 0 && board) center.append(h('div', { class: 'lab-board' }, boardCards(cardsOf(board).slice(0, street + 2).join(''))));
    if (state) center.append(h('div', { class: 'lab-pot' }, `Pot ${isCash() ? fmt.money(state.pot, 0) : amount(state.pot)}`));
    felt.append(center);
    const button = n === 2 ? 0 : n - 3;
    for (let k = 0; k < n; k++) {
      const p = playerAt(k, n);
      const angle = Math.PI + (k * 2 * Math.PI) / n;
      const x = 50 + 44 * Math.cos(angle);
      const y = 50 + 40 * Math.sin(angle);
      const folded = state?.folded[p];
      const bet = state?.bets[p] || 0;
      const word = lastWord[p] || (bet > 0 ? 'Posts' : null);
      const seat = h('div', { class: `lab-seat ${p === node.player && terminal == null ? 'active' : ''} ${folded ? 'folded' : ''}` },
        h('span', { class: 'cards' }, h('i'), h('i')),
        bet > 0 || (word && word !== 'Fold') ? h('span', { class: 'tag' }, `${word || ''}${bet > 0 ? ` ${amount(bet)}` : ''}`.trim()) : null,
        h('span', { class: 'disc' }, h('span', { class: 'nm' }, seats[p]), h('b', null, state ? amount(state.stacks[p]) : '')),
        p === button ? h('span', { class: 'dealer' }, 'D') : null);
      seat.style.left = `${x}%`;
      seat.style.top = `${y}%`;
      if (!(p === node.player && terminal == null)) {
        seat.classList.add('clickable');
        seat.tabIndex = 0;
        seat.setAttribute('role', 'button');
        seat.title = folded ? `Back to ${seats[p]}'s decision` : `Fold to ${seats[p]}`;
        const pick = () => jumpTo(p).catch((e) => toast(e.message, 'error'));
        seat.addEventListener('click', pick);
        seat.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick(); } });
      }
      felt.append(seat);
    }
    const buttons = h('div', { class: 'lab-buttons' });
    for (const a of acts) {
      if (acts.some((x) => x.token.trim() === 'X') && a.token.trim() === 'F' && !(a.frequency > 0.0005)) continue;
      const child = childPath(node.path, a.token);
      const isTerminal = !last.nodes.has(child);
      const b = h('button', { type: 'button', class: `lab-play ${terminal === a.index ? 'taken' : ''}` }, h('span', null, a.label), h('i', { class: 'freq' }));
      b.style.background = a.color;
      b.querySelector('.freq').style.width = `${Math.round(a.frequency * 100)}%`;
      b.addEventListener('click', () => (isTerminal ? (terminal = a.index, drawAll()) : go(child)));
      if (waitingForBoard()) { b.disabled = true; b.title = 'Choose the board first'; }
      buttons.append(b);
    }
    clear(table).append(
      h('div', { class: 'lab-table-head' }, h('span', null, `Players: ${n - (state ? state.folded.filter(Boolean).length : 0)}`), terminal != null ? h('span', { class: 'over' }, 'Hand over') : null),
      felt, buttons);
  }

  // ---- hand details ----

  function drawDetails() {
    clear(details);
    const k = pinned ?? hover;
    if (k == null || !acts.length || !(reachOf(k) > 1e-9)) {
      details.append(h('div', { class: 'lab-panel lab-details-empty' }, k == null ? 'Point at a hand in the matrix. Click it to keep it here.' : `${CLASS_NAMES[k]} does not reach this decision.`));
      return;
    }
    const segs = acts.map((a) => ({ f: stratOf(a, k), c: a.color })).filter((s) => s.f > 0.0005);
    let at = 0;
    const stops = segs.map((s) => { const a = at; at += s.f * 100; return `${s.c} ${a}%, ${s.c} ${at}%`; });
    const cardEl = h('div', { class: 'lab-details-card' },
      h('div', { class: 'hd' }, h('span', { class: 'hand' }, CLASS_NAMES[k]), h('span', null, 'Freq'), h('span', null, 'EV')),
      acts.map((a) => {
        const f = stratOf(a, k);
        const e = a.index === 0 ? 0 : evOf(a, k);
        return h('div', { class: `ln ${f > 0.0005 ? 'on' : ''}` }, h('span', null, a.label), h('span', null, fmt.pct(f, 0)), h('span', null, e == null ? '' : a.index === 0 ? '0' : evText(e)));
      }),
      h('div', { class: 'ft' }, `${fmt.num(reachOf(k) * combosOf(k), 2)} of ${combosOf(k)} combos${pinned === k ? ', pinned' : ''}`));
    cardEl.style.background = stops.length ? `linear-gradient(to right, ${stops.join(', ')})` : 'var(--lab-cell-empty)';
    details.append(h('div', { class: 'lab-panel lab-details-wrap' }, cardEl));
  }

  // ---- seats: stacks and equity ----

  // ---- dynamic sizing ----

  /**
   * Where a flop solve can start from here: at a decision on the flop (its preflop line and
   * board), or at the end of a preflop line that ends in a call (the flop picked first). Null
   * elsewhere.
   */
  function dynamicSource() {
    const spot = solver.current?.spot;
    if (!spot || !node) return null;
    const street = node.street ?? 0;
    if (spot.args.subtree) {
      // A flop solve already: its sizes can be chosen again, from its first street.
      return street === 1 && spot.dynamic ? { again: true, flop: spot.args.subtree.board } : null;
    }
    if (!spot.args.tree || spot.args.tree.type === 'push_fold') return null;
    const steps = lineOf(last.nodes, last.root, path);
    let pre;
    if (street >= 1) {
      pre = steps.filter((x) => (x.node.street ?? 0) === 0 && x.taken != null);
    } else if (terminal != null && node.actions[terminal]?.action.trim().startsWith('C')) {
      pre = [...steps.filter((x) => x.taken != null), { node, taken: terminal }];
    } else {
      return null;
    }
    const flop = street >= 1 && cardsOf(board).length >= 3 ? cardsOf(board).slice(0, 3).join('') : null;
    return { pre, flop };
  }

  async function startDynamic(source) {
    const spot = solver.current.spot;
    if (source.again) {
      openDynamicDialog({ args: spot.args, spot, onSolve });
      return;
    }
    const flop = source.flop || await pickBoard({ need: 3, title: 'Select the flop' });
    if (!flop) return;
    const tree = handTree(fakeHand(spot, last, path));
    const n = spot.args.stacks.length;
    const steps = source.pre.map((x) => ({ node: x.node, taken: x.taken }));
    const { weights } = rangesAlong(steps, tree, spot, n);
    // The first word of each label is the player's own action; what follows it in a label is
    // forced and belongs to the next street.
    const labels = steps.map((x) => x.node.actions[x.taken].action.split(',')[0].trim());
    const args = flopArgs(spot.args, labels, weights, flop);
    openDynamicDialog({ args, spot, onSolve });
  }

  function drawDynamic() {
    const spot = solver.current?.spot;
    clear(dynBox);
    if (spot?.dynamic) dynBox.append(dynamicPanel(spot, last?.result));
  }

  function drawSeats() {
    const spot = solver.current.spot;
    const r = last.result;
    const seats = spot.seats || r.seats || [];
    const cash = spot.kind === 'cash' || spot.model === 'chip';
    const rows = seats.map((s, i) => {
      const before = r.start_equity?.[i];
      const after = r.ev?.[i];
      return h('div', { class: 'ln' }, h('span', { class: 'who' }, s),
        h('span', null, isCash() ? fmt.money(spot.args.stacks[i], 0) : `${amount(spot.args.stacks[i])}bb`),
        h('span', { class: 'v' }, cash ? evText(after - (before ?? 0)) : evText(after, { signed: false })));
    });
    clear(seatsPanel).append(h('div', { class: 'lab-panel-head' }, cash ? 'EV of the hand (big blinds)' : 'Equity with these strategies'), h('div', { class: 'lab-rank' }, rows));
  }

  // ---- ranges of every player ----

  function drawRanges(tree) {
    const spot = solver.current.spot;
    const steps = lineOf(last.nodes, last.root, path);
    const n = spot.args.stacks.length;
    const { weights, folded } = rangesAlong(steps, tree, spot, n);
    const seats = spot.seats || [];
    const wrap = h('div', { class: 'lab-range-grid' });
    for (let p = 0; p < n; p++) {
      if (folded[p]) continue;
      const w = weights[p];
      const combos = w.reduce((s, x, k) => s + x * combosOf(k), 0);
      if (combos < 0.01) continue;
      const g = createHandGrid({ label: `${seats[p]} range`, small: true });
      g.paint((k) => (w[k] > 1e-6 ? { segments: [{ fraction: w[k], color: 'var(--a-bet1)' }] } : { empty: true }));
      g.el.querySelectorAll('button').forEach((b) => { b.tabIndex = -1; });
      const copy = h('button', { type: 'button', class: 'lab-copy', title: 'Copy this range' }, icon('copy', 14));
      copy.addEventListener('click', () => navigator.clipboard?.writeText(rangeText(w)).then(() => toast(`${seats[p]} range copied`)));
      wrap.append(h('div', { class: 'lab-range' }, h('div', { class: 'hd' }, h('strong', null, seats[p] + (p === node.player ? ' (to act)' : '')), h('span', null, `${fmt.pct(combos / 1326, 1)}`), copy), g.el));
    }
    clear(ranges).append(wrap);
  }

  // ---- against chip EV ----

  let cmpToken = 0;
  async function drawCompare() {
    if (tab !== 'compare') return;
    const run = solver.current;
    clear(compare);
    const cmp = run.compare;
    if (!cmp) { compare.append(h('p', { class: 'lab-note' }, 'Starting the chip EV solve.')); return; }
    if (cmp.state === 'failed') { compare.append(h('div', { class: 'error-box' }, cmp.error)); return; }
    if (cmp.state !== 'idle') {
      compare.append(h('div', { class: 'lab-status-run' }, h('div', { class: 'lab-progress indeterminate' }, h('div')), h('span', null, cmp.progress?.status || 'Solving the same spot under chip EV')));
      return;
    }
    const mine = ++cmpToken;
    let other;
    try { other = await solver.view(path, 'compare'); } catch (e) { compare.append(h('div', { class: 'error-box' }, e.message)); return; }
    if (mine !== cmpToken) return;
    const otherNode = other.nodes.get(path);
    if (!otherNode) { compare.append(h('p', { class: 'lab-note' }, 'This line does not exist under chip EV.')); return; }
    const spot = run.spot;
    const otherActs = actionsOf(spot, handTree(fakeHand(spot, other, `c${path}`)), otherNode);
    const mk = (title, list, reach) => {
      const g = createHandGrid({ label: `${title} strategy`, small: true });
      g.paint((k) => (reach && !(reach[k] > 1e-9) ? { empty: true } : { segments: list.map((a) => ({ fraction: a.strategy ? a.strategy[k] : 0, color: a.color })) }));
      return h('div', { class: 'lab-range' }, h('div', { class: 'hd' }, h('strong', null, title)), g.el);
    };
    const model = MODEL_TITLE[spot.model] || 'ICM';
    const rows = acts.map((a) => {
      const o = otherActs.find((x) => x.token === a.token);
      const d = o ? a.frequency - o.frequency : null;
      return h('div', { class: 'ln' }, h('span', null, a.label), h('span', null, fmt.pct(a.frequency, 1)), h('span', null, o ? fmt.pct(o.frequency, 1) : ''), h('span', { class: 'v' }, d == null ? '' : `${d >= 0 ? '+' : '−'}${(Math.abs(d) * 100).toFixed(1)}`));
    });
    put(compare, h('div', { class: 'lab-range-grid two' }, mk(model, acts, node.reach), mk('Chip EV', otherActs, otherNode.reach)),
      h('div', { class: 'lab-rank' }, h('div', { class: 'ln hd' }, h('span', null, 'Action'), h('span', null, model), h('span', null, 'Chip EV'), h('span', { class: 'v' }, 'Points')), rows));
  }

  // ---- events ----

  const off = solver.on((what) => {
    if (what === 'state') {
      if (solver.current?.state === 'starting') { path = null; last = null; terminal = null; board = solver.current.spot.args.subtree?.board || ''; boardData = null; compareOn = false; if (tab === 'compare') tab = 'strategy'; }
      drawStatus();
      if (solver.current?.state === 'idle' || solver.current?.state === 'running') load();
    } else if (what === 'progress') {
      drawStatus();
      const run = solver.current;
      if (run?.state === 'running' && run.spot.engine === 'monte_carlo' && Date.now() - lookedAt > 5000) { lookedAt = Date.now(); load(true); }
    } else if (what === 'result') {
      load();
    } else if (what === 'compare') {
      drawCompare();
    }
  });

  drawStatus();
  if (solver.current) load();
  return { el, dispose: off };
}
