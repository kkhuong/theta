// The cash game page: chip EV with rake, live presets (Washington 1-3 and 3-5-10 with a
// straddle), and the bet caps of a capped game when the server has them.

import { APP, UNTIL_SETTLED, SOLVER } from './defaults.js';
import { applySettings } from './preflopsettings.js';
import { capSettings, setCap } from './spot.js';
import { seatLabels } from './positions.js';
import { betArgs, defaultBet } from './treeform.js';
import { cashFields, capChips } from './cashgames.js';
import { Problem } from './problem.js';
import { amountIn, RAISE_SIZES, readSizes, sizeAs, sizeParts } from './typed.js';

export const CASH_PRESETS = {
  wa13: {
    title: '1-3 No Limit', text: 'Washington: $1/$3, $300 max bet, 3 raises a street.',
    form: { ...cashFields('wa-1-3'), straddle: false, players: 9, stack: 300, openSize: 5, threeBet: 3 },
  },
  wa3510: {
    title: '3-5-10', text: 'Washington: $3/$5 with a $10 third blind, $5 steps, $300 max bet, 3 raises.',
    form: { ...cashFields('wa-3-5-10'), straddle: false, players: 9, stack: 1000, openSize: 4, threeBet: 3 },
  },
};

export function defaultCashForm() {
  const f = CASH_PRESETS.wa13.form;
  return { preset: 'wa13', ...f, stacks: Array(f.players).fill(f.stack), engine: 'preflop', iterations: APP.cashIterations, deals: UNTIL_SETTLED, geo: SOLVER.geo, targetCi: '', name: CASH_PRESETS.wa13.title, adv: {}, more: {}, bet: defaultBet() };
}

function applyCashPreset(id) {
  const p = CASH_PRESETS[id];
  return { ...defaultCashForm(), ...p.form, preset: id, stacks: Array(p.form.players).fill(p.form.stack), name: p.title };
}

/** A cap as a number; null for a blank one, which is no cap (not a cap of 0, which the server refuses). */
const capOf = (x) => (x == null || String(x).trim() === '' ? null : Number(x));

/** What the Advanced settings' reasons need to know of the form (preflopsettings.js contextOf, before there is a request). */
export function contextOfForm(form) {
  const mc = form.engine === 'full';
  const script = form.bet?.tree === 'script';
  return { mc, tree: script ? 'script' : 'full', post: !mc || script ? 'off' : !form.bet || form.bet.post === 'quick' ? 'basic' : form.bet.post, chip: true, field: false };
}

export async function argsOf(form, caps) {
  const n = form.players;
  if (!(form.bb > 0) || !(form.sb >= 0)) throw new Problem('The big blind has to be above 0 and the small blind 0 or more.', { fix: 'Enter the blinds.', field: form.bb > 0 ? 'small_blind' : 'big_blind' });
  form.stacks.forEach((s, i) => { if (!(s > 0)) throw new Problem(`${seatLabels(n)[i]} needs a stack above 0.`, { fix: 'Enter it, or remove the seat.', field: `stacks.${i}` }); });
  if (form.thirdBlind && n < 4) throw new Error('A third blind needs at least 4 players.');
  const args = {
    stacks: form.stacks.map(Number), big_blind: Number(form.bb), small_blind: Number(form.sb), ante: 0, // (a cash game has none)
   
    equity: { model: 'chip_ev' },
  };
  // A third blind of 2 BB is the server's single straddle; the optional straddle on top of it
  // (2 big blinds of the game: $20 in 3-5-10) its double straddle. Without a third blind the
  // optional straddle is a single straddle ($6 in 1-3).
  if (form.straddle === 'button') {
    if (form.thirdBlind) throw new Error('A button straddle cannot go with a third blind.');
    args.straddle = 'button';
  } else if (form.thirdBlind) args.straddle = form.straddle ? 'double' : 'single';
  else if (form.straddle) args.straddle = 'single';
  if (Number(form.splash) > 0) args.splash = Number(form.splash);
  if (form.rake > 0) args.equity.rake = { fraction: form.rake / 100, cap: capChips(form.rakeCap), type: form.rakeType };
  const open = Number(form.openSize) || APP.cashOpen;
  const three = Number(form.threeBet) || APP.threeBet;
  args.tree = {
    type: 'general',
    sizes_open_others: `${open}bb + 1.0bb`, sizes_open_bu: `${open}bb + 1.0bb`, sizes_open_sb: `${open + 0.5}bb + 1.0bb`, sizes_open_bb: `${open + 0.5}bb + 1.0bb`,
    sizes_3bet_ip: `${three}x`, sizes_3bet_bb_vs_other: `${three + 0.5}x`, sizes_3bet_sb_vs_other: `${three + 0.5}x`,
  };
  const mc = form.engine === 'full';
  if (mc) args.postflop = { type: 'basic', postflop_geo: [[Number(form.geo) || SOLVER.geo], [Number(form.geo) || SOLVER.geo]] };
  // A tree chosen under "Betting tree" replaces the quick sizes and the advanced box above it.
  const b = form.bet ? await betArgs(form.bet, { mc }) : {};
  if (!b.tree) applyAdvanced(args, form, { postflop: !b.postflop });
  else { args.tree = b.tree; if (b.tree.type === 'script') delete args.postflop; }
  if (b.postflop) args.postflop = b.postflop;
  for (const k of ['abstraction', 'max_active', 'check_nodes']) if (b[k] !== undefined && !(k === 'check_nodes' && b[k] === 'auto')) args[k] = b[k];
  if (caps.max_bet) setCap(args, caps.max_bet, capOf(form.maxBet));
  if (caps.max_raises) setCap(args, caps.max_raises, capOf(form.maxRaises) == null ? null : Math.round(Number(form.maxRaises)));
  if (caps.bet_increment) setCap(args, caps.bet_increment, capOf(form.increment));
  if (caps.min_bet) setCap(args, caps.min_bet, capOf(form.minBet));
  return applySettings(args, mc ? 'monte_carlo' : 'enumerated', form.more, { unit: '$', chips: 1 });
}

