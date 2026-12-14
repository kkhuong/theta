// HRC's "Node Details" dialog for the selected action: the tabs "Line EV
// Sampling" (operation line_stats) and "Bunching" (operation bunching). Both
// sample as jobs of the server, on all cores: the tables fill while the job
// runs, and Stop keeps what was sampled. Line EV Sampling can sample until it
// is stopped, as HRC's panel does, and be paused and resumed: the job keeps
// its counters while it waits (operation line_stats_control).

import { displayUnit } from '../detail.js';
import { run as callOp } from '../api.js';
import { h, clear, field, num, pct, plain, svg } from '../dom.js';
import { seatsOf } from '../hand.js';
import { runJob } from '../jobs.js';
import { handPath } from '../mclive.js';
import { openModal } from '../widgets/modal.js';
import { createTabs } from '../widgets/tabs.js';
import { boardField, cardsNeeded, ensureStyles, entryText, isComplete, isSolved, lineText, nodeArg, registerHandCommand, selectionOf, sourceOf, streetOf } from './hm-common.js';

const select = (options, attrs = {}) => h('select', attrs, options.map(([value, label]) => h('option', { value }, label)));

let sessions = 0;

/**
 * Start / Stop, a progress bar and a status line around one sampling job. With `pausable`
 * (line_stats) also Pause / Resume: the request gets a session name, under which
 * line_stats_control pauses and resumes the job.
 */
function sampler({ startLabel, again, operation, args, onResult, pausable = false }) {
  const start = h('button', { type: 'button', class: 'primary' }, startLabel);
  const pause = h('button', { type: 'button', disabled: true, hidden: !pausable, title: 'Pause; what has been sampled stays shown, and Resume goes on adding hands' }, 'Pause Sampling');
  const stop = h('button', { type: 'button', disabled: true, title: 'Stop; what has been sampled is kept' }, 'Stop');
  const bar = h('div', { class: 'progress', role: 'progressbar', 'aria-label': 'Progress of the sampling', 'aria-valuemin': 0, 'aria-valuemax': 100, hidden: true }, h('span'));
  const status = h('span', { class: 'hint', role: 'status' });
  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  let control = null;
  let closed = false;
  let session = null;
  let paused = false;
  let pinged = 0;
  const steer = (action) => callOp('line_stats_control', { session, action });

  async function go() {
    if (control) return;
    error.hidden = true;
    let request;
    try {
      request = await args();
    } catch (e) {
      error.hidden = false;
      clear(error).append(h('strong', null, 'Error'), ` ${e.message}`);
      return;
    }
    control = {};
    if (pausable) {
      session = `node-details-${Date.now()}-${++sessions}`;
      request.session = session;
      paused = false;
      pinged = Date.now();
      pause.textContent = 'Pause Sampling';
      pause.disabled = false;
    }
    start.disabled = true;
    stop.disabled = false;
    bar.hidden = false;
    bar.firstChild.style.width = '0%';
    bar.classList.remove('indeterminate');
    status.textContent = 'Starting...';
    const started = Date.now();
    try {
      const result = await runJob(operation, request, {
        control,
        onProgress(p) {
          if (closed) return;
          // Without an end (line_stats with hands: 0) there is no fraction: the bar stays full.
          const endless = p.fraction == null;
          bar.firstChild.style.width = endless ? '100%' : `${Math.round(p.fraction * 100)}%`;
          if (endless) bar.removeAttribute('aria-valuenow');
          else bar.setAttribute('aria-valuenow', Math.round(p.fraction * 100));
          bar.classList.toggle('paused', !!p.paused);
          status.textContent = `${p.status || ''}${p.deals_per_second && !p.paused ? ` · ${plain(p.deals_per_second / 1000, 0)} k/s` : ''}${p.threads > 1 ? ` · ${p.threads} threads` : ''}`;
          if (pausable && !pause.dataset.busy) {
            paused = !!p.paused;
            pause.textContent = paused ? 'Resume Sampling' : 'Pause Sampling';
            // The server stops a sampling nobody asks about any more (a closed window).
            if (Date.now() - pinged > 20000) {
              pinged = Date.now();
              steer('ping').catch(() => {});
            }
          }
          if (p.partial) onResult(p.partial, true);
        },
      });
      if (closed) return;
      onResult(result, false);
      status.textContent = `${result.cancelled ? 'Stopped' : 'Finished'} after ${((Date.now() - started) / 1000).toFixed(1)} s.`;
      start.textContent = again;
    } catch (e) {
      if (closed) return;
      status.textContent = '';
      error.hidden = false;
      clear(error).append(h('strong', null, 'Error'), ` ${e.message}`);
    } finally {
      control = null;
      session = null;
      start.disabled = false;
      stop.disabled = true;
      pause.disabled = true;
      pause.textContent = 'Pause Sampling';
      delete pause.dataset.busy;
      bar.hidden = true;
      bar.classList.remove('paused');
    }
  }
  start.addEventListener('click', go);
  pause.addEventListener('click', async () => {
    if (!control || !session || pause.dataset.busy) return;
    const want = paused ? 'resume' : 'pause';
    pause.dataset.busy = '1';
    pause.disabled = true;
    try {
      await steer(want);
      paused = want === 'pause';
      pause.textContent = paused ? 'Resume Sampling' : 'Pause Sampling';
      if (paused) status.textContent = 'Pausing...';
    } catch (e) {
      // The job is over, or starts only now: its next report or its end says where it stands.
    } finally {
      // The next reports may still be those from before the click.
      setTimeout(() => { delete pause.dataset.busy; if (control) pause.disabled = false; }, 600);
    }
  });
  stop.addEventListener('click', () => {
    stop.disabled = true;
    status.textContent = 'Stopping...';
    control?.cancel?.();
    if (control) control.cancelled = true;
  });
  return {
    el: h('div', { class: 'hm-sampler' }, h('div', { class: 'tool-row' }, start, pause, stop, status), bar, error),
    start: go,
    running: () => !!control,
    dispose() {
      closed = true;
      if (control) {
        control.cancelled = true;
        control.cancel?.();
      }
    },
  };
}

