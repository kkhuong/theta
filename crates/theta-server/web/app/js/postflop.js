// theta app: the postflop study flow (2-way, exact). Left: the spot builder (board picker,
// pot and stack in big blinds, both ranges with the range editor / paste / a preflop solve,
// bet-size presets, rake and cash presets, chip EV or ICM, accuracy) with the tree's memory
// shown live and asked about before a big solve. Middle: board + line breadcrumb, the actions,
// turn/river cards at chance nodes, the matrix of the player to act. Right: the hand panel,
// the per-combo table (sortable), both ranges, node locking with before/after.
//
// API: postflop_solve (a job, progress with estimate), postflop_node (line = Pio path
// "r:0:c:b33:Ah"), postflop_lock, postflop_close; memory check: postflop_solve with
// estimate_only (nothing is built).
//
// Study mode (settings.js studyMode, docs/GUI.md "Fast mode and Default mode"): every solve sends `mode`; Fast
// leaves the accuracy to the server (1.5 % of the pot or 60 s, a simpler tree where needed), the answer's
// `accuracy.text` is shown under the Solve button, and Exact solves the same spot in Default mode on the same
// handle (the server continues the Fast solve when it kept the tree). Packs… lists the server's packs
// (fast_pack): run one overnight, or open one of its spots (instant once the pack is solved).
import { qualityNote } from './qualitynote.js';
import { APP, SOLVER } from './defaults.js';
import { run, jobs, call as apiCall, unique, holders, letGo as letThingGo } from './api.js';
import { CHANGED, staleWatch } from './stale.js';
import { asking, letSolveGo, notSolved, WAIT, wasAsked } from './formandsolve.js';
import { decorate } from './actions.js';
import { createRangeViewer, cardsText } from './rangeviewer.js';
import { CLASS_NAMES, CLASS_INDEX, combosIn, expandClasses, canonCombo, comboIndex, RANKS } from './range.js';
import { filteredCells } from './handcells.js';
import { openRangeEditor } from './editor.js';
import { h, clear, fmt, field, num, text, select, segmented, button, progressBar, toast, dialog, store, handoff, runJob, watchJob, icon, ICONS, kv, showProblem, problemEl, clearProblem, named, replace } from './ui.js';
import { argumentsOf, startOver } from './refusals.js';
import { asProblem, isOffline, Problem, stopText, weakerBeside, weakerSide } from './problem.js';
import { setStatus, setCrumbs } from './main.js';
import { createStudy } from './study.js';
import { sideBySide } from './sidebyside.js';
import { openTrainer, postflopDeal, worthOf } from './trainer.js';
import { openReport, reportHooks } from './report.js';
import { openTurnCards } from './turncards.js';
import { saveDialog, openDialog, routeOpen, pendingOpenEntry, recent, autosave } from './files.js';
import * as desktop from './desktop.js';
import { bestResponseView, whyView, whyPanel, createLocks, trustPanel } from './exploit.js';
import { slowQuestions, isGivenUp } from './slowquestions.js';
import { ladderPanel } from './ladder.js';
import { ladderArgs } from './laddermodel.js';
import { playAsModelSection, playedModelNote } from './models.js';
import { openNodelock } from './nodelock.js';
import { bonusText, listBonuses, openBonus } from './incentives.js';
import { inNodeOrder, oneTyped, planOf, sharesOf, shownShares } from './frequencies.js';
import { helpLink } from './help.js';
import { settings, stopRule, studyMode } from './settings.js';
import { heldPct, STOP_RULES, wayGone } from './stoprule.js';
import { deviceLabel } from './devicelabel.js';
import { averagingLabel, DEFAULT_FORM, againArgs, targetFields, typeHow, SRP_SIZES, freshForm, spotForm, solveSpotFields, capOf, limitArgs, foldArgs, bunchingLabel, movePositions, takeRange, chosenStorage, treeSize, treeFits } from './postflopform.js';
import { POSITIONS } from './positions.js';
import { payoutSection } from './payoutform.js';
import { arrived, reUnit, viewNow, viewed } from './answerunit.js';
import { cashGame } from './cashgames.js';
import { hasMinBet, keptAnte, sayBlinds, showIn, takeGame, unitText } from './amounts.js';
import { amountField, amountInput, amountSwitch } from './amountswitch.js';
import { boardCards } from './boardtext.js';
import { boardPicker, cardEl, rangeInput } from './spotparts.js';
import { asksAnte, isTournament } from './payouts.js';
import { askFolds, bunchingSection, playersField } from './bunchingform.js';
import { advancedSection } from './advanced.js';
import { betsArg } from './betsizes.js';
import { betSizeFields, SIZES_HELP } from './betsizeform.js';
import { sendSettings } from './advancedmodel.js';
import { GROUPS, POSTFLOP_SETTINGS } from './postflopsettings.js';
import { showUsed, usedSettings } from './usedsettings.js';
import { fileNotes } from './usedmodel.js';
import { postflopSims } from './simspost.js';
import { amountUnit, dealtOf, setAmountUnit, stopLabel, defaultAccuracyPct, defaultMaxIterations } from './simsmodel.js';
import { createReports } from './simsreport.js';
import { saidLines, sayInPassing } from './usedsettings.js';
import { fileHolds, solveSays, solvedOverFile } from './usedmodel.js';

const SUITS = ['s', 'h', 'd', 'c'];
const SUIT_GLYPH = { s: '♠', h: '♥', d: '♦', c: '♣' };

