// theta app, the Postflop page: the spot form: board, ranges, sizes, accuracy, and the memory its tree needs. (postflop.js puts the parts on the page.)
import { APP, SOLVER } from '../defaults.js';
import { CHANGED, staleWatch } from '../stale.js';
import { h, clear, fmt, field, num, select, segmented, toast, store, handoff, runJob, showProblem, named, replace } from '../ui.js';
import { argumentsOf } from '../refusals.js';
import { Problem } from '../problem.js';
import { settings, stopRule, studyMode } from '../settings.js';
import { STOP_RULES } from '../stoprule.js';
import { DEFAULT_FORM, againArgs, typeHow, SRP_SIZES, freshForm, spotForm, capOf, limitArgs, foldArgs, movePositions, takeRange, treeFits } from '../postflopform.js';
import { POSITIONS } from '../positions.js';
import { payoutSection } from '../payoutform.js';
import { cashGame } from '../cashgames.js';
import { hasMinBet, keptAnte, sayBlinds, takeGame, unitText } from '../amounts.js';
import { amountField, amountInput, amountSwitch } from '../amountswitch.js';
import { boardCards } from '../boardtext.js';
import { boardPicker, rangeInput } from '../spotparts.js';
import { askFolds, bunchingSection, playersField } from '../bunchingform.js';
import { advancedSection } from '../advanced.js';
import { betsArg } from '../betsizes.js';
import { betSizeFields, SIZES_HELP } from '../betsizeform.js';
import { sendSettings } from '../advancedmodel.js';
import { GROUPS, POSTFLOP_SETTINGS } from '../postflopsettings.js';
import { defaultAccuracyPct, defaultMaxIterations } from '../simsmodel.js';
import { treeMemory, fmtMb } from './common.js';

/** Bet-size presets (% of the pot; "a" all-in). One or two sizes keep trees small. */
const SIZE_PRESETS = {
  // Memory on Kh7d2c, 6 bb pot, 97 bb behind, the default ranges (about 60% of hands each).
  srp: { title: 'Single-raised pot', text: 'Flop 33%, turn 66%, river 75% or all-in; raises all-in; bet + 1 raise. ≈ 0.75 GB at 100 bb.', ...SRP_SIZES },
  srpRaise: { title: 'SRP, flop raise 60%', text: 'As single-raised pot with a 60% flop raise. ≈ 1.3 GB at 100 bb.', bets: { flop: ['33', '60'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2 },
  srp2: { title: 'SRP, two flop sizes', text: 'Flop 33% and 75%. ≈ 1.3 GB at 100 bb.', bets: { flop: ['33,75', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2 },
  threebet: { title: '3-bet pot', text: 'Low SPR: flop 25%, turn 50%, river all-in; raises all-in.', bets: { flop: ['25', 'a'], turn: ['50', 'a'], river: ['a', 'a'] }, cap: 2 },
  simple: { title: 'Simple', text: 'One size a street, raises all-in: the smallest tree (≈ 0.3 GB at 100 bb).', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['a', 'a'] }, cap: 2 },
};

export function createSetup(onScreen, pageParts) {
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
  let accIn = null, itersIn = null;
  const save = () => { store.set('postflop.form', f); memoryCheck(); advanced?.refresh(); if (accIn) accIn.placeholder = String(defaultAccuracyPct(f.board)); if (itersIn) itersIn.placeholder = String(defaultMaxIterations(f.board)); };

  const formBody = h('div', { class: 'pane-body' });
  const formErr = h('div', { class: 'err', role: 'alert', hidden: true });
  const memEl = h('span', { class: 'small muted' });
  const estEl = h('p', { class: 'small muted', hidden: true });
  const estBtn = h('button', { type: 'button', class: 'btn ghost sm', title: 'Build the tree and time a few iterations: memory, time and threads before solving' }, 'Estimate time');
  estBtn.addEventListener('click', () => estimateTime());
  // The result on screen against the form (stale.js): marked when the spot was edited after the solve. Logic only
  // (the page root's data-stale and this line); the redesign styles it.
  const staleEl = h('p', { class: 'small err', role: 'status', hidden: true }, CHANGED);
  const stale = staleWatch('postflop_solve', (v) => { staleEl.hidden = !v; if (pageParts.sims.el) pageParts.sims.el.dataset.stale = v ? 'true' : 'false'; });
  const formNow = () => { try { return argsOf(); } catch { return null; } };
  const spotPane = h('aside', { class: 'pane pane-l', 'aria-label': 'Spot' },
    h('div', { class: 'pane-head' }, h('h2', null, 'Spot'), h('span', { class: 'row', style: { gap: '2px' } },
      h('button', { type: 'button', class: 'btn ghost sm pf-to-sims', title: 'The solved spot on the Sims screen: the strip of decisions, the grid and its panels', onclick: () => pageParts.sims.showSims(pageParts.sims.sims?.node?.path || store.get('postflop.simPath', 'r:0')) }, 'Sims screen'),
      h('a', { class: 'btn ghost sm', href: '#/multiway', title: 'A pot with three or four players' }, '3-way'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Choose the bet and raise sizes of this spot automatically from a rich menu', onclick: () => {
        try { store.set('postflop.form', argumentsOf(formBody, () => f)); } catch (e) { formError(e); return; }
        location.hash = '#/autosizing';
      } }, 'Auto sizes'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Spots solved ahead of time (overnight) so a tournament break answers them at once', onclick: () => pageParts.solving.openPacks() }, 'Packs…'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Solve this spot on many flops with a small tree: c-bet frequency and size by flop texture', onclick: () => pageParts.sims.flopReport() }, 'Flop report…'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Open a saved file (.theta); a preflop hand (.hrcz, .hrcv) opens on the Preflop page', onclick: () => pageParts.files.openSaved() }, 'Open…'))),
    formBody,
    h('div', { class: 'solve-bar' }, formErr, h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, memEl, estBtn), estEl, pageParts.solving.pb.el, h('div', { class: 'row' }, pageParts.solving.solveBtn, pageParts.solving.stopBtn), pageParts.solving.accEl, staleEl));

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
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, `Pot and stacks (${unitText(f)})`), amountSwitch({ f, save, redraw: drawForm, shownNow: pageParts.files.shownNow }),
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
  /** Work on the open spot goes by numbers of the form: it fails while one of them cannot be read. `build` makes its arguments. */
  const byTheForm = (build) => argumentsOf(formBody, build);

  return {
    accuracyOf,
    again,
    argsOf,
    byTheForm,
    drawForm,
    foldsKnown,
    formBody,
    formErr,
    formError,
    formNow,
    get f() { return f; },
    set f(next) { f = next; },
    get memInfo() { return memInfo; },
    set memInfo(next) { memInfo = next; },
    get memTimer() { return memTimer; },
    get ruleTyped() { return ruleTyped; },
    set ruleTyped(next) { ruleTyped = next; },
    memoryCheck,
    save,
    spotPane,
    stale,
  };
}
