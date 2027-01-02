// theta app: the preflop spot form (tournament or cash): presets, the table and its stacks,
// antes, payouts / ICM / FGS / satellite, bounties, the tree; and the spot it stands for (the nash
// arguments through spot.js / cash.js). The preflop page owns solving and the browser.
//
//   const form = createSpotForm({ onChange })   onChange() after every edit (saved already)
//   form.kindSeg            the Tournament / Cash switch (the page puts it above the form)
//   form.el                 the form's body; form.draw(extra) redraws it, extra() returns nodes appended
//   form.kind, form.tForm, form.cForm, form.current()  the forms (current() = the one shown)
//   form.labels()           seat labels of the current form
//   await form.memoryArgs() nash arguments for preflop_memory (engine monte_carlo for full trees)
//   await form.spot()       the spot to solve { kind, name, form, args, engine, iterations, targetCi, seats, bb, model }
//   form.summaryOf(spot)    one line: players, stacks, ante, model, tree
//   form.openSpot(kind, f)  fill the form from a file's setup: f a form, or { nash, name } (nash arguments)
//   form.save(), form.setKind(k), form.quickToFull(nash, name)   for the tournament setup (simstourney.js)
//
// What is rarely changed folds away (More table settings, MTT stacks, Engine, Betting tree), so the
// form opens as short as before. A spot handed over in `handoff.spot` ({ nash, name, kind? }, from the
// Import page or a review) fills the form when it is created.

import { APP, SOLVER, UNTIL_SETTLED, UNTIL_SETTLED_HELP } from './defaults.js';
import { run } from './api.js';
import { PRESETS, defaultForm, applyPreset, spotOf, anteKind, anteModeOf, changeAnte, changeAnteMode, changeModel, keptForm, playsOn, formLabels, bubbleOf, capSettings, contextOfForm, isMilestone, tableOnly, typicalPayouts, payoutsOf, CHIPS, toBb } from './spot.js';
import { seatLabels } from './positions.js';
import { CASH_PRESETS, defaultCashForm, argsOf as cashArgsOf, contextOfForm as cashContext, ADVANCED_FIELDS, seatSizes } from './cash.js';
import { capField } from './cashgames.js';
import { h, clear, fmt, field, listField, num, text, select, segmented, button, toast, dialog, store, handoff, kv, named } from './ui.js';
import { argumentsOf, checked, startOver } from './refusals.js';
import { popupMenu } from './menu.js';
import { whyNotReadBy } from './problem.js';
import { listText, prizesIn, RAISE_SIZES, readSizes } from './typed.js';
import { settings } from './settings.js';
import { bettingSection, defaultBet, setBetFrom } from './treeform.js';
import { mttSection } from './mttstacks.js';
import { moreFrom } from './preflopsettings.js';
import { preflopAdvanced } from './preflopadvanced.js';
import { pickStructure, loadStructureFile, saveStructureAs } from './structpick.js';
import { quickForm, quickSpot } from './tourneyform.js';
import { contextOfForm as quickContext, defaultQuick, formFromSpotFile, resizeTable, sbFieldState } from './tourney.js';

const MODELS = [['chip', 'Chip EV'], ['icm', 'ICM'], ['fgs', 'FGS'], ['satellite', 'Satellite'], ['continuation', 'Continuation']];
const MODEL_TOPIC = { chip: 'chipev', icm: 'icm', fgs: 'fgs', satellite: 'satellite' };
const MAX_PLAYERS = 10;
const DEALS = [[UNTIL_SETTLED, 'Until it has settled'], [1_000_000, '1M'], [2_000_000, '2M'], [10_000_000, '10M'], [50_000_000, '50M'], [200_000_000, '200M']];

/** A "?" that opens the Help page at a topic (Studio's learn topics). */
export function helpLink(topic, what = 'this') {
  return h('a', { class: 'help-q', href: `#/help?topic=${topic}`, title: `Explain ${what}`, 'aria-label': `Explain ${what}` }, '?');
}

const sec = (title, ...children) => h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, ...[].concat(title)), ...children);
const more = (title, note, open, ...children) => h('details', { class: 'sec-more', open: !!open }, h('summary', null, title, note ? h('span', { class: 'small faint' }, ` ${note}`) : null), h('div', { class: 'sec-more-b' }, ...children));
/** What "until it has settled" means, above the number of hands. */
const settledHelp = () => h('p', { class: 'small faint' }, UNTIL_SETTLED_HELP);
const check = (label, checked, onChange, title) => h('label', { class: 'check', title: title || null }, h('input', { type: 'checkbox', checked: !!checked, onchange: (e) => onChange(e.target.checked) }), label);
/** The splash pot field (a tooltip, no prose): bb in a tournament, $ in a cash game. */
const splashField = (f, unit, onChange) => h('label', { class: 'fld', title: 'Splash pot: money the card room adds to the pot before the deal. Nobody pays it; the winner of the hand takes it, a walk included. Raked with the pot.' }, h('span', { class: 'fld-l' }, `Splash (${unit})`),
  num(f.splash || '', { min: 0, step: unit === 'bb' ? 0.5 : 1, label: 'Splash pot', placeholder: '0', onInput: (v) => { f.splash = v ?? 0; onChange(); } }));
/** The note beside "More table settings" (what is set inside), and its refresh while the section's fields change. */
const moreNote = (f) => [f.straddle !== 'off' && f.straddle ? `${f.straddle} straddle` : '', Number(f.splash) > 0 ? `splash ${fmt.num(Number(f.splash), 2)} bb` : '', f.movingButton ? 'moving button' : '', Number(f.chipBB) > 0 ? 'chips' : ''].filter(Boolean).join(', ');
function refreshMoreNote(f) {
  const d = [...document.querySelectorAll('details.sec-more')].find((x) => x.querySelector('summary')?.firstChild?.textContent === 'More table settings');
  if (!d) return;
  const summary = d.querySelector('summary');
  let note = summary.querySelector('span');
  const text = moreNote(f);
  if (!note) { note = h('span', { class: 'small faint' }); summary.append(note); }
  note.textContent = text ? ` ${text}` : '';
}
const between = (...c) => h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, ...c);

/** Marks a field with the API's name of what it sets (ui.js showProblem finds it). */
const argOf = (name, el) => { el.dataset.arg = name; return el; };