/** Bet-size presets (% of the pot; "a" all-in). One or two sizes keep trees small. */
const SIZE_PRESETS = {
  // Memory on Kh7d2c, 6 bb pot, 97 bb behind, the default ranges (about 60% of hands each).
  srp: { title: 'Single-raised pot', text: 'Flop 33%, turn 66%, river 75% or all-in; raises all-in; bet + 1 raise. ≈ 0.75 GB at 100 bb.', ...SRP_SIZES },
  srpRaise: { title: 'SRP, flop raise 60%', text: 'As single-raised pot with a 60% flop raise. ≈ 1.3 GB at 100 bb.', bets: { flop: ['33', '60'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2 },
  srp2: { title: 'SRP, two flop sizes', text: 'Flop 33% and 75%. ≈ 1.3 GB at 100 bb.', bets: { flop: ['33,75', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2 },
  threebet: { title: '3-bet pot', text: 'Low SPR: flop 25%, turn 50%, river all-in; raises all-in.', bets: { flop: ['25', 'a'], turn: ['50', 'a'], river: ['a', 'a'] }, cap: 2 },
  simple: { title: 'Simple', text: 'One size a street, raises all-in: the smallest tree (≈ 0.3 GB at 100 bb).', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['a', 'a'] }, cap: 2 },
};

export function postflopPage() {
  const savedForm = keptAnte(store.get('postflop.form', null) || freshForm());
  // Folds from the charts are the positions' own since 2026-12-24 (seatsArg), not kept in the form.
  if (savedForm.folded?.default && !savedForm.lineFolded) savedForm.folded = null;
  // Accuracy blank: the street's default (defaultAccuracyPct: 0.05 % on a flop, 0.5 % on a turn or river). A form
  // saved before 2026-12-20 holds 0.5, the one default then: it becomes blank once (accuracyV 2).
  if (savedForm.accuracyV == null && Number(savedForm.accuracy) === 0.5) savedForm.accuracy = '';
  // Max iterations blank: the street's default (defaultMaxIterations: 2000 on a flop, 1200 on a turn or river). A form
  // saved with the old 1000 becomes blank once (accuracyV 3).
  if ((savedForm.accuracyV ?? 0) < 3 && Number(savedForm.maxIterations) === 1000) savedForm.maxIterations = '';
  let f = { ...DEFAULT_FORM, ...savedForm, accuracyV: 3 };
  f.bets = { ...DEFAULT_FORM.bets, ...(f.bets || {}) };
  // From Preflop's "Flop after …": pot, stack and both ranges of that line.
  const fromPreflop = handoff.postflop;
  handoff.postflop = null;
  if (fromPreflop) {
    f = spotForm(f, fromPreflop.fields);
    store.set('postflop.form', f);
    setTimeout(() => toast(`Ranges of ${fromPreflop.oopSeat} (OOP) and ${fromPreflop.ipSeat} (IP) after ${fromPreflop.where}. ${fromPreflop.note ? `Set up in ${fromPreflop.note}. ` : ''}Pick a flop.`), 50);
  }
  // The accuracy a solve asks for: the form's, else the street's default.
  const accuracyOf = () => Number(f.accuracy) || defaultAccuracyPct(f.board);
  // The iteration cap a solve asks for: the form's, else the street's default.
  const maxItersOf = () => Math.round(f.maxIterations) || defaultMaxIterations(f.board);
  // The rule typed since the spot on screen was opened or solved.
  let ruleTyped = null;
  const again = () => argumentsOf(formBody, () => againArgs(f, ruleTyped));
  /** What solves the spot, by a button or by a key. It goes by numbers of the form, so it fails while one cannot be read, as a job fails. `build` makes its arguments. */
  const solveJob = (op, build, onProgress) => {
    try { return runJob(op, argumentsOf(formBody, build), onProgress); } catch (why) { return { promise: Promise.reject(why), cancel() {} }; }
  };
  let accIn = null, itersIn = null;
  const save = () => { store.set('postflop.form', f); memoryCheck(); advanced?.refresh(); if (accIn) accIn.placeholder = String(defaultAccuracyPct(f.board)); if (itersIn) itersIn.placeholder = String(defaultMaxIterations(f.board)); };

  // ---------- spot builder ----------
  const formBody = h('div', { class: 'pane-body' });
  const formErr = h('div', { class: 'err', role: 'alert', hidden: true });
  const memEl = h('span', { class: 'small muted' });
  const estEl = h('p', { class: 'small muted', hidden: true });
  const estBtn = h('button', { type: 'button', class: 'btn ghost sm', title: 'Build the tree and time a few iterations: memory, time and threads before solving' }, 'Estimate time');
  estBtn.addEventListener('click', () => estimateTime());
  const pb = progressBar();
  pb.el.hidden = true;
  const solveBtn = button('Solve', () => startSolve(), { kind: 'primary', keys: '⌘↵' });
  const stopBtn = button('Stop', () => job?.cancel(), { ico: 'stop' });
  stopBtn.hidden = true;
  // The accuracy the last solve reached, and Exact after a Fast answer.
  const accEl = h('div', { class: 'acc-line small', role: 'status', hidden: true });
  // The result on screen against the form (stale.js): marked when the spot was edited after the solve. Logic only
  // (the page root's data-stale and this line); the redesign styles it.
  const staleEl = h('p', { class: 'small err', role: 'status', hidden: true }, CHANGED);
  const stale = staleWatch('postflop_solve', (v) => { staleEl.hidden = !v; if (el) el.dataset.stale = v ? 'true' : 'false'; });
  const formNow = () => { try { return argsOf(); } catch { return null; } };
  const spotPane = h('aside', { class: 'pane pane-l', 'aria-label': 'Spot' },
    h('div', { class: 'pane-head' }, h('h2', null, 'Spot'), h('span', { class: 'row', style: { gap: '2px' } },
      h('button', { type: 'button', class: 'btn ghost sm pf-to-sims', title: 'The solved spot on the Sims screen: the strip of decisions, the grid and its panels', onclick: () => showSims(sims?.node?.path || store.get('postflop.simPath', 'r:0')) }, 'Sims screen'),
      h('a', { class: 'btn ghost sm', href: '#/multiway', title: 'A pot with three or four players' }, '3-way'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Choose the bet and raise sizes of this spot automatically from a rich menu', onclick: () => {
        try { store.set('postflop.form', argumentsOf(formBody, () => f)); } catch (e) { formError(e); return; }
        location.hash = '#/autosizing';
      } }, 'Auto sizes'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Spots solved ahead of time (overnight) so a tournament break answers them at once', onclick: () => openPacks() }, 'Packs…'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Solve this spot on many flops with a small tree: c-bet frequency and size by flop texture', onclick: () => flopReport() }, 'Flop report…'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Open a saved file (.theta); a preflop hand (.hrcz, .hrcv) opens on the Preflop page', onclick: () => openSaved() }, 'Open…'))),
    formBody,
    h('div', { class: 'solve-bar' }, formErr, h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, memEl, estBtn), estEl, pb.el, h('div', { class: 'row' }, solveBtn, stopBtn), accEl, staleEl));

  function sizesSection() {
    const presets = h('div', { class: 'presets' }, Object.entries(SIZE_PRESETS).map(([id, p]) => h('button', {
      type: 'button', class: 'preset', 'aria-pressed': String(f.preset === id), title: p.text,
      onclick: () => { f.preset = id; f.bets = structuredClone(p.bets); f.cap = p.cap; save(); drawForm(); },
    }, p.title)));
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Bet sizes'), f.treePreset ? h('p', { class: 'small muted' }, 'GTO Wizard\'s library tree has its own sizes (Advanced, Whole tree).') : presets, betSizeFields(f.bets, { disabled: !!f.treePreset, onChange: () => { f.preset = null; save(); } }),
      h('div', { class: 'grid3' }, field('Bets + raises a street', num(f.cap, { min: 1, step: 1, disabled: !!f.treePreset, onInput: (v) => { f.cap = v; save(); } })),
        amountField(f, 'Max bet', f.maxBet, (v) => { f.maxBet = v ?? ''; save(); }, { min: 0, hint: 'live cap; blank: none', step: 1 }),
        amountField(f, 'Bet step', f.increment, (v) => { f.increment = v ?? ''; save(); }, { min: 0, hint: 'blank: any size', step: 0.5 }),
        hasMinBet(f) ? amountField(f, 'Min bet', f.minBet, (v) => { f.minBet = v ?? ''; save(); }, { min: 0, hint: 'blank: the game\'s own', step: 1 }) : null,
        field('Raises a street', num(f.maxRaises, { min: 0, step: 1, onInput: (v) => { f.maxRaises = v ?? ''; save(); } }), 'after the bet; blank: none')),
      h('p', { class: 'small faint' }, `${SIZES_HELP} Every size multiplies the tree.`));
  }

  /** A range taken from a preflop solve: its seat and the line's folds come along (postflopform.js). */
  const take = (who) => (src) => { takeRange(f, who, src); save(); drawForm(); };

  /** The folds follow the two positions (postflopform.js). */
  function movePos() { movePositions(f); save(); drawForm(); }

  /** The pot or the effective stack: the charts' depth goes along (the server works it out from them). */
  function putStacks(part) {
    Object.assign(f, part);
    save();
    drawBunching();
    showSpr();
  }
  // Drawn again on its own, so the field being typed in keeps the focus.
  let bunchEl = null;
  function drawBunching() {
    const next = bunchingSection({ f, save, redraw: drawForm });
    if (bunchEl?.isConnected) replace(bunchEl, next);
    bunchEl = next;
    return next;
  }

  /** A mistake in the form: what it means by the Solve button, and the field it is about marked and opened. */
  const formError = (e) => showProblem(formErr, e, formBody);

  /** Who folded, asked where bunching is on and nothing says it (bunchingform.js); false: not now. */
  async function foldsKnown() {
    const before = JSON.stringify([f.folded, f.bunching]);
    if (!await askFolds(f)) return false;
    if (JSON.stringify([f.folded, f.bunching]) !== before) { save(); drawForm(); }
    return true;
  }

  // One section for the page's life: it stays open, and keeps its search, when the form is drawn again.
  const advanced = advancedSection({
    id: 'postflop', settings: POSTFLOP_SETTINGS, groups: GROUPS, form: () => ({ ...f, fast: studyMode() === 'fast' }),
    onChange: (k, v) => { f[k] = v; save(); if (k === 'treePreset' || k === 'algorithm') drawForm(); },
  });

  const sprEl = h('p', { class: 'small faint', role: 'status' });
  const showSpr = () => { sprEl.textContent = f.pot > 0 && f.stack > 0 ? `SPR ${fmt.num(f.stack / f.pot, 1)}` : ''; };

  function drawForm() {
    showSpr();
    clear(formBody,
      boardPicker(f, save),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Positions'),
        h('div', { class: 'grid2' },
          field('Out of position', select(POSITIONS.map((x) => [x, x]), f.oopPos, (v) => { f.oopPos = v; movePos(); }, { label: 'Out of position' })),
          field('In position', select(POSITIONS.map((x) => [x, x]), f.ipPos, (v) => { f.ipPos = v; movePos(); }, { label: 'In position' }))), playersField({ f, save, redraw: drawForm })),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, `Pot and stacks (${unitText(f)})`), amountSwitch({ f, save, redraw: drawForm, shownNow }),
        h('div', { class: 'grid2' }, field('Pot', named('pot', amountInput(f, f.pot, (v) => putStacks({ pot: v }), { needs: true, above: 0, step: 0.5, label: 'Pot' }))), field('Effective stack', named('stack', amountInput(f, f.stack, (v) => putStacks({ stack: v }), { needs: true, above: 0, step: 0.5, label: 'Effective stack' })))),
        sprEl),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Ranges'), rangeInput(f, 'oop', 'OOP', save, take('oop'), 'oop_range'), rangeInput(f, 'ip', 'IP', save, take('ip'), 'ip_range')),
      drawBunching(),
      sizesSection(),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Rake and model'),
        field('Cash game preset', select([['', 'None'], ['wa-1-3', 'Washington $1-$3'], ['wa-3-5-10', 'Washington $3-$5-$10']], f.cash, (v) => { f.cash = v; takeGame(f, cashGame(v), 'chipUnit'); save(); drawForm(); })),
        h('div', { class: 'grid2' }, field('Rake (%)', named('rake', num(f.rake, { min: 0, placeholder: cashGame(f.cash) ? String(cashGame(f.cash).rake.fraction * 100) : null, onInput: (v) => { f.rake = v ?? ''; save(); } }))), amountField(f, 'Rake cap', f.rakeCap, (v) => { f.rakeCap = v ?? ''; save(); }, { min: 0, placeholder: cashGame(f.cash)?.rake.cap })),
        payoutSection({ f, save, redraw: drawForm })),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Accuracy'),
        field('Study mode', segmented([['default', 'Default', 'Exact: the accuracy below'], ['fast', 'Fast', 'Fast, for a tournament break: about 1.5 % of the pot or 60 s, fewer sizes if needed']], studyMode(), (v) => { settings.set('studyMode', v); drawForm(); memoryCheck(); }, { label: 'Study mode', small: true })),
        field('Accuracy holds for', segmented(STOP_RULES, f.accuracyOf || stopRule(), (v) => { settings.set('accuracyOf', v); f.accuracyOf = ''; ruleTyped = v; save(); }, { label: 'Accuracy holds for', small: true })),
        h('div', { class: 'grid3' }, studyMode() === 'fast'
          ? field('% of pot', h('span', { class: 'small muted', title: 'Fast mode: the server stops at about 1.5 % of the pot or after 60 s, with fewer bet sizes when the full tree would take longer. The answer says the accuracy reached; Exact solves to the Default accuracy.' }, 'Fast: ≈1.5 %'))
          : field('% of pot', accIn = num(f.accuracy, { min: 0.01, step: 0.1, placeholder: String(defaultAccuracyPct(f.board)), title: `Blank: ${SOLVER.flopAccuracy} % on a flop, ${SOLVER.laterAccuracy} % on a turn or river`, onInput: (v) => { typeHow(f, 'accuracy', v); save(); } })),
        field('Max iterations', itersIn = num(f.maxIterations, { int: true, min: 1, step: 50, placeholder: String(defaultMaxIterations(f.board)), title: `Blank: ${SOLVER.flopIterations} on a flop, ${SOLVER.laterIterations} on a turn or river`, onInput: (v) => { typeHow(f, 'maxIterations', v); save(); } })), field('Threads', num(f.threads, { min: 0, step: 1, onInput: (v) => { f.threads = v; save(); } }), '0 = all'))),
      advanced.el);
    advanced.refresh();
  }

  const argsOf = (how) => argumentsOf(formBody, () => argsNow(how));
  function argsNow({ noBoard = false } = {}) {
    const cards = boardCards(noBoard ? 'AcKdQh' : f.board);
    const n = cards.length;
    if (n < 3 || n > 5) throw new Problem('The board needs 3 to 5 cards.', { fix: 'Pick 3 for a flop, 4 for a turn or 5 for a river.', field: 'board' });
    if (!(f.pot > 0)) throw new Problem('The pot has to be above 0.', { fix: 'Enter the pot.', field: 'pot' });
    if (!(f.stack > 0)) throw new Problem('The effective stack has to be above 0.', { fix: 'Enter what the shorter stack has left.', field: 'stack' });
    for (const [k, who] of [['oop', f.oopPos], ['ip', f.ipPos]]) if (!String(f[k] || '').trim()) throw new Problem(`The range of the ${who} is empty.`, { fix: 'Add hands to it, or paste a range.', field: `${k}_range` });
    const args = { board: cards.join(''), pot: Number(f.pot), stack: Number(f.stack), oop_range: f.oop, ip_range: f.ip, bets: betsArg(f.bets, n), cap: capOf(f.cap, APP.blankCap), accuracy: accuracyOf(), max_iterations: maxItersOf(), ...(f.accuracyOf ? { accuracy_of: f.accuracyOf } : {}), mode: studyMode(), settle: 'early' };
    // Sims solves stop at the accuracy or earlier once the street's first decisions settle under the server's floor
    // (settle "early", results/sims_settled_2026-12-20); the status says which (stopLabel: Settled / Target).
    // Fast: the server picks the accuracy (and says what it reached).
    if (args.mode === 'fast') delete args.accuracy;
    if (f.threads > 0) args.threads = Math.round(f.threads);
    Object.assign(args, foldArgs(f));
    // GTO Wizard's whole tree: its own sizes and cap (a call's win).
    if (f.treePreset) { delete args.bets; delete args.cap; }
    // Rake, bet limits and ICM or FGS (postflopform.js); every amount in the game's own chips, with its blinds (amounts.js); a report's too.
    return sayBlinds(f, sendSettings(POSTFLOP_SETTINGS, f, Object.assign(args, limitArgs(f))));
  }

  // ---------- memory: shown live, asked before a big tree ----------
  let memTimer = null;
  let memAsked = 0; // the newest question: an older one that is answered later says nothing
  let memInfo = null; // treeMemory's answer
  function memoryCheck() {
    clearTimeout(memTimer);
    memTimer = setTimeout(async () => {
      const mine = ++memAsked;
      try {
        const args = argsOf();
        stale.form(args);
        const info = await treeMemory(args);
        if (mine !== memAsked) return;
        memInfo = info;
        memEl.className = `small ${treeFits(memInfo, 0.7) ? 'muted' : 'err'}`;
        memEl.textContent = `Tree ≈ ${fmtMb(memInfo.storageMb)}${memInfo.availableMb ? `, ${fmtMb(memInfo.availableMb)} ${args.memory_mb ? 'allowed' : 'free on this machine'}` : ''}`;
      } catch { if (mine === memAsked) { memInfo = null; memEl.textContent = ''; } }
    }, 500);
  }

  /** postflop_solve estimate_only (where the server has it): builds the tree and times a few iterations. */
  async function estimateTime() {
    let args;
    try { args = argsOf(); } catch (e) { formError(e); return; }
    if (memInfo && !treeFits(memInfo, 0.85)) { showProblem(formErr, new Problem('This tree does not fit in the free memory, so its time cannot be measured.', { fix: 'Use fewer bet sizes, a lower cap or narrower ranges.', field: 'bets' }), formBody); return; }
    estEl.hidden = false;
    estEl.textContent = 'Building the tree and timing a few iterations…';
    estBtn.disabled = true;
    try {
      const r = await runJob('postflop_solve', { ...args, estimate_only: true }).promise;
      const e = r.estimate || {};
      const range = Array.isArray(e.est_seconds_range) ? ` (${fmt.time(e.est_seconds_range[0])}–${fmt.time(e.est_seconds_range[1])})` : '';
      estEl.textContent = `About ${fmt.time(e.est_seconds)}${range} for ~${fmt.num(e.est_iterations, 0)} iterations on ${e.threads || 'all'} threads, ${fmtMb((e.memory_bytes || 0) / 1e6)}${e.fits_in_memory === false ? ', does NOT fit in memory' : ''}`;
    } catch (err) {
      estEl.hidden = true;
      showProblem(formErr, err, formBody);
    } finally { estBtn.disabled = false; }
  }

  // ---------- solving ----------
  let job = null;
  let handle = null;
  let path = 'r:0';
  let node = null;
  let solveInfo = null; // the solve's result (game values, exploitability)
  let lockCompare = null;
  let lockSays = null; // what the last nodelock warned of: { handle, path, texts }; shown while it is on
  // Grid views beside the solved strategy (exploit.js): best response, WHY.
  let view = store.get('postflop.view', 'solved');
  const viewCache = new Map();
  const slow = slowQuestions();
  let solveTick = 0; // bumped by every solve and lock edit: cached views are stale after it
  let whyPin = null;
  let whyPreview = null;
  let whyTarget = null;
  let trustState = { level: 1, points: [], on: false, hero: null };
  const lockOpts = store.get('postflop.lockOpts', { solve: true, freeze: false, fit: 'ev' });
  // The exploit ladder (ladder.js): the record shown, the spot it ran on ({ handle, path }), the column picked, the reply
  // shown, the spot's saved ladders, and the step trees opened (column key -> handle).
  let ladder = { record: null, base: null, picked: 'theory', reply: 0, saved: [], savedIndex: null, steps: new Map(), loadedFor: null };
  let ladderSetup = store.get('postflop.ladderSetup', { leak: 'overfold', steps: '+5 +10 +20', earlier: true });

  let closing = null; // the spot before is being closed, for the next solve
  let watched = null; // the `job` that is the solve itself: the page that is opened next follows it
  let left = false; // another page is shown: a solve goes on, and is followed by the page that is opened next
  async function startSolve() {
    if (job || closing) return;
    clearProblem(formErr, formBody);
    let args;
    try { args = argsOf(); asksAnte(f); } catch (error) { formError(error); return; }
    if (!await foldsKnown() || job || closing || left) return;
    // The positions may have changed with the answer: a seat the payout model's table does not have is said here.
    try { args = argsOf(); } catch (error) { formError(error); return; }
    // Ask before a big tree.
    try {
      memInfo = await treeMemory(args);
      const big = memInfo.mb > 1000 || (memInfo.availableMb && memInfo.mb > memInfo.availableMb * 0.5);
      if (big) {
        const fits = treeFits(memInfo, 0.85);
        const ok = await dialog({
          title: fits ? 'This is a big tree' : 'This tree does not fit in memory',
          body: [h('dl', { class: 'kv' },
            h('dt', null, 'Tree'), h('dd', null, fmtMb(memInfo.mb)),
            memInfo.storage !== 'f32' ? [h('dt', null, 'Storage'), h('dd', null, `${memInfo.storage}, ${fmtMb(memInfo.storageMb)}`)] : null,
            h('dt', null, 'Free memory'), h('dd', null, memInfo.availableMb ? fmtMb(memInfo.availableMb) : 'unknown'),
            h('dt', null, 'Threads'), h('dd', null, args.threads ? String(args.threads) : 'all cores')),
          h('p', { class: 'small muted' }, fits ? 'The time is estimated once the first iterations are done and shown with the progress.' : 'Running it would make the machine swap. Use fewer bet sizes, a lower cap, or narrower ranges.')],
          buttons: [['Cancel', null], [fits ? 'Solve anyway' : 'Solve anyway (swap)', true, fits ? 'primary' : 'danger']],
        });
        if (!ok) return;
      }
    } catch { /* the solve itself says what is wrong */ }
    if (job || closing || left) return;
    const nodelocks = handle ? await locks.keep(solveInfo?.board).catch(() => null) : null;
    if (job || closing || left) return;
    closing = letGo();
    handle = null;
    node = null;
    path = 'r:0';
    lockCompare = null;
    solveTick++;
    trustState = { level: 1, points: [], on: false, hero: null };
    locks.reset();
    ladderReset();
    const started = Date.now();
    const goingOn = again(); // (What a second solve for the nodelocks goes by: the form of now, not of when this one ends.)
    setBusy(true);
    showIn(f, args);
    pb.set(null, 'Building the tree…');
    store.set('postflop.form', f);
    const taken = asking('postflop.form');
    stale.solved(args);
    // Its memory first: the server chooses the storage, or refuses, by what is free when the solve starts. (At most 2 s: a sleeping window can
    // keep the list of who shows what.)
    await Promise.race([closing, new Promise((resolve) => { setTimeout(resolve, 2000); })]);
    closing = null;
    job = runJob('postflop_solve', args, (report) => progress(report, started));
    job.taken.then(taken);
    job.id.then((id) => store.set('postflop.job', { id, own: true, nodelocks }));
    watched = job;
    if (left) job.leave();
    await solveDone(args, started, nodelocks, goingOn);
  }

  /** A solve the server has already, begun by this page before a reload or by another tab: the form, the progress and Stop of it, and then its answer. */
  async function followSolve({ id, own = false, asked = null, nodelocks = null }) {
    try {
      const { operation, arguments: args } = await jobs.asked(id);
      // (A server that was restarted counts its jobs anew: another one may have the number.)
      if (operation !== 'postflop_solve') throw new Error('another job');
      if (job || left) return true;
      // (`own`: the form of this tab is the one it began from. Else it is another tab's spot.)
      if (!own) {
        const { fields, note } = solveSpotFields(args, 1, f.amounts);
        f = spotForm(f, fields);
        store.set('postflop.form', f);
        wasAsked('postflop.form');
        drawForm();
        if (note) toast(`The form was set up in ${note}.`);
        else asked = formNow(); // (the same question, in the form's words)
      } else drawForm();
      asked ??= args;
      store.set('postflop.job', { id, own: true, asked, nodelocks });
      stale.solved(asked, formNow());
      const { started } = (await jobs.list()).find((listed) => listed.kind === 'job' && listed.id === id) ?? {};
      if (left) return true;
      showSetup();
      setBusy(true);
      showIn(f, args);
      pb.set(null, 'Solving…');
      job = watched = watchJob('postflop_solve', id, (report) => progress(report, started ?? Date.now()));
      solveDone(asked, started ?? Date.now(), nodelocks, againArgs(f, accuracyOf(), maxItersOf(), ruleTyped));
      return true;
    } catch (error) { if (left) return true; showProblem(formErr, error, formBody); if (!isOffline(error)) store.set('postflop.job', null); return false; }
  }

  /** Waits for the solve `job` and shows it. `nodelocks`: those of the spot before, to put back; `goingOn`: what a second solve for them goes by. */
  async function solveDone(args, started, nodelocks, goingOn) {
    let goes_on = false; // the server does not answer; it may still solve
    try {
      const result = await job.promise;
      if (left) return;
      handle = result.handle;
      solveInfo = result;
      store.set('postflop.handle', handle);
      holders.hold(`spot:${handle}`);
      store.set('postflop.solvedArgs', args);
      store.set('postflop.solvedSpot', { oop: args.seats?.oop ?? f.oopPos, ip: args.seats?.ip ?? f.ipPos, big_blind: args.big_blind, model: args.equity ? 'icm' : 'chip', pot: args.pot, stack: args.stack, board: args.board });
      stale.solved(args, formNow());
      locks.refresh();
      treeFile = null;
      treeAuto = null;
      autosaveTree();
      showAccuracy(result, args);
      // A range that says something twice, or a weight above 1, is solved as the warning says: told, with whose range it is. (A
      // piece that cannot be read is refused before.)
      if (result.range_warnings?.length) {
        const isIp = result.range_warnings[0].range === args.ip_range;
        const warning = new Problem(`${isIp ? 'IP' : 'OOP'}'s range: ${result.range_warnings[0].warning}.`, { fix: 'If that is not what you meant, change the range and solve again.', field: isIp ? 'ip_range' : 'oop_range', details: result.range_warnings.map((w) => `${w.range}: ${w.warning}`).join('\n') });
        showProblem(formErr, warning, formBody);
        toast(warning, 'error');
      }
      const kept = nodelocks ? await nodelockAgain(nodelocks, goingOn, started, !result.run?.cancelled) : '';
      toast(kept || stopText(result) || (result.accuracy?.text ? `Solved: ${result.accuracy.text}` : `Solved: ${fmt.share(result.exploitability_pct)} of the pot exploitable on average${weakerBeside(result)}`));
      await go('r:0');
      if (simOn) { showSims('r:0'); sayInPassing(solveSays({ ...result, range_warnings: null })); }
    } catch (error) {
      showProblem(formErr, error, formBody);
      goes_on = isOffline(error);
      if (!goes_on) notSolved('postflop.form');
      if (!handle) stale.clear();
    } finally {
      if (!left) {
        if (!goes_on) store.set('postflop.job', null);
        job = null;
        setBusy(false);
      }
    }
  }

  /** The nodelocks of the spot solved before, in this one: put back, and solved with. Resolves to what to say of it. `kept`: exploit.js keep; `goingOn`: the accuracy and limits of the
   *  solve it belongs to. */
  async function nodelockAgain(kept, goingOn, started, solve) {
    const back = await locks.putBack(kept, solveInfo?.board);
    // (Stopped: they are in the tree, and the next Re-solve goes on with them.)
    const stopped = 'Stopped. Your nodelocks are set, and the answer is not solved with them to the end: Re-solve goes on.';
    if (back.put && !solve) { await locks.refresh(); return stopped; }
    if (back.put) {
      pb.set(null, 'Solving again with the nodelocks…');
      job = runJob('postflop_resolve', { handle, ...goingOn }, (p) => progress(p, started));
      const r = await job.promise;
      await solvedAgain(r);
      locks.solved();
      await locks.refresh();
      if (r.run?.cancelled) return stopped;
    }
    return back.text;
  }

  /** What the page knows of the open spot's solve beside its nodes, kept for the page opened again: without its numbers by hand
   *  and by check. */
  function keepSolve() {
    if (!handle || !solveInfo) return;
    const { root: _r, tree: _t, results: _n, ...info } = solveInfo;
    if (info.run) {
      const { checks: _c, check_times: _ct, ...said } = info.run;
      info.run = said.settle ? { ...said, settle: { ...said.settle, history: undefined } } : said;
    }
    store.set('postflop.solvedInfo', { handle, info, unit: viewed() });
  }
  /** What was kept of this handle's solve ({}: nothing), null when `n` (its first decision now) is another spot. */
  function keptSolve(n) {
    const was = store.get('postflop.solvedInfo', null);
    const sp = store.get('postflop.solvedSpot', null) || {};
    const flat = (b) => String(b || '').replace(/\s+/g, '').toLowerCase();
    const same = (!sp.board || flat(sp.board) === flat(n.board)) && (sp.pot == null || Math.abs(sp.pot / viewNow().per - n.pot) < 0.011 * Math.max(1, n.pot));
    return same ? (was?.handle === handle && reUnit(was.info, was.unit)) || {} : null;
  }

  /** The accuracy line under the Solve button: what the answer reached, and Exact after a Fast answer. */
  function showAccuracy(r, args) {
    keepSolve();
    const a = r?.accuracy;
    if (!a) { accEl.hidden = true; return; }
    const tag = r.mode === 'fast' ? 'Fast' : 'Default';
    const from = a.default_from_cache ? ' (exact, from the fast pack / cache)' : r.cached ? ' (from the cache)' : '';
    clear(accEl, h('span', { class: `acc-tag acc-${r.mode}` }, tag), ' ', h('span', null, `${a.text}${from}`), stopBadge(r), bunchingBadge(r), unstableBadge(r), unsettledBadge(r), averagingBadge(r), deviceBadge(r), usedSettings(r, args),
      a.exact_available ? button('Exact', () => exactSolve(args), { kind: 'sm', title: 'Solve this spot to the Default accuracy; when Fast kept the full tree, its solve is continued' }) : null,
      // (The device and the bunching have badges, the ranges their own message.)
      saidLines(solveSays({ ...r, range_warnings: null })));
    accEl.hidden = false;
  }

  /** The spot shown before is closed, but not while another window shows it. */
  function letGo() {
    return handle ? letThingGo(`spot:${handle}`).catch(() => {}) : Promise.resolve();
  }

  /** The open spot was solved again (nodelocks, a bonus, trust the read, a player model): what the page says of the solve is the new
   *  one's. `r`: that answer, also of a solve with nothing left to solve (a model that fixes every decision: 0 iterations). Not for an edit
   *  without a solve: that changes nothing here (the node says "Not re-solved"). */
  async function solvedAgain(r) {
    solveTick++;
    if (!handle || !solveInfo) return;
    // (A sweep of trust levels says nothing of its last solve: how that one stopped is not known, only what it reached.)
    const n = await run('postflop_node', { handle, line: 'r:0' }).catch(() => null);
    if (!n?.results) return;
    const { accuracy: _a, accuracy_warning: _w, settle_warning: _s, last_iterate_note: _l, cached: _c, ...kept } = solvedOverFile(solveInfo);
    // What the new run does not say (its size, the folds counted) is the spot's, as before.
    const said = Object.fromEntries(Object.entries(r?.run || {}).filter(([, v]) => v != null));
    const { accuracy_warning: _rw, settle_warning: _rs, last_iterate_note: _rl, stopped_by: _rb, settle: _rt, converged: _rc, iterations: _ri, total_iterations: _rn, ...before } = solveInfo.run || {};
    solveInfo = { ...kept, ...n.results, run: { ...before, ...said }, accuracy: { text: `accurate to ${fmt.share(n.results.exploitability_pct)} of the pot on average${weakerBeside(n.results)}` }, ...(solveInfo.mode ? { mode: 'default' } : {}) };
    showAccuracy(solveInfo, solveInfo.spot || store.get('postflop.solvedArgs', null));
  }

  /** A turn or river of the open spot was solved on by itself (fromhere.js): its views are stale, its run is the one it had. */
  function solvedFromHere(answer) {
    if (answer.ending !== 'put_in') return;
    solveTick++;
    if (sims) sims.solveTick = solveTick; // (that screen reads itself again)
    markTree(true);
    solvedAgain({ run: solveInfo?.run });
  }

  /** How the solve stopped: Settled (the early stop) or Target; the numbers in the tooltip (simsmodel.js stopLabel). */
  function stopBadge(r) {
    const s = stopLabel(r);
    return s ? h('span', { class: `pill${s.kind === 'settled' ? ' accent' : s.kind === 'moving' ? ' warn' : ''}`, title: s.tip }, s.label) : null;
  }

  /** The bunching the solve used, or none and why (run.bunching; postflopform.js bunchingLabel). */
  function bunchingBadge(r) {
    const b = bunchingLabel(r);
    return b ? [h('span', { class: `pill${b.warning ? ' warn' : ''}`, title: b.tip }, b.label), b.warning ? h('p', { class: 'small warn-text pf-narrow', role: 'status' }, `${b.warning[0].toUpperCase()}${b.warning.slice(1)}.`) : null] : null;
  }

  /** "Unstable" on a solve the spike guard flagged (accuracy_warning: the last iterate still spiking when its grace
   *  ran out); the numbers in the tooltip. */
  function unstableBadge(r) {
    const w = r?.accuracy_warning || r?.run?.accuracy_warning;
    if (!w) return null;
    const tip = `Final ${fmt.num(w.exploitability_pct, 2)}%\nBest ${fmt.num(w.best_exploitability_pct, 2)}% (it ${fmt.num(w.best_iteration, 0)})\nGrace +${fmt.num(w.grace_iterations, 0)} it, ${fmt.num(w.grace_seconds, 1)} s`;
    return h('span', { class: 'pill warn', title: tip }, 'Unstable');
  }

  /** "Unsettled" on a solve the settled-root check flagged (settle_warning: its first decisions still moving when a
   *  limit stopped it); the numbers in the tooltip. */
  function unsettledBadge(r) {
    const w = r?.settle_warning || r?.run?.settle_warning;
    if (!w) return null;
    const tip = `Moved ${w.movement_pp == null ? '–' : fmt.num(w.movement_pp, 1)} pts\nBand ${fmt.num(w.band_pp, 1)} pts\n${fmt.num(w.iterations, 0)} it`;
    return h('span', { class: 'pill warn', title: tip }, 'Unsettled');
  }

  /** Where the solve ran (run.device): GPU, CPU+GPU, or the CPU with why when a GPU is there (device_warning: not
   *  usable, with the fix; being measured; not measured; measured slower). Nothing on a machine without a GPU. */
  function deviceBadge(r) {
    const d = deviceLabel(r?.run);
    return d ? h('span', { class: d.kind ? `pill ${d.kind}` : 'pill', title: d.tip }, d.text) : null;
  }

  /** The averaging the solve used, where the run names it (a choice, or Automatic on a flop or a turn). */
  function averagingBadge(r) {
    const used = averagingLabel(r?.run);
    return used ? h('span', { class: 'pill', title: `Averaging: iteration t counts ${used} in the average strategy` }, used) : null;
  }

  /** Exact after a Fast answer: the same spot in Default mode on the same handle (continued by the server where it can). */
  async function exactSolve(fastArgs) {
    if (job || !handle) return;
    const args = { ...fastArgs, mode: 'default', accuracy: accuracyOf(), handle };
    const started = Date.now();
    startPct = null;
    setBusy(true);
    pb.set(null, 'Solving to the Default accuracy…');
    job = solveJob('postflop_solve', () => args, (p) => progress(p, started));
    try {
      const r = await job.promise;
      handle = r.handle;
      solveInfo = r;
      solveTick++;
      autosaveTree();
      showAccuracy(r, args);
      toast(stopText(r) || (r.run?.continued_from != null ? `Exact (continued the Fast solve): ${r.accuracy?.text || ''}` : `Exact: ${r.accuracy?.text || ''}`));
      await go(path);
    } catch (e) {
      showProblem(formErr, e, formBody);
    } finally {
      job = null;
      setBusy(false);
    }
  }

  /** Fast packs: the server's packs, how many spots are ready; run one (a job), or open one of its spots. */
  async function openPacks() {
    let list;
    try { list = (await run('fast_pack', { action: 'list' })).packs || []; } catch (e) { toast(e, 'error'); return; }
    const body = h('div', { class: 'packs' });
    const draw = async (name) => {
      const p = await run('fast_pack', { action: 'show', pack: name });
      const rows = (p.list || []).map((sp) => h('tr', null,
        h('td', null, sp.ready ? h('span', { class: 'acc-tag acc-default', title: 'Solved exactly: answers at once' }, 'ready') : h('span', { class: 'small muted' }, '—')),
        h('td', null, sp.label),
        h('td', null, sp.operation === 'postflop_solve' ? button('Open', () => { closeDialog(); openPackSpot(sp.args); }, { kind: 'ghost sm', title: 'Fill the spot form with this spot and solve it (instant when ready)' }) : h('span', { class: 'small muted', title: 'A preflop spot: solve it on the Preflop page' }, 'preflop'))));
      clear(body,
        h('p', { class: 'small' }, p.description || ''),
        h('p', { class: 'small muted' }, `${p.ready} of ${p.spots} spots ready, ${fmtMb((p.disk_bytes || 0) / 1e6)} in the solve cache, ${p.ante || ''}`),
        h('div', { class: 'row' },
          button('Run pack (overnight)', () => { closeDialog(); runPack(name); }, { kind: 'primary sm', title: 'Solve every spot not ready yet, exactly, into the solve cache (a job: progress, Stop)' }),
          button('Clear', async () => { await run('fast_pack', { action: 'clear', pack: name }); draw(name); }, { kind: 'ghost sm', title: 'Remove this pack\'s answers from the solve cache' })),
        h('table', { class: 'tbl' }, h('tbody', null, rows)));
    };
    const closeDialog = () => body.closest('dialog')?.querySelector('header .icon-only')?.click();
    const pick = list.length ? list[0].name : null;
    if (!pick) { toast('No fast packs on this server'); return; }
    draw(pick).catch((e) => clear(body, problemEl(e)));
    await dialog({ title: 'Fast packs', body: [h('p', { class: 'small muted' }, 'Spots solved ahead of time in Default mode (exact). During a break, the same spot answers at once, in Fast mode too. Answers are solved again after theta is updated.'),
      list.length > 1 ? segmented(list.map((p) => [p.name, p.name, p.title]), pick, (v) => draw(v), { label: 'Pack', small: true }) : null, body], width: 720, buttons: [['Close', null]] });
  }

  async function runPack(name) {
    if (job) return;
    const started = Date.now();
    setBusy(true);
    pb.set(null, `Fast pack ${name}…`);
    job = runJob('fast_pack', { action: 'run', pack: name }, (p) => { pb.set(p.fraction ?? null, `${p.status || ''}, ${fmt.time((Date.now() - started) / 1000)}`); });
    try {
      const r = await job.promise;
      toast(`${name}: ${r.ready} of ${r.spots} spots ready${r.failed?.length ? `, ${r.failed.length} failed` : ''}${r.cancelled ? ' (stopped)' : ''}`);
    } catch (e) { toast(e, 'error'); } finally { job = null; setBusy(false); }
  }

  /** A pack spot into the form (pot, stack, ranges, sizes, board) and solved: the cache answers a ready spot. */
  function openPackSpot(a) {
    // The pack's question exactly: nothing of the form's last spot stays (postflopform.js).
    startOver(formBody);
    f = spotForm(f, { ...solveSpotFields(a, 1, f.amounts).fields, ...(a.accuracy ? { accuracy: a.accuracy } : {}) });
    store.set('postflop.form', f);
    drawForm();
    startSolve();
  }

  function progress(report, started) {
    if (left) return;
    const elapsed_s = (Date.now() - started) / 1000;
    const estimate = report.estimate;
    let standing = report.status || '';
    if (report.exploitability_pct != null) standing = `${fmt.share(report.exploitability_pct)} exploitable on average${weakerBeside(report)}, ${fmt.num(report.iterations, 0)} it`;
    if (report.spike_guard) standing += `, spike guard to ${fmt.num(report.spike_guard.max_iterations, 0)} it`;
    standing += `, ${fmt.time(elapsed_s)}`;
    if (estimate?.est_seconds) standing += ` of ~${fmt.time(estimate.est_seconds)}`;
    if (estimate?.memory_bytes) standing += `, ${fmtMb(estimate.memory_bytes / 1e6)}`;
    // Progress toward the accuracy target (log scale), else iterations.
    let share_done = report.fraction ?? null;
    startPct ??= heldPct(report, report.accuracy_of);
    const share_of_way = wayGone(report, startPct);
    if (share_of_way != null) share_done = Math.max(share_done || 0, share_of_way);
    pb.set(share_done, standing);
    const mini = progressBar();
    mini.set(share_done, '');
    setStatus(h('span', { class: 'small muted' }, `Postflop ${fmt.time(elapsed_s)}`), mini.el);
  }
  let startPct = null;

  function setBusy(on) {
    if (left) return; // (The top bar is another page's.)
    solveBtn.disabled = on;
    stopBtn.hidden = !on;
    pb.el.hidden = !on;
    if (!on) { setStatus(); startPct = null; }
    desktop.refreshMenu();
  }

  // ---------- browsing ----------
  const lineEl = h('nav', { class: 'line', 'aria-label': 'Line' });
  const nodeHead = h('div', { class: 'node-info' });
  const actsEl = h('div', { class: 'acts', role: 'toolbar', 'aria-label': 'Actions' });
  const rv = createRangeViewer({ title: '', onUnit: () => draw() });
  const study = createStudy({ onFilter: () => draw(), nameOf: (who) => nameOf(who) });
  const pair = sideBySide(rv);
  let studied = null;
  /** Reads the study of the node on screen, once for each solve of it. */
  function studyNode(deco) {
    const key = `${handle}|${path}|${solveTick}`;
    if (studied === key) return;
    studied = key;
    study.load(handle, path, deco).then(() => { if (deco.length && studied === key) study.setNode(node); });
  }
  const centerBody = h('div', { class: 'center-body' });
  const locks = createLocks({ handle: () => handle, go: (p) => goLine(p), resolve: () => resolveAgain(), onChange: () => { solveTick++; markTree(true); go(path); }, onBest: () => setView('best'), onModel: () => toggleTrustDrop(), nameOf: (who) => nameOf(who) });
  // Trust the read drops down over the grid from the model's chip (GTOpen's Play as model); the chip, × or Esc close it.
  const trustDrop = h('div', { class: 'trust-drop', hidden: true });
  function toggleTrustDrop(open = trustDrop.hidden) {
    trustDrop.hidden = !open;
    if (!open) return;
    clear(trustDrop, h('div', { class: 'row', style: { justifyContent: 'flex-end' } }, h('button', { type: 'button', class: 'btn ghost sm', 'aria-label': 'Close trust the read', onclick: () => toggleTrustDrop(false) }, '×')),
      trustPanel({ ...trustState, unit: unitOf() }, (lv) => runTrust(lv)));
    trustDrop.querySelector('input[type=range]')?.focus();
  }
  const center = h('section', { class: 'center', 'aria-label': 'Strategy' }, lineEl, locks.el, trustDrop, centerBody);
  const sideBody = h('div', { class: 'pane-body' });
  const side = h('aside', { class: 'pane pane-r', 'aria-label': 'Details' }, h('div', { class: 'pane-head' }, h('h2', null, 'Hand'), h('span', { class: 'small faint' }, 'hover the grid')), sideBody);
  const el = h('div', { class: 'study' }, spotPane, center, side);
  const history = []; // [{ path, node }] from the root to the current node

  // ---------- the Sims screen (simspost.js): the solved spot on one screen; Change / Edit come back here ----------
  const simHost = h('div', { class: 'sm-host', hidden: true });
  // A report without a solved spot (a report file, or a report run from the setup): the report page on its own.
  const rpHost = h('div', { class: 'sm-host sr-host', hidden: true });
  const page = h('div', { class: 'pf-page' }, el, simHost, rpHost);
  let sims = null;
  let reports = null;
  let simsHandle = null;
  let simOn = store.get('postflop.simView', true);
  function simSpot() {
    const sp = store.get('postflop.solvedSpot', null) || {};
    const pos = { oop: sp.oop || 'OOP', ip: sp.ip || 'IP' };
    const info = {
      // (In the unit on screen; a question's own are chips.)
      pot: Number(solveInfo?.spot?.pot ?? sp.pot ?? f.pot) / viewNow().per,
      stack: Number(solveInfo?.spot?.stack ?? sp.stack ?? f.stack) / viewNow().per,
      board: solveInfo?.board || sp.board || f.board,
      name: treeFile ? treeFile.split(/[\\/]/).pop() : '',
    };
    return { pos, info, model: sp.model === 'icm' ? 'icm' : 'chip' };
  }
  function showSims(p = 'r:0') {
    if (!handle) { toast('Solve the spot first, or open a saved one.'); return; }
    if (!sims || simsHandle !== handle || sims.solveTick !== solveTick) {
      sims?.dispose();
      const { pos, info, model } = simSpot();
      reports?.dispose();
      // The street card's chance node (TURN, RIVER), or a path given (Runout hotness's Full report).
      const at = (c) => c?.path || (c?.index != null ? sims.line[c.index]?.path : null);
      sims = postflopSims({
        handle, info, pos, model,
        edit: () => showSetup(),
        noLock: () => noLock(),
        quiz: (raw, at) => openQuiz(raw, at, () => sims?.node?.path === at),
        noSolveOn: () => (job ? 'Another solve is running.' : strategiesAlone() ? 'Opened to study: this file has the strategies only. Solve it again from the start first.' : ''),
        onSolvedOn: solvedFromHere,
        solveOn: async (todo) => {
          const going = resolveAgain(todo.accuracy);
          sims?.refresh();
          await going;
          showSims(sims?.node?.path || 'r:0');
        },
        solving: () => (job ? () => job?.cancel() : null),
        save: saveTree,
        lock: async (q) => { showSetup(); await go(q); if (node?.type === 'decision' && path === q) openPanel(decoOf(node)); },
        flopReport: (n) => reports.flop(null, null, n?.actorKey === 'ip' ? 'reply' : 'first'),
        turnReport: (c) => { const q = at(c); if (q) reports.turn(q); },
        riverReport: (c) => { const q = at(c); if (q) reports.river(q); },
        stop: () => stopLabel(solveInfo),
        bunching: () => bunchingLabel(solveInfo),
        used: () => showUsed(solveInfo, solveInfo?.spot || store.get('postflop.solvedArgs', null)),
      });
      reports = reportsFor(sims, { pos, info, model });
      sims.below = () => playedModelNote(asModel);
      sims.solveTick = solveTick;
      simsHandle = handle;
      clear(simHost, sims.el);
    }
    simOn = true;
    store.set('postflop.simView', true);
    el.hidden = true;
    simHost.hidden = false;
    sims.open(p).catch((e) => toast(e, 'error'));
    store.set('postflop.simPath', p);
  }
  /** The Sims reports on a screen (sims) or on their own page (rpHost). */
  function reportsFor(screen, { pos, info, model }) {
    const r = createReports({
      screen, host: screen ? null : rpHost, handle: () => (screen ? handle : null), pos, info, model,
      solveInfo: () => solveInfo,
      spot: () => reportSpot(),
      pickFlop: (flop) => { f.board = flop; save(); drawForm(); showSetup(); toast(`Board ${flop}: solve it for the full tree`); },
      settings: () => flopReport(true),
      onChange: (st) => noteReports(st),
      onClose: screen ? null : () => showSetup(),
    });
    if (lastReport) r.seed(lastReport);
    return r;
  }
  function showSetup() {
    rpHost.hidden = true;
    simOn = false;
    store.set('postflop.simView', false);
    if (sims?.node) store.set('postflop.simPath', sims.node.path);
    simHost.hidden = true;
    el.hidden = false;
    setCrumbs(['Postflop', '#/postflop'], ['Setup']);
  }

  function emptyState(msg) {
    clear(lineEl, h('span', { class: 'muted' }, 'No solve yet'));
    clear(centerBody, h('div', { class: 'empty' },
      h('h2', null, msg || 'Build a spot, then solve it'),
      h('ol', null,
        h('li', null, 'Pick the board, the pot and the stack. Ranges: edit, paste (HRC, Pio, GTO Wizard) or take them from a preflop solve.'),
        h('li', null, 'Choose a bet-size preset. The tree\'s memory is shown under the form; one size per street keeps it small.'),
        h('li', null, 'Solve. Then click actions to walk the tree; at a turn or river, pick the card.'))));
    clear(sideBody, h('p', { class: 'muted small' }, 'The hand you hover, every combo, both ranges and node locks show here after a solve.'));
  }

  async function go(p) {
    if (!handle) return;
    try {
      const n = enrichNode(await slow.before(() => run('postflop_node', { handle, line: p, hands: true })));
      node = n;
      path = p;
      setCrumbs(['Postflop', '#/postflop'], [String(solveInfo?.board || n.board || 'Spot').replace(/\s+/g, '')]);
      // keep the history as the line from the root
      const i = history.findIndex((x) => x.path === p);
      if (i >= 0) history.length = i + 1;
      else if (p === 'r:0') history.splice(0, history.length, { path: p, node: n });
      else history.push({ path: p, node: n });
      draw();
    } catch (e) {
      if (e.code === 'gone') { handle = null; locks.reset(); emptyState(`${e.plain} ${e.fix}`); return; }
      toast(e, 'error');
    }
  }

  function decoOf(n) {
    return decorate((n.actions || []).map((a) => ({ ...a, kind: a.allin ? 'allin' : a.action, size: a.amount ?? 0, label: a.label })));
  }

  function draw() {
    // line: board, then each step
    clear(lineEl);
    lineEl.append(h('button', { type: 'button', class: 'ln-step', title: 'Back to the root (Home)', onclick: () => go('r:0') }, h('span', { class: 'ln-board' }, boardEls(solveInfo?.board || history[0]?.node.board || ''))));
    history.forEach((st, i) => {
      const next = history[i + 1];
      if (!next) {
        lineEl.append(h('span', { class: 'ln-sep' }, '›'));
        const label = st.node.type === 'decision' ? [h('b', null, nameOf(st.node.player)), h('span', { class: 'faint' }, 'to act')] : st.node.type === 'chance' ? [h('span', { class: 'faint' }, 'next card')] : [h('span', { class: 'faint' }, 'end of hand')];
        lineEl.append(h('span', { class: 'ln-step current', 'aria-current': 'step' }, label, st.node.locked ? icon(ICONS.lock, 12) : null));
        return;
      }
      const tok = next.path.slice(st.path.length + 1);
      lineEl.append(h('span', { class: 'ln-sep' }, '›'));
      if (st.node.type === 'chance') {
        lineEl.append(h('button', { type: 'button', class: 'ln-step', onclick: () => go(st.path), title: 'Pick another card' }, cardEl(tok, true)));
      } else {
        const a = decoOf(st.node).find((x) => x.token === tok);
        lineEl.append(h('button', { type: 'button', class: 'ln-step', onclick: () => go(st.path), title: `Back to ${nameOf(st.node.player)}'s decision` },
          h('b', null, nameOf(st.node.player)), h('span', { class: 'ln-act' }, h('span', { class: 'sw', style: { background: a?.color } }), a?.label || tok), st.node.locked ? icon(ICONS.lock, 12) : null));
        // Branch: take another action at this past decision (the line from there on is dropped).
        const others = decoOf(st.node).filter((x) => x.token !== tok);
        if (others.length) {
          const sel = h('select', { class: 'ln-branch', 'aria-label': `Another action for ${nameOf(st.node.player)} here`, title: 'Take another action here' },
            h('option', { value: '' }, '▾'), others.map((x) => h('option', { value: x.token }, x.label)));
          sel.addEventListener('change', () => { if (!sel.value) return; history.length = i + 1; go(`${st.path}:${sel.value}`); });
          lineEl.append(sel);
        }
      }
    });

    if (node.type === 'chance') return drawChance();
    if (node.type === 'end') {
      clear(centerBody, h('div', { class: 'empty' }, h('h2', null, 'The hand ends here'), h('p', null, node.what || ''), button('Back', back, { ico: 'back' })));
      drawSide(null);
      return;
    }
    const deco = decoOf(node);
    clear(nodeHead,
      h('span', null, h('b', null, nameOf(node.player)), ' to act'),
      h('span', null, 'Pot ', h('b', null, `${fmt.bb(node.pot)} ${amountUnit()}`)),
      node.to_call > 0 ? h('span', null, 'To call ', h('b', null, `${fmt.bb(node.to_call)} ${amountUnit()}`)) : null,
      h('span', null, 'Board ', h('span', { class: 'ln-board' }, boardEls(node.board))),
      node.locked ? h('span', { class: 'pill lock' }, 'nodelocked') : null,
      // Nodelocks changed and no solve since (undo, lock only, incentives): the mixes shown are from before.
      node.stale ? h('span', { class: 'pill warn', title: node.stale }, 'Not re-solved') : null,
      // Opened in a smaller storage than it was solved in.
      solveInfo?.storage_note ? h('span', { class: 'pill warn', title: solveInfo.storage_note }, 'Rounded') : null);
    clear(actsEl, deco.map((a, i) => {
      const b = h('button', { type: 'button', class: 'act-btn', title: `${a.label} (${i + 1})` },
        h('span', { class: 'ab-c', style: { background: a.color } }),
        h('span', { class: 'ab-t' }, h('span', { class: 'ab-l' }, a.label), h('span', { class: 'ab-f' }, kv(fmt.pct1(a.frequency), a.ev != null ? ['EV', fmt.num(a.ev, 2)] : null))),
        i < 9 ? h('kbd', null, String(i + 1)) : null);
      b.addEventListener('click', () => go(`${path}:${a.token}`));
      return b;
    }));
    const cells = study.filter ? filteredCells((node.hands || []).filter((x) => study.matches(x.hand)), node.actions.length) : new Array(169).fill(null);
    if (!study.filter) {
      for (const [name, c] of Object.entries(node.grid || {})) {
        const k = CLASS_INDEX.get(name);
        if (k == null) continue;
        cells[k] = { w: c.combos / combosIn(k), s: c.strategy, ev: c.ev, eq: c.equity, eqr: c.eqr, chip: c.chip_ev, aev: c.action_ev };
      }
    }
    const combos = new Map();
    for (const x of node.hands || []) {
      if (!study.matches(x.hand)) continue;
      const k = classOfHand(x.hand);
      const name = CLASS_NAMES[k];
      if (!combos.has(name)) combos.set(name, []);
      combos.get(name).push({ hand: canonCombo(x.hand), w: x.weight, s: x.strategy, ev: x.ev, eq: x.equity, eqr: x.eqr, chip: x.chip_ev, aev: x.action_ev });
    }
    rv.setTitle(`${nameOf(node.player)} strategy${study.filter ? `, ${study.filter.label}` : ''}`);
    // Under a study filter the legend gives the filtered combos' frequencies, not the node's.
    rv.set({ actions: study.filter ? deco.map((a) => ({ ...a, frequency: undefined, ev: undefined })) : deco, cells, combos, unit: node.ev_units === 'payout' ? '$' : amountUnit(), evUnits: evUnitsOf(), ...eqrExtras() });
    const viewSeg = segmented([['solved', 'Solved', 'The solved strategy'], ['best', 'Best response', 'Each hand\'s best reply to the other player as he plays now, locks included, without solving again (B)'], ['why', 'Insights', 'Insights: why hands bet, the gain over the check split into value, bluff, denial and draw (W)'], ['ladder', 'Ladder', 'Exploit ladder: a leak locked in steps, each solved again (X)']], view, (v) => setView(v), { label: 'Grid view', small: true });
    actsEl.append(viewSeg, button('Quiz', () => quiz(), { kind: 'ghost', title: 'Trainer: a hand from this range, you choose, the solver grades (Q)', keys: 'Q' }));
    // (Only where the solve dealt the turn card: a spot that starts on the turn has no other ones.)
    if (boardCards(node.board).length === 4 && /:[2-9TJQKA][shdc](:|$)/.test(path)) actsEl.append(button('Turn cards…', () => openTurnCards({ handle, path, onPick: (p) => go(p) }), { kind: 'ghost', title: 'This turn decision by what the turn card did to the flop: overcard, pairs, flush card, straight card, blank' }));
    const alt = altView(deco);
    const opp = node.player === 'OOP' ? 'ip' : 'oop';
    const ow = new Float64Array(169);
    for (const [name, c] of Object.entries(node.players?.[opp]?.grid || {})) { const k = CLASS_INDEX.get(name); if (k != null) ow[k] = c / combosIn(k); }
    pair.set([{ id: opp, label: nameOf(opp), weights: ow }], opp);
    const onHand = node.quality?.to_do?.do === 'solve_on' && !job && !strategiesAlone();
    const quality = qualityNote(node.quality, { later: node.path !== 'r:0', help: onHand ? (todo) => resolveAgain(todo.accuracy) : null });
    if (alt?.replace) clear(centerBody, h('div', { class: 'rv' }, nodeHead, quality, actsEl), alt.panel);
    else clear(centerBody, h('div', { class: 'rv' }, nodeHead, quality, actsEl, pair.el), alt?.panel, study.el, comboTable(deco));
    studyNode(deco);
    study.setNode(node);
    drawSide(deco);
    publishRanges();
  }

  // ---------- best response and WHY views ----------
  function setView(v) {
    view = v;
    store.set('postflop.view', v);
    whyPreview = null;
    draw();
  }
  function viewKey() { return `${view}|${handle}|${path}|${solveTick}|${view === 'why' ? whyTarget ?? '' : ''}`; }
  const unitOf = () => (node.ev_units === 'payout' ? '$' : amountUnit());

  /** The EV units of a payout-model (ICM) node, GTO Wizard's, for the range viewer's unit select: chip EV in bb
   *  (the default), CSTE, CSTE % of pot, $EV and TEQ, then the engine's own $ equity. The API gives the numbers
   *  (postflop_node's icm_units: each player's value of folding now and what one payout unit is in each unit,
   *  theta-payout evunits), so every unit here is (EV − fold value) × that. None under chip EV. */
  function evUnitsOf() {
    if (node?.ev_units !== 'payout' || node.type !== 'decision') return undefined;
    const units = [];
    if (Object.values(node.grid || {}).some((g) => g?.chip_ev != null)) {
      units.push({ id: 'bb', label: amountUnit(), symbol: amountUnit(), title: 'Chip EV: the same strategies valued in chips', value: (c) => c.chip ?? null });
    }
    const iu = node.icm_units;
    const fold = iu?.fold_value?.[node.player === 'OOP' ? 'oop' : 'ip'];
    const per = iu?.per_payout;
    if (Number.isFinite(fold) && per) {
      const unit = (id, label, symbol, k, pct, title) => {
        if (!Number.isFinite(k)) return;
        const f = k * (pct ? 100 : 1);
        const map = (x) => (x - fold) * f;
        units.push({ id, label, symbol, title, value: (c) => (c.ev != null && Number.isFinite(c.ev) ? map(c.ev) : null), map });
      };
      const chips = `${fmt.num(iu.chips_in_play, 1)} ${amountUnit()} in play`;
      unit('cste', 'CSTE', 'bb CSTE', per.cste, false, `Chip-scaled tournament equity: $EV × chips in play ÷ prizes left, in bb (${chips}, ${fmt.num(iu.prizes_left, 0)} left); folding = 0`);
      unit('pot', 'CSTE % of pot', '% of pot', per.cste_pot, true, `CSTE ÷ the pot (${fmt.bb(iu.pot)} ${amountUnit()}): the share of the pot's value the hand captures`);
      unit('usd', '$EV', '$', per.usd, false, 'Prize money won or lost under ICM against folding now');
      unit('teq', 'TEQ', '% TEQ', per.teq, true, `Table equity: $EV ÷ the table's $EV (OOP's + IP's here, ${fmt.num(iu.table_ev, 0)})`);
    }
    if (units.length) units.push({ id: 'equity', label: '$ equity', symbol: '$', native: true, title: 'The hand\'s whole prize equity, not against folding' });
    return units;
  }

  // ---------- EV / EQ / EQR (computed by the API: postflop_node's values, class_values, eqr) ----------
  const EQR_HELP = 'EQ: equity against the other range here (its share of the pot if the board is run out with no more betting). EV: the hand\'s EV from here (theta counts chips already put in since the start of the spot as spent). EQR = EV as a share of the pot / (EQ x P), P the pot as GTO Wizard counts it: the pot when the street began plus the player\'s chips on this street plus his chips on it when he last decided (facing a bet: his chips twice, so the bet still to call is left out); with no bet outstanding P is the whole pot. 100% realises exactly its equity, more overrealises, less underrealises.';
  /** Whether this node has EQR at all (a decision with some EQR); else every EQR column, value and
   *  line is left out (e.g. ICM without a chip EV), not shown as "–". */
  function nodeHasEqr() {
    if (node?.type !== 'decision') return false;
    if (['oop', 'ip'].some((p) => node.players?.[p]?.values?.eqr != null)) return true;
    if (Object.values(node.grid || {}).some((g) => g?.eqr != null)) return true;
    return (node.hands || []).some((x) => x.eqr != null);
  }
  /** The other player's numbers for a class, and the EQR note, for the hand panel. */
  function eqrExtras() {
    if (node?.type !== 'decision') return {};
    const opp = node.player === 'OOP' ? 'ip' : 'oop';
    const unit = unitOf();
    return {
      eqrNote: nodeHasEqr() ? node.eqr_note || '' : '',
      detailExtra: (k) => {
        const v = node.players?.[opp]?.class_values?.[CLASS_NAMES[k]];
        if (!v) return h('div', { class: 'hd-eq opp small' }, `${nameOf(opp)}: not in range`);
        return h('div', { class: 'hd-eq opp small', title: `${nameOf(opp)} with ${CLASS_NAMES[k]} at this node (not to act). ${EQR_HELP}` },
          kv(...[h('b', null, `${nameOf(opp)} ${CLASS_NAMES[k]}`),
            h('span', { class: 'num' }, `EV ${fmt.signed(v.ev, 2)} ${unit}`),
            v.chip_ev !== undefined ? h('span', { class: 'num' }, `chip EV ${fmt.signed(v.chip_ev, 2)} ${amountUnit()}`) : null,
            h('span', { class: 'num' }, `EQ ${fmt.pct1(v.eq)}`),
            nodeHasEqr() ? h('span', { class: 'num' }, `EQR ${v.eqr != null ? fmt.pct(v.eqr) : '–'}`) : null].filter(Boolean)));
      },
    };
  }
  /** A grid view of other numbers (best response, WHY) keeps each class's EQ / EQR from the node. */
  function withEq(view) {
    const cells = (view.cells || []).map((c, k) => {
      const g = node.grid?.[CLASS_NAMES[k]];
      return c && g ? { ...c, eq: g.equity, eqr: g.eqr, chip: g.chip_ev } : c;
    });
    return { ...view, cells };
  }
  function altView(deco) {
    if (view === 'solved' || node.type !== 'decision') return null;
    if (view === 'ladder') return { panel: ladderView(), replace: true };
    const key = viewKey();
    const r = viewCache.get(key);
    if (!r) {
      viewCache.set(key, { loading: true });
      const args = { handle, line: path };
      if (view === 'why' && whyTarget) args.target = whyTarget;
      const asked = view === 'best' ? slow.before(() => run('postflop_exploit', args)) : slow.ask('postflop_why', key, args, () => viewKey() === key);
      asked.then((x) => viewCache.set(key, x), (e) => { if (isGivenUp(e)) viewCache.delete(key); else viewCache.set(key, { error: e.message }); }).then(() => { if (viewKey() === key && node) draw(); });
    }
    if (!r || r.loading) return { panel: h('p', { class: 'small muted' }, view === 'best' ? 'Working out the best response…' : 'Splitting each hand\'s gain over the opponent\'s range (a flop takes a while)…') };
    if (r.error) return { panel: h('p', { class: 'small err' }, r.error) };
    if (view === 'best') {
      const bv = bestResponseView(r, node, deco);
      rv.setTitle(`${nameOf(node.player)} best response`);
      rv.set({ ...withEq(bv), unit: unitOf(), ...eqrExtras() });
      const t = r.totals || {};
      return { panel: h('div', { class: 'sec' },
        h('div', { class: 'sec-t' }, h('span', null, 'Best response'), h('span', { class: 'faint' }, 'no re-solve')),
        h('p', { class: 'small muted' }, `Each hand's best reply from here on to ${nameOf(node.player === 'OOP' ? 'ip' : 'oop')} as he plays now (his locks included), pure per combo. Cell weights are the solved reach.`),
        h('dl', { class: 'kv' },
          h('dt', null, 'Solved EV'), h('dd', null, `${fmt.num(t.ev, 2)} ${unitOf()}`),
          h('dt', null, 'Best response EV'), h('dd', null, `${fmt.num(t.best_ev, 2)} ${unitOf()}`),
          h('dt', null, 'Gain a hand'), h('dd', null, `${fmt.signed(t.gain, 3)} ${unitOf()}`))) };
    }
    const filterKind = whyPreview ?? whyPin;
    rv.setTitle(`${nameOf(node.player)}: why ${r.target?.label || 'bet'}${filterKind ? `, ${filterKind}` : ''}`);
    rv.set({ ...withEq(whyView(r, filterKind)), unit: unitOf(), ...eqrExtras() });
    const targets = deco.filter((a) => a.kind === 'bet' || a.kind === 'raise' || a.kind === 'allin').map((a) => ({ index: a.index, label: a.label, token: a.token }));
    return { panel: whyPanel(r, {
      pinned: whyPin,
      targets,
      onTarget: (t) => { whyTarget = t.token; draw(); },
      onPreview: (k) => { whyPreview = k; const c = viewCache.get(viewKey()); if (c && !c.loading && !c.error) { rv.setTitle(`${nameOf(node.player)}: why ${c.target?.label || 'bet'}${(k ?? whyPin) ? `, ${k ?? whyPin}` : ''}`); rv.set({ ...withEq(whyView(c, whyPreview ?? whyPin)), unit: unitOf(), ...eqrExtras() }); } },
      onPin: (k) => { whyPin = k; whyPreview = null; draw(); },
    }) };
  }

  // ---------- exploit ladder (ladder.js, laddermodel.js) ----------
  /** The two players by their positions, where the spot or the form says them. */
  const nameOf = (who) => sideNames()[String(who).toLowerCase() === 'oop' ? 'oop' : 'ip'];
  function sideNames() {
    const sp = store.get('postflop.solvedSpot', {}) || {};
    const ok = (x) => x && x !== 'OOP' && x !== 'IP';
    return { oop: ok(sp.oop) ? sp.oop : f.oopPos || 'OOP', ip: ok(sp.ip) ? sp.ip : f.ipPos || 'IP' };
  }
  /** The base spot's ladders: the list, and the newest one shown when none is. */
  async function ladderLoad() {
    const base = ladder.base?.handle || handle;
    const key = `${base}|${solveTick}`;
    if (ladder.loadedFor === key || !base) return;
    ladder.loadedFor = key;
    try {
      const l = await run('postflop_ladders', { handle: base });
      ladder.saved = (l.ladders || []).map((x) => ({ index: x.index, name: x.name }));
      if (!ladder.record && ladder.saved.length) {
        const last = ladder.saved[ladder.saved.length - 1].index;
        const r = await run('postflop_ladders', { handle: base, index: last });
        ladder.record = r.ladder;
        ladder.savedIndex = last;
        ladder.base = { handle: base, path: r.ladder.path };
      }
    } catch { ladder.saved = []; }
    if (view === 'ladder' && node) draw();
  }
  function ladderView() {
    ladderLoad();
    return ladderPanel({
      record: ladder.record,
      names: sideNames(),
      node,
      picked: ladder.picked,
      reply: ladder.reply,
      busy: !!job,
      unit: unitOf(),
      setup: ladderSetup,
      saved: ladder.saved,
      savedIndex: ladder.savedIndex,
      onSetup: (s) => { ladderSetup = s; store.set('postflop.ladderSetup', s); },
      onRun: (s) => { ladderSetup = s; store.set('postflop.ladderSetup', s); runLadder(); },
      onPick: (c) => pickStep(c),
      onReply: (i) => { ladder.reply = i; draw(); },
      onRemove: ladder.savedIndex == null ? null : async () => {
        const base = ladder.base?.handle || handle;
        try { await run('postflop_ladders', { handle: base, index: ladder.savedIndex, remove: true }); } catch (e) { toast(e, 'error'); return; }
        await ladderBack();
        ladder.record = null; ladder.savedIndex = null; ladder.loadedFor = null; ladder.picked = 'theory';
        draw();
      },
      onExport: (format) => exportLadder(format),
      onSaved: async (i) => {
        const base = ladder.base?.handle || handle;
        const r = await run('postflop_ladders', { handle: base, index: i }).catch((e) => { toast(e, 'error'); return null; });
        if (!r) return;
        await ladderBack();
        ladder.record = r.ladder;
        ladder.savedIndex = i;
        ladder.picked = 'theory';
        ladder.base = { handle: base, path: r.ladder.path };
        draw();
      },
    });
  }
  async function runLadder() {
    if (!handle || job || node?.type !== 'decision') return;
    let args;
    try { args = ladderArgs({ handle, line: path, leak: ladderSetup.leak, steps: ladderSetup.steps, earlier: ladderSetup.earlier, accuracy: f.accuracy, maxIterations: f.maxIterations, accuracyOf: ruleTyped || f.accuracyOf, saveTo: `work/ladders/${unique()}` }); } catch (e) { toast(e, 'error'); return; }
    const started = Date.now();
    setBusy(true);
    pb.set(null, 'Ladder: solving the steps…');
    job = solveJob('postflop_ladder', () => args, (p) => { progress(p, started); if (p.ladder) setStatus(`Ladder step ${p.ladder.step} of ${p.ladder.steps} (+${p.ladder.points})`); });
    stopBtn.hidden = false;
    try {
      const r = await job.promise;
      closeSteps();
      ladder = { ...ladder, record: r, base: { handle, path }, picked: 'theory', reply: 0, savedIndex: r.index, loadedFor: null };
      toast(r.cancelled ? 'Ladder stopped: the steps so far' : 'Ladder solved');
      draw();
    } catch (e) { toast(e, 'error'); } finally { job = null; setBusy(false); setStatus(); }
  }
  /** Open a step's tree (Theory: back to the spot); the line stays the ladder's decision. */
  async function pickStep(c) {
    if (!ladder.base) return;
    if (c.key === 'theory') { await ladderBack(); return; }
    if (!c.file) return;
    let h2 = ladder.steps.get(c.key);
    try {
      if (!h2) {
        setStatus(`Opening ${c.label}…`);
        const r = await run('postflop_load', { file: c.file });
        h2 = r.handle;
        ladder.steps.set(c.key, h2);
      }
      ladder.picked = c.key;
      await switchHandle(h2);
    } catch (e) { toast(e, 'error'); } finally { setStatus(); }
  }
  async function ladderBack() {
    if (!ladder.base) return;
    ladder.picked = 'theory';
    if (handle !== ladder.base.handle) await switchHandle(ladder.base.handle);
    else draw();
  }
  /** Show another open spot (a ladder step or its base) on this page without closing the one shown. */
  async function switchHandle(h2) {
    handle = h2;
    solveTick++;
    lockCompare = null;
    locks.reset();
    readLocks();
    const n = await run('postflop_node', { handle, line: 'r:0' });
    solveInfo = { ...n.results, board: n.board };
    history.length = 0;
    await goLine(ladder.base?.path || 'r:0');
  }
  function closeSteps() {
    for (const h2 of ladder.steps.values()) if (h2 !== handle) run('postflop_close', { handle: h2 }).catch(() => {});
    ladder.steps = new Map();
  }
  /** Before another solve or file: the step trees close, and the ladder's spot if another one is shown. */
  function ladderReset() {
    const base = ladder.base?.handle;
    closeSteps();
    if (base && base !== handle) run('postflop_close', { handle: base }).catch(() => {});
    ladder = { record: null, base: null, picked: 'theory', reply: 0, saved: [], savedIndex: null, steps: new Map(), loadedFor: null };
  }
  async function exportLadder(format) {
    const base = ladder.base?.handle;
    if (!base || ladder.savedIndex == null) return;
    try {
      const r = await apiCall('postflop_ladders', { handle: base, index: ladder.savedIndex, format });
      const blob = new Blob([r.text], { type: format === 'csv' ? 'text/csv' : 'application/json' });
      const a = h('a', { href: URL.createObjectURL(blob), download: `theta-ladder-${(ladder.record?.name || 'ladder').replace(/[^\w+-]+/g, '_')}.${format}` });
      document.body.append(a);
      a.click();
      a.remove();
    } catch (e) { toast(e, 'error'); }
  }

  async function goLine(p) {
    const toks = p.split(':');
    for (let i = 2; i <= toks.length; i++) await go(toks.slice(0, i).join(':'));
  }

  /** The machines a file was solved on, as it notes them (nothing goes by them). */
  function solvedOn(list) {
    return list.map((m) => `${(m.device !== 'cpu' && m.gpus?.[0]) || m.cpu || m.device}, ${m.threads} threads, ${m.iterations_to} ${m.unit || 'iterations'}, ${fmt.num(m.seconds, 0)} s`).join('; ');
  }

  /** Why the open spot takes no nodelock ('' it does): one opened to study has nothing to go on from. */
  const strategiesAlone = () => solveInfo?.file_info?.contents === 'strategy';
  const noLock = () => (strategiesAlone() ? 'Opened to study: this file has the strategies only. To nodelock it, solve it again from the start.' : '');

  /** `accuracy`: to another one than before, % of the pot. */
  async function resolveAgain(accuracy = null) {
    if (!handle || job) return;
    const started = Date.now();
    setBusy(true);
    pb.set(null, noLock() ? 'Solving from the start…' : 'Solving on…');
    // A spot saved small holds no regrets to go on from: solved again from the start, its nodelocks kept.
    const from_start = solveInfo?.file_info?.contents === 'strategy';
    job = solveJob('postflop_resolve', () => ({ handle, ...again(), ...(accuracy && { accuracy }), ...(from_start && { from_start }) }), (status) => progress(status, started));
    try {
      const r = await job.promise;
      await solvedAgain(r);
      lockCompare = null; // the last nodelock's: this solve may be without it
      solveTick++;
      locks.solved();
      toast(stopText(solveInfo) || 'Solved again');
      await go(path);
    } catch (e) { toast(e, 'error'); } finally { job = null; setBusy(false); }
  }

  /** Play as model (models.js) as a job with the page's progress. */
  async function runModel(op, args) {
    if (!handle || job) return null;
    const started = Date.now();
    setBusy(true);
    pb.set(null, args.off ? 'Removing the model…' : 'Locking the model and solving…');
    job = solveJob(op, () => ({ ...again(), ...args }), (p) => progress(p, started));
    try { const r = await job.promise; await solvedAgain(r); lockCompare = null; return r; } finally { job = null; setBusy(false); }
  }

  const asModel = {
    handle: () => handle, model: () => locks.model, toStudy: () => !!noLock(), busy: () => !!job, runJobFn: runModel,
    onDone: async () => {
      solveTick++;
      locks.solved();
      await locks.refresh();
      await go(path);
      if (!simHost.hidden) showSims(store.get('postflop.simPath', 'r:0'));
    },
  };

  /** Reads the nodelocks of a spot just opened. The page may be there before them: a player model that is on is said on it. */
  async function readLocks() {
    await locks.refresh();
    if (!locks.model) return;
    if (!simHost.hidden) showSims(store.get('postflop.simPath', 'r:0'));
    else if (node) draw();
  }

  async function runTrust(level) {
    if (!handle || job) return;
    const started = Date.now();
    setBusy(true);
    pb.set(null, level === 'sweep' ? 'Sweeping trust levels…' : level == null ? 'Turning trust off…' : `Solving at trust ${Math.round(level * 100)}%…`);
    job = solveJob('postflop_trust', () => ({ handle, ...again(), ...(level === 'sweep' ? { sweep: true } : { trust: level }) }), (p) => progress(p, started));
    try {
      const r = await job.promise;
      await solvedAgain(r);
      lockCompare = null;
      solveTick++;
      locks.solved();
      if (level === 'sweep') trustState.points = r.points || [];
      else if (level != null) { const pt = (r.points || [])[0]; if (pt) trustState.points = [...trustState.points.filter((x) => Math.abs(x.trust - pt.trust) > 1e-9), pt]; }
      trustState.on = r.trust != null;
      trustState.level = r.trust ?? 1;
      trustState.hero = r.hero || trustState.hero;
      await locks.refresh();
      toast(level == null ? 'Trust the read: off' : `Trust ${Math.round((r.trust ?? 0) * 100)}%: ${r.hero} plays this level now${stopText(solveInfo) ? `. ${stopText(solveInfo)}` : ''}`);
      await go(path);
    } catch (e) { toast(e, 'error'); } finally { job = null; setBusy(false); }
  }

  function drawChance() {
    const cards = node.cards || [];
    const deck = h('div', { class: 'deck', role: 'group', 'aria-label': 'Pick the next card' });
    for (const s of SUITS) {
      for (const r of [...RANKS].reverse()) {
        const c = r + s;
        const ok = cards.some((x) => x.toLowerCase() === c.toLowerCase());
        const b = h('button', { type: 'button', class: `s-${s}`, disabled: !ok, title: c }, r, h('span', { class: 'cd-s' }, SUIT_GLYPH[s]));
        if (ok) b.addEventListener('click', () => go(`${path}:${cards.find((x) => x.toLowerCase() === c.toLowerCase())}`));
        deck.append(b);
      }
    }
    clear(nodeHead, h('span', null, 'Board ', h('span', { class: 'ln-board' }, boardEls(node.board))), h('span', null, `${cards.length} cards can come`));
    studyNode([]);
    clear(centerBody, h('div', { class: 'rv', style: { maxWidth: '640px' } }, nodeHead, h('h2', null, boardCards(node.board).length >= 4 ? 'Pick the river' : 'Pick the turn'), deck,
      h('p', { class: 'small muted' }, 'Then ← → step through the cards and compare.'),
      boardCards(node.board).length === 3 ? button('Turn cards…', () => openTurnCards({ handle, path, isChance: true, onPick: (p) => go(p) }), { kind: 'ghost', title: 'The first turn decision by what the turn card does to the flop: overcard, pairs, flush card, straight card, blank' }) : null), study.el);
    drawSide(null);
  }

  // ---------- per-combo table ----------
  let sortKey = 'ev';
  let sortDir = -1;
  let tableFilter = null;
  function comboTable(deco) {
    const hands = (node.hands || []).filter((x) => x.weight > 0.0005);
    const sel = rv.selected;
    const rows = hands.filter((x) => (sel == null ? true : classOfHand(x.hand) === sel) && study.matches(x.hand));
    const icm = node.ev_units === 'payout';
    // The range viewer's EV unit, when it is one of the ICM units (CSTE, % of pot, $EV, TEQ).
    const eu = icm ? rv.evUnit() : null;
    const inUnit = eu && !eu.native && eu.id !== 'bb' ? (x) => eu.value({ ev: x.ev }) : null;
    if (!inUnit && sortKey === 'u') sortKey = 'ev';
    const val = (x) => (sortKey === 'ev' ? x.ev : sortKey === 'eq' ? x.equity : sortKey === 'eqr' ? x.eqr : sortKey === 'chip' ? x.chip_ev : sortKey === 'u' && inUnit ? inUnit(x) : sortKey === 'w' ? x.weight : sortKey === 'hand' ? 0 : x.strategy?.[Number(sortKey.slice(1))]) ?? -Infinity;
    rows.sort((a, b) => (sortKey === 'hand' ? sortDir * a.hand.localeCompare(b.hand) : sortDir * (val(a) - val(b))));
    const th = (key, label, cls = 'num') => {
      const t = h('th', { class: `${cls} sortable`, 'aria-sort': sortKey === key ? (sortDir < 0 ? 'descending' : 'ascending') : null, tabindex: 0 }, label);
      const act = () => { if (sortKey === key) sortDir = -sortDir; else { sortKey = key; sortDir = -1; } draw(); };
      t.addEventListener('click', act);
      t.addEventListener('keydown', (e) => { if (e.key === 'Enter') act(); });
      return t;
    };
    const withEqr = nodeHasEqr();
    if (!withEqr && sortKey === 'eqr') sortKey = 'ev';
    const head = h('tr', { title: EQR_HELP }, th('hand', 'Hand', ''), th('w', 'Weight'), th('eq', 'EQ'), th('ev', icm ? 'EV $' : 'EV'), icm ? th('chip', 'Chip EV') : null, inUnit ? th('u', eu.label) : null, withEqr ? th('eqr', 'EQR') : null, deco.map((a) => th(`a${a.index}`, h('span', null, h('span', { class: 'sw', style: { background: a.color } }), shortLabel(a.label)))));
    const shown = rows.slice(0, 300);
    const body = shown.map((x) => h('tr', null,
      h('td', null, cardsText(canonCombo(x.hand))),
      h('td', { class: 'num' }, fmt.pct(x.weight)),
      h('td', { class: 'num' }, fmt.pct1(x.equity)),
      h('td', { class: 'num' }, fmt.num(x.ev, 2)),
      icm ? h('td', { class: 'num' }, fmt.num(x.chip_ev, 2)) : null,
      inUnit ? h('td', { class: 'num' }, fmt.num(inUnit(x), 2)) : null,
      withEqr ? h('td', { class: 'num', title: x.eqr == null ? (node.eqr_note || 'EQR is not defined where EQ is 0') : null }, x.eqr == null ? '–' : fmt.pct(x.eqr)) : null,
      deco.map((a) => h('td', { class: 'num' }, fmt.pct(x.strategy?.[a.index])))));
    return h('div', { class: 'sec' },
      h('div', { class: 'sec-t' }, sel == null ? `${study.filter ? study.filter.label : 'Every combo'} (${rows.length})` : `${CLASS_NAMES[sel]} combos`,
        h('span', { class: 'row', style: { alignItems: 'center' } }, h('span', { class: 'faint' }, sel == null ? 'click a hand on the grid to narrow' : 'click the hand again for all'), helpLink('eqr'),
          button('CSV', () => exportCsv(rows, deco), { kind: 'ghost sm', ico: 'download', title: 'Download these combos as a CSV file' }))),
      h('div', { style: { overflow: 'auto', maxHeight: '420px' } }, h('table', { class: 'tbl' }, h('thead', null, head), h('tbody', null, body))),
      rows.length > shown.length ? h('p', { class: 'small faint' }, `First ${shown.length} of ${rows.length}, sorted`) : null);
  }

  // ---------- side ----------
  function drawSide(deco) {
    const parts = [];
    if (deco) parts.push(h('div', { class: 'sec' }, rv.detailEl));
    // both ranges
    const rangesRow = h('div', { class: 'ranges-row' });
    for (const who of ['oop', 'ip']) {
      const p = node.players?.[who];
      if (!p) continue;
      const w = new Float64Array(169);
      for (const [name, c] of Object.entries(p.grid || {})) { const k = CLASS_INDEX.get(name); if (k != null) w[k] = c / combosIn(k); }
      const v = createRangeViewer({ title: nameOf(who), compact: true, showDetail: false });
      v.setRange(w, { label: 'Range' });
      v.el.querySelector('.rv-tools').append(button('Edit', () => { handoff.editor = expandClasses(w); location.hash = '#/ranges'; }, { kind: 'ghost sm', title: 'Open in the range editor' }));
      rangesRow.append(h('div', null, v.el, h('p', { class: 'small muted', title: EQR_HELP }, rangeValuesText(p))));
    }
    parts.push(h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Ranges here', helpLink('eqr')), rangesRow));
    if (deco) parts.push(lockSection(deco));
    if (deco && handle) parts.push(playAsModelSection(asModel));
    if (deco && locks.canTrust) parts.push(h('div', { class: 'sec' }, trustPanel({ ...trustState, unit: unitOf() }, (lv) => runTrust(lv))));
    if (solveInfo) {
      const r = node.results || solveInfo;
      parts.push(h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Solve'),
        h('dl', { class: 'kv' },
          h('dt', null, `${nameOf('oop')} game value`), h('dd', null, `${fmt.num(r.game_value?.oop, 2)} ${unitOf()}`),
          h('dt', null, `${nameOf('ip')} game value`), h('dd', null, `${fmt.num(r.game_value?.ip, 2)} ${unitOf()}`),
          h('dt', null, 'Exploitable, average'), h('dd', { title: weakerSide(r, 3)?.tip }, `${fmt.num(r.exploitability_pct, 3)}% of the pot${weakerBeside(r, 3)}`, solveInfo.accuracy_warning ? [' ', unstableBadge(solveInfo)] : null, solveInfo.settle_warning ? [' ', unsettledBadge(solveInfo)] : null),
          r.worst_gain?.gain_pct != null ? [h('dt', null, 'Exploitable, worst player'), h('dd', { title: 'The larger of the two mistakes: what one player could still win by switching to the best response' }, `${fmt.num(r.worst_gain.gain_pct, 3)}% of the pot`)] : null,
          h('dt', null, 'Iterations'), h('dd', null, fmt.num(r.iterations, 0)),
          fileSays(r).map((t) => [h('dt', null, 'Note'), h('dd', { class: 'warn-text' }, t)]),
          fileHolds(solveInfo) ? [h('dt', null, 'File'), h('dd', null, fileHolds(solveInfo))] : null,
          solveInfo.file_info?.solved_with?.length ? [h('dt', null, 'Solved on'), h('dd', null, solvedOn(solveInfo.file_info.solved_with))] : null,
          solveInfo.tree?.memory_mb ? [h('dt', null, 'Tree memory'), h('dd', null, fmtMb(solveInfo.tree.memory_mb))] : null),
        h('div', { class: 'rin-btns' }, button('Save…', () => saveTree(), { kind: 'sm', title: 'Save the solved tree: theta\'s .theta (exact, or small for viewing)' }))));
    }
    clear(sideBody, playedModelNote(asModel), parts);
  }

  /** A range's EV · EQ · EQR line (postflop_node's players.*.values; EQR only at a decision). */
  function rangeValuesText(p) {
    const v = p.values || {};
    const ev = v.ev ?? p.ev;
    const eq = v.eq ?? p.equity;
    const unit = unitOf();
    const chip = v.chip_ev !== undefined ? ` (chip EV ${fmt.num(v.chip_ev, 2)} ${amountUnit()})` : '';
    const eqr = nodeHasEqr() ? `, EQR ${v.eqr != null ? fmt.pct(v.eqr) : '–'}` : '';
    return `EV ${fmt.num(ev, 2)} ${unit}${chip}, EQ ${fmt.pct1(eq)}${eqr}`;
  }

  function lockSection(deco) {
    const sel = rv.selected;
    const s = h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Nodelock this decision', node.locked ? h('span', { class: 'pill lock', title: 'This decision\'s strategy is fixed' }, 'nodelocked') : null));
    if (noLock()) {
      s.append(h('p', { class: 'small muted' }, noLock()), h('div', { class: 'rin-btns' }, button('Solve from the start', () => resolveAgain(), { kind: 'sm' })));
      return s;
    }
    const opt = (key, label, title) => {
      const cb = h('input', { type: 'checkbox', checked: !!lockOpts[key] });
      cb.addEventListener('change', () => { lockOpts[key] = cb.checked; store.set('postflop.lockOpts', lockOpts); });
      return h('label', { class: 'chk small', title }, cb, ` ${label}`);
    };
    s.append(h('p', { class: 'small muted' }, 'Fix this strategy and solve again: the rest of the tree adapts.'),
      h('div', { class: 'row', style: { gap: '12px', flexWrap: 'wrap' } },
        opt('solve', 'Solve after locking', 'Off: lock now and Re-solve later (the strategies shown stay the old solve\'s until then)'),
        opt('freeze', 'Freeze earlier decisions', 'Also lock every decision on the way here at its current strategy, so both ranges arrive as solved')),
      h('div', { class: 'rin-btns' },
        button('Nodelock…', () => openPanel(deco), { kind: 'sm primary', keys: 'N', title: 'Set this decision\'s strategy by range or by hand, choose what else re-solves' }),
        button('Nodelock as is', () => doLock({}), { kind: 'sm', keys: 'L' }),
        button('Set frequencies…', () => lockFrequencies(deco), { kind: 'sm', title: 'e.g. c-bet 80%: hands chosen by EV' }),
        button('Paint an action…', () => lockPaint(deco), { kind: 'sm', title: 'Paint the combos that take an action with the range editor' }),
        sel != null ? button(`Set ${CLASS_NAMES[sel]}…`, () => lockHand(deco, CLASS_NAMES[sel]), { kind: 'sm' }) : null,
        button('Bonus…', () => openBonus({ handle, path, actions: deco, laterStreet: boardCards(node.board).length > 3 || path.split(':').length > 2, solve: resolveAgain }), { kind: 'sm', title: 'A bonus in bb on an action while solving: the range takes it more, without a fixed frequency' }),
        button('Exploit…', () => setView('ladder'), { kind: 'sm', title: 'Exploit ladder: lock a leak in steps (+5, +10, +20 points) and solve each again (X)' }),
        node.locked ? button('Unlock', () => doLock({ unlock: true }), { kind: 'sm danger' }) : null));
    const bonus = h('p', { class: 'small', hidden: true });
    s.append(bonus);
    if (/^theta/.test(solveInfo?.algorithm || 'theta')) listBonuses(handle).then((l) => { bonus.textContent = l.length ? `${bonusText(l)}: not an equilibrium of the game itself.` : ''; bonus.hidden = !l.length; }, () => {});
    const note = sharesNote();
    if (note) s.append(note);
    if (node.locked && lockSays?.handle === handle && lockSays.path === path) for (const text of lockSays.texts) s.append(h('p', { class: 'small warn-text', role: 'status' }, `${text}.`));
    if (lockCompare) {
      const b = lockCompare.before?.game_value || {};
      const a = lockCompare.after?.game_value || {};
      s.append(h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Game value'), h('th', { class: 'num' }, 'Before'), h('th', { class: 'num' }, 'After'), h('th', { class: 'num' }, 'Change'))),
        h('tbody', null, ['oop', 'ip'].map((p) => h('tr', null, h('td', null, nameOf(p)), h('td', { class: 'num' }, fmt.num(b[p], 2)), h('td', { class: 'num' }, fmt.num(a[p], 2)), h('td', { class: 'num' }, fmt.signed((a[p] ?? 0) - (b[p] ?? 0), 2)))))),
      lockCompare.path === path && lockCompare.replies?.length ? h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Reply'), h('th', { class: 'num' }, 'Before'), h('th', { class: 'num' }, 'After'))),
        h('tbody', null, lockCompare.replies.flatMap((rep) => rep.actions.map((a, i) => h('tr', null,
          h('td', null, i === 0 ? h('span', { class: 'faint' }, `after ${shortLabel(rep.label)}: `) : null, shortLabel(a.label)),
          h('td', { class: 'num' }, fmt.pct(a.frequency)),
          h('td', { class: 'num' }, fmt.pct(rep.after[i]?.frequency))))))) : null,
      h('p', { class: 'small muted' }, 'Replies: how the other player answers each action of this node, before and after the lock.'));
    }
    return s;
  }

  /** Another range gets to this nodelocked decision than the one its frequencies were set for: the server's sentence. */
  const sharesNote = () => node.set_shares_note ? h('p', { class: 'small warn-text', role: 'status' }, `${node.set_shares_note}.`) : null;

  /** A nodelock's warnings (a number out of reach, a bet the solve hardly ever makes): said at once, and kept beside the decision. */
  function heedWarnings(r, lockedPath) {
    lockSays = { handle, path: lockedPath, texts: r.warnings || [] };
    for (const text of [...lockSays.texts, ...(r.model_note ? [r.model_note] : [])]) toast(text);
  }

  async function doLock(extra) {
    if (!handle) return;
    if (noLock()) { toast(noLock()); return; }
    // (The form is read now, before anything is waited for: mended later, it must not start what was refused.)
    let goingOn;
    try { goingOn = again(); } catch (e) { toast(e, 'error'); return; }
    const solveNow = lockOpts.solve !== false;
    const beforeLock = await locks.capture(path).catch(() => null);
    extra = { ...extra, ...(lockOpts.freeze && !extra.unlock ? { freeze_line: true } : {}), ...(solveNow ? {} : { max_iterations: 0 }) };
    pb.el.hidden = false;
    pb.set(null, extra.unlock ? 'Unlocking and solving again…' : 'Locking and solving again…');
    solveBtn.disabled = true;
    const started = Date.now();
    const lockedPath = path;
    const before = await responses(lockedPath).catch(() => []);
    job = solveJob('postflop_lock', () => ({ handle, line: path, ...goingOn, ...extra }), (p) => progress(p, started));
    stopBtn.hidden = false;
    try {
      const r = await job.promise;
      heedWarnings(r, lockedPath);
      const after = await responses(lockedPath).catch(() => []);
      if (solveNow) await solvedAgain(r);
      lockCompare = { ...r, path: lockedPath, replies: before.map((b) => ({ ...b, after: after.find((x) => x.token === b.token)?.actions || [] })) };
      solveTick++;
      for (const fp of r.frozen || []) await locks.record(fp, null, solveNow);
      await locks.record(lockedPath, beforeLock, solveNow);
      if (solveNow) locks.solved();
      toast(`${extra.unlock ? 'Unlocked' : 'Nodelocked'}${!solveNow ? ': Re-solve when ready' : stopText(solveInfo) ? `. ${stopText(solveInfo)}` : '; solved again'}`);
      await go(path);
    } catch (e) { toast(e, 'error'); } finally { job = null; setBusy(false); }
  }

  /** The nodelock panel (nodelock.js): its edits run as postflop_lock jobs with this page's progress bar. */
  function openPanel(deco) {
    if (noLock()) { toast(noLock()); return; }
    if (!handle || node.type !== 'decision') return;
    const lockedPath = path;
    let goingOn; // (One reading of the form for what the panel says and what it runs.)
    try { goingOn = again(); } catch (why) { toast(why, 'error'); return; }
    openNodelock({
      names: (() => { const n = sideNames(); return { OOP: n.oop, IP: n.ip }; })(),
      handle, path: lockedPath, node, deco, goingOn,
      runLock: async (args) => {
        return locks.around(async () => {
          pb.el.hidden = false;
          pb.set(null, 'Nodelocking and solving again…');
          solveBtn.disabled = true;
          const started = Date.now();
          job = solveJob('postflop_lock', () => ({ ...goingOn, ...args }), (p) => progress(p, started));
          stopBtn.hidden = false;
          try { const r = await job.promise; heedWarnings(r, lockedPath); if (args.max_iterations !== 0) await solvedAgain(r); return r; } finally { job = null; setBusy(false); }
        });
      },
      // The table's nodelock (Before / After) is not this one: an edit here may have taken it away.
      onDone: async () => { lockCompare = null; solveTick++; locks.solved(); await locks.refresh(); await go(lockedPath); },
    });
  }

  /** The decisions right after each action of a node: [{ token, label, actions: [{label, frequency}] }]. */
  async function responses(p) {
    const n = await run('postflop_node', { handle, line: p });
    const out = [];
    for (const a of n.actions || []) {
      if (a.action === 'fold') continue;
      try {
        const c = await run('postflop_node', { handle, line: `${p}:${a.token}` });
        if (c.type === 'decision') out.push({ token: a.token, label: a.label, actions: c.actions.map((x) => ({ label: x.label, frequency: x.frequency })) });
      } catch { /* an end of the hand */ }
    }
    return out;
  }

  /** Paint the hands that take one action with the range editor; the server gives what is left of each to its other actions. */
  async function lockPaint(deco) {
    const pick = await dialog({ title: 'Nodelock by painting', body: h('p', null, 'Which action\'s hands do you want to paint? Each combo\'s weight becomes how often it takes the action.'), buttons: [['Cancel', null], ...deco.map((a) => [a.label, a.index, ''])] });
    if (pick == null) return;
    const a = deco.find((x) => x.index === pick);
    const hands = (node.hands || []).filter((x) => x.weight > 0);
    const initial = new Float64Array(1326);
    for (const x of hands) initial[comboIndex(canonCombo(x.hand))] = x.strategy?.[pick] ?? 0;
    const w = await openRangeEditor({ title: `Lock: how often each combo takes ${a.label}`, initial });
    if (!w) return;
    await doLock({ painted: { action: a.token, hands: Object.fromEntries(hands.map((x) => [x.hand, w[comboIndex(canonCombo(x.hand))]])) } });
  }

  /** A field per action for its frequency: what is typed stays, the actions left alone take the rest (frequencies.js). `now`: the
   *  shares before, in deco order. shares() throws what is wrong with them; `fit`: the way chosen
   *  where a nodelock has one (planOf). */
  function frequencyFields(deco, now, fit = () => null) {
    const typed = deco.map(() => null);
    const inputs = deco.map((a, i) => num(Math.round((now[i] ?? 0) * 100), { min: 0, max: 100, step: 1, label: `${a.label}, %`, width: '80px' }));
    const says = h('div', { class: 'small', role: 'status' });
    const shares = () => { if (fit() && fit() !== 'ev') oneTyped(now, typed); return sharesOf(now, typed); };
    const show = (at = -1) => {
      try {
        shares();
        const all = shownShares(now, typed, fit());
        inputs.forEach((y, j) => { if (typed[j] == null && j !== at && y.dataset.unread === undefined) { y.value = all[j] == null ? '' : Math.round(all[j] * 1000) / 10; y.placeholder = all[j] == null ? 'by hands' : ''; y.title = all[j] == null ? 'Set by the hands: each keeps its own proportions of the other actions' : ''; } });
        clear(says);
      } catch (e) { clear(says, problemEl(e, { small: true })); }
    };
    inputs.forEach((x, i) => x.addEventListener('input', () => { typed[i] = x.value.trim() === '' ? null : x.value; show(i); }));
    return { show, shares, typed, says, el: [h('div', { class: 'kv' }, deco.map((a, i) => [h('dt', null, h('span', { class: 'sw', style: { background: a.color } }), a.label), h('dd', null, inputs[i], ' %')])), says] };
  }
  /** Asks with such fields until the frequencies can be kept as typed; null: cancelled. */
  async function askFrequencies(fields, options) {
    for (;;) {
      if (!await dialog({ ...options, buttons: [['Cancel', null], ['Nodelock and solve', true, 'primary']] })) return null;
      try { return fields.shares(); } catch (e) { clear(fields.says, problemEl(e, { small: true })); }
    }
  }

  async function lockFrequencies(deco) {
    let fit = lockOpts.fit || 'ev';
    const now = deco.map((a) => a.frequency ?? 0);
    const fields = frequencyFields(deco, now, () => fit);
    const FITS = { ev: 'The hands that lose least by switching switch, in EV order; the last hand in part (GTO Wizard\'s way). Instant, but a perfect counter can punish it.', scale: 'Every hand\'s frequency of the action changes by the same factor (the other actions in proportion): the solution keeps its shape; a hand that never took the action still does not when it goes down.', exploit: 'The solve finds the way to your number that gives the other player the least (a price per action tuned while solving), then locks it. Takes a solve.' };
    const fitText = h('p', { class: 'small muted' }, FITS[fit]);
    const fitSeg = segmented([['ev', 'Least EV loss'], ['scale', 'Scale'], ['exploit', 'Least exploitable']], fit, (v) => { fit = v; lockOpts.fit = v; store.set('postflop.lockOpts', lockOpts); fitText.textContent = FITS[v]; fields.show(); }, { label: 'Which hands change', small: true });
    const shares = await askFrequencies(fields, {
      title: 'Nodelock overall frequencies',
      body: [sharesNote(), fields.el,
        h('div', { class: 'row', style: { alignItems: 'center', gap: '8px' } }, h('span', { class: 'small muted' }, 'Which hands change'), fitSeg), fitText],
    });
    if (!shares) return;
    const plan = planOf(now, fields.typed, fit);
    if (plan.action != null) { await doLock({ frequency: { action: deco[plan.action].token, frequency: plan.share }, fit }); return; }
    await doLock({ frequencies: inNodeOrder(deco, plan.shares) });
  }

  async function lockHand(deco, name) {
    const cell = node.grid?.[name];
    const fields = frequencyFields(deco, deco.map((a) => cell?.strategy?.[a.index] ?? 0));
    const shares = await askFrequencies(fields, { title: `Nodelock ${name}`, body: [fields.el, h('p', { class: 'small muted' }, 'Every combo of the hand plays this mix; the other hands keep their solved strategy. The decision is nodelocked and solved again.')] });
    if (!shares) return;
    const row = new Array(node.actions.length).fill(0);
    deco.forEach((a, i) => { row[a.index] = shares[i]; });
    await doLock({ strategy: { [name]: row } });
  }

  function publishRanges() {
    const where = `${solveInfo?.board || ''} ${history.slice(1).map((x) => x.path.split(':').pop()).join(' ')}`.trim();
    handoff.ranges = ['oop', 'ip'].map((who) => {
      const p = node.players?.[who];
      if (!p) return null;
      const w = new Float64Array(169);
      for (const [name, c] of Object.entries(p.grid || {})) { const k = CLASS_INDEX.get(name); if (k != null) w[k] = c / combosIn(k); }
      return { label: nameOf(who), where: `at ${where} (postflop)`, weights: Array.from(w) };
    }).filter((x) => x && x.weights);
  }

  async function saveTree() {
    if (!handle) { toast('Solve or open a spot first.'); return; }
    const write = async (target) => {
      const r = await run('postflop_save', { handle, save: target.path, overwrite: target.overwrite, ...(target.precision ? { precision: target.precision } : {}) });
      recent.add({ path: target.path, kind: 'postflop', format: target.precision ? `theta ${target.precision}` : target.format });
      if (target.format === 'theta' && target.precision !== 'strategy16') treeFile = target.path;
      markTree(false);
      toast(`Saved ${r.file || target.path}${r.bytes ? ` (${(r.bytes / 1e6).toFixed(1)} MB)` : ''}${(r.warnings || []).map((w) => `. Not in the file: ${w}`).join('')}`);
    };
    await saveDialog({ kind: 'postflop', name: `postflop/${(solveInfo?.board || 'spot').replace(/\s+/g, '')}`, title: 'Save the solved tree', write }).catch((e) => toast(e, 'error'));
  }
  async function openSaved() {
    const path = await openDialog({ kind: 'postflop' });
    if (!path) return;
    try { await routeOpen(path, 'postflop', openTree); } catch (e) { toast(e, 'error'); }
  }
  /** What the opened file, or the storage the spot is held in, has to say beside its accuracy (`r`: the answer shown). */
  function fileSays(r) {
    // (The last solve's note is with the results shown: gone where a nodelock or Re-solve got to the accuracy.)
    return fileNotes({ ...solveInfo, storage_note: r?.storage_note ?? solveInfo?.storage_note, last_iterate_note: r?.last_iterate_note });
  }
  /** Resolves to whether the page keeps what it has now: the file, or the solve it could not replace. */
  async function openTree(path, kind) {
    if (job) { toast(WAIT); return true; }
    setStatus(`Opening ${path}…`);
    try {
      let study = false;
      const opened = await run('postflop_load', { file: path }).catch(async (error) => {
        // Too large here, but its strategies fit (the server names the argument).
        if (error.code !== 'memory' || error.field !== 'contents') throw error;
        setStatus();
        study = await dialog({ title: 'This file does not fit in memory', body: [h('p', null, error.plain), h('p', null, 'Its strategies fit. Opened to study, it cannot be solved further; the file stays as it is.')], buttons: [['Cancel', null], ['Open to study', true, 'primary']] });
        return study ? run('postflop_load', { file: path, contents: 'strategy' }) : null;
      });
      if (!opened) return false;
      letSolveGo('postflop.job');
      // A file is shown in its own chips, one at 0.5 / 1 in big blinds. (It came in the unit on screen until now.)
      const came = arrived(opened.spot);
      showIn({ amounts: (opened.spot?.big_blind ?? 1) === 1 ? 'bb' : 'chips' }, opened.spot);
      reUnit(opened, came);
      ladderReset();
      letGo();
      handle = opened.handle;
      solveInfo = opened;
      accEl.hidden = true; // the spot before's
      store.set('postflop.handle', handle);
      holders.hold(`spot:${handle}`);
      // Nothing of the spot shown before stays: its accuracy line, its before and after of a nodelock, its trust levels.
      lockCompare = null;
      trustState = { level: 1, points: [], on: false, hero: null };
      clearProblem(formErr, formBody);
      showAccuracy(null);
      const spot = { oop: 'OOP', ip: 'IP', big_blind: opened.spot?.big_blind ?? 1, model: opened.spot?.equity && opened.spot.equity.model !== 'chip_ev' ? 'icm' : 'chip', pot: opened.spot?.pot ?? opened.pot, stack: opened.spot?.stack ?? opened.stack, board: opened.board, file: path };
      store.set('postflop.solvedArgs', null);
      store.set('postflop.solvedSpot', spot);
      stale.clear();
      solveTick++;
      locks.reset();
      readLocks();
      recent.add({ path, kind: 'postflop', format: path.split('.').pop() });
      treeFile = /\.theta$/i.test(path) && !study ? path : null;
      treeAuto = null;
      markTree(false);
      if (opened.spot) {
        // How the tree was built (also off where no two suits are alike), not a setting: it would stay for the next spots.
        delete opened.spot.isomorphic;
        const { fields, note } = solveSpotFields(opened.spot, 1, undefined, opened.inputs?.tree);
        ruleTyped = null;
        startOver(formBody);
        f = spotForm(f, { ...fields, ...targetFields(opened.target) });
        store.set('postflop.form', f);
        wasAsked('postflop.form');
        drawForm();
        // The players' seats where the file says them; and the form as the file fills it is the solved spot, to say when it is edited.
        if (!f.posGuess) store.set('postflop.solvedSpot', { ...spot, oop: f.oopPos, ip: f.ipPos });
        if (!note) { const asked = formNow(); store.set('postflop.solvedArgs', asked); stale.solved(asked, asked); }
        if (note) toast(`The form was set up in ${note}.`);
      }
      history.length = 0;
      await go('r:0');
      if (simOn) showSims('r:0');
      // (The Sims screen keeps them under "Solved with".)
      for (const note of fileSays(opened)) toast(`${note[0].toUpperCase()}${note.slice(1)}.`);
      return true;
    } catch (error) { toast(error, 'error'); return false; } finally { setStatus(); }
  }

  /** The open spot read from the server again, at `p`: the page opened again, or its amounts wanted in the other unit. */
  async function shownAgain(p) {
    const sp = store.get('postflop.solvedSpot', null) || {};
    showIn(f, { big_blind: sp.big_blind, equity: sp.model === 'icm' ? { model: 'icm' } : null });
    const n = await run('postflop_node', { handle, line: 'r:0' });
    const kept = keptSolve(n);
    if (!kept) throw new Error('another spot');
    solveInfo = { ...kept, ...n.results, board: n.board };
    if (solveInfo.accuracy) showAccuracy(solveInfo, store.get('postflop.solvedArgs', null));
    readLocks();
    await go(p);
  }
  /** The switch "bb / Chips": what is on screen of the open spot follows it. (A solve that runs is shown in it when it is there.) */
  function shownNow() {
    if (job) { showIn(f, { ...viewNow(), big_blind: viewNow().big, equity: viewNow().payouts ? { model: 'icm' } : null }); return; }
    if (!handle) return;
    solveTick++; // (views kept in the other unit)
    ladderReset();
    lockCompare = null;
    if (lastReport) lastReport = { ...lastReport, turn: undefined, river: undefined }; // (read from the tree again)
    shownAgain(path).then(() => { if (simOn && handle) showSims(sims?.node?.path || store.get('postflop.simPath', 'r:0')); }).catch((e) => toast(e, 'error'));
  }

  function back() { if (history.length > 1) go(history[history.length - 2].path); }

  /** Trainer at this decision, with the hands the study filter leaves. */
  function quiz() {
    if (!node || node.type !== 'decision') { toast('Go to a decision to quiz yourself.'); return; }
    const at = node;
    openQuiz(at, path, () => node === at, (hand) => study.matches(hand));
  }
  /** Trainer at the decision `at`, postflop_node's answer for `line`: hands dealt from the range of the player to act. `still`: it is the one on screen. */
  async function openQuiz(at, line, still, keep = () => true) {
    const asked = { ...at, hands: worthOf(at.hands || [], await run('postflop_exploit', { handle, line }).catch(() => null)) };
    const model = (await run('postflop_locks', { handle }).catch(() => null))?.model;
    if (!still()) return;
    const deco = decoOf(at);
    const steps = line.split(':').slice(2); // (After "r:0".)
    const where = `${nameOf(at.player)} on ${at.board}${steps.length ? ` after ${steps.join(' ')}` : ''}`;
    openTrainer({ title: `Quiz: ${where}`, deal: () => postflopDeal(asked, deco, keep), unit: at.ev_units === 'payout' ? '$' : amountUnit(), board: at.board, fixed: !!at.locked || (!!model && model.player === at.player) });
  }

  /** The spot of the form without its board: what a flop report solves on every flop. */
  function reportSpot() {
    let args;
    try { args = argsOf(); } catch (e) { if (e.field !== 'board') throw e; args = argsOf({ noBoard: true }); }
    const { board, ...spot } = args;
    void board;
    asksAnte(f);
    return spot;
  }
  /** The flop report: on the Sims screen of the solved spot, else on its own page; `classic` opens the report dialog
   *  (settings, best size, compare, CSV, Insights). */
  async function flopReport(classic = false) {
    if (!await foldsKnown()) return;
    let spot;
    try { spot = reportSpot(); } catch (e) { toast(e, 'error'); return; }
    if (classic) { showReport(spot); return; }
    reportPage((r) => r.showFlop(null, null, 'first'));
  }
  /** Shows a report: on the Sims screen when a spot is solved, else on the report page. */
  function reportPage(fn, { own = false } = {}) {
    if (handle && !own) {
      if (!sims || simsHandle !== handle || sims.solveTick !== solveTick || simHost.hidden) showSims(sims?.node?.path || store.get('postflop.simPath', 'r:0'));
      fn(reports);
      return;
    }
    const sp = store.get('postflop.solvedSpot', null) || {};
    const spot = lastReport?.request?.spot || lastReport?.flop?.spot || {};
    reports?.dispose();
    reports = reportsFor(null, { pos: { oop: sp.oop || f.oopPos || 'OOP', ip: sp.ip || f.ipPos || 'IP' }, info: { pot: Number(spot.pot ?? f.pot), stack: Number(spot.stack ?? f.stack), board: '' }, model: spot.model?.kind === 'icm' || sp.model === 'icm' ? 'icm' : 'chip' });
    el.hidden = true;
    simHost.hidden = true;
    rpHost.hidden = false;
    setCrumbs(['Postflop', '#/postflop'], ['Report']);
    fn(reports);
  }
  /** The reports on screen changed (a flop report finished, a turn or river report was read): another page of them starts with these. */
  function noteReports(st) {
    lastReport = { flop: st.flop || lastReport?.flop || null, request: st.request || lastReport?.request || null, turn: st.turn, river: st.river };
  }

  let lastReport = null; // { flop, request, turn, river }: the report on screen (reports are not saved to files: docs/reference/reports-parked.md)
  function showReport(spot) {
    reportHooks({
      onReport: (r, request) => {
        if (r.partial || r.cancelled) return;
        lastReport = { ...(lastReport || {}), flop: r, request };
        reports?.setFlop(r, request);
      },
    });
    openReport({ spot, onUnit: () => reports?.redraw(), pos: { oop: f.oopPos, ip: f.ipPos }, onPick: (flop) => { f.board = flop; save(); drawForm(); toast(`Board ${flop}: solve it for the full tree`); } });
  }
  // The tree on screen: its file (opened, or saved exact), its autosave in the Sims folder, and whether it changed since.
  let treeFile = null;
  let treeAuto = null;
  function markTree(dirty) { desktop.mark('postflop', !!dirty && !!handle); desktop.refreshMenu(); }
  /** The desktop app saves every finished solve into the Sims folder (files.js autosave); the same file after Exact. */
  async function autosaveTree() {
    markTree(true);
    const h0 = handle;
    if (!h0 || !desktop.isDesktop()) return;
    const board = String(solveInfo?.board || f.board || '').replace(/\s+/g, '');
    const p = await autosave({ kind: 'postflop', name: `Postflop ${board}`.trim(), path: treeAuto, write: (path) => run('postflop_save', { handle: h0, save: path, overwrite: true }) });
    if (!p || handle !== h0) return;
    treeAuto = p;
    if (!treeFile) treeFile = p;
    markTree(false);
  }
  /** Save (⌘S): into the tree's .theta file when it has one, else Save As. */
  async function saveInPlace() {
    if (!handle || job) { await saveTree(); return; }
    if (!treeFile) { await saveTree(); return; }
    try {
      await run('postflop_save', { handle, save: treeFile, overwrite: true });
      recent.add({ path: treeFile, kind: 'postflop', format: 'theta' });
      markTree(false);
      toast(`Saved ${treeFile}`);
    } catch (e) { toast(e, 'error'); }
  }
  const fileActions = {
    save: saveInPlace, saveAs: () => saveTree(),
    state: () => ({ save: !!handle && !job }),
  };

  function exportCsv(rows, deco) {
    const head = ['hand', 'weight', 'equity', 'ev', 'eqr', ...deco.map((a) => a.label)];
    const lines = [head.join(',')].concat(rows.map((x) => [x.hand, x.weight, x.equity, x.ev, x.eqr, ...deco.map((a) => x.strategy?.[a.index])].map((v) => (v == null ? '' : typeof v === 'number' ? Number(v.toFixed(5)) : `"${String(v).replace(/"/g, '""')}"`)).join(',')));
    const blob = new Blob([lines.join('\n') + '\n'], { type: 'text/csv' });
    const a = h('a', { href: URL.createObjectURL(blob), download: `theta-${(node.board || 'node').replace(/\s+/g, '')}-${path.replace(/:/g, '_')}.csv` });
    document.body.append(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }

  function stepCard(dir) {
    // At a node right after a card: the previous/next card at the same chance node.
    const i = history.length - 1;
    const prev = history[i - 1];
    if (!prev || prev.node.type !== 'chance') return false;
    const cards = prev.node.cards || [];
    const cur = path.split(':').pop();
    const j = cards.indexOf(cur);
    if (j < 0) return false;
    const next = cards[(j + dir + cards.length) % cards.length];
    history.length = i;
    go(`${prev.path}:${next}`);
    return true;
  }

  function onKey(e) {
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') { startSolve(); return true; }
    // In the desktop app ⌘S / ⌘O are the File menu's (fileActions).
    if (!desktop.isDesktop() && (e.metaKey || e.ctrlKey) && !e.altKey && (e.key === 's' || e.key === 'S')) { saveTree(); return true; }
    if (!desktop.isDesktop() && (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && (e.key === 'o' || e.key === 'O')) { openSaved(); return true; }
    if (e.key === 'Escape' && !trustDrop.hidden) { toggleTrustDrop(false); return true; }
    const tg = e.target;
    const typing = tg && (tg.tagName === 'INPUT' || tg.tagName === 'TEXTAREA' || tg.tagName === 'SELECT');
    if ((e.metaKey || e.ctrlKey) && !e.altKey && (e.key === 'z' || e.key === 'Z') && !typing && handle) {
      if (e.shiftKey) locks.redo(); else locks.undo();
      return true;
    }
    if (e.key === 'Escape' && job) { job.cancel(); return true; }
    const t = e.target;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.tagName === 'CANVAS')) return false;
    if (e.metaKey || e.ctrlKey || e.altKey || !node) return false;
    if (/^[1-9]$/.test(e.key) && node.type === 'decision') {
      const a = decoOf(node)[Number(e.key) - 1];
      if (a) { go(`${path}:${a.token}`); return true; }
    }
    if (e.key === 'Backspace') { back(); return true; }
    if (e.key === 'Home') { go('r:0'); return true; }
    if (e.key === 'l' && node.type === 'decision') { doLock({}); return true; }
    if (e.key === 'n' && node.type === 'decision') { openPanel(decoOf(node)); return true; }
    if (e.key === 'q' && node.type === 'decision') { quiz(); return true; }
    if (e.key === 'v' && node.type === 'decision') { pair.toggle(); return true; }
    if (e.key === 'b' && node.type === 'decision') { setView(view === 'best' ? 'solved' : 'best'); return true; }
    if (e.key === 'w' && node.type === 'decision') { setView(view === 'why' ? 'solved' : 'why'); return true; }
    if (e.key === 'x' && node.type === 'decision') { setView(view === 'ladder' ? 'solved' : 'ladder'); return true; }
    if (e.key === 'ArrowLeft') return stepCard(-1);
    if (e.key === 'ArrowRight') return stepCard(1);
    return false;
  }

  drawForm();
  memoryCheck();
  // A spot solved before (this server, this browser): show it again.
  const saved = store.get('postflop.handle', null);
  const asked = pendingOpenEntry('postflop');
  const runs = store.get('postflop.job', null);
  const goOn = async () => {
    if (runs?.id != null) { emptyState(); if (await followSolve(runs)) return; }
    showSaved();
  };
  if (asked) openTree(asked.path, asked.as).then((opened) => { if (!opened) goOn(); });
  else goOn();
  function showSaved() {
    if (!saved) { emptyState(); return; }
    handle = saved;
    holders.hold(`spot:${handle}`);
    stale.solved(store.get('postflop.solvedArgs', null), formNow());
    shownAgain('r:0').then(() => { if (simOn && handle) showSims(store.get('postflop.simPath', 'r:0')); }).catch(() => { handle = null; emptyState(); });
  }
  // A file for this page while it is on screen (files.js routeOpen without the page's own handler).
  const onPending = () => { const a = pendingOpenEntry('postflop'); if (a) openTree(a.path, a.as); };
  window.addEventListener('theta-pending-open', onPending);

  // The Sims screen's keys first; the page's ⌘ / Ctrl keys (Solve, Save, Open, undo / redo of locks) work there too.
  const pageKey = (e) => (!simHost.hidden && sims ? sims.onKey(e) || ((e.metaKey || e.ctrlKey) && onKey(e)) : onKey(e));
  return { el: page, onKey: pageKey, openPath: (p, kind) => openTree(p, kind), fileActions, dispose: () => { left = true; watched?.leave(); clearTimeout(memTimer); window.removeEventListener('theta-pending-open', onPending); sims?.dispose(); setAmountUnit(); setStatus(); } };
}

