// theta app: the preflop study flow. Left: the spot (spotform.js) and Solve with progress, Stop,
// the convergence and Run options (more samples / iterations). Middle: the line as a breadcrumb
// (▾ takes another action of a past decision), the decision's actions as buttons, the acting
// player's strategy on the range viewer or the whole decision tree (Tree tab); postflop decisions
// of a full tree on a board. Right: the hand panel, locks and the node menu, every player's range,
// the players (equity, exploitability, seat chance; click a seat to go to his decision), the table,
// the comparison with chip EV and the hand's settings.
//
// The redesign (2026-12-19): a solve opens the Sims screen (simspre.js on simscreen.js: the strip of decisions, the
// grid, Hand / Table / ICM pressure, cEV | ICM | Both); the Quick MTT form opens as the tournament setup
// (simstourney.js); this page's three panes stay as the full browser (Lock / Tree on the Sims screen) and the
// Tournament and Cash forms. Store `preflop.view` 'classic' keeps the three panes only (the smoke pages' setting).
//
// The solving is solve.js (a live session on the server, kept across reloads); node commands
// (locks, edits, prunes) are nodecmds.js, on push/fold and full trees alike.

import { APP, SOLVER } from './defaults.js';
import { handTree, joinPath as childPath } from './hand.js';
import { flopSpotFields, lineFolds } from './postflopform.js';
import { flopSpot as multiwayFlop, livePlayers } from './multiwaymodel.js';
import { seatLabels } from './positions.js';
import { createSpotForm } from './spotform.js';
import { nodelockText } from './simspremodel.js';
import { actionsOf, averageHint, dealtAt, fakeHand, lineOf, rangesAlong } from './handdata.js';
import * as solver from './solve.js';
import { notSampledOn } from './preflopsettings.js';
import { usedPreflop } from './usedmodel.js';
import { showUsedRows, warningLines } from './usedsettings.js';
import { decorate } from './actions.js';
import { createRangeViewer } from './rangeviewer.js';
import { CLASS_NAMES, combosIn, rangeText, expandClasses } from './range.js';
import { h, clear, fmt, field, num, select, segmented, button, progressBar, toast, dialog, store, handoff, icon, ICONS, runJob, kv, clearProblem, showProblem, problemEl } from './ui.js';
import { argumentsOf } from './refusals.js';
import { setStatus, setCrumbs } from './main.js';
import { noteTournament } from './simsstore.js';
import { openTrainer, preflopDeal } from './trainer.js';
import { sideBySide } from './sidebyside.js';
import { saveDialog, openDialog, routeOpen, pendingOpen, recent, openFile, spotFromArgs } from './files.js';
import { settingsStrip, resolveSpot } from './simslibrary.js';
import * as desktop from './desktop.js';
import { run as call } from './api.js';
import { seatModelsSection, seatModelsNote, modelsArg, preflopModelsPanel } from './models.js';
import { isPaused } from './paused.js';
import { menuButton, popupMenu } from './menu.js';
import { handMenuItems, nodeMenuItems as toolItems, handToolKey } from './handtools.js';
import { nodeMenuItems, nodeKey, COMMANDS } from './nodecmds.js';
import { createTree } from './pftree.js';
import { streetBoard, loadBoard, combosMap, comboTable } from './boardview.js';
import { settings } from './settings.js';
import { staleWatch } from './stale.js';
import { preflopSims } from './simspre.js';
import { tournamentSetup } from './simstourney.js';
import { Problem } from './problem.js';
import { seatValueOf } from './payouts.js';

const actionKind = (x) => (x.series === 'allin' ? 'allin' : x.series.startsWith('bet') ? 'raise' : x.series);
const typing = (t) => t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable);
const DISPLAYS = [['table_equity', 'Table equity', 'Percent of the players\' equity before the hand'], ['regular_prizes', 'Regular prizes', 'Percent of the prizes'], ['base', 'Prizes ($)', 'The prizes\' own unit']];
const MC_RESAMPLE = [[0, 'nothing'], [200_000, '200k'], [1_000_000, '1M'], [5_000_000, '5M']];