// ---------- the advanced tree ----------

/** The advanced fields: blank keeps the simple settings above them. */
/** [key, label, example, hint, what it holds]: a list of sizes where nothing else is said; 'count': players; 'share': a number; 'seats': sizes by seat. */
export const ADVANCED_FIELDS = {
  preflop: [
    ['open', 'Opens (BB)', '3, 5', 'Raise sizes for a first raise, in big blinds; each also adds 1 BB per limper.'],
    ['sbOpen', 'SB opens (BB)', '3.5', 'The small blind\u2019s raise sizes when it opens or raises limpers.'],
    ['threeIp', '3-bets in position (x)', '3', 'Times the open.'],
    ['threeOop', '3-bets out of position (x)', '3.5, 4.5', 'Times the open, from the blinds and other players out of position.'],
    ['four', '4-bets (x)', '2.3', 'Times the 3-bet. Blank: the solver\u2019s default (90% of the pot, or all-in).'],
    ['five', '5-bets (x)', '', 'Times the 4-bet. Blank: the solver\u2019s default.'],
    ['flatsOpen', 'Calls of an open', '', 'How many players may just call an open (0 to 9). Blank: 1.', 'count'],
    ['flats3', 'Calls of a 3-bet', '', 'How many may call a 3-bet. Blank: 1.', 'count'],
    ['flats4', 'Calls of a 4-bet', '', 'How many may call a 4-bet. Blank: 1.', 'count'],
    ['callers', 'Re-raises add the callers\u2019 money', '1', 'A 3-bet or 4-bet adds this share of what the callers of the raise put in: 3x an open of 3 is 9, over two callers 15 with 1 here. Blank: 0 (no).', 'share'],
    ['seatOpen', 'Opens by seat (BB)', 'CO 2.5, BTN 2.2', 'A seat\u2019s own open sizes (each adds 1 BB per limper); they win over Opens.', 'seats'],
    ['seat3', '3-bets by seat (x)', 'SB 4, BB 4.5', 'A seat\u2019s own 3-bet sizes, in and out of position.', 'seats'],
    ['seat4', '4-bets by seat (x)', 'BTN 2.2', 'A seat\u2019s own 4-bet (and 5-bet) sizes.', 'seats'],
  ],
  postflop: [
    ['flopBet', 'Flop bets (% pot)', '33, 75', ''],
    ['flopRaise', 'Flop raises (% pot)', '100', 'Blank: the flop bet sizes.'],
    ['turnBet', 'Turn bets (% pot)', '66, 125', 'Blank: the flop bet sizes.'],
    ['turnRaise', 'Turn raises (% pot)', '', 'Blank: the flop raise sizes.'],
    ['riverBet', 'River bets (% pot)', '75, 150', 'Blank: the turn bet sizes.'],
    ['riverRaise', 'River raises (% pot)', '', 'Blank: the turn raise sizes.'],
    ['allinSpr', 'Add all-in below this stack-to-pot ratio', '1.5', 'Blank: the solver\u2019s default.', 'share'],
  ],
};

/** "3, 5" -> "3bb + 1.0bb, 5bb + 1.0bb"; tokens with their own unit ("75%", "2.5bb", "3x", "all-in") are kept. */
function sizeList(text, unit, name, { limper = false } = {}) {
  const { why } = readSizes(text, RAISE_SIZES);
  if (why) throw new Error(`${name}: ${why}`);
  const sizes = sizeParts(text).map((part) => sizeAs(part, RAISE_SIZES));
  if (!sizes.length) return null;
  return sizes.map((s) => (s.allIn ? 'all-in' : s.unit ? `${s.size}${s.unit}` : `${s.size}${unit}${limper ? ' + 1.0bb' : ''}`)).join(', ');
}