// ---------- helpers ----------

function boardEls(board) { return boardCards(board).map((c) => cardEl(c, true)); }

function classOfHand(hand) {
  const c = canonCombo(hand);
  const a = RANKS.indexOf(c[0]);
  const b = RANKS.indexOf(c[2]);
  if (a === b) return 14 * a;
  return c[1] === c[3] ? 13 * a + b : 13 * b + a;
}

/** Pio's 1326 index of a hand "AhKd" (card = rank * 4 + suit, suits c d h s; higher card first). */
function pioIndex(hand) {
  const card = (c) => '23456789TJQKA'.indexOf(c[0].toUpperCase()) * 4 + 'cdhs'.indexOf(c[1].toLowerCase());
  let a = card(hand.slice(0, 2));
  let b = card(hand.slice(2, 4));
  if (b > a) [a, b] = [b, a];
  return (a * (a - 1)) / 2 + b;
}

/**
 * Fills each hand's and each grid cell's EV and equity from the players' 1326 rows when the node
 * report left them out (the server drops a row that has a hand without a value, e.g. blocked).
 */
function enrichNode(n) {
  if (n.type !== 'decision') return n;
  const me = n.player === 'OOP' ? n.players?.oop : n.players?.ip;
  const ev = me?.hand_ev;
  const eq = me?.hand_equity;
  const eqr = me?.hand_eqr;
  if (!Array.isArray(ev) && !Array.isArray(eq)) return n;
  const sums = new Map();
  for (const x of n.hands || []) {
    const i = pioIndex(x.hand);
    if (x.ev == null && ev?.[i] != null) x.ev = ev[i];
    if (x.equity == null && eq?.[i] != null) x.equity = eq[i];
    if (x.eqr == null && eqr?.[i] != null) x.eqr = eqr[i];
    const k = CLASS_NAMES[classOfHand(x.hand)];
    const s = sums.get(k) || { w: 0, ev: 0, evw: 0, eq: 0, eqw: 0 };
    const d = dealtOf(x);
    if (x.ev != null) { s.ev += d * x.ev; s.evw += d; }
    if (x.equity != null) { s.eq += d * x.equity; s.eqw += d; }
    sums.set(k, s);
  }
  for (const [k, c] of Object.entries(n.grid || {})) {
    const s = sums.get(k);
    if (!s) continue;
    if (c.ev == null && s.evw > 0) c.ev = s.ev / s.evw;
    if (c.equity == null && s.eqw > 0) c.equity = s.eq / s.eqw;
  }
  return n;
}

