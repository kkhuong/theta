// theta app: 3-way (and 4-way) postflop spots (#/multiway, "3-way" on the Postflop page): the form on the left, the solved
// spot on the Sims screen (simscreen.js). Model: multiwaymodel.js; settings: multiwaysettings.js; payouts, seats, bunching
// and the Advanced section are the 2-way page's (payoutform.js, bunchingform.js, advanced.js).
//
// API: postflop_solve_multiway (a job) with `save` into the work folder; every decision on screen is read from that file by
// its line (postflop_load_multiway): the server keeps no open 3-way spot. Save… writes the file where the user wants it.
import { qualityNote, solvingOnNote } from './qualitynote.js';
import { APP, SOLVER } from './defaults.js';
import { run, fs, jobs, splitPath, newWorkFile, holders, letGo } from './api.js';
import { h, clear, fmt, listField, field, num, text, select, button, progressBar, toast, dialog, store, handoff, runJob, watchJob, showProblem, clearProblem, named, replace } from './ui.js';
import { argumentsOf, numberOf, startOver } from './refusals.js';
import { setCrumbs, setStatus } from './main.js';
import { saveDialog, openDialog, routeOpen, pendingOpenEntry, recent } from './files.js';
import * as desktop from './desktop.js';
import { boardPicker, rangeInput } from './spotparts.js';
import { payoutSection } from './payoutform.js';
import { askFolds, bunchingSection, playersField } from './bunchingform.js';
import { advancedSection } from './advanced.js';
import { asksAnte, isTournament } from './payouts.js';
import { Problem, asProblem, isOffline } from './problem.js';
import { numbersIn } from './typed.js';
import { CHANGED } from './stale.js';
import { asking, letSolveGo, notSolved, WAIT, wasAsked } from './formandsolve.js';
import { POSITIONS, seatOf } from './positions.js';
import { bunchingLabel, movePositions, takeRange } from './postflopform.js';
import { betSizeFields, SIZES_HELP } from './betsizeform.js';
import { MULTIWAY_SETTINGS, GROUPS } from './multiwaysettings.js';
import { usedList, saidLines, sayInPassing } from './usedsettings.js';
import { answerSays, fileHolds, payoutsText, smallestBet } from './usedmodel.js';
import * as M from './multiwaymodel.js';
import { createSimScreen, evText, handPanel } from './simscreen.js';
import { arrived, reUnit, viewNow, viewed } from './answerunit.js';
import { cashGame } from './cashgames.js';
import { keptAnte, keptList, showIn, shownList, takeGame, unitText } from './amounts.js';
import { amountField, amountSwitch } from './amountswitch.js';
import { bb, isCard, setAmountUnit, stripCards } from './simsmodel.js';
import { openRangeEditor } from './editor.js';
import { readRange } from './rangetext.js';
import { comboRangeText } from './range.js';

const mb = (x) => (x >= 1000 ? `${fmt.num(x / 1000, 1)} GB` : x < 1 ? '< 1 MB' : `${fmt.num(x, 0)} MB`);

