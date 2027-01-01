// The tournament spot: its form, presets and the nash arguments it stands for.
// Stacks are entered in big blinds; the server gets chips at 100 a big blind.

import { APP, UNTIL_SETTLED, SOLVER } from './defaults.js';
import { run, schemaOf } from './api.js';
import { settings } from './settings.js';
import { betArgs, defaultBet } from './treeform.js';
import { seatLabels } from './positions.js';
import { applySettings } from './preflopsettings.js';
import { Problem } from './problem.js';

/** "50, 30, 20" or one per line -> [50, 30, 20]. */
export function parseList(text, name) {
  const parts = String(text).split(/[\s,;]+/).map((s) => s.replace(/[$%]/g, '')).filter(Boolean);
  const values = parts.map(Number);
  if (values.some((v) => !Number.isFinite(v) || v < 0)) throw new Problem(`${name}: one of them is not a number of 0 or more.`, { fix: 'Write numbers with commas between them.', field: name === 'Payouts' ? 'payouts' : 'other_stacks' });
  return values;
}

export const CHIPS = 100;

/** An amount of a hand in big blinds, to the solver's smallest amount (a hundredth of a chip at CHIPS a big blind): 25 at 150 is 0.1667. */
export const toBb = (chips, bb) => Math.round(((chips || 0) / bb) * CHIPS * 100) / (CHIPS * 100);
/** And back: chips at CHIPS a big blind, not whole ones (0.1667bb is 16.67, not 17; a stack of 40.125bb is 4012.5, not 4013). */
export const postChips = (x) => Math.round((Number(x) || 0) * CHIPS * 100) / 100;

/**
 * Whether nash arguments that do not say it (a saved hand, a setup) are a tournament's or a cash game's: the form and the unit the
 * page shows them in. Prizes make a tournament, rake a cash game. Without either: the cash form has no ante, and the tournament
 * form is the one that writes chips, 100 or more a big blind.
 */
export function gameKind(args) {
  const eq = args.equity || {};
  if (eq.model && eq.model !== 'chip_ev') return 'tournament';
  if (eq.rake?.fraction > 0) return 'cash';
  return args.ante > 0 || args.big_blind >= CHIPS ? 'tournament' : 'cash';
}

/** Seat names counted back from the BB (tourney.js, the one copy). */

/** The seat labels of a form: a dead small blind (skip_sb) leaves the SB out. */
export const formLabels = (form) => (form.skipSb ? seatLabels(form.players + 1).filter((l) => l !== 'SB') : seatLabels(form.players));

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
    preset: 'final', players: 9, stacks: [22, 14, 31, 9, 17, 6, 19, 12, 25], bounties: [], sb: 0.5, anteMode: '', ante: '', // (who posts an ante is the user's word, never the form's)
   
    model: 'icm', left: 9, payouts: typicalPayouts(9, 100000).join(', '), satSeats: 10, satValue: 215, avgStack: 25,
    bountyMode: 'none', koAmount: 25, mysteryPool: 50000, mysteryEnvelopes: 200, otherBounty: 50, engine: 'pushfold', iterations: SOLVER.iterations,
    openSize: APP.open, threeBet: APP.threeBet, postflop: true, geo: SOLVER.geo, deals: UNTIL_SETTLED, targetCi: '', name: '',
    bbAnteOrder: 'blind_first', straddle: 'off', splash: 0, skipSb: false, movingButton: false, chipBB: '',
    fgsAuto: true, fgsDepth: 2, fgsDepth3: '', nextLevel: { on: false, at: 2, sb: 1, bb: 2, ante: '', from: '' }, satFgs: false,
    pkoFactor: 50, chips: null, mttMode: 'average', mttText: '', solver: 'auto', bet: defaultBet(),
    satExtra: '', satTarget: '', contPlayers: '', contSteps: '', contPot: '', more: {},
  };
}

export function applyPreset(form, id) {
  const p = PRESETS[id];
  const base = defaultForm();
  // (No preset says an ante: the one chosen in the form stays.)
  const { anteMode, ante, bbAnteOrder } = { ...base, ...form };
  return { ...base, ...p.form, anteMode, ante, bbAnteOrder, preset: id, bounties: p.form.bounties || [], name: p.title };
}