/** A tournament or cash form from nash arguments (a .json setup, an imported hand). */
export async function formFromArgs(kind, a, name = '') {
  const n = a.stacks.length;
  const bb = a.big_blind || 1;
  const eq = a.equity || { model: 'chip_ev' };
  const bet = defaultBet();
  await setBetFrom(bet, { tree: a.tree && a.tree.type !== 'push_fold' ? a.tree : null, postflop: a.postflop, abstraction: a.abstraction, max_active: a.max_active, check_nodes: a.check_nodes });
  if (kind === 'cash') {
    const f = { ...defaultCashForm(), preset: null, name: name || 'Cash game', players: n, stacks: a.stacks.map(Number), bb, sb: a.small_blind, stack: a.stacks[0], bet, more: moreFrom(a, { unit: '$', chips: 1 }) };
    f.thirdBlind = false;
    f.straddle = a.straddle === 'button' ? 'button' : a.straddle && a.straddle !== 'off';
    f.splash = Number(a.splash) || 0;
    if (eq.rake) { f.rake = eq.rake.fraction * 100; f.rakeCap = capField(eq.rake.cap); f.rakeType = eq.rake.type || 'full'; } else f.rake = 0;
    f.engine = a.engine === 'monte_carlo' ? 'full' : 'preflop';
    if (a.engine === 'monte_carlo' && a.iterations) f.deals = a.iterations;
    else if (a.iterations) f.iterations = a.iterations;
    if (a.tree?.type === 'general' && !bet.tree) bet.tree = 'general';
    return f;
  }
  const f = { ...defaultForm(), preset: null, name, players: n, stacks: a.stacks.map((s) => toBb(s, bb)), bounties: [], bet, more: moreFrom(a) };
  f.sb = toBb(a.small_blind, bb);
  f.ante = a.ante == null ? '' : toBb(a.ante, bb);
  f.anteMode = anteModeOf(a);
  f.bbAnteOrder = a.ante_type === 'bb_ante_first' ? 'ante_first' : 'blind_first';
  f.straddle = a.straddle || 'off';
  f.splash = toBb(a.splash, bb);
  f.skipSb = !!a.skip_sb;
  f.movingButton = !!a.moving_button;
  f.left = n;
  const payouts = eq.payouts || [];
  if (eq.model === 'chip_ev') f.model = 'chip';
  else if (eq.model === 'satellite') {
    f.model = 'satellite'; f.satSeats = eq.seats; f.satValue = eq.seat_value; f.satExtra = listText(eq.extra || []);
    if (eq.milestone) f.satTarget = Math.round((eq.milestone.target / bb) * 100) / 100;
  } else if (eq.model === 'continuation') {
    f.model = 'continuation'; f.payouts = listText(payouts); f.contPlayers = eq.players ?? ''; f.contSteps = eq.steps ?? ''; f.contPot = eq.max_active ?? '';
  }
  else if (eq.model === 'fgs') {
    f.model = 'fgs'; f.payouts = listText(payouts);
    if (eq.depth != null && !eq.depth_rules) { f.fgsAuto = false; f.fgsDepth = eq.depth; }
    if (eq.depth_3way != null) f.fgsDepth3 = eq.depth_3way;
    if (eq.next_level) f.nextLevel = { on: true, at: eq.next_level.at_depth, sb: eq.next_level.small_blind / bb, bb: eq.next_level.big_blind / bb, ante: eq.next_level.ante == null ? '' : eq.next_level.ante / bb, from: !(a.ante > 0) && eq.next_level.ante > 0 ? a.ante_type || '' : '' };
  } else { f.model = 'icm'; f.payouts = listText(payouts); }
  if (eq.other_stacks?.length) { f.mttMode = 'typed'; f.mttText = listText(eq.other_stacks.map((s) => toBb(s, bb)), '\n'); f.left = n + eq.other_stacks.length; }
  const b = eq.bounty;
  if (b?.type === 'knockout') { f.bountyMode = 'ko'; f.koAmount = b.amount; }
  if (b?.type === 'progressive') { f.bountyMode = 'pko'; f.bounties = [...b.bounties]; f.pkoFactor = (b.factor ?? 0.5) * 100; if (eq.other_bounty != null) f.otherBounty = eq.other_bounty; }
  f.engine = a.tree && a.tree.type !== 'push_fold' ? 'full' : 'pushfold';
  f.solver = a.engine === 'monte_carlo' ? 'monte_carlo' : a.engine === 'enumerated' && f.engine === 'full' ? 'enumerated' : 'auto';
  if (a.engine === 'monte_carlo' && a.iterations) f.deals = a.iterations;
  else if (a.iterations) f.iterations = a.iterations;
  return f;
}

