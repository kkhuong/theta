// theta app: the postflop study flow (heads-up, exact). Left: the spot builder (board picker,
// pot and stack in big blinds, both ranges with the range editor / paste / a preflop solve,
// bet-size presets, rake and cash presets, chip EV or ICM, accuracy) with the tree's memory
// shown live and asked about before a big solve. Middle: board + line breadcrumb, the actions,
// turn/river cards at chance nodes, the matrix of the player to act. Right: the hand panel,
// the per-combo table (sortable), both ranges, node locking with before/after.
//
// API: postflop_solve (a job, progress with estimate), postflop_node (line = Pio path
// "r:0:c:b33:Ah"), postflop_lock, postflop_close; memory check: postflop_solve with a tiny
// memory_mb answers "the tree needs N MB" without building it.
//
// Study mode (settings.js studyMode, docs/GUI.md "Fast mode and Default mode"): every solve sends `mode`; Fast
// leaves the accuracy to the server (1.5 % of the pot or 60 s, a simpler tree where needed), the answer's
// `accuracy.text` is shown under the Solve button, and Exact solves the same spot in Default mode on the same
// handle (the server continues the Fast solve when it kept the tree). Packs… lists the server's packs
// (fast_pack): run one overnight, or open one of its spots (instant once the pack is solved).

