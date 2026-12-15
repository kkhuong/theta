// The results page: the action line of the hand, the 13x13 strategy grid, the action
// summary, hover details, the range of every player at the decision, and the side-by-side
// comparison with chip EV.

import { fs, joinPath } from '../../js/api.js';
import { actionSeries, describeEntry, handTree, joinPath as childPath, parseRange, STREETS } from '../../js/hand.js';
import { CLASS_NAMES, combosOf, createHandGrid } from './hgrid.js';
import * as solver from './solve.js';
import {
  card, clear, download, field, fmt, h, learnButton, numberInput, pickFile, put, select, textInput, toast,
} from './ui.js';
import { remember } from './recent.js';

const SERIES_VAR = { fold: '--a-fold', check: '--a-check', call: '--a-call', allin: '--a-allin', bet1: '--a-bet1', bet2: '--a-bet2', bet3: '--a-bet3' };
const colorOf = (series) => `var(${SERIES_VAR[series] || '--a-bet4'})`;

const MODEL_TITLE = { icm: 'ICM', fgs: 'FGS', satellite: 'Satellite', chip: 'Chip EV' };

/** A minimal hand for hand.js: the tree index and the table along a line. */
export function fakeHand(spot, viewResult, key) {
  return { args: spot.args, result: { nodes: [...viewResult.nodes.values()], selection: viewResult.result.selection }, version: key, tree: null };
}

/** The decision's actions with names, colours, per-class strategies and EVs. */
export function actionsOf(spot, tree, node) {
  const allIns = node.actions.map((_, i) => {
    const entry = tree.entryOf(node.path, i);
    return entry ? describeEntry(entry, spot.args.big_blind) : null;
  });
  const reach = Array.isArray(node.reach) ? node.reach : null;
  return node.actions.map((a, i) => {
    const d = allIns[i] || { word: a.action, amountBb: null, allIn: false };
    const series = actionSeries(node.actions, i, d.allIn);
    const strategy = Array.isArray(a.strategy) && a.strategy.length === 169 ? a.strategy : a.range != null ? Array.from(parseRange(a.range).classes) : null;
    let combos = 0;
    let evSum = 0;
    let evW = 0;
    if (strategy) {
      for (let k = 0; k < 169; k++) {
        const w = (reach ? reach[k] : 1) * strategy[k] * combosOf(k);
        combos += w;
        if (Array.isArray(a.ev) && a.ev[k] != null && Number.isFinite(a.ev[k])) { evSum += w * a.ev[k]; evW += w; }
      }
    }
    let label = d.word;
    if (spot.kind === 'cash' && d.amount != null) {
      // Dollars, rounded to the game's bet steps.
      const step = spot.increment || 1;
      const dollars = Math.round(d.amount / step) * step;
      label = `${d.word} $${fmt.num(dollars, Number.isInteger(step) ? 0 : 2)}`;
    } else if (d.kind === 'call' || d.kind === 'check') {
      // A call's amount is in the pot already; a forced check after it ("C, X") says nothing new.
      label = d.word.split(',')[0];
    } else if (d.amountBb != null && d.word !== 'All-in') {
      label = `${d.word} ${fmt.num(d.amountBb, d.amountBb < 10 ? 1 : 0)}`;
    }
    return {
      index: i, token: a.action, word: d.word, label,
      series, color: colorOf(series), frequency: a.frequency ?? 0, strategy, ev: Array.isArray(a.ev) ? a.ev : null,
      evBest: Array.isArray(a.ev_vs_best) ? a.ev_vs_best : null, combos, evAvg: evW > 0 ? evSum / evW : null,
    };
  });
}

/** The line from the first decision to `path`: [{ node, taken (index | null) }]. */
export function lineOf(nodes, root, path) {
  const steps = [];
  let at = root;
  for (let guard = 0; guard < 60; guard++) {
    const node = nodes.get(at);
    if (!node) break;
    if (at === path) { steps.push({ node, taken: null }); break; }
    const i = node.actions.findIndex((a) => {
      const child = childPath(at, a.action);
      return path === child || path.startsWith(child.slice(0, -1) + ', ');
    });
    steps.push({ node, taken: i >= 0 ? i : null });
    if (i < 0) break;
    at = childPath(at, node.actions[i].action);
  }
  return steps;
}

