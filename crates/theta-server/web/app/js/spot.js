// The tournament spot: its form, presets and the nash arguments it stands for.
// Stacks are entered in big blinds; the server gets chips at 100 a big blind.

import { run, schemaOf } from './api.js';

/** "50, 30, 20" or one per line -> [50, 30, 20]. */
export function parseList(text, name) {
  const parts = String(text).split(/[\s,;]+/).map((s) => s.replace(/[$%]/g, '')).filter(Boolean);
  const values = parts.map(Number);
  if (values.some((v) => !Number.isFinite(v) || v < 0)) throw new Error(`${name}: numbers separated by commas.`);
  return values;
}

export const CHIPS = 100;

/** Seat names counted back from the BB: n-handed = the last n of U9 U8 U7 LJ HJ CO BTN SB BB
 * (heads-up: SB, BB). Ten or more players add U10, U11 ... before U9. */
const OUR_SEATS = ['U9', 'U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
export const seatLabels = (n) => {
  if (n <= 2) return ['SB', 'BB'].slice(2 - n);
  const extra = Array.from({ length: Math.max(0, n - 9) }, (_, i) => `U${n - i}`);
  return [...extra, ...OUR_SEATS.slice(Math.max(0, 9 - n))];
};

/** A typical MTT payout curve (for a quick start; the real payouts are in the lobby). */
export function typicalPayouts(paid, pool) {
  const w = Array.from({ length: paid }, (_, i) => 1 / Math.pow(i + 1, 0.85));
  const sum = w.reduce((a, b) => a + b, 0);
  return w.map((x) => Math.round((x / sum) * pool));
}

export const PRESETS = {
  final: {
    title: 'Final table', text: '9 left, everyone paid, ICM push or fold.',
    form: { players: 9, stacks: [22, 14, 31, 9, 17, 6, 19, 12, 25], model: 'icm', left: 9, payouts: typicalPayouts(9, 100000).join(', '), bountyMode: 'none', engine: 'pushfold' },
  },
  bubble: {
    title: 'Money bubble', text: '19 left, 18 paid, one table of the field.',
    form: { players: 8, stacks: [15, 28, 9, 40, 18, 12, 22, 6], model: 'icm', left: 19, payouts: typicalPayouts(18, 50000).join(', '), avgStack: 22, bountyMode: 'none', engine: 'pushfold' },
  },
  satellite: {
    title: 'Satellite bubble', text: '11 left, 10 seats. Every seat is worth the same.',
    form: { players: 6, stacks: [12, 31, 7, 22, 45, 18], model: 'satellite', left: 11, satSeats: 10, satValue: 215, avgStack: 25, bountyMode: 'none', engine: 'pushfold' },
  },
  pko: {
    title: 'PKO late reg', text: '120 left, 18 paid, progressive bounties.',
    form: { players: 8, stacks: [18, 25, 12, 35, 20, 9, 14, 30], model: 'icm', left: 120, payouts: typicalPayouts(18, 20000).join(', '), avgStack: 30, bountyMode: 'pko', bounties: [50, 50, 75, 50, 100, 50, 50, 62.5], otherBounty: 55, engine: 'pushfold' },
  },
};

export function defaultForm() {
  return {
    preset: 'final', players: 9, stacks: [22, 14, 31, 9, 17, 6, 19, 12, 25], bounties: [], sb: 0.5, anteMode: 'bb', ante: 1,
    model: 'icm', left: 9, payouts: typicalPayouts(9, 100000).join(', '), satSeats: 10, satValue: 215, avgStack: 25,
    bountyMode: 'none', koAmount: 25, mysteryPool: 50000, mysteryEnvelopes: 200, otherBounty: 50, engine: 'pushfold', iterations: 300,
    openSize: 2.2, threeBet: 3, postflop: true, geo: 66, samples: 10_000_000, targetCi: '', name: '',
  };
}

export function applyPreset(form, id) {
  const p = PRESETS[id];
  const base = defaultForm();
  return { ...base, ...p.form, preset: id, bounties: p.form.bounties || [], name: p.title };
}

/** The prizes a form stands for (satellite: N equal seats). */
export function payoutsOf(form) {
  if (form.model === 'satellite') return Array(Math.max(0, Math.round(form.satSeats))).fill(Number(form.satValue) || 1);
  if (form.model === 'chip') return [];
  return parseList(form.payouts, 'Payouts');
}

const ordinal = (n) => `${n}${n % 100 >= 11 && n % 100 <= 13 ? "th" : ["th", "st", "nd", "rd"][n % 10] || "th"}`;

/** Where things stand on the bubble: { paid, left, away, text }. */
export function bubbleOf(form) {
  const paid = form.model === 'satellite' ? Math.round(form.satSeats) : (() => { try { return payoutsOf(form).filter((p) => p > 0).length; } catch { return 0; } })();
  const left = Math.round(form.left);
  const away = left - paid;
  let text;
  if (!paid) text = '';
  else if (away > 1) text = `${away} players from the money: ${left} left, ${paid} ${form.model === 'satellite' ? 'seats' : 'paid'}.`;
  else if (away === 1) text = `On the bubble: ${left} left, ${paid} ${form.model === 'satellite' ? 'seats' : 'paid'}. The next player out gets nothing${form.model === 'satellite' ? ', everyone else wins a seat' : ''}.`;
  else if (away <= 0 && form.model === 'satellite') text = 'Everyone left already has a seat.';
  else text = `In the money: ${left} left, every one of them paid at least the ${ordinal(left)} prize.`;
  return { paid, left, away, text };
}

/** The nash arguments of a tournament form; throws a readable error. Async: MTT stacks come from the server. */
export async function argsOf(form) {
  const n = form.players;
  if (form.stacks.length !== n) throw new Error('Every seat needs a stack.');
  form.stacks.forEach((s, i) => { if (!(s > 0)) throw new Error(`${seatLabels(n)[i]}: enter a stack above 0.`); });
  const stacks = form.stacks.map((s) => Math.round(s * CHIPS));
  const args = { stacks, big_blind: CHIPS, small_blind: Math.round(form.sb * CHIPS) };
  if (form.anteMode !== 'none' && form.ante > 0) {
    args.ante = Math.round(form.ante * CHIPS);
    args.ante_type = form.anteMode === 'bb' ? 'bb_ante_first' : 'regular';
  }
  const left = Math.round(form.left);
  if (form.model !== 'chip' && left < n) throw new Error(`Players left (${left}) cannot be fewer than the players at this table (${n}).`);
  let equity;
  if (form.model === 'chip') {
    equity = { model: 'chip_ev' };
  } else {
    let payouts = payoutsOf(form);
    if (!payouts.length) throw new Error('Enter the payouts, top prize first.');
    if (form.model === 'satellite' && payouts.length >= left) throw new Error(`With ${payouts.length} seats and ${left} players left, everyone already has a seat. Lower the seats or raise players left.`);
    let bounty = null;
    if (form.bountyMode === 'pko') {
      const b = form.bounties.slice(0, n);
      if (b.length !== n || b.some((x) => !(x >= 0))) throw new Error('PKO: enter the bounty of every seat.');
      bounty = { type: 'progressive', bounties: b, factor: 0.5 };
    } else if (form.bountyMode === 'ko') {
      bounty = { type: 'knockout', amount: Number(form.koAmount) || 0 };
    } else if (form.bountyMode === 'mystery') {
      // A mystery bounty is a knockout worth the average envelope still in the draw (README,
      // "Mystery bounties"): the same on every player, not growing on the winner's head.
      const pool = Number(form.mysteryPool);
      const envelopes = Math.round(Number(form.mysteryEnvelopes));
      if (!(pool >= 0) || !(envelopes >= 1)) throw new Error('Mystery bounty: enter the money left in the envelopes and how many envelopes are left.');
      bounty = { type: 'knockout', amount: pool / envelopes };
    }
    if (form.model === 'fgs' || (form.model === 'satellite' && form.satFgs)) {
      if (left !== n) throw new Error('FGS plays the next hands at this table, so it needs the whole field here: set players left to the players at the table.');
      equity = { model: 'fgs', payouts: payouts.slice(0, n), depth_rules: 'auto' };
    } else if (left === n) {
      equity = { model: 'icm', payouts: payouts.slice(0, n) };
    } else {
      if (!(form.avgStack > 0)) throw new Error('Enter the average stack of the field.');
      const gen = await run('mtt_stacks', { stacks, big_blind: CHIPS, players: left, average: form.avgStack * CHIPS });
      equity = { model: 'mtt_icm', payouts: payouts.slice(0, left), other_stacks: gen.other_stacks.map((x) => Math.round(x)) };
      if (bounty?.type === 'progressive') equity.other_bounty = Number(form.otherBounty) || 0;
    }
    if (bounty) equity.bounty = bounty;
  }
  args.equity = equity;
  if (form.engine === 'full') {
    args.tree = {
      type: 'general',
      sizes_open_others: `${form.openSize}bb`, sizes_open_bu: `${form.openSize}bb`,
      sizes_3bet_ip: `${form.threeBet}x`, sizes_3bet_bb_vs_other: `${form.threeBet + 0.5}x`, sizes_3bet_sb_vs_other: `${form.threeBet + 0.5}x`,
    };
    args.postflop = form.postflop ? { type: 'basic', postflop_geo: [[Number(form.geo) || 66], [Number(form.geo) || 66]] } : { type: 'off' };
  }
  return args;
}

/** The spot the solver takes from a form. */
export async function spotOf(form, kind = 'tournament') {
  const args = await argsOf(form);
  const n = form.players;
  return {
    kind, name: form.name || PRESETS[form.preset]?.title || 'Tournament spot', form: structuredClone(form), args,
    engine: form.engine === 'full' ? 'monte_carlo' : 'enumerated',
    iterations: form.engine === 'full' ? Math.round(form.samples) : 300,
    targetCi: form.engine === 'full' && Number(form.targetCi) > 0 ? Number(form.targetCi) : null,
    seats: seatLabels(n), bb: CHIPS,
    prizePool: form.model === 'chip' ? null : payoutsOf(form).slice(0, Math.round(form.left)).reduce((a, b) => a + b, 0) + (form.bountyMode === 'pko' ? form.bounties.reduce((a, b) => a + (b || 0), 0) : form.bountyMode === 'mystery' ? Number(form.mysteryPool) || 0 : form.bountyMode === 'ko' ? (Number(form.koAmount) || 0) * Math.round(form.left) : 0),
    model: form.model,
  };
}

// ---------- the form ----------

/**
 * The tournament setup page. `onSolve(spot)` is called with the spot to calculate.
 * Returns { el, setForm(form) }.
 */
export const CAP_KEYS = ['max_bet', 'max_raises', 'bet_increment', 'min_bet'];

/** The names the server gives each cap, before and after the flop (crates/theta-api/src/nash/caps.rs). */
const CAP_NAMES = {
  max_bet: ['max_bet', 'postflop_max_bet'],
  max_raises: ['max_raises_per_street', 'postflop_max_raises_per_street', 'max_raises'],
  bet_increment: ['bet_increment', 'postflop_bet_increment'],
  min_bet: ['min_bet', 'postflop_min_bet'],
};

/**
 * The bet caps the server knows: for each cap, every place in the nash arguments that takes it
 * ({name, where: 'tree' | 'postflop' | 'top', variant, schema}). Empty when the server has none.
 */
export async function capSettings() {
  const schema = await schemaOf('nash');
  const found = {};
  const look = (props, where, variant) => {
    for (const key of CAP_KEYS) {
      for (const name of CAP_NAMES[key]) {
        if (props?.[name]) (found[key] ||= []).push({ name, where, variant, schema: props[name] });
      }
    }
  };
  look(schema.properties, 'top');
  for (const where of ['tree', 'postflop']) {
    for (const v of schema.properties[where]?.oneOf || []) look(v.properties, where, v.properties?.type?.const);
  }
  return found;
}

/** Puts a cap into nash arguments wherever the schema has it for the tree types in use (every street). */
export function setCap(args, cap, value) {
  if (!cap || value == null || value === '' || Number.isNaN(value)) return;
  for (const place of cap) {
    const s = place.schema;
    const v = s.type === 'array' && s.minItems === 2 ? [value, value] : value;
    if (place.where === 'top') args[place.name] = v;
    else if (args[place.where] && (!place.variant || args[place.where].type === place.variant)) args[place.where][place.name] = v;
  }
}