// ---- Line EV Sampling ----

const STAT_ROWS = [
  ['cbet', 'CBet'], ['fold_to_cbet', 'Fold CBet'], ['check_raise', 'Check-Raise'], ['donk', 'Donk'], ['probe', 'Probe'],
];
const share = (x, digits = 0) => (x == null ? '--' : `${(x * 100).toFixed(digits)}%`);
const factor = (x) => (x == null ? '--' : x.toFixed(2));

function lineStatsTab(hand, sel) {
  if (!isComplete(hand)) {
    return h('div', null, h('p', { class: 'note' }, hand.viewer
      ? 'Line EV Sampling plays hands out through the whole tree, which a hand opened for viewing does not hold. Load the complete save (.hrcz) to use it; HRC does not offer it in its viewer either.'
      : 'Line EV Sampling needs a hand of the Monte Carlo engine that has been built.'));
  }
  const seats = seatsOf(hand);
  const { decision, entry } = sel;
  const choices = [];
  if (entry.next) choices.push([entry.childPath, `${seats[entry.next.player]} after ${lineText(hand, decision.path, sel.action)} (${streetOf(entry.next)})`]);
  choices.push([decision.path, `${seats[decision.player]} at the selected decision: ${lineText(hand, decision.path)} (${streetOf(decision)})`]);
  const node = select(choices);
  const nodeOf = () => sel.tree.byPath.get(node.value);
  const hands = h('input', { type: 'number', min: 1, step: 1, value: 100000, 'aria-label': 'Number of hands to sample' });
  // HRC's panel samples until "Pause Sampling" is pressed.
  const amount = select([['stopped', 'Until stopped'], ['hands', 'A number of hands']], { 'aria-label': 'How long to sample' });
  const syncAmount = () => { hands.hidden = amount.value !== 'hands'; };
  amount.addEventListener('change', syncAmount);
  syncAmount();
  const unit = select([['table_equity', 'Big blinds, or % of the table\'s equity'], ['regular_prizes', 'Big blinds, or % of the regular prizes'], ['base', 'Chips or prize money']]);
  // Starts with the display unit of the hand views (Preferences > Display).
  unit.value = displayUnit();
  const player = select(seats.map((s, i) => [String(i), s]));
  const scope = select([['', 'All actions']]);
  const fixed = hand.args.subtree?.board || '';
  const board = boardField({ value: hand.board || fixed, fixed, max: 5 });
  const boardHint = h('p', { class: 'hint' });
  const results = h('div', { class: 'hm-results' }, h('p', { class: 'hint' }, 'Start sampling below: hands that reach the decision are dealt and played out by the solved strategies.'));
  let last = null;

  function syncNode() {
    const d = nodeOf();
    player.value = String(d.player);
    const tree = sel.tree;
    clear(scope).append(h('option', { value: '' }, 'All actions'), ...d.actions.map((_, i) => h('option', { value: i }, `When ${entryText(hand, tree.entryOf(d.path, i))}`)));
    const need = cardsNeeded(d);
    boardHint.textContent = fixed ? 'A postflop calculation plays on its own board; later cards can be added.'
      : need ? `The decision is on the ${streetOf(d).toLowerCase()}: the board needs at least ${need} cards.` : 'Optional before the flop: restricts the run-outs to this board.';
    last = null;
    clear(results).append(h('p', { class: 'hint' }, 'Start sampling: hands that reach the decision are dealt and played out by the solved strategies.'));
  }

  function draw() {
    if (!last) return;
    const r = last;
    const p = Number(player.value);
    const s = scope.value === '' ? null : Number(scope.value);
    const row = (label, shareText, summary, cls = '') => h('tr', { class: cls }, h('th', { scope: 'row' }, label), h('td', { class: 'numeric' }, shareText), h('td', { class: 'numeric' }, plain(summary.n, 0)),
      ...['avg', 'min', 'max', 'sd'].map((k) => h('td', { class: 'numeric' }, summary[k] == null ? '--' : num(summary[k], 3))));
    const actor = r.seats[r.player];
    const table = h('table', { class: 'data' },
      h('caption', null, `Results of ${r.seats[p]} in ${r.unit}${r.board ? `, run-outs restricted to ${r.board}` : ''}`),
      h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Line'), h('th', { scope: 'col', class: 'numeric' }, 'Share'), h('th', { scope: 'col', class: 'numeric' }, 'Samples'),
        h('th', { scope: 'col', class: 'numeric' }, 'EV avg'), h('th', { scope: 'col', class: 'numeric' }, 'Min'), h('th', { scope: 'col', class: 'numeric' }, 'Max'), h('th', { scope: 'col', class: 'numeric' }, 'SD'))),
      h('tbody', null,
        row(`${actor} overall strategy`, '100%', r.results[p], 'hm-total'),
        r.actions.map((a) => row(`${actor} ${a.label}`, pct(a.share, 2), a.results[p]))));
    const stats = (s == null ? r.stats : r.actions[s].stats)[p];
    const scopeText = s == null ? 'All actions' : `When ${actor} ${r.actions[s].label}`;
    const streets = (label, values, fmt) => h('tr', null, h('th', { scope: 'row' }, label), values.map((v) => h('td', { class: 'numeric' }, fmt(v))));
    const statTable = h('table', { class: 'data' },
      h('caption', null, `${r.seats[p]} stats, scope: ${scopeText} (${plain(stats.hands, 0)} hands; experimental, HRC's definitions)`),
      h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Statistic'), ['Overall', 'Flop', 'Turn', 'River'].map((t) => h('th', { scope: 'col', class: 'numeric' }, t)))),
      h('tbody', null,
        h('tr', null, h('th', { scope: 'row' }, 'PFR'), h('td', { class: 'numeric' }, share(stats.pfr, 1)), h('td', { colSpan: 3 })),
        h('tr', null, h('th', { scope: 'row' }, 'VPIP'), h('td', { class: 'numeric' }, share(stats.vpip, 1)), h('td', { colSpan: 3 })),
        h('tr', null, h('th', { scope: 'row' }, 'WTSD'), h('td', { class: 'numeric' }, share(stats.wtsd, 1)), h('td', { colSpan: 3 })),
        streets('AF', stats.af, factor), streets('AFq', stats.afq, share),
        STAT_ROWS.map(([key, label]) => streets(label, stats[key], share))));
    clear(results).append(h('div', { class: 'table-wrap' }, table), h('div', { class: 'table-wrap' }, statTable));
  }

  const run = sampler({
    startLabel: 'Start Sampling', again: 'Sample Again', operation: 'line_stats', pausable: true,
    async args() {
      const d = nodeOf();
      const count = amount.value === 'hands' ? Number(hands.value) : 0;
      if (amount.value === 'hands' && (!Number.isInteger(count) || count < 1)) throw new Error('Hands: enter a whole number of at least 1.');
      const cards = board.get();
      if (cardsNeeded(d) > cards.length / 2) throw new Error(`Choose a board of at least ${cardsNeeded(d)} cards: the decision is on the ${streetOf(d).toLowerCase()}.`);
      // The hand where the server keeps it ("live:<id>"), or the file of a hand opened for viewing.
      const request = { path: await handPath(hand), node: nodeArg(d.path), hands: count, display: unit.value, threads: 0 };
      if (cards && cards !== fixed) request.board = cards;
      return request;
    },
    onResult(result) {
      last = result;
      draw();
    },
  });

  node.addEventListener('change', syncNode);
  player.addEventListener('change', draw);
  scope.addEventListener('change', draw);
  // The unit is applied by the server: a sampling of a number of hands is repeated in the other
  // unit; one without an end is not started by itself.
  unit.addEventListener('change', () => { if (last && !run.running() && amount.value === 'hands') run.start(); });
  syncNode();

  const el = h('div', { class: 'hm-linestats' },
    field('Decision', node, 'HRC opens the panel on the node below the selected action.'),
    h('div', { class: 'field-row four' }, field('Sample', h('div', { class: 'hm-amount' }, amount, hands), 'Pause keeps the result and Resume adds hands to it.'), field('Display Unit', unit), field('Player', player), field('Stats Scope', scope)),
    h('div', { class: 'field' }, h('label', { for: board.input.id }, 'Board'), board.el, boardHint),
    run.el, results);
  el.dispose = run.dispose;
  return el;
}

