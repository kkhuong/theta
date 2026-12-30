// theta app: the Auto sizes screen's model (autosizing.js): the request for postflop_auto_sizing from the Postflop form
// and the screen's settings, and the operation's answer as the tables draw it. No DOM, no imports but simsmodel.js and problem.js, so
// tests run it in plain node (crates/theta-server/tests/auto_sizing_model.mjs).
//
//   PRESETS, BET_MENU, RAISE_MENU          the preset list (operation preset + pot_type) and the size chips
//   defaultState(board)                    the screen's settings on a fresh page
//   requestOf(form, state, limits)         { spot, ...settings } for the operation, or throws a short message
//   menuOf(state, run), chipsOf(fixed, sizes)   the sizes the menu shows, and the chips to draw
//   sizeKey(label), sizeText(label)        "b75" / "allin" as the operation writes them, as the screen does ("All-in")
//   progressOf(progress, seconds)          a progress report as the bar draws it: { fraction, label }
//   buildResult(result, ctx)               the operation's JSON as the screen draws it: stat strip, chosen sizes table
//                                          (rows with chips and range bar), first decisions (the split of actions with
//                                          the full menu and with the chosen sizes), dropped sizes, EV / EQ / EQR by
//                                          player, facts
//
// Only fields the operation returns are drawn; a cell the answer cannot fill is left out.

import { APP } from './defaults.js';
import { blindOf, sayBlinds, stepOf } from './amounts.js';
import { pct, orderActions } from './simsmodel.js';
import { changedOf } from './advancedmodel.js';
import { POSTFLOP_SETTINGS } from './postflopsettings.js';
import { Problem, weakerBeside } from './problem.js';

/** The preset menu: the operation's `preset` and `pot_type`. "custom" sends the chips as `bets` / `raises`. */
export const PRESETS = [
  { id: 'theta', label: 'Theta', preset: 'theta' },
  { id: 'gtow_mtt8_100_srp', label: 'GTOW MTT 8-max 100bb SRP', preset: 'gtow_mtt8_100', pot_type: 'srp' },
  { id: 'gtow_mtt8_100_3bp', label: 'GTOW MTT 8-max 100bb 3-bet pot', preset: 'gtow_mtt8_100', pot_type: '3bp' },
  { id: 'gtow_mtt8_100_4bp', label: 'GTOW MTT 8-max 100bb 4-bet pot', preset: 'gtow_mtt8_100', pot_type: '4bp' },
  { id: 'gtow_mtt8_40_srp', label: 'GTOW MTT 8-max 40bb SRP', preset: 'gtow_mtt8_40', pot_type: 'srp' },
  { id: 'gtow_mtt8_40_3bp', label: 'GTOW MTT 8-max 40bb 3-bet pot', preset: 'gtow_mtt8_40', pot_type: '3bp' },
  { id: 'gtow_mtt8_20_srp', label: 'GTOW MTT 8-max 20bb SRP', preset: 'gtow_mtt8_20', pot_type: 'srp' },
  { id: 'gtow_mtt8_20_3bp', label: 'GTOW MTT 8-max 20bb 3-bet pot', preset: 'gtow_mtt8_20', pot_type: '3bp' },
  { id: 'gtow_hu_60_srp', label: 'GTOW heads-up 60bb SRP', preset: 'gtow_hu_60', pot_type: 'srp' },
  { id: 'gtow_hu_60_3bp', label: 'GTOW heads-up 60bb 3-bet pot', preset: 'gtow_hu_60', pot_type: '3bp' },
  { id: 'gtow_simple', label: 'GTOW simple', preset: 'gtow_simple' },
  { id: 'custom', label: 'Custom' },
];

/** The chips of the size menu (% of the pot; raises: the call plus the % of the pot after calling). All-in is always kept. */
export const BET_MENU = [20, 25, 33, 50, 70, 75, 80, 100, 125, 150, 200];
export const RAISE_MENU = [33, 55, 75, 83, 100, 120, 150];
/** What the preset "theta" starts from (theta-study's DEFAULT_BETS / DEFAULT_RAISES without the all-in). */
export const THETA_BETS = [20, 25, 33, 50, 70, 75, 80, 100, 125, 150, 200];
export const THETA_RAISES = [33, 55, 83, 120];

export const STREETS = ['flop', 'turn', 'river'];
export const streetLabel = (s) => s[0].toUpperCase() + s.slice(1);