/** The prizes a form stands for (satellite: N equal seats). */
export function payoutsOf(form) {
  if (form.model === 'satellite') return [...Array(Math.max(0, Math.round(form.satSeats))).fill(Number(form.satValue) || 1), ...parseList(form.satExtra || '', 'Prizes after the seats')];
  if (form.model === 'chip') return [];
  return parseList(form.payouts, 'Payouts');
}

/** A target stack wins the seat (American satellite). */
export const isMilestone = (form) => form.model === 'satellite' && String(form.satTarget ?? '').trim() !== '';
/** The payout models that hold only this table: FGS and the continuation model play its next hands, a target stack ends its seats. */
export const tableOnly = (form) => form.model === 'fgs' || form.model === 'continuation' || isMilestone(form) || (form.model === 'satellite' && !!form.satFgs);

/** Changes a form's payout model (`edit`): one that holds only this table sets players left to it, and leaving it brings the
 *  field's players left back. */
export function changeModel(form, edit) {
  const was = tableOnly(form);
  edit();
  if (tableOnly(form)) {
    if (!was) form.leftInField = form.left;
    form.left = form.players;
  } else if (was && form.leftInField != null) {
    form.left = Math.max(form.players, form.leftInField);
    form.leftInField = null;
  }
}

/** What the Advanced settings' reasons need to know of the form (preflopsettings.js contextOf, before there is a request). */
export function contextOfForm(form) {
  const mc = engineOf(form) === 'monte_carlo';
  const full = form.engine === 'full';
  const script = full && form.bet?.tree === 'script';
  const others = form.model !== 'chip' && !tableOnly(form) && (form.mttMode === 'typed' ? String(form.mttText || '').trim() !== '' : Math.round(form.left) > form.players);
  return {
    mc, tree: !full ? 'push_fold' : script ? 'script' : 'full', post: !full || !mc || script ? 'off' : !form.bet || form.bet.post === 'quick' ? (form.postflop ? 'basic' : 'off') : form.bet.post,
    chip: form.model === 'chip', field: others && !(form.model === 'satellite' && String(form.satExtra || '').trim() !== ''),
  };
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

/** The engine a form solves with: the choice in Engine, else exact for push/fold and Monte Carlo for a full tree. */
export const engineOf = (form) => (form.solver === 'monte_carlo' || form.solver === 'enumerated' ? form.solver : form.engine === 'full' ? 'monte_carlo' : 'enumerated');

/** The other tables' stacks typed in the MTT stacks section (bb), or null when the field is generated. */
export function typedOthers(form) {
  if (form.model === 'chip' || tableOnly(form) || form.mttMode !== 'typed') return null;
  return parseList(form.mttText || '', 'Stacks at the other tables').filter((x) => x > 0);
}

const blank = (x) => String(x ?? '').trim() === '';
/** Who posts the ante of this hand, in nash's words; '' for no ante (None, or a size of 0; without a size it is asked for). */
export const anteKind = (form) => (!form.anteMode || form.anteMode === 'none' || (!blank(form.ante) && Number(form.ante) === 0) ? '' : form.anteMode === 'bb' ? (form.bbAnteOrder === 'ante_first' ? 'bb_ante_first' : 'bb_blind_first') : 'regular');
/** The form's `anteMode` of nash arguments; '': they do not say it (no ante, or one without its kind), so the form asks. */
export const anteModeOf = (a) => (a.ante == null ? '' : !(a.ante > 0) ? 'none' : { regular: 'all', bb_blind_first: 'bb', bb_ante_first: 'bb' }[a.ante_type] ?? '');
/** Another way to post this hand's ante, chosen in the form: a size for the table is none per player, so it stays between the two big blind antes only. */
export const changeAnteMode = (form, mode) => changeAnte(form, () => {
  if (form.anteMode !== mode) form.ante = '';
  form.anteMode = mode;
});
/** A form kept by this browser or in a saved spot. Until 2026-12-26 a raised ante of 0 was what nobody had typed. */
export function keptForm(form) {
  const nl = form.nextLevel;
  return nl && nl.from === undefined ? { ...form, nextLevel: { ...nl, ante: Number(nl.ante) > 0 ? nl.ante : '', from: '' } } : form;
}
/** The models that play the next hands, with this hand's blinds. */
export const playsOn = (form) => form.model === 'fgs' || form.model === 'continuation' || (form.model === 'satellite' && !!form.satFgs && !isMilestone(form));
/** Another payer of the ante in the form (`edit`), the hand's or the raised level's (`nextLevel.from`, used where this hand has none). The raised one's size
 *  stays between the two big blind antes only: one for the table is none per player (payouts.js chooseAnte, the same on the postflop pages). */
export function changeAnte(form, edit) {
  const payer = () => anteKind(form) || form.nextLevel?.from || '';
  const [had, was] = [anteKind(form), payer()];
  edit();
  const nl = form.nextLevel;
  if (!nl) return;
  // None now: who paid it pays the raised one, until another is chosen.
  if (had && !anteKind(form)) nl.from = had;
  const now = payer();
  if (was && (!now || (was === 'regular') !== (now === 'regular'))) nl.ante = '';
}

/** FGS depth arguments: Auto takes HRC's depth rules (Settings), else the depth of the form. */
export function fgsDepthOf(form) {
  const out = {};
  if (form.fgsAuto !== false) {
    if (settings.get('fgsRulesEnabled') !== false) out.depth_rules = settings.get('fgsRules') || 'auto';
    else out.depth = Math.max(1, Math.round(Number(settings.get('fgsDepth')) || 1));
  } else {
    const d = Math.round(Number(form.fgsDepth));
    if (!(d >= 1 && d <= 19)) throw new Problem('The FGS depth has to be a whole number from 1 to 19.', { fix: 'Change it, or set the depth to Auto.', field: 'equity.depth' });
    out.depth = d;
  }
  const d3 = String(form.fgsDepth3 ?? '').trim() !== '' ? Number(form.fgsDepth3) : Number(settings.get('fgsDepth3way'));
  if (Number.isFinite(d3) && d3 > 0) out.depth_3way = Math.round(d3);
  const nl = form.nextLevel;
  if (nl?.on) {
    const missing = (what, key) => { throw new Problem(`FGS, blinds go up: ${what}.`, { fix: 'Enter it, or leave the blinds as they are.', field: `equity.next_level.${key}` }); };
    if (!(nl.at >= 1)) missing('the depth is a whole number of 1 or more', 'at_depth');
    if (blank(nl.sb) || !(nl.sb >= 0)) missing('the new small blind is not given', 'small_blind');
    if (!(nl.bb > 0)) missing('the new big blind is not given', 'big_blind');
    if (blank(nl.ante) || !(nl.ante >= 0)) throw new Problem('FGS, blinds go up: the new ante is not given.', { fix: 'Enter it; 0 for none.', field: 'equity.next_level.ante' });
    if (nl.ante > 0 && !anteKind(form) && !nl.from) throw new Problem('FGS, blinds go up: this hand has no ante, and nobody is said to pay the new one.', { fix: 'Choose who posts it.', field: 'equity.next_level.ante' });
    out.next_level = { at_depth: Math.round(nl.at), big_blind: postChips(nl.bb), small_blind: postChips(nl.sb), ante: postChips(nl.ante) };
  }
  return out;
}

/** The nash arguments of a tournament form; throws a readable error. Async: MTT stacks come from the server. */
export async function argsOf(form) {
  const n = form.players;
  const labels = formLabels(form);
  if (form.stacks.length !== n) throw new Problem('Every seat needs a stack.', { fix: 'Enter one for each seat, or remove the seat.', field: 'stacks' });
  form.stacks.forEach((s, i) => { if (!(s > 0)) throw new Problem(`${labels[i]} needs a stack above 0.`, { fix: 'Enter it, or remove the seat.', field: `stacks.${i}` }); });
  const stacks = form.stacks.map(postChips);
  if (blank(form.sb)) throw new Problem(form.skipSb ? 'The small blind is dead in this hand only: its size is needed for the hands and flops that follow.' : 'The small blind is not given.', { fix: 'Enter it; 0 for none.', field: 'small_blind' });
  if (!form.anteMode) throw new Problem('Nobody is said to post the ante.', { fix: 'Choose who posts it, or None.', field: 'ante' });
  if (form.anteMode !== 'none' && blank(form.ante)) throw new Problem('The ante has no size.', { fix: 'Enter it, or choose None.', field: 'ante' });
  const args = { stacks, big_blind: CHIPS, small_blind: postChips(form.sb) };
  Object.assign(args, anteKind(form) ? { ante: postChips(form.ante), ante_type: anteKind(form) } : { ante: 0 });
  if (form.straddle && form.straddle !== 'off') args.straddle = form.straddle;
  if (Number(form.splash) > 0) args.splash = postChips(form.splash);
  if (form.skipSb) args.skip_sb = true;
  if (form.movingButton) args.moving_button = true;
  const others = typedOthers(form);
  const left = others ? n + others.length : Math.round(form.left);
  if (form.model !== 'chip' && left < n) throw new Problem(`Players left is ${left || 'blank'}, but ${n} sit at this table.`, { fix: `Set players left to ${n} or more.`, field: 'equity.other_stacks.left' });
  let equity;
  if (form.model === 'chip') {
    equity = { model: 'chip_ev' };
  } else {
    let payouts = payoutsOf(form);
    if (!payouts.length) throw new Problem('The payouts are missing.', { fix: 'Enter the prizes, first place first, or load a structure.', field: 'equity.payouts' });
    if (form.bountyMode === 'none' && !payouts.some((p) => p > 0)) throw new Problem('Every payout is 0, so no result is worth more than another.', { fix: 'Enter the prizes, first place first, or choose Chip EV.', field: 'equity.payouts' });
    const seats = Math.round(form.satSeats);
    if (form.model === 'satellite' && !isMilestone(form) && seats >= left) throw new Problem(`With ${seats} seats and ${left} players left, everyone already has a seat.`, { fix: 'Lower the seats or raise players left.', field: 'equity.other_stacks.left' });
    let bounty = null;
    if (form.model === 'continuation' || isMilestone(form)) {
      // Neither takes bounties; the form hides them.
    } else if (form.bountyMode === 'pko') {
      const b = form.bounties.slice(0, n);
      if (b.length !== n || b.some((x) => !(x >= 0))) throw new Error('PKO: enter the bounty of every seat.');
      const factor = (Number(form.pkoFactor ?? 50)) / 100;
      if (!(factor > 0 && factor <= 1)) throw new Error('PKO: the share paid out at once is a percentage above 0, at most 100.');
      bounty = { type: 'progressive', bounties: b, factor };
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
    if (isMilestone(form)) {
      const target = Number(form.satTarget);
      if (!(target > 0)) throw new Problem('Satellite: the target stack is above 0, in big blinds.', { fix: 'Correct it, or leave it blank for none.', field: 'equity.milestone.target' });
      const extra = payouts.slice(seats);
      equity = { model: 'satellite', seats, seat_value: Number(form.satValue) || 1, ...(extra.length ? { extra } : {}), milestone: { target: Math.round(target * CHIPS) } };
    } else if (form.model === 'continuation') {
      if (left !== n) throw new Problem('The continuation model plays on at this table, so everyone left has to sit here.', { fix: `Set players left to ${n}, or choose ICM.`, field: 'equity.other_stacks.left' });
      equity = { model: 'continuation', payouts: payouts.slice(0, n) };
      for (const [key, arg, name, lo, hi] of [['contPlayers', 'players', 'players solved', 2, 4], ['contSteps', 'steps', 'grid steps', 6, 400], ['contPot', 'max_active', 'players in a pot', 2, 3]]) {
        if (String(form[key] ?? '').trim() === '') continue;
        const x = Number(form[key]);
        if (!Number.isInteger(x) || x < lo || x > hi) throw new Problem(`Continuation, ${name}: a whole number from ${lo} to ${hi}, or blank.`, { field: `equity.${arg}` });
        equity[arg] = x;
      }
    } else if (form.model === 'fgs' || (form.model === 'satellite' && form.satFgs)) {
      if (left !== n) throw new Problem('FGS plays the next hands at this table, so everyone left has to sit here.', { fix: `Set players left to ${n}, or choose ICM.`, field: 'equity.other_stacks.left' });
      equity = { model: 'fgs', payouts: payouts.slice(0, n), ...fgsDepthOf(form) };
    } else if (left === n) {
      equity = form.model === 'satellite' && payouts.length > seats ? { model: 'satellite', seats, seat_value: Number(form.satValue) || 1, extra: payouts.slice(seats) } : { model: 'icm', payouts: payouts.slice(0, n) };
    } else {
      let other;
      if (others) other = others.map(postChips);
      else {
        if (!(form.avgStack > 0)) throw new Problem('The average stack of the field is missing.', { fix: 'Enter it in big blinds.', field: 'equity.other_stacks.average' });
        const gen = await run('mtt_stacks', { stacks, big_blind: CHIPS, players: left, average: form.avgStack * CHIPS });
        other = gen.other_stacks.map((x) => Math.round(x));
      }
      equity = form.model === 'satellite' && payouts.length > seats ? { model: 'satellite', seats, seat_value: Number(form.satValue) || 1, extra: payouts.slice(seats), other_stacks: other } : { model: 'mtt_icm', payouts: payouts.slice(0, left), other_stacks: other };
      if (bounty?.type === 'progressive') equity.other_bounty = Number(form.otherBounty) || 0;
    }
    if (bounty) equity.bounty = bounty;
  }
  args.equity = equity;
  // One kind counts for every hand: with no ante now, it is who posts the raised level's.
  if (equity.next_level?.ante > 0 && !anteKind(form)) args.ante_type = form.nextLevel.from;
  const mc = engineOf(form) === 'monte_carlo';
  if (form.engine === 'full') {
    args.tree = {
      type: 'general',
      sizes_open_others: `${form.openSize}bb`, sizes_open_bu: `${form.openSize}bb`,
      sizes_3bet_ip: `${form.threeBet}x`, sizes_3bet_bb_vs_other: `${form.threeBet + 0.5}x`, sizes_3bet_sb_vs_other: `${form.threeBet + 0.5}x`,
    };
    if (mc) args.postflop = form.postflop ? { type: 'basic', postflop_geo: [[Number(form.geo) || SOLVER.geo], [Number(form.geo) || SOLVER.geo]] } : { type: 'off' };
    if (form.bet) {
      const b = await betArgs(form.bet, { mc });
      if (b.tree) { args.tree = b.tree; if (b.tree.type === 'script') delete args.postflop; }
      if (b.postflop) args.postflop = b.postflop;
      for (const k of ['abstraction', 'max_active', 'check_nodes']) if (b[k] !== undefined && !(k === 'check_nodes' && b[k] === 'auto')) args[k] = b[k];
    }
  } else if (form.bet?.maxActive !== '' && form.bet?.maxActive != null) {
    const m = Number(form.bet.maxActive);
    if (Number.isInteger(m) && m >= 2) args.max_active = mc ? m : Math.min(3, m);
  }
  return applySettings(args, engineOf(form), form.more, { unit: 'bb', chips: CHIPS });
}

/** The spot the solver takes from a form. */
export async function spotOf(form, kind = 'tournament') {
  const args = await argsOf(form);
  const n = form.players;
  return {
    kind, name: form.name || PRESETS[form.preset]?.title || 'Tournament spot', form: structuredClone(form), args,
    engine: engineOf(form),
    iterations: engineOf(form) === 'monte_carlo' ? Math.round(form.deals) || UNTIL_SETTLED : Math.round(form.iterations) || SOLVER.iterations,
    targetCi: engineOf(form) === 'monte_carlo' && Number(form.targetCi) > 0 ? Number(form.targetCi) : null,
    seats: formLabels(form), bb: CHIPS,
    prizePool: form.model === 'chip' ? null : payoutsOf(form).slice(0, args.equity?.other_stacks ? n + args.equity.other_stacks.length : Math.round(form.left)).reduce((a, b) => a + b, 0) + (form.bountyMode === 'pko' ? form.bounties.reduce((a, b) => a + (b || 0), 0) : form.bountyMode === 'mystery' ? Number(form.mysteryPool) || 0 : form.bountyMode === 'ko' ? (Number(form.koAmount) || 0) * Math.round(form.left) : 0),
    straddle: args.straddle || null,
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