/** Sizes by seat: "CO 2.5, BTN 2.2" (several sizes of one seat: "CO 2.5 3"), as [seat, the solver's sizes]. Throws on what is none. */
export function seatSizes(text, labels, unit, name, opts) {
  return String(text || '').split(',').map((x) => x.trim()).filter(Boolean).map((part) => {
    const [who, ...sizes] = part.split(/\s+/);
    const seat = labels.findIndex((l) => l.toLowerCase() === who.toLowerCase());
    if (seat < 0) throw new Error(`${name}: "${who}" is not a seat (${labels.join(', ')}).`);
    if (!sizes.length) throw new Error(`${name}: give ${who} a size.`);
    return [seat, sizeList(sizes.join(', '), unit, name, opts)];
  });
}

function applyAdvanced(args, form, { postflop: withPostflop = true } = {}) {
  const a = form.adv || {};
  const t = args.tree;
  const pre = (key, name) => (a[key] || '').trim() ? { text: a[key], name } : null;
  let v;
  if ((v = pre('open', 'Opens'))) t.sizes_open_others = t.sizes_open_bu = sizeList(v.text, 'bb', v.name, { limper: true });
  if ((v = pre('sbOpen', 'SB opens'))) t.sizes_open_sb = t.sizes_open_bb = sizeList(v.text, 'bb', v.name, { limper: true });
  if ((v = pre('threeIp', '3-bets in position'))) t.sizes_3bet_ip = sizeList(v.text, 'x', v.name);
  if ((v = pre('threeOop', '3-bets out of position'))) {
    t.sizes_3bet_oop = t.sizes_3bet_bb_vs_other = t.sizes_3bet_sb_vs_other = t.sizes_3bet_bb_vs_sb = t.sizes_3bet_sb_vs_bb = sizeList(v.text, 'x', v.name);
  }
  if ((v = pre('four', '4-bets'))) t.sizes_4bet_ip = t.sizes_4bet_oop = sizeList(v.text, 'x', v.name);
  if ((v = pre('five', '5-bets'))) t.sizes_5bet_ip = t.sizes_5bet_oop = sizeList(v.text, 'x', v.name);
  const callers = String(a.callers ?? '').trim();
  if (callers !== '') {
    const c = amountIn(callers);
    if (!(c >= 0)) throw new Error('Re-raises add the callers\u2019 money: a share, 0 or more (1: all of it).');
    t.caller_extra = c;
  }
  const labels = seatLabels(form.players);
  const bySeat = (key, field, unit, name, opts) => {
    for (const [seat, sizes] of seatSizes(a[key], labels, unit, name, opts)) {
      t.seat_sizes ??= [];
      let row = t.seat_sizes.find((x) => x.seat === seat);
      if (!row) { row = { seat }; t.seat_sizes.push(row); }
      row[field] = sizes;
    }
  };
  bySeat('seatOpen', 'open', 'bb', 'Opens by seat', { limper: true });
  bySeat('seat3', 'threebet', 'x', '3-bets by seat');
  bySeat('seat4', 'fourbet', 'x', '4-bets by seat');
  const flats = ['flatsOpen', 'flats3', 'flats4'].map((k) => String(a[k] ?? '').trim());
  if (flats.some((x) => x !== '')) {
    const n = (x, name) => {
      if (x === '') return null;
      const k = amountIn(x);
      if (!Number.isInteger(k) || k < 0 || k > 9) throw new Error(`${name}: a whole number from 0 to 9.`);
      return k;
    };
    const opens = n(flats[0], 'Calls of an open');
    const threes = n(flats[1], 'Calls of a 3-bet');
    const fours = n(flats[2], 'Calls of a 4-bet');
    // [limps, opens, 3-bets, 4-bets, 5-bets]; the blanks keep the solver's own values.
    t.allowed_flats_per_raise = [0, opens ?? 1, threes ?? 1, fours ?? 1, 0];
  }
  if (!args.postflop || !withPostflop) return;
  const post = ['flopBet', 'flopRaise', 'turnBet', 'turnRaise', 'riverBet', 'riverRaise'].some((k) => (a[k] || '').trim());
  const spr = String(a.allinSpr ?? '').trim();
  if (!post && !spr && !a.donk) return;
  const pair = (x) => [x, x];
  const geo = `${Number(form.geo) || SOLVER.geo}%`;
  const list = (key, name) => ((a[key] || '').trim() ? sizeList(a[key], '%', name) : null);
  const p = { type: 'general', postflop_flop_bet: pair(list('flopBet', 'Flop bets') || geo) };
  const add = (key, field, name) => { const x = list(key, name); if (x) p[field] = pair(x); };
  add('flopRaise', 'postflop_flop_raise', 'Flop raises');
  add('turnBet', 'postflop_turn_bet', 'Turn bets');
  add('turnRaise', 'postflop_turn_raise', 'Turn raises');
  add('riverBet', 'postflop_river_bet', 'River bets');
  add('riverRaise', 'postflop_river_raise', 'River raises');
  if (spr !== '') {
    const k = Number(spr);
    if (!(k >= 0)) throw new Error('All-in threshold: a stack-to-pot ratio such as 1.5.');
    p.postflop_add_allin_spr = pair(k);
  }
  if (a.donk) p.postflop_allow_donk = pair(true);
  args.postflop = p;
}