/** Each player's range at the end of a line: the product of his strategies along it. */
export function rangesAlong(steps, tree, spot, n) {
  const weights = Array.from({ length: n }, () => new Float64Array(169).fill(1));
  const folded = new Array(n).fill(false);
  for (const { node, taken } of steps) {
    if (taken == null) continue;
    const a = node.actions[taken];
    const strat = Array.isArray(a.strategy) && a.strategy.length === 169 ? a.strategy : a.range != null ? parseRange(a.range).classes : null;
    if (strat) for (let k = 0; k < 169; k++) weights[node.player][k] *= strat[k];
    if (a.action.trim().startsWith('F')) folded[node.player] = true;
  }
  return { weights, folded };
}

/** Per-combo CSVs of a board, averaged into the 169 classes weighted by reach. */
export function averageCombos(csvs) {
  const n = csvs.length;
  const reachSum = new Float64Array(169);
  const seen = new Float64Array(169);
  const strat = Array.from({ length: n }, () => new Float64Array(169));
  const ev = Array.from({ length: n }, () => new Float64Array(169));
  const evw = Array.from({ length: n }, () => new Float64Array(169));
  csvs.forEach((csv, a) => {
    for (const lineText of csv.split('\n').slice(1)) {
      const [, cls, reach, s, , e] = lineText.split(',');
      if (!s) continue;
      const k = CLASS_NAMES.indexOf(cls);
      if (k < 0) continue;
      const w = Number(reach) || 0;
      if (a === 0) { reachSum[k] += w; seen[k] += 1; }
      strat[a][k] += w * Number(s);
      if (e != null && e.trim() !== '' && Number.isFinite(Number(e))) { ev[a][k] += w * Number(e); evw[a][k] += w; }
    }
  });
  return {
    reach: Array.from(reachSum, (w, k) => (seen[k] ? (w > 0 ? Math.min(1, w / seen[k]) : 0) : 0)),
    actions: strat.map((row) => Array.from(row, (v, k) => (reachSum[k] > 0 ? v / reachSum[k] : 0))),
    ev: ev.map((row, a) => Array.from(row, (v, k) => (evw[a][k] > 0 ? v / evw[a][k] : null))),
  };
}
export function resultsPage() {
  const el = h('div', { class: 'stack' });
  let path = null;
  let focus = null;
  let hover = null;
  let terminal = null;
  let board = '';
  let boardData = null;
  let token = 0;
  let last = null;
  let compareOn = false;

  const head = h('div');
  const lineCard = card('Action line', { sub: 'Click an action to follow it. Earlier steps can be changed the same way.' });
  const line = h('div', { class: 'line', role: 'list', 'aria-label': 'Decisions of the hand' });
  lineCard.append(line);
  const main = h('div', { class: 'results-main' });
  const lower = h('div', { class: 'stack' });
  el.append(head, lineCard, main, lower);

  const grid = createHandGrid({ label: 'Strategy by hand', onHover: (i) => { hover = i; drawHover(); } });
  const gridTitle = h('div');
  const legend = h('div', { class: 'legend' });
  const focusBox = h('div', { class: 'row' });
  const boardBox = h('div', { class: 'stack' });
  const gridCard = card(null, { label: 'Strategy grid' }, h('div', { class: 'stack' }, gridTitle, boardBox, grid.el, legend, focusBox));
  const summaryCard = card('Actions', { learn: 'evs' });
  const summaryBody = h('div', { class: 'stack' });
  summaryCard.append(summaryBody);
  const hoverCard = card('Hand details', { sub: 'Point at a hand in the grid, or move with the arrow keys.' });
  const hoverBody = h('div', { class: 'hover-card' });
  hoverCard.append(hoverBody);
  main.append(gridCard, h('div', { class: 'stack' }, summaryCard, hoverCard));

  const compareCard = card('ICM against chip EV', { learn: 'chipev', sub: 'The same spot with every chip worth the same. The difference is what the payouts change.' });
  const compareBody = h('div', { class: 'stack' });
  compareCard.append(compareBody);
  const rangesCard = card('Ranges at this decision', { sub: 'What each player still in the hand holds, given the actions so far.' });
  const rangesBody = h('div', { class: 'ranges-row' });
  rangesCard.append(rangesBody);
  const seatsCard = card('Stacks and equity', { sub: 'Before the hand, and what each player expects from it with these strategies.' });
  const seatsBody = h('div', { class: 'table-wrap' });
  seatsCard.append(seatsBody);
  lower.append(compareCard, rangesCard, seatsCard);
  compareCard.hidden = true;

  // ---- header and run status ----

  function drawHead() {
    const run = solver.current;
    clear(head);
    if (!run) {
      head.append(card(null, { label: 'No results' }, h('div', { class: 'empty-state' },
        h('h2', null, 'Nothing solved yet'),
        h('p', null, 'Set up a tournament or cash spot and press Solve. The results appear here.'),
        h('div', { class: 'row' }, h('a', { class: 'btn', href: '#/spot' }, 'Tournament spot'), h('a', { class: 'btn secondary', href: '#/cash' }, 'Cash game')))));
      lineCard.hidden = true;
      main.hidden = true;
      lower.hidden = true;
      return;
    }
    const spot = run.spot;
    const n = spot.args.stacks.length;
    const model = spot.kind === 'cash' ? 'Chip EV with rake' : spot.model === 'satellite' && spot.form?.satFgs ? 'Satellite, FGS' : MODEL_TITLE[spot.model] || 'ICM';
    const engine = spot.engine === 'monte_carlo' ? 'Full hand, Monte Carlo' : spot.args.tree && spot.args.tree.type !== 'push_fold' ? 'Preflop, exact' : 'Push or fold, exact';
    const status = h('div', { class: 'runbar' });
    const actions = h('div', { class: 'page-actions' });
    const running = solver.busy();
    if (running) {
      const p = run.progress || {};
      const mc = spot.engine === 'monte_carlo' && p.total > 0 && !p.building;
      const frac = mc && !run.userTarget ? p.deals / p.total : typeof p.fraction === 'number' && !(mc && run.userTarget && !p.fraction) ? p.fraction : null;
      const bar = h('div', { class: `progress ${frac == null ? 'indeterminate' : ''}` }, h('div'));
      if (frac != null) bar.firstChild.style.width = `${Math.round(frac * 100)}%`;
      let text = run.loading ? 'Reading the whole hand into memory to sample it further...' : run.state === 'building' || p.building ? (p.status || 'Building the tree...') : (p.status || 'Calculating...');
      if (mc) {
        const rate = p.deals_per_second || 0;
        const left = rate > 0 ? (p.total - p.deals) / rate : null;
        text = `${fmt.num(p.deals / 1e6, 1)} of ${fmt.num(p.total / 1e6, 0)} million samples, ${fmt.num(rate / 1e6, 2)} million a second`
          + (p.ci != null ? `, CI ${fmt.num(p.ci, 2)}` : '')
          + (run.userTarget ? ` (stops at ${fmt.num(p.target_ci, 1)})` : left != null && left > 1 ? `, about ${Math.ceil(left / 60)} min left` : '');
      }
      status.append(bar, h('span', { class: 'status', role: 'status' }, text));
      const stop = h('button', { type: 'button', class: 'btn danger small' }, 'Stop');
      stop.addEventListener('click', () => solver.cancel());
      actions.append(stop);
    } else if (run.state === 'failed') {
      status.append(h('div', { class: 'error-box', role: 'alert' }, run.error));
    } else {
      status.append(h('span', { class: 'status' }, convergenceText(run, last)));
      if (spot.engine === 'monte_carlo') {
        const more = select([[2_000_000, '2 million more'], [10_000_000, '10 million more'], [50_000_000, '50 million more']], 10_000_000);
        more.setAttribute('aria-label', 'Samples to add');
        const go = h('button', { type: 'button', class: 'btn secondary small' }, 'Continue');
        go.addEventListener('click', () => solver.cont(Number(more.value)));
        actions.append(more, go);
        more.style.width = 'auto';
        more.style.height = '30px';
      }
      const save = h('button', { type: 'button', class: 'btn secondary small' }, spot.engine === 'monte_carlo' ? 'Save hand' : 'Save spot');
      save.addEventListener('click', () => saveCurrent().catch((e) => toast(e.message, 'error')));
      actions.append(save);
      if (spot.kind !== 'cash' && spot.model !== 'chip') {
        const cmp = h('button', { type: 'button', class: 'btn secondary small', 'aria-pressed': String(compareOn) }, compareOn ? 'Hide chip EV' : 'Compare with chip EV');
        cmp.addEventListener('click', () => {
          compareOn = !compareOn;
          if (compareOn) solver.startCompare();
          else solver.stopCompare();
          drawHead();
          drawCompare();
        });
        actions.append(cmp);
      }
    }
    const info = h('p', { class: 'muted' }, `${n} players, ${model}, ${engine}`);
    // A Pio export needs a flop with chips behind: not a push-or-fold tree.
    pioBox.hidden = !spot.args.tree || spot.args.tree.type === 'push_fold';
    head.append(card(null, { label: 'Calculation' },
      h('div', { class: 'stack' },
        h('div', { class: 'page-head' }, h('div', null, h('h1', null, spot.name), info), actions),
        status,
        h('div', { class: 'row' }, learnButton(spot.engine === 'monte_carlo' ? 'montecarlo' : 'exploit', spot.engine === 'monte_carlo' ? 'How to read samples and CI' : 'What exploitability means')))));
    lineCard.hidden = !last;
    main.hidden = !last;
    lower.hidden = !last;
  }

  function convergenceText(run, view) {
    const r = view?.result;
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
      return `${r.iterations} iterations, largest exploitability ${unit}${run.cancelled ? ', stopped early' : ''}`;
    }
    return 'Ready';
  }

  // ---- loading a decision ----

  let lookedAt = 0;
  async function load(fresh = false) {
    const run = solver.current;
    if (!run || !(run.session || run.file) || solver.busy() && run.state === 'building') return;
    if (run.state === 'failed') return;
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
      drawAll();
    } catch (e) {
      if (mine !== token) return;
      clear(line).append(h('div', { class: 'error-box' }, solver.lostSession(e) ? 'The server no longer has this calculation in memory (it was restarted, or the calculation expired). Solve the spot again, or open the saved hand.' : e.message));
    }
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
    drawHead();
    drawLine();
    drawDecision();
    drawRanges();
    drawSeats();
    drawCompare();
  }

  // ---- the action line ----

  function drawLine() {
    const spot = solver.current.spot;
    const tree = handTree(fakeHand(spot, last, path));
    const steps = lineOf(last.nodes, last.root, path);
    const seats = spot.seats || spot.args.stacks.map((_, i) => `P${i + 1}`);
    clear(line);
    steps.forEach(({ node, taken }, k) => {
      const state = tree.stateOf(node.path);
      const behind = state ? state.stacks[node.player] / spot.args.big_blind : null;
      const acts = actionsOf(spot, tree, node);
      const isCurrent = taken == null;
      const stepEl = h('div', { class: `step ${isCurrent ? 'current' : ''}`, role: 'listitem', 'aria-label': `${seats[node.player]} decision` },
        (node.street ?? 0) > 0 && (k === 0 || (steps[k - 1].node.street ?? 0) !== node.street) ? h('span', { class: 'street' }, STREETS[node.street]) : null,
        h('div', { class: 'step-head' }, h('span', { class: 'who' }, seats[node.player]), behind != null ? h('span', { class: 'bb' }, fmt.bb(behind)) : null),
        acts.map((a) => {
          const child = childPath(node.path, a.token);
          const isTerminal = !last.nodes.has(child) && !(k + 1 < steps.length && a.index === taken);
          const pressed = a.index === taken || (isCurrent && terminal === a.index);
          const b = h('button', { type: 'button', class: 'step-act', 'aria-current': String(pressed) },
            h('span', { class: 'nm' }, a.label), h('span', { class: 'fq' }, fmt.pct(a.frequency, 0)));
          b.style.setProperty('--dot', a.color);
          b.addEventListener('click', () => {
            if (isTerminal) go(node.path, a.index);
            else go(child);
          });
          return b;
        }));
      line.append(stepEl);
    });
    const end = steps[steps.length - 1];
    if (terminal != null && end && end.taken == null) {
      const a = end.node.actions[terminal];
      line.append(h('div', { class: 'step end', role: 'listitem' }, h('strong', null, 'Hand over'), h('span', null, endText(a.action, seats[end.node.player]))));
    }
    requestAnimationFrame(() => { line.scrollLeft = line.scrollWidth; });
  }

  function endText(token, who) {
    const t = token.trim();
    if (t.startsWith('F')) return `${who} folds; the pot goes to the last player in.`;
    if (t.startsWith('C')) return 'Called: the cards are dealt to showdown.';
    if (t.startsWith('X')) return 'Checked through.';
    return 'All players are all-in or folded.';
  }

  // ---- the decision: grid, summary, hover ----

  let acts = [];
  let node = null;

  function drawDecision() {
    const spot = solver.current.spot;
    const tree = handTree(fakeHand(spot, last, path));
    node = last.nodes.get(path);
    acts = actionsOf(spot, tree, node);
    const seats = spot.seats || [];
    const state = tree.stateOf(path);
    const bb = spot.args.big_blind;
    const street = node.street ?? 0;
    clear(gridTitle).append(h('div', { class: 'row between' },
      h('h2', null, `${seats[node.player] || 'Player'} to act`),
      state ? h('span', { class: 'muted tnum small' }, `Pot ${fmt.bb(state.pot / bb)}, ${seats[node.player]} has ${fmt.bb(state.stacks[node.player] / bb)} behind`) : null));
    clear(boardBox);
    const needsBoard = street > 0 && acts.every((a) => !a.strategy);
    if (needsBoard) drawBoardPicker(street);
    paintGrid();
    clear(legend).append(...acts.map((a) => h('span', null, h('i', { class: 'swatch', style: `background: ${a.color}` }), `${a.label} ${fmt.pct(a.frequency, 1)}`)));
    legend.querySelectorAll('.swatch').forEach((s, i) => { s.style.background = acts[i].color; });
    clear(focusBox);
    const options = [['all', 'All actions'], ...acts.map((a) => [String(a.index), a.label])];
    const show = select(options, focus == null ? 'all' : String(focus));
    show.style.width = 'auto';
    show.style.alignSelf = 'flex-start';
    show.addEventListener('change', () => { focus = show.value === 'all' ? null : Number(show.value); paintGrid(); drawSummary(); });
    focusBox.append(field('Show', show));
    drawSummary();
    drawHover();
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

  function paintGrid() {
    const spot = solver.current?.spot;
    grid.paint((k) => {
      const r = reachOf(k);
      if (!(r > 1e-9)) return { empty: true, describe: `${CLASS_NAMES[k]}: not in range` };
      const any = acts.some((a) => a.strategy) || boardData;
      if (!any) return { empty: true };
      const segments = (focus == null ? acts : acts.filter((a) => a.index === focus)).map((a) => ({ fraction: stratOf(a, k), color: a.color }));
      return {
        segments,
        hero: spot?.hero === k,
        describe: `${CLASS_NAMES[k]}: ${acts.map((a) => `${a.label} ${fmt.pct(stratOf(a, k), 0)}`).join(', ')}`,
      };
    });
  }

  function evUnit(value, { signed = true } = {}) {
    const run = solver.current;
    const unit = last?.result?.unit;
    if (value == null || !Number.isFinite(value)) return 'n/a';
    if (run.spot.kind === 'cash' || unit?.kind === 'big_blinds' || unit?.symbol === 'BB' || unit?.symbol === 'bb') return `${signed ? fmt.signed(value, 2) : fmt.num(value, 2)} BB`;
    if (unit?.symbol === '%') return `${signed ? fmt.signed(value, 2) : fmt.num(value, 2)}%`;
    return signed ? (value < 0 ? '−' : '+') + fmt.money(Math.abs(value), 2) : fmt.money(value, 2);
  }
  function evPool(value) {
    const pool = solver.current?.spot.prizePool;
    if (!pool || value == null || !Number.isFinite(value) || solver.current.spot.kind === 'cash') return null;
    return `${fmt.signed((value / pool) * 100, 3)}% of the prize money left`;
  }

  function drawSummary() {
    clear(summaryBody);
    if (!acts.length) return;
    if (boardData) {
      // On a board: combos and EVs from the per-combo strategies.
      for (const a of acts) {
        let combos = 0;
        let evSum = 0;
        let evW = 0;
        for (let k = 0; k < 169; k++) {
          const w = reachOf(k) * stratOf(a, k) * combosOf(k);
          combos += w;
          const e = evOf(a, k);
          if (e != null) { evSum += w * e; evW += w; }
        }
        a.combos = combos;
        a.evAvg = evW > 0 ? evSum / evW : null;
      }
    }
    const total = acts.reduce((s, a) => s + a.combos, 0);
    const bar = h('div', { class: 'strat-bar', role: 'img', 'aria-label': acts.map((a) => `${a.label} ${fmt.pct(a.frequency, 1)}`).join(', ') },
      acts.filter((a) => a.frequency > 0.001).map((a) => {
        const i = h('i', null, a.frequency > 0.08 ? fmt.pct(a.frequency, 0) : '');
        i.style.width = `${a.frequency * 100}%`;
        i.style.background = a.color;
        return i;
      }));
    const first = acts[0];
    const rows = acts.map((a) => {
      const tr = h('tr', { class: 'clickable action-row', 'aria-selected': String(focus === a.index), tabIndex: 0 },
        h('td', null, h('span', { class: 'swatch' }), a.label),
        h('td', { class: 'num' }, fmt.pct(a.frequency, 1)),
        h('td', { class: 'num' }, a.strategy || boardData ? fmt.num(a.combos, 1) : 'n/a'),
        h('td', { class: 'num' }, a.index === 0 ? '' : evUnit(a.evAvg)));
      tr.querySelector('.swatch').style.background = a.color;
      const pick = () => { focus = focus === a.index ? null : a.index; drawDecision(); };
      tr.addEventListener('click', pick);
      tr.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick(); } });
      return tr;
    });
    put(summaryBody, bar,
      h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Action'), h('th', { class: 'num' }, 'Frequency'), h('th', { class: 'num' }, 'Combos'), h('th', { class: 'num' }, `EV vs ${first.word.toLowerCase()}`))),
        h('tbody', null, rows)),
      h('p', { class: 'small muted tnum' }, `${fmt.num(total, 1)} of 1,326 combinations reach this decision. Click an action to show it alone in the grid.`));
  }

  function drawHover() {
    clear(hoverBody);
    if (hover == null || !acts.length) {
      put(hoverBody, h('p', { class: 'muted small' }, 'No hand selected.'));
      return;
    }
    const k = hover;
    const r = reachOf(k);
    const name = CLASS_NAMES[k];
    if (!(r > 1e-9)) {
      put(hoverBody, h('div', { class: 'hand' }, name), h('p', { class: 'muted' }, 'This hand does not reach this decision.'));
      return;
    }
    const first = acts[0];
    const rows = acts.map((a) => {
      const ev = evOf(a, k);
      const pool = a.index === 0 ? null : evPool(ev);
      return h('tr', null,
        h('td', null, h('span', { class: 'swatch', style: '' }), a.label),
        h('td', { class: 'num' }, fmt.pct(stratOf(a, k), 1)),
        h('td', { class: 'num' }, a.index === 0 ? '0' : evUnit(ev), pool ? h('div', { class: 'small muted' }, pool) : null));
    });
    rows.forEach((tr, i) => { tr.querySelector('.swatch').style.background = acts[i].color; });
    const best = acts.reduce((b, a) => { const e = a.index === 0 ? 0 : evOf(a, k); return e != null && (b == null || e > b.e) ? { a, e } : b; }, null);
    put(hoverBody, 
      h('div', { class: 'row between' }, h('div', { class: 'hand' }, name), h('span', { class: 'muted small tnum' }, `${fmt.num(r * combosOf(k), 2)} of ${combosOf(k)} combos`)),
      h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Action'), h('th', { class: 'num' }, 'Play'), h('th', { class: 'num' }, `EV vs ${first.word.toLowerCase()}`))),
        h('tbody', null, rows)),
      best ? h('p', { class: 'small muted' }, `Best by EV: ${best.a.label}.`) : null);
  }

  // ---- postflop decisions of a Monte Carlo hand: per board ----

  function drawBoardPicker(street) {
    const need = street + 2;
    const input = textInput(board, need === 3 ? 'e.g. Ks8d3c' : need === 4 ? 'e.g. Ks8d3c2h' : 'e.g. Ks8d3c2h7s');
    input.dataset.ownEnter = '1';
    const show = h('button', { type: 'button', class: 'btn small' }, 'Show on this board');
    const note = h('p', { class: 'small muted' }, `Postflop strategies depend on the board. Enter the ${need === 3 ? 'flop' : need === 4 ? 'flop and turn' : 'whole board'}.`);
    const err = h('div', { class: 'error-box', hidden: true });
    async function apply() {
      err.hidden = true;
      const cards = input.value.replace(/\s+/g, '');
      if (cards.length !== need * 2) { err.textContent = `Enter ${need} cards, like ${need === 3 ? 'Ks8d3c' : 'Ks8d3c2h'}.`; err.hidden = false; return; }
      board = cards;
      show.disabled = true;
      try {
        const csvs = await solver.boardView(path, acts, board);
        boardData = averageCombos(csvs);
        paintGrid();
        drawSummary();
        drawHover();
        note.textContent = `On ${board}: each cell averages the hand’s combos, weighted by how often they get here.`;
      } catch (e) {
        err.textContent = e.message;
        err.hidden = false;
      } finally {
        show.disabled = false;
      }
    }
    show.addEventListener('click', apply);
    input.addEventListener('keydown', (e) => { if (e.key === 'Enter') apply(); });
    put(boardBox, h('div', { class: 'form-row' }, field('Board', input), h('div', { class: 'field' }, show)), note, err, learnButton('abstraction', 'Why postflop is approximate'));
    if (board.length === need * 2) apply();
  }



  // ---- ranges of every player ----

  function drawRanges() {
    const spot = solver.current.spot;
    const tree = handTree(fakeHand(spot, last, path));
    const steps = lineOf(last.nodes, last.root, path);
    const n = spot.args.stacks.length;
    const { weights, folded } = rangesAlong(steps, tree, spot, n);
    const seats = spot.seats || [];
    clear(rangesBody);
    for (let p = 0; p < n; p++) {
      if (folded[p]) continue;
      const w = weights[p];
      const combos = w.reduce((s, x, k) => s + x * combosOf(k), 0);
      if (combos < 0.01) continue;
      const g = createHandGrid({ label: `${seats[p]} range`, small: true });
      g.paint((k) => (w[k] > 1e-6 ? { segments: [{ fraction: w[k], color: 'var(--brand)' }], describe: `${CLASS_NAMES[k]} ${fmt.pct(w[k], 0)}` } : { empty: true }));
      g.el.querySelectorAll('button').forEach((b) => { b.tabIndex = -1; });
      rangesBody.append(h('div', { class: 'range-card' },
        h('h3', null, `${seats[p]}${p === node.player ? ' (to act)' : ''}`, h('span', null, `${fmt.pct(combos / 1326, 1)}, ${fmt.num(combos, 0)} combos`)),
        g.el));
    }
  }

  // ---- seats ----

  function drawSeats() {
    const spot = solver.current.spot;
    const r = last.result;
    const seats = spot.seats || r.seats;
    const sat = spot.model === 'satellite' ? spot.form?.satValue : null;
    const isCash = spot.kind === 'cash' || spot.model === 'chip';
    const head = h('tr', null, h('th', null, 'Seat'), h('th', { class: 'num' }, 'Stack'),
      h('th', { class: 'num' }, isCash ? 'EV of the hand' : 'Equity before'), isCash ? null : h('th', { class: 'num' }, 'Equity with these strategies'),
      isCash ? null : h('th', { class: 'num' }, 'Change'), sat ? h('th', { class: 'num' }, 'Seat chance') : null);
    const rows = seats.map((s, i) => {
      const before = r.start_equity?.[i];
      const after = r.ev?.[i];
      const fmtEq = (x) => evUnit(x, { signed: false });
      return h('tr', null,
        h('td', { class: 'seat' }, s),
        h('td', { class: 'num' }, spot.kind === 'cash' ? `${fmt.money(spot.args.stacks[i], 0)} (${fmt.bb(spot.args.stacks[i] / spot.args.big_blind, 0)})` : fmt.bb(spot.args.stacks[i] / spot.args.big_blind)),
        isCash ? h('td', { class: 'num' }, evUnit(after - (before ?? 0))) : h('td', { class: 'num' }, fmtEq(before)),
        isCash ? null : h('td', { class: 'num' }, fmtEq(after)),
        isCash ? null : h('td', { class: 'num' }, evUnit(after - before)),
        sat ? h('td', { class: 'num' }, fmt.pct(after / sat, 1)) : null);
    });
    clear(seatsBody).append(h('table', { class: 'tbl' }, h('thead', null, head), h('tbody', null, rows)));
  }

  // ---- comparison with chip EV ----

  let cmpToken = 0;
  async function drawCompare() {
    const run = solver.current;
    compareCard.hidden = !compareOn || !run?.compare;
    if (compareCard.hidden) return;
    const cmp = run.compare;
    clear(compareBody);
    if (cmp.state === 'failed') { put(compareBody, h('div', { class: 'error-box' }, cmp.error)); return; }
    if (cmp.state !== 'idle') {
      const p = cmp.progress || {};
      put(compareBody, h('div', { class: 'runbar' }, h('div', { class: 'progress indeterminate' }, h('div')), h('span', { class: 'status' }, p.status || 'Solving the chip EV version...')));
      return;
    }
    const mine = ++cmpToken;
    let other;
    try {
      other = await solver.view(path, 'compare');
    } catch (e) {
      put(compareBody, h('div', { class: 'error-box' }, e.message));
      return;
    }
    if (mine !== cmpToken) return;
    const otherNode = other.nodes.get(path);
    if (!otherNode) { put(compareBody, h('p', { class: 'muted' }, 'This line does not exist under chip EV (the tree differs here).')); return; }
    const spot = run.spot;
    const tree = handTree(fakeHand(spot, other, `c${path}`));
    const otherActs = actionsOf(spot, tree, otherNode);
    const mk = (title, list, reach) => {
      const g = createHandGrid({ label: `${title} strategy`, small: true });
      g.paint((k) => (reach && !(reach[k] > 1e-9) ? { empty: true } : { segments: list.map((a) => ({ fraction: a.strategy ? a.strategy[k] : 0, color: a.color })) }));
      g.el.querySelectorAll('button').forEach((b) => { b.tabIndex = -1; });
      return h('div', { class: 'stack tight' }, h('h3', null, title), g.el);
    };
    const model = MODEL_TITLE[spot.model] || 'ICM';
    compareCard.querySelector('h2').textContent = `${model} against chip EV`;
    const rows = acts.map((a) => {
      const o = otherActs.find((x) => x.token === a.token);
      const d = o ? a.frequency - o.frequency : null;
      return h('tr', null, h('td', null, a.label), h('td', { class: 'num' }, fmt.pct(a.frequency, 1)), h('td', { class: 'num' }, o ? fmt.pct(o.frequency, 1) : 'n/a'),
        h('td', { class: 'num' }, d == null ? '' : `${d >= 0 ? '+' : '−'}${(Math.abs(d) * 100).toFixed(1)} pts`));
    });
    put(compareBody, 
      h('div', { class: 'compare-grids' }, mk(model, acts, node.reach), mk('Chip EV', otherActs, otherNode.reach)),
      h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Action'), h('th', { class: 'num' }, model), h('th', { class: 'num' }, 'Chip EV'), h('th', { class: 'num' }, 'Difference'))), h('tbody', null, rows)));
  }

  // ---- files ----

  async function saveCurrent() {
    const run = solver.current;
    const spot = run.spot;
    if (spot.engine === 'monte_carlo') {
      // theta's format by default; a name ending in .hrcz writes HRC's.
      const target = await pickFile({ mode: 'save', title: 'Save hand (.theta, or .hrcz for HRC)', exts: ['theta', 'hrcz'], name: `${(spot.name || 'hand').replace(/[\\/:*?"<>|]/g, '')}.theta` });
      if (!target) return;
      await solver.saveHand(target);
      remember({ name: spot.name, path: target, kind: spot.kind, form: spot.form, engine: spot.engine });
      toast(`Saved to ${target}`);
    } else {
      const target = await pickFile({ mode: 'save', title: 'Save spot', exts: ['json'], name: `${(spot.name || 'spot').replace(/[\\/:*?"<>|]/g, '')}.json` });
      if (!target) return;
      const { run: call } = await import('../../js/api.js');
      await call('hand_config', { nash: spot.args, save: target });
      remember({ name: spot.name, path: target, kind: spot.kind, form: spot.form, engine: spot.engine });
      toast(`Saved to ${target}. Opening it solves the spot again in seconds.`);
    }
  }

  async function exportPio() {
    const info = await fs.info();
    const out = joinPath(info.work, `pio-export-${Date.now().toString(36)}.json`, info.separator);
    await solver.pioExport(path, out);
    download(out);
    toast('Pio export written; your browser downloads it.');
  }

  const pioButton = h('button', { type: 'button', class: 'btn secondary small' }, 'Export this spot to PioSolver');
  pioButton.addEventListener('click', () => exportPio().catch((e) => toast(e.message, 'error')));
  const pioBox = h('div', { class: 'row' }, learnButton('pio', 'What is a Pio export?', lineCard), pioButton);
  lineCard.querySelector('.card-head .row').append(pioBox);

  // ---- events ----

  const off = solver.on((what) => {
    if (what === 'state') {
      if (solver.current?.state === 'starting') { path = null; last = null; terminal = null; board = ''; compareOn = false; compareCard.hidden = true; }
      drawHead();
      if (solver.current?.state === 'idle' || solver.current?.state === 'running') load();
    } else if (what === 'progress') {
      drawHead();
      // A Monte Carlo run: look at the hand now and then while it samples.
      const run = solver.current;
      if (run?.state === 'running' && run.spot.engine === 'monte_carlo' && Date.now() - lookedAt > 5000) {
        lookedAt = Date.now();
        load(true);
      }
    } else if (what === 'result') {
      load();
    } else if (what === 'compare') {
      drawCompare();
    }
  });

  drawHead();
  if (solver.current) load();
  return { el, dispose: off };
}

export { numberInput };