// ---- Bunching ----

const RANK_NAMES = { 2: 'Deuces', 3: 'Threes', 4: 'Fours', 5: 'Fives', 6: 'Sixes', 7: 'Sevens', 8: 'Eights', 9: 'Nines', T: 'Tens', J: 'Jacks', Q: 'Queens', K: 'Kings', A: 'Aces' };

/** Cards left per rank against a deck without bunching: bars above and below the baseline. */
function rankChart(step, ranks, readout) {
  const W = 560, H = 210, left = 46, right = 12, top = 16, bottom = 28;
  const diffs = step.remaining.map((v) => v - step.baseline_remaining);
  const span = Math.max(0.02, ...diffs.map(Math.abs)) * 1.15;
  const y = (v) => top + ((span - v) / (2 * span)) * (H - top - bottom);
  const band = (W - left - right) / 13;
  const el = svg('svg', { viewBox: `0 0 ${W} ${H}`, class: 'hm-chart', role: 'img', 'aria-label': 'Cards remaining per rank compared to the baseline; the table below has the numbers' });
  for (const tick of [span / 1.15, 0, -span / 1.15]) {
    el.append(svg('line', { x1: left, x2: W - right, y1: y(tick), y2: y(tick), class: tick === 0 ? 'hm-axis' : 'hm-gridline' }),
      svg('text', { x: left - 6, y: y(tick) + 4, 'text-anchor': 'end', class: 'hm-tick' }, (step.baseline_remaining + tick).toFixed(2)));
  }
  diffs.forEach((d, i) => {
    const x = left + i * band;
    const y0 = y(0);
    const y1 = y(d);
    const text = `${RANK_NAMES[ranks[i]]}: ${step.remaining[i].toFixed(2)} remaining on average, ${d >= 0 ? '+' : '−'}${Math.abs((d / step.baseline_remaining) * 100).toFixed(1)}% compared to baseline of ${step.baseline_remaining.toFixed(2)}`;
    const bar = svg('rect', { x: x + band * 0.2, width: band * 0.6, y: Math.min(y0, y1), height: Math.max(1, Math.abs(y1 - y0)), rx: 3, class: 'hm-bar' });
    const hit = svg('rect', { x, width: band, y: top, height: H - top - bottom, class: 'hm-hit', tabindex: 0, 'aria-label': text }, svg('title', null, text));
    const show = () => { readout.textContent = text; bar.classList.add('on'); };
    const hide = () => bar.classList.remove('on');
    for (const [on, off] of [['mouseenter', 'mouseleave'], ['focus', 'blur']]) { hit.addEventListener(on, show); hit.addEventListener(off, hide); }
    el.append(bar, hit, svg('text', { x: x + band / 2, y: H - 9, 'text-anchor': 'middle', class: 'hm-label' }, ranks[i]));
  });
  return el;
}