/** The street of a board text ("Ks7d2c" is the flop). */
export function boardStreet(board) {
  const n = (String(board || '').match(/[2-9TJQKA][shdc]/gi) || []).length;
  return n >= 5 ? 'river' : n === 4 ? 'turn' : 'flop';
}

/** The screen's settings on a fresh page. */
export function defaultState(board = '') {
  const first = boardStreet(board);
  return {
    preset: 'theta',
    streets: [first],
    bets: [...THETA_BETS],
    raises: [...THETA_RAISES],
    maxBets: 2,
    maxRaises: 1,
    single: ['river'],
    custom: false,
  };
}

/** Clamps saved settings to what the screen accepts (a stale or hand-edited store). */
export function cleanState(saved, board = '') {
  const d = defaultState(board);
  const s = { ...d, ...(saved || {}) };
  const first = STREETS.indexOf(boardStreet(board));
  s.streets = STREETS.filter((x, i) => i >= first && (s.streets || []).includes(x));
  if (!s.streets.length) s.streets = [STREETS[first]];
  if (!PRESETS.some((p) => p.id === s.preset)) s.preset = 'theta';
  // Any plain size, not only the chips' own: a preset's menu turned custom can hold others (b66, r50).
  const keep = (list) => (Array.isArray(list) ? [...new Set(list.filter((x) => Number.isFinite(x) && x > 0 && x <= 1000))].sort((a, b) => a - b) : []);
  s.bets = keep(s.bets);
  s.raises = keep(s.raises);
  const n = (x, fallback) => Math.min(3, Math.max(1, Math.round(Number(x)) || fallback));
  s.maxBets = n(s.maxBets, 2);
  s.maxRaises = n(s.maxRaises, 1);
  s.single = STREETS.filter((x) => (s.single || []).includes(x));
  s.custom = s.custom === true || s.preset === 'custom';
  return s;
}

/**
 * The sizes the menu shows: the custom menu, a preset's own last run (`run`: { preset, menu } with menu as buildResult
 * gives it), Theta's own list, or null (another preset's sizes are known only after its run).
 */
export function menuOf(state, run) {
  if (state.custom) return { bets: state.bets, raises: state.raises };
  const sizes = (list) => list.map((x) => sizeKey(x).pct).filter((x) => x > 0 && Number.isFinite(x)).sort((a, b) => a - b);
  if (run?.menu && run.preset === state.preset) return { bets: sizes(run.menu.bets), raises: sizes(run.menu.raises) };
  return state.preset === 'theta' ? { bets: THETA_BETS, raises: THETA_RAISES } : null;
}

/** The chips to draw: the fixed ones and any other size in the menu, ascending. */
export const chipsOf = (fixed, sizes = []) => [...new Set([...fixed, ...sizes])].sort((a, b) => a - b);

/**
 * The operation's arguments. `form` is the Postflop page's saved form (board, pot, stack, ranges, bets of the later
 * streets, cap), `limits` its rake, bet limits, seats and bunching (postflopform.js limitArgs, foldArgs). Chip EV only: a form with another payout model throws.
 */
export function requestOf(form, state, limits = {}) {
  const board = String(form?.board || '').replace(/\s+/g, '');
  if (!/^([2-9TJQKA][shdc]){3,5}$/i.test(board)) throw new Problem('The board needs 3 to 5 cards.', { fix: 'Pick them on the Postflop page.' });
  if (!(Number(form.pot) > 0) || !(Number(form.stack) > 0)) throw new Problem('The pot and the effective stack have to be above 0.', { fix: 'Enter them on the Postflop page.' });
  if (form.model && form.model !== 'chip') throw new Problem('Auto sizes measures chip EV.', { fix: 'Set the payout model to Chip EV on the Postflop page.' });
  const n = board.length / 2;
  const bets = {};
  for (const st of STREETS.slice(n - 3)) bets[st] = { bet: String(form.bets?.[st]?.[0] || ''), raise: String(form.bets?.[st]?.[1] || '') };
  const spot = { board, pot: Number(form.pot), stack: Number(form.stack), oop_range: form.oop, ip_range: form.ip, bets, cap: Math.round(form.cap) || APP.blankCap, ...limits };
  delete spot.equity;
  delete spot.table;
  // Blank fields leave the operation's own defaults.
  if (Number(form.accuracy) > 0) spot.accuracy = Number(form.accuracy);
  if (Number(form.maxIterations) > 0) spot.max_iterations = Math.round(Number(form.maxIterations));
  if (Number(form.threads) > 0) spot.threads = Math.round(Number(form.threads));
  const s = cleanState(state, board);
  const p = PRESETS.find((x) => x.id === s.preset);
  const req = { spot, streets: s.streets, max_bets: s.maxBets, max_raises: s.maxRaises, single: s.single };
  sayBlinds(form, spot);
  // (Its own default step is 0.01.)
  if (blindOf(form) !== 1) spot.chip_unit = Number(form.chipUnit) || stepOf(blindOf(form));
  if (s.custom || s.preset === 'custom') {
    if (!s.bets.length && !s.raises.length) throw new Error('Pick at least one size in the menu.');
    req.bets = [...s.bets, 'a'].join(',');
    req.raises = [...s.raises, 'a'].join(',');
  } else {
    req.preset = p.preset;
    if (p.pot_type) req.pot_type = p.pot_type;
  }
  return req;
}