import { run, call as apiCall, fs, joinPath } from './api.js';
import { staleWatch } from './stale.js';
import { decorate } from './actions.js';
import { createRangeViewer, cardsText, parseRangeFull, importRange } from './rangeviewer.js';
import { CLASS_NAMES, CLASS_INDEX, cellClass, combosIn, classMeans, comboRangeText, expandClasses, canonCombo, comboIndex, RANKS } from './range.js';
import { openRangeEditor } from './editor.js';
import { h, clear, fmt, field, num, text, select, segmented, button, progressBar, toast, dialog, store, handoff, runJob, icon, ICONS, kv } from './ui.js';
import { setStatus, setCrumbs } from './main.js';
import { createStudy } from './study.js';
import { sideBySide } from './sidebyside.js';
import { openTrainer, postflopDeal } from './trainer.js';
import { openReport, reportHooks } from './report.js';
import { openTurnCards } from './turncards.js';
import { saveDialog, openDialog, routeOpen, pendingOpenEntry, recent, openFile, autosave } from './files.js';
import * as desktop from './desktop.js';
import { bestResponseView, whyView, whyPanel, createLocks, trustPanel } from './exploit.js';
import { ladderPanel } from './ladder.js';
import { ladderArgs } from './laddermodel.js';
import { playAsModelSection } from './models.js';
import { openNodelock } from './nodelock.js';
import { parseBoard } from './boardtext.js';
import { helpLink } from './help.js';
import { settings, studyMode } from './settings.js';
import { ANTES, DEFAULT_FORM, POSITIONS, SRP_SIZES, spotForm, solveSpotFields, limitArgs, BUNCHING, bunchingArg, bunchingLabel, chartFolds, foldsFrom, movePositions, NOBODY } from './postflopform.js';
import { postflopSims } from './simspost.js';
import { stopLabel, defaultAccuracyPct, FLOP_ACCURACY_PCT, HOME_ACCURACY_PCT, defaultMaxIterations, FLOP_MAX_ITERATIONS, HOME_MAX_ITERATIONS } from './simsmodel.js';
import { createReports } from './simsreport.js';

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
  const savedForm = store.get('postflop.form', {});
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
  let accIn = null, itersIn = null;
  const save = () => { store.set('postflop.form', f); memoryCheck(); if (accIn) accIn.placeholder = String(defaultAccuracyPct(f.board)); if (itersIn) itersIn.placeholder = String(defaultMaxIterations(f.board)); };

  // ---------- spot builder ----------
  const formBody = h('div', { class: 'pane-body' });
  const formErr = h('p', { class: 'err', hidden: true });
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
  const staleEl = h('p', { class: 'small err', role: 'status', hidden: true }, 'The spot in the form has changed since this solve: the strategy shown is for the old spot. Solve again to match the form.');
  const stale = staleWatch('postflop_solve', (v) => { staleEl.hidden = !v; if (el) el.dataset.stale = v ? 'true' : 'false'; });
  const formNow = () => { try { return argsOf(); } catch { return null; } };
  const spotPane = h('aside', { class: 'pane pane-l', 'aria-label': 'Spot' },
    h('div', { class: 'pane-head' }, h('h2', null, 'Spot'), h('span', { class: 'row', style: { gap: '2px' } },
      h('button', { type: 'button', class: 'btn ghost sm pf-to-sims', title: 'The solved spot on the Sims screen: the strip of decisions, the grid and its panels', onclick: () => showSims(sims?.node?.path || store.get('postflop.simPath', 'r:0')) }, 'Sims screen'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Choose the bet and raise sizes of this spot automatically from a rich menu', onclick: () => { store.set('postflop.form', f); location.hash = '#/autosizing'; } }, 'Auto sizes'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Spots solved ahead of time (overnight) so a tournament break answers them at once', onclick: () => openPacks() }, 'Packs…'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Solve this spot on many flops with a small tree: c-bet frequency and size by flop texture', onclick: () => flopReport() }, 'Flop report…'),
      h('button', { type: 'button', class: 'btn ghost sm', title: 'Open a saved file: theta (.theta), Pio (.cfr); a preflop hand (.hrcz, .hrcv) opens on the Preflop page', onclick: () => openSaved() }, 'Open…'))),
    formBody,
    h('div', { class: 'solve-bar' }, formErr, h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, memEl, estBtn), estEl, pb.el, h('div', { class: 'row' }, solveBtn, stopBtn), accEl, staleEl));

  function boardPicker() {
    const shown = h('div', { class: 'board-row' });
    const input = text(f.board, { mono: true, label: 'Board', placeholder: 'Kh7d2c' });
    const deck = h('div', { class: 'deck', role: 'group', 'aria-label': 'Pick board cards' });
    const cards = () => (f.board.match(/[2-9TJQKA][shdc]/gi) || []).map((c) => c[0].toUpperCase() + c[1].toLowerCase());
    function sync() {
      const cs = cards();
      clear(shown, cs.map((c) => cardEl(c)), cs.length < 5 ? Array.from({ length: Math.max(0, 3 - cs.length) }, () => h('span', { class: 'card blank' }, '?')) : null,
        h('span', { class: 'small muted', style: { marginLeft: '6px' } }, cs.length === 3 ? 'flop' : cs.length === 4 ? 'turn' : cs.length === 5 ? 'river' : 'pick 3 to 5 cards'));
      for (const b of deck.querySelectorAll('button')) b.setAttribute('aria-pressed', String(cs.includes(b.dataset.card)));
      if (document.activeElement !== input) input.value = cs.join('');
    }
    for (const s of SUITS) {
      for (const r of [...RANKS].reverse()) {
        const c = r + s;
        const b = h('button', { type: 'button', class: `s-${s}`, 'data-card': c, title: c, 'aria-label': c }, r, h('span', { class: 'cd-s' }, SUIT_GLYPH[s]));
        b.addEventListener('click', () => {
          const cs = cards();
          if (cs.includes(c)) f.board = cs.filter((x) => x !== c).join('');
          else if (cs.length < 5) f.board = [...cs, c].join('');
          else return;
          save(); sync();
        });
        deck.append(b);
      }
    }
    const hint = h('small', { class: 'fld-h', 'aria-live': 'polite' }, 'Cards (Kh7d2c) or shorthand: J84dcs, K72r, K72tt, K72m');
    input.setAttribute('aria-describedby', hint.id = 'pf-board-hint');
    input.addEventListener('input', () => {
      const t = input.value.replace(/\s+/g, '');
      if (/^([2-9TJQKA][shdc]){0,5}$/i.test(t)) { f.board = t; save(); sync(); hint.classList.remove('err'); }
    });
    input.addEventListener('change', () => {
      const t = input.value.trim();
      if (!t || /^([2-9TJQKA][shdc]){1,5}$/i.test(t.replace(/\s+/g, ''))) return;
      const r = parseBoard(t);
      if (r.error) { hint.textContent = r.error; hint.classList.add('err'); input.setAttribute('aria-invalid', 'true'); return; }
      input.removeAttribute('aria-invalid');
      hint.classList.remove('err');
      hint.textContent = `${t} = ${r.cards.join(' ')}`;
      f.board = r.cards.join('');
      save(); sync();
    });
    input.addEventListener('keydown', (e) => { if (e.key === 'Enter') input.dispatchEvent(new Event('change')); });
    sync();
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Board', h('button', { type: 'button', class: 'btn ghost sm', onclick: () => { f.board = randomFlop(); save(); sync(); } }, 'Random flop')), shown, deck, input, hint);
  }

  function rangeInput(who) {
    const label = who === 'oop' ? 'OOP' : 'IP';
    const mini = h('canvas', { width: 184, height: 184, 'aria-label': `${label} range, click to edit`, tabindex: 0 });
    const txt = h('div', { class: 'rin-text' });
    const info = h('div', { class: 'small' });
    let weights = null;
    async function load() {
      try {
        const p = await parseRangeFull(f[who]);
        weights = p.combos || expandClasses(p.classes);
        let c = 0; for (const x of weights) c += x;
        info.textContent = `${label}, ${fmt.combos(c)} combos`;
        txt.textContent = p.notation || f[who];
        drawMini(mini, classMeans(weights));
      } catch (e) { info.textContent = `${label}: ${e.message}`; info.className = 'small err'; }
    }
    async function edit() {
      const w = await openRangeEditor({ title: `${label} range`, initial: weights });
      if (!w) return;
      f[who] = comboRangeText(w, 'pio') || 'AA:0';
      save(); load();
    }
    mini.addEventListener('click', edit);
    mini.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); edit(); } });
    const fromSolve = button('From preflop…', async () => {
      const src = handoff.ranges || [];
      if (!src.length) { toast('Solve a preflop spot and go to the flop decision: the players\' ranges are offered here.'); return; }
      const pick = await dialog({ title: `${label} range from the preflop solve`, body: h('p', { class: 'small muted' }, `At ${src[0].where}`), buttons: [...src.map((s, i) => [s.label, i, '']), ['Cancel', null]] });
      if (pick == null) return;
      const sw = src[pick].weights; f[who] = comboRangeText(sw.length === 1326 ? Float64Array.from(sw) : expandClasses(sw), 'pio') || 'AA:0';
      save(); load();
    }, { kind: 'sm', title: 'A player\'s range at the node you looked at in Preflop' });
    const paste = button('Paste', async () => {
      const w = await importRange({ title: `${label} range: paste HRC, Pio or GTO Wizard text` });
      if (!w) return;
      f[who] = comboRangeText(expandClasses(w), 'pio') || 'AA:0';
      save(); load();
    }, { kind: 'sm' });
    load();
    return h('div', { class: 'rin' }, mini, h('div', { class: 'rin-side' }, info, txt, h('div', { class: 'rin-btns' }, button('Edit', edit, { kind: 'sm' }), paste, fromSolve)));
  }

  function sizesSection() {
    const presets = h('div', { class: 'presets' }, Object.entries(SIZE_PRESETS).map(([id, p]) => h('button', {
      type: 'button', class: 'preset', 'aria-pressed': String(f.preset === id), title: p.text,
      onclick: () => { f.preset = id; f.bets = structuredClone(p.bets); f.cap = p.cap; save(); drawForm(); },
    }, p.title)));
    const rows = [h('span'), h('span', { class: 'hdr' }, 'Bet % pot'), h('span', { class: 'hdr' }, 'Raise % pot')];
    for (const st of ['flop', 'turn', 'river']) {
      rows.push(h('span', { class: 'fld-l' }, st[0].toUpperCase() + st.slice(1)));
      for (const i of [0, 1]) rows.push(text(f.bets[st][i], { mono: true, label: `${st} ${i ? 'raise' : 'bet'} sizes`, onInput: (v) => { f.bets[st][i] = v; f.preset = null; save(); } }));
    }
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Bet sizes'), presets, h('div', { class: 'sizes' }, rows),
      h('div', { class: 'grid3' }, field('Bets + raises a street', num(f.cap, { min: 1, step: 1, onInput: (v) => { f.cap = v; save(); } })),
        field('Max bet (bb)', num(f.maxBet, { min: 0, step: 1, onInput: (v) => { f.maxBet = v ?? ''; save(); } }), 'live cap; blank: none'),
        field('Bet step (bb)', num(f.increment, { min: 0, step: 0.5, onInput: (v) => { f.increment = v ?? ''; save(); } }), 'blank: any size'),
        field('Min bet (bb)', num(f.minBet, { min: 0, step: 1, onInput: (v) => { f.minBet = v ?? ''; save(); } }), 'blank: none'),
        field('Raises a street', num(f.maxRaises, { min: 0, step: 1, onInput: (v) => { f.maxRaises = v ?? ''; save(); } }), 'after the bet; blank: none')),
      h('p', { class: 'small faint' }, 'Comma separated, e.g. 33,75; "a" is all-in. Raises by level with "|": 33,55 | a raises 33 or 55% first, then re-raises only all-in (the last level repeats). Every size multiplies the tree.'));
  }

  /** The folds follow the two positions (postflopform.js). */
  function movePos() { movePositions(f); save(); drawForm(); }

  /** Bunching effect: the method, who folded (the preflop line's folds, or the 8-max charts), the charts' depth. */
  function bunchingSection() {
    const from = foldsFrom(f);
    const seats = f.folded === NOBODY ? 'nobody folded' : (f.folded?.folded || []).map((x) => x.seat).join(' ');
    const sources = [['', 'Not known'], ...(f.lineFolded ? [['line', 'Preflop line']] : []), ...(chartFolds(f) ? [['charts', '8-max charts']] : []), ...(chartFolds(f, null, true) ? [['charts3', '3-bet pot charts']] : [])];
    const pick = (v) => { f.folded = v === 'line' ? f.lineFolded : v === 'charts' || v === 'charts3' ? chartFolds(f, null, v === 'charts3') : null; save(); drawForm(); };
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t', title: 'Players who folded before the flop held weaker cards than random, so the deck is a little richer in high cards' }, 'Bunching effect'),
      segmented(BUNCHING, f.bunching || 'auto', (v) => { f.bunching = v; save(); drawForm(); }, { label: 'Bunching effect', small: true }),
      f.bunching === 'none' ? null : h('div', { class: 'grid2' },
        field('Folded players', select(sources, from, pick, { label: 'Folded players' }), from === 'line' ? seats : from === '' ? 'solved without' : null),
        from.startsWith('charts') ? field('Depth (bb)', num(f.folded.depth_bb, { min: 1, step: 1, title: 'Effective stack before the flop: the nearest of 10 15 20 25 30 40 50 60 80 100', onInput: (v) => { if (v > 0) { f.folded = { ...f.folded, depth_bb: v }; save(); } } })) : null));
  }

  /** FGS: the payouts, the table as it is seated and the blinds of the next hands. */
  function fgsFields() {
    const check = (label, k, title) => h('label', { class: 'check', title }, h('input', { type: 'checkbox', checked: !!f[k], onchange: (e) => { f[k] = e.target.checked; save(); } }), label);
    const set = (k) => (v) => { f[k] = v ?? ''; save(); };
    const more = [f.fgsMore?.depth_3way != null ? `3-way pots while depth < ${f.fgsMore.depth_3way}` : null, f.fgsMore?.next_level ? `blinds up at depth ${f.fgsMore.next_level.at_depth}` : null].filter(Boolean).join(', ');
    return [
      field('Payouts, 1st first', text(f.payouts, { mono: true, label: 'FGS payouts', onInput: set('payouts') })),
      field('Every stack behind (bb)', text(f.table, { mono: true, label: 'FGS table stacks', placeholder: 'preflop order, BB last', onInput: set('table') }), 'preflop order, BB last; the two players too'),
      h('div', { class: 'grid3' },
        field('Small blind (bb)', num(f.sb, { min: 0, step: 0.1, label: 'FGS small blind', onInput: set('sb') })),
        field('Ante (bb)', num(f.ante, { min: 0, step: 0.125, label: 'FGS ante', onInput: set('ante') })),
        field('Hands ahead', text(f.fgsDepth, { mono: true, label: 'FGS depth', placeholder: 'auto', onInput: set('fgsDepth') }), 'blank: automatic')),
      field('Ante from', select(ANTES, f.anteType || 'regular', set('anteType'), { label: 'FGS ante type' })),
      check('Moving button', 'movingButton', 'After a bust-out the button moves to a player still in; off: the dead button rule'),
      check('Dead small blind', 'deadSb', 'Nobody posted the small blind this hand: the table is .., BTN, BB'),
      more ? h('p', { class: 'small faint' }, more) : null,
    ];
  }

  function drawForm() {
    const model = segmented([['chip', 'Chip EV'], ['icm', 'ICM'], ['fgs', 'FGS']], f.model, (v) => { f.model = v; save(); drawForm(); }, { label: 'Model' });
    clear(formBody,
      boardPicker(),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Positions'),
        h('div', { class: 'grid2' },
          field('Out of position', select(POSITIONS.map((x) => [x, x]), f.oopPos, (v) => { f.oopPos = v; movePos(); }, { label: 'Out of position' })),
          field('In position', select(POSITIONS.map((x) => [x, x]), f.ipPos, (v) => { f.ipPos = v; movePos(); }, { label: 'In position' })))),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Pot and stacks (bb)'),
        h('div', { class: 'grid2' }, field('Pot', num(f.pot, { min: 0, step: 0.5, onInput: (v) => { f.pot = v; save(); } })), field('Effective stack', num(f.stack, { min: 0, step: 0.5, onInput: (v) => { f.stack = v; save(); } }))),
        h('p', { class: 'small faint' }, f.pot > 0 && f.stack > 0 ? `SPR ${fmt.num(f.stack / f.pot, 1)}` : '')),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Ranges'), rangeInput('oop'), rangeInput('ip')),
      bunchingSection(),
      sizesSection(),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Rake and model'),
        field('Cash game preset', select([['', 'None'], ['wa-1-3', 'Washington $1-$3'], ['wa-3-5-10', 'Washington $3-$5-$10']], f.cash, (v) => { f.cash = v; save(); })),
        h('div', { class: 'grid2' }, field('Rake (%)', num(f.rake, { min: 0, onInput: (v) => { f.rake = v ?? ''; save(); } })), field('Rake cap (bb)', num(f.rakeCap, { min: 0, onInput: (v) => { f.rakeCap = v ?? ''; save(); } }))),
        model,
        f.model === 'icm' ? [field('Both players\' stacks (bb)', text(f.behind, { mono: true, placeholder: 'the effective stack each', onInput: (v) => { f.behind = v; save(); } }), 'out of position first'), field('Payouts, 1st first', text(f.payouts, { mono: true, onInput: (v) => { f.payouts = v; save(); } })), field('Other stacks (bb)', text(f.others, { mono: true, placeholder: 'players not in the hand', onInput: (v) => { f.others = v; save(); } }))] : f.model === 'fgs' ? fgsFields() : null),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Accuracy'),
        field('Study mode', segmented([['default', 'Default', 'Exact: the accuracy below'], ['fast', 'Fast', 'Fast, for a tournament break: about 1.5 % of the pot or 60 s, fewer sizes if needed']], studyMode(), (v) => { settings.set('studyMode', v); drawForm(); memoryCheck(); }, { label: 'Study mode', small: true })),
        h('div', { class: 'grid3' }, studyMode() === 'fast'
          ? field('% of pot', h('span', { class: 'small muted', title: 'Fast mode: the server stops at about 1.5 % of the pot or after 60 s, with fewer bet sizes when the full tree would take longer. The answer says the accuracy reached; Exact solves to the Default accuracy.' }, 'Fast: ≈1.5 %'))
          : field('% of pot', accIn = num(f.accuracy, { min: 0.01, step: 0.1, placeholder: String(defaultAccuracyPct(f.board)), title: `Blank: ${FLOP_ACCURACY_PCT} % on a flop, ${HOME_ACCURACY_PCT} % on a turn or river`, onInput: (v) => { f.accuracy = v ?? ''; save(); } })),
        field('Max iterations', itersIn = num(f.maxIterations, { min: 1, step: 50, placeholder: String(defaultMaxIterations(f.board)), title: `Blank: ${FLOP_MAX_ITERATIONS} on a flop, ${HOME_MAX_ITERATIONS} on a turn or river`, onInput: (v) => { f.maxIterations = v ?? ''; save(); } })), field('Threads', num(f.threads, { min: 0, step: 1, onInput: (v) => { f.threads = v; save(); } }), '0 = all'))));
  }

  function argsOf({ noBoard = false } = {}) {
    const board = noBoard ? 'AcKdQh' : f.board.replace(/\s+/g, '');
    if (!/^([2-9TJQKA][shdc]){3,5}$/i.test(board)) throw new Error('Pick 3 to 5 board cards.');
    if (!(f.pot > 0) || !(f.stack > 0)) throw new Error('Enter the pot and the effective stack.');
    const n = board.length / 2;
    const bets = {};
    for (const st of ['flop', 'turn', 'river'].slice(n - 3)) bets[st] = { bet: String(f.bets[st][0] || ''), raise: String(f.bets[st][1] || '') };
    const args = { board, pot: Number(f.pot), stack: Number(f.stack), oop_range: f.oop, ip_range: f.ip, bets, cap: Math.round(f.cap) || 3, accuracy: accuracyOf(), max_iterations: maxItersOf(), mode: studyMode(), settle: 'early' };
    // Sims solves stop at the accuracy or earlier once the street's first decisions settle under the server's floor
    // (settle "early", results/sims_settled_2026-12-20); the status says which (stopLabel: Settled / Target).
    // Fast: the server picks the accuracy (and says what it reached).
    if (args.mode === 'fast') delete args.accuracy;
    if (f.threads > 0) args.threads = Math.round(f.threads);
    const bunching = bunchingArg(f);
    if (bunching !== undefined) args.bunching = bunching;
    // Rake, bet limits and ICM or FGS, all in big blinds (a cash game's dollars converted; postflopform.js).
    return Object.assign(args, limitArgs(f));
  }

  // ---------- memory: shown live, asked before a big tree ----------
  let memTimer = null;
  let memInfo = null; // { mb, available }
  function memoryCheck() {
    clearTimeout(memTimer);
    memTimer = setTimeout(async () => {
      try {
        const args = argsOf();
        stale.form(args);
        memInfo = await treeMemory(args);
        memEl.className = `small ${memInfo.mb > memInfo.availableMb * 0.7 ? 'err' : 'muted'}`;
        memEl.textContent = `Tree ≈ ${fmtMb(memInfo.mb)}${memInfo.availableMb ? `, ${fmtMb(memInfo.availableMb)} free on this machine` : ''}`;
      } catch (e) { memInfo = null; memEl.textContent = ''; }
    }, 500);
  }

  /** postflop_solve estimate_only (where the server has it): builds the tree and times a few iterations. */
  async function estimateTime() {
    let args;
    try { args = argsOf(); } catch (e) { formErr.textContent = e.message; formErr.hidden = false; return; }
    if (memInfo && memInfo.availableMb && memInfo.mb > memInfo.availableMb * 0.85) { toast('The tree does not fit in memory: no estimate.', 'error'); return; }
    estEl.hidden = false;
    estEl.textContent = 'Building the tree and timing a few iterations…';
    estBtn.disabled = true;
    try {
      const r = await runJob('postflop_solve', { ...args, estimate_only: true }).promise;
      const e = r.estimate || {};
      const range = Array.isArray(e.est_seconds_range) ? ` (${fmtSec(e.est_seconds_range[0])}–${fmtSec(e.est_seconds_range[1])})` : '';
      estEl.textContent = `About ${fmtSec(e.est_seconds)}${range} for ~${fmt.num(e.est_iterations, 0)} iterations on ${e.threads || 'all'} threads, ${fmtMb((e.memory_bytes || 0) / 1e6)}${e.fits_in_memory === false ? ', does NOT fit in memory' : ''}`;
    } catch (err) {
      estEl.textContent = /estimate_only|unknown field/.test(err.message) ? 'This server cannot estimate the time yet (no estimate_only); memory is shown above.' : err.message;
    } finally { estBtn.disabled = false; }
  }

  // ---------- solving ----------
  let job = null;
  let handle = null;
  let path = 'r:0';
  let node = null;
  let solveInfo = null; // the solve's result (game values, exploitability)
  let lockCompare = null;
  // Grid views beside the solved strategy (exploit.js): best response, WHY.
  let view = store.get('postflop.view', 'solved');
  const viewCache = new Map();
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

  async function startSolve() {
    if (job) return;
    formErr.hidden = true;
    let args;
    try { args = argsOf(); } catch (e) { formErr.textContent = e.message; formErr.hidden = false; return; }
    // Ask before a big tree.
    try {
      memInfo = await treeMemory(args);
      const big = memInfo.mb > 1000 || (memInfo.availableMb && memInfo.mb > memInfo.availableMb * 0.5);
      if (big) {
        const fits = !memInfo.availableMb || memInfo.storageMb < memInfo.availableMb * 0.85;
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
    if (handle) run('postflop_close', { handle }).catch(() => {});
    handle = null;
    node = null;
    path = 'r:0';
    lockCompare = null;
    solveTick++;
    trustState = { level: 1, points: [], on: false, hero: null };
    locks.reset();
    ladderReset();
    const started = Date.now();
    setBusy(true);
    pb.set(null, 'Building the tree…');
    job = runJob('postflop_solve', args, (p) => progress(p, started));
    try {
      const r = await job.promise;
      handle = r.handle;
      solveInfo = r;
      store.set('postflop.handle', handle);
      store.set('postflop.solvedArgs', args);
      store.set('postflop.solvedSpot', { oop: f.oopPos, ip: f.ipPos, model: f.model === 'chip' ? 'chip' : 'icm', pot: Number(f.pot), stack: Number(f.stack), board: f.board });
      stale.solved(args, formNow());
      locks.refresh();
      treeFile = null;
      treeAuto = null;
      autosaveTree();
      showAccuracy(r, args);
      toast(r.run?.cancelled ? 'Stopped: showing the strategy so far' : r.accuracy?.text ? `Solved: ${r.accuracy.text}` : `Solved: ${fmt.num(r.exploitability_pct, 2)}% of the pot exploitable`);
      await go('r:0');
      if (simOn) showSims('r:0');
    } catch (e) {
      formErr.textContent = e.message;
      formErr.hidden = false;
    } finally {
      job = null;
      setBusy(false);
    }
  }

  /** The accuracy line under the Solve button: what the answer reached, and Exact after a Fast answer. */
  function showAccuracy(r, args) {
    const a = r?.accuracy;
    if (!a) { accEl.hidden = true; return; }
    const tag = r.mode === 'fast' ? 'Fast' : 'Default';
    const from = a.default_from_cache ? ' (exact, from the fast pack / cache)' : r.cached ? ' (from the cache)' : '';
    clear(accEl, h('span', { class: `acc-tag acc-${r.mode}` }, tag), ' ', h('span', null, `${a.text}${from}`), stopBadge(r), bunchingBadge(r), unstableBadge(r), unsettledBadge(r), deviceBadge(r),
      a.exact_available ? button('Exact', () => exactSolve(args), { kind: 'sm', title: 'Solve this spot to the Default accuracy; when Fast kept the full tree, its solve is continued' }) : null);
    accEl.hidden = false;
  }

  /** How the solve stopped: Settled (the early stop) or Target; the numbers in the tooltip (simsmodel.js stopLabel). */
  function stopBadge(r) {
    const s = stopLabel(r);
    return s ? h('span', { class: `pill${s.kind === 'settled' ? ' accent' : s.kind === 'moving' ? ' warn' : ''}`, title: s.tip }, s.label) : null;
  }

  /** The bunching the solve used, or none and why (run.bunching; postflopform.js bunchingLabel). */
  function bunchingBadge(r) {
    const b = bunchingLabel(r);
    return b ? h('span', { class: 'pill', title: b.tip }, b.label) : null;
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
   *  usable, with the fix; being measured; measured slower). Nothing on a machine without a GPU. */
  function deviceBadge(r) {
    const run = r?.run;
    if (!run) return null;
    const note = run.device_note || '';
    if (run.device === 'gpu') return h('span', { class: 'pill accent', title: [run.gpu_kernel ? `Kernel ${run.gpu_kernel}` : '', note].filter(Boolean).join('\n') }, 'GPU');
    if (run.device === 'both') return h('span', { class: 'pill accent', title: `GPU share ${fmt.num(run.gpu_share, 2)}${note ? '\n' + note : ''}` }, 'CPU+GPU');
    if (run.device_warning) return h('span', { class: 'pill warn', title: run.device_warning }, 'CPU, GPU unavailable');
    if (note.startsWith('CPU while the GPU is being measured')) return h('span', { class: 'pill', title: note }, 'CPU, GPU being measured');
    if (note.startsWith('CPU: measured')) return h('span', { class: 'pill', title: note }, 'CPU');
    return null;
  }

  /** Exact after a Fast answer: the same spot in Default mode on the same handle (continued by the server where it can). */
  async function exactSolve(fastArgs) {
    if (job || !handle) return;
    const args = { ...fastArgs, mode: 'default', accuracy: accuracyOf(), handle };
    const started = Date.now();
    startPct = null;
    setBusy(true);
    pb.set(null, 'Solving to the Default accuracy…');
    job = runJob('postflop_solve', args, (p) => progress(p, started));
    job.exact = true;
    try {
      const r = await job.promise;
      handle = r.handle;
      solveInfo = r;
      solveTick++;
      autosaveTree();
      showAccuracy(r, args);
      toast(r.run?.continued_from != null ? `Exact (continued the Fast solve): ${r.accuracy?.text || ''}` : `Exact: ${r.accuracy?.text || ''}`);
      await go(path);
    } catch (e) {
      formErr.textContent = e.message;
      formErr.hidden = false;
    } finally {
      job = null;
      setBusy(false);
    }
  }

  /** Fast packs: the server's packs, how many spots are ready; run one (a job), or open one of its spots. */
  async function openPacks() {
    let list;
    try { list = (await run('fast_pack', { action: 'list' })).packs || []; } catch (e) { toast(e.message, 'error'); return; }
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
    draw(pick).catch((e) => clear(body, h('p', { class: 'err' }, e.message)));
    await dialog({ title: 'Fast packs', body: [h('p', { class: 'small muted' }, 'Spots solved ahead of time in Default mode (exact). During a break, the same spot answers at once, in Fast mode too. Answers are solved again after theta is updated.'),
      list.length > 1 ? segmented(list.map((p) => [p.name, p.name, p.title]), pick, (v) => draw(v), { label: 'Pack', small: true }) : null, body], width: 720, buttons: [['Close', null]] });
  }

  async function runPack(name) {
    if (job) return;
    const started = Date.now();
    setBusy(true);
    pb.set(null, `Fast pack ${name}…`);
    job = runJob('fast_pack', { action: 'run', pack: name }, (p) => { pb.set(p.fraction ?? null, `${p.status || ''}, ${fmtSec((Date.now() - started) / 1000)}`); });
    try {
      const r = await job.promise;
      toast(`${name}: ${r.ready} of ${r.spots} spots ready${r.failed?.length ? `, ${r.failed.length} failed` : ''}${r.cancelled ? ' (stopped)' : ''}`);
    } catch (e) { toast(e.message, 'error'); } finally { job = null; setBusy(false); }
  }

  /** A pack spot into the form (pot, stack, ranges, sizes, board) and solved: the cache answers a ready spot. */
  function openPackSpot(a) {
    // The pack's question exactly: nothing of the form's last spot stays (postflopform.js).
    f = spotForm(f, solveSpotFields(a).fields);
    if (a.accuracy) f.accuracy = a.accuracy;
    store.set('postflop.form', f);
    drawForm();
    startSolve();
  }

  function progress(p, started) {
    const elapsed = (Date.now() - started) / 1000;
    const est = p.estimate;
    let t = p.status || '';
    if (p.exploitability_pct != null) t = `${fmt.num(p.exploitability_pct, 2)}% exploitable, ${fmt.num(p.iterations, 0)} it`;
    if (p.spike_guard) t += `, spike guard to ${fmt.num(p.spike_guard.max_iterations, 0)} it`;
    t += `, ${fmtSec(elapsed)}`;
    if (est?.est_seconds) t += ` of ~${fmtSec(est.est_seconds)}`;
    if (est?.memory_bytes) t += `, ${fmtMb(est.memory_bytes / 1e6)}`;
    // Progress toward the accuracy target (log scale), else iterations.
    let frac = p.fraction ?? null;
    // Fast: the server's target (the mode's x-fast.accuracy_pct, 1.5); Default: the form's.
    const target = studyMode() === 'fast' && !job?.exact ? 1.5 : accuracyOf();
    if (p.exploitability_pct > 0 && target > 0) {
      const start = Math.max(p.exploitability_pct, startPct ??= p.exploitability_pct * 1.0001);
      frac = Math.max(frac || 0, Math.min(1, Math.log(start / p.exploitability_pct) / Math.log(start / target)));
    }
    pb.set(frac, t);
    const mini = progressBar();
    mini.set(frac, '');
    setStatus(h('span', { class: 'small muted' }, `Postflop ${fmtSec(elapsed)}`), mini.el);
  }
  let startPct = null;

  function setBusy(on) {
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
  const study = createStudy({ onFilter: () => draw() });
  const pair = sideBySide(rv);
  let studyPath = null;
  const centerBody = h('div', { class: 'center-body' });
  const locks = createLocks({ handle: () => handle, go: (p) => goLine(p), resolve: () => resolveAgain(), onChange: () => { solveTick++; markTree(true); go(path); }, onBest: () => setView('best'), onModel: () => toggleTrustDrop() });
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
      pot: Number(solveInfo?.spot?.pot ?? solveInfo?.pot ?? sp.pot ?? f.pot),
      stack: Number(solveInfo?.spot?.stack ?? solveInfo?.stack ?? sp.stack ?? f.stack),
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
        classic: (q) => { showSetup(); go(q); },
        flopReport: (n) => reports.flop(null, null, n?.actorKey === 'ip' ? 'reply' : 'first'),
        turnReport: (c) => { const q = at(c); if (q) reports.turn(q); },
        riverReport: (c) => { const q = at(c); if (q) reports.river(q); },
        stop: () => stopLabel(solveInfo),
        bunching: () => bunchingLabel(solveInfo),
      });
      reports = reportsFor(sims, { pos, info, model });
      sims.solveTick = solveTick;
      simsHandle = handle;
      clear(simHost, sims.el);
    }
    simOn = true;
    store.set('postflop.simView', true);
    el.hidden = true;
    simHost.hidden = false;
    sims.open(p).catch((e) => toast(e.message, 'error'));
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
      const n = enrichNode(await run('postflop_node', { handle, line: p, hands: true }));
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
      if (/no postflop spot/.test(e.message)) { handle = null; emptyState('The solved spot is gone (server restarted?): solve again'); return; }
      toast(e.message, 'error');
    }
  }

  function decoOf(n) {
    return decorate((n.actions || []).map((a) => ({ ...a, kind: a.allin ? 'allin' : a.action, size: a.amount ?? 0, label: a.label })));
  }

  function draw() {
    // line: board, then each step
    clear(lineEl);
    lineEl.append(h('button', { type: 'button', class: 'ln-step', title: 'Back to the root (Home)', onclick: () => go('r:0') }, h('span', { class: 'ln-board' }, boardCards(solveInfo?.board || history[0]?.node.board || ''))));
    history.forEach((st, i) => {
      const next = history[i + 1];
      if (!next) {
        lineEl.append(h('span', { class: 'ln-sep' }, '›'));
        const label = st.node.type === 'decision' ? [h('b', null, st.node.player), h('span', { class: 'faint' }, 'to act')] : st.node.type === 'chance' ? [h('span', { class: 'faint' }, 'next card')] : [h('span', { class: 'faint' }, 'end of hand')];
        lineEl.append(h('span', { class: 'ln-step current', 'aria-current': 'step' }, label, st.node.locked ? icon(ICONS.lock, 12) : null));
        return;
      }
      const tok = next.path.slice(st.path.length + 1);
      lineEl.append(h('span', { class: 'ln-sep' }, '›'));
      if (st.node.type === 'chance') {
        lineEl.append(h('button', { type: 'button', class: 'ln-step', onclick: () => go(st.path), title: 'Pick another card' }, cardEl(tok, true)));
      } else {
        const a = decoOf(st.node).find((x) => x.token === tok);
        lineEl.append(h('button', { type: 'button', class: 'ln-step', onclick: () => go(st.path), title: `Back to ${st.node.player}'s decision` },
          h('b', null, st.node.player), h('span', { class: 'ln-act' }, h('span', { class: 'sw', style: { background: a?.color } }), a?.label || tok), st.node.locked ? icon(ICONS.lock, 12) : null));
        // Branch: take another action at this past decision (the line from there on is dropped).
        const others = decoOf(st.node).filter((x) => x.token !== tok);
        if (others.length) {
          const sel = h('select', { class: 'ln-branch', 'aria-label': `Another action for ${st.node.player} here`, title: 'Take another action here' },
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
      h('span', null, h('b', null, node.player), ' to act'),
      h('span', null, 'Pot ', h('b', null, `${fmt.bb(node.pot)} bb`)),
      node.to_call > 0 ? h('span', null, 'To call ', h('b', null, `${fmt.bb(node.to_call)} bb`)) : null,
      h('span', null, 'Board ', h('span', { class: 'ln-board' }, boardCards(node.board))),
      node.locked ? h('span', { class: 'pill lock' }, 'nodelocked') : null,
      // Nodelocks changed and no solve since (undo, lock only, incentives): the mixes shown are from before.
      node.stale ? h('span', { class: 'pill warn', title: node.stale }, 'Not re-solved') : null);
    clear(actsEl, deco.map((a, i) => {
      const b = h('button', { type: 'button', class: 'act-btn', title: `${a.label} (${i + 1})` },
        h('span', { class: 'ab-c', style: { background: a.color } }),
        h('span', { class: 'ab-t' }, h('span', { class: 'ab-l' }, a.label), h('span', { class: 'ab-f' }, kv(fmt.pct1(a.frequency), a.ev != null ? ['EV', fmt.num(a.ev, 2)] : null))),
        i < 9 ? h('kbd', null, String(i + 1)) : null);
      b.addEventListener('click', () => go(`${path}:${a.token}`));
      return b;
    }));
    studyPass = (x) => study.matches(x.hand);
    const cells = study.filter ? filteredCells(node.hands || [], node.actions.length) : new Array(169).fill(null);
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
    rv.setTitle(`${node.player} strategy${study.filter ? `, ${study.filter.label}` : ''}`);
    // Under a study filter the legend gives the filtered combos' frequencies, not the node's.
    rv.set({ actions: study.filter ? deco.map((a) => ({ ...a, frequency: undefined, ev: undefined })) : deco, cells, combos, unit: node.ev_units === 'payout' ? '$' : 'bb', evUnits: evUnitsOf(), ...eqrExtras() });
    const viewSeg = segmented([['solved', 'Solved', 'The solved strategy'], ['best', 'Best response', 'Each hand\'s best reply to the other player as he plays now, locks included, without solving again (B)'], ['why', 'Insights', 'Insights: why hands bet, the gain over the check split into value, bluff, denial and draw (W)'], ['ladder', 'Ladder', 'Exploit ladder: a leak locked in steps, each solved again (X)']], view, (v) => setView(v), { label: 'Grid view', small: true });
    actsEl.append(viewSeg, button('Quiz', () => quiz(), { kind: 'ghost', title: 'Trainer: a hand from this range, you choose, the solver grades (Q)', keys: 'Q' }));
    if (String(node.board || '').replace(/[\s,]/g, '').length === 8) actsEl.append(button('Turn cards…', () => openTurnCards({ handle, path, onPick: (p) => go(p) }), { kind: 'ghost', title: 'This turn decision by what the turn card did to the flop: overcard, pairs, flush card, straight card, blank' }));
    const alt = altView(deco);
    const opp = node.player === 'OOP' ? 'ip' : 'oop';
    const ow = new Float64Array(169);
    for (const [name, c] of Object.entries(node.players?.[opp]?.grid || {})) { const k = CLASS_INDEX.get(name); if (k != null) ow[k] = c / combosIn(k); }
    pair.set([{ id: opp, label: opp.toUpperCase(), weights: ow }], opp);
    if (alt?.replace) clear(centerBody, h('div', { class: 'rv' }, nodeHead, actsEl), alt.panel);
    else clear(centerBody, h('div', { class: 'rv' }, nodeHead, actsEl, pair.el), alt?.panel, study.el, comboTable(deco));
    if (studyPath !== `${handle}|${path}`) { studyPath = `${handle}|${path}`; study.load(handle, path, deco).then(() => study.setNode(node)); }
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
  const unitOf = () => (node.ev_units === 'payout' ? '$' : 'bb');

  /** The EV units of a payout-model (ICM) node, GTO Wizard's, for the range viewer's unit select: chip EV in bb
   *  (the default), CSTE, CSTE % of pot, $EV and TEQ, then the engine's own $ equity. The API gives the numbers
   *  (postflop_node's icm_units: each player's value of folding now and what one payout unit is in each unit,
   *  theta-payout evunits), so every unit here is (EV − fold value) × that. None under chip EV. */
  function evUnitsOf() {
    if (node?.ev_units !== 'payout' || node.type !== 'decision') return undefined;
    const units = [];
    if (Object.values(node.grid || {}).some((g) => g?.chip_ev != null)) {
      units.push({ id: 'bb', label: 'bb', symbol: 'bb', title: 'Chip EV in big blinds: the same strategies valued in chips', value: (c) => c.chip ?? null });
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
      const chips = `${fmt.num(iu.chips_in_play, 1)} bb in play`;
      unit('cste', 'CSTE', 'bb CSTE', per.cste, false, `Chip-scaled tournament equity: $EV × chips in play ÷ prizes left, in bb (${chips}, ${fmt.num(iu.prizes_left, 0)} left); folding = 0`);
      unit('pot', 'CSTE % of pot', '% of pot', per.cste_pot, true, `CSTE ÷ the pot (${fmt.bb(iu.pot)} bb): the share of the pot's value the hand captures`);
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
        if (!v) return h('div', { class: 'hd-eq opp small' }, `${opp.toUpperCase()}: not in range`);
        return h('div', { class: 'hd-eq opp small', title: `${opp.toUpperCase()} with ${CLASS_NAMES[k]} at this node (not to act). ${EQR_HELP}` },
          kv(...[h('b', null, `${opp.toUpperCase()} ${CLASS_NAMES[k]}`),
            h('span', { class: 'num' }, `EV ${fmt.signed(v.ev, 2)} ${unit}`),
            v.chip_ev !== undefined ? h('span', { class: 'num' }, `chip EV ${fmt.signed(v.chip_ev, 2)} bb`) : null,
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
      const op = view === 'best' ? 'postflop_exploit' : 'postflop_why';
      const args = { handle, line: path };
      if (view === 'why' && whyTarget) args.target = whyTarget;
      run(op, args).then((x) => viewCache.set(key, x), (e) => viewCache.set(key, { error: e.message })).then(() => { if (viewKey() === key && node) draw(); });
    }
    if (!r || r.loading) return { panel: h('p', { class: 'small muted' }, view === 'best' ? 'Working out the best response…' : 'Splitting each hand\'s gain over the opponent\'s range (a flop takes a while)…') };
    if (r.error) return { panel: h('p', { class: 'small err' }, r.error) };
    if (view === 'best') {
      const bv = bestResponseView(r, node, deco);
      rv.setTitle(`${node.player} best response`);
      rv.set({ ...withEq(bv), unit: unitOf(), ...eqrExtras() });
      const t = r.totals || {};
      return { panel: h('div', { class: 'sec' },
        h('div', { class: 'sec-t' }, h('span', null, 'Best response'), h('span', { class: 'faint' }, 'no re-solve')),
        h('p', { class: 'small muted' }, `Each hand's best reply from here on to ${node.player === 'OOP' ? 'IP' : 'OOP'} as he plays now (his locks included), pure per combo. Cell weights are the solved reach.`),
        h('dl', { class: 'kv' },
          h('dt', null, 'Solved EV'), h('dd', null, `${fmt.num(t.ev, 2)} ${unitOf()}`),
          h('dt', null, 'Best response EV'), h('dd', null, `${fmt.num(t.best_ev, 2)} ${unitOf()}`),
          h('dt', null, 'Gain a hand'), h('dd', null, `${fmt.signed(t.gain, 3)} ${unitOf()}`))) };
    }
    const filterKind = whyPreview ?? whyPin;
    rv.setTitle(`${node.player}: why ${r.target?.label || 'bet'}${filterKind ? `, ${filterKind}` : ''}`);
    rv.set({ ...withEq(whyView(r, filterKind)), unit: unitOf(), ...eqrExtras() });
    const targets = deco.filter((a) => a.kind === 'bet' || a.kind === 'raise' || a.kind === 'allin').map((a) => ({ index: a.index, label: a.label, token: a.token }));
    return { panel: whyPanel(r, {
      pinned: whyPin,
      targets,
      onTarget: (t) => { whyTarget = t.token; draw(); },
      onPreview: (k) => { whyPreview = k; const c = viewCache.get(viewKey()); if (c && !c.loading && !c.error) { rv.setTitle(`${node.player}: why ${c.target?.label || 'bet'}${(k ?? whyPin) ? `, ${k ?? whyPin}` : ''}`); rv.set({ ...withEq(whyView(c, whyPreview ?? whyPin)), unit: unitOf(), ...eqrExtras() }); } },
      onPin: (k) => { whyPin = k; whyPreview = null; draw(); },
    }) };
  }

  // ---------- exploit ladder (ladder.js, laddermodel.js) ----------
  /** Our position names for OOP and IP. */
  function ladderNames() {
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
      names: ladderNames(),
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
      onExport: (format) => exportLadder(format),
      onSaved: async (i) => {
        const base = ladder.base?.handle || handle;
        const r = await run('postflop_ladders', { handle: base, index: i }).catch((e) => { toast(e.message, 'error'); return null; });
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
    try { args = ladderArgs({ handle, line: path, leak: ladderSetup.leak, steps: ladderSetup.steps, earlier: ladderSetup.earlier, accuracy: f.accuracy, maxIterations: f.maxIterations, saveTo: `work/ladders/${Date.now()}` }); } catch (e) { toast(e.message, 'error'); return; }
    const started = Date.now();
    setBusy(true);
    pb.set(null, 'Ladder: solving the steps…');
    job = runJob('postflop_ladder', args, (p) => { progress(p, started); if (p.ladder) setStatus(`Ladder step ${p.ladder.step} of ${p.ladder.steps} (+${p.ladder.points})`); });
    stopBtn.hidden = false;
    try {
      const r = await job.promise;
      closeSteps();
      ladder = { ...ladder, record: r, base: { handle, path }, picked: 'theory', reply: 0, savedIndex: r.index, loadedFor: null };
      toast(r.cancelled ? 'Ladder stopped: the steps so far' : 'Ladder solved');
      draw();
    } catch (e) { toast(e.message, 'error'); } finally { job = null; setBusy(false); setStatus(); }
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
    } catch (e) { toast(e.message, 'error'); } finally { setStatus(); }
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
    locks.refresh();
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
    } catch (e) { toast(e.message, 'error'); }
  }

  async function goLine(p) {
    const toks = p.split(':');
    for (let i = 2; i <= toks.length; i++) await go(toks.slice(0, i).join(':'));
  }

  async function resolveAgain() {
    if (!handle || job) return;
    const started = Date.now();
    setBusy(true);
    pb.set(null, 'Solving again with the locks…');
    job = runJob('postflop_resolve', { handle, accuracy: accuracyOf(), max_iterations: maxItersOf() }, (p) => progress(p, started));
    try {
      await job.promise;
      solveTick++;
      locks.solved();
      toast('Solved again');
      await go(path);
    } catch (e) { toast(e.message, 'error'); } finally { job = null; setBusy(false); }
  }

  /** Play as model (models.js) as a job with the page's progress. */
  async function runModel(op, args) {
    if (!handle || job) return null;
    const started = Date.now();
    setBusy(true);
    pb.set(null, args.off ? 'Removing the model…' : 'Locking the model and solving…');
    job = runJob(op, { ...args, accuracy: accuracyOf(), max_iterations: maxItersOf() }, (p) => progress(p, started));
    try { return await job.promise; } finally { job = null; setBusy(false); }
  }

  async function runTrust(level) {
    if (!handle || job) return;
    const started = Date.now();
    setBusy(true);
    pb.set(null, level === 'sweep' ? 'Sweeping trust levels…' : level == null ? 'Turning trust off…' : `Solving at trust ${Math.round(level * 100)}%…`);
    const args = { handle, accuracy: accuracyOf(), max_iterations: maxItersOf() };
    if (level === 'sweep') args.sweep = true;
    else args.trust = level;
    job = runJob('postflop_trust', args, (p) => progress(p, started));
    try {
      const r = await job.promise;
      solveTick++;
      locks.solved();
      if (level === 'sweep') trustState.points = r.points || [];
      else if (level != null) { const pt = (r.points || [])[0]; if (pt) trustState.points = [...trustState.points.filter((x) => Math.abs(x.trust - pt.trust) > 1e-9), pt]; }
      trustState.on = r.trust != null;
      trustState.level = r.trust ?? 1;
      trustState.hero = r.hero || trustState.hero;
      await locks.refresh();
      toast(level == null ? 'Trust the read: off' : `Trust ${Math.round((r.trust ?? 0) * 100)}%: ${r.hero} plays this level now`);
      await go(path);
    } catch (e) { toast(e.message, 'error'); } finally { job = null; setBusy(false); }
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
    clear(nodeHead, h('span', null, 'Board ', h('span', { class: 'ln-board' }, boardCards(node.board))), h('span', null, `${cards.length} cards can come`));
    if (studyPath !== `${handle}|${path}`) { studyPath = `${handle}|${path}`; study.load(handle, path, []); }
    clear(centerBody, h('div', { class: 'rv', style: { maxWidth: '640px' } }, nodeHead, h('h2', null, node.board && node.board.length >= 8 ? 'Pick the river' : 'Pick the turn'), deck,
      h('p', { class: 'small muted' }, 'Then ← → step through the cards and compare.'),
      node.board && node.board.replace(/[\s,]/g, '').length === 6 ? button('Turn cards…', () => openTurnCards({ handle, path, isChance: true, onPick: (p) => go(p) }), { kind: 'ghost', title: 'The first turn decision by what the turn card does to the flop: overcard, pairs, flush card, straight card, blank' }) : null), study.el);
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
      const v = createRangeViewer({ title: who.toUpperCase(), compact: true, showDetail: false });
      v.setRange(w, { label: 'Range' });
      v.el.querySelector('.rv-tools').append(button('Edit', () => { handoff.editor = expandClasses(w); location.hash = '#/ranges'; }, { kind: 'ghost sm', title: 'Open in the range editor' }));
      rangesRow.append(h('div', null, v.el, h('p', { class: 'small muted', title: EQR_HELP }, rangeValuesText(p))));
    }
    parts.push(h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Ranges here', helpLink('eqr')), rangesRow));
    if (deco) parts.push(lockSection(deco));
    if (deco && handle) parts.push(playAsModelSection({ handle: () => handle, busy: () => !!job, runJobFn: (op, args) => runModel(op, args), onDone: async () => { solveTick++; locks.solved(); await locks.refresh(); await go(path); } }));
    if (deco && locks.count) parts.push(h('div', { class: 'sec' }, trustPanel({ ...trustState, unit: unitOf() }, (lv) => runTrust(lv))));
    if (solveInfo) {
      const r = node.results || solveInfo;
      parts.push(h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Solve'),
        h('dl', { class: 'kv' },
          h('dt', null, 'OOP game value'), h('dd', null, `${fmt.num(r.game_value?.oop, 2)} bb`),
          h('dt', null, 'IP game value'), h('dd', null, `${fmt.num(r.game_value?.ip, 2)} bb`),
          h('dt', null, 'Exploitable'), h('dd', null, `${fmt.num(r.exploitability_pct, 3)}% of the pot`, solveInfo.accuracy_warning ? [' ', unstableBadge(solveInfo)] : null, solveInfo.settle_warning ? [' ', unsettledBadge(solveInfo)] : null),
          h('dt', null, 'Iterations'), h('dd', null, fmt.num(r.iterations, 0)),
          solveInfo.tree?.memory_mb ? [h('dt', null, 'Tree memory'), h('dd', null, fmtMb(solveInfo.tree.memory_mb))] : null),
        h('div', { class: 'rin-btns' }, button('Save…', () => saveTree(), { kind: 'sm', title: 'Save the solved tree: theta\'s .theta (default; exact, or strategy16 for viewing) or Pio\'s .cfr' }))));
    }
    clear(sideBody, parts);
  }

  /** A range's EV · EQ · EQR line (postflop_node's players.*.values; EQR only at a decision). */
  function rangeValuesText(p) {
    const v = p.values || {};
    const ev = v.ev ?? p.ev;
    const eq = v.eq ?? p.equity;
    const unit = unitOf();
    const chip = v.chip_ev !== undefined ? ` (chip EV ${fmt.num(v.chip_ev, 2)} bb)` : '';
    const eqr = nodeHasEqr() ? `, EQR ${v.eqr != null ? fmt.pct(v.eqr) : '–'}` : '';
    return `EV ${fmt.num(ev, 2)} ${unit}${chip}, EQ ${fmt.pct1(eq)}${eqr}`;
  }

  function lockSection(deco) {
    const sel = rv.selected;
    const s = h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Nodelock this decision', node.locked ? h('span', { class: 'pill lock', title: 'This decision\'s strategy is fixed' }, 'nodelocked') : null));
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
        button('Exploit…', () => setView('ladder'), { kind: 'sm', title: 'Exploit ladder: lock a leak in steps (+5, +10, +20 points) and solve each again (X)' }),
        node.locked ? button('Unlock', () => doLock({ unlock: true }), { kind: 'sm danger' }) : null));
    if (lockCompare) {
      const b = lockCompare.before?.game_value || {};
      const a = lockCompare.after?.game_value || {};
      s.append(h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Game value'), h('th', { class: 'num' }, 'Before'), h('th', { class: 'num' }, 'After'), h('th', { class: 'num' }, 'Change'))),
        h('tbody', null, ['oop', 'ip'].map((p) => h('tr', null, h('td', null, p.toUpperCase()), h('td', { class: 'num' }, fmt.num(b[p], 2)), h('td', { class: 'num' }, fmt.num(a[p], 2)), h('td', { class: 'num' }, fmt.signed((a[p] ?? 0) - (b[p] ?? 0), 2)))))),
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

  async function doLock(extra) {
    if (!handle) return;
    const solveNow = lockOpts.solve !== false;
    const beforeLock = await locks.capture(path).catch(() => null);
    extra = { ...extra, ...(lockOpts.freeze && !extra.unlock ? { freeze_line: true } : {}), ...(solveNow ? {} : { max_iterations: 0 }) };
    pb.el.hidden = false;
    pb.set(null, extra.unlock ? 'Unlocking and solving again…' : 'Locking and solving again…');
    solveBtn.disabled = true;
    const started = Date.now();
    const lockedPath = path;
    const before = await responses(lockedPath).catch(() => []);
    job = runJob('postflop_lock', { handle, line: path, accuracy: accuracyOf(), max_iterations: maxItersOf(), ...extra }, (p) => progress(p, started));
    stopBtn.hidden = false;
    try {
      const r = await job.promise;
      const after = await responses(lockedPath).catch(() => []);
      lockCompare = { ...r, path: lockedPath, replies: before.map((b) => ({ ...b, after: after.find((x) => x.token === b.token)?.actions || [] })) };
      solveTick++;
      for (const fp of r.frozen || []) await locks.record(fp, null, solveNow);
      await locks.record(lockedPath, beforeLock, solveNow);
      if (solveNow) locks.solved();
      toast(extra.unlock ? (solveNow ? 'Unlocked; solved again' : 'Unlocked: Re-solve when ready') : solveNow ? 'Nodelocked; solved again' : 'Nodelocked: Re-solve when ready');
      await go(path);
    } catch (e) { toast(e.message, 'error'); } finally { job = null; setBusy(false); }
  }

  /** The nodelock panel (nodelock.js): its edits run as postflop_lock jobs with this page's progress bar. */
  function openPanel(deco) {
    if (!handle || node.type !== 'decision') return;
    const lockedPath = path;
    openNodelock({
      names: (() => { const n = ladderNames(); return { OOP: n.oop, IP: n.ip }; })(),
      handle, path: lockedPath, node, deco, accuracyPct: accuracyOf(),
      runLock: async (args) => {
        pb.el.hidden = false;
        pb.set(null, 'Nodelocking and solving again…');
        solveBtn.disabled = true;
        const started = Date.now();
        job = runJob('postflop_lock', { accuracy: accuracyOf(), max_iterations: maxItersOf(), ...args }, (p) => progress(p, started));
        stopBtn.hidden = false;
        try { return await job.promise; } finally { job = null; setBusy(false); }
      },
      onDone: async () => { solveTick++; locks.solved(); await locks.refresh(); await go(lockedPath); },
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

  /** Paint the hands that take one action with the range editor; the other actions share the rest as they did. */
  async function lockPaint(deco) {
    const pick = await dialog({ title: 'Nodelock by painting', body: h('p', null, 'Which action\'s hands do you want to paint? Each combo\'s weight becomes how often it takes the action.'), buttons: [['Cancel', null], ...deco.map((a) => [a.label, a.index, ''])] });
    if (pick == null) return;
    const a = deco.find((x) => x.index === pick);
    const hands = (node.hands || []).filter((x) => x.weight > 0);
    const initial = new Float64Array(1326);
    for (const x of hands) initial[comboIndex(canonCombo(x.hand))] = x.strategy?.[pick] ?? 0;
    const w = await openRangeEditor({ title: `Lock: how often each combo takes ${a.label}`, initial });
    if (!w) return;
    const strategy = {};
    const n = node.actions.length;
    for (const x of hands) {
      const fa = Math.max(0, Math.min(1, w[comboIndex(canonCombo(x.hand))]));
      const old = x.strategy || [];
      const rest = 1 - (old[pick] ?? 0);
      const row = new Array(n).fill(0);
      for (let i = 0; i < n; i++) row[i] = i === pick ? fa : rest > 1e-9 ? ((old[i] ?? 0) / rest) * (1 - fa) : (1 - fa) / (n - 1);
      strategy[x.hand] = row;
    }
    await doLock({ strategy });
  }

  async function lockFrequencies(deco) {
    const inputs = deco.map((a) => h('input', { type: 'number', min: 0, max: 100, step: 1, value: Math.round((a.frequency ?? 0) * 100), style: { width: '80px' } }));
    let fit = lockOpts.fit || 'ev';
    const FITS = { ev: 'The hands that lose least by switching switch, in EV order; the last hand in part (GTO Wizard\'s way). Instant, but a perfect counter can punish it.', scale: 'Every hand\'s frequency of the action changes by the same factor (the other actions in proportion): the solution keeps its shape; a hand that never took the action still does not when it goes down.', exploit: 'The solve finds the way to your number that gives the other player the least (a price per action tuned while solving), then locks it. Takes a solve.' };
    const fitText = h('p', { class: 'small muted' }, FITS[fit]);
    const fitSeg = segmented([['ev', 'Least EV loss'], ['scale', 'Scale'], ['exploit', 'Least exploitable']], fit, (v) => { fit = v; lockOpts.fit = v; store.set('postflop.lockOpts', lockOpts); fitText.textContent = FITS[v]; }, { label: 'Which hands change', small: true });
    const ok = await dialog({
      title: 'Nodelock overall frequencies',
      body: [h('div', { class: 'kv' }, deco.map((a, i) => [h('dt', null, h('span', { class: 'sw', style: { background: a.color } }), a.label), h('dd', null, inputs[i], ' %')])),
        h('div', { class: 'row', style: { alignItems: 'center', gap: '8px' } }, h('span', { class: 'small muted' }, 'Which hands change'), fitSeg), fitText],
      buttons: [['Cancel', null], ['Nodelock and solve', true, 'primary']],
    });
    if (!ok) return;
    const target = inputs.map((x) => Math.max(0, Number(x.value) || 0));
    const sum = target.reduce((a, b) => a + b, 0);
    if (!(sum > 0)) return;
    const shares = target.map((x) => x / sum);
    if (fit !== 'ev') {
      // The server fits one action's share (the others keep their proportions): the one changed most.
      let j = 0;
      deco.forEach((a, i) => { if (Math.abs(shares[i] - (a.frequency ?? 0)) > Math.abs(shares[j] - (deco[j].frequency ?? 0))) j = i; });
      await doLock({ frequency: { action: deco[j].token, frequency: shares[j] }, fit });
      return;
    }
    const strategy = fillByEv(node.hands || [], deco, shares);
    await doLock({ strategy });
  }

  async function lockHand(deco, name) {
    const cell = node.grid?.[name];
    const inputs = deco.map((a) => h('input', { type: 'number', min: 0, max: 100, step: 1, value: Math.round((cell?.strategy?.[a.index] ?? 0) * 100), style: { width: '80px' } }));
    const ok = await dialog({ title: `Nodelock ${name}`, body: [h('div', { class: 'kv' }, deco.map((a, i) => [h('dt', null, h('span', { class: 'sw', style: { background: a.color } }), a.label), h('dd', null, inputs[i], ' %')])), h('p', { class: 'small muted' }, 'Every combo of the hand plays this mix; the other hands keep their solved strategy. The decision is nodelocked and solved again.')], buttons: [['Cancel', null], ['Nodelock and solve', true, 'primary']] });
    if (!ok) return;
    const row = new Array(node.actions.length).fill(0);
    deco.forEach((a, i) => { row[a.index] = Math.max(0, Number(inputs[i].value) || 0); });
    await doLock({ strategy: { [name]: row } });
  }

  function publishRanges() {
    const where = `${solveInfo?.board || ''} ${history.slice(1).map((x) => x.path.split(':').pop()).join(' ')}`.trim();
    handoff.ranges = ['oop', 'ip'].map((who) => {
      const p = node.players?.[who];
      if (!p) return null;
      const w = new Float64Array(169);
      for (const [name, c] of Object.entries(p.grid || {})) { const k = CLASS_INDEX.get(name); if (k != null) w[k] = c / combosIn(k); }
      return { label: who.toUpperCase(), where: `at ${where} (postflop)`, weights: Array.from(w) };
    }).filter((x) => x && x.weights);
  }

  async function saveTree() {
    if (!handle) { toast('Solve or open a spot first.'); return; }
    const target = await saveDialog({ kind: 'postflop', name: `postflop/${(solveInfo?.board || 'spot').replace(/\s+/g, '')}`, title: 'Save the solved tree' });
    if (!target) return;
    try {
      const r = await run('postflop_save', { handle, save: target.path, ...(target.precision ? { precision: target.precision } : {}) });
      recent.add({ path: target.path, kind: 'postflop', format: target.precision ? `theta ${target.precision}` : target.format });
      if (target.format === 'theta' && target.precision !== 'strategy16') treeFile = target.path;
      markTree(false);
      toast(`Saved ${r.file || target.path}${r.bytes ? ` (${(r.bytes / 1e6).toFixed(1)} MB)` : ''}`);
    } catch (e) { toast(e.message, 'error'); }
  }
  async function openSaved() {
    const path = await openDialog({ kind: 'postflop' });
    if (!path) return;
    try { await routeOpen(path, 'postflop', openTree); } catch (e) { toast(e.message, 'error'); }
  }
  async function openTree(path, kind) {
    if (kind === 'report') { await openSavedReport(path); return; }
    setStatus(`Opening ${path}…`);
    try {
      const r = await run('postflop_load', { file: path });
      ladderReset();
      if (handle) run('postflop_close', { handle }).catch(() => {});
      handle = r.handle;
      solveInfo = r;
      store.set('postflop.handle', handle);
      store.set('postflop.solvedArgs', null);
      store.set('postflop.solvedSpot', { oop: 'OOP', ip: 'IP', model: r.spot?.equity && r.spot.equity.model !== 'chip_ev' ? 'icm' : 'chip', file: path });
      stale.clear();
      solveTick++;
      locks.reset();
      locks.refresh();
      recent.add({ path, kind: 'postflop', format: path.split('.').pop() });
      treeFile = /\.theta$/i.test(path) ? path : null;
      treeAuto = null;
      markTree(false);
      if (r.spot) { f = spotForm(f, solveSpotFields(r.spot).fields); store.set('postflop.form', f); drawForm(); }
      history.length = 0;
      await go('r:0');
      if (simOn) showSims('r:0');
    } catch (e) { toast(e.message, 'error'); } finally { setStatus(); }
  }

  function back() { if (history.length > 1) go(history[history.length - 2].path); }

  /** Trainer at this decision: hands dealt from the range of the player to act. */
  function quiz() {
    if (!node || node.type !== 'decision') { toast('Go to a decision to quiz yourself.'); return; }
    const deco = decoOf(node);
    const where = `${node.player} on ${node.board}${history.length > 1 ? ` after ${history.slice(1).map((x) => x.path.split(':').pop()).join(' ')}` : ''}`;
    openTrainer({ title: `Quiz: ${where}`, deal: () => postflopDeal(node, deco, (hand) => study.matches(hand)), unit: node.ev_units === 'payout' ? '$' : 'bb', board: node.board });
  }

  /** The spot of the form without its board: what a flop report solves on every flop. */
  function reportSpot() {
    let args;
    try { args = argsOf(); } catch (e) { if (!/board/i.test(e.message)) throw e; args = argsOf({ noBoard: true }); }
    const { board, ...spot } = args;
    void board;
    return spot;
  }
  /** The flop report: on the Sims screen of the solved spot, else on its own page; `classic` opens the report dialog
   *  (settings, best size, compare, CSV, Insights). */
  function flopReport(classic = false) {
    let spot;
    try { spot = reportSpot(); } catch (e) { toast(e.message, 'error'); return; }
    if (classic) { showReport(spot, null); return; }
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
  /** The reports on screen changed (a flop report finished, a turn or river report was read): Save Report keeps them all. */
  function noteReports(st) {
    const fresh = st.flop && st.flop !== lastReport?.flop;
    lastReport = { ...(lastReport || {}), flop: st.flop || lastReport?.flop || null, request: st.request || lastReport?.request || null, turn: st.turn, river: st.river, path: fresh ? null : lastReport?.path || null };
    desktop.refreshMenu();
    if (fresh && !st.flop.cached && !st.fromFile) {
      const r = st.flop;
      const n = r.flops?.length || 0;
      autosave({ kind: 'report', name: `Flop report ${n} flops`, detail: 'Report', write: (p) => run('postflop_report_save', { path: p, flop: r, ...(st.request ? { request: st.request } : {}), overwrite: true }) })
        .then((p) => { if (p && lastReport?.flop === r) lastReport.path = p; });
    }
  }

  // ---------- report files (postflop_report_save / _load) and the desktop app's File menu ----------
  let lastReport = null; // { flop, request, turn, river, path }: the report on screen, for Save Report
  function showReport(spot, saved) {
    reportHooks({
      saved,
      onReport: (r, request) => {
        if (r.partial || r.cancelled) return;
        lastReport = { ...(lastReport || {}), flop: r, request };
        reports?.setFlop(r, request);
        desktop.refreshMenu();
        const n = r.flops?.length || 0;
        autosave({ kind: 'report', name: `Flop report ${n} flops`, detail: 'Report', write: (p) => run('postflop_report_save', { path: p, flop: r, request, overwrite: true }) })
          .then((p) => { if (p && lastReport?.flop === r) lastReport.path = p; });
      },
      onSave: () => saveReport(),
    });
    openReport({ spot, onPick: (flop) => { f.board = flop; save(); drawForm(); toast(`Board ${flop}: solve it for the full tree`); } });
  }
  async function openSavedReport(path) {
    setStatus(`Opening ${path}…`);
    try {
      const doc = await run('postflop_report_load', { path });
      lastReport = { flop: doc.flop, request: doc.request, turn: doc.turn, river: doc.river, path };
      recent.add({ path, kind: 'report', format: 'theta' });
      desktop.refreshMenu();
      // The report page: on the Sims screen when the file's flop is the solved one, else on its own.
      const solved = String(solveInfo?.board || '').replace(/\s+/g, '');
      if (handle && solved && (doc.flop?.flops || []).some((x) => x.flop === solved)) reportPage((r) => r.file(doc));
      else reportPage((r) => r.file(doc), { own: true });
    } catch (e) { toast(e.message, 'error'); } finally { setStatus(); }
  }
  async function saveReport() {
    if (!lastReport) { toast('Run or open a report first.'); return; }
    const n = lastReport.flop?.flops?.length || 0;
    const target = await saveDialog({ kind: 'report', name: `Flop report ${n} flops`, title: 'Save Report' });
    if (!target) return;
    try {
      const { turn, river } = lastReport;
      const r = await run('postflop_report_save', { path: target.path, flop: lastReport.flop || { flops: [] }, ...(lastReport.request ? { request: lastReport.request } : {}), ...(turn ? { turn } : {}), ...(river ? { river } : {}), overwrite: true });
      lastReport.path = target.path;
      recent.add({ path: target.path, kind: 'report', format: 'theta' });
      toast(`Saved ${r.path}`);
    } catch (e) { toast(e.message, 'error'); }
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
    const p = await autosave({ kind: 'postflop', name: `Postflop ${board}`.trim(), path: treeAuto, write: (path) => run('postflop_save', { handle: h0, save: path }) });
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
      await run('postflop_save', { handle, save: treeFile });
      recent.add({ path: treeFile, kind: 'postflop', format: 'theta' });
      markTree(false);
      toast(`Saved ${treeFile}`);
    } catch (e) { toast(e.message, 'error'); }
  }
  async function exportAs(format) {
    if (format !== 'cfr' || !handle) { toast('Solve or open a spot first.'); return; }
    const target = await saveDialog({ kind: 'postflop', name: `Postflop ${String(solveInfo?.board || '').replace(/\s+/g, '')}`, title: 'Export to PioSOLVER', format: 'cfr' });
    if (!target) return;
    try { await run('postflop_save', { handle, save: target.path }); toast(`Saved ${target.path}`); } catch (e) { toast(e.message, 'error'); }
  }
  const fileActions = {
    save: saveInPlace, saveAs: () => saveTree(), saveReport, exportAs,
    state: () => ({ save: !!handle && !job, report: !!lastReport, exportCfr: !!handle && !job }),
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
  if (asked) openTree(asked.path, asked.as);
  else if (saved) {
    handle = saved;
    stale.solved(store.get('postflop.solvedArgs', null), formNow());
    run('postflop_node', { handle, line: 'r:0' }).then((n) => { solveInfo = { ...n.results, board: n.board }; locks.refresh(); return go('r:0'); }).then(() => { if (simOn && handle) showSims(store.get('postflop.simPath', 'r:0')); }).catch(() => { handle = null; emptyState(); });
  } else emptyState();
  // A file for this page while it is on screen (files.js routeOpen without the page's own handler).
  const onPending = () => { const a = pendingOpenEntry('postflop'); if (a) openTree(a.path, a.as); };
  window.addEventListener('theta-pending-open', onPending);

  // The Sims screen's keys first; the page's ⌘ / Ctrl keys (Solve, Save, Open, undo / redo of locks) work there too.
  const pageKey = (e) => (!simHost.hidden && sims ? sims.onKey(e) || ((e.metaKey || e.ctrlKey) && onKey(e)) : onKey(e));
  return { el: page, onKey: pageKey, openPath: (p, kind) => openTree(p, kind), fileActions, dispose: () => { window.removeEventListener('theta-pending-open', onPending); sims?.dispose(); setStatus(); } };
}

// ---------- helpers ----------

function cardEl(c, small = false) {
  const s = c[1].toLowerCase();
  return h('span', { class: `card c-${s}${small ? ' sm' : ''}`, 'aria-label': c }, c[0].toUpperCase(), h('small', null, SUIT_GLYPH[s]));
}
function boardCards(board) { return (String(board).match(/[2-9TJQKA][shdc]/gi) || []).map((c) => cardEl(c, true)); }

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
    if (x.ev != null) { s.ev += x.weight * x.ev; s.evw += x.weight; }
    if (x.equity != null) { s.eq += x.weight * x.equity; s.eqw += x.weight; }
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

/** 169 grid cells from a subset of combos (a study filter): weight, mean strategy, EV, equity. */
function filteredCells(hands, nact) {
  const acc = new Array(169).fill(null);
  for (const x of hands) {
    if (!(x.weight > 0) || !studyPass(x)) continue;
    const k = classOfHand(x.hand);
    const a = acc[k] ??= { w: 0, s: new Array(nact).fill(0), ev: 0, evw: 0, eq: 0, eqw: 0, aev: new Array(nact).fill(0), aevw: new Array(nact).fill(0) };
    a.w += x.weight;
    for (let i = 0; i < nact; i++) {
      const f = x.strategy?.[i] ?? 0;
      a.s[i] += x.weight * f;
      if (x.action_ev?.[i] != null && f > 0) { a.aev[i] += x.weight * f * x.action_ev[i]; a.aevw[i] += x.weight * f; }
    }
    if (x.ev != null) { a.ev += x.weight * x.ev; a.evw += x.weight; }
    if (x.equity != null) { a.eq += x.weight * x.equity; a.eqw += x.weight; }
  }
  return acc.map((a, k) => (a ? { w: a.w / combosIn(k), s: a.s.map((v) => v / a.w), ev: a.evw ? a.ev / a.evw : null, eq: a.eqw ? a.eq / a.eqw : null, aev: a.aev.map((v, i) => (a.aevw[i] ? v / a.aevw[i] : null)) } : null));
}
let studyPass = () => true;

function shortLabel(l) { return l.replace(/\s*\(\d+%\)/, ''); }

function randomFlop() {
  const deck = [];
  for (const r of RANKS) for (const s of SUITS) deck.push(r + s);
  const out = [];
  while (out.length < 3) { const c = deck[Math.floor(Math.random() * deck.length)]; if (!out.includes(c)) out.push(c); }
  return out.join('');
}

function drawMini(canvas, w) {
  const ctx = canvas.getContext('2d');
  const size = canvas.width;
  const cell = size / 13;
  const st = getComputedStyle(canvas);
  ctx.fillStyle = st.getPropertyValue('--rv-gap').trim() || '#fff';
  ctx.fillRect(0, 0, size, size);
  for (let i = 0; i < 13; i++) {
    for (let j = 0; j < 13; j++) {
      const k = cellClass(i, j);
      ctx.fillStyle = st.getPropertyValue('--rv-empty').trim() || '#eee';
      ctx.fillRect(j * cell, i * cell, cell - 1, cell - 1);
      if (w[k] > 0) {
        ctx.fillStyle = st.getPropertyValue('--range').trim() || '#4f79b8';
        const ht = (cell - 1) * Math.min(1, w[k]);
        ctx.fillRect(j * cell, i * cell + (cell - 1) - ht, cell - 1, ht);
      }
    }
  }
}

/** The tree's memory without building it: postflop_solve with a tiny memory_mb says what it needs. */
export async function treeMemory(args) {
  let mb = null;
  try {
    // A tree under the limit's rounding is built (tiny): read its size and free it.
    const r = await run('postflop_solve', { ...args, memory_mb: 0.000001, max_iterations: 0, handle: 'gui-memory-check' });
    mb = r.tree?.memory_mb ?? 0;
    run('postflop_close', { handle: r.handle }).catch(() => {});
  } catch (e) {
    const m = /needs (?:about )?([\d.]+) MB/.exec(e.message);
    if (!m) throw e;
    mb = Number(m[1]);
  }
  if (mb == null) throw new Error('no estimate');
  let availableMb = 0;
  try {
    const s = await fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json());
    availableMb = (s?.memory?.available || 0) / 1e6;
  } catch { /* unknown */ }
  // A big tree: the storage the solve will use (storage auto: f32, else 16bit, else compact by the memory limit).
  let storage = 'f32', storageMb = mb;
  if (mb > 1000 || (availableMb && mb > availableMb * 0.5)) {
    try {
      const e = (await run('postflop_solve', { ...args, estimate_only: true })).estimate;
      if (e?.storage && e.storage !== 'f32' && e.fits_in_memory) { storage = e.storage; storageMb = e.memory_bytes / 1e6; }
    } catch { /* f32 */ }
  }
  return { mb, availableMb, storage, storageMb };
}

function fmtMb(mb) { if (mb < 1) return '< 1 MB'; return mb >= 1000 ? `${fmt.num(mb / 1000, 1)} GB` : `${fmt.num(mb, 0)} MB`; }
function fmtSec(s) { if (!Number.isFinite(s)) return '–'; if (s < 60) return `${Math.round(s)} s`; const m = Math.floor(s / 60); return `${m}:${String(Math.round(s % 60)).padStart(2, '0')}`; }

/**
 * Per-combo strategies that give each action its share of the range: combos are assigned by EV
 * gain (the action's EV minus the best other), greedily, the last combo of an action in part.
 * Returns { "AhKh": [freqs], ... } for postflop_lock.
 */
export function fillByEv(hands, deco, shares) {
  const n = deco.length;
  const live = hands.filter((x) => x.weight > 0);
  const total = live.reduce((s, x) => s + x.weight, 0);
  const need = new Array(n).fill(0);
  deco.forEach((a, i) => { need[a.index] = shares[i] * total; });
  const strategy = new Map(live.map((x) => [x.hand, new Array(n).fill(0)]));
  const left = new Map(live.map((x) => [x.hand, 1]));
  const pairs = [];
  for (const x of live) {
    const ev = x.action_ev || [];
    for (let a = 0; a < n; a++) {
      if (ev[a] == null) continue;
      let best = -Infinity;
      for (let b = 0; b < n; b++) if (b !== a && ev[b] != null) best = Math.max(best, ev[b]);
      pairs.push({ hand: x.hand, a, gain: ev[a] - (best === -Infinity ? 0 : best), w: x.weight });
    }
  }
  pairs.sort((p, q) => q.gain - p.gain);
  for (const p of pairs) {
    const l = left.get(p.hand);
    if (l <= 1e-9 || need[p.a] <= 1e-9) continue;
    const take = Math.min(l, need[p.a] / p.w);
    strategy.get(p.hand)[p.a] += take;
    left.set(p.hand, l - take);
    need[p.a] -= take * p.w;
  }
  // Rounding leftovers: whatever a hand has left goes to its best action.
  for (const x of live) {
    const l = left.get(x.hand);
    if (l > 1e-9) { const ev = x.action_ev || []; let bi = 0; for (let a = 1; a < n; a++) if ((ev[a] ?? -Infinity) > (ev[bi] ?? -Infinity)) bi = a; strategy.get(x.hand)[bi] += l; }
  }
  return Object.fromEntries(strategy);
}
