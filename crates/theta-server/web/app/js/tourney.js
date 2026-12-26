// theta app: the quick tournament form's model (ROADMAP "GTO Wizard-style ICM setup", items 1-2):
// payouts, entries, players left, the field (average or its stacks), the table's stacks in our
// position names, blinds and antes, and the nash request it stands for. No DOM and no imports but problem.js, so
// tests run it in plain node (crates/theta-server/tests/tourney_form.rs).
//
//   defaultQuick()                      a new form
//   formFromSpotFile(json)              a GTOW ICM spot file (fixtures/gtow/icm/*.json,
//                                       theta-gtow-icm-spot/1), its theta_request, or plain nash arguments
//   await requestOf(form, generate)     the nash arguments; generate(args) is the mtt_stacks operation
//                                       (called only when the field is given by its average)
//   modelOf(form)                       'icm' (final table: everyone left is seated) or 'mtt_icm'
//   placesPaid(form), standing(form)    places paid; where the table stands on the ladder (text)
//   ladderText(payouts)                 a ladder as lobby lines ("10-11\t748900"), read back exactly
//   seatLabels(n)                       our position names counted back from the BB
//   resizeTable(stacks, n, fill)        the table's stacks for n seats, the BB's side kept
//   blindsText(form), parseBlinds(text) the blinds in one compact form: 100/200(200) with a BB ante,
//                                       100(25)/200(25) with an ante from everyone, 100/200 with none; 2M/4M(4M)
//   stages(form)                        the stage buttons: Bubble (paid + 1), FT bubble (table + 1), Final table
//   prizeAt(form, left), nextJump(form) the prize everyone left is sure of; the next pay jump
//   payoutBands(payouts)                the ladder as bands of equal prizes [{ from, to, prize }]
//   leftToSlider / sliderToLeft         players left on a log scale from the table to the entries (0..1000)
//
// Units: chips everywhere (blinds, ante, payouts in the prize pool's currency); the table's and the
// field's stacks in chips or in big blinds (form.unit), sent as chips.

import { applySettings, moreFrom } from './preflopsettings.js';
import { Problem } from './problem.js';

/** The Small blind field of a spot form: greyed out (disabled, value kept) while "Dead small blind" is ticked, but not where it has no value yet, nor where the model plays the next hands (`playsOn`), which have one. */
export const sbFieldState = (form, playsOn = false) => ({ disabled: !!form.skipSb && !playsOn && String(form.sb ?? '') !== '', title: !form.skipSb ? '' : playsOn ? 'Dead small blind: none is posted in this hand; the next hands have this one' : 'Dead small blind: no small blind is posted' });

/** Seat names counted back from the BB: n-handed = the last n of U9 U8 U7 LJ HJ CO BTN SB BB
 * (heads-up: SB, BB). Ten or more players add U10, U11 ... before U9. */