export function multiwayPage() {
  const saved = store.get('multiway.form', null);
  let f = saved ? M.settle({ ...structuredClone(M.DEFAULT_FORM), ...keptAnte(saved) }) : M.freshForm();
  const given = handoff.multiway;
  handoff.multiway = null;
  if (given) {
    f = M.spotForm(f, given.fields);
    store.set('multiway.form', f);
    setTimeout(() => toast(`${f.live.join(', ')} after ${given.where}. ${given.note ? `Set up in ${given.note}. ` : ''}Pick a flop.`), 50);
  }
  let job = null;
  let solving = null; // the question of `job`, as text; null: it goes on with the solved one
  let watched = null; // the `job` that is the solve itself: the page that is opened next follows it
  let left = false; // another page is shown: a solve goes on, and is followed by the page that is opened next
  let solved = null; // { result, args, file, ctx, asked: the form's request of this spot as text, question: the same of a solve made here }

  // ---------- the form ----------
  const formBody = h('div', { class: 'pane-body' });
  const formErr = h('p', { class: 'err', role: 'alert', hidden: true });
  const sizeEl = h('span', { class: 'small muted', role: 'status' });
  const accEl = h('div', { class: 'acc-line small', role: 'status', hidden: true });
  const staleEl = h('p', { class: 'small err', role: 'status', hidden: true }, CHANGED);
  const pb = progressBar();
  pb.el.hidden = true;
  const solveBtn = button('Solve', () => solve(), { kind: 'primary', keys: '⌘↵' });
  const stopBtn = button('Stop', () => job?.cancel(), { ico: 'stop' });
  stopBtn.hidden = true;
  const toSims = h('button', { type: 'button', class: 'btn ghost sm', title: 'The solved spot on the Sims screen', onclick: () => showSims() }, 'Sims screen');
  const pane = h('aside', { class: 'pane pane-l', 'aria-label': 'Spot' },
    h('div', { class: 'pane-head' }, h('h2', null, '3-way spot'), h('span', { class: 'row', style: { gap: '2px' } }, toSims,
      h('a', { class: 'btn ghost sm', href: '#/postflop', title: 'A pot with two players' }, '2-way'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Open a saved 3-way spot (.theta)', onclick: () => openSaved() }, 'Open…'),
      h('button', { type: 'button', class: 'btn ghost sm', onclick: () => saveAs() }, 'Save…'))),
    formBody,
    h('div', { class: 'solve-bar' }, formErr, sizeEl, pb.el, h('div', { class: 'row' }, solveBtn, stopBtn), accEl, staleEl));
  const middle = h('section', { class: 'center', 'aria-label': 'Result' });
  const setup = h('div', { class: 'study mw-setup' }, pane, middle);
  const simHost = h('div', { class: 'sm-host', hidden: true });
  const el = h('div', { class: 'pf-page' }, setup, simHost);

  const formError = (e) => showProblem(formErr, e, formBody);
  const save = () => { store.set('multiway.form', f); estimate(); advanced.refresh(); stale(); };
  const redraw = () => { M.settle(f); store.set('multiway.form', f); drawForm(); estimate(); stale(); };
  const advanced = advancedSection({ id: 'multiway', settings: MULTIWAY_SETTINGS, groups: GROUPS, form: () => f, onChange: (k, v) => { f[k] = v; save(); } });
  const request = () => argumentsOf(formBody, () => M.requestOf(f));
  const now = () => { try { return JSON.stringify(request()); } catch { return null; } };
  /** The solve that runs, or the one shown, against the form. */
  function stale() {
    const asked = job ? solving : solved?.asked;
    staleEl.hidden = !asked || asked === now();
  }

  function playersSection() {
    const tournament = isTournament(f);
    const rows = f.players.map((p, i) => h('div', { class: 'mw-player', 'data-arg': `players players.${i}` },
      h('div', { class: 'row' },
        field(`${['Acts first', 'Second', 'Third', 'Fourth'][i]}${p.name ? `: ${p.name}` : ''}`, select(POSITIONS.map((x) => [x, x]), p.pos, (v) => { movePlayer(p, v); }, { label: `Position of player ${i + 1}` })),
        tournament ? null : amountField(f, 'Stack behind', p.stack, (v) => { change(() => { p.stack = v; }); }, { needs: true, min: 0, step: 0.5, key: `stack ${numberOf(p)}`, label: `Stack of the ${p.pos}` }),
        tournament || M.allInBefore(f) ? amountField(f, 'Put in before', p.put, (v) => { p.put = v ?? ''; save(); }, { min: 0, step: 0.5, key: `put in ${numberOf(p)}`, label: `Put in before the flop by the ${p.pos}`, placeholder: 'not said', title: tournament ? 'For bounties and the next hands: the stack at the start of the hand. Say it for every player or for none: for none, equal shares of the pot are taken' : 'A player who is all-in wins of each other player at most what he put in himself: the rest is a side pot of the others' }) : null),
      rangeInput(p, 'range', M.nameOf(p), save, (src) => { M.moving(f, () => takeRange(f, p, src)); redraw(); }, `players.${i}.range`)));
    const count = select([[3, '3 players'], [4, '4 players']], f.players.length, (v) => {
      if (Number(v) === 4 && f.players.length === 3) {
        const free = POSITIONS.find((x) => !f.live.includes(x) && seatOf(x, isTournament(f) ? numbersIn(f.table).length : 8, f.deadSb) >= 0);
        f.players.push({ ...structuredClone(f.players.at(-1)), pos: free, name: undefined, put: '' });
      } else f.players.length = Number(v);
      M.settle(f);
      movePositions(f);
      redraw();
    }, { label: 'Players in the pot' });
    // Who can win which pot goes by what everybody put in, the folded players too.
    const early = M.allInBefore(f) ? h('div', { class: 'row', 'data-arg': 'folded_invested seats.dead_sb' },
      field(`Folded players put in (${unitText(f)})`, listField(text(shownList(f, f.foldedPut), { mono: true, label: `What folded players put in before the flop (${unitText(f)})`, onInput: (v) => { f.foldedPut = keptList(f, v); save(); } })), 'one number each, without the blinds'),
      tournament ? null : h('label', { class: 'check', title: 'Nobody posted the small blind this hand' }, h('input', { type: 'checkbox', checked: !!f.deadSb, onchange: (e) => { f.deadSb = e.target.checked; save(); } }), 'Dead small blind')) : null;
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Players in the pot', count),
      f.players.length === 4 ? h('p', { class: 'small muted' }, 'Four players: much slower than three.') : null, rows, playersField({ f, save, redraw }), early);
  }
  /** Another position for a player: two that would share one swap. The table's stacks stay with the seats. */
  function movePlayer(p, pos) {
    const other = f.players.find((x) => x !== p && x.pos === pos);
    M.moving(f, () => { if (other) other.pos = p.pos; p.pos = pos; });
    M.settle(f);
    movePositions(f);
    redraw();
  }

  function sizesSection() {
    return h('div', { class: 'sec', 'data-arg': 'bets' }, h('div', { class: 'sec-t' }, 'Bet sizes'), betSizeFields(f.bets, { onChange: save }),
      field('Bets + raises a street', num(f.cap, { min: 1, step: 1, label: 'Bets and raises a street', onInput: (v) => { f.cap = v; save(); } })),
      h('p', { class: 'small faint' }, `${SIZES_HELP} Three players make every size far dearer than in a 2-way tree: one size a street is a good start.`));
  }

  function locksSection() {
    if (!f.locks.length) return null;
    return h('div', { class: 'sec', 'data-arg': 'locks' }, h('div', { class: 'sec-t' }, 'Nodelocks'), f.locks.map((l, i) => h('div', { class: 'row', style: { alignItems: 'center' } },
      h('span', { class: 'small mono', style: { flex: 1 } }, `${l.player} ${l.line ? `after ${l.line}` : 'first decision'}`), button('Remove', () => { f.locks.splice(i, 1); redraw(); }, { kind: 'ghost sm' }))));
  }

  /** The pot or the stacks change: the charts' depth goes along (postflopform.js). */
  function change(edit) {
    edit();
    save();
    drawBunching();
  }
  // Drawn again on its own, so the field being typed in keeps the focus.
  let bunchEl = null;
  function drawBunching() {
    const next = bunchingSection({ f, save, redraw, multiway: true });
    if (bunchEl?.isConnected) replace(bunchEl, next);
    bunchEl = next;
    return next;
  }

  function drawForm() {
    clear(formBody, h('div', { 'data-arg': 'board' }, boardPicker(f, save)), amountSwitch({ f, save, redraw, shownNow }), playersSection(),
      h('div', { class: 'sec', 'data-arg': 'pot' }, amountField(f, 'Pot', f.pot, (v) => { change(() => { f.pot = v; }); }, { needs: true, above: 0, step: 0.5, label: 'Pot' })),
      drawBunching(), sizesSection(), locksSection(),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Rake and model'),
        field('Cash game preset', select([['', 'None'], ['wa-1-3', 'Washington $1-$3'], ['wa-3-5-10', 'Washington $3-$5-$10']], f.cash, (v) => { f.cash = v; takeGame(f, cashGame(v), 'roundTo'); redraw(); })),
        h('div', { class: 'grid2' }, field('Rake (%)', num(f.rake, { min: 0, placeholder: cashGame(f.cash) ? String(cashGame(f.cash).rake.fraction * 100) : null, onInput: (v) => { f.rake = v ?? ''; save(); } })), amountField(f, 'Rake cap', f.rakeCap, (v) => { f.rakeCap = v ?? ''; save(); }, { min: 0, placeholder: cashGame(f.cash)?.rake.cap })),
        payoutSection({ f, save: () => change(() => M.settle(f)), redraw, models: M.MODELS, target: false })),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t', title: 'How much any one player could still gain by changing alone' }, 'Accuracy'),
        h('div', { class: 'grid3' }, field('% of pot', num(f.accuracy, { min: 0.001, step: 0.1, placeholder: isTournament(f) ? 'not used' : String(SOLVER.multiway.accuracy), disabled: isTournament(f), label: 'Accuracy', onInput: (v) => { f.accuracy = v ?? ''; save(); } }), isTournament(f) ? 'tournament payouts: all iterations are run' : null),
          field('Max iterations', num(f.iterations, { int: true, min: 1, step: 100, placeholder: String(SOLVER.multiway.iterations), label: 'Max iterations', onInput: (v) => { f.iterations = v ?? ''; save(); } })),
          field('Threads', num(f.threads, { min: 0, step: 1, label: 'Threads', onInput: (v) => { f.threads = v ?? 0; save(); } }), '0 = all'))),
      advanced.el);
    advanced.refresh();
  }

  // ---------- size and time before the solve ----------
  let timer = null;
  let size = null;
  let sizeAsked = 0; // the newest question: an older one that is answered later says nothing
  function estimate() {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const mine = ++sizeAsked;
      const answer = await (async () => sizeOf(request()))().catch(() => null);
      if (mine !== sizeAsked) return;
      size = answer;
      sizeEl.textContent = size ? sizeText(size) : '';
      sizeEl.className = `small ${size && !size.fits_in_memory ? 'err' : 'muted'}`;
    }, 500);
  }
  /** The tree's size: counted, nothing allocated; the payouts and folds do not change it. */
  function sizeOf(args) {
    const { equity: _, bunching: __, seats: _____, table_stacks: ___, ante: ____, ante_type: ______, ...a } = args;
    return run('postflop_solve_multiway', { ...a, players: a.players.map(({ seat: s, invested: i, ...p }) => { void s; void i; return p; }), estimate_only: true });
  }
  const sizeText = (e) => `Tree ≈ ${mb(e.compressed ? e.memory_mb_compressed : e.memory_mb)}, up to about ${fmt.time(Math.max(1, e.est_seconds))}${e.fits_in_memory ? '' : `: more than the ${mb(e.memory_limit_mb)} allowed`}`;

  // ---------- solving ----------
  function busy(on) {
    if (left) return; // (The top bar is another page's.)
    solveBtn.disabled = on;
    stopBtn.hidden = !on;
    pb.el.hidden = !on;
    if (!on) setStatus();
  }

  async function solve() {
    if (job) return;
    clearProblem(formErr, formBody);
    let args;
    try { args = request(); asksAnte(f); } catch (error) { formError(error); return; }
    const before = JSON.stringify([f.folded, f.bunching, f.live]);
    if (!await askFolds(f) || job) return;
    if (JSON.stringify([f.folded, f.bunching, f.live]) !== before) redraw();
    try { args = request(); } catch (error) { formError(error); return; }
    try {
      const size = await sizeOf(args);
      if (!size.fits_in_memory || size.est_seconds > 300) {
        const ok = await dialog({ title: size.fits_in_memory ? 'This will take a while' : 'This tree does not fit in memory', body: h('p', null, `${sizeText(size)}. ${size.fits_in_memory ? 'It may stop earlier, at the accuracy.' : 'Use fewer sizes, a lower cap, narrower ranges, or start on a later street.'}`), buttons: size.fits_in_memory ? [['Cancel', null], ['Solve', true, 'primary']] : [['Close', null, 'primary']] });
        if (!ok) return;
      }
    } catch { /* the solve itself says what is wrong */ }
    busy(true);
    pb.set(null, 'Building the tree…');
    try {
      const file = await newWorkFile();
      const started = Date.now();
      solving = JSON.stringify(args);
      store.set('multiway.form', f);
      const taken = asking('multiway.form');
      job = runJob('postflop_solve_multiway', { ...args, detail_depth: 1, hand_evs: true, save: file }, (report) => progress(report, started));
      job.taken.then(taken);
      job.id.then((id) => store.set('multiway.job', { id, own: true }));
      watched = job;
      if (left) job.leave();
      await solveDone(args, file);
    } catch (error) { formError(error); busy(false); }
  }
  /** A solve the server has already, begun by this page before a reload or by another tab. */
  async function followSolve({ id, own = false, asked = null }) {
    try {
      const { operation, arguments: { detail_depth: _d, hand_evs: _h, save: file, ...args } } = await jobs.asked(id);
      if (operation !== 'postflop_solve_multiway' || !file) throw new Error('another job');
      const { started = Date.now() } = (await jobs.list()).find((listed) => listed.kind === 'job' && listed.id === id) ?? {};
      if (job || left) return true;
      // (`own`: the form of this tab is the one it began from. Else it is another tab's spot.)
      if (!own) {
        const { fields, note } = M.requestFields(args);
        f = M.spotForm(f, { ...fields, amounts: f.amounts });
        store.set('multiway.form', f);
        wasAsked('multiway.form');
        if (note) toast(`The form was set up without everything: ${note}.`);
        else asked = now(); // (the same question, in the form's words)
      }
      solving = asked ?? JSON.stringify(args);
      store.set('multiway.job', { id, own: true, asked: solving });
      drawForm();
      showSetup();
      busy(true);
      pb.set(null, 'Solving…');
      job = watched = watchJob('postflop_solve_multiway', id, (report) => progress(report, started));
      stale();
      solveDone(args, file);
      return true;
    } catch (error) { if (left) return true; formError(error); if (!isOffline(error)) store.set('multiway.job', null); return false; }
  }
  function progress(report, started_ms) {
    if (left) return;
    const gain_pct_of_pot = report.exploitability_pct ?? report.max_gain_pct_pot;
    const standing = `${report.status && gain_pct_of_pot == null ? `${report.status} ` : ''}${gain_pct_of_pot != null ? `${fmt.share(gain_pct_of_pot)} of the pot, ` : ''}${report.iterations != null ? `${fmt.num(report.iterations, 0)} it, ` : ''}${fmt.time((Date.now() - started_ms) / 1000)}`;
    pb.set(report.fraction ?? null, standing);
    setStatus(h('span', { class: 'small muted' }, `3-way ${standing}`));
  }
  /** Waits for the solve `job` and shows it. */
  async function solveDone(args, file) {
    const question = JSON.stringify(args);
    let goes_on = false; // the server does not answer; it may still solve
    try {
      const result = await job.promise;
      if (left) return;
      forget();
      open(result, args, file, question, solving);
      showSims();
      sayInPassing(answerSays(result));
    } catch (error) {
      formError(error);
      goes_on = isOffline(error);
      if (!goes_on) notSolved('multiway.form');
    } finally {
      if (!left) {
        if (!goes_on) store.set('multiway.job', null);
        job = null;
        busy(false);
        stale();
      }
    }
  }
  /** The work file of the solve before goes: a copy made with Save… stays. */
  function forget() {
    if (!solved?.work) return;
    letGo(`file:${solved.file}`).catch(() => {});
  }

  function open(result, args, file, question = null, asked = question) {
    // A cached answer points at the file it was written to then; read from the one just asked for when it is there.
    // (The answer came in the unit on screen until now, by the blinds of its own question: api.js.)
    const came = arrived(args);
    showIn(f, args);
    reUnit(result, came);
    solved = { result, args, file: result.saved?.file || file, work: !!question, question, asked, unit: viewed(), ctx: ctxOf(args) };
    store.set('multiway.last', { file: solved.file, args, question, asked });
    if (solved.work) holders.hold(`file:${solved.file}`);
    sims = null;
    const rough = bunchingLabel({ run: { bunching: result.bunching } })?.warning;
    clear(accEl, qualityNote(result.quality), h('span', null, `Solved: ${M.gainsText(result)}`), usedBox(), rough ? h('p', { class: 'small warn-text', role: 'status' }, `${rough[0].toUpperCase()}${rough.slice(1)}.`) : null, saidLines(answerSays(result)));
    accEl.hidden = false;
    stale();
    drawMiddle();
  }

  /** What the screen knows of the spot, in the unit on screen. */
  function ctxOf(args) {
    const { per } = viewNow();
    return { board: args.board, pot: args.pot / per, players: args.players.map((p) => ({ pos: p.name, stack: p.stack / per })), locks: args.locks || [] };
  }
  /** The switch "bb / Chips": what is on screen of the solved spot follows it. */
  function shownNow() {
    if (!solved) return;
    showIn(f, solved.args);
    reUnit(solved.result, solved.unit);
    Object.assign(solved, { unit: viewed(), ctx: ctxOf(solved.args) });
    sims?.dispose?.();
    sims = null;
    drawMiddle();
  }

  /** What the solve really used, for "Solved with". */
  function used() {
    const { result: r, args } = solved;
    const rows = [['Accuracy', `${M.gainsText(r)}${r.iterations ? `, ${fmt.num(r.iterations, 0)} iterations` : ''}`, 'No equilibrium is guaranteed with three players: this is how far each one is from his best answer to the others']];
    for (const w of answerSays(r)) rows.push(['Note', w.text, '', w.serious]);
    rows.push(['Payouts', payoutsText(args.equity, args.table_stacks ? { table_stacks: args.table_stacks } : {}, 1, args), '']);
    const b = bunchingLabel({ run: { bunching: r.bunching } });
    if (b) rows.push(['Bunching', r.bunching?.method === 'none' ? 'Off' : 'On, marginal', b.tip]);
    // An answer that does not say it (a file, one kept from before): nothing is claimed.
    if (r.run?.device) rows.push(['Solved on', r.run.device === 'gpu' ? 'GPU' : 'CPU', r.run.device_note || '']);
    rows.push(['Storage', `${r.compressed ? '16-bit' : '32-bit'}, ${mb(r.memory_mb)}`, '']);
    if (r.smallest_bet) rows.push(smallestBet(r.smallest_bet));
    if (r.algorithm && r.algorithm !== 'dcfr') rows.push(['Algorithm', r.algorithm.toUpperCase(), '']);
    if (args.locks?.length) rows.push(['Nodelocks', args.locks.map((l) => `${l.player} ${l.line || 'first decision'}`).join(', '), '']);
    return rows;
  }
  const usedBox = () => h('details', { class: 'used' }, h('summary', null, 'Solved with'), usedList(used(), false));

  function drawMiddle() {
    toSims.hidden = !solved;
    if (!solved) {
      clear(middle, h('div', { class: 'empty' }, h('h3', null, `${f.players.length === 4 ? 'Four' : 'Three'} players see the flop`), h('ol', null, h('li', null, 'Pick the board, the players\' positions, stacks and ranges, and the pot.'),
        h('li', null, 'One bet size a street keeps the tree small. A river takes a second, a turn seconds to minutes, a flop minutes to hours.'), h('li', null, 'Solve. The result opens on the Sims screen.'))));
      return;
    }
    clear(middle, h('div', { class: 'empty' }, h('h3', null, 'Solved'), usedList(used(), true), h('p', { class: 'row' }, button('Sims screen', () => showSims(), { kind: 'primary', idle: true }), button('Solve further…', () => further(), { title: 'More iterations on this solution, or a lower target' }))));
  }

  /** More iterations on the solved spot: the saved game goes on (postflop_load_multiway). */
  async function further() {
    if (!solved || job) return;
    if (fileHolds(solved.result)) { toast('Opened to study: this file has the strategies only, nothing to solve further from. Press Solve: it is solved again from the start.'); return; }
    const its = num(APP.furtherIterations, { int: true, min: 1, step: 100, label: 'More iterations' });
    const target = num('', { min: 0.01, step: 0.1, label: 'Target', placeholder: 'as before' });
    const ok = await dialog({ title: 'Solve further', body: h('div', { class: 'grid2' }, field('More iterations, at most', its), field('Stop at (% of the pot)', target)), buttons: [['Cancel', null], ['Solve', true, 'primary']] });
    if (ok) await solveFurther(its.value, target.value);
  }

  /** At most so many iterations more, down to `target` (% of the pot; blank: as before). */
  async function solveFurther(iterations, target) {
    const old = solved;
    let ask;
    try { ask = M.furtherArgs(old.file, iterations, target, old.args?.device); } catch (error) { toast(error, 'error'); return; }
    solving = old.asked;
    busy(true);
    pb.set(null, 'Reading the solution…');
    try {
      const file = await newWorkFile();
      job = runJob('postflop_load_multiway', { ...ask, detail_depth: 1, hand_evs: true, save: file }, (report) => pb.set(report.fraction ?? null, report.status || (report.iterations != null ? `${fmt.num(report.iterations, 0)} it` : '')));
      sims?.refresh();
      const result = await job.promise;
      forget();
      open(result, old.args, file, old.question, old.asked);
      if (!old.question) { solved.work = true; holders.hold(`file:${solved.file}`); }
    } catch (error) { formError(error); } finally { job = null; busy(false); }
  }

  // ---------- reading decisions from the file ----------
  const cache = new Map();
  let wanted = [];
  /** The report of a line: read together with the others asked for in the same moment. */
  function report(path) {
    if (cache.has(path)) return cache.get(path);
    const p = new Promise((resolve, reject) => {
      wanted.push({ path, resolve, reject });
      if (wanted.length === 1) setTimeout(readWanted, 0);
    });
    cache.set(path, p);
    p.catch(() => cache.delete(path));
    return p;
  }
  async function readWanted() {
    const list = wanted;
    wanted = [];
    try {
      const r = await run('postflop_load_multiway', { file: solved.file, lines: list.map((x) => x.path), detail_depth: 0 });
      for (const x of list) { const l = r.lines.find((y) => y.path === x.path); if (l) x.resolve(l); else x.reject(new Error(`No decision at ${x.path}.`)); }
    } catch (e) { for (const x of list) x.reject(e); }
  }

  let sims = null;
  function screen() {
    cache.clear();
    const { result: r, args, ctx } = solved;
    const root = r.nodes?.find((n) => n.path === '');
    if (root?.strategy) cache.set('', Promise.resolve(root));
    const money = args.equity && args.equity.model !== 'chip_ev';
    const ev = evText(money ? '' : 'bb');
    /** As the note says would help. Under payouts the accuracy is no share of the pot: as many iterations as it had. */
    const solveOn = async (todo) => {
      const path = sims.node?.path || '';
      const before = solved;
      await solveFurther(Math.max(args.iterations || 0, SOLVER.multiway.iterations), money ? '' : todo.accuracy);
      // (What went wrong stands beside the form.)
      if (solved === before) showSetup(); else showSims(path);
    };
    const adapter = {
      note: (node) => (job ? solvingOnNote(() => job?.cancel()) : node?.type === 'decision' ? qualityNote(node.raw.quality || r.quality, { help: fileHolds(r) ? null : solveOn }) : null),
      // The 3-way solver gives a hand's EV, not its equity, and none per action.
      views: ['ev', 'strategy'],
      root: () => '',
      child: (path, token) => M.joinSteps([...M.stepsOf(path), isCard(token) ? `/${token}` : token]),
      stepOf: (path) => (M.stepsOf(path).at(-1) || '').replace('/', '') || null,
      prefixes: (path) => { const s = M.stepsOf(path); return ['', ...s.map((_, i) => M.joinSteps(s.slice(0, i + 1)))]; },
      node: async (path) => M.multiwayNode(await report(path), ctx),
      strip: (line, cur) => stripCards(line.map((s) => (s.node.type === 'chance' ? { ...s, pot: s.node.pot } : s)), { cur }),
      spot: () => ({
        title: `${ctx.players.map((p) => p.pos).join(' vs ')}`, sub: [['Pot', bb(ctx.pot)], ['Board', String(args.board)]], sub2: solved.work ? '' : splitPath(solved.file).name,
        tag: money ? 'ICM' : 'cEV', tagTip: payoutsText(args.equity, { table_stacks: args.table_stacks }, 1, args), bunching: bunchingLabel({ run: { bunching: r.bunching } }),
        used: () => dialog({ title: 'Solved with', body: usedList(used(), true), width: 460 }),
      }),
      edit: () => showSetup(),
      save: saveAs,
      cardTools: (n) => (n?.type === 'decision' ? [{ label: 'Nodelock', title: 'Give this decision your own frequencies and solve again', run: () => nodelock(n) }] : []),
      panels: [
        { id: 'hand', title: 'Hand', column: 'side', draw: (c) => handPanel(c, { ev, equity: false, actionEv: false }) },
        { id: 'players', title: 'Players', column: 'mid', when: (n) => n.type === 'decision', draw: (c) => playersPanel(c.node, ev) },
      ],
    };
    sims = createSimScreen(adapter);
    sims.of = solved;
    clear(simHost, sims.el);
    return sims;
  }

  /** Every player at this decision: what is left, the range that is here, the EV; and what he could gain alone. */
  function playersPanel(n, ev) {
    const { result: r, ctx } = solved;
    return h('div', null, h('div', { class: 'sm-ph' }, h('h2', null, 'Players'), h('span', { class: 'sm-psub' }, 'EV since the first decision')),
      h('table', { class: 'sm-tbl' }, h('thead', null, h('tr', null, ['Player', 'Behind', 'Combos', 'EV', 'Gain'].map((t, i) => h('th', { title: i === 4 ? 'At the first decision: what this player would win by changing alone, the others as solved' : null }, t)))),
        h('tbody', null, ctx.players.map((p, i) => {
          const v = n.values[`p${i}`];
          const g = r.players?.[i];
          return h('tr', { class: v.folded ? 'sm-zero' : '' }, h('td', null, h('b', null, p.pos), n.actorKey === `p${i}` ? ' acts' : v.folded ? ' folded' : ''), h('td', { 'data-num': n.behind[`p${i}`], 'data-unit': 'bb' }, bb(n.behind[`p${i}`])), h('td', null, v.combos == null ? '–' : fmt.combos(v.combos)), h('td', { 'data-num': v.ev, 'data-unit': ev(0).replace('0.00', '') }, v.ev == null ? '–' : ev(v.ev)),
            h('td', { 'data-num': g && g.best_response_gain_pct_pot == null ? g.best_response_gain : null }, g ? (g.best_response_gain_pct_pot != null ? `${g.best_response_gain_pct_pot.toPrecision(2)} %` : fmt.num(g.best_response_gain, 4)) : '–'));
        }))));
  }

  /** Nodelock a decision: a range per action, as solved to begin with; then the whole spot is solved again. */
  async function nodelock(n) {
    const here = n.path;
    const was = f.locks.find((l) => l.line === here);
    const played = was?.strategy;
    const start = M.strategyRanges(n);
    const inputs = n.actions.map((a) => {
      const input = text(played?.[a.token] ?? start[a.token], { mono: true, label: `${a.label}: hands` });
      const edit = button('Edit', async () => {
        const p = await readRange(input.value || 'AA:0');
        const w = await openRangeEditor({ title: `${n.actor}: ${a.label}`, initial: p.combos });
        if (w) input.value = comboRangeText(w, 'pio');
      }, { kind: 'sm' });
      return { a, input, el: named(`strategy.${a.token}`, h('div', { class: 'row', style: { alignItems: 'end' } }, field(a.label, input), edit)) };
    });
    const strategy = {};
    /** Every range as it is typed is read before the dialog closes. */
    const readAll = async (what) => {
      if (what !== 'on') return;
      for (const { a, input } of inputs) {
        const t = input.value.trim();
        if (!t) { delete strategy[a.token]; continue; }
        try { await readRange(t); } catch (e) { throw new Problem(`${a.label}: ${asProblem(e).plain}`, { ...asProblem(e), field: `strategy.${a.token}` }); }
        strategy[a.token] = t;
      }
      if (!Object.keys(strategy).length) throw new Problem('No hands are given for any action.', { fix: 'Enter a range for one, or cancel.' });
    };
    const go = await dialog({
      accept: readAll,
      title: `Nodelock ${n.actor}`, width: 620, dirty: () => inputs.some((x) => x.input.value !== (played?.[x.a.token] ?? start[x.a.token])),
      body: [h('p', { class: 'small muted' }, 'The hands that take each action, with weights ("AK:0.5"). A hand in several is split in proportion; a hand in none is solved as before. The whole spot is solved again.'),
        solved.asked !== now() ? h('p', { class: 'small warn-text' }, 'The form was changed since this solve. A nodelock belongs to the spot that was solved: the form goes back to it, without your changes.') : null, inputs.map((x) => x.el)],
      buttons: [['Cancel', null], ...(was ? [['Remove the nodelock', 'off']] : []), ['Nodelock and solve', 'on', 'primary']],
    });
    if (!go) return;
    // The form is the solved spot's: a nodelock belongs to its tree.
    if (solved.asked !== now()) startOver(formBody), f = M.spotForm(f, { ...M.requestFields(solved.args).fields, amounts: f.amounts });
    f.locks = f.locks.filter((l) => l.line !== here);
    if (go === 'on') f.locks.push({ line: n.path, player: n.actor, strategy });
    redraw();
    showSetup();
    await solve();
    if (sims && solved) sims.open(n.path).catch(() => {});
  }

  function showSims(path = '') {
    if (!solved) { toast('Solve the spot first, or open a saved one.'); return; }
    if (sims?.of !== solved) screen();
    setup.hidden = true;
    simHost.hidden = false;
    setCrumbs(['Postflop', '#/postflop'], ['3-way'], [String(solved.args.board)]);
    sims.open(path).catch((error) => toast(error, 'error'));
  }
  function showSetup() { simHost.hidden = true; setup.hidden = false; setCrumbs(['Postflop', '#/postflop'], ['3-way']); drawMiddle(); }

  // ---------- files ----------
  async function saveAs() {
    if (!solved) { toast('Solve or open a spot first.'); return; }
    const write = async (target) => {
      const r = await run('postflop_load_multiway', { file: solved.file, detail_depth: 0, save: target.path, overwrite: target.overwrite, ...(target.precision ? { save_precision: target.precision } : {}) });
      recent.add({ path: target.path, kind: 'multiway', format: 'theta' });
      toast(`Saved ${r.saved?.file || target.path}${r.saved?.bytes ? ` (${(r.saved.bytes / 1e6).toFixed(1)} MB)` : ''}`);
    };
    await saveDialog({ kind: 'multiway', name: `postflop/3way-${String(solved.args.board).replace(/\s+/g, '')}`, title: 'Save the 3-way spot', write }).catch((e) => toast(e, 'error'));
  }
  async function openSaved() {
    const path = await openDialog({ kind: 'multiway' });
    if (path) try { await routeOpen(path, 'multiway', openFile); } catch (e) { toast(e, 'error'); }
  }
  async function openFile(path) {
    if (job) { toast(WAIT); return true; }
    setStatus(`Opening ${path}…`);
    try {
      const opened = await run('postflop_load_multiway', { file: path, detail_depth: 1, hand_evs: true });
      const { fields, note } = M.requestFields(opened.spot);
      startOver(formBody);
      f = M.spotForm(f, fields);
      store.set('multiway.form', f);
      wasAsked('multiway.form');
      letSolveGo('multiway.job');
      drawForm();
      forget();
      open(opened, opened.spot, path, null, note ? null : now());
      recent.add({ path, kind: 'multiway', format: 'theta' });
      if (note) toast(`The form was set up without everything: ${note}.`);
      showSims();
      sayInPassing(answerSays(opened));
      return true;
    } catch (error) { toast(error, 'error'); return false; } finally { setStatus(); }
  }

  drawForm();
  drawMiddle();
  setCrumbs(['Postflop', '#/postflop'], ['3-way']);
  estimate();
  const pending = pendingOpenEntry('multiway');
  const onPending = () => { const p = pendingOpenEntry('multiway'); if (p) openFile(p.path); };
  window.addEventListener('theta-pending-open', onPending);

  function onKey(e) {
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') { e.preventDefault(); solve(); return true; }
    if (e.key === 'Escape' && job) { job.cancel(); return true; }
    if (!desktop.isDesktop() && (e.metaKey || e.ctrlKey) && !e.altKey && e.key.toLowerCase() === 's') { saveAs(); return true; }
    if (!simHost.hidden) return sims?.onKey(e);
    return false;
  }
  const runs = store.get('multiway.job', null);
  const goOn = async () => { if (runs?.id == null || !await followSolve(runs)) await restore(); };
  if (pending) openFile(pending.path).then((opened) => { if (!opened) goOn(); });
  else if (!given) goOn();
  /** Back on the page: the last solve is read from its file again (the solve stays until the next one). */
  async function restore() {
    const last = store.get('multiway.last', null);
    if (!last?.file) return;
    // Said before the file is read: another window may be letting it go just now.
    const own = last.question ? `file:${last.file}` : null;
    if (own) await holders.hold(own);
    try {
      await fs.stat(last.file);
      const opened = await run('postflop_load_multiway', { file: last.file, detail_depth: 1, hand_evs: true });
      if (!solved && !job) open(opened, last.args, last.file, last.question, last.asked ?? last.question);
      else if (own && solved?.file !== last.file) letGo(own).catch(() => {});
    } catch {
      if (own) holders.release(own);
      if (store.get('multiway.last', null)?.file === last.file) store.set('multiway.last', null);
    }
  }
  return { el, onKey, dispose() { left = true; watched?.leave(); setStatus(); setAmountUnit(); clearTimeout(timer); window.removeEventListener('theta-pending-open', onPending); sims?.dispose?.(); } };
}