/** How often exactly k cards of one rank are left, next to a deck without bunching. */
function densityChart(step, rank, ranks, readout) {
  const W = 560, H = 210, left = 46, right = 12, top = 16, bottom = 28;
  const exact = (density) => density.map((v, k) => v - (density[k + 1] ?? 0));
  const after = exact(step.density.map((row) => row[rank]));
  const base = exact(step.baseline_density);
  const max = Math.max(0.05, ...after, ...base) * 1.1;
  const y = (v) => top + (1 - v / max) * (H - top - bottom);
  const band = (W - left - right) / 5;
  const el = svg('svg', { viewBox: `0 0 ${W} ${H}`, class: 'hm-chart', role: 'img', 'aria-label': `Chance of 0 to 4 ${RANK_NAMES[ranks[rank]].toLowerCase()} remaining, with and without bunching; the table below has the numbers` });
  for (const tick of [0, max / 2.2, max / 1.1]) {
    el.append(svg('line', { x1: left, x2: W - right, y1: y(tick), y2: y(tick), class: tick === 0 ? 'hm-axis' : 'hm-gridline' }),
      svg('text', { x: left - 6, y: y(tick) + 4, 'text-anchor': 'end', class: 'hm-tick' }, `${(tick * 100).toFixed(0)}%`));
  }
  for (let k = 0; k < 5; k++) {
    const x = left + k * band;
    const w = band * 0.3;
    const text = `${k} ${RANK_NAMES[ranks[rank]].toLowerCase()} remaining: ${(after[k] * 100).toFixed(2)}% (baseline ${(base[k] * 100).toFixed(2)}%)`;
    const a = svg('rect', { x: x + band * 0.18, width: w, y: y(after[k]), height: Math.max(1, y(0) - y(after[k])), rx: 3, class: 'hm-bar' });
    const b = svg('rect', { x: x + band * 0.18 + w + 2, width: w, y: y(base[k]), height: Math.max(1, y(0) - y(base[k])), rx: 3, class: 'hm-bar base' });
    const hit = svg('rect', { x, width: band, y: top, height: H - top - bottom, class: 'hm-hit', tabindex: 0, 'aria-label': text }, svg('title', null, text));
    const show = () => { readout.textContent = text; a.classList.add('on'); };
    const hide = () => a.classList.remove('on');
    for (const [on, off] of [['mouseenter', 'mouseleave'], ['focus', 'blur']]) { hit.addEventListener(on, show); hit.addEventListener(off, hide); }
    el.append(a, b, hit, svg('text', { x: x + band / 2, y: H - 9, 'text-anchor': 'middle', class: 'hm-label' }, String(k)));
  }
  return el;
}