function shortLabel(l) { return l.replace(/\s*\(\d+%\)/, ''); }

/**
 * The tree's memory without building it (postflop_solve estimate_only): `mb` in full precision, `storage` and `storageMb` in the
 * storage the solve takes, which is what has to fit (postflopform.js, treeSize and treeFits).
 */
export async function treeMemory(request) {
  // The size does not depend on the payouts, and the models that play the next hands are slow to set up.
  const { memory_mb: limitMb, ...args } = request;
  if (['fgs', 'continuation'].includes(args.equity?.model)) { delete args.equity; delete args.table; }
  const mb = (await run('postflop_solve', { ...args, mode: 'default', storage: 'f32', estimate_only: true })).estimate.memory_bytes / 1e6;
  let availableMb = 0;
  try {
    const s = await fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json());
    availableMb = (s?.memory?.available || 0) / 1e6;
  } catch { /* unknown */ }
  if (limitMb) availableMb = availableMb ? Math.min(availableMb, limitMb) : limitMb;
  // A storage of its own, or a big tree: what the solve will use (storage auto: f32, else 16bit, else compact by the memory limit).
  let e = null;
  if (chosenStorage(args.storage) || mb > 1000 || (availableMb && mb > availableMb * 0.5)) {
    try {
      e = (await run('postflop_solve', { ...args, ...(limitMb ? { memory_mb: limitMb } : {}), estimate_only: true })).estimate;
    } catch { /* f32 */ }
  }
  return { mb, availableMb, ...treeSize(mb, e, args.storage) };
}

function fmtMb(mb) { if (mb < 1) return '< 1 MB'; return mb >= 1000 ? `${fmt.num(mb / 1000, 1)} GB` : `${fmt.num(mb, 0)} MB`; }