/** The Postflop form's Advanced settings that count there and that Auto sizes does not take: their names. */
export const unusedSettings = (form) => changedOf(POSTFLOP_SETTINGS, form).map((s) => s.label);

// ---------- progress ----------

/** "Flop bets 1/2, 0.84%, 12 s": the stage, its round, the exploitability so far and the time; the bar is the whole run. */
export function progressOf(p, secs) {
  const time = `${Math.round(secs)} s`;
  const a = p?.auto_sizing;
  if (!a) return { fraction: null, label: time };
  const stage = a.street ? `${streetLabel(a.street)} ${a.stage} ${a.round}/${a.rounds}` : 'Chosen sizes';
  const at = a.part === 'measure' ? 'EV lost' : num(p.exploitability_pct) != null && p.iterations > 0 ? `${pctPot(p.exploitability_pct)}${weakerBeside(p)}` : null;
  return { fraction: num(a.fraction), label: [stage, at, time].filter(Boolean).join(', ') };
}

// ---------- the answer ----------

/** "b75" → { kind: 'bet', pct: 75 }, "r33" → raise, "allin" → { kind: 'allin' }. */
export function sizeKey(label) {
  if (label === 'allin') return { kind: 'allin', pct: Infinity };
  const m = /^([br])(\d+(?:\.\d+)?)$/.exec(String(label));
  return m ? { kind: m[1] === 'b' ? 'bet' : 'raise', pct: Number(m[2]) } : { kind: 'bet', pct: 0 };
}
/** The size as the screen writes it: "b75", "r33", "All-in", "Check". */
export const sizeText = (label) => (label === 'allin' ? 'All-in' : PASSIVE.includes(label) ? cap(label) : String(label));
const PASSIVE = ['check', 'call', 'fold'];

/** { b33: 0.44, check: 0.38 } as chips, most aggressive first: text, share, colour, and the bar's width. */
function splitOf(shares, name = sizeText) {
  return orderActions(Object.entries(shares).filter(([, f]) => num(f) != null).map(([label, f]) => {
    const k = PASSIVE.includes(label) ? { kind: label } : sizeKey(label);
    return { label, kind: k.kind, size: k.pct, use: f };
  })).map((a) => ({ label: a.label, text: name(a.label), use: a.use, useText: `${pct(a.use, 0)} of the time`, color: a.color, ink: a.ink, width: a.use * 100 }));
}

const cap = (s) => s[0].toUpperCase() + s.slice(1);
const KIND_WORD = { bet: 'bet', donk: 'donk', raise: 'raise' };
const slotName = (c) => `${c.street} ${c.player} ${c.kind}`;
const num = (x) => (typeof x === 'number' && Number.isFinite(x) ? x : null);

/** 2_100_000 → "2.1M", 900_000 → "0.9M", 48_000 → "48k". */
export function nodes(n) {
  n = num(n);
  if (n == null) return null;
  if (n >= 1e5) return `${Math.round(n / 1e5) / 10}M`;
  if (n >= 1e4) return `${Math.round(n / 1e3)}k`;
  return String(Math.round(n));
}
/** A % of the pot: "0.37%", "−0.6%"; what rounds to nothing has no sign. */
const pctPot = (x, d = 2) => {
  if (num(x) == null) return null;
  const t = Math.abs(x).toFixed(d);
  return `${x < 0 && Number(t) > 0 ? '−' : ''}${t}%`;
};
/** Chip EVs to three decimals (the operation rounds to three): 3.524bb, 0.021bb. */
const bb3 = (x) => {
  const t = Math.abs(x).toFixed(3).replace(/\.?0+$/, '');
  return `${x < 0 && t !== '0' ? '−' : ''}${t}bb`;
};
const seconds = (s) => (num(s) == null ? null : s < 0.05 ? '<0.1 s' : `${s < 9.95 ? s.toFixed(1) : Math.round(s)} s`);