export function preflopPage() {
  // ---------- the form ----------
  // (What an earlier Solve said of the form is about the form of then.)
  const form = createSpotForm({ onChange: () => { clearProblem(formErr, scope()); memCheck(); } });
  const formErr = h('p', { class: 'err', role: 'alert', hidden: true });
  /** Where the form is: this pane, or the tournament setup beside it. */
  const scope = () => document.getElementById('main') || form.el;
  const pb = progressBar();
  const solveBtn = button('Solve', () => startSolve(), { kind: 'primary', keys: '⌘↵' });
  const stopBtn = button('Stop', () => solver.cancel(), { ico: 'stop' });
  const optsBtn = button('Run options…', () => runOptions(), { kind: 'ghost sm', title: 'More samples or iterations on the hand on screen: target CI, reset, sampling, algorithm' });
  stopBtn.hidden = true;
  optsBtn.hidden = true;
  pb.el.hidden = true;
  const convEl = h('p', { class: 'small muted pf-conv', 'aria-live': 'polite', title: 'CI: how far the sampled EVs may still be off. More samples make it smaller: under 10 is good, over 100 is rough' });
  const warnEl = h('div', null);
  /** The accuracy of the hand on screen and what its answer warns of. */
  const sayConvergence = (none) => { convEl.textContent = none ? '' : convergenceText(); clear(warnEl, none ? null : warningLines(last?.result)); };
  const planEl = h('div', { class: 'pf-plan small', hidden: true, role: 'status' });
  // Before the build: the RAM and GPU memory the game needs and where it solves (preflop_memory).
  const memEl = h('p', { class: 'small muted pf-mem', 'aria-live': 'polite' });
  let memTimer = null;
  let memSeq = 0;
  function memCheck() {
    clearTimeout(memTimer);
    memTimer = setTimeout(async () => {
      const seq = ++memSeq;
      try {
        const args = await form.memoryArgs();
        const m = await call('preflop_memory', { nash: args });
        if (seq !== memSeq) return;
        const gb = (b) => (b >= 1e9 ? `${fmt.num(b / 1e9, 1)} GB` : `${fmt.num(b / 1e6, 0)} MB`);
        memEl.className = `small pf-mem${m.ram.fits ? ' muted' : ' bad'}`;
        memEl.textContent = `Memory: needs about ${gb(m.ram.needed_bytes)} of RAM${m.ram.total_bytes ? ` (of ${gb(m.ram.total_bytes)}${m.ram.available_bytes ? `, ${gb(m.ram.available_bytes)} free` : ''})` : ''}${m.ram.fits ? '' : ': does NOT fit'}. GPU memory: none (solves on the CPU)`;
        memEl.title = `${m.why_cpu}. GPU: ${m.gpu.name || 'none'}${m.gpu.unified_memory ? ' (unified memory: shares the RAM)' : ''}.`;
      } catch (e) { if (seq === memSeq) { memEl.textContent = ''; memEl.title = ''; } }
      if (seq === memSeq) stale.form(await formSpotArgs());
    }, 400);
  }
  // The result on screen against the form (stale.js): marked when the spot was edited after the solve (2026-12-17
  // audit: the Cash form beside the Final table's grid). Logic only (the page root's data-stale and this line).
  const staleEl = h('p', { class: 'small err', role: 'status', hidden: true }, 'The spot in the form has changed since this solve: the ranges shown are for the old spot. Solve again to match the form.');
  const stale = staleWatch('nash', (v) => { staleEl.hidden = !v; if (el) el.dataset.stale = v ? 'true' : 'false'; });
  /** A spot's nash arguments as solved: its args (models included) and its engine. */
  const spotKey = (sp) => (sp && !sp.open ? { ...sp.args, engine: sp.engine } : null);
  async function formSpotArgs() {
    try {
      const sp = await form.spot();
      const models = modelsArg(seatModels);
      return spotKey({ ...sp, args: models ? { ...sp.args, models } : sp.args });
    } catch { return null; }
  }
  // Exact after a Fast answer: the same spot solved again in Default mode (settings.js studyMode).
  const exactBtn = button('Exact', () => { const run = solver.current; if (run) solver.solve({ ...run.spot, mode: 'default' }); }, { kind: 'sm', starts: true, title: 'Solve this hand again in Default mode (the full iterations or samples)' });
  exactBtn.hidden = true;
  const usedBtn = button('Solved with', () => { const x = solver.solvedWith(last?.result); if (x) showUsedRows(usedPreflop(x)); }, { kind: 'ghost sm', title: 'Engine, accuracy, payouts, bunching, device and the changed settings of the hand on screen' });
  usedBtn.hidden = true;
  const solveBar = h('div', { class: 'solve-bar' }, formErr, memEl, pb.el, planEl, convEl, warnEl, h('div', { class: 'row' }, solveBtn, stopBtn, optsBtn, usedBtn, exactBtn), staleEl);
  const spotPane = h('aside', { class: 'pane pane-l', 'aria-label': 'Spot' },
    h('div', { class: 'pane-head' }, h('h2', null, 'Spot'), h('span', { class: 'row', style: { gap: '2px' } },
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Open a saved hand: theta (.theta), HRC (.hrcz, .hrcv) or a hand config (.json); a postflop tree opens on the Postflop page (⌘O)', onclick: () => openSaved() }, 'Open…'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Save the solved hand: theta\'s .theta (default) or HRC\'s .hrcz (⌘S)', onclick: () => saveSolved() }, 'Save…'),
      menuButton('Hand', () => handMenuItems(ctx()), { title: 'Tools on the solved hand and this decision' }))),
    h('div', { class: 'pane-sub' }, form.kindSeg), form.el, solveBar);

  // Player models on seats (models.js; nash models): appended to either form.
  const drawForm = () => form.draw(() => seatModelsSection(seatModels, form.labels(), () => { store.set('preflop.models', seatModels); memCheck(); }));
  const seatModels = { seats: {}, hero: null, trust: null, ...store.get('preflop.models', {}) };
  let trustPoints = [];

  // ---------- solving ----------
  /** The redesign's flow (Sims screen after a solve, the tournament setup); 'classic' keeps the three panes. */
  const redesign = () => store.get('preflop.view', 'sims') !== 'classic';
  let toSims = false;
  async function startSolve() {
    if (solver.busy()) return;
    clearProblem(formErr, scope());
    try {
      const spot = await form.spot();
      const models = modelsArg(seatModels);
      if (models) {
        if (spot.engine === 'monte_carlo') throw new Problem('Player models work with the push/fold tree only.', { fix: 'Choose Push / fold, or take the models off the seats.', field: 'models' });
        spot.args = { ...spot.args, models };
        spot.summary += `, models on ${Object.keys(models.seats).length} seat(s)${models.trust != null ? `, trust ${fmt.pct(models.trust)}` : ''}`;
      }
      trustPoints = [];
      if (!(await keepUnsaved())) return;
      if (spot.engine === 'monte_carlo' && !(await askBigTree(spot))) return;
      store.set('preflop.lastSpot', { name: spot.name, summary: spot.summary, at: Date.now() });
      if (form.kind === 'quick') noteTournament(form.qForm);
      setCrumbs(['Preflop', '#/preflop'], [spot.name || 'Spot']);
      path = null;
      resetHand();
      toSims = redesign();
      solver.solve(spot);
      stale.solved(spotKey(spot), await formSpotArgs());
    } catch (e) {
      showProblem(formErr, e, scope());
    }
  }

  /** A full tree solved or changed since its last save: ask before it is replaced. */
  async function keepUnsaved() {
    if (!solver.unsaved()) return true;
    const v = await dialog({
      title: 'The full tree on screen is not saved',
      body: h('p', null, `"${solver.current.spot.name || 'This hand'}" was solved or changed and not saved. A new solve replaces it (its work file stays in the theta folder's work directory).`),
      buttons: [['Cancel', null], ['Save first…', 'save'], ['Solve anyway', 'go', 'danger']],
    });
    if (v === 'save') { await saveSolved(); return !solver.unsaved(); }
    return v === 'go';
  }

  /** Full trees: the estimate (memory, threads, fits) from nash estimate_only, asked about when big. */
  async function askBigTree(spot) {
    let m;
    try { m = await solver.memoryOf(spot.args); } catch (e) { return true; }
    spot.memoryChecked = true;
    const mb = m.bytes / 1e6;
    const fits = !m.available || m.bytes < m.available * 0.85;
    if (mb < 500 && fits) return true;
    const ok = await dialog({
      title: fits ? 'This is a big tree' : 'This tree does not fit in memory',
      body: [h('dl', { class: 'kv' },
        h('dt', null, 'Tree and tables'), h('dd', null, mb >= 1000 ? `${fmt.num(mb / 1000, 1)} GB` : `${fmt.num(mb, 0)} MB`),
        h('dt', null, 'Free memory'), h('dd', null, m.available ? `${fmt.num(m.available / 1e9, 1)} GB` : 'unknown'),
        h('dt', null, 'Threads'), h('dd', null, 'all cores'),
        h('dt', null, 'Samples'), h('dd', null, fmt.num(spot.iterations, 0))),
      h('p', { class: 'small muted' }, fits ? 'The time left is shown with the progress once sampling runs.' : 'Running it would make the machine swap: fewer players, sizes or postflop betting make the tree smaller.')],
      buttons: [['Cancel', null], [fits ? 'Solve' : 'Solve anyway (swap)', true, fits ? 'primary' : 'danger']],
    });
    return !!ok;
  }

  // ---------- run options ----------
  /** More work on the hand on screen: Monte Carlo samples (target CI, reset, sampling), or enumerated iterations (algorithm, seed). */
  async function runOptions() {
    const run = solver.current;
    if (!run || solver.busy()) return;
    if (notSampledOn(run.spot.args)) { toast(notSampledOn(run.spot.args)); return; }
    if (run.spot.engine === 'monte_carlo') {
      const o = { samples: APP.deals, custom: '', targetCi: '', reset: 'none', ...store.get('preflop.runOpts', {}), sampling: run.spot.args.sampling || 'pruned' };
      const samplesSel = select([[2_000_000, '+2 million'], [10_000_000, '+10 million'], [50_000_000, '+50 million'], [0, 'Other…']], o.samples, null, { label: 'Samples' });
      const custom = num(o.custom, { min: 1000, step: 1000, label: 'Samples (other)' });
      const ci = num(o.targetCi, { min: 0, step: 0.1, label: 'Target CI' });
      const reset = select([['none', 'Continue (keep everything)'], ['sums', 'Reset strategies (keep EVs)'], ['all', 'Reset regret (start over)']], o.reset, null, { label: 'Before sampling' });
      const sampling = select([['pruned', 'Pruned (HRC\'s default)'], ['explore', 'Explore'], ['plain', 'Plain']], o.sampling, null, { label: 'Sampling' });
      const rs = Number(store.get('preflop.mcResample', SOLVER.deals));
      const resample = select([...MC_RESAMPLE, ...(MC_RESAMPLE.some(([v]) => v === rs) ? [] : [[rs, fmt.num(rs, 0)]])], rs, null, { label: 'After a node change' });
      const ok = await dialog({
        title: 'Run options (full tree)',
        body: [
          h('p', { class: 'small muted' }, `${run.deals != null ? `${fmt.num(run.deals / 1e6, 1)} million samples so far` : 'Samples so far: unknown'}${run.ci != null ? `, CI ${fmt.num(run.ci, 2)}` : ''}.`),
          h('div', { class: 'grid2' }, field('Sample more', samplesSel), field('Other number', custom)),
          field('Until the CI is below', ci, 'Optional (HRC suggests 1 to 10); the samples above are then the most'),
          field('Before sampling', reset), field('Sampling', sampling, 'Pruned skips some of the updating player\'s alternatives; Explore adds random actions; Plain follows the strategy'),
          field('After a lock or other node change, sample', resample, 'So the other players adapt to it'),
          h('p', { class: 'small faint' }, `Threads: ${Number(store.get('settings.threads', 0)) || 'all cores'} (Settings).`),
        ],
        buttons: [['Cancel', null], ['Sample', true, 'primary']],
      });
      store.set('preflop.mcResample', Number(resample.value));
      if (!ok) return;
      const samples = Number(samplesSel.value) || Math.round(Number(custom.value)) || SOLVER.deals;
      store.set('preflop.runOpts', { samples: Number(samplesSel.value), custom: custom.value, targetCi: ci.value, reset: reset.value, sampling: sampling.value });
      solver.cont(samples, Number(ci.value) > 0 ? Number(ci.value) : null, { reset: reset.value, sampling: sampling.value });
      return;
    }
    const o = { iterations: SOLVER.iterations, ...store.get('preflop.enumOpts', {}), algorithm: run.spot.args.algorithm || 'fictitious_play', seed: run.spot.args.seed ?? 1 };
    let how = 'continue';
    const its = num(o.iterations, { needs: true, int: true, min: 1, step: 50, label: 'Iterations' });
    const alg = select([['fictitious_play', 'Fictitious play (HRC)'], ['cfr_plus', 'CFR+']], o.algorithm, null, { label: 'Algorithm' });
    const seed = num(o.seed, { min: 0, step: 1, label: 'Seed' });
    const ok = await dialog({
      title: 'Run options (push/fold, exact)',
      body: [
        h('p', { class: 'small muted' }, `${fmt.num(run.iterations ?? 0, 0)} iterations so far.`),
        segmented([['continue', 'Continue'], ['reset', 'Reset step size'], ['restart', 'Start over']], how, (v) => { how = v; }, { label: 'How', small: true }),
        h('div', { class: 'grid3' }, field('Iterations', its), field('Algorithm', alg), field('Seed', seed, 'CFR+ only')),
        h('p', { class: 'small faint' }, 'Continue goes on from where the solve is; Reset takes large steps again; Start over solves the spot from the beginning. Another algorithm starts anew.'),
      ],
      buttons: [['Cancel', null], ['Run', true, 'primary']],
    });
    if (!ok) return;
    store.set('preflop.enumOpts', { iterations: Number(its.value), algorithm: alg.value, seed: Number(seed.value) });
    if (how === 'restart') { solver.solve({ ...run.spot, iterations: Number(its.value) || SOLVER.iterations }); return; }
    solver.iterate({ iterations: Number(its.value) || SOLVER.iterations, reset: how === 'reset', algorithm: alg.value, seed: alg.value === 'cfr_plus' ? Number(seed.value) : null });
  }

  /** Lab's planner: a few seconds into sampling, how long the rest takes; fewer samples on a click. */
  solver.setPlanner(({ run, rate, samples, deals }) => {
    const leftS = (samples - deals) / rate;
    if (leftS < 20) return;
    const done = new Date(Date.now() + leftS * 1000);
    const options = [[0, `all ${fmt.num(samples / 1e6, 1)}M`], ...[0.5, 0.25, 0.1].map((f) => [Math.round(samples * f), `${fmt.num((samples * f) / 1e6, 1)}M (~${fmt.time((samples * f - deals) / rate)})`]).filter(([n]) => n > deals)];
    const sel = select(options, 0, (v) => { run.stopAt = Number(v) || null; planEl.querySelector('.pf-plan-t').textContent = planText(run.stopAt || samples); }, { label: 'Stop at' });
    const planText = (n) => `Sampling ${fmt.num(rate / 1000, 0)}k a second: ${fmt.num(n / 1e6, 1)} million take about ${fmt.time((n - deals) / rate)} more (done around ${new Date(Date.now() + ((n - deals) / rate) * 1000).toTimeString().slice(0, 5)}).`;
    clear(planEl, h('span', { class: 'pf-plan-t' }, planText(samples)), h('label', { class: 'row', style: { gap: '4px', alignItems: 'center' } }, h('span', null, 'Stop at'), sel));
    void done;
    planEl.hidden = false;
  });

  // ---------- the browser ----------
  let path = null; // the decision on screen
  let last = null; // solver.view() result
  let lockBefore = null; // EVs before the last lock, for the comparison
  let lockReplies = null;
  let board = ''; // cards chosen for postflop decisions of a full tree
  let boardData = null; // { path, board, avg, combos } of the decision on screen
  let tab = store.get('preflop.tab', 'grid');
  let isolated = [];
  const lineEl = h('nav', { class: 'line', 'aria-label': 'Line' });
  const nodeHead = h('div', { class: 'node-info' });
  const actsEl = h('div', { class: 'acts', role: 'toolbar', 'aria-label': 'Actions of this decision' });
  const rv = createRangeViewer({ title: '', onContextMenu: (k, e) => gridMenu(k, e), onIsolate: (x) => { isolated = x; } });
  const pair = sideBySide(rv);
  const tree = createTree({
    load: (open) => solver.nodesView(open, 1),
    describe: (view, p) => { const d = decisionOf(p, view); return { ...d, bb: solver.current.spot.args.big_blind }; },
    onGo: (p) => { tabSeg.setValue('grid'); setTab('grid'); show(p); },
    onMenu: (p, ai, e) => openNodeMenu(p, ai, e),
    current: () => path,
  });
  const tabSeg = segmented([['grid', 'Grid'], ['tree', 'Tree']], tab, (v) => setTab(v), { label: 'Show', small: true });
  const centerBody = h('div', { class: 'center-body' });
  const center = h('section', { class: 'center', 'aria-label': 'Strategy' }, lineEl, centerBody);
  const sideBody = h('div', { class: 'pane-body' });
  const side = h('aside', { class: 'pane pane-r', 'aria-label': 'Details' }, h('div', { class: 'pane-head' }, h('h2', null, 'Hand'), h('span', { class: 'small faint' }, 'hover the grid, right-click for the node menu')), sideBody);
  const el = h('div', { class: 'study' }, spotPane, center, side);

  function setTab(v) {
    tab = v;
    store.set('preflop.tab', v);
    if (last) draw();
  }
  function resetHand() { board = ''; boardData = null; lockBefore = null; lockReplies = null; planEl.hidden = true; }

  function emptyState() {
    clear(lineEl, h('span', { class: 'muted' }, 'No solve yet'));
    clear(centerBody, h('div', { class: 'empty' },
      h('h2', null, 'Set up a spot, then solve it'),
      h('ol', null,
        h('li', null, 'Pick a preset on the left, or enter the stacks, antes and payouts.'),
        h('li', null, 'Press ', h('kbd', null, 'Solve'), ' (', h('kbd', null, '⌘'), h('kbd', null, '↵'), '). Push/fold spots take a second or two.'),
        h('li', null, 'Click the actions above the grid to walk the tree; each player\'s range at the node is on the right.'))));
    clear(sideBody, h('p', { class: 'muted small' }, 'The hand you hover, the players\' ranges and node locks show here once a spot is solved.'));
    sayConvergence(true);
    optsBtn.hidden = true;
    usedBtn.hidden = true;
  }

  function progressText(run) {
    const p = run.progress;
    if (run.state === 'starting' || run.state === 'building') {
      const what = run.loading ? 'Reading the hand…' : run.valuing ? 'Solving, with the values of the flops…' : p?.status || 'Building the tree…';
      const s = (Date.now() - (run.started || Date.now())) / 1000;
      return { f: p?.fraction ?? null, t: s < 2 ? what : `${what} ${fmt.time(s)}` };
    }
    if (!p) return { f: null, t: 'Solving…' };
    const total = run.stopAt || p.total;
    const f = p.fraction ?? (total ? (p.deals ?? p.iterations ?? 0) / total : null);
    const elapsed = (Date.now() - (run.started || Date.now())) / 1000;
    // (The time left is said below, once; the server's own is to its indicator's target, which a full tree need not have.)
    let t = (p.status || '').replace(/[,\s]*ETA:? ?\S+/, '') || `${fmt.pct(f)}`;
    const ci = p.ci ?? null;
    if (ci != null && Number.isFinite(ci)) t += `, CI ${fmt.num(ci, 2)}${run.userTarget && run.spot.targetCi ? ` (target ${fmt.num(run.spot.targetCi, 1)})` : ''}`;
    t += `, ${fmt.time(elapsed)}`;
    if (p.deals_per_second > 0 && total > p.deals) t += `, ~${fmt.time((total - p.deals) / p.deals_per_second)} left`;
    else if (f > 0.02 && f < 1) t += `, ~${fmt.time(elapsed * (1 - f) / f)} left`;
    return { f, t };
  }

  /** The solve's convergence: iterations and the largest exploitability (exact), samples and CI (full tree). */
  function convergenceText() {
    const run = solver.current;
    const r = last?.result;
    if (!run || !r) return '';
    if (run.spot.engine === 'monte_carlo') {
      const deals = run.deals ?? r.iterations;
      const ci = run.ci ?? r.ci;
      const parts = [];
      if (deals != null) parts.push(`${fmt.num(deals / 1e6, deals < 1e6 ? 2 : 1)} million samples`);
      if (ci != null && Number.isFinite(ci)) parts.push(`CI ${fmt.num(ci, 2)}`);
      if (run.cancelled) parts.push('stopped early');
      if (run.file && !run.session) parts.push('shown from its file');
      return parts.join(', ');
    }
    const ex = r.exploitability;
    const its = `${fmt.num(run.iterations ?? r.iterations, 0)} iterations`;
    // The study mode's accuracy (Fast / Default), as the server words it.
    const mode = r.accuracy?.text ? `${r.mode === 'fast' ? 'Fast' : 'Default'}: ${r.accuracy.text}, ` : '';
    if (!Array.isArray(ex) || !ex.length) return mode + its;
    const max = Math.max(...ex);
    return `${mode}${its}, largest exploitability ${fmt.num(max, max < 0.01 ? 4 : 3)} ${r.unit?.symbol || ''}${run.cancelled ? ', stopped early' : ''}`;
  }

  let lastLive = 0;
  /** The run whose strategy is on screen, or is on its way there. */
  let shownRun = null;
  /** The spot before's strategy is not the new one's: an empty place until there is a first answer. */
  function forgetShown(run) {
    last = null;
    path = null;
    clear(lineEl);
    clear(centerBody, h('div', { class: 'empty' }, h('h2', null, `Solving ${run.spot?.name || 'the spot'}`), h('p', { class: 'muted' }, run.spot?.engine === 'monte_carlo' ? 'The strategy shows here while it is sampled, and gets better with the samples.' : 'The strategy shows here when it is done.')));
    clear(sideBody);
  }
  function onSolverState(what) {
    const run = solver.current;
    const busy = solver.busy();
    if (what === 'state' && busy && run !== shownRun) { shownRun = run; forgetShown(run); }
    solveBtn.disabled = busy;
    stopBtn.hidden = !busy;
    pb.el.hidden = !busy;
    optsBtn.hidden = busy || !run || (!run.session && !run.file);
    usedBtn.hidden = optsBtn.hidden || !last;
    if (!busy) planEl.hidden = true;
    if (busy) {
      const { f, t } = progressText(run);
      pb.set(f, t);
      const mini = progressBar();
      mini.set(f, '');
      setStatus(h('span', { class: 'small muted' }, run.spot?.name || 'Solving'), mini.el);
      // A full tree's strategy on screen follows the sampling, every few seconds.
      if (what === 'progress' && run.state === 'running' && run.spot.engine === 'monte_carlo' && Date.now() - lastLive > 5000) {
        lastLive = Date.now();
        solver.view(path || '[]', 'main', { fresh: true }).then((v) => {
          const at = path || v.root;
          if (solver.busy() && run === solver.current && v.nodes.has(at)) { path = at; last = v; draw(); }
        }).catch(() => {});
      }
    } else {
      setStatus();
    }
    if (run?.state === 'failed') { showProblem(formErr, run.error, scope()); }
    sayConvergence(busy);
    exactBtn.hidden = busy || !last?.result?.accuracy?.exact_available;
  }

  const offs = [];
  offs.push(() => solver.setPlanner(null));
  /** Trust the read from the side panel: a level re-solves with it, Sweep runs preflop_trust as a job. */
  async function preflopTrust(level) {
    if (level !== 'sweep') {
      seatModels.trust = level;
      store.set('preflop.models', seatModels);
      drawForm();
      startSolve();
      return;
    }
    const spot = solver.current?.spot;
    if (!spot?.args?.models) return;
    pb.el.hidden = false;
    try {
      const job = runJob('preflop_trust', { hand: spot.args, sweep: true }, (p) => pb.set(p.fraction, p.status || 'Sweeping…'));
      const r = await job.promise;
      trustPoints = r.points || [];
      draw();
    } catch (e) { toast(e, 'error'); } finally { pb.el.hidden = true; }
  }
  /** Solves the spot on screen again without the player models it was solved with. */
  async function takeModelsOff() {
    if (solver.busy() || !(await keepUnsaved())) return;
    const { spot } = solver.current;
    const { models, ...args } = spot.args;
    const summary = `${args.stacks.length} players, without the player models`;
    toSims = !simHost.hidden;
    store.set('preflop.lastSpot', { name: spot.name, summary, at: Date.now() });
    solver.solve({ ...spot, args, summary, open: null, file: null, work: null });
  }
  // "How to study this line" asks for a player model: point at the seats' models in the setup.
  const onModelHook = (e) => {
    e.preventDefault();
    const sec = form.el.querySelector('.md-seats');
    sec?.scrollIntoView({ block: 'center' });
    sec?.querySelector('select')?.focus();
    toast('Give that seat a model below (Manage for new ones), then solve again');
  };
  window.addEventListener('theta:player-model', onModelHook);
  offs.push(() => window.removeEventListener('theta:player-model', onModelHook));
  offs.push(solver.on((what) => {
    onSolverState(what);
    if (what === 'result' && solver.current?.state === 'idle') {
      show(path || null, { fresh: true });
      if (tab === 'tree') tree.refresh();
      if (toSims && (solver.current.session || solver.current.file)) { toSims = false; showSims('[]'); }
    }
    if (what === 'state' && solver.current?.state === 'failed') toSims = false;
    if (what === 'compare') drawCompare();
  }));

  async function show(p, { fresh = false } = {}) {
    const run = solver.current;
    if (!run || (!run.session && !run.file)) { emptyState(); return; }
    try {
      let view = await solver.view(p || '[]', 'main', { fresh });
      const root = view.root;
      if (!p || !view.nodes.has(p)) { p = root; view = await solver.view(p); }
      if (p !== path) { boardData = null; isolated = []; }
      path = p;
      last = view;
      draw();
      ensureBoard();
    } catch (e) {
      if (solver.lostSession(e)) { emptyState(); return; }
      toast(e, 'error');
    }
  }

  /** The decision at `p` of a view (default the page's): its spot, node, actions (acts) and decorated actions (deco). */
  function decisionOf(p, view = last) {
    const spot = solver.current?.spot;
    const node = view?.nodes.get(p);
    if (!spot || !node) return null;
    const tree = handTree(fakeHand(spot, view, `${p}|${solver.current.revision}|${view === last ? 'l' : 't'}`));
    const acts = actionsOf(spot, tree, node, view.nodes);
    // A fold that nobody takes when the check is free says nothing: left out of the buttons and the grid.
    const freeCheck = acts.some((a) => a.series === 'check');
    const deco = decorate(acts.map((a) => ({
      kind: actionKind(a), size: a.series === 'allin' ? 1e9 : Number(a.series.slice(3)) || 0,
      label: a.label, frequency: a.frequency, ev: a.evAvg, token: a.token,
    }))).filter((a) => !(freeCheck && a.kind === 'fold' && !(a.frequency > 0.0005)));
    const seats = view.result?.seats ? seatLabels(view.result.seats.length) : spot.seats;
    return { spot, node, tree, acts, deco, seats };
  }
  function decisionData() { return decisionOf(path); }

  // Lines the solution never plays (GTOpen's idea): reached under 0.1 %, the ranges here are not a strategy.
  function rareNote(node) {
    if (!node.not_a_strategy) return null;
    const l = node.led_off || {};
    const study = () => dialog({
      title: 'How to study this line',
      body: [h('p', null, node.study?.note || ''), h('ol', null, (node.study?.steps || []).map((x) => h('li', null, x)))],
      buttons: [['Close', null], ['Open player models', 'model', 'primary']],
    }).then((v) => {
      if (v !== 'model') return;
      // The player-model flow picks the seat, action and decision up from this event (stream W27).
      const ev = new CustomEvent('theta:player-model', { detail: { ...node.study?.hook }, cancelable: true });
      if (window.dispatchEvent(ev)) toast(`Player models: give ${l.seat || 'that seat'} a model that takes ${l.action || 'the action'}, then solve again`);
    });
    return h('div', { class: 'pf-rare small', role: 'note' },
      h('b', null, `Not a strategy: reached ${node.reached_text}. `),
      l.seat ? `The solution leaves this line when ${l.seat} takes ${l.action} (${fmt.pct1(l.frequency)} of the hands that get there). ` : '',
      'Two solves can disagree completely here. ',
      // (The way to study it is a player model.)
      isPaused('playerModels') ? null : h('button', { type: 'button', class: 'btn ghost sm', onclick: study }, 'How to study this line'));
  }

  const mc = () => (solver.current?.spot?.engine || solver.current?.engine) === 'monte_carlo';
  const isPostflop = (node) => (node?.street ?? 0) > 0;
  let warnedAverages = null;
  /** A full tree's postflop decision without per-class strategies: they need a board. */
  const needsBoard = (d) => mc() && isPostflop(d.node) && d.acts.every((a) => !a.strategy);
  const boardNeed = (node) => 2 + (node.street ?? 1);

  /** The prize pool of a tournament (payouts and bounties), for "% of the prize money left". */
  function prizePool(spot) {
    const eq = spot.args.equity || {};
    if (!eq.payouts || (last?.result?.unit?.symbol || '') !== '$') return null;
    const b = eq.bounty;
    const bounties = b?.bounties ? b.bounties.reduce((x, y) => x + y, 0) : b?.amount ? b.amount * (spot.args.stacks.length - 1) : 0;
    return eq.payouts.reduce((x, y) => x + y, 0) + bounties;
  }
  const poolText = (spot, v) => { const pool = prizePool(spot); return pool && v != null && Number.isFinite(v) ? `${fmt.signed((v / pool) * 100, 3)}% of the prize money left` : ''; };

  function draw() {
    const d = decisionData();
    if (!d) return;
    const { spot, node, tree: htree, acts, deco, seats } = d;
    const unit = last.result.unit?.symbol || (spot.kind === 'cash' ? '$' : 'bb');
    // the line
    const steps = lineOf(last.nodes, last.root, path);
    clear(lineEl);
    const homeBtn = h('button', { type: 'button', class: 'ln-step', title: 'First decision (Home)', onclick: () => show(last.root) }, h('b', null, spot.name || 'Spot'));
    lineEl.append(homeBtn);
    for (const st of steps) {
      lineEl.append(h('span', { class: 'ln-sep' }, '›'));
      const who = seats[st.node.player];
      const lockedHere = !!nodelockText(st.node);
      if (st.taken == null) {
        const cur = h('span', { class: 'ln-step current', 'aria-current': 'step' }, h('b', null, who), h('span', { class: 'faint' }, 'to act'), lockedHere ? icon(ICONS.lock, 12) : null);
        cur.addEventListener('contextmenu', (e) => { e.preventDefault(); openNodeMenu(st.node.path, defaultAction(d), e); });
        lineEl.append(cur);
      } else {
        const sd = decisionOf(st.node.path);
        const a = sd?.deco.find((x) => x.index === st.taken);
        const b = h('button', { type: 'button', class: 'ln-step', title: `Back to ${who}'s decision (right-click: node menu)` }, h('b', null, who), h('span', { class: 'ln-act' }, h('span', { class: 'sw', style: { background: a?.color } }), a?.label || st.node.actions[st.taken].action), lockedHere ? icon(ICONS.lock, 12) : null);
        b.addEventListener('click', () => show(st.node.path));
        b.addEventListener('contextmenu', (e) => { e.preventDefault(); openNodeMenu(st.node.path, st.taken, e); });
        // ▾: the other actions of that decision, to take another line from there.
        const more = h('button', { type: 'button', class: 'ln-more', 'aria-label': `Other actions of ${who} here`, title: 'Take another action here', 'aria-haspopup': 'menu' }, '▾');
        more.addEventListener('click', () => popupMenu(more, (sd?.deco || []).map((x) => ({ label: `${x.label} ${fmt.pct1(x.frequency)}`, disabled: x.index === st.taken, run: () => goChild(st.node.path, x) }))));
        lineEl.append(h('span', { class: 'ln-group' }, b, more));
      }
    }
    if (isPostflop(node) && board) lineEl.append(h('span', { class: 'ln-board mono', title: 'The board the postflop decisions are shown on' }, board.slice(0, boardNeed(node) * 2)));
    // node info and actions
    const state = htree.tableAt(path);
    const bb = spot.args.big_blind;
    const fmtAmt = (x) => (spot.kind === 'cash' ? fmt.money(x) : `${fmt.bb(x / bb)} bb`);
    const tournament = (spot.args.equity?.model || 'chip_ev') !== 'chip_ev';
    const unitSel = tournament ? select(DISPLAYS.map(([v, t]) => [v, t]), solver.displayOf(spot.args), (v) => solver.setDisplay(v), { label: 'Unit of EVs and equities' }) : null;
    if (unitSel) unitSel.classList.add('sm');
    clear(nodeHead,
      h('span', null, h('b', null, seats[node.player]), ' to act'),
      state ? h('span', null, 'Pot ', h('b', null, fmtAmt(state.pot))) : null,
      state ? h('span', null, 'Behind ', h('b', null, fmtAmt(state.stacks[node.player]))) : null,
      nodelockText(node) ? h('span', { class: 'pill lock', title: `Nodelocked: ${nodelockText(node, node.actions.map((_, i) => deco.find((x) => x.index === i)?.label))}` }, 'nodelocked') : null,
      node.reached_text ? h('span', { title: 'How often the hand gets here (every player\'s share of hands that take the actions on the way)' }, 'Reached ', h('b', null, node.reached_text)) : null,
      node.visits != null ? h('span', { class: 'faint', title: 'Samples that reached this decision' }, `${fmt.num(node.visits, 0)} samples here`) : null,
      eqSummary(node),
      unitSel ? h('label', { class: 'row pf-unit', style: { gap: '4px', alignItems: 'center' } }, h('span', { class: 'faint' }, 'Unit'), unitSel) : null,
      tabSeg);
    clear(actsEl, deco.map((a, i) => {
      const next = childPath(path, a.token);
      const goes = last.nodes.has(next) || htree.entryOf(path, a.index)?.next;
      const na = node.actions[a.index];
      const rangeTxt = na.range_text || na.range || '';
      const b = h('button', { type: 'button', class: `act-btn${na.locked ? ' locked' : ''}`, title: `${a.label}: ${goes ? `go to the next decision (${i + 1})` : 'the hand ends here'}${rangeTxt ? `\nRange: ${rangeTxt}` : ''}${na.locked ? '\nLocked' : ''}${a.ev != null ? `\n${averageHint(seats.length)}` : ''}${poolText(spot, a.ev) ? `\nEV: ${poolText(spot, a.ev)}` : ''}` },
        h('span', { class: 'ab-c', style: { background: a.color } }),
        h('span', { class: 'ab-t' }, h('span', { class: 'ab-l' }, a.label, na.locked ? icon(ICONS.lock, 11) : null), h('span', { class: 'ab-f' }, kv(fmt.pct1(a.frequency), a.ev != null ? ['EV', fmt.signed(a.ev, 2)] : null))),
        i < 9 ? h('kbd', null, String(i + 1)) : null);
      b.addEventListener('click', () => take(a));
      b.addEventListener('contextmenu', (e) => { e.preventDefault(); openNodeMenu(path, a.index, e); });
      return b;
    }));
    // A call that ends the preflop betting with two players and chips behind: study the flop.
    for (const a of deco) {
      const flop = flopSpot(spot, htree, node, a, seats);
      if (flop) actsEl.append(button(`Flop after ${a.label} →`, () => studyFlop(flop), { kind: 'ghost', title: `Open ${flop.multiway ? `3-way with ${flop.names.join(', ')}` : `Postflop with ${flop.oopSeat} (OOP) and ${flop.ipSeat} (IP)`}: pot ${fmt.bb(flop.fields.pot)} bb, the stacks behind and the ranges after this line` }));
    }
    // the grid (postflop decisions of a full tree: on the board chosen)
    const bdata = boardData && boardData.path === path ? boardData : null;
    const cells = Array.from({ length: 169 }, (_, k) => {
      const w = bdata ? bdata.avg.reach[k] : Array.isArray(node.reach) ? node.reach[k] : 1;
      if (!(w > 0)) return null;
      const s = acts.map((a, i) => (bdata ? bdata.avg.actions[i][k] : a.strategy?.[k] ?? 0));
      const aev = acts.map((a, i) => (bdata ? bdata.avg.ev[i][k] : a.ev?.[k] ?? null));
      const aevBest = bdata ? null : acts.some((a) => a.evBest) ? acts.map((a) => a.evBest?.[k] ?? null) : null;
      let ev = null;
      if (aev.some((x) => x != null)) { ev = 0; acts.forEach((a, i) => { ev += s[i] * (aev[i] ?? 0); }); }
      // EQ / EQR of the class (nash / load detail "eq", computed by the server; preflop decisions only).
      // GTO Wizard has no preflop EQR: theta's own is shown only with Settings > Advanced > preflop EQR.
      const eq = bdata ? null : node.eq?.eq?.[k] ?? null;
      const eqr = bdata || !preflopEqrShown() ? null : node.eq?.eqr?.[k] ?? null;
      return { w, s, aev, ev, aevBest, eq, eqr };
    });
    const fixed = !!nodelockText(node) || !!spot?.args?.models?.seats?.[seats[node.player]]; // (the mix is typed in: the quiz grades by EV)
    quizData = needsBoard(d) && !bdata ? null : { cells, deco, fixed, who: seats[node.player], unit, dealt: dealtAt(spot, htree, node, last.nodes) };
    if (quizData && cells.some((c) => c && c.aev?.some((v) => v != null))) actsEl.append(button('Quiz', () => quiz(), { kind: 'ghost', title: 'Trainer: a hand from this range, you choose, the solver grades (Q)', keys: 'Q' }));
    const sel = () => (isolated.length === 1 ? isolated[0] : null);
    const first = acts[0]?.word?.toLowerCase() === 'fold' ? 'fold' : acts[0]?.label?.toLowerCase() || 'first';
    rv.setTitle(`${seats[node.player]} strategy${bdata ? ` on ${bdata.board}` : ''}`);
    rv.set({
      actions: deco, cells, unit: `${unit} vs ${first}`, continuation: true, combos: bdata ? combosMap(bdata.combos) : null, eqrNote: preflopEqrShown() ? node.eq?.note || '' : '',
      evModes: [
        { id: 'ev_fold', label: `EV vs ${first}`, value: (c) => (sel() != null ? c.aev?.[sel()] ?? null : c.ev) },
        { id: 'ev_best', label: 'EV vs best other', value: (c) => { if (!c.aevBest) return null; if (sel() != null) return c.aevBest[sel()]; let m = null; c.aevBest.forEach((x, i) => { if (x != null && (c.s[i] ?? 0) > 0 && (m == null || x > m)) m = x; }); return m; } },
      ],
    });
    {
      // Beside the grid: any other player who still holds a range (not folded, not every hand).
      const { weights, folded } = rangesAt(spot, steps);
      const list = weights.map((w, i) => ({ id: seats[i], label: seats[i], weights: w, i })).filter((x) => x.i !== node.player && !folded[x.i]);
      pair.set(list, list.find((x) => !Array.from(x.weights).every((v) => v >= 0.9995))?.id);
    }
    let main;
    if (tab === 'tree') {
      main = tree.el;
      tree.reveal(path);
    } else if (needsBoard(d) && !bdata) {
      main = h('div', { class: 'bv' }, streetBoard({ need: boardNeed(node), board, onApply: (b) => applyBoard(b) }));
    } else {
      main = h('div', null, node.perHand && !bdata ? h('p', { class: 'small muted' }, 'Each cell averages the hand\'s combos, the EVs too, by how often the player gets here with them, not by which cards the others hold.') : null, bdata ? h('div', { class: 'bv-head small muted row' }, `On ${bdata.board}: each cell averages the hand's combos, weighted by how often they get here. (The EVs too: by the player's own hands alone, not by which cards the others hold.)`, button('Change board', () => { boardData = null; draw(); }, { kind: 'ghost sm' })) : null, pair.el);
    }
    clear(centerBody, h('div', { class: 'rv' }, nodeHead, rareNote(node), actsEl, main, bdata && tab === 'grid' ? comboTable(bdata, deco, { unit }) : null));
    // A whole Monte Carlo hand's postflop decisions without averaged strategies: HRC's warning (once per hand).
    if (mc() && isPostflop(node) && warnedAverages !== solver.current) {
      warnedAverages = solver.current;
      import('./postflopcalc.js').then((m) => m.averagesWarning(ctx())).then((note) => { if (note && path === node.path) centerBody.querySelector('.rv')?.insertBefore(note, actsEl); }).catch(() => {});
    }
    // the side: hand panel, locks, ranges, players, table, comparison, settings
    drawSide({ spot, steps, seats, deco, node, state, d });
    publishRanges({ spot, steps, seats });
    sayConvergence(solver.busy());
    exactBtn.hidden = solver.busy() || !last?.result?.accuracy?.exact_available;
  }

  /** The board for a postflop decision of a full tree: the cards chosen already, else ask. */
  function ensureBoard() {
    const d = decisionData();
    if (!d || !needsBoard(d)) return;
    const need = boardNeed(d.node);
    if (board.length >= need * 2 && !(boardData && boardData.path === path)) applyBoard(board.slice(0, need * 2), true);
  }
  async function applyBoard(b, quiet = false) {
    const d = decisionData();
    if (!d) return;
    const need = boardNeed(d.node);
    // Earlier streets' cards stay; a longer board keeps its later cards for the next streets.
    board = b.length >= board.length || !board.startsWith(b) ? b : board;
    try {
      const data = await loadBoard(solver, path, d.acts, b.slice(0, need * 2));
      boardData = { path, board: b.slice(0, need * 2), ...data };
      draw();
    } catch (e) {
      if (!quiet) toast(e, 'error');
    }
  }

  function goChild(p, a) {
    const next = childPath(p, a.token);
    solver.view(next).then((v) => { if (v.nodes.has(next)) show(next); else toast(`${a.label}: the hand ends here.`); }).catch((e) => toast(e, 'error'));
  }

  /** Opens a flop spot on its page: two players, or three and four. */
  function studyFlop(spot) {
    if (spot.multiway) handoff.multiway = spot; else handoff.postflop = spot;
    location.hash = spot.multiway ? '#/multiway' : '#/postflop';
  }

  /** The postflop spot after action `a` when it closes the preflop betting with two to four players and chips behind. */
  function flopSpot(spot, htree, node, a, seats) {
    if (a.kind !== 'call' && a.kind !== 'check') return null;
    const entry = htree.entryOf(path, a.index);
    if (!entry || entry.next) return null;
    const st = entry.table;
    // In the order they act after the flop.
    const live = last.result.order_after_flop.filter((i) => st && !st.folded[i]);
    if (live.length < 2 || live.length > 4 || live.some((i) => st.all_in[i])) return null;
    const [oop, ip] = live;
    const steps = [...lineOf(last.nodes, last.root, path).slice(0, -1), { node, taken: a.index }];
    const { weights, folded } = rangesAt(spot, steps);
    const where = `${lineText(steps, seats)} (${spot.name || 'preflop'})`;
    const lineFolded = lineFolds(seats.map((seat, i) => ({ seat, range: folded[i] ? rangeText(weights[i], 'pio') : null })), where);
    if (live.length > 2) {
      return { multiway: true, ...multiwayFlop({ args: spot.args, pot: st.pot, table: st.stacks, folded: lineFolded, players: livePlayers({ args: spot.args, st, live, seats, range: (i) => rangeText(weights[i], 'pio') }) }), where, names: live.map((i) => seats[i]) };
    }
    return {
      ...flopSpotFields({
        args: spot.args, pot: st.pot, behind: [st.stacks[oop], st.stacks[ip]], others: st.stacks.filter((_, i) => i !== oop && i !== ip), table: st.stacks, seats: [oop, ip],
        oop: rangeText(weights[oop], 'pio'), ip: rangeText(weights[ip], 'pio'), oopSeat: seats[oop], ipSeat: seats[ip],
        folded: lineFolded,
      }),
      oopSeat: seats[oop], ipSeat: seats[ip], where,
    };
  }

  function take(a) {
    const next = childPath(path, a.token);
    if (!last.nodes.has(next)) {
      // The view holds one level below; ask for the child (it may be an end of the hand).
      solver.view(next).then((v) => { if (v.nodes.has(next)) { last = v; path = next; boardData = null; isolated = []; draw(); ensureBoard(); } else toast(`${a.label}: the hand ends here.`); }).catch((e) => toast(e, 'error'));
      return;
    }
    show(next);
  }

  function back() {
    const steps = lineOf(last.nodes, last.root, path);
    if (steps.length > 1) show(steps[steps.length - 2].node.path);
  }

  /** Lab's seat click: the seat's last decision on this line, else on, everyone before him folding or checking. */
  async function jumpTo(seat) {
    const steps = lineOf(last.nodes, last.root, path);
    for (let i = steps.length - 2; i >= 0; i--) if (steps[i].node.player === seat) { show(steps[i].node.path); return; }
    let p = path;
    let view = last;
    for (let guard = 0; guard < 12; guard++) {
      const node = view.nodes.get(p);
      if (!node) break;
      if (node.player === seat) { show(p); return; }
      const tok = (a) => a.action.trim().split(/[\s,]+/)[0];
      const i = node.actions.findIndex((a) => tok(a) === 'X') >= 0 ? node.actions.findIndex((a) => tok(a) === 'X') : node.actions.findIndex((a) => tok(a) === 'F');
      if (i < 0) break;
      p = childPath(p, node.actions[i].action);
      view = await solver.view(p).catch(() => null);
      if (!view || !view.nodes.has(p)) break;
    }
    toast(`${solver.current.spot.seats?.[seat] || 'That seat'} has no decision on this line.`);
  }

  function rangesAt(spot, steps) {
    const n = spot.args.stacks.length;
    return rangesAlong(steps, handTree(fakeHand(spot, last, path)), spot, n);
  }

  function publishRanges({ spot, steps, seats }) {
    const { weights, folded } = rangesAt(spot, steps);
    const where = lineText(steps, seats);
    const live = seats.filter((_, i) => !folded[i]);
    const folds = live.length >= 2 && live.length <= 4 ? lineFolds(seats.map((seat, i) => ({ seat, range: folded[i] ? rangeText(weights[i], 'pio') : null })), where) : null;
    handoff.ranges = weights.map((w, i) => ({ label: seats[i], seat: seats[i], live, folds, where: `at ${where}`, weights: Array.from(w) })).filter((_, i) => !folded[i]);
  }

  function lineText(steps, seats) {
    const parts = steps.filter((s) => s.taken != null).map((s) => `${seats[s.node.player]} ${s.node.actions[s.taken].action}`);
    return parts.length ? parts.join(', ') : 'the first decision';
  }

  // ---------- the side panel ----------
  function drawSide({ spot, steps, seats, deco, node, state, d }) {
    const { weights, folded } = rangesAt(spot, steps);
    const rangeCards = [];
    weights.forEach((w, i) => {
      if (folded[i] || w.every((x) => x >= 0.9995)) return;
      const v = createRangeViewer({ title: seats[i], compact: true, showDetail: false });
      v.setRange(w, { label: 'Range' });
      const open = button('Edit', () => { handoff.editor = expandClasses(w); location.hash = '#/ranges'; }, { kind: 'ghost sm', title: 'Open this range in the range editor' });
      v.el.querySelector('.rv-tools').append(open);
      rangeCards.push(v.el);
    });
    const res = last.result;
    const unit = res.unit?.symbol || '';
    const sat = spot.model === 'satellite' ? seatValueOf(spot.args.equity, spot.form) : null;
    const ex = Array.isArray(res.exploitability) ? res.exploitability : null;
    const bbOf = (i) => spot.args.stacks[i] / spot.args.big_blind;
    const evRows = (res.seats || []).map((s, i) => {
      const si = res.stack_info?.[i];
      const seatBtn = h('button', { type: 'button', class: 'link-btn', title: `${si ? `${fmt.num(si.chips, 0)} chips, ${fmt.num(si.blinds, 1)} blinds, ${fmt.num(si.adj_blinds, 1)} adjusted blinds, M ${fmt.num(si.m_factor, 1)}. ` : ''}Go to ${seats[i] || s}'s decision on this line` }, seats[i] || s);
      seatBtn.addEventListener('click', () => jumpTo(i));
      return h('tr', { class: i === node.player ? 'acting' : null },
        h('td', null, seatBtn),
        h('td', { class: 'num' }, spot.kind === 'cash' ? fmt.money(spot.args.stacks[i]) : fmt.bb(bbOf(i))),
        h('td', { class: 'num' }, fmt.num(res.start_equity?.[i], 2)),
        h('td', { class: 'num', title: poolText(spot, (res.ev?.[i] ?? 0) - (res.start_equity?.[i] ?? 0)) || null }, fmt.num(res.ev?.[i], 2)),
        h('td', { class: 'num' }, fmt.signed((res.ev?.[i] ?? 0) - (res.start_equity?.[i] ?? 0), 2)),
        ex ? h('td', { class: 'num', title: 'How much a best response against everyone else\'s strategy would gain (HRC\'s Exploit column)' }, fmt.num(ex[i], ex[i] < 0.01 ? 4 : 3)) : null,
        sat && unit === '$' ? h('td', { class: 'num' }, fmt.pct1((res.ev?.[i] ?? 0) / sat)) : null,
        lockBefore ? h('td', { class: 'num' }, fmt.signed((res.ev?.[i] ?? 0) - (lockBefore[i] ?? 0), 2)) : null);
    });
    const locks = solver.current.locks || [];
    const lockedHere = !!nodelockText(node);
    clear(sideBody,
      h('div', { class: 'sec' }, rv.detailEl),
      preflopModelsPanel(last.result, path, { unit: last.result.unit?.symbol || 'bb', points: trustPoints, sweep: (lv) => preflopTrust(lv), takeOff: takeModelsOff }),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Lock this decision', lockedHere ? h('span', { class: 'pill lock' }, 'nodelocked') : null),
        lockedHere ? h('p', { class: 'small' }, `${nodelockText(node, node.actions.map((_, i) => d.acts.find((x) => x.index === i)?.label))}.`) : null,
        h('p', { class: 'small muted' }, mc() ? 'Fix a strategy here; the other players adapt as the tree samples on.' : 'Fix a strategy here and solve again: the other players adapt.'),
        h('div', { class: 'rin-btns' },
          button(mc() ? 'Frequency lock…' : 'Set a frequency…', () => (mc() ? COMMANDS.frequencyLock(page, path) : lockFrequency(path)).catch((e) => toast(e, 'error')), { kind: 'sm', title: mc() ? 'Target frequencies per action, kept by the sampling' : 'e.g. open 40%: hands are chosen by EV' }),
          button('Edit a range…', () => lockRange(), { kind: 'sm', title: 'Paint the hands that take an action' }),
          button('Node menu…', (e) => openNodeMenu(path, defaultAction(d), e.currentTarget), { kind: 'sm', title: 'Every node command: copy / paste, lock, set strategy, best response, prune (Shift+F10, right-click)' }),
          locks.length || lockedHere ? button('Unlock all', () => unlockAll(), { kind: 'sm danger' }) : null),
        locks.length ? h('ul', { class: 'small muted', style: { margin: 0, paddingLeft: '16px' } }, locks.map((l) => h('li', null, `${l.where}: ${l.label}`))) : null),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Ranges at this node'), rangeCards.length ? h('div', { class: 'ranges-row' }, rangeCards) : h('p', { class: 'small muted' }, 'Nobody has acted yet: every player still holds every hand.')),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, `Players${unit ? ` (${unit})` : ''}`),
        h('div', { class: 'pf-players-box' }, h('table', { class: 'tbl pf-players' }, h('thead', null, h('tr', null, h('th', null, 'Seat'), h('th', { class: 'num', title: spot.kind === 'cash' ? 'In dollars' : 'In big blinds' }, 'Stack'), h('th', { class: 'num' }, 'Before'), h('th', { class: 'num' }, 'EV'), h('th', { class: 'num' }, 'Gain'),
          ex ? h('th', { class: 'num' }, 'Exploit') : null, sat && unit === '$' ? h('th', { class: 'num', title: 'Chance of a seat: equity over the seat value' }, 'Seat chance') : null,
          lockBefore ? h('th', { class: 'num', title: 'Change since the last lock' }, 'Δ lock') : null)), h('tbody', null, evRows))),
        h('p', { class: 'small faint' }, spot.summary || '')),
      lockReplies && lockReplies.path === path && lockReplies.before.length ? h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Replies before and after the lock'),
        h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Next decision'), h('th', { class: 'num' }, 'Before'), h('th', { class: 'num' }, 'After'))),
          h('tbody', null, lockReplies.before.flatMap((b) => b.actions.map((a, i) => h('tr', null,
            h('td', null, i === 0 ? h('span', { class: 'faint' }, `${b.who} after ${b.label}: `) : null, a.label),
            h('td', { class: 'num' }, fmt.pct(a.frequency)),
            h('td', { class: 'num' }, fmt.pct(lockReplies.after.find((x) => x.path === b.path)?.actions[i]?.frequency)))))))) : null,
      tablePanel({ spot, steps, seats, node, state }),
      compareSec,
      settingsPanel(spot));
    drawCompare();
  }

  /** The table at this decision: seats, stacks, bets, who has folded or is all-in, the pot and the line per street. */
  function tablePanel({ spot, steps, seats, node, state }) {
    if (!state) return null;
    const bb = spot.args.big_blind;
    const amt = (x) => (spot.kind === 'cash' ? fmt.money(x) : fmt.bb(x / bb));
    const rows = seats.map((s, i) => h('tr', { class: `${i === node.player ? 'acting' : ''}${state.folded[i] ? ' folded' : ''}` },
      h('td', null, s, i === node.player ? h('span', { class: 'pill' }, 'to act') : null),
      h('td', { class: 'num' }, amt(state.stacks[i])),
      h('td', { class: 'num' }, state.bets[i] > 0 ? amt(state.bets[i]) : ''),
      h('td', { class: 'small faint' }, state.folded[i] ? 'folded' : state.all_in[i] ? 'all-in' : '')));
    const STREETS = ['Preflop', 'Flop', 'Turn', 'River'];
    const byStreet = new Map();
    for (const st of steps) {
      if (st.taken == null) continue;
      const k = st.node.street ?? 0;
      if (!byStreet.has(k)) byStreet.set(k, []);
      const lab = decisionOf(st.node.path)?.deco.find((x) => x.index === st.taken)?.label || st.node.actions[st.taken].action;
      byStreet.get(k).push(`${seats[st.node.player]} ${lab}`);
    }
    const cards = board ? [board.slice(0, 6), board.slice(6, 8), board.slice(8, 10)] : [];
    return h('details', { class: 'sec pf-table', open: store.get('preflop.tableOpen', false) ? true : null, ontoggle: (e) => store.set('preflop.tableOpen', e.target.open) },
      h('summary', { class: 'sec-t' }, 'Table', h('span', { class: 'small faint' }, `pot ${amt(state.pot)}${spot.kind === 'cash' ? '' : ' bb'}`)),
      h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Seat'), h('th', { class: 'num' }, 'Behind'), h('th', { class: 'num' }, 'In front'), h('th', null, ''))), h('tbody', null, rows)),
      byStreet.size ? h('ul', { class: 'small pf-streets' }, [...byStreet].map(([k, xs]) => h('li', null, h('b', null, `${STREETS[k] || `Street ${k}`}${k > 0 && cards[k - 1] ? ` (${cards[k - 1]})` : ''}: `), xs.join(', ')))) : null);
  }

  /** The hand's settings in words, and the raw arguments. */
  function settingsPanel(spot) {
    const a = spot.args;
    const bbs = a.stacks.map((s) => s / a.big_blind);
    const avg = bbs.reduce((x, y) => x + y, 0) / bbs.length;
    const model = { chip_ev: 'Chip EV', icm: 'ICM', mtt_icm: 'MTT ICM', fgs: 'FGS' }[a.equity?.model] || a.equity?.model || 'Chip EV';
    const ante = a.ante ? `${Number((a.ante / a.big_blind).toFixed(4))} bb, ${{ bb_ante_first: 'BB ante (ante first)', bb_blind_first: 'BB ante (blind first)', regular: 'everyone' }[a.ante_type] || 'who posts it is not said'}` : 'none';
    const res = last?.result;
    const mem = res?.memory?.bytes ?? res?.memory?.own?.bytes;
    return h('details', { class: 'sec pf-settings' },
      h('summary', { class: 'sec-t' }, 'Hand settings'),
      h('dl', { class: 'kv small' },
        h('dt', null, 'Players'), h('dd', null, String(a.stacks.length)),
        h('dt', null, 'Stacks (bb)'), h('dd', null, kv(['Min', fmt.bb(Math.min(...bbs))], ['Avg', fmt.bb(avg)], ['Max', fmt.bb(Math.max(...bbs))])),
        h('dt', null, 'Blinds'), h('dd', null, `${fmt.amount(a.small_blind)} / ${fmt.amount(a.big_blind)}${a.straddle && a.straddle !== 'off' ? `, straddle ${a.straddle}` : ''}${a.splash > 0 ? `, splash ${fmt.num(a.splash / a.big_blind, 2)} bb` : ''}${a.skip_sb ? ', no small blind' : ''}`),
        h('dt', null, 'Ante'), h('dd', null, ante),
        h('dt', null, 'Equity model'), h('dd', null, `${model}${a.equity?.payouts ? `, payouts ${a.equity.payouts.slice(0, 6).join(' / ')}${a.equity.payouts.length > 6 ? ' …' : ''}` : ''}${a.equity?.bounty ? `, bounties (${a.equity.bounty.type})` : ''}${a.equity?.rake ? ', raked' : ''}`),
        h('dt', null, 'Engine'), h('dd', null, spot.engine === 'monte_carlo' ? `Monte Carlo, ${a.tree?.type || 'general'} tree` : 'Enumerated (exact)'),
        a.postflop ? [h('dt', null, 'After the flop'), h('dd', null, a.postflop.type === 'off' ? 'off (all-in or fold)' : `${a.postflop.type}${a.postflop.postflop_geo ? `, ${a.postflop.postflop_geo[0]?.[0]}% geometric` : ''}`)] : null,
        a.abstraction ? [h('dt', null, 'Abstraction'), h('dd', null, String(a.abstraction))] : null,
        h('dt', null, spot.engine === 'monte_carlo' ? 'Samples' : 'Iterations'), h('dd', null, fmt.num(spot.engine === 'monte_carlo' ? solver.current?.deals ?? spot.iterations : solver.current?.iterations ?? spot.iterations, 0)),
        mem ? [h('dt', null, 'Tree memory'), h('dd', null, `${fmt.num(mem / 1e6, 0)} MB`)] : null),
      h('details', null, h('summary', { class: 'small muted' }, 'Arguments (nash)'), h('pre', { class: 'mono small pf-args' }, JSON.stringify(a, null, 1))));
  }

  // ---------- comparison with chip EV ----------
  const compareSec = h('div', { class: 'sec pf-cmp' });
  let cmpSeq = 0;
  async function drawCompare() {
    const run = solver.current;
    const tournament = run && (run.spot.args.equity?.model || 'chip_ev') !== 'chip_ev';
    if (!tournament) { compareSec.hidden = true; return; }
    compareSec.hidden = false;
    const cmp = run.compare;
    const head = h('div', { class: 'sec-t' }, 'Compared with chip EV', cmp ? button('Stop', () => solver.stopCompare(), { kind: 'ghost sm' }) : null);
    if (!cmp) {
      clear(compareSec, head, h('p', { class: 'small muted' }, 'The same spot solved without ICM: how much the prize structure changes this decision.'),
        button('Compare with chip EV', () => solver.startCompare(), { kind: 'sm', title: 'Solves the spot again under chip EV in a second session', disabled: solver.busy() }));
      return;
    }
    if (cmp.state !== 'idle') {
      const p = cmp.progress;
      clear(compareSec, head, h('p', { class: 'small muted' }, cmp.state === 'failed' ? `Failed: ${cmp.error}` : `Solving under chip EV${p?.fraction != null ? ` ${fmt.pct(p.fraction)}` : p?.total ? ` ${fmt.pct((p.deals || 0) / p.total)}` : '…'}`));
      return;
    }
    const seq = ++cmpSeq;
    try {
      const v = await solver.view(path, 'compare');
      if (seq !== cmpSeq) return;
      const node = v.nodes.get(path);
      const d = decisionData();
      if (!node || !d) { clear(compareSec, head, h('p', { class: 'small muted' }, 'This decision is not in the chip EV tree.')); return; }
      const cacts = actionsOf(d.spot, handTree(fakeHand(d.spot, v, `${path}|cmp`)), node, v.nodes);
      const mine = createRangeViewer({ title: 'This model', compact: true, showDetail: false });
      const theirs = createRangeViewer({ title: 'Chip EV', compact: true, showDetail: false });
      const cellsOf = (n, acts) => Array.from({ length: 169 }, (_, k) => { const w = Array.isArray(n.reach) ? n.reach[k] : 1; return w > 0 ? { w, s: acts.map((a) => a.strategy?.[k] ?? 0) } : null; });
      mine.set({ actions: d.deco, cells: cellsOf(d.node, d.acts) });
      theirs.set({ actions: d.deco, cells: cellsOf(node, cacts) });
      clear(compareSec, head,
        h('div', { class: 'ranges-row' }, mine.el, theirs.el),
        h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Action'), h('th', { class: 'num' }, 'Here'), h('th', { class: 'num' }, 'Chip EV'), h('th', { class: 'num' }, 'Difference'))),
          h('tbody', null, d.deco.map((a) => { const x = d.acts[a.index].frequency; const y = cacts[a.index]?.frequency; return h('tr', null, h('td', null, h('span', { class: 'sw', style: { background: a.color } }), ' ', a.label), h('td', { class: 'num' }, fmt.pct1(x)), h('td', { class: 'num' }, fmt.pct1(y)), h('td', { class: 'num' }, y == null ? '–' : fmt.signed((x - y) * 100, 1))); }))));
    } catch (e) {
      clear(compareSec, head, problemEl(e, { small: true }));
    }
  }

  // ---------- node commands ----------
  /** The decisions one step below a node (the view holds them): who answers each action, and how. */
  function replies(p) {
    const node = last.nodes.get(p);
    if (!node) return [];
    const spot = solver.current.spot;
    const seats = (last.result.seats ? seatLabels(last.result.seats.length) : spot.seats);
    const out = [];
    const parentActs = actionsOf(spot, handTree(fakeHand(spot, last, p)), node, last.nodes);
    for (const [ai, a] of node.actions.entries()) {
      const child = last.nodes.get(childPath(p, a.action));
      if (!child) continue;
      const acts = actionsOf(spot, handTree(fakeHand(spot, last, child.path)), child, last.nodes);
      out.push({ path: child.path, who: seats[child.player], label: parentActs[ai]?.label || a.action, actions: acts.map((x) => ({ label: x.label, frequency: x.frequency })) });
    }
    return out;
  }

  function lineWhere(p = path) { const steps = lineOf(last.nodes, last.root, p); const seats = last.result.seats ? seatLabels(last.result.seats.length) : []; return lineText(steps, seats); }

  /** Runs node commands on the hand (solve.js applySteps), then shows the decision with the replies before and after. */
  async function apply(steps, label, { path: p = path, iterations } = {}) {
    const run = solver.current;
    if (!run) { toast('Solve or open a hand first.', 'error'); return; }
    lockBefore = last.result.ev?.slice() || null;
    const before = replies(p);
    const its = iterations ?? (mc() ? Number(store.get('preflop.mcResample', SOLVER.deals)) : SOLVER.iterations);
    try {
      await argumentsOf(form.places, () => solver.applySteps(steps, { iterations: its }));
    } catch (e) {
      toast(e, 'error');
      lockBefore = null;
      return;
    }
    // The lock list on the side: what was set, per decision.
    const where = lineWhere(p);
    for (const s of steps) {
      const k = Object.keys(s)[0];
      if (k === 'unlock') run.locks = (run.locks || []).filter((l) => !(l.node === p && (s.unlock.action == null || l.action === s.unlock.action)));
      else if (['lock', 'set_strategy', 'frequency_lock', 'best_response'].includes(k)) run.locks = [...(run.locks || []).filter((l) => !(l.node === p && l.action === s[k].action)), { node: p, action: s[k].action, where, label }];
    }
    toast(mc() && !its && steps.some((s) => !s.reset) ? `${label}. Sample more (Run options) so the others adapt.` : label);
    await show(path, { fresh: true });
    lockReplies = { path: p, before, after: replies(p) };
    if (path === p) draw();
  }

  /** The action the commands act on: the one shown alone in the legend, else the first that is not a fold. */
  function defaultAction(d) {
    if (isolated.length === 1) return isolated[0];
    return d?.deco.find((a) => a.kind !== 'fold')?.index ?? d?.deco[0]?.index ?? 0;
  }

  const page = {
    decision: (p) => decisionOf(p),
    path: () => path,
    action: () => (isolated.length === 1 ? isolated[0] : null),
    mc,
    board: () => (boardData && boardData.path === path ? boardData.board : ''),
    apply,
    lockFrequency: (p) => lockFrequency(p),
  };

  async function openNodeMenu(p, ai, at) {
    if (!last) return;
    // A decision the view does not hold (a row of the tree): read it first, staying on the tab.
    if (!decisionOf(p)) {
      const v = await solver.view(p).catch(() => null);
      if (!v?.nodes.has(p)) return;
      last = v;
      path = p;
      boardData = null;
      isolated = [];
    }
    const items = [...nodeMenuItems(page, p, ai)];
    const extra = toolItems({ ...ctx(), path: p, node: last.nodes.get(p), nodeName: p.slice(1, -1), action: ai });
    if (extra?.length) items.push({ sep: true }, ...extra);
    popupMenu(at, items);
  }
  /** Right-click on the grid: the hand's main action, or the action shown alone. */
  function gridMenu(k, e) {
    const d = decisionData();
    if (!d) return;
    let ai = isolated.length === 1 ? isolated[0] : null;
    if (ai == null) {
      let best = -1;
      d.acts.forEach((a, i) => { const f = a.strategy?.[k] ?? 0; if (f > best && d.deco.some((x) => x.index === i)) { best = f; ai = i; } });
    }
    openNodeMenu(path, ai ?? defaultAction(d), e);
  }

  async function lockRange() {
    const d = decisionData();
    if (!d) return;
    const pick = await chooseAction(d.deco, 'Which action\'s hands do you want to set?');
    if (pick == null) return;
    await COMMANDS.editRange(page, path, pick).catch((e) => toast(e, 'error'));
  }

  /** Push/fold: a frequency filled by EV (the hands that gain most take the action first), locked, solved again. */
  async function lockFrequency(p = path) {
    const { acts, deco, node } = decisionOf(p);
    const pickSel = select(deco.map((a) => [a.index, `${a.label} (now ${fmt.pct1(a.frequency)})`]), deco[0].index, null, { label: 'Action' });
    const freq = num(Math.round((deco[0].frequency ?? 0) * 100), { min: 0, max: 100, step: 1, width: '90px' });
    pickSel.addEventListener('change', () => { const a = deco.find((x) => String(x.index) === pickSel.value); freq.value = Math.round((a.frequency ?? 0) * 100); });
    const ok = await dialog({
      title: 'Lock a frequency',
      body: [field('Action', pickSel), field('Frequency (% of the hands that get here)', freq),
        h('p', { class: 'small muted' }, 'Hands are chosen by EV: those that gain most from this action over their best alternative take it first, the last one in part (as GTO Wizard fills a frequency). The action\'s range is then locked and the spot solved again.')],
      buttons: [['Cancel', null], ['Lock and solve', true, 'primary']],
    });
    if (!ok) return;
    const ai = Number(pickSel.value);
    const target = Math.max(0, Math.min(100, Number(freq.value))) / 100;
    const reach = node.reach || new Array(169).fill(1);
    const a = acts[ai];
    // Rank by (EV of this action - best other EV); without EVs, by the current frequency.
    const gain = (k) => {
      const mine = a.ev?.[k];
      if (mine == null) return a.strategy?.[k] ?? 0;
      let best = -Infinity;
      acts.forEach((b, j) => { if (j !== ai && b.ev?.[k] != null) best = Math.max(best, b.ev[k]); });
      return mine - (best === -Infinity ? 0 : best);
    };
    const order = [...Array(169).keys()].filter((k) => reach[k] > 0).sort((x, y) => gain(y) - gain(x));
    let total = 0;
    for (const k of order) total += reach[k] * combosIn(k);
    let need = target * total;
    const strat = new Float64Array(169);
    for (const k of order) {
      const c = reach[k] * combosIn(k);
      if (need <= 0) break;
      strat[k] = Math.min(1, need / c);
      need -= c * strat[k];
    }
    const range = rangeText(strat, 'pio') || 'AA:0';
    await apply([{ lock: { node: p.slice(1, -1), action: ai, range } }], `Locked ${deco.find((x) => x.index === ai).label} at ${fmt.pct(target)}`, { path: p });
  }

  /** Every locked action of the decisions locked in this session (and this one): unlocked, solved on. */
  async function unlockAll() {
    const run = solver.current;
    const nodes = [...new Set([...(run.locks || []).map((l) => l.node), path])];
    const steps = [];
    for (const n of nodes) {
      const node = last.nodes.get(n) || (await solver.view(n, 'main', { fresh: true }).catch(() => null))?.nodes.get(n);
      node?.actions.forEach((a, i) => { if (a.locked) steps.push({ unlock: { node: n.slice(1, -1), action: i } }); });
      // A frequency lock is taken away by targets of -1 (Auto) everywhere.
      if (mc() && (node?.frequency_lock || (run.locks || []).some((l) => l.node === n && l.action == null))) steps.push({ frequency_lock: { node: n.slice(1, -1), targets: node ? node.actions.map(() => -1) : [], edge: [] } });
    }
    run.locks = [];
    if (!steps.length) { toast('Nothing is locked.'); draw(); return; }
    await apply(steps, 'Unlocked everything');
    run.locks = [];
    draw();
  }

  async function chooseAction(deco, question) {
    return dialog({ title: 'Lock', body: h('p', null, question), buttons: [...deco.map((a) => [a.label, a.index, '']), ['Cancel', null]] });
  }

  let quizData = null;
  function quiz() {
    if (!quizData) return;
    const { cells, deco, fixed, who, unit: u, dealt } = quizData;
    openTrainer({ title: `Quiz: ${who} at ${lineWhere() || 'the first decision'}`, deal: () => preflopDeal(cells, deco, combosIn, CLASS_NAMES, dealt), unit: u, fixed });
  }

  /** What the hand tools (handtools.js) need to know about the page; see its header. */
  function ctx() {
    const run = solver.current;
    const node = last && path ? last.nodes.get(path) : null;
    return {
      run, spot: run?.spot || null, path, node, nodeName: path ? path.slice(1, -1) : null, last,
      action: isolated.length === 1 ? isolated[0] : null,
      board: boardData && boardData.path === path ? boardData.board : board,
      seats: last?.result?.seats ? seatLabels(last.result.seats.length) : run?.spot?.seats || [],
      handPath: () => (run?.session && (run.engine === 'monte_carlo' || run.spot?.engine === 'monte_carlo') ? `live:${run.session}` : run?.spot?.engine === 'enumerated' ? null : run?.file || run?.spot?.open || null),
      show: (p, o) => show(p, o), refresh: () => show(path, { fresh: true }),
    };
  }

  // ---------- keys ----------
  function onKey(e) {
    const t = e.target;
    const k = e.key.toLowerCase();
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') { startSolve(); return true; }
    if (e.key === 'Escape' && solver.busy()) { solver.cancel(); return true; }
    // In the desktop app ⌘S / ⌘O are the File menu's (fileActions below).
    if (!desktop.isDesktop() && (e.metaKey || e.ctrlKey) && !e.altKey && k === 's') { saveSolved(); return true; }
    if (!desktop.isDesktop() && (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && k === 'o') { openSaved(); return true; }
    if (typing(t)) return false;
    if (!last || !path) return false;
    if ((e.key === 'F10' && e.shiftKey) || e.key === 'ContextMenu') {
      const d = decisionData();
      openNodeMenu(path, defaultAction(d), actsEl.querySelector('.act-btn') || actsEl);
      return true;
    }
    if (e.altKey && e.shiftKey && handToolKey(e, ctx())) return true;
    if ((e.metaKey || e.ctrlKey || e.altKey) && nodeKey(page, e)) return true;
    if (t && t.tagName === 'CANVAS') return false;
    if (e.metaKey || e.ctrlKey || e.altKey) return false;
    if (/^[1-9]$/.test(e.key)) {
      const { deco } = decisionData();
      const a = deco[Number(e.key) - 1];
      if (a) { take(a); return true; }
    }
    if (e.key === 'Backspace') { back(); return true; }
    if (e.key === 'Home') { show(last.root); return true; }
    if (e.key === 'q' && quizData) { quiz(); return true; }
    if (e.key === 'v' && quizData) { pair.toggle(); return true; }
    return false;
  }

  // ---------- files ----------
  async function saveSolved() {
    const run = solver.current;
    if (!run || (!run.session && !run.file) || solver.busy()) { toast(solver.busy() ? 'Wait for the solve to finish (or stop it).' : 'Solve or open a hand first.'); return; }
    const spot = run.spot;
    const exact = spot.engine !== 'monte_carlo';
    await saveTo({ kind: exact ? 'preflop_exact' : 'preflop', name: `hands/${(spot.name || 'hand').replaceAll('/', ' ')}`, title: 'Save the solved hand' }, async (target) => {
      if (target.format === 'json') await call('hand_config', { nash: spot.args, save: target.path, overwrite: target.overwrite });
      else await solver.saveHand(target.path, { precision: target.precision, overwrite: target.overwrite });
      recent.add({ path: target.path, kind: 'preflop', name: spot.name, format: target.precision ? `theta ${target.precision}` : target.format });
    });
  }
  /** Asks where (files.js saveDialog) and writes the file there. */
  async function saveTo({ name, ...ask }, write) {
    const told = async (target) => {
      setStatus(`Saving ${target.path}…`);
      try { await write(target); } finally { setStatus(); }
      toast(`Saved ${target.path}`);
    };
    await saveDialog({ ...ask, name: name.replace(/[\\:*?"<>|]/g, ''), write: told }).catch((e) => toast(e, 'error'));
  }
  async function openSaved() {
    const p = await openDialog({ kind: 'preflop' });
    if (!p) return;
    try { await routeOpen(p, 'preflop', openHand); } catch (e) { toast(e, 'error'); }
  }
  async function openHand(p) {
    if (solver.busy()) { toast('Wait for the solve to finish (or stop it).'); return; }
    if (!(await keepUnsaved())) return;
    path = null;
    resetHand();
    await openFile(p, {
      openSpot: (k, f) => form.openSpot(k, f),
      startSolve: (spot) => { spot.summary = spot.summary || `${spot.seats?.length || ''} players, opened from ${p.split(/[\\/]/).pop()}`; store.set('preflop.lastSpot', { name: spot.name, summary: spot.summary, at: Date.now() }); setCrumbs(['Preflop', '#/preflop'], [spot.name || p.split(/[\\/]/).pop()]); toSims = redesign(); solver.solve(spot); stale.clear(); },
      entry: null,
    });
    recent.add({ path: p, kind: 'preflop', format: p.split('.').pop() });
  }

  // ---------- the redesign's views: the Sims screen and the tournament setup (the three panes stay the browser) ----------
  const simHost = h('div', { class: 'sm-host', hidden: true });
  const setupHost = h('div', { class: 'ts-host', hidden: true });
  const pageEl = h('div', { class: 'pf-page' }, el, setupHost, simHost);
  let sims = null;
  let simsRun = null;
  let simsRev = null;
  let setup = null;
  const toSimsBtn = h('button', { type: 'button', class: 'btn ghost sm pf-to-sims', hidden: true, title: 'The solved spot on the Sims screen: the strip of decisions, the grid and its panels', onclick: () => showSims(path || '[]') }, 'Sims screen');
  const toSetupBtn = h('button', { type: 'button', class: 'btn ghost sm pf-to-setup', hidden: true, title: 'The Quick MTT form as the tournament setup, with live ICM', onclick: () => showSetup() }, 'Tournament setup');
  spotPane.querySelector('.pane-head > .row')?.prepend(toSimsBtn, toSetupBtn);
  const syncButtons = () => {
    const r = solver.current;
    toSimsBtn.hidden = !redesign() || !r || (!r.session && !r.file) || solver.busy();
    toSetupBtn.hidden = !redesign() || form.kind !== 'quick';
  };
  offs.push(solver.on(() => syncButtons()));
  function showSims(p = '[]') {
    const r = solver.current;
    if (!r || (!r.session && !r.file)) { toast('Solve the spot first, or open a saved one.'); return; }
    if (!sims || simsRun !== r || simsRev !== r.revision) {
      sims?.dispose();
      sims = preflopSims({
        edit: () => (form.kind === 'quick' ? showSetup() : showClassic()),
        save: saveSolved,
        classic: (q, t) => { showClassic(); if (t && t !== tab) { tabSeg.setValue(t); setTab(t); } show(q); },
        flop: studyFlop,
      });
      simsRun = r;
      simsRev = r.revision;
      // A spot opened from the Library: its settings strip under the decision strip, ‹ back to the Library.
      const lib = store.get('library.opened', null);
      if (lib && (r.spot.open === lib.path || r.spot.file === lib.path)) {
        sims.below = () => settingsStrip(lib, { resolve: () => resolveSpot(lib) });
        sims.back = { href: '#/library', label: 'Library', title: 'Back to the Library' };
      }
      const strip = sims.below;
      sims.below = () => [seatModelsNote(last?.result, takeModelsOff), strip?.()];
      clear(simHost, sims.el);
    }
    el.hidden = true;
    setupHost.hidden = true;
    simHost.hidden = false;
    setCrumbs(['Preflop', '#/preflop'], [r.spot.name || 'Spot']);
    sims.open(p).catch((e) => toast(e, 'error'));
  }
  function showSetup() {
    if (form.kind !== 'quick') form.setKind('quick');
    if (!setup) {
      setup = tournamentSetup({ form, solveBar, setKind: (k) => { form.setKind(k); showClassic(); } });
      setupHost.append(setup.el);
    } else { setup.draw(); }
    setup.attachBar();
    el.hidden = true;
    simHost.hidden = true;
    setupHost.hidden = false;
    setCrumbs(['Tournament setup']);
    syncButtons();
  }
  function showClassic() {
    if (solveBar.parentNode !== spotPane) spotPane.append(solveBar);
    simHost.hidden = true;
    setupHost.hidden = true;
    el.hidden = false;
    const r = solver.current;
    setCrumbs(['Preflop', '#/preflop'], [r?.spot?.name || (form.kind === 'cash' ? 'Cash' : 'Setup')]);
    syncButtons();
  }
  const shown = () => (!simHost.hidden ? 'sims' : !setupHost.hidden ? 'setup' : 'classic');

  drawForm();
  memCheck();
  onSolverState();
  (async () => {
    const want = store.get('preflop.show', null);
    store.set('preflop.show', null);
    const asked = pendingOpen('preflop');
    if (asked) { await openHand(asked).catch((e) => toast(e, 'error')); return; }
    // Re-solve from the Library: a Theta spot's tree in the form; a reference spot solved at once, its line locked.
    const lib = store.get('library.resolve', null);
    if (lib?.nash) {
      store.set('library.resolve', null);
      store.set('library.opened', null);
      const spot = spotFromArgs(lib.nash, lib.name);
      form.openSpot(spot.kind, { nash: lib.nash, name: lib.name });
      if (lib.form) { showClassic(); return; }
      spot.summary = `${lib.nash.stacks.length} players, from the Library`;
      setCrumbs(['Preflop', '#/preflop'], [lib.name]);
      toSims = redesign();
      solver.solve(spot);
      stale.clear();
      return;
    }
    if (redesign() && want === 'setup') { if (form.kind === 'quick') showSetup(); else showClassic(); }
    if (solver.current) {
      show(null);
      stale.solved(spotKey(solver.current.spot), await formSpotArgs());
      if (redesign() && want !== 'setup' && (solver.current.session || solver.current.file)) showSims(store.get('preflop.simPath', '[]'));
      return;
    }
    toSims = redesign() && want !== 'setup';
    if (await solver.restore().catch(() => false)) {
      stale.solved(spotKey(solver.current?.spot), await formSpotArgs());
      return;
    }
    toSims = false;
    emptyState();
    if (redesign() && want !== 'setup' && form.kind === 'quick') showSetup();
  })();

  // ---------- the desktop app's File menu (desktop.js) ----------
  const mcHand = () => { const r = solver.current; return !!r && r.spot.engine === 'monte_carlo' && !!(r.session || r.file); };
  /** Save (⌘S): into the hand's file (its autosave or the file it was saved as) when it has changes, else Save As. */
  async function saveInPlace() {
    const r = solver.current;
    if (!mcHand() || solver.busy()) { await saveSolved(); return; }
    const file = r.spot.file;
    if (!file || !/\.(theta|hrcz)$/i.test(file)) { await saveSolved(); return; }
    if (!solver.unsaved()) { toast(`Saved ${file.split(/[\\/]/).pop()}`); return; }
    setStatus(`Saving ${file}…`);
    try { await solver.saveHand(file, { overwrite: true }); recent.add({ path: file, kind: 'preflop', name: r.spot.name, format: file.split('.').pop() }); toast(`Saved ${file}`); } catch (e) { toast(e, 'error'); } finally { setStatus(); }
  }
  /** Save Setup Only: the spot's settings (HRC's hand config, .json), without the solved tree. */
  async function saveSetup() {
    let spot;
    try { spot = solver.current?.spot || await form.spot(); } catch (e) { toast(e, 'error'); return; }
    await saveTo({ kind: 'setup', name: (spot.name || 'spot').replaceAll('/', ' '), title: 'Save Setup Only', format: 'json' }, async (target) => {
      await call('hand_config', { nash: spot.args, save: target.path, overwrite: target.overwrite });
      recent.add({ path: target.path, kind: 'preflop', name: spot.name, format: 'json' });
    });
  }
  async function exportAs(format) {
    const r = solver.current;
    if (format !== 'hrcz' || !mcHand() || solver.busy()) { toast('Solve or open a full tree first.'); return; }
    await saveTo({ kind: 'preflop', name: (r.spot.name || 'hand').replaceAll('/', ' '), title: 'Export to HRC', format: 'hrcz' }, (target) => solver.saveHand(target.path, { overwrite: target.overwrite }));
  }
  const fileActions = {
    save: saveInPlace, saveAs: saveSolved, saveSetup, exportAs,
    state: () => ({ save: mcHand() || !!solver.current?.session, setup: true, exportHrcz: mcHand() }),
  };

  // A file for this page while it is on screen (files.js routeOpen without the page's own handler).
  const onPending = () => { const p = pendingOpen('preflop'); if (p) openHand(p).catch((e) => toast(e, 'error')); };
  window.addEventListener('theta-pending-open', onPending);
  offs.push(() => window.removeEventListener('theta-pending-open', onPending));

  /** Keys: the Sims screen's own (1-9, Backspace, arrows, Home), then the page's ⌘ keys; the setup takes ⌘↵. */
  function pageKey(e) {
    const v = shown();
    if (v === 'classic') return onKey(e);
    if (v === 'sims' && sims?.onKey(e)) return true;
    if (e.metaKey || e.ctrlKey || e.key === 'Escape') return onKey(e);
    return false;
  }
  return { el: pageEl, onKey: pageKey, openPath: (p) => openHand(p), fileActions, dispose: () => { clearTimeout(memTimer); offs.forEach((f) => f()); sims?.dispose(); setup?.dispose(); setStatus(); } };
}

/** theta's own preflop EQR is shown only with the advanced setting (GTO Wizard has no preflop EQ / EQR). */
const preflopEqrShown = () => settings.get('preflopEqr') === true;

/** The range's EQ (and, with the advanced setting, theta's EQR) at a preflop decision (detail "eq";
 *  theta_preflop::eqr), for the node header. */
function eqSummary(node) {
  const e = node?.eq;
  if (!e || e.range?.eq == null) return e?.note ? h('span', { class: 'faint', title: e.note }, 'EQ –') : null;
  const showEqr = preflopEqrShown() && e.eqr != null;
  const tip = `EQ: all-in equity against the ${e.opponents?.length === 2 ? 'two other players\' ranges' : 'other player\'s range'} here.${showEqr ? ' EQR (theta\'s own preflop extension; GTO Wizard has none) = EV as a share of the pot / (EQ x pot), chip EV only.' : ''}${e.note && showEqr ? ` ${e.note}` : ''}`;
  return h('span', { title: tip }, 'EQ ', h('b', null, fmt.pct1(e.range.eq)), showEqr ? (e.range.eqr != null ? [' EQR ', h('b', null, fmt.pct(e.range.eqr))] : ' EQR –') : null);
}