export function createSpotForm({ onChange = () => {} } = {}) {
  let kind = store.get('preflop.kind', 'tournament');
  // BB ante order (2026-12-16): blind first became the default. A form stored before then holds the old default
  // 'ante_first' whether or not it was picked, so it is reset once to blind first.
  const storedT = store.get('preflop.tForm', {});
  if (!store.get('preflop.bbBlindFirst', false)) { delete storedT.bbAnteOrder; store.set('preflop.bbBlindFirst', true); }
  let tForm = { ...defaultForm(), ...keptForm(storedT) };
  let cForm = { ...defaultCashForm(), ...store.get('preflop.cForm', {}) };
  // The quick tournament form (tourneyform.js): payouts, field and table in one section.
  let qForm = { ...defaultQuick(), ...store.get('preflop.qForm', {}) };
  tForm.bet = { ...defaultBet(), ...(tForm.bet || {}) };
  cForm.bet = { ...defaultBet(), ...(cForm.bet || {}) };
  let extraFn = () => [];
  let advanced = null;
  const saveForms = () => { store.set('preflop.kind', kind); store.set('preflop.tForm', tForm); store.set('preflop.cForm', cForm); store.set('preflop.qForm', qForm); advanced?.refresh(); onChange(); };
  /** The Advanced section of a form (preflopsettings.js): its values are in `f.more`, only the changed ones. */
  const advancedOf = (f, context, units) => {
    f.more ??= {};
    advanced = preflopAdvanced({ more: () => f.more, context: () => context(f), units, onChange: () => saveForms(), quick: f === qForm });
    return h('div', { class: 'sec' }, advanced.el);
  };
  const formBody = h('div', { class: 'pane-body' });
  /** Where the form is drawn: here, and as the tournament set-up (simstourney.js), one of them at a time. */
  const places = [formBody];
  const kindSeg = segmented([['quick', 'Quick MTT'], ['tournament', 'Tournament'], ['cash', 'Cash']], kind, (v) => { if (v === kind) return; kind = v; saveForms(); startOver(formBody); drawForm(); }, { label: 'Game' });

  function drawForm(extra) {
    if (extra) extraFn = extra;
    const open = new Set([...formBody.querySelectorAll('details[open] > summary')].map((s) => s.firstChild?.textContent));
    if (kind === 'cash') drawCash();
    else if (kind === 'quick') drawQuick();
    else drawTournament();
    // Folding sections stay as the user left them across a redraw.
    for (const d of formBody.querySelectorAll('details')) { const t = d.querySelector(':scope > summary')?.firstChild?.textContent; if (t && open.has(t)) d.open = true; }
    formBody.append(...[].concat(extraFn() || []).filter(Boolean));
  }

  // ---------- the table ----------

  const labelsOf = (form) => (form === cForm ? seatLabels(form.players) : formLabels(form));

  function moveSeat(form, from, to) {
    if (to < 0 || to >= form.players || to === from) return;
    for (const key of ['stacks', 'bounties']) {
      if (!Array.isArray(form[key]) || form[key].length < form.players) continue;
      const [x] = form[key].splice(from, 1);
      form[key].splice(to, 0, x);
    }
  }
  function insertSeat(form, at, stack, bounty) {
    if (form.players >= MAX_PLAYERS) { toast(`At most ${MAX_PLAYERS} players.`); return; }
    form.stacks.splice(at, 0, stack);
    if (Array.isArray(form.bounties) && form.bounties.length) form.bounties.splice(at, 0, bounty ?? form.bounties[0] ?? 0);
    form.players += 1;
  }
  function removeSeat(form, at) {
    if (form.players <= 2) { toast('A hand needs at least 2 players.'); return; }
    form.stacks.splice(at, 1);
    if (Array.isArray(form.bounties)) form.bounties.splice(at, 1);
    form.players -= 1;
  }
  /** The button moves one seat on (→) or back (←): the stacks keep their players and change positions. */
  function rotate(form, dir) {
    for (const key of ['stacks', 'bounties']) {
      const a = form[key];
      if (!Array.isArray(a) || a.length < form.players) continue;
      if (dir > 0) a.push(a.shift()); else a.unshift(a.pop());
    }
  }
  const TITLES = [...Object.values(PRESETS), ...Object.values(CASH_PRESETS)].map((p) => p.title);
  /** A form that is no preset any more: its name goes too, unless a person typed one. */
  const edited = (form) => { form.preset = null; if (TITLES.includes(form.name)) form.name = ''; saveForms(); drawForm(); };

  function rowMenu(form, i, anchor) {
    const labels = labelsOf(form);
    popupMenu(anchor, [
      { label: 'Duplicate', run: () => { insertSeat(form, i + 1, form.stacks[i], form.bounties?.[i]); edited(form); } },
      { label: 'Delete', disabled: form.players <= 2, run: () => { removeSeat(form, i); edited(form); } },
      { sep: true },
      { label: 'Move up', disabled: i === 0, run: () => { moveSeat(form, i, i - 1); edited(form); } },
      { label: 'Move down', disabled: i === form.players - 1, run: () => { moveSeat(form, i, i + 1); edited(form); } },
      { label: 'Move to seat…', run: async () => {
        const sel = select(labels.map((l, k) => [k, l]), i, null, { label: 'Seat' });
        const ok = await dialog({ title: `Move ${labels[i]}'s stack`, body: field('To seat', sel), buttons: [['Cancel', null], ['Move', true, 'primary']] });
        if (ok) { moveSeat(form, i, Number(sel.value)); edited(form); }
      } },
    ]);
  }

  function seatsTable(form, { bounties = false, unit = 'bb' } = {}) {
    const labels = labelsOf(form);
    const cash = form === cForm;
    const chipBB = !cash && Number(form.chipBB) > 0 ? Number(form.chipBB) : 0;
    const factor = () => (Number(form.pkoFactor ?? 50)) / 100;
    const cols = ['Seat', `Stack (${unit})`];
    if (cash) cols.push('In BB');
    if (chipBB) cols.push('Chips');
    if (bounties) cols.push('Bounty', 'Paid at once');
    cols.push('');
    const rows = cols.map((c) => h('span', { class: 'hdr' }, c));
    labels.forEach((l, i) => {
      const bbCell = h('span', { class: 'num small faint' }, cash ? fmt.num(form.stacks[i] / (Number(form.bb) || 1), 1) : '');
      const chipsIn = chipBB ? num(Math.round(form.stacks[i] * chipBB), { min: 0, step: 1, label: `${l} stack in chips` }) : null;
      const stackIn = named(`stacks.${i}`, num(form.stacks[i], { needs: true, min: 0, step: cash ? 1 : 0.5, label: `${l} stack`, onInput: (v) => { form.stacks[i] = v; if (chipsIn) chipsIn.value = Math.round((v || 0) * chipBB); if (cash) bbCell.textContent = fmt.num((v || 0) / (Number(form.bb) || 1), 1); saveForms(); } }));
      chipsIn?.addEventListener('input', () => { form.stacks[i] = toBb(Number(chipsIn.value), chipBB); stackIn.value = form.stacks[i]; saveForms(); });
      rows.push(h('span', { class: 'seat-n' }, l), stackIn);
      if (cash) rows.push(bbCell);
      if (chipsIn) rows.push(chipsIn);
      if (bounties) {
        const paid = num(form.bounties?.[i] != null ? Math.round(form.bounties[i] * factor() * 100) / 100 : '', { min: 0, label: `${l} bounty paid at once (KO-P$)` });
        const total = num(form.bounties?.[i] ?? '', { min: 0, label: `${l} bounty (KO-T$)`, onInput: (v) => { form.bounties = form.bounties || []; form.bounties[i] = v; paid.value = v == null ? '' : Math.round(v * factor() * 100) / 100; saveForms(); } });
        paid.addEventListener('input', () => { if (paid.value === '' || !(factor() > 0)) return; form.bounties = form.bounties || []; form.bounties[i] = Math.round((Number(paid.value) / factor()) * 100) / 100; total.value = form.bounties[i]; saveForms(); });
        rows.push(total, paid);
      }
      const tools = h('button', { type: 'button', class: 'btn ghost sm icon-only seat-tools', 'aria-label': `${l}: seat tools`, title: 'Duplicate, delete, move', 'aria-haspopup': 'menu' }, '⋯');
      tools.addEventListener('click', () => rowMenu(form, i, tools));
      rows.push(tools);
    });
    return h('div', { class: 'seats st-seats', style: { gridTemplateColumns: `44px ${cols.slice(1, -1).map(() => '1fr').join(' ')} 28px` } }, rows);
  }

  function tableTools(form, fill) {
    const stacks = form.stacks.map(Number).filter((x) => x > 0);
    const total = stacks.reduce((a, b) => a + b, 0);
    const unit = form === cForm ? '$' : 'bb';
    const show = (x) => (unit === '$' ? fmt.money(x) : `${fmt.num(x, 1)} bb`);
    return [
      h('div', { class: 'row st-tools' },
        button('Add player', () => { insertSeat(form, form.players, fill); edited(form); }, { kind: 'ghost sm', disabled: form.players >= MAX_PLAYERS }),
        button('Button ←', () => { rotate(form, -1); edited(form); }, { kind: 'ghost sm', title: 'Move the button back one seat: each stack takes the position before' }),
        button('Button →', () => { rotate(form, 1); edited(form); }, { kind: 'ghost sm', title: 'Move the button on one seat: each stack takes the next position' }),
        button('Clear stacks', () => { form.stacks = form.stacks.map(() => null); edited(form); }, { kind: 'ghost sm' })),
      stacks.length ? h('p', { class: 'small faint st-sum' }, kv(['Average', show(total / stacks.length)], ['Shortest', show(Math.min(...stacks))], ['Biggest', show(Math.max(...stacks))], ['Total', show(total)])) : null,
    ];
  }

  function playersSelect(form, fill, label) {
    return select(Array.from({ length: MAX_PLAYERS - 1 }, (_, k) => [k + 2, `${k + 2} players`]), form.players, (v) => {
      form.stacks = resizeTable(form.stacks, Number(v), fill);
      if (Array.isArray(form.bounties) && form.bounties.length) form.bounties = resizeTable(form.bounties, Number(v), 0);
      form.players = form.stacks.length;
      edited(form);
    }, { label });
  }

  /** Fills stacks, blinds, antes, straddle and bounties from a pasted hand history (import_hands). */
  async function pasteHistory(form) {
    const area = h('textarea', { class: 'mono', rows: 10, spellcheck: 'false', placeholder: 'Paste one or more hands of a hand history here', 'aria-label': 'Hand history text' });
    Promise.resolve().then(() => navigator.clipboard?.readText?.()).then((t) => { if (t && /\n/.test(t) && !area.value) area.value = t; }, () => {});
    const ok = await dialog({ title: 'Fill the table from a hand history', dirty: true, body: [area, h('p', { class: 'small muted' }, 'Tournament hand histories of PokerStars, GG, Winamax, iPoker, 888, PartyPoker and others. Stacks, blinds, antes, straddle and bounties are filled; payouts stay as they are.')], buttons: [['Cancel', null], ['Read', true, 'primary']], width: 680 });
    if (!ok || !area.value.trim()) return;
    let hands;
    try { hands = (await run('import_hands', { text: area.value, include_text: true })).hands || []; } catch (e) { toast(e, 'error'); return; }
    if (!hands.length) { toast('No hand was recognised.', 'error'); return; }
    let hand = hands[0];
    if (hands.length > 1) {
      const sel = select(hands.map((x, i) => { const a = x.nash || x; return [i, `${x.id ?? `Hand ${i + 1}`}: ${(x.players || []).length} players, blinds ${a.small_blind}/${a.big_blind}${a.ante ? `, ante ${a.ante}` : ''}${x.hero_hand ? `, hero ${x.hero_hand}` : ''}`]; }), 0, null, { label: 'Hand' });
      const pick = await dialog({ title: `${hands.length} hands were read`, body: field('Use the hand', sel), buttons: [['Cancel', null], ['Use', true, 'primary']] });
      if (!pick) return;
      hand = hands[Number(sel.value)];
    }
    const a = hand.nash;
    if (!a) { toast(`This hand cannot be solved: ${hand.not_solvable || 'it has no stacks and blinds'}.`, 'error'); return; }
    const bb = a.big_blind || 1;
    form.players = a.stacks.length;
    if (form === cForm) {
      form.stacks = a.stacks.map(Number); form.bb = bb; form.sb = a.small_blind;
      form.straddle = a.straddle && a.straddle !== 'off' ? (a.straddle === 'button' ? 'button' : true) : false;
    } else {
      form.stacks = a.stacks.map((s) => toBb(s, bb));
      form.sb = toBb(a.small_blind, bb);
      changeAnte(form, () => {
        form.ante = a.ante == null ? '' : toBb(a.ante, bb);
        form.anteMode = anteModeOf(a);
        if (a.ante_type === 'bb_blind_first' || a.ante_type === 'bb_ante_first') form.bbAnteOrder = a.ante_type === 'bb_ante_first' ? 'ante_first' : 'blind_first';
      });
      form.straddle = a.straddle || 'off';
      form.skipSb = !!a.skip_sb;
      form.movingButton = !!a.moving_button;
      const bounties = a.equity?.bounty?.bounties || (Array.isArray(hand.bounties) ? hand.bounties : null);
      if (bounties?.length === form.players) { form.bounties = bounties.map(Number); form.bountyMode = 'pko'; } else if (Array.isArray(form.bounties)) form.bounties = form.bounties.slice(0, form.players);
      if (form.model !== 'chip' && form.left < form.players) form.left = form.players;
    }
    form.name = `Hand ${hand.id ?? ''}`.trim();
    form.history = hand.text || '';
    edited(form);
    toast(`Table filled from hand ${hand.id ?? ''}`);
  }

  // ---------- tournament ----------

  let depthSeq = 0;
  /** The FGS depth line: what the depth rules give for this many players (fgs_depth). */
  function depthNote(f) {
    const el = h('p', { class: 'small muted', 'aria-live': 'polite' });
    if (f.fgsAuto === false) { el.textContent = `Depth ${f.fgsDepth}: ${f.fgsDepth} hand${f.fgsDepth === 1 ? '' : 's'} ahead.`; return el; }
    const mine = ++depthSeq;
    const enabled = settings.get('fgsRulesEnabled') !== false;
    const depth = async () => run('fgs_depth', { players: Math.max(2, Math.min(10, f.players)), ...(settings.get('fgsRules') ? { rules: settings.get('fgsRules') } : {}), enabled, depth: Math.max(1, Number(settings.get('fgsDepth')) || 1) });
    depth()
      .then((d) => { if (mine === depthSeq) el.textContent = `Auto depth: ${d.depth} hand${d.depth === 1 ? '' : 's'} ahead for ${f.players} players (${enabled ? d.rules.map((r) => r.text).join('; ') : 'rules off'}; Settings, FGS).`; })
      .catch((e) => { if (mine === depthSeq) el.textContent = e.message; });
    return el;
  }

  function fgsFields(f) {
    const nl = f.nextLevel || (f.nextLevel = { on: false, at: 2, sb: 1, bb: 2, ante: '', from: '' });
    return [
      h('p', { class: 'small faint' }, `FGS plays the next hands at this table: the whole field is here, so players left is ${f.players}.`),
      h('div', { class: 'grid3' },
        h('div', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Depth'), check('Auto', f.fgsAuto !== false, (v) => { f.fgsAuto = v; saveForms(); drawForm(); }, 'Take the depth from the depth rules and the number of players')),
        field('Hands ahead', named('equity.depth', num(f.fgsDepth, { int: true, min: 1, max: 19, step: 1, label: 'FGS depth', onInput: (v) => { f.fgsDepth = v; saveForms(); } })), '1 to 19'),
        field('3-way pots while depth <', num(f.fgsDepth3, { int: true, min: 0, max: 20, step: 1, label: 'FGS three-way depth', onInput: (v) => { f.fgsDepth3 = v ?? ''; saveForms(); } }), 'blank: Settings')),
      depthNote(f),
      more('Blinds go up during the simulation', nl.on ? `from depth ${nl.at}` : '', nl.on,
        check('Increase the blinds', nl.on, (v) => { nl.on = v; saveForms(); }),
        h('div', { class: 'grid4' },
          field('At depth', named('equity.next_level.at_depth', num(nl.at, { min: 1, step: 1, label: 'At depth', onInput: (v) => { nl.at = v; saveForms(); } }))),
          field('New SB (bb)', named('equity.next_level.small_blind', num(nl.sb, { min: 0, step: 0.1, label: 'New small blind', onInput: (v) => { nl.sb = v; saveForms(); } }))),
          field('New BB (bb)', named('equity.next_level.big_blind', num(nl.bb, { min: 0, step: 0.1, label: 'New big blind', onInput: (v) => { nl.bb = v; saveForms(); } }))),
          field('New ante (bb)', named('equity.next_level.ante', num(nl.ante, { min: 0, step: 0.05, label: 'New ante', placeholder: '0 for none', onInput: (v) => { nl.ante = v ?? ''; saveForms(); } })))),
        // (With an ante now, the same players post the new one.)
        anteKind(f) || !f.anteMode ? null : field('Who posts the new ante', select([['', 'Choose'], ['bb_blind_first', 'BB, blind first'], ['bb_ante_first', 'BB, ante first'], ['regular', 'Every player']], nl.from || '', (v) => { changeAnte(f, () => { nl.from = v; }); saveForms(); drawForm(); }, { label: 'Who posts the new ante' })),
        h('p', { class: 'small faint' }, 'In big blinds of this hand.')),
    ];
  }

  /** The continuation model has no fields here (the owner, 2026-12-24: it is not taken further); what an opened spot asked for is kept and said. */
  function continuationFields(f) {
    const own = [['contPlayers', 'players solved'], ['contSteps', 'grid steps'], ['contPot', 'players in a pot']].filter(([k]) => String(f[k] ?? '').trim() !== '').map(([k, l]) => `${f[k]} ${l}`);
    return [h('p', { class: 'small faint' }, `Experiment, only for the last 2 to 4 players: the rest of the tournament is solved as push or fold. FGS suits most tables. Takes a while before the first iteration.${own.length ? ` As the opened spot: ${own.join(', ')}.` : ''}`)];
  }

  async function typicalCurve(f) {
    const paid = num(Math.max(f.players, 9), { needs: true, int: true, min: 1, step: 1, label: 'Places paid' });
    const pool = num(100000, { min: 1, label: 'Prize pool' });
    const ok = await dialog({ title: 'A typical payout curve', body: [h('div', { class: 'grid2' }, field('Places paid', paid), field('Prize pool', pool)), h('p', { class: 'small muted' }, 'A smooth MTT-like curve for a quick start; the real payouts are in the lobby.')], buttons: [['Cancel', null], ['Fill', true, 'primary']] });
    if (!ok) return;
    const p = Math.round(Number(paid.value));
    if (!(p >= 1) || !(Number(pool.value) > 0)) { toast('Enter the places paid and the prize pool.', 'error'); return; }
    f.payouts = typicalPayouts(p, Number(pool.value)).join(', ');
    edited(f);
  }

  function setStructure(f, s) {
    f.payouts = listText(s.payouts || []);
    if (s.bounty_type === 'ko') { f.bountyMode = 'ko'; if (s.bounty != null) f.koAmount = s.bounty; } else if (s.bounty_type === 'pko') { f.bountyMode = 'pko'; if (s.progressive_factor != null) f.pkoFactor = s.progressive_factor * 100; } else if (f.bountyMode === 'ko' || f.bountyMode === 'pko') f.bountyMode = 'none';
    f.chips = s.chips ?? null;
    f.structureName = s.path || s.name || '';
    edited(f);
    toast(`Structure: ${s.path || s.name}, ${s.paid_places ?? (s.payouts || []).length} paid`);
  }
  function structureMenu(f, anchor) {
    popupMenu(anchor, [
      { label: 'Pick a structure…', run: async () => { try { const s = await pickStructure(); if (s) setStructure(f, s); } catch (e) { toast(e, 'error'); } } },
      { label: 'Load from a file…', run: async () => { try { const s = await loadStructureFile(); if (s) setStructure(f, s); } catch (e) { toast(e, 'error'); } } },
      { label: 'Save the structure as…', run: async () => {
        try {
          const list = prizesIn(f.payouts);
          if (!list.length) throw new Error('Enter the payouts first.');
          const args = { structure: list.join(','), bounty_type: f.bountyMode === 'ko' || f.bountyMode === 'pko' ? f.bountyMode : 'none' };
          if (f.bountyMode === 'ko') args.bounty = Number(f.koAmount) || 0;
          if (f.bountyMode === 'pko') args.progressive_factor = (Number(f.pkoFactor) || 50) / 100;
          if (f.chips != null) args.chips = f.chips;
          await saveStructureAs(args);
        } catch (e) { toast(e, 'error'); }
      } },
      { label: 'Typical payout curve…', run: () => typicalCurve(f) },
      { sep: true },
      { label: 'Clear the structure', run: async () => {
        if (String(f.payouts).trim()) { const ok = await dialog({ title: 'Clear the structure', body: h('p', null, 'Remove the payouts and the bounty settings?'), buttons: [['Cancel', null], ['Clear', true, 'primary']] }); if (!ok) return; }
        f.payouts = ''; if (f.bountyMode === 'ko' || f.bountyMode === 'pko') f.bountyMode = 'none'; f.chips = null; f.structureName = ''; edited(f);
      } },
    ]);
  }

  function payoutsInfo(f) {
    try {
      const list = payoutsOf(f);
      return list.length ? `${list.length} place${list.length === 1 ? '' : 's'} paid, ${fmt.num(list.reduce((a, b) => a + b, 0), 0)} in prizes${f.structureName ? ` (${f.structureName})` : ''}` : 'No payouts: enter them or pick a structure.';
    } catch (e) { return e.message; }
  }

  function engineSection(f) {
    const mc = (f.solver === 'monte_carlo' || f.solver === 'enumerated' ? f.solver : f.engine === 'full' ? 'monte_carlo' : 'enumerated') === 'monte_carlo';
    const eng = select([['auto', f.engine === 'full' ? 'Auto (Monte Carlo for a full tree)' : 'Auto (enumerated for push/fold)'], ['monte_carlo', 'Monte Carlo'], ['enumerated', 'Enumerated (exact)']], f.solver || 'auto', (v) => { f.solver = v; saveForms(); drawForm(); }, { label: 'Engine' });
    return more('Engine', mc ? `Monte Carlo, ${f.deals ? `${fmt.num(f.deals / 1e6, 0)}M hands` : 'until it has settled'}` : `enumerated, ${f.iterations || SOLVER.iterations} iterations`, false,
      h('div', { class: 'row', style: { alignItems: 'center' } }, field('Engine', eng), helpLink('engines', 'the engines')),
      mc ? [settledHelp(), h('div', { class: 'grid2' },
        field('Hands dealt', select(DEALS, f.deals || UNTIL_SETTLED, (v) => { f.deals = Number(v); saveForms(); }, { label: 'Hands dealt' })),
        field('Stop at CI', num(f.targetCi, { min: 0, step: 0.5, label: 'Stop at CI', onInput: (v) => { f.targetCi = v ?? ''; saveForms(); } }), 'with a number of hands: HRC suggests 1-10; blank: all of them'))]
        : field('Iterations', num(f.iterations || SOLVER.iterations, { needs: true, int: true, min: 10, step: 50, label: 'Iterations', onInput: (v) => { f.iterations = v; saveForms(); } }), 'enumerated solver iterations'),
      h('p', { class: 'small faint' }, mc ? 'Monte Carlo: any tree, betting after the flop, sampled (noise shrinks with samples).' : 'Enumerated: exact, deterministic, preflop only, at most three players a pot.'));
  }

  function drawTournament() {
    const f = tForm;
    const labels = formLabels(f);
    const presets = h('div', { class: 'presets' }, Object.entries(PRESETS).map(([id, p]) => {
      const b = h('button', { type: 'button', class: 'preset', 'aria-pressed': String(f.preset === id), title: p.text }, p.title);
      b.addEventListener('click', () => { startOver(formBody); tForm = { ...applyPreset(tForm, id), bet: tForm.bet || defaultBet(), more: tForm.more || {} }; saveForms(); drawForm(); });
      return b;
    }));
    const players = playersSelect(f, 20, 'Players at the table');
    const anteSeg = segmented([['bb', 'BB ante'], ['all', 'Everyone'], ['none', 'None']], f.anteMode, (v) => { changeAnteMode(f, v); saveForms(); drawForm(); }, { small: true, label: 'Ante' });
    const anteSize = num(f.ante, { min: 0, step: 0.05, label: 'Ante', onInput: (v) => { changeAnte(f, () => { f.ante = v; }); saveForms(); } });
    const posted = String(f.ante ?? '') === '' ? 'the ante' : `${Number(Number(f.ante).toFixed(4))} bb`;
    // (An ante of 0 is none: who posts the raised level's is then a field of its own.)
    const hadAnte = !!anteKind(f);
    anteSize.addEventListener('change', () => { if (!!anteKind(f) !== hadAnte) drawForm(); });
    const model = segmented(MODELS, f.model, (v) => { changeModel(f, () => { f.model = v; }); saveForms(); drawForm(); }, { label: 'Payout model' });
    const bubble = bubbleOf(f);
    const modelFields = [];
    const typed = f.mttMode === 'typed' && !tableOnly(f) && f.model !== 'chip';
    const milestone = isMilestone(f);
    const leftField = () => field('Players left', named('equity.other_stacks.left equity.other_stacks', num(f.left, { needs: true, int: true, min: 2, step: 1, label: 'Players left', onInput: (v) => { f.left = v; saveForms(); } })));
    const lockedLeft = (why) => h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Players left'), num(f.left, { disabled: true, title: why, label: 'Players left' }));
    if (f.model === 'icm' || f.model === 'fgs' || f.model === 'continuation') {
      const info = h('small', { class: 'fld-h', role: 'status' }, payoutsInfo(f));
      modelFields.push(
        h('div', { class: 'grid2' },
          f.model !== 'icm' ? lockedLeft(`${f.model === 'fgs' ? 'FGS' : 'The continuation model'} needs the whole field at this table`) : typed ? lockedLeft('This table plus the typed stacks (MTT stacks)') : leftField(),
          f.model === 'icm' && !typed ? field('Field avg stack (bb)', named('equity.other_stacks.average equity.other_stacks', num(f.avgStack, { needs: true, min: 1, label: 'Field average stack', onInput: (v) => { f.avgStack = v; saveForms(); } })), 'when more are left than seated') : h('span')),
        h('div', { class: 'fld' }, between(h('span', { class: 'fld-l' }, 'Payouts, 1st place first'), h('button', { type: 'button', class: 'btn ghost sm', 'aria-haspopup': 'menu', onclick: (e) => structureMenu(f, e.currentTarget) }, 'Structure ▾')),
          named('equity.payouts', listField(text(f.payouts, { mono: true, label: 'Payouts', onInput: (v) => { f.payouts = v; f.structureName = ''; saveForms(); info.textContent = payoutsInfo(f); } }))), info));
      if (f.model === 'fgs') modelFields.push(...fgsFields(f));
      if (f.model === 'continuation') modelFields.push(...continuationFields(f));
    } else if (f.model === 'satellite') {
      modelFields.push(h('div', { class: 'grid3' },
        milestone || f.satFgs ? lockedLeft(milestone ? 'With a target stack the field is this table' : 'FGS needs the whole field at this table') : typed ? lockedLeft('This table plus the typed stacks') : leftField(),
        field('Seats', num(f.satSeats, { needs: true, int: true, min: 1, step: 1, label: 'Seats', onInput: (v) => { f.satSeats = v; saveForms(); } })),
        field('Seat value', num(f.satValue, { min: 0, label: 'Seat value', onInput: (v) => { f.satValue = v; saveForms(); } }))),
      h('div', { class: 'grid2' },
        argOf('equity.extra', field('Prizes after the seats', listField(text(f.satExtra || '', { mono: true, label: 'Prizes after the seats', placeholder: 'none', onInput: (v) => { f.satExtra = v; saveForms(); } })), 'bubble cash, best first')),
        argOf('equity.milestone.target equity.milestone', field('Target stack (bb)', num(f.satTarget ?? '', { above: 0, label: 'Target stack', onInput: (v) => { const had = isMilestone(f); changeModel(f, () => { f.satTarget = v ?? ''; }); saveForms(); if (had !== isMilestone(f)) { drawForm(); formBody.querySelector('[aria-label="Target stack"]')?.focus(); } } }), 'reaching it wins a seat; blank: none'))),
      milestone ? null : h('div', { class: 'grid2' },
        field('Valued with', select([['icm', 'ICM'], ['fgs', 'FGS (whole field here)']], f.satFgs ? 'fgs' : 'icm', (v) => { changeModel(f, () => { f.satFgs = v === 'fgs'; }); saveForms(); drawForm(); }, { label: 'Satellite valued with' })),
        !f.satFgs && !typed ? field('Field avg stack (bb)', named('equity.other_stacks.average equity.other_stacks', num(f.avgStack, { needs: true, min: 1, label: 'Field average stack', onInput: (v) => { f.avgStack = v; saveForms(); } }))) : h('span')));
      if (f.satFgs && !milestone) modelFields.push(...fgsFields(f));
    }
    const bountySel = select([['none', 'No bounties'], ['pko', 'Progressive KO'], ['ko', 'Knockout'], ['mystery', 'Mystery']], f.bountyMode, (v) => { f.bountyMode = v; saveForms(); drawForm(); }, { label: 'Bounties' });
    const bountyFields = [];
    const noBounty = milestone || f.model === 'continuation';
    if (f.bountyMode === 'ko') bountyFields.push(field('Bounty per knockout', num(f.koAmount, { min: 0, label: 'Bounty per knockout', onInput: (v) => { f.koAmount = v; saveForms(); } })));
    if (f.bountyMode === 'mystery') {
      const worth = h('p', { class: 'small muted' });
      const showWorth = () => { const e = Math.round(Number(f.mysteryEnvelopes)); worth.textContent = Number(f.mysteryPool) >= 0 && e >= 1 ? `One knockout is worth ${fmt.money(Number(f.mysteryPool) / e)} on average (the money left over the envelopes left).` : ''; };
      showWorth();
      bountyFields.push(h('div', { class: 'grid2' },
        field('Money in envelopes', num(f.mysteryPool, { label: 'Money in envelopes', onInput: (v) => { f.mysteryPool = v; saveForms(); showWorth(); } })),
        field('Envelopes left', num(f.mysteryEnvelopes, { step: 1, label: 'Envelopes left', onInput: (v) => { f.mysteryEnvelopes = v; saveForms(); showWorth(); } }))), worth);
    }
    if (f.bountyMode === 'pko') bountyFields.push(h('div', { class: 'grid2' },
      field('Paid at once (%)', num(f.pkoFactor ?? 50, { min: 1, max: 100, label: 'Share of a bounty paid at once', onInput: (v) => { f.pkoFactor = v; saveForms(); for (const [i, x] of [...formBody.querySelectorAll('.st-seats input')].filter((e) => /KO-P/.test(e.getAttribute('aria-label'))).entries()) x.value = f.bounties?.[i] != null ? Math.round(f.bounties[i] * ((Number(v) || 0) / 100) * 100) / 100 : ''; } }), 'the rest goes on the winner\'s head'),
      field('Avg bounty of the field', num(f.otherBounty, { label: 'Average bounty of the field', onInput: (v) => { f.otherBounty = v; saveForms(); } }))));
    const tree = segmented([['pushfold', 'Push / fold'], ['full', 'Full tree']], f.engine, (v) => { f.engine = v; saveForms(); drawForm(); }, { label: 'Tree' });
    const mc = (f.solver === 'monte_carlo' || f.solver === 'enumerated' ? f.solver : f.engine === 'full' ? 'monte_carlo' : 'enumerated') === 'monte_carlo';
    const treeFields = f.engine === 'full' ? [h('div', { class: 'grid2' },
      field('Open (bb)', num(f.openSize, { min: 1.5, step: 0.1, label: 'Open size', onInput: (v) => { f.openSize = v; saveForms(); } })),
      field('3-bet (x)', num(f.threeBet, { min: 2, step: 0.1, label: '3-bet size', onInput: (v) => { f.threeBet = v; saveForms(); } }))),
    mc ? h('div', { class: 'grid2', style: { alignItems: 'end' } },
      h('div', { class: 'fld' }, check('Play after the flop', f.postflop, (v) => { f.postflop = v; saveForms(); drawForm(); }, 'Off: a hand that is not all-in is checked down')),
      f.postflop ? field('Postflop bet (% pot)', num(f.geo, { min: 10, max: 300, step: 1, label: 'Postflop bet size', onInput: (v) => { f.geo = v; saveForms(); } })) : h('span')) : null,
    h('p', { class: 'note' }, mc ? 'Full trees are solved by Monte Carlo sampling: slower, with sampling noise. Push/fold is exact.' : 'The enumerated engine solves the preflop tree exactly; hands that see a flop are checked down.')] : [];

    clear(formBody,
      sec('Preset', presets, field('Name of this spot', text(f.name, { label: 'Name of this spot', placeholder: PRESETS[f.preset]?.title || 'Tournament spot', onInput: (v) => { f.name = v; saveForms(); } }))),
      sec(['Table', h('span', { class: 'row', style: { gap: '4px' } }, button('From a hand history…', () => pasteHistory(f), { kind: 'ghost sm', title: 'Fill stacks, blinds, antes and bounties from a pasted hand history' }), players)],
        seatsTable(f, { bounties: f.bountyMode === 'pko' && f.model !== 'chip' && !noBounty }), ...tableTools(f, 20),
        h('div', { class: 'grid2' }, field('Small blind (bb)', Object.assign(named('small_blind', num(f.sb, { needs: true, min: 0, step: 0.1, label: 'Small blind', onInput: (v) => { f.sb = v; saveForms(); } })), sbFieldState(f, playsOn(f)))),
          field('Ante (bb)', named('ante', anteSize))),
        check('Dead small blind', f.skipSb, (v) => { f.skipSb = v; saveForms(); drawForm(); }, 'No small blind this hand (skip_sb)'),
        between(h('span', { class: 'fld-l' }, 'Who posts the ante'), anteSeg),
        f.anteMode === 'bb' ? between(h('span', { class: 'fld-l' }, 'The big blind posts'), segmented([['blind_first', 'Blind first'], ['ante_first', 'Ante first']], f.bbAnteOrder || 'blind_first', (v) => { f.bbAnteOrder = v; saveForms(); drawForm(); }, { small: true, label: 'Big blind ante order' })) : null,
        h('p', { class: 'small faint' }, f.anteMode === 'bb' ? `Big blind ante: the BB posts ${posted} for the table, from their stack, ${f.bbAnteOrder === 'ante_first' ? 'before' : 'after'} the blind. The order matters only when the BB is short of blind + ante.` : f.anteMode === 'all' ? `Every player posts ${posted}, from their stack.` : f.anteMode ? 'No ante.' : 'Not chosen: say who posts the ante, or None.'),
        more('More table settings', moreNote(f), false,
          h('div', { class: 'grid2' },
            field('Straddle', select([['off', 'None'], ['single', 'Single (2 bb)'], ['double', 'Double (2 and 4 bb)'], ['button', 'Button (2 bb)']], f.straddle || 'off', (v) => { f.straddle = v; saveForms(); refreshMoreNote(f); }, { label: 'Straddle' })),
            splashField(f, 'bb', () => { saveForms(); refreshMoreNote(f); })),
          h('div', { class: 'grid2' },
            field('Big blind in chips', num(f.chipBB, { min: 0, step: 1, label: 'Big blind in chips', onInput: (v) => { f.chipBB = v ?? ''; saveForms(); refreshMoreNote(f); } }), 'shows a chips column; blank: none')),
          h('div', { class: 'grid2' },
            check('Moving button', f.movingButton, (v) => { f.movingButton = v; saveForms(); }, 'ICM: how the blinds move after a bust-out; off is the dead button rule')),
          h('button', { type: 'button', class: 'btn ghost sm', style: { alignSelf: 'flex-start' }, onclick: () => { Object.assign(f, { straddle: 'off', splash: 0, movingButton: false, chipBB: '' }); saveForms(); drawForm(); } }, 'Reset these'))),
      sec(['Payouts', helpLink(MODEL_TOPIC[f.model], 'this payout model')], model, ...modelFields, bubble.text && !typed && !milestone ? h('p', { class: 'small muted' }, bubble.text) : null,
        f.model !== 'chip' && !noBounty ? between(h('span', { class: 'fld-l' }, 'Bounties ', f.bountyMode !== 'none' ? helpLink(f.bountyMode === 'mystery' ? 'mystery' : 'pko', 'bounties') : null), bountySel) : null, ...(noBounty ? [] : bountyFields),
        (f.model === 'icm' || (f.model === 'satellite' && !tableOnly(f))) ? mttSection({ form: f, at: formBody, onChange: saveForms, redraw: () => drawForm() }) : null),
      sec(['Tree', helpLink('montecarlo', 'full trees')], tree, ...treeFields, engineSection(f),
        f.engine === 'full' ? bettingSection({ bet: f.bet, mc: () => mc, players: () => f.players, onChange: saveForms, hand: () => fullArgs('tournament'), quick: `open ${f.openSize} bb, 3-bet ${f.threeBet}x` }) : null),
      advancedOf(f, contextOfForm, { unit: 'bb', chips: CHIPS }));
  }

  // ---------- quick tournament form ----------

  function drawQuick() {
    clear(formBody, quickForm({
      form: qForm, onChange: saveForms, redraw: () => drawForm(),
      toFull: (nash, name) => { openSpot('tournament', { nash, name }).catch((e) => toast(e, 'error')); },
    }), advancedOf(qForm, quickContext));
  }

  // ---------- cash ----------

  let caps = null;
  function drawCash() {
    const f = cForm;
    const presets = h('div', { class: 'presets' }, Object.entries(CASH_PRESETS).map(([id, p]) => {
      const b = h('button', { type: 'button', class: 'preset', 'aria-pressed': String(f.preset === id), title: p.text }, p.title);
      b.addEventListener('click', () => { cForm = { ...defaultCashForm(), ...p.form, preset: id, stacks: Array(p.form.players).fill(p.form.stack), name: p.title, bet: cForm.bet || defaultBet(), adv: cForm.adv || {}, more: cForm.more || {} }; saveForms(); drawForm(); });
      return b;
    }));
    const players = playersSelect(f, f.stack || 100 * f.bb, 'Players');
    const everyone = num(f.stack, { min: 0, label: 'Stack for every seat', onInput: (v) => { f.stack = v; saveForms(); } });
    const mc = f.engine === 'full';
    const straddle = select([['off', 'No straddle'], ['on', f.thirdBlind ? 'Straddle on top of the third blind' : 'Straddle (2 bb)'], ['button', 'Button straddle (2 bb)']], f.straddle === 'button' ? 'button' : f.straddle ? 'on' : 'off', (v) => { f.straddle = v === 'button' ? 'button' : v === 'on'; saveForms(); }, { label: 'Straddle' });
    const adv = f.adv || (f.adv = {});
    const advField = (key, label, placeholder, kind) => {
      const look = { placeholder, label, onInput: (v) => { adv[key] = v ?? ''; saveForms(); } };
      if (kind === 'count') return num(adv[key], { ...look, int: true, min: 0, max: 9 });
      if (kind === 'share') return num(adv[key], { ...look, min: 0 });
      const el = text(adv[key] ?? '', look);
      return kind === 'seats' ? checked(el, whyNotReadBy((typed) => seatSizes(typed, seatLabels(f.players), '', label))) : listField(el, (typed) => readSizes(typed, RAISE_SIZES));
    };
    const advFields = (list) => list.map(([key, label, ph, hint, kind]) => field(label, advField(key, label, ph, kind), hint || null));
    clear(formBody,
      sec('Preset', presets, field('Name of this spot', text(f.name, { label: 'Name of this spot', placeholder: 'Cash game', onInput: (v) => { f.name = v; saveForms(); } }))),
      sec(['Table', h('span', { class: 'row', style: { gap: '4px' } }, button('From a hand history…', () => pasteHistory(f), { kind: 'ghost sm', title: 'Fill stacks and blinds from a pasted hand history' }), players)],
        seatsTable(f, { unit: '$' }), ...tableTools(f, f.stack || 100 * f.bb),
        h('div', { class: 'row', style: { alignItems: 'flex-end' } }, field('Stack for every seat ($)', everyone), button('Give everyone this stack', () => { f.stacks = f.stacks.map(() => Number(f.stack) || 0); edited(f); }, { kind: 'sm' })),
        h('div', { class: 'grid2' }, field('Small blind ($)', named('small_blind', num(f.sb, { needs: true, min: 0, label: 'Small blind', onInput: (v) => { f.sb = v; saveForms(); } }))), field('Big blind ($)', named('big_blind', num(f.bb, { needs: true, above: 0, label: 'Big blind', onInput: (v) => { f.bb = v; saveForms(); } })))),
        h('div', { class: 'grid2', style: { alignItems: 'end' } }, check('Third blind of 2 bb', f.thirdBlind, (v) => { f.thirdBlind = v; saveForms(); drawForm(); }, 'A forced third blind (3-5-10 style)'), field('Straddle', straddle)),
        h('div', { class: 'grid2' }, splashField(f, '$', saveForms), h('span'))),
      sec(['Rake and caps', helpLink('rake', 'rake'), helpLink('caps', 'bet caps')],
        h('div', { class: 'grid2' }, field('Rake (%)', num(f.rake, { min: 0, label: 'Rake', onInput: (v) => { f.rake = v; saveForms(); } })), field('Rake cap ($)', num(f.rakeCap, { min: 0, label: 'Rake cap', onInput: (v) => { f.rakeCap = v; saveForms(); } }))),
        field('Rake rule', select([['no_flop_no_drop', 'No flop, no drop'], ['full', 'Every pot'], ['gg_network', 'GG network']], f.rakeType, (v) => { f.rakeType = v; saveForms(); }, { label: 'Rake rule' })),
        h('div', { class: 'grid2' }, field('Max bet ($)', num(f.maxBet, { min: 0, label: 'Max bet', onInput: (v) => { f.maxBet = v; saveForms(); } })), field('Raises per street', num(f.maxRaises, { min: 0, step: 1, label: 'Raises per street', onInput: (v) => { f.maxRaises = v; saveForms(); } }))),
        h('div', { class: 'grid2' }, field('Bet steps ($)', num(f.increment, { min: 0, label: 'Bet steps', onInput: (v) => { f.increment = v; saveForms(); } }), 'bets in multiples of this'), field('Smallest bet ($)', num(f.minBet, { min: 0, label: 'Smallest bet', onInput: (v) => { f.minBet = v; saveForms(); } })))),
      sec(['Sizes and engine', helpLink('engines', 'the engines')],
        h('div', { class: 'grid2' }, field('Open (bb, + 1 bb a limper)', num(f.openSize, { min: 1.5, step: 0.5, label: 'Open size', onInput: (v) => { f.openSize = v; saveForms(); } })), field('3-bet (x)', num(f.threeBet, { min: 2, step: 0.1, label: '3-bet size', onInput: (v) => { f.threeBet = v; saveForms(); } }))),
        segmented([['preflop', 'Preflop exact'], ['full', 'Full hand (Monte Carlo)']], f.engine === 'full' ? 'full' : 'preflop', (v) => { f.engine = v; saveForms(); drawForm(); }, { label: 'Engine' }),
        mc ? [settledHelp(), field('Hands dealt', select(DEALS, f.deals || UNTIL_SETTLED, (v) => { f.deals = Number(v); saveForms(); }, { label: 'Hands dealt' })),
          h('div', { class: 'grid2' },
          field('Stop at CI', num(f.targetCi, { min: 0, step: 0.5, label: 'Stop at CI', onInput: (v) => { f.targetCi = v ?? ''; saveForms(); } }), 'blank: all'),
          field('Postflop bet (% pot)', num(f.geo, { min: 10, max: 300, label: 'Postflop bet size', onInput: (v) => { f.geo = v; saveForms(); } })))]
          : field('Iterations', select([[100, '100'], [150, '150'], [300, '300'], [1000, '1000']], f.iterations || APP.cashIterations, (v) => { f.iterations = Number(v); saveForms(); }, { label: 'Iterations' }), 'exact preflop solve; flops are checked down'),
        more('Advanced sizes', Object.values(adv).some((x) => String(x || '').trim()) ? 'set' : '', false,
          h('p', { class: 'small faint' }, 'Blank keeps the sizes above. Sizes: numbers in the unit shown, or 2.5bb, 3x, 75%, all-in.'),
          h('div', { class: 'grid2 st-adv' }, advFields(ADVANCED_FIELDS.preflop)),
          mc ? [h('div', { class: 'fld-l' }, 'After the flop'), h('div', { class: 'grid2 st-adv' }, advFields(ADVANCED_FIELDS.postflop)), check('Allow donk bets', adv.donk, (v) => { adv.donk = v; saveForms(); })] : null,
          h('button', { type: 'button', class: 'btn ghost sm', style: { alignSelf: 'flex-start' }, onclick: () => { f.adv = {}; saveForms(); drawForm(); } }, 'Clear the advanced settings')),
        bettingSection({ bet: f.bet, mc: () => mc, players: () => f.players, onChange: saveForms, hand: () => fullArgs('cash'), quick: `open ${f.openSize} bb, 3-bet ${f.threeBet}x and the advanced sizes` })),
      advancedOf(f, cashContext, { unit: '$', chips: 1 }));
  }

  // ---------- the spot ----------

  /** The whole nash arguments of a form, engine included (for the Preview and the memory line). */
  const fullArgs = (which = kind) => argumentsOf(places, () => fullArgsOf(which));
  /** The cash form as it is at the press, with the arguments it makes. */
  async function cashNow() {
    const form = structuredClone(cForm);
    caps ??= await capSettings().catch(() => ({}));
    return { form, args: await cashArgsOf(form, caps || {}) };
  }
  async function fullArgsOf(which) {
    if (which === 'cash') {
      const { form, args } = await cashNow();
      return form.engine === 'full' ? { ...args, engine: 'monte_carlo' } : args;
    }
    const sp = await spotOf(tForm);
    return sp.engine === 'monte_carlo' ? { ...sp.args, engine: 'monte_carlo' } : { ...sp.args, engine: 'enumerated' };
  }

  const look = () => argumentsOf(places, () => null);
  const memoryArgs = async () => {
    look();
    const args = kind === 'quick' ? { ...(await quickSpot(qForm, look)).args, engine: 'enumerated' } : await fullArgs(kind);
    look(); // (A text may have been refused while the server was asked.)
    return args;
  };

  /** `as_it_stands`: for what the page looks up by itself, which ends when a text is refused meanwhile. A press solves what the form said then. */
  const spot = async ({ as_it_stands = false } = {}) => {
    const now = await argumentsOf(places, () => spotNow(as_it_stands ? look : undefined));
    if (as_it_stands) look();
    return now;
  };
  async function spotNow(look_again) {
    let s;
    if (kind === 'cash') {
      const { form, args } = await cashNow();
      const mc = form.engine === 'full';
      s = {
        kind: 'cash', name: form.name || 'Cash game', form, args,
        engine: mc ? 'monte_carlo' : 'enumerated', iterations: mc ? Number(form.deals) || UNTIL_SETTLED : Number(form.iterations) || APP.cashIterations,
        targetCi: mc && Number(form.targetCi) > 0 ? Number(form.targetCi) : null,
        seats: seatLabels(form.players), bb: Number(form.bb), increment: form.increment, model: 'chip',
      };
    } else if (kind === 'quick') {
      s = await quickSpot(qForm, look_again);
    } else {
      s = await spotOf(tForm);
    }
    s.summary = summaryOf(s);
    return s;
  }

  function summaryOf(spot) {
    const a = spot.args;
    const bb = a.big_blind;
    const stacks = a.stacks.map((s) => fmt.num(s / bb, 1)).join(' / ');
    const ante = a.ante ? `, ante ${toBb(a.ante, bb)} bb (${a.ante_type === 'bb_blind_first' ? 'BB ante' : a.ante_type === 'bb_ante_first' ? 'BB ante, ante first' : 'everyone'})` : '';
    const model = { chip_ev: 'Chip EV', icm: 'ICM', mtt_icm: 'MTT ICM', fgs: 'FGS', satellite: 'Satellite', continuation: 'Continuation' }[a.equity?.model] || a.equity?.model;
    const tree = !a.tree || a.tree.type === 'push_fold' ? 'push/fold' : a.tree.type === 'script' ? 'scripted tree' : 'full tree';
    const extras = [a.straddle && a.straddle !== 'off' ? `${a.straddle} straddle` : '', a.splash > 0 ? `splash ${fmt.num(a.splash / bb, 2)} bb` : '', a.skip_sb ? 'dead SB' : ''].filter(Boolean).join(', ');
    return `${a.stacks.length}-handed, ${stacks} bb${ante}${extras ? `, ${extras}` : ''}, ${model}${a.equity?.rake ? ', raked' : ''}, ${tree}${spot.engine === 'monte_carlo' ? ' (Monte Carlo)' : ' (exact)'}`;
  }

  async function openSpot(to_kind, given) {
    kind = to_kind;
    let form = given;
    if (given?.nash && to_kind !== 'quick') form = await formFromArgs(to_kind, given.nash, given.name || '');
    if (to_kind === 'quick') qForm = { ...defaultQuick(), ...(given?.nash ? { ...formFromSpotFile(given.nash), name: given.name || '' } : form) };
    else if (to_kind === 'cash') cForm = { ...defaultCashForm(), ...form, bet: { ...defaultBet(), ...(form.bet || {}) } };
    else tForm = { ...defaultForm(), ...keptForm(form), bet: { ...defaultBet(), ...(form.bet || {}) } };
    saveForms();
    kindSeg.setValue(to_kind);
    drawForm();
  }

  // A spot handed over by the Import page or a review: fill the form from it.
  if (handoff.spot?.nash) {
    const given = handoff.spot;
    handoff.spot = null;
    const k = given.kind || (given.nash.equity && given.nash.equity.model !== 'chip_ev' ? 'tournament' : 'tournament');
    openSpot(k, given).then(() => setTimeout(() => toast(`Spot from ${given.name || 'the hand'}`), 30)).catch((e) => toast(e, 'error'));
  }

  return {
    el: formBody, kindSeg, draw: drawForm, memoryArgs, spot, summaryOf,
    get kind() { return kind; }, get tForm() { return tForm; }, get cForm() { return cForm; },
    get qForm() { return qForm; },
    current: () => (kind === 'cash' ? cForm : kind === 'quick' ? qForm : tForm),
    labels: () => (kind === 'cash' ? seatLabels(cForm.players) : kind === 'quick' ? seatLabels(qForm.players) : formLabels(tForm)),
    openSpot: (k, f) => openSpot(k, f).catch((e) => { toast(e, 'error'); }),
    // The redesign's tournament setup (simstourney.js) edits the quick form too.
    save: () => saveForms(),
    places, alsoIn: (el) => { places.push(el); },
    setKind: (k) => { kind = k; kindSeg.setValue(k); saveForms(); drawForm(); },
    quickToFull: (nash, name) => { openSpot('tournament', { nash, name }).catch((e) => toast(e, 'error')); },
  };
}

export { CHIPS };