function bunchingTab(hand, sel) {
  const { decision, action } = sel;
  if (!isSolved(hand)) return h('div', null, h('p', { class: 'note' }, 'Bunching needs a hand of the Monte Carlo engine that has been built or opened.'));
  if ((decision.street ?? 0) > 0) {
    return h('div', null, h('p', { class: 'note' }, 'Bunching is shown for an action of a decision before the flop: select one there. It tells what the preflop actions say about the cards left in the deck.'));
  }
  const samples = h('input', { type: 'number', min: 1, step: 1, value: 1000000 });
  const body = h('tbody');
  const table = h('table', { class: 'data hm-bunching' },
    h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Chart'), h('th', { scope: 'col' }, 'Player'), h('th', { scope: 'col' }, 'Action'),
      h('th', { scope: 'col', class: 'numeric', title: 'Hand range for the action, as defined by the strategies of the game tree.' }, 'Range'),
      h('th', { scope: 'col', class: 'numeric', title: 'samples_matched_range / samples_tested' }, 'Matched'),
      h('th', { scope: 'col', class: 'numeric', title: 'samples_passed / total_samples' }, 'Passed of Total'),
      h('th', { scope: 'col', class: 'numeric', title: 'Number of samples that passed this node.' }, 'Samples Passed'),
      h('th', { scope: 'col', class: 'numeric', title: 'Number of cards that were not part of any player decision at any point up to and including this action.' }, 'Unknown Cards'))), body);
  const charts = h('div', { class: 'hm-charts' }, h('p', { class: 'hint' }, 'Run sampling to populate charts.'));
  let last = null;
  let chosen = null;
  let rank = 12;
  const group = `bunch-${Date.now()}`;

  function drawCharts() {
    clear(charts);
    if (!last) return;
    const step = last.steps[chosen ?? last.steps.length - 1];
    if (!step || !step.passed) {
      charts.append(h('p', { class: 'note' }, 'No sample has passed this action yet.'));
      return;
    }
    const ranks = last.ranks;
    const after = `${step.seat} ${step.action}`;
    const readoutA = h('p', { class: 'readout' });
    const readoutB = h('p', { class: 'readout' });
    const rankSelect = select([...ranks].map((r, i) => [String(i), RANK_NAMES[r]]).reverse(), { 'aria-label': 'Rank of the card density chart' });
    rankSelect.value = String(rank);
    rankSelect.addEventListener('change', () => { rank = Number(rankSelect.value); drawCharts(); });
    const exact = (density) => density.map((v, k) => v - (density[k + 1] ?? 0));
    const base = exact(step.baseline_density);
    const dataTable = h('details', { class: 'hm-data' }, h('summary', null, 'Numbers of both charts'),
      h('div', { class: 'table-wrap' }, h('table', { class: 'data' },
        h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Rank'), h('th', { scope: 'col', class: 'numeric' }, 'Remaining'), h('th', { scope: 'col', class: 'numeric' }, 'vs baseline'),
          [0, 1, 2, 3, 4].map((k) => h('th', { scope: 'col', class: 'numeric' }, `${k} left`)))),
        h('tbody', null,
          [...ranks].map((r, i) => i).reverse().map((i) => h('tr', null, h('th', { scope: 'row' }, RANK_NAMES[ranks[i]]), h('td', { class: 'numeric' }, step.remaining[i].toFixed(3)),
            h('td', { class: 'numeric' }, `${(((step.remaining[i] - step.baseline_remaining) / step.baseline_remaining) * 100).toFixed(1)}%`),
            exact(step.density.map((row) => row[i])).map((v) => h('td', { class: 'numeric' }, `${(v * 100).toFixed(2)}%`)))),
          h('tr', { class: 'hm-total' }, h('th', { scope: 'row' }, 'Baseline'), h('td', { class: 'numeric' }, step.baseline_remaining.toFixed(3)), h('td'), base.map((v) => h('td', { class: 'numeric' }, `${(v * 100).toFixed(2)}%`)))))));
    charts.append(
      h('div', { class: 'hm-chart-box' }, h('h3', null, `Rank Distribution after ${after}`), h('p', { class: 'hint' }, `Cards remaining in the deck per rank; the middle line is the baseline, a deck without bunching (${step.baseline_remaining.toFixed(2)} per rank).`), rankChart(step, ranks, readoutA), readoutA),
      h('div', { class: 'hm-chart-box' }, h('h3', null, `Card density after ${after}`),
        h('div', { class: 'tool-row' }, rankSelect, h('span', { class: 'hm-legend' }, h('span', { class: 'hm-key' }), 'after the action', h('span', { class: 'hm-key base' }), 'baseline')),
        densityChart(step, rank, ranks, readoutB), readoutB),
      dataTable);
  }

  function draw() {
    clear(body);
    if (!last) return;
    body.append(h('tr', null, h('td'), h('td'), h('th', { scope: 'row' }, 'Start of Hand'), h('td'), h('td'), h('td'), h('td', { class: 'numeric' }, plain(last.samples, 0)), h('td', { class: 'numeric' }, '52')));
    last.steps.forEach((step, i) => {
      const id = `${group}-${i}`;
      const on = (chosen ?? last.steps.length - 1) === i;
      const radio = h('input', { type: 'radio', name: group, id, checked: on, 'aria-label': `Charts after ${step.seat} ${step.action}`, onchange: () => { chosen = i; drawCharts(); } });
      body.append(h('tr', null, h('td', null, radio), h('td', null, step.seat), h('th', { scope: 'row' }, h('label', { for: id }, step.action)),
        h('td', { class: 'numeric' }, pct(step.range, 1)), h('td', { class: 'numeric' }, step.tested ? pct(step.passed / step.tested, 1) : ''),
        h('td', { class: 'numeric' }, pct(step.passed / last.samples, 2)), h('td', { class: 'numeric' }, plain(step.passed, 0)), h('td', { class: 'numeric' }, step.unknown_cards)));
    });
    drawCharts();
  }

  const run = sampler({
    startLabel: 'Run sampling', again: 'Run sampling again', operation: 'bunching',
    async args() {
      const count = Number(samples.value);
      if (!Number.isInteger(count) || count < 1) throw new Error('Samples: enter a whole number of at least 1.');
      return { path: await handPath(hand), node: nodeArg(decision.path), action, samples: count, threads: 0 };
    },
    onResult(result) {
      last = result;
      draw();
    },
  });

  const el = h('div', { class: 'hm-bunch' },
    h('p', { class: 'hint' }, `Line: ${lineText(hand, decision.path, action)}. Hands are dealt to the players of the line in the order they act; a sample goes on while every action is one the solved strategy takes with the hand dealt.`),
    h('div', { class: 'field-row' }, field('Samples', samples, 'One press of HRC\'s button draws 9,999,999.')),
    run.el, h('div', { class: 'table-wrap' }, table), charts);
  el.dispose = run.dispose;
  return el;
}

