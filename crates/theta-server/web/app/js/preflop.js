// theta app: the preflop study flow. Left: the spot (tournament or cash, presets, stacks,
// antes, payouts / ICM / FGS / satellite / bounties) and Solve with progress and Stop. Middle:
// the line as a breadcrumb, the decision's actions as buttons, the acting player's strategy on
// the range viewer. Right: the hand panel, every player's range at the node, node locking.
//
// The solving is solve.js (a live session on the server, kept across reloads); the spot arguments
// come from spot.js and cash.js.

import { live } from './api.js';
import { handTree, joinPath as childPath } from './hand.js';
import { PRESETS, defaultForm, applyPreset, spotOf, seatLabels, bubbleOf, capSettings } from './spot.js';
import { CASH_PRESETS, defaultCashForm, argsOf as cashArgsOf } from './cash.js';
import { actionsOf, fakeHand, lineOf, rangesAlong } from './handdata.js';
import * as solver from './solve.js';
import { decorate } from './actions.js';
import { createRangeViewer } from './rangeviewer.js';
import { CLASS_NAMES, combosIn, rangeText, expandClasses, comboIndexes as expandIdx } from './range.js';
import { openRangeEditor } from './editor.js';
import { h, clear, fmt, field, num, text, select, segmented, button, progressBar, toast, dialog, store, handoff, icon, ICONS, runJob } from './ui.js';
import { setStatus } from './main.js';
import { openTrainer, preflopDeal } from './trainer.js';
import { sideBySide } from './sidebyside.js';
import { saveDialog, openDialog, routeOpen, pendingOpen, recent, openFile } from './files.js';
import { run as call } from './api.js';
import { seatModelsSection, modelsArg, preflopModelsPanel } from './models.js';
import { menuButton } from './menu.js';
import { handMenuItems } from './handtools.js';

const MODELS = [['chip', 'Chip EV'], ['icm', 'ICM'], ['fgs', 'FGS'], ['satellite', 'Satellite']];

const secs = (s) => (!Number.isFinite(s) ? '–' : s < 60 ? `${Math.round(s)} s` : `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, '0')}`);

