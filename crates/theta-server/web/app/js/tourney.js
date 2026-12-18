// theta app: the quick tournament form's model (ROADMAP "GTO Wizard-style ICM setup", items 1-2):
// payouts, entries, players left, the field (average or its stacks), the table's stacks in our
// position names, blinds and antes, and the nash request it stands for. No DOM and no imports, so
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
//
// Units: chips everywhere (blinds, ante, payouts in the prize pool's currency); the table's and the
// field's stacks in chips or in big blinds (form.unit), sent as chips.

/** Seat names counted back from the BB: n-handed = the last n of U9 U8 U7 LJ HJ CO BTN SB BB
 * (heads-up: SB, BB). Ten or more players add U10, U11 ... before U9. */
const OUR_SEATS = ['U9', 'U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
export const seatLabels = (n) => {
  if (n <= 2) return ['SB', 'BB'].slice(2 - n);
  const extra = Array.from({ length: Math.max(0, n - 9) }, (_, i) => `U${n - i}`);
  return [...extra, ...OUR_SEATS.slice(Math.max(0, 9 - n))];
};

/** Kevin's default share of the field paid, and WSOP's. */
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
    unit: 'chips', players: 8, stacks: [50000, 38000, 62000, 21000, 45000, 30000, 74000, 26000],
    sb: 1000, bb: 2000, anteKind: 'bb', ante: 2000, bbOrder: 'blind_first',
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

/** The table's stacks in chips. */
export function tableChips(form) {
  const bb = num(form.bb);
  return form.stacks.slice(0, form.players).map((s) => (form.unit === 'bb' ? Math.round(num(s) * bb) : num(s)));
}

/** The field's listed stacks in chips (fieldMode 'list'). */
export function fieldChips(form) {
  const bb = num(form.bb);
  return parseStacks(form.fieldText, 'Stacks of the field').map((s) => (form.unit === 'bb' ? Math.round(s * bb) : s));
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
  if (!(n >= 2 && n <= MAX_SEATS)) throw new Error(`The table has 2 to ${MAX_SEATS} players.`);
  const bb = num(form.bb);
  const sb = num(form.sb);
  if (!(bb > 0)) throw new Error('Enter the big blind (chips).');
  if (!(sb >= 0)) throw new Error('Enter the small blind (chips).');
  const stacks = tableChips(form);
  if (stacks.length !== n) throw new Error('Every seat needs a stack.');
  stacks.forEach((s, i) => { if (!(s > 0)) throw new Error(`${labels[i]}: enter a stack above 0.`); });
  const args = { stacks, big_blind: bb, small_blind: sb };
  const ante = num(form.ante);
  if (form.anteKind !== 'none' && ante > 0) {
    args.ante = ante;
    args.ante_type = form.anteKind === 'bb' ? (form.bbOrder === 'ante_first' ? 'bb_ante_first' : 'bb_blind_first') : 'regular';
  }
  const left = Math.round(num(form.left));
  if (!(left >= n)) throw new Error(`Players left (${Number.isFinite(left) ? left : '?'}) cannot be fewer than the ${n} at this table.`);
  const entries = Math.round(num(form.entries));
  if (entries > 0 && left > entries) throw new Error(`Players left (${left}) cannot be more than the entries (${entries}).`);
  const payouts = (form.payouts || []).map(Number);
  if (!payouts.length || payouts.some((p) => !(p >= 0))) throw new Error('Payouts: paste the lobby\'s ladder or make a standard one.');
  if (left === n) {
    args.equity = { model: 'icm', payouts: payouts.slice(0, left) };
    return args;
  }
  let other;
  if (form.fieldMode === 'list') {
    other = fieldChips(form);
    if (other.length !== left - n) throw new Error(`The field's list has ${other.length} stacks; players left (${left}) minus the table (${n}) is ${left - n}.`);
  } else {
    const avg = num(form.avg) * (form.unit === 'bb' ? bb : 1);
    if (!(avg > 0)) throw new Error('Enter the average stack of the field, or paste its stacks.');
    const gen = await generate({ stacks, big_blind: bb, players: left, average: avg });
    other = gen.other_stacks.map((x) => Math.round(x));
  }
  args.equity = { model: 'mtt_icm', payouts: payouts.slice(0, left), other_stacks: other };
  return args;
}

/** A quick form from plain nash arguments ({stacks, big_blind, small_blind, ante, ante_type, equity}). */
function fromNash(a, f) {
  const n = a.stacks.length;
  if (n < 2 || n > MAX_SEATS) throw new Error(`The spot has ${n} players; the quick form takes 2 to ${MAX_SEATS}.`);
  f.players = n;
  f.unit = 'chips';
  f.stacks = a.stacks.map(Number);
  f.bb = Number(a.big_blind);
  f.sb = Number(a.small_blind ?? a.big_blind / 2);
  f.ante = Number(a.ante || 0);
  f.anteKind = !(a.ante > 0) ? 'none' : a.ante_type === 'bb_blind_first' || a.ante_type === 'bb_ante_first' ? 'bb' : 'all';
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
  const all = [...f.stacks, ...others];
  f.avg = Math.round(all.reduce((x, y) => x + y, 0) / all.length);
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
  f.sb = Number(s.small_blind);
  f.bb = Number(s.big_blind);
  f.ante = Number(s.ante || 0);
  f.anteKind = !(f.ante > 0) ? 'none' : s.ante_kind === 'per_player' ? 'all' : 'bb';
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