export function openNodeDetails(hand, tab = 'line') {
  ensureStyles();
  const sel = selectionOf(hand);
  if (!sel) throw new Error('Select an action in the decision tree first.');
  const made = [];
  const keep = (el) => { made.push(el); return el; };
  const tabs = createTabs({
    label: 'Node details',
    tabs: [
      { id: 'line', title: 'Line EV Sampling', create: () => keep(lineStatsTab(hand, sel)) },
      { id: 'bunching', title: 'Bunching', create: () => keep(bunchingTab(hand, sel)) },
    ],
  });
  tabs.show(tab);
  const modal = openModal({
    title: `Node Details: ${lineText(hand, sel.decision.path, sel.action)}`, body: tabs.el, width: 980, className: 'hm-node-details',
    buttons: [{ label: 'Close', value: null }],
  });
  modal.result.then(() => made.forEach((el) => el.dispose?.()));
  return modal;
}

export function registerNodeDetails() {
  registerHandCommand({
    id: 'hand.nodeDetails', title: 'Node Details...', group: 6, order: 10,
    description: 'Line EV Sampling and Bunching for the selected action',
    enabled: (c) => isSolved(c.hand) && !c.hand.run,
    run: ({ hand }) => { openNodeDetails(hand); },
  }, { group: 2, order: 10 });
}
