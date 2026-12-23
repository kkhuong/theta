// theta app: the Auto sizes screen's model (autosizing.js): the request for postflop_auto_sizing from the Postflop form
// and the screen's settings, and the operation's answer as the tables draw it. No DOM, no imports but simsmodel.js, so
// tests run it in plain node (crates/theta-server/tests/auto_sizing_model.mjs).
//
//   PRESETS, BET_MENU, RAISE_MENU          the preset list (operation preset + pot_type) and the size chips
//   defaultState(board)                    the screen's settings on a fresh page
//   requestOf(form, state, limits)         { spot, ...settings } for the operation, or throws a short message
//   menuOf(state, run), chipsOf(fixed, sizes)   the sizes the menu shows, and the chips to draw
//   sizeKey(label), sizeText(label)        "b75" / "allin" as the operation writes them, as the screen does ("All-in")
//   buildResult(result, ctx)               the operation's JSON as the screen draws it: stat strip, chosen sizes table
//                                          (rows with chips and range bar), dropped sizes, EV by player, facts, gaps
//
// Only fields the operation returns are drawn; a cell the answer cannot fill is left out (`gaps` names them).

import { pct, orderActions } from './simsmodel.js';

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
 * streets, cap), `limits` its rake and bet limits (postflopform.js limitArgs(form)). Chip EV only: an ICM form throws.
 */
export function requestOf(form, state, limits = {}) {
  const board = String(form?.board || '').replace(/\s+/g, '');
  if (!/^([2-9TJQKA][shdc]){3,5}$/i.test(board)) throw new Error('Pick 3 to 5 board cards on the Postflop page.');
  if (!(Number(form.pot) > 0) || !(Number(form.stack) > 0)) throw new Error('Enter the pot and the effective stack on the Postflop page.');
  if (form.model === 'icm') throw new Error('Auto sizes measures chip EV: set the model to cEV on the Postflop page.');
  const n = board.length / 2;
  const bets = {};
  for (const st of STREETS.slice(n - 3)) bets[st] = { bet: String(form.bets?.[st]?.[0] || ''), raise: String(form.bets?.[st]?.[1] || '') };
  const spot = { board, pot: Number(form.pot), stack: Number(form.stack), oop_range: form.oop, ip_range: form.ip, bets, cap: Math.round(form.cap) || 3, ...limits };
  delete spot.equity;
  delete spot.table;
  const s = cleanState(state, board);
  const p = PRESETS.find((x) => x.id === s.preset);
  const req = { spot, streets: s.streets, max_bets: s.maxBets, max_raises: s.maxRaises, single: s.single, bb: 1 };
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

// ---------- the answer ----------

/** "b75" → { kind: 'bet', pct: 75 }, "r33" → raise, "allin" → { kind: 'allin' }. */
export function sizeKey(label) {
  if (label === 'allin') return { kind: 'allin', pct: Infinity };
  const m = /^([br])(\d+(?:\.\d+)?)$/.exec(String(label));
  return m ? { kind: m[1] === 'b' ? 'bet' : 'raise', pct: Number(m[2]) } : { kind: 'bet', pct: 0 };
}
/** The size as the screen writes it: "b75", "r33", "All-in". */
export const sizeText = (label) => (label === 'allin' ? 'All-in' : String(label));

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
const seconds = (s) => (num(s) == null ? null : `${Math.round(s)} s`);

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

/**
 * The operation's JSON as the tables draw it. ctx: { pos: { oop, ip }, board, pot, stack } (the form at the time of the
 * run). Rows come in the operation's order (street, player, kind); sizes and the range bar most aggressive first.
 */
export function buildResult(result, ctx = {}) {
  const pos = { OOP: ctx.pos?.oop || 'OOP', IP: ctx.pos?.ip || 'IP' };
  const rich = result.rich || {};
  const simple = result.simplified || {};
  const gaps = new Set();

  const stat = (value, label, tip) => (value == null ? null : { value, label, tip });
  const strip = [
    stat(pctPot(rich.exploitability_pct), 'Exploitability, full menu', 'Exploitability of the solve with the full menu, % of the pot'),
    stat(pctPot(simple.exploitability_pct), 'Exploitability, chosen', 'Exploitability of the solve with the chosen sizes, % of the pot'),
    num(rich.nodes) != null && num(simple.nodes) != null ? { value: `${nodes(rich.nodes)} → ${nodes(simple.nodes)}`, label: 'Tree nodes', tip: 'Nodes of the first full-menu tree and of the simplified tree' } : null,
    stat(seconds(result.seconds), 'Time', 'Time of the whole run'),
  ].filter(Boolean);

  const chosen = (result.chosen || []).map((c, i) => ({ c, i }));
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
      text: sizeText(a.label),
      use: hasUse && num(use[a.label]) != null ? use[a.label] : null,
      useText: hasUse && num(use[a.label]) != null ? `${pct(use[a.label], 0)} of the time` : null,
      color: a.color,
      ink: a.ink,
    }));
    if (!hasUse) gaps.add('Use of each size');
    const total = sizes.reduce((t, s) => t + (s.use || 0), 0);
    const bar = sizes.filter((s) => s.use != null && s.use > 0).map((s) => ({ label: s.text, width: s.use * 100, color: s.color }));
    const rest = hasUse ? Math.max(0, 1 - total) : null;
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
      bar,
      rest,
      restText: rest == null ? null : `${pct(rest, 0)} of the time check, call or fold`,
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
          .map((d) => ({ label: d.size, text: sizeText(d.size), evLost: bb3(d.ev_lost_bb), why: d.why || null })),
      });
    }
    if (!loss) gaps.add('EV lost per decision');
  }
  // A slot's dropped list with no sizes is not shown.
  const droppedShown = dropped.filter((d) => d.sizes.length);

  const lost = result.ev_lost || {};
  const players = ['OOP', 'IP'].map((who) => {
    const k = who.toLowerCase();
    const e = (o, f) => (num(o?.[`${k}_${f}`]));
    const full = e(rich.ev, 'bb');
    const ch = e(simple.ev, 'bb');
    const l = e(lost, 'bb');
    return {
      player: pos[who],
      who,
      full: full == null ? null : bb3(full),
      chosen: ch == null ? null : bb3(ch),
      lost: l == null ? null : bb3(l),
      lostPot: e(lost, 'pct_pot') == null ? null : pctPot(e(lost, 'pct_pot'), 1),
    };
  });

  const facts = [
    ['Board', ctx.board || null],
    ['Pot', num(ctx.pot) != null ? bb3(ctx.pot) : null],
    ['Eff', num(ctx.stack) != null ? bb3(ctx.stack) : null],
    ['Model', result.settings?.units === 'chip EV' ? 'Chip EV' : null],
  ].filter(([, v]) => v);

  // What the mockup shows and the operation does not return.
  gaps.add('Check, call and fold shares of the range bar');
  gaps.add('EQ and EQR per player');
  gaps.add('Ante');
  const menus = result.settings?.menus || [];
  return {
    strip,
    facts,
    rows,
    dropped: droppedShown,
    players,
    handle: result.handle || null,
    streets: result.settings?.streets || [],
    menu: {
      bets: [...new Set(menus.flatMap((m) => [...(m.bets || []), ...(m.leads || [])]).filter((x) => x !== 'allin'))],
      raises: [...new Set(menus.flatMap((m) => m.raises || []).filter((x) => x !== 'allin'))],
    },
    gaps: [...gaps],
  };
}