/** The last round of the last stage that chose this slot: its measured nodelocked loss and dropped sizes. */
function roundSlot(result, name) {
  for (const st of [...(result.stages || [])].reverse()) {
    const rounds = st.rounds || [];
    for (const r of [...rounds].reverse()) {
      const s = (r.slots || []).find((x) => x.slot === name);
      if (s) return s;
    }
  }
  return null;
}

/** A spot as labelled values: { board, pot, stack }. */
export function spotFacts(ctx) {
  const size = (x) => (Number(x) > 0 ? bb3(Number(x)) : null);
  return [['Board', ctx.board || null], ['Pot', size(ctx.pot)], ['Eff', size(ctx.stack)]].filter(([, v]) => v);
}

/**
 * The operation's JSON as the tables draw it. ctx: { pos: { oop, ip }, board, pot, stack, maxBet (the spot's largest
 * bet, if it has one) } (the form at the time of the run). Rows come in the operation's order (street, player, kind); sizes and the range bar most aggressive first.
 */
export function buildResult(result, ctx = {}) {
  const pos = { OOP: ctx.pos?.oop || 'OOP', IP: ctx.pos?.ip || 'IP' };
  // Under a largest bet (a cash game's cap) smaller than the stack, the menu's all-in is that bet.
  const name = (label) => (label === 'allin' && Number(ctx.maxBet) > 0 && Number(ctx.maxBet) < Number(ctx.stack) ? 'Max bet' : sizeText(label));
  const rich = result.rich || {};
  const simple = result.simplified || {};

  const stat = (value, label, tip) => (value == null ? null : { value, label, tip });
  const strip = [
    stat(pctPot(rich.exploitability_pct), 'Exploitability, full menu', `Exploitability of the solve with the full menu, % of the pot, on average${weakerBeside(rich)}`),
    stat(pctPot(simple.exploitability_pct), 'Exploitability, chosen', `Exploitability of the solve with the chosen sizes, % of the pot, on average${weakerBeside(simple)}`),
    num(rich.nodes) != null && num(simple.nodes) != null ? { value: `${nodes(rich.nodes)} → ${nodes(simple.nodes)}`, label: 'Tree nodes', tip: 'Nodes of the first full-menu tree and of the simplified tree' } : null,
    stat(seconds(result.seconds), 'Time', 'Time of the whole run'),
  ].filter(Boolean);

  // A decision nobody gets to (a raise where every bet is all-in) has no split: no row. Answers from before `split` keep theirs.
  const splits = (result.chosen || []).some((c) => c.split);
  const chosen = (result.chosen || []).filter((c) => c.split || !splits).map((c, i) => ({ c, i }));
  const order = (c) => STREETS.indexOf(c.street);
  chosen.sort((a, b) => order(a.c) - order(b.c) || a.i - b.i);
  const rows = [];
  const dropped = [];
  let lastStreet = null;
  for (const { c } of chosen) {
    const kindKey = c.kind;
    const use = c.use || {};
    const hasUse = Object.keys(use).length > 0;
    const acts = orderActions((c.sizes || []).map((label) => {
      const k = sizeKey(label);
      return { label, kind: k.kind, size: k.pct };
    }));
    const sizes = acts.map((a) => ({
      label: a.label,
      text: name(a.label),
      use: hasUse && num(use[a.label]) != null ? use[a.label] : null,
      useText: hasUse && num(use[a.label]) != null ? `${pct(use[a.label], 0)} of the time` : null,
      color: a.color,
      ink: a.ink,
    }));
    // The whole split; the colours of the sizes are the chips'.
    const split = c.split ? splitOf(c.split, name) : [];
    const passive = split.filter((a) => PASSIVE.includes(a.label));
    const bar = [...sizes.filter((s) => s.use > 0).map((s) => ({ label: s.text, width: s.use * 100, color: s.color, useText: s.useText })),
      ...passive.filter((a) => a.use > 0).map((a) => ({ label: a.text, width: a.width, color: a.color, useText: a.useText }))];
    const slot = roundSlot(result, slotName(c));
    const loss = slot && num(slot.nodelocked_loss_bb) != null ? { bb: slot.nodelocked_loss_bb, pot: num(slot.nodelocked_loss_pct_pot) } : null;
    rows.push({
      slot: slotName(c),
      street: c.street,
      streetText: cap(c.street),
      first: c.street !== lastStreet,
      player: c.player,
      decision: `${pos[c.player]} ${KIND_WORD[kindKey] || kindKey}`,
      sizes,
      passive,
      bar,
      evLost: loss ? bb3(loss.bb) : null,
      evLostPot: loss && loss.pot != null ? pctPot(loss.pot, 1) : null,
    });
    lastStreet = c.street;
    if (slot?.dropped?.length) {
      dropped.push({
        slot: slotName(c),
        title: `${cap(c.street)}, ${pos[c.player]} ${KIND_WORD[kindKey] || kindKey}`,
        sizes: [...slot.dropped]
          .filter((d) => num(d.ev_lost_bb) != null)
          .sort((a, b) => b.ev_lost_bb - a.ev_lost_bb)
          .map((d) => ({ label: d.size, text: name(d.size), evLost: bb3(d.ev_lost_bb), why: d.why || null })),
      });
    }
  }
  // A slot's dropped list with no sizes is not shown.
  const droppedShown = dropped.filter((d) => d.sizes.length);

  // The first decisions (the root, and the in-position player's after a check), full menu against chosen sizes.
  const at = (solve, path) => (solve.decisions || []).find((d) => d.path === path) || null;
  const decisionName = (d) => (d.path === 'r:0' ? `${pos[d.player]} first to act` : `${pos[d.player]} after a check`);
  const splitAt = (d) => (d ? splitOf(Object.fromEntries(d.actions.map((a) => [a.size, a.frequency])), name) : []);
  const decisions = (simple.decisions || []).map((d) => ({
    title: decisionName(d),
    path: d.path,
    menus: [{ name: 'Full menu', actions: splitAt(at(rich, d.path)) }, { name: 'Chosen', actions: splitAt(d) }],
  }));

  const lost = result.ev_lost || {};
  const pct1 = (x) => (num(x) == null ? null : pct(x, 1));
  const values = (path, who) => {
    const k = who.toLowerCase();
    const [f, c] = [at(rich, path)?.[k], at(simple, path)?.[k]];
    return { eqFull: pct1(f?.eq), eq: pct1(c?.eq), eqrFull: pct1(f?.eqr), eqr: pct1(c?.eqr), evFull: num(f?.ev_bb) == null ? null : bb3(f.ev_bb), ev: num(c?.ev_bb) == null ? null : bb3(c.ev_bb) };
  };
  const players = ['OOP', 'IP'].map((who) => {
    const k = who.toLowerCase();
    const e = (o, f) => (num(o?.[`${k}_${f}`]));
    const full = e(rich.ev, 'bb');
    const ch = e(simple.ev, 'bb');
    const l = e(lost, 'bb');
    return {
      ...values('r:0', who),
      player: pos[who],
      who,
      full: full == null ? null : bb3(full),
      chosen: ch == null ? null : bb3(ch),
      lost: l == null ? null : bb3(l),
      lostPot: e(lost, 'pct_pot') == null ? null : pctPot(e(lost, 'pct_pot'), 1),
    };
  });

  // After a check the two solves get there with different ranges, so EVs are shown side by side and no loss is drawn.
  const after = (simple.decisions || []).filter((d) => d.path !== 'r:0').map((d) => ({
    title: decisionName(d),
    players: ['OOP', 'IP'].map((who) => ({ player: pos[who], ...values(d.path, who) })),
  }));

  const facts = [...spotFacts(ctx), ['Model', result.settings?.units === 'chip EV' ? 'Chip EV' : null]].filter(([, v]) => v);

  const menus = result.settings?.menus || [];
  return {
    strip,
    facts,
    rows,
    dropped: droppedShown,
    decisions,
    players,
    after,
    handle: result.handle || null,
    streets: result.settings?.streets || [],
    menu: {
      bets: [...new Set(menus.flatMap((m) => [...(m.bets || []), ...(m.leads || [])]).filter((x) => x !== 'allin'))],
      raises: [...new Set(menus.flatMap((m) => m.raises || []).filter((x) => x !== 'allin'))],
    },
  };
}