export function preflopPage() {
  // ---------- the form ----------
  let kind = store.get('preflop.kind', 'tournament');
  let tForm = { ...defaultForm(), ...store.get('preflop.tForm', {}) };
  let cForm = { ...defaultCashForm(), ...store.get('preflop.cForm', {}) };
  const saveForms = () => { store.set('preflop.kind', kind); store.set('preflop.tForm', tForm); store.set('preflop.cForm', cForm); memCheck(); };

  const formBody = h('div', { class: 'pane-body' });
  const formErr = h('p', { class: 'err', hidden: true });
  const pb = progressBar();
  const solveBtn = button('Solve', () => startSolve(), { kind: 'primary', keys: '⌘↵' });
  const stopBtn = button('Stop', () => solver.cancel(), { ico: 'stop' });
  stopBtn.hidden = true;
  pb.el.hidden = true;
  // Before the build: the RAM and GPU memory the game needs and where it solves (preflop_memory).
  const memEl = h('p', { class: 'small muted pf-mem', 'aria-live': 'polite' });
  let memTimer = null;
  let memSeq = 0;
  function memCheck() {
    clearTimeout(memTimer);
    memTimer = setTimeout(async () => {
      const seq = ++memSeq;
      try {
        let args;
        if (kind === 'cash') { caps ??= await capSettings().catch(() => ({})); args = await cashArgsOf(cForm, caps || {}); if (cForm.engine === 'full') args = { ...args, engine: 'monte_carlo' }; } else { const sp = await spotOf(tForm); args = sp.engine === 'monte_carlo' ? { ...sp.args, engine: 'monte_carlo' } : sp.args; }
        const m = await call('preflop_memory', { nash: args });
        if (seq !== memSeq) return;
        const gb = (b) => (b >= 1e9 ? `${fmt.num(b / 1e9, 1)} GB` : `${fmt.num(b / 1e6, 0)} MB`);
        memEl.className = `small pf-mem${m.ram.fits ? ' muted' : ' bad'}`;
        memEl.textContent = `Memory: needs about ${gb(m.ram.needed_bytes)} of RAM${m.ram.total_bytes ? ` (of ${gb(m.ram.total_bytes)}${m.ram.available_bytes ? `, ${gb(m.ram.available_bytes)} free` : ''})` : ''}${m.ram.fits ? '' : ': does NOT fit'} · GPU memory: none (solves on the CPU)`;
        memEl.title = `${m.why_cpu}. GPU: ${m.gpu.name || 'none'}${m.gpu.unified_memory ? ' (unified memory: shares the RAM)' : ''}.`;
      } catch (e) { if (seq === memSeq) { memEl.textContent = ''; memEl.title = ''; } }
    }, 400);
  }
  const solveBar = h('div', { class: 'solve-bar' }, formErr, memEl, pb.el, h('div', { class: 'row' }, solveBtn, stopBtn));
  const kindSeg = segmented([['tournament', 'Tournament'], ['cash', 'Cash']], kind, (v) => { kind = v; saveForms(); drawForm(); }, { label: 'Game' });
  const spotPane = h('aside', { class: 'pane pane-l', 'aria-label': 'Spot' },
    h('div', { class: 'pane-head' }, h('h2', null, 'Spot'), h('span', { class: 'row', style: { gap: '2px' } },
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Open a saved hand: theta (.theta), HRC (.hrcz, .hrcv) or a hand config (.json); a postflop tree opens on the Postflop page', onclick: () => openSaved() }, 'Open…'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Save the solved hand: theta\'s .theta (default) or HRC\'s .hrcz', onclick: () => saveSolved() }, 'Save…'),
      menuButton('Hand', () => handMenuItems(ctx()), { title: 'Tools on the solved hand and this decision' }))),
    h('div', { class: 'pane-sub' }, kindSeg), formBody, solveBar);

  function drawForm() {
    if (kind === 'cash') drawCash();
    else drawTournament();
    // Player models on seats (models.js; nash models): appended to either form.
    const f = kind === 'cash' ? cForm : tForm;
    formBody.append(seatModelsSection(seatModels, seatLabels(f.players), () => store.set('preflop.models', seatModels)));
  }
  const seatModels = { seats: {}, hero: null, trust: null, ...store.get('preflop.models', {}) };
  let trustPoints = [];

  function seatsTable(form, { bounties = false, unit = 'bb' } = {}) {
    const labels = seatLabels(form.players);
    const rows = [h('span', { class: 'hdr' }, 'Seat'), h('span', { class: 'hdr' }, `Stack (${unit})`)];
    if (bounties) rows.push(h('span', { class: 'hdr' }, 'Bounty'));
    labels.forEach((l, i) => {
      rows.push(h('span', { class: 'seat-n' }, l));
      rows.push(num(form.stacks[i], { min: 0, step: 0.5, label: `${l} stack`, onInput: (v) => { form.stacks[i] = v; saveForms(); } }));
      if (bounties) rows.push(num(form.bounties?.[i] ?? '', { min: 0, label: `${l} bounty`, onInput: (v) => { form.bounties = form.bounties || []; form.bounties[i] = v; saveForms(); } }));
    });
    return h('div', { class: `seats${bounties ? '' : ' no-bounty'}` }, rows);
  }

  function setPlayers(form, n, fill) {
    form.players = n;
    form.stacks = Array.from({ length: n }, (_, i) => form.stacks[i] ?? fill);
    if (form.bounties) form.bounties = Array.from({ length: n }, (_, i) => form.bounties[i] ?? form.bounties[0] ?? 0);
  }

  function drawTournament() {
    const f = tForm;
    const presets = h('div', { class: 'presets' }, Object.entries(PRESETS).map(([id, p]) => {
      const b = h('button', { type: 'button', class: 'preset', 'aria-pressed': String(f.preset === id), title: p.text }, p.title);
      b.addEventListener('click', () => { tForm = applyPreset(tForm, id); saveForms(); drawForm(); });
      return b;
    }));
    const players = select([2, 3, 4, 5, 6, 7, 8, 9].map((n) => [n, `${n} players`]), f.players, (v) => { setPlayers(f, Number(v), 20); f.preset = null; saveForms(); drawForm(); }, { label: 'Players at the table' });
    const anteSeg = segmented([['bb', 'BB ante'], ['all', 'Everyone'], ['none', 'None']], f.anteMode, (v) => { f.anteMode = v; saveForms(); drawForm(); }, { small: true, label: 'Ante' });
    const model = segmented(MODELS, f.model, (v) => { f.model = v; saveForms(); drawForm(); }, { label: 'Payout model' });
    const bubble = bubbleOf(f);
    const modelFields = [];
    if (f.model === 'icm' || f.model === 'fgs') {
      modelFields.push(
        h('div', { class: 'grid2' },
          field('Players left', num(f.left, { min: 2, step: 1, onInput: (v) => { f.left = v; saveForms(); } })),
          f.model === 'icm' ? field('Field avg stack (bb)', num(f.avgStack, { min: 1, onInput: (v) => { f.avgStack = v; saveForms(); } }), 'when more are left than seated') : h('span')),
        field('Payouts, 1st place first', text(f.payouts, { mono: true, onInput: (v) => { f.payouts = v; saveForms(); } }), 'Comma separated, any currency'));
    } else if (f.model === 'satellite') {
      modelFields.push(h('div', { class: 'grid3' },
        field('Players left', num(f.left, { min: 2, step: 1, onInput: (v) => { f.left = v; saveForms(); } })),
        field('Seats', num(f.satSeats, { min: 1, step: 1, onInput: (v) => { f.satSeats = v; saveForms(); } })),
        field('Seat value', num(f.satValue, { min: 0, onInput: (v) => { f.satValue = v; saveForms(); } }))),
      field('Field avg stack (bb)', num(f.avgStack, { min: 1, onInput: (v) => { f.avgStack = v; saveForms(); } })));
    }
    const bountySel = select([['none', 'No bounties'], ['pko', 'Progressive KO'], ['ko', 'Knockout'], ['mystery', 'Mystery']], f.bountyMode, (v) => { f.bountyMode = v; saveForms(); drawForm(); }, { label: 'Bounties' });
    const bountyFields = [];
    if (f.bountyMode === 'ko') bountyFields.push(field('Bounty per knockout', num(f.koAmount, { min: 0, onInput: (v) => { f.koAmount = v; saveForms(); } })));
    if (f.bountyMode === 'mystery') bountyFields.push(h('div', { class: 'grid2' }, field('Money in envelopes', num(f.mysteryPool, { onInput: (v) => { f.mysteryPool = v; saveForms(); } })), field('Envelopes left', num(f.mysteryEnvelopes, { step: 1, onInput: (v) => { f.mysteryEnvelopes = v; saveForms(); } }))));
    if (f.bountyMode === 'pko') bountyFields.push(field('Avg bounty of the field', num(f.otherBounty, { onInput: (v) => { f.otherBounty = v; saveForms(); } })));
    const tree = segmented([['pushfold', 'Push / fold'], ['full', 'Full tree']], f.engine, (v) => { f.engine = v; saveForms(); drawForm(); }, { label: 'Tree' });
    const treeFields = f.engine === 'full' ? [h('div', { class: 'grid2' },
      field('Open (bb)', num(f.openSize, { min: 1.5, step: 0.1, onInput: (v) => { f.openSize = v; saveForms(); } })),
      field('3-bet (x)', num(f.threeBet, { min: 2, step: 0.1, onInput: (v) => { f.threeBet = v; saveForms(); } }))),
    h('p', { class: 'note' }, 'Full trees are solved by Monte Carlo sampling: slower, with sampling noise. Push/fold is exact.')] : [];

    clear(formBody,
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Preset'), presets),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Table', players), seatsTable(f, { bounties: f.bountyMode === 'pko' }),
        h('div', { class: 'grid2' }, field('Small blind (bb)', num(f.sb, { min: 0, step: 0.1, onInput: (v) => { f.sb = v; saveForms(); } })),
          field('Ante (bb)', num(f.ante, { min: 0, step: 0.05, onInput: (v) => { f.ante = v; saveForms(); } }))),
        h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, h('span', { class: 'fld-l' }, 'Who posts the ante'), anteSeg),
        h('p', { class: 'small faint' }, f.anteMode === 'bb' ? `Big blind ante: the BB posts ${fmt.num(f.ante, 2)} bb for the table, from their stack, before the blind.` : f.anteMode === 'all' ? `Every player posts ${fmt.num(f.ante, 2)} bb, from their stack.` : 'No ante.')),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Payouts'), model, ...modelFields, bubble.text ? h('p', { class: 'small muted' }, bubble.text) : null,
        f.model !== 'chip' ? h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, h('span', { class: 'fld-l' }, 'Bounties'), bountySel) : null, ...bountyFields),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Tree'), tree, ...treeFields));
  }

  let caps = null;
  function drawCash() {
    const f = cForm;
    const presets = h('div', { class: 'presets' }, Object.entries(CASH_PRESETS).map(([id, p]) => {
      const b = h('button', { type: 'button', class: 'preset', 'aria-pressed': String(f.preset === id), title: p.text }, p.title);
      b.addEventListener('click', () => { cForm = { ...defaultCashForm(), ...p.form, preset: id, stacks: Array(p.form.players).fill(p.form.stack), name: p.title }; saveForms(); drawForm(); });
      return b;
    }));
    const players = select([2, 3, 4, 5, 6, 7, 8, 9].map((n) => [n, `${n} players`]), f.players, (v) => { setPlayers(f, Number(v), f.stack || 100 * f.bb); saveForms(); drawForm(); }, { label: 'Players' });
    clear(formBody,
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Preset'), presets),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Table', players), seatsTable(f, { unit: '$' }),
        h('div', { class: 'grid2' }, field('Small blind ($)', num(f.sb, { min: 0, onInput: (v) => { f.sb = v; saveForms(); } })), field('Big blind ($)', num(f.bb, { min: 0, onInput: (v) => { f.bb = v; saveForms(); } }))),
        h('label', { class: 'check' }, h('input', { type: 'checkbox', checked: !!f.straddle, onchange: (e) => { f.straddle = e.target.checked; saveForms(); } }), f.thirdBlind ? 'Straddle on top of the third blind' : 'Straddle (2 bb)')),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Rake and caps'),
        h('div', { class: 'grid2' }, field('Rake (%)', num(f.rake, { min: 0, onInput: (v) => { f.rake = v; saveForms(); } })), field('Rake cap ($)', num(f.rakeCap, { min: 0, onInput: (v) => { f.rakeCap = v; saveForms(); } }))),
        field('Rake rule', select([['no_flop_no_drop', 'No flop, no drop'], ['full', 'Every pot'], ['gg_network', 'GG network']], f.rakeType, (v) => { f.rakeType = v; saveForms(); })),
        h('div', { class: 'grid2' }, field('Max bet ($)', num(f.maxBet, { min: 0, onInput: (v) => { f.maxBet = v; saveForms(); } })), field('Raises per street', num(f.maxRaises, { min: 0, step: 1, onInput: (v) => { f.maxRaises = v; saveForms(); } })))),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Sizes'),
        h('div', { class: 'grid2' }, field('Open (bb, + 1 bb a limper)', num(f.openSize, { min: 1.5, step: 0.5, onInput: (v) => { f.openSize = v; saveForms(); } })), field('3-bet (x)', num(f.threeBet, { min: 2, step: 0.1, onInput: (v) => { f.threeBet = v; saveForms(); } })))));
  }

  // ---------- solving ----------
  async function startSolve() {
    if (solver.busy()) return;
    formErr.hidden = true;
    try {
      let spot;
      if (kind === 'cash') {
        caps ??= await capSettings().catch(() => ({}));
        const args = await cashArgsOf(cForm, caps || {});
        spot = {
          kind: 'cash', name: cForm.name || 'Cash game', form: structuredClone(cForm), args,
          engine: cForm.engine === 'full' ? 'monte_carlo' : 'enumerated', iterations: cForm.engine === 'full' ? cForm.samples : cForm.iterations || 150,
          seats: seatLabels(cForm.players), bb: Number(cForm.bb), increment: cForm.increment, model: 'chip',
        };
      } else {
        spot = await spotOf(tForm);
      }
      spot.summary = summaryOf(spot);
      const models = modelsArg(seatModels);
      if (models) {
        if (spot.engine === 'monte_carlo') throw new Error('Player models need the push/fold (exact) tree; clear the seats\' models for a full tree.');
        spot.args = { ...spot.args, models };
        spot.summary += `, models on ${Object.keys(models.seats).length} seat(s)${models.trust != null ? `, trust ${fmt.pct(models.trust)}` : ''}`;
      }
      trustPoints = [];
      if (spot.engine === 'monte_carlo' && !(await askBigTree(spot))) return;
      store.set('preflop.lastSpot', { name: spot.name, summary: spot.summary });
      path = null;
      solver.solve(spot);
    } catch (e) {
      formErr.textContent = e.message;
      formErr.hidden = false;
    }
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

  function summaryOf(spot) {
    const a = spot.args;
    const bb = a.big_blind;
    const stacks = a.stacks.map((s) => fmt.num(s / bb, 1)).join(' / ');
    const ante = a.ante ? `, ante ${fmt.num(a.ante / bb, 2)} bb (${a.ante_type === 'bb_ante_first' ? 'BB ante' : 'everyone'})` : '';
    const model = { chip_ev: 'Chip EV', icm: 'ICM', mtt_icm: 'MTT ICM', fgs: 'FGS' }[a.equity?.model] || a.equity?.model;
    return `${a.stacks.length}-handed, ${stacks} bb${ante}, ${model}${a.equity?.rake ? ', raked' : ''}${spot.engine === 'monte_carlo' ? ', full tree' : ', push/fold'}`;
  }

  // ---------- the browser ----------
  let path = null; // the decision on screen
  let last = null; // solver.view() result
  let lockBefore = null; // EVs before the last lock, for the comparison
  const lineEl = h('nav', { class: 'line', 'aria-label': 'Line' });
  const nodeHead = h('div', { class: 'node-info' });
  const actsEl = h('div', { class: 'acts', role: 'toolbar', 'aria-label': 'Actions of this decision' });
  const rv = createRangeViewer({ title: '' });
  const pair = sideBySide(rv);
  const centerBody = h('div', { class: 'center-body' });
  const center = h('section', { class: 'center', 'aria-label': 'Strategy' }, lineEl, centerBody);
  const sideBody = h('div', { class: 'pane-body' });
  const side = h('aside', { class: 'pane pane-r', 'aria-label': 'Details' }, h('div', { class: 'pane-head' }, h('h2', null, 'Hand'), h('span', { class: 'small faint' }, 'hover the grid')), sideBody);
  const el = h('div', { class: 'study' }, spotPane, center, side);

  function emptyState() {
    clear(lineEl, h('span', { class: 'muted' }, 'No solve yet'));
    clear(centerBody, h('div', { class: 'empty' },
      h('h2', null, 'Set up a spot, then solve it'),
      h('ol', null,
        h('li', null, 'Pick a preset on the left, or enter the stacks, antes and payouts.'),
        h('li', null, 'Press ', h('kbd', null, 'Solve'), ' (', h('kbd', null, '⌘'), h('kbd', null, '↵'), '). Push/fold spots take a second or two.'),
        h('li', null, 'Click the actions above the grid to walk the tree; each player\'s range at the node is on the right.'))));
    clear(sideBody, h('p', { class: 'muted small' }, 'The hand you hover, the players\' ranges and node locks show here once a spot is solved.'));
  }

  function progressText(run) {
    const p = run.progress;
    if (run.state === 'starting' || run.state === 'building') return { f: null, t: 'Building the tree…' };
    if (!p) return { f: null, t: 'Solving…' };
    const f = p.fraction ?? (p.total ? (p.deals ?? p.iterations ?? 0) / p.total : null);
    const elapsed = (Date.now() - (run.started || Date.now())) / 1000;
    let t = p.status || `${fmt.pct(f)}`;
    t += ` · ${secs(elapsed)}`;
    if (p.deals_per_second > 0 && p.total > p.deals) t += `, ~${secs((p.total - p.deals) / p.deals_per_second)} left`;
    else if (f > 0.02 && f < 1) t += `, ~${secs(elapsed * (1 - f) / f)} left`;
    return { f, t };
  }

  function onSolverState() {
    const run = solver.current;
    const busy = solver.busy();
    solveBtn.disabled = busy;
    stopBtn.hidden = !busy;
    pb.el.hidden = !busy;
    if (busy) {
      const { f, t } = progressText(run);
      pb.set(f, t);
      const mini = progressBar();
      mini.set(f, '');
      setStatus(h('span', { class: 'small muted' }, run.spot?.name || 'Solving'), mini.el);
    } else {
      setStatus();
    }
    if (run?.state === 'failed') { formErr.textContent = run.error; formErr.hidden = false; }
  }

  const offs = [];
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
    } catch (e) { toast(e.message, 'error'); } finally { pb.el.hidden = true; }
  }
  // "How to study this line" asks for a player model: point at the seats' models in the setup.
  const onModelHook = (e) => {
    e.preventDefault();
    const sec = formBody.querySelector('.md-seats');
    sec?.scrollIntoView({ block: 'center' });
    sec?.querySelector('select')?.focus();
    toast('Give that seat a model below (Manage for new ones), then solve again');
  };
  window.addEventListener('theta:player-model', onModelHook);
  offs.push(() => window.removeEventListener('theta:player-model', onModelHook));
  offs.push(solver.on((what) => {
    onSolverState();
    if (what === 'result' && solver.current?.state === 'idle') { show(path || null, { fresh: true }); }
  }));

  async function show(p, { fresh = false } = {}) {
    const run = solver.current;
    if (!run || (!run.session && !run.file)) { emptyState(); return; }
    try {
      let view = await solver.view(p || '[]', 'main', { fresh });
      const root = view.root;
      if (!p || !view.nodes.has(p)) { p = root; view = await solver.view(p); }
      path = p;
      last = view;
      draw();
    } catch (e) {
      if (solver.lostSession(e)) { emptyState(); return; }
      toast(e.message, 'error');
    }
  }

  function decisionData() {
    const spot = solver.current.spot;
    const node = last.nodes.get(path);
    const tree = handTree(fakeHand(spot, last, path));
    const acts = actionsOf(spot, tree, node);
    const deco = decorate(acts.map((a) => ({
      kind: a.series === 'allin' ? 'allin' : a.series.startsWith('bet') ? 'raise' : a.series,
      size: a.series === 'allin' ? 1e9 : Number(a.series.slice(3)) || 0,
      label: a.label, frequency: a.frequency, ev: a.evAvg, token: a.token,
    })));
    return { spot, node, tree, acts, deco };
  }

  // Lines the solution never plays (GTOpen's idea): reached under 0.1 %, the ranges here are not a strategy.
  function rareNote(node, seats) {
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
      h('button', { type: 'button', class: 'btn ghost sm', onclick: study }, 'How to study this line'));
  }

  function draw() {
    const { spot, node, tree, acts, deco } = decisionData();
    const unit = last.result.unit?.symbol || (spot.kind === 'cash' ? '$' : 'bb');
    const seats = last.result.seats ? seatLabels(last.result.seats.length) : spot.seats;
    // the line
    const steps = lineOf(last.nodes, last.root, path);
    clear(lineEl);
    const homeBtn = h('button', { type: 'button', class: 'ln-step', title: 'First decision (Home)', onclick: () => show(last.root) }, h('b', null, spot.name || 'Spot'));
    lineEl.append(homeBtn);
    for (const st of steps) {
      lineEl.append(h('span', { class: 'ln-sep' }, '›'));
      const who = seats[st.node.player];
      if (st.taken == null) {
        lineEl.append(h('span', { class: 'ln-step current', 'aria-current': 'step' }, h('b', null, who), h('span', { class: 'faint' }, 'to act'), lockedPaths().has(st.node.path) ? icon(ICONS.lock, 12) : null));
      } else {
        const a = decorate(actionsOf(spot, handTree(fakeHand(spot, last, st.node.path)), st.node).map((x) => ({ kind: x.series === 'allin' ? 'allin' : x.series.startsWith('bet') ? 'raise' : x.series, size: Number(x.series.slice(3)) || 1e9, label: x.label }))).find((x) => x.index === st.taken);
        const b = h('button', { type: 'button', class: 'ln-step', title: `Back to ${who}'s decision` }, h('b', null, who), h('span', { class: 'ln-act' }, h('span', { class: 'sw', style: { background: a?.color } }), a?.label || st.node.actions[st.taken].action), lockedPaths().has(st.node.path) ? icon(ICONS.lock, 12) : null);
        b.addEventListener('click', () => show(st.node.path));
        lineEl.append(b);
      }
    }
    // node info and actions
    const state = tree.stateOf(path);
    const bb = spot.args.big_blind;
    const fmtAmt = (x) => (spot.kind === 'cash' ? fmt.money(x) : `${fmt.bb(x / bb)} bb`);
    clear(nodeHead,
      h('span', null, h('b', null, seats[node.player]), ' to act'),
      state ? h('span', null, 'Pot ', h('b', null, fmtAmt(state.pot))) : null,
      state ? h('span', null, 'Behind ', h('b', null, fmtAmt(state.stacks[node.player]))) : null,
      h('span', null, 'Iterations ', h('b', null, fmt.num(solver.current.iterations ?? last.result.iterations, 0))),
      lockedPaths().has(path) ? h('span', { class: 'pill lock' }, 'locked') : null,
      node.reached_text ? h('span', { title: 'How often the hand gets here (every player\'s share of hands that take the actions on the way)' }, 'Reached ', h('b', null, node.reached_text)) : null);
    clear(actsEl, deco.map((a, i) => {
      const next = childPath(path, a.token);
      const goes = last.nodes.has(next) || tree.entryOf(path, a.index)?.next;
      const b = h('button', { type: 'button', class: 'act-btn', title: goes ? `${a.label}: go to the next decision (${i + 1})` : `${a.label}: the hand ends here` },
        h('span', { class: 'ab-c', style: { background: a.color } }),
        h('span', { class: 'ab-t' }, h('span', { class: 'ab-l' }, a.label), h('span', { class: 'ab-f' }, `${fmt.pct1(a.frequency)}${a.ev != null ? ` · EV ${fmt.signed(a.ev, 2)}` : ''}`)),
        i < 9 ? h('kbd', null, String(i + 1)) : null);
      b.addEventListener('click', () => take(a));
      return b;
    }));
    // A call that ends the preflop betting with two players and chips behind: study the flop.
    for (const a of deco) {
      const flop = flopSpot(spot, tree, node, a, seats);
      if (flop) actsEl.append(button(`Flop after ${a.label} →`, () => { handoff.postflop = flop; location.hash = '#/postflop'; }, { kind: 'ghost', title: `Open Postflop with ${flop.oopSeat} (OOP) and ${flop.ipSeat} (IP): pot ${fmt.bb(flop.pot)} bb, ${fmt.bb(flop.stack)} bb behind, their ranges after this line` }));
    }
    // the grid
    const cells = Array.from({ length: 169 }, (_, k) => {
      const w = Array.isArray(node.reach) ? node.reach[k] : 1;
      if (!(w > 0)) return null;
      const s = acts.map((a) => a.strategy?.[k] ?? 0);
      const aev = acts.map((a) => a.ev?.[k] ?? null);
      let ev = null;
      if (aev.some((x) => x != null)) { ev = 0; acts.forEach((a, i) => { ev += s[i] * (aev[i] ?? 0); }); }
      return { w, s, aev, ev };
    });
    quizData = { cells, deco, who: seats[node.player], unit };
    if (cells.some((c) => c && c.aev?.some((v) => v != null))) actsEl.append(button('Quiz', () => quiz(), { kind: 'ghost', title: 'Trainer: a hand from this range, you choose, the solver grades (Q)', keys: 'Q' }));
    rv.setTitle(`${seats[node.player]} strategy`);
    rv.set({ actions: deco, cells, unit: `${unit} vs ${acts[0]?.word?.toLowerCase() === 'fold' ? 'fold' : acts[0]?.label?.toLowerCase() || 'first'}` });
    {
      // Beside the grid: any other player who still holds a range (not folded, not every hand).
      const { weights, folded } = rangesAt(spot, steps);
      const list = weights.map((w, i) => ({ id: seats[i], label: seats[i], weights: w, i })).filter((x) => x.i !== node.player && !folded[x.i]);
      pair.set(list, list.find((x) => !Array.from(x.weights).every((v) => v >= 0.9995))?.id);
    }
    clear(centerBody, h('div', { class: 'rv' }, nodeHead, rareNote(node, seats), actsEl, pair.el));
    // the side: hand panel, ranges, locks, summary
    drawSide({ spot, steps, seats, deco, node });
    publishRanges({ spot, steps, seats });
  }

  /** The postflop spot after action `a` when it closes the preflop betting heads-up with chips behind. */
  function flopSpot(spot, tree, node, a, seats) {
    if (a.kind !== 'call' && a.kind !== 'check') return null;
    const entry = tree.entryOf(path, a.index);
    if (!entry || entry.next) return null;
    const st = entry.state;
    const n = spot.args.stacks.length;
    const live = [...Array(n).keys()].filter((i) => !st.folded[i]);
    if (live.length !== 2 || live.some((i) => st.allIn?.[i] || !(st.stacks[i] > 0))) return null;
    const order = (i) => (n === 2 ? (i === 1 ? 0 : 1) : i === n - 2 ? 0 : i === n - 1 ? 1 : i + 2);
    const [oop, ip] = live.sort((x, y) => order(x) - order(y));
    const steps = [...lineOf(last.nodes, last.root, path).slice(0, -1), { node, taken: a.index }];
    const { weights } = rangesAt(spot, steps);
    const bb = spot.args.big_blind;
    return {
      pot: st.pot / bb, stack: Math.min(st.stacks[oop], st.stacks[ip]) / bb,
      oop: rangeText(weights[oop], 'pio'), ip: rangeText(weights[ip], 'pio'),
      oopSeat: seats[oop], ipSeat: seats[ip], where: `${lineText(steps, seats)} (${spot.name || 'preflop'})`,
      rake: spot.kind === 'cash' && spot.args.equity?.rake ? spot.args.equity.rake : null,
    };
  }

  /** What the hand tools (handtools.js) need to know about the page; see its header. */
  function ctx() {
    const run = solver.current;
    const node = last && path ? last.nodes.get(path) : null;
    return {
      run, spot: run?.spot || null, path, node, nodeName: path ? nodeName(path) : null, last,
      action: null, board: '',
      seats: last?.result?.seats ? seatLabels(last.result.seats.length) : run?.spot?.seats || [],
      handPath: () => (run?.session && (run.engine === 'monte_carlo' || run.spot?.engine === 'monte_carlo') ? `live:${run.session}` : run?.file || run?.spot?.open || null),
      show: (p, o) => show(p, o), refresh: () => show(path, { fresh: true }),
    };
  }

  function lockedPaths() { return new Set((solver.current?.locks || []).map((l) => l.node)); }

  function take(a) {
    const next = childPath(path, a.token);
    if (!last.nodes.has(next)) {
      // The view holds one level below; ask for the child (it may be an end of the hand).
      solver.view(next).then((v) => { if (v.nodes.has(next)) { last = v; path = next; draw(); } else toast(`${a.label}: the hand ends here.`); }).catch((e) => toast(e.message, 'error'));
      return;
    }
    show(next);
  }

  function back() {
    const steps = lineOf(last.nodes, last.root, path);
    if (steps.length > 1) show(steps[steps.length - 2].node.path);
  }

  function rangesAt(spot, steps) {
    const n = spot.args.stacks.length;
    return rangesAlong(steps, handTree(fakeHand(spot, last, path)), spot, n);
  }

  function publishRanges({ spot, steps, seats }) {
    const { weights, folded } = rangesAt(spot, steps);
    handoff.ranges = weights.map((w, i) => ({ label: seats[i], where: `at ${lineText(steps, seats)}`, weights: Array.from(w) })).filter((_, i) => !folded[i]);
  }

  function lineText(steps, seats) {
    const parts = steps.filter((s) => s.taken != null).map((s) => `${seats[s.node.player]} ${s.node.actions[s.taken].action}`);
    return parts.length ? parts.join(', ') : 'the first decision';
  }

  function drawSide({ spot, steps, seats, deco, node }) {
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
    const evRows = (res.seats || []).map((s, i) => h('tr', null,
      h('td', null, seats[i] || s),
      h('td', { class: 'num' }, fmt.num(res.start_equity?.[i], 2)),
      h('td', { class: 'num' }, fmt.num(res.ev?.[i], 2)),
      h('td', { class: 'num' }, fmt.signed((res.ev?.[i] ?? 0) - (res.start_equity?.[i] ?? 0), 2)),
      lockBefore ? h('td', { class: 'num' }, fmt.signed((res.ev?.[i] ?? 0) - (lockBefore[i] ?? 0), 2)) : null));
    const locks = solver.current.locks || [];
    clear(sideBody,
      h('div', { class: 'sec' }, rv.detailEl),
      preflopModelsPanel(last.result, path, { unit: last.result.unit?.symbol || 'bb', points: trustPoints, sweep: (lv) => preflopTrust(lv) }),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Lock this decision', lockedPaths().has(path) ? h('span', { class: 'pill lock' }, 'locked') : null),
        h('p', { class: 'small muted' }, 'Fix a strategy here and solve again: the other players adapt.'),
        h('div', { class: 'rin-btns' },
          button('Set a frequency…', () => lockFrequency(deco, node), { kind: 'sm', title: 'e.g. open 40%: hands are chosen by EV' }),
          button('Edit a range…', () => lockRange(deco, node), { kind: 'sm', title: 'Paint the hands that take an action' }),
          locks.length ? button('Unlock all', () => unlockAll(), { kind: 'sm danger' }) : null),
        locks.length ? h('ul', { class: 'small muted', style: { margin: 0, paddingLeft: '16px' } }, locks.map((l) => h('li', null, `${l.where}: ${l.label}`))) : null),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Ranges at this node'), rangeCards.length ? h('div', { class: 'ranges-row' }, rangeCards) : h('p', { class: 'small muted' }, 'Nobody has acted yet: every player still holds every hand.')),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, `Equity${unit ? ` (${unit})` : ''}`),
        h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Seat'), h('th', { class: 'num' }, 'Before'), h('th', { class: 'num' }, 'EV'), h('th', { class: 'num' }, 'Gain'), lockBefore ? h('th', { class: 'num', title: 'Change since the last lock' }, 'Δ lock') : null)), h('tbody', null, evRows)),
        h('p', { class: 'small faint' }, spot.summary || '')),
      lockReplies && lockReplies.path === path && lockReplies.before.length ? h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Replies before and after the lock'),
        h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Next decision'), h('th', { class: 'num' }, 'Before'), h('th', { class: 'num' }, 'After'))),
          h('tbody', null, lockReplies.before.flatMap((b) => b.actions.map((a, i) => h('tr', null,
            h('td', null, i === 0 ? h('span', { class: 'faint' }, `${b.who} after ${b.label}: `) : null, a.label),
            h('td', { class: 'num' }, fmt.pct(a.frequency)),
            h('td', { class: 'num' }, fmt.pct(lockReplies.after.find((x) => x.path === b.path)?.actions[i]?.frequency)))))))) : null);
  }

  // ---------- locks (enumerated: steps on the live session) ----------
  async function runSteps(steps, label) {
    const run = solver.current;
    if (!run?.session) { toast('Locks need a solve in this session (solve again).', 'error'); return; }
    if (run.engine === 'monte_carlo' || run.spot.engine === 'monte_carlo') { toast('Locks here work on push/fold (enumerated) solves; use the classic interface for full trees.', 'error'); return; }
    lockBefore = last.result.ev?.slice() || null;
    const lockedPath = path;
    const repliesBefore = replies(lockedPath);
    pb.el.hidden = false;
    stopBtn.hidden = false;
    solveBtn.disabled = true;
    try {
      await live.steps(run.session, { steps });
      for (;;) {
        const st = await live.status(run.session);
        if (st.state === 'failed') throw new Error(st.error || 'The solve failed.');
        if (st.state === 'idle') { run.revision = st.revision; run.iterations = st.iterations; break; }
        pb.set(st.progress?.fraction ?? null, st.progress?.status || label);
        await new Promise((r) => setTimeout(r, 200));
      }
      toast(label);
    } catch (e) {
      toast(e.message, 'error');
    } finally {
      pb.el.hidden = true;
      stopBtn.hidden = true;
      solveBtn.disabled = false;
    }
    await show(path, { fresh: true });
    lockReplies = { path: lockedPath, before: repliesBefore, after: replies(lockedPath) };
    if (path === lockedPath) draw();
  }

  function nodeName(p) { return p.slice(1, -1); }

  /** The decisions one step below a node (the view holds them): who answers each action, and how. */
  let lockReplies = null;
  function replies(p) {
    const node = last.nodes.get(p);
    if (!node) return [];
    const spot = solver.current.spot;
    const seats = (last.result.seats ? seatLabels(last.result.seats.length) : spot.seats);
    const out = [];
    const parentActs = actionsOf(spot, handTree(fakeHand(spot, last, p)), node);
    for (const [ai, a] of node.actions.entries()) {
      const child = last.nodes.get(childPath(p, a.action));
      if (!child) continue;
      const acts = actionsOf(spot, handTree(fakeHand(spot, last, child.path)), child);
      out.push({ path: child.path, who: seats[child.player], label: parentActs[ai]?.label || a.action, actions: acts.map((x) => ({ label: x.label, frequency: x.frequency })) });
    }
    return out;
  }

  async function lockRange(deco, node) {
    const pick = await chooseAction(deco, 'Which action\'s hands do you want to set?');
    if (pick == null) return;
    const a = deco.find((x) => x.index === pick);
    const strat = Array.from({ length: 169 }, (_, k) => (node.reach?.[k] > 0 ? (decisionData().acts[pick].strategy?.[k] ?? 0) : 0));
    const w = await openRangeEditor({ title: `Lock: how often each hand takes ${a.label}`, initial: strat });
    if (!w) return;
    const cls = new Float64Array(169);
    for (let k = 0; k < 169; k++) { let s = 0; const idx = expandIdx(k); for (const i of idx) s += w[i]; cls[k] = s / idx.length; }
    const range = rangeText(cls, 'pio') || 'AA:0';
    remember({ node: path, where: lineWhere(), label: `${a.label} set by hand` });
    await runSteps([{ lock: { node: nodeName(path), action: pick, range } }, { iterate: { iterations: 300, reset: true } }], `Locked ${a.label}; solved again`);
  }

  async function lockFrequency(deco, node) {
    const { acts } = decisionData();
    const pickSel = select(deco.map((a) => [a.index, `${a.label} (now ${fmt.pct1(a.frequency)})`]), deco[0].index, null, { label: 'Action' });
    const freq = h('input', { type: 'number', min: 0, max: 100, step: 1, value: Math.round((deco[0].frequency ?? 0) * 100), style: { width: '90px' } });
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
    remember({ node: path, where: lineWhere(), label: `${deco.find((x) => x.index === ai).label} ${fmt.pct(target)}` });
    await runSteps([{ lock: { node: nodeName(path), action: ai, range } }, { iterate: { iterations: 300, reset: true } }], `Locked at ${fmt.pct(target)}; solved again`);
  }

  async function unlockAll() {
    const locks = solver.current.locks || [];
    const steps = [...new Set(locks.map((l) => l.node))].map((n) => ({ unlock: { node: nodeName(n) } }));
    solver.current.locks = [];
    await runSteps([...steps, { iterate: { iterations: 300, reset: true } }], 'Unlocked; solved again');
  }

  function remember(lock) { const run = solver.current; run.locks = [...(run.locks || []), lock]; }
  function lineWhere() { const steps = lineOf(last.nodes, last.root, path); const seats = last.result.seats ? seatLabels(last.result.seats.length) : []; return lineText(steps, seats); }

  async function chooseAction(deco, question) {
    return dialog({ title: 'Lock', body: h('p', null, question), buttons: [...deco.map((a) => [a.label, a.index, '']), ['Cancel', null]] });
  }

  let quizData = null;
  function quiz() {
    if (!quizData) return;
    const { cells, deco, who, unit: u } = quizData;
    openTrainer({ title: `Quiz: ${who} at ${lineWhere() || 'the first decision'}`, deal: () => preflopDeal(cells, deco, combosIn, CLASS_NAMES), unit: u });
  }

  // ---------- keys ----------
  function onKey(e) {
    const t = e.target;
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') { startSolve(); return true; }
    if (e.key === 'Escape' && solver.busy()) { solver.cancel(); return true; }
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.tagName === 'CANVAS')) return false;
    if (e.metaKey || e.ctrlKey || e.altKey || !last || !path) return false;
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
    const stem = `hands/${(spot.name || 'hand').replace(/[\\/:*?"<>|]/g, '')}`;
    if (spot.engine !== 'monte_carlo') {
      // A push/fold (enumerated) solve is kept as its setup: it solves again in seconds.
      const input = h('input', { type: 'text', class: 'mono', value: `${stem}.json` });
      const ok = await dialog({ title: 'Save the spot', body: [field('File (a bare name is in the theta folder)', input), h('p', { class: 'small muted' }, 'A push/fold or enumerated solve is saved as its setup (HRC\'s hand config, .json): opening it solves the spot again in seconds. Full trees (Monte Carlo) save as .theta or .hrcz.')], buttons: [['Cancel', null], ['Save', true, 'primary']] });
      if (!ok) return;
      const { fileIn } = await import('./files.js');
      const path = await fileIn(input.value.trim());
      try { await call('hand_config', { nash: spot.args, save: path }); recent.add({ path, kind: 'preflop', name: spot.name, format: 'json' }); toast(`Saved ${path}`); } catch (e) { toast(e.message, 'error'); }
      return;
    }
    const target = await saveDialog({ kind: 'preflop', name: stem, title: 'Save the solved hand' });
    if (!target) return;
    setStatus(`Saving ${target.path}…`);
    try {
      await solver.saveHand(target.path, { precision: target.precision });
      recent.add({ path: target.path, kind: 'preflop', name: spot.name, format: target.precision ? `theta ${target.precision}` : target.format });
      toast(`Saved ${target.path}`);
    } catch (e) { toast(e.message, 'error'); } finally { setStatus(); }
  }
  async function openSaved() {
    const p = await openDialog({ kind: 'preflop' });
    if (!p) return;
    try { await routeOpen(p, 'preflop', openHand); } catch (e) { toast(e.message, 'error'); }
  }
  async function openHand(p) {
    if (solver.busy()) { toast('Wait for the solve to finish (or stop it).'); return; }
    path = null;
    await openFile(p, {
      openSpot: (k, form) => { kind = k; if (k === 'cash') cForm = { ...cForm, ...form }; else tForm = { ...tForm, ...form }; saveForms(); kindSeg.setValue(k); drawForm(); },
      startSolve: (spot) => { spot.summary = spot.summary || `${spot.seats?.length || ''} players, opened from ${p.split(/[\\/]/).pop()}`; store.set('preflop.lastSpot', { name: spot.name, summary: spot.summary }); solver.solve(spot); },
      entry: null,
    });
    recent.add({ path: p, kind: 'preflop', format: p.split('.').pop() });
  }

  drawForm();
  memCheck();
  onSolverState();
  (async () => {
    const asked = pendingOpen('preflop');
    if (asked) { await openHand(asked).catch((e) => toast(e.message, 'error')); return; }
    if (solver.current) { show(null); return; }
    if (await solver.restore().catch(() => false)) return;
    emptyState();
  })();

  return { el, onKey, dispose: () => { offs.forEach((f) => f()); setStatus(); } };
}