const OUR_SEATS = ['U9', 'U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
export const seatLabels = (n) => {
  if (n <= 2) return ['SB', 'BB'].slice(2 - n);
  const extra = Array.from({ length: Math.max(0, n - 9) }, (_, i) => `U${n - i}`);
  return [...extra, ...OUR_SEATS.slice(Math.max(0, 9 - n))];
};

/** The owner's default share of the field paid, and WSOP's. */
export const PAID_SHARE = 12.5;
export const WSOP_SHARE = 15;
export const MAX_SEATS = 10;

export function defaultQuick() {
  return {
    name: '', source: '',
    // the field and its payouts
    entries: 1000, left: 40, prizePool: 100000, wsop: false, flight: false, paidShare: PAID_SHARE,
    payoutMode: 'standard', ladderText: '', payouts: [],
    fieldMode: 'average', avg: 25 * 2000, fieldText: '',
    // the table
    unit: 'chips', players: 8, stacks: [50000, 38000, 62000, 21000, 45000, 30000, 74000, 26000], names: [],
    sb: 1000, bb: 2000, anteKind: '', ante: '', // (who posts an ante is the user's word)
    bbOrder: 'blind_first',
    // the Advanced settings that differ from their defaults (preflopsettings.js)
    more: {},
  };
}

const num = (x) => (typeof x === 'number' ? x : Number(String(x ?? '').trim()));

/** Numbers of a pasted list: one per line, or separated by spaces, commas or semicolons (a comma
 * between groups of three digits, "1,234,567", is a thousands separator). */
export function parseStacks(text, what = 'Stacks') {
  const t = String(text ?? '').replace(/(\d),(?=\d{3}(?!\d))/g, '$1');
  const parts = t.split(/[\s,;]+/).filter(Boolean);
  const values = parts.map(Number);
  const bad = parts.findIndex((p, i) => !Number.isFinite(values[i]) || values[i] <= 0);
  if (bad >= 0) throw new Error(`${what}: "${parts[bad]}" is not a stack above 0.`);
  return values;
}

/** The table's stacks (action order, first to act first) for n seats: positions are counted back from the BB, so
 * the stacks from the BB back keep their seats; a shorter table drops the earliest seats, a longer one adds `fill`
 * (or the first stack) before the first. */
export function resizeTable(stacks, n, fill) {
  const k = Math.max(2, Math.min(MAX_SEATS, Math.round(n) || 2));
  if (stacks.length >= k) return stacks.slice(stacks.length - k);
  return [...Array(k - stacks.length).fill(stacks[0] ?? fill), ...stacks];
}

/** An amount to the millionth of a chip, as amounts are counted (12.5 big blinds of 1 are 12.5 chips). */
export const exact = (x) => Number(x.toFixed(6));

/** Stacks for the other tables. The generator makes whole chips: small blinds are counted a hundredfold and more for it. */
export async function generated(generate, { stacks, bb, left, average }) {
  const k = bb < 100 ? 10 ** Math.ceil(Math.log10(100 / bb)) : 1;
  const g = await generate({ stacks: stacks.map((x) => Math.round(x * k)), big_blind: exact(bb * k), players: left, average: exact(average * k) });
  return g.other_stacks.map((x) => exact(Math.round(x) / k));
}

/** A stack and a list of them as their fields show them: six decimals; the form keeps all of them. */
export const shownStack = (x) => (x == null || x === '' || !Number.isFinite(Number(x)) ? x : exact(Number(x)));
export const shownText = (text) => String(text ?? '').replace(/\d+\.\d{7,}/g, (x) => String(exact(Number(x))));

/** The stacks in the other unit, 'bb' or 'chips'. In big blinds unrounded (10,000 chips of 300 are 33.333…), so that the chips come back. */
export function switchUnit(f, unit) {
  if (unit === f.unit) return;
  const bb = Number(f.bb) || 1;
  const conv = (x) => (unit === 'bb' ? x / bb : exact(x * bb));
  f.stacks = f.stacks.map((x) => conv(Number(x)));
  f.avg = conv(Number(f.avg) || 0);
  try { f.fieldText = parseStacks(f.fieldText).map(conv).join('\n'); } catch { /* keep the text */ }
  f.unit = unit;
}

/** The table's stacks in chips. */
export function tableChips(form) {
  const bb = num(form.bb);
  return form.stacks.slice(0, form.players).map((s) => (form.unit === 'bb' ? exact(num(s) * bb) : num(s)));
}

/** The field's listed stacks in chips (fieldMode 'list'). */
export function fieldChips(form) {
  const bb = num(form.bb);
  return parseStacks(form.fieldText, 'Stacks of the field').map((s) => (form.unit === 'bb' ? exact(s * bb) : s));
}

export const placesPaid = (form) => (form.payouts || []).filter((p) => p > 0).length;
export const modelOf = (form) => (Math.round(num(form.left)) <= form.players ? 'icm' : 'mtt_icm');

const ordinal = (n) => `${n}${n % 100 >= 11 && n % 100 <= 13 ? 'th' : ['th', 'st', 'nd', 'rd'][n % 10] || 'th'}`;

/** Where the table stands: { left, paid, away, text }. */
export function standing(form) {
  const left = Math.round(num(form.left));
  const paid = placesPaid(form);
  const away = left - paid;
  let text = '';
  if (!paid) text = 'No payouts yet.';
  else if (left <= form.players) text = `Final table: ${left} left, ICM over the table.`;
  else if (away > 1) text = `${away} from the money.`;
  else if (away === 1) text = 'On the money bubble: the next player out gets nothing.';
  else text = `In the money: everyone left is paid at least the ${ordinal(left)} prize.`;
  return { left, paid, away, text };
}

/** A prize as plain digits; a fraction never has exactly 3 decimals (the ladder reader takes "1.234" as 1234). */
const plain = (x) => {
  const t = String(Math.round(x * 1e6) / 1e6);
  return /\.\d{3}$/.test(t) ? `${t}0` : t;
};

/** A ladder as lobby lines, bands of equal prizes as "10-11", read back exactly by payout_ladder. */
export function ladderText(payouts) {
  const lines = [];
  for (let i = 0; i < payouts.length;) {
    let j = i;
    while (j + 1 < payouts.length && payouts[j + 1] === payouts[i]) j += 1;
    lines.push(`${i === j ? i + 1 : `${i + 1}-${j + 1}`}\t${plain(payouts[i])}`);
    i = j + 1;
  }
  return lines.join('\n');
}

/** The nash arguments of a quick form (push/fold); throws a readable error. */
export async function requestOf(form, generate) {
  const n = form.players;
  const labels = seatLabels(n);
  if (!(n >= 2 && n <= MAX_SEATS)) throw new Problem(`The table has 2 to ${MAX_SEATS} players.`, { fix: 'Add or remove a seat.', field: 'stacks' });
  const bb = num(form.bb);
  const sb = num(form.sb);
  if (!(bb > 0)) throw new Problem('The big blind has to be above 0.', { fix: 'Enter it in chips.', field: 'big_blind' });
  const blank = (x) => String(x ?? '').trim() === '';
  if (blank(form.sb) || !(sb >= 0)) throw new Problem('The small blind has to be 0 or more.', { fix: 'Enter it in chips.', field: 'small_blind' });
  const stacks = tableChips(form);
  if (stacks.length !== n) throw new Problem('Every seat needs a stack.', { fix: 'Enter one for each seat, or remove the seat.', field: 'stacks' });
  stacks.forEach((s, i) => { if (!(s > 0)) throw new Problem(`${labels[i]} needs a stack above 0.`, { fix: 'Enter it, or remove the seat.', field: `stacks.${i}` }); });
  const args = { stacks, big_blind: bb, small_blind: sb };
  const ante = num(form.ante);
  if (!form.anteKind) throw new Problem('Nobody is said to post the ante.', { fix: 'Choose who posts it, or None.', field: 'ante' });
  if (form.anteKind !== 'none' && blank(form.ante)) throw new Problem('The ante has no size.', { fix: 'Enter it, or choose None.', field: 'ante' });
  args.ante = form.anteKind === 'none' ? 0 : ante;
  if (args.ante > 0) {
    args.ante_type = form.anteKind === 'bb' ? (form.bbOrder === 'ante_first' ? 'bb_ante_first' : 'bb_blind_first') : 'regular';
  }
  const left = Math.round(num(form.left));
  if (!(left >= n)) throw new Problem(`Players left is ${Number.isFinite(left) ? left : 'blank'}, but ${n} sit at this table.`, { fix: `Set players left to ${n} or more.`, field: 'equity.other_stacks.left' });
  const entries = Math.round(num(form.entries));
  if (entries > 0 && left > entries) throw new Problem(`Players left (${left}) is more than the entries (${entries}).`, { fix: 'Lower players left or raise the entries.', field: 'equity.other_stacks.left' });
  const payouts = (form.payouts || []).map(Number);
  if (!payouts.length || payouts.some((p) => !(p >= 0))) throw new Problem('The payouts are missing.', { fix: 'Paste the lobby\'s ladder, or choose the standard one.', field: 'equity.payouts' });
  if (left === n) {
    args.equity = { model: 'icm', payouts: payouts.slice(0, left) };
    return applySettings(args, 'enumerated', form.more, { chips: bb });
  }
  let other;
  if (form.fieldMode === 'list') {
    other = fieldChips(form);
    if (other.length !== left - n) throw new Problem(`The list has ${other.length} stacks, but ${left - n} players are at the other tables.`, { fix: 'Add or remove stacks, or change players left.', field: 'equity.other_stacks' });
  } else {
    const avg = num(form.avg) * (form.unit === 'bb' ? bb : 1);
    if (!(avg > 0)) throw new Problem('The average stack of the field is missing.', { fix: 'Enter it, or paste the field\'s stacks.', field: 'equity.other_stacks.average' });
    other = await generated(generate, { stacks, bb, left, average: avg });
  }
  args.equity = { model: 'mtt_icm', payouts: payouts.slice(0, left), other_stacks: other };
  return applySettings(args, 'enumerated', form.more, { chips: bb });
}

/** What the Advanced settings' reasons need to know of the form: always the enumerated engine, push or fold. */
export const contextOfForm = (form) => ({ mc: false, tree: 'push_fold', post: 'off', chip: false, field: Math.round(num(form.left)) > form.players });

/** A quick form from plain nash arguments ({stacks, big_blind, small_blind, ante, ante_type, equity}). */
function fromNash(a, f) {
  const n = a.stacks.length;
  if (n < 2 || n > MAX_SEATS) throw new Error(`The spot has ${n} players; the quick form takes 2 to ${MAX_SEATS}.`);
  f.players = n;
  f.unit = 'chips';
  f.stacks = a.stacks.map(Number);
  f.bb = Number(a.big_blind);
  f.sb = Number(a.small_blind ?? a.big_blind / 2);
  // (What the arguments do not say is asked: '' is no kind.)
  f.ante = a.ante == null ? '' : Number(a.ante);
  f.anteKind = a.ante == null ? '' : !(a.ante > 0) ? 'none' : { regular: 'all', bb_blind_first: 'bb', bb_ante_first: 'bb' }[a.ante_type] ?? '';
  f.bbOrder = a.ante_type === 'bb_ante_first' ? 'ante_first' : 'blind_first';
  const eq = a.equity || {};
  if (eq.model !== 'icm' && eq.model !== 'mtt_icm') throw new Error(`The spot's equity model is ${eq.model || 'chip EV'}; the quick form takes ICM and MTT ICM.`);
  f.payouts = (eq.payouts || []).map(Number);
  f.payoutMode = 'pasted';
  f.ladderText = ladderText(f.payouts);
  f.prizePool = f.payouts.reduce((x, y) => x + y, 0);
  const others = eq.other_stacks || [];
  f.left = n + others.length;
  f.entries = Math.max(f.left, f.payouts.length);
  f.fieldMode = others.length ? 'list' : 'average';
  f.fieldText = others.join('\n');
  f.more = moreFrom(a);
  const all = [...f.stacks, ...others];
  const avg = all.reduce((x, y) => x + y, 0) / all.length;
  f.avg = f.bb < 100 ? Math.round(avg * 1e4) / 1e4 : Math.round(avg);
  return f;
}

/** A quick form from a spot file: the GTOW ICM spot format (fixtures/gtow/icm/README.md), its
 * theta_request ({operation: "nash", args}), or nash arguments. */
export function formFromSpotFile(d) {
  const f = defaultQuick();
  if (d && Array.isArray(d.stacks)) return fromNash(d, f);
  if (d && d.operation === 'nash' && d.args) return fromNash(d.args, f);
  if (!d || !d.tournament || !d.stage || !d.table?.players) {
    throw new Error('Not a spot file: expected a GTOW ICM spot (theta-gtow-icm-spot/1), a theta_request or nash arguments.');
  }
  const t = d.tournament;
  const s = d.stage;
  const players = d.table.players;
  const n = players.length;
  if (n < 2 || n > MAX_SEATS) throw new Error(`The spot's table has ${n} players; the quick form takes 2 to ${MAX_SEATS}.`);
  const labels = seatLabels(n);
  const named = players.map((p) => p.pos).filter(Boolean);
  if (named.length === n && named.some((p, i) => p !== labels[i])) {
    throw new Error(`The spot's seats (${named.join(' ')}) are not the ${n}-handed positions counted back from the BB (${labels.join(' ')}): list the players in action order, first to act first.`);
  }
  const req = d.theta_request?.args || {};
  f.name = [d.id, t.name && `${t.name}${s.name ? `, ${s.name}` : ''}`].filter(Boolean).join(': ');
  f.source = d.id || '';
  f.unit = 'chips';
  f.players = n;
  f.stacks = players.map((p) => Number(p.chips));
  f.names = players.map((p) => p.name || '');
  f.sb = Number(s.small_blind);
  f.bb = Number(s.big_blind);
  f.ante = s.ante == null ? '' : Number(s.ante);
  f.anteKind = s.ante == null ? '' : !(f.ante > 0) ? 'none' : { per_player: 'all', bb_ante: 'bb' }[s.ante_kind] ?? '';
  f.bbOrder = req.ante_type === 'bb_ante_first' ? 'ante_first' : 'blind_first';
  f.entries = Number(s.entries ?? t.entries);
  f.left = Number(s.players_left);
  f.payouts = (t.payouts || req.equity?.payouts || []).map(Number);
  f.payoutMode = 'pasted';
  f.ladderText = ladderText(f.payouts);
  f.prizePool = Number(t.payout_sum ?? f.payouts.reduce((x, y) => x + y, 0));
  f.wsop = /\bWSOP\b/.test(t.name || '');
  f.paidShare = f.wsop ? WSOP_SHARE : PAID_SHARE;
  f.flight = d.field === 'flight';
  const others = s.field?.other_stacks || req.equity?.other_stacks || [];
  f.fieldMode = others.length ? 'list' : 'average';
  f.fieldText = others.join('\n');
  f.avg = Number(s.avg_stack_chips) || f.avg;
  return f;
}

// ---------- the redesign's tournament setup (simstourney.js) ----------

/** 2000000 → "2M", 25000 → "25K", 200 → "200", 2500 → "2500": a lobby's short form. */
export function chipsShort(x) {
  const v = Number(x);
  if (!Number.isFinite(v)) return '';
  const t = (y) => String(Number(y.toFixed(6)));
  if (v >= 1e6 && v % 1e4 === 0) return `${t(v / 1e6)}M`;
  if (v >= 1e4 && v % 100 === 0) return `${t(v / 1e3)}K`;
  return t(v);
}

/** The blinds in the owner's one form: 100/200(200) BB ante, 100(25)/200(25) everyone antes, 100/200 none; 100/200(?) where nobody said it. */
export function blindsText({ sb, bb, ante = 0, anteKind = '' }) {
  if (!anteKind) return `${chipsShort(sb)}/${chipsShort(bb)}(?)`;
  const a = Number(ante) > 0 && anteKind !== 'none' ? chipsShort(ante) : null;
  if (!a) return `${chipsShort(sb)}/${chipsShort(bb)}`;
  return anteKind === 'all' ? `${chipsShort(sb)}(${a})/${chipsShort(bb)}(${a})` : `${chipsShort(sb)}/${chipsShort(bb)}(${a})`;
}

const chipsOf = (t) => {
  const m = String(t).trim().replace(/,/g, '').match(/^(\d+(?:\.\d+)?)\s*([kKmM]?)$/);
  if (!m) return NaN;
  // (To the millionth, as amounts are counted: 0.5/1 with an ante of 0.125 is typed as it is, 1.1K is 1100.)
  return exact(Number(m[1]) * (m[2] ? (/k/i.test(m[2]) ? 1e3 : 1e6) : 1));
};

/** "2M/4M(4M)" → { sb, bb, ante, anteKind: 'bb' }; "100(25)/200(25)" → anteKind 'all'; "100/200" → 'none'.
 * Throws a readable error for anything else. */
export function parseBlinds(text) {
  const t = String(text || '').replace(/\s+/g, '');
  if (t.endsWith('(?)')) throw new Error('Say the ante: 100/200(200) for a BB ante, 100(25)/200(25) from everyone, 100/200 for none.');
  const bad = () => new Error('Blinds: write them as 100/200(200) (BB ante), 100(25)/200(25) (everyone antes) or 100/200.');
  const m = t.match(/^([\d.,kKmM]+)(?:\(([\d.,kKmM]+)\))?\/([\d.,kKmM]+)(?:\(([\d.,kKmM]+)\))?$/);
  if (!m) throw bad();
  const sb = chipsOf(m[1]);
  const bb = chipsOf(m[3]);
  if (!(sb >= 0) || !(bb > 0)) throw bad();
  if (m[2] != null) {
    const a = chipsOf(m[2]);
    const b = m[4] != null ? chipsOf(m[4]) : a;
    if (!(a > 0) || a !== b) throw bad();
    return { sb, bb, ante: a, anteKind: 'all' };
  }
  if (m[4] != null) {
    const a = chipsOf(m[4]);
    if (!(a >= 0)) throw bad();
    return { sb, bb, ante: a, anteKind: a > 0 ? 'bb' : 'none' };
  }
  return { sb, bb, ante: 0, anteKind: 'none' };
}

/** The stage buttons: [{ label, left }] for the money bubble (paid + 1), the final-table bubble (the table + 1) and
 * the final table (the table's size), those the field still has ahead or at. */
export function stages(form) {
  const paid = placesPaid(form);
  const n = form.players;
  const entries = Math.round(num(form.entries)) || Infinity;
  const out = [];
  if (paid > 0 && paid + 1 <= entries && paid + 1 > n + 1) out.push({ label: `Bubble ${paid + 1}`, left: paid + 1 });
  if (n + 1 <= entries) out.push({ label: `FT bubble ${n + 1}`, left: n + 1 });
  out.push({ label: `Final table ${n}`, left: n });
  return out;
}

/** The prize of place `left`: what every player left is sure of (0 before the money). */
export function prizeAt(form, left = Math.round(num(form.left))) {
  const p = form.payouts || [];
  return left >= 1 && left <= p.length ? Number(p[left - 1]) || 0 : 0;
}

/** The next pay jump: { from, to, gain } (the next player out moves everyone up one place), or null. */
export function nextJump(form) {
  const left = Math.round(num(form.left));
  if (!(left >= 2)) return null;
  const a = prizeAt(form, left);
  const b = prizeAt(form, left - 1);
  return b > a ? { from: left, to: left - 1, gain: b - a } : null;
}

/** A ladder as bands of equal prizes, first place first: [{ from, to, prize }]. */
export function payoutBands(payouts) {
  const out = [];
  for (let i = 0; i < payouts.length;) {
    let j = i;
    while (j + 1 < payouts.length && payouts[j + 1] === payouts[i]) j += 1;
    out.push({ from: i + 1, to: j + 1, prize: Number(payouts[i]) });
    i = j + 1;
  }
  return out;
}

/** Players left on a log scale between the table (0) and the entries (1000), and back. */
export function leftToSlider(left, n, entries) {
  const lo = Math.log(Math.max(2, n));
  const hi = Math.log(Math.max(n + 1, entries));
  return Math.round(((Math.log(Math.max(n, Math.min(entries, left))) - lo) / (hi - lo)) * 1000);
}
export function sliderToLeft(v, n, entries) {
  const lo = Math.log(Math.max(2, n));
  const hi = Math.log(Math.max(n + 1, entries));
  return Math.max(n, Math.min(entries, Math.round(Math.exp(lo + (hi - lo) * (Number(v) / 1000)))));
}
