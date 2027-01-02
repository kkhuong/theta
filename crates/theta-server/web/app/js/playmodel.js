// theta app: Play vs theta's model, no DOM: blinds in the compact form, the new-match form (levels, import,
// requests), amounts in bb or chips, bet sizes in theta's notation (bNN, rNN), the bet panel's chips and its
// size state, the seat map of a table of any size (desktop oval and phone felt) and the tags under the seats.
// play.js draws it; tests/play_model.mjs drives it in node (tests/play_model.rs).
import { Problem } from './problem.js';
import { amountIn, blindsFit, blindsOf, payerOf, readAmount, readBlinds } from './typed.js';

// ---------- numbers and amounts ----------

const nf = new Map();
function grouped(x, d) {
  const key = d;
  if (!nf.has(key)) nf.set(key, new Intl.NumberFormat('en-US', { minimumFractionDigits: 0, maximumFractionDigits: d }));
  return nf.get(key).format(x);
}

/** A number with at most `d` decimals and no trailing zeros ("2.25", "38", "1,500"). */
export function num(x, d = 2) {
  if (x == null || !Number.isFinite(Number(x))) return '–';
  const v = Math.abs(x) < 5e-7 ? 0 : Number(x);
  return grouped(v, d);
}

/** An amount in big blinds or chips, unit written with no space: "7.3bb", "1,460". */
export function amount(bbValue, unit = 'bb', bigBlind = 200, d = 2) {
  if (bbValue == null || !Number.isFinite(bbValue)) return '–';
  return unit === 'chips' ? num(Math.round(bbValue * bigBlind), 0) : `${num(bbValue, d)}bb`;
}

/** A signed amount: "+1.0bb", "−52.0bb", "+200". */
export function signedAmount(bbValue, unit = 'bb', bigBlind = 200, d = 1) {
  if (bbValue == null || !Number.isFinite(bbValue)) return '–';
  const v = unit === 'chips' ? Math.round(bbValue * bigBlind) : bbValue;
  const s = unit === 'chips' ? num(Math.abs(v), 0) : `${Math.abs(v).toFixed(d)}bb`;
  return `${v > 1e-9 ? '+' : v < -1e-9 ? '−' : ''}${s}`;
}

/** A session total, whose hands had different big blinds: the server's sum in the unit shown. */
export function sessionAmount(bbValue, chips, unit = 'bb', d = 1, sign = true) {
  if (unit === 'chips') return sign ? signedAmount(chips, 'chips', 1) : amount(chips, 'chips', 1);
  return sign ? signedAmount(bbValue, 'bb', 1, d) : amount(bbValue, 'bb', 1, d);
}

/** Milliseconds as m:ss. */
export function clock(ms) {
  const s = Math.max(0, Math.ceil((ms || 0) / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

// ---------- blinds ----------

/** Blinds in the one compact form (the owner 2026-12-18): 100/200(200) BB ante, 100(25)/200(25) everyone, 100/200 none. */
export function blindsText({ sb, bb, ante = 0, ante_type: type = 'none' }) {
  return blindsOf({ sb, bb, ante: ante || 0, payer: payerOf(type) }, (x) => num(x, 0));
}

/** A level of a match. Matches are played in whole chips (0.5/1 would become 1/1), with both blinds: anything else is refused. */
function levelOf(sb, bb, ante, anteType) {
  blindsFit(sb, bb);
  if (![sb, bb, ante].every(Number.isInteger)) throw new Problem('A match is played in whole chips.', { fix: 'Write the blinds and the ante without decimals, like 100/200(200).' });
  if (!(sb > 0)) throw new Problem('The small blind has to be above 0.');
  if (ante < 0) throw new Problem('The ante has to be 0 or more.');
  return { sb, bb, ante, ante_type: anteType };
}

/** Blinds as typed (typed.js readBlinds) as a level of a match; throws a Problem for what is none. */
export function readLevel(text) {
  const { sb, bb, ante, payer } = readBlinds(text);
  return levelOf(sb, bb, ante, { all: 'regular', bb: 'bb', none: 'none' }[payer]);
}
/** The same, null for what is none. */
export function parseBlinds(text) {
  try { return readLevel(text); } catch { return null; }
}

/** What a custom ante does not say yet; null: said in full. */
function customAnte({ anteBb, anteType }) {
  if (String(anteBb ?? '').trim() === '') return 'Ante: enter its size, 0 for none';
  if (!(Number(anteBb) >= 0 && Number(anteBb) <= 1)) return 'Ante: 0 to 1bb';
  return Number(anteBb) > 0 && !anteType ? 'Ante: choose who posts it' : null;
}

/** A cash-style session's blinds (the big blind is 200 chips): the ante preset or the custom ante. */
export function sessionBlinds(ante, { anteBb = '', anteType = '' } = {}) {
  if (ante === 'none') return blindsText({ sb: 100, bb: 200 });
  if (ante === 'online') return blindsText({ sb: 100, bb: 200, ante: 25, ante_type: 'regular' });
  if (ante === 'live') return blindsText({ sb: 100, bb: 200, ante: 200, ante_type: 'bb' });
  if (customAnte({ anteBb, anteType })) return '100/200(?)';
  const a = Math.round(Number(anteBb) * 200);
  return blindsText({ sb: 100, bb: 200, ante: a, ante_type: anteType === 'bb_ante_first' ? 'bb' : anteType });
}

// ---------- the new-match form ----------

/** sb,bb,ante,ante_type */
const LEVEL_COLUMNS = 4;
/** Levels from CSV (sb,bb,ante[,ante_type] per line, the type with an ante above 0, a header skipped) or JSON (a list, or {levels, starting_stack, ...}). */
export function parseLevels(text) {
  const t = String(text || '').trim();
  const typeOf = (x, ante) => {
    const s = String(x ?? '').trim().toLowerCase();
    if (ante > 0 && (!s || s === 'none')) throw new Error(`an ante of ${ante} without its type (regular, bb, bb_ante_first)`);
    if (!s) return 'none';
    if (/^bb[-_]ante[-_]first$/.test(s)) return 'bb_ante_first';
    if (s.startsWith('bb')) return 'bb';
    if (s === 'none') return 'none';
    if (['regular', 'each', 'all'].includes(s)) return 'regular';
    throw new Error(`"${x}" is no ante type (none, regular, bb, bb_ante_first)${/^\d/.test(s) ? ': a comma stands between the columns, decimals have a point' : ''}`);
  };
  const level = (where, [sb, bb, ante, type]) => {
    const [small, big, each] = [amount(sb, where), amount(bb, where), size(ante, where)];
    const anteType = typeOf(type, each);
    try { return levelOf(small, big, each, each > 0 ? anteType : 'none'); } catch (e) { throw new Error(`${where}: ${e.message}`); }
  };
  const amount = (x, where) => { const { value, why } = readAmount(x); if (why !== undefined || value === null) throw new Error(`${where}: ${why ?? 'a blind is missing.'}`); return value; };
  const size = (x, where) => { if (String(x ?? '').trim() === '') throw new Error(`${where}: say the ante, 0 for none`); return amount(x, where); };
  if (t.startsWith('[') || t.startsWith('{')) {
    const v = JSON.parse(t);
    const list = Array.isArray(v) ? v : v.levels;
    if (!Array.isArray(list) || !list.length) throw new Error('no levels in the JSON');
    const levels = list.map((l, i) => {
      if (typeof l === 'string') { const p = parseBlinds(l); if (!p) throw new Error(`level ${i + 1}: "${l}"`); return p; }
      return level(`level ${i + 1}`, [l.sb, l.bb, l.ante, l.ante_type]);
    });
    const out = { levels };
    if (!Array.isArray(v)) {
      if (v.starting_stack) out.starting_stack = Number(v.starting_stack);
      if (v.level_minutes) out.level_minutes = Number(v.level_minutes);
      if (v.level_hands) out.level_hands = Number(v.level_hands);
    }
    return out;
  }
  const levels = [];
  for (const line of t.split(/\r?\n/)) {
    const s = line.trim();
    if (!s || s.startsWith('#')) continue;
    const compact = parseBlinds(s);
    if (compact) { levels.push(compact); continue; }
    // (Columns: with a space after each comma between them, a bare one stands between thousands.)
    const f = s.split(/[;\t]/.test(s) ? /[;\t]/ : /,\s/.test(s) ? /,\s+/ : ',').map((x) => x.trim());
    const isNumber = (/** @type {string} */ column) => /^[-−]?[$€£]?[\d.]/.test(column);
    if (!levels.length && !f.some(isNumber)) continue; // a header
    if (!isNumber(f[0])) throw new Error(`"${s}": blinds are numbers`);
    if (f.length < 2) readBlinds(s); // (Says what is not read in it.)
    if (f.length > LEVEL_COLUMNS) throw new Error(`"${s}": more than sb,bb,ante,ante_type. A comma stands between the columns, decimals have a point`);
    levels.push(level(`"${s}"`, f));
  }
  if (!levels.length) throw new Error('no level lines (sb,bb,ante,ante_type or 100/200(200))');
  return { levels };
}

/** Levels as CSV (the import format), for "Save as my structure" and copying. */
export function levelsCsv(levels) {
  return ['sb,bb,ante,ante_type', ...levels.map((l) => `${l.sb},${l.bb},${l.ante || 0},${l.ante ? l.ante_type : 'none'}`)].join('\n');
}

/** Paces of the blinds: up by time, up by hands, or the same for the whole match. */
export const PACES = [['time', 'Go up by time'], ['hands', 'Go up by hands'], ['same', 'Stay the same']];

/** The levels the match plays: every level, or the first one when the blinds stay the same. */
export function playedLevels(form) {
  return form.pace === 'same' ? form.levels.slice(0, 1) : form.levels;
}

/** The levels table's rows: level number, blinds, when it starts (a time, a hand, or "whole match"), the stack in bb. */
export function levelRows(form, { all = false, limit = 8 } = {}) {
  const levels = playedLevels(form);
  const every = Number(form.every) || 0;
  const rows = levels.map((l, i) => {
    const mins = Math.round(i * every);
    const at = form.pace === 'time' ? `${Math.floor(mins / 60)}:${String(mins % 60).padStart(2, '0')}`
      : form.pace === 'hands' ? `hand ${i * every + 1}` : 'whole match';
    return { n: i + 1, blinds: blindsText(l), at, depth: `${num(form.stack / l.bb, 1)}bb`, level: l };
  });
  return all ? rows : rows.slice(0, limit);
}

/** What is wrong with the match form, or null. */
export function matchProblem(form) {
  const stack = Number(form.stack);
  if (!(stack > 0) || !Number.isInteger(stack)) return 'Starting stack: whole chips';
  if (stack > 32767) return 'Starting stack: at most 32,767 chips';
  if (form.pace !== 'same' && !(Number(form.every) > 0)) return form.pace === 'hands' ? 'Hands per level: 1 or more' : 'Minutes per level: more than 0';
  if (form.pace === 'hands' && !Number.isInteger(Number(form.every))) return 'Hands per level: a whole number';
  if (!form.levels.length) return 'Add a level';
  for (const [i, l] of form.levels.entries()) if (!l || !(l.sb > 0 && l.bb >= l.sb)) return `Level ${i + 1}: blinds like 100/200(200)`;
  return null;
}

/** play_new's arguments for a match (a heads-up freezeout). */
export function matchArgs(form) {
  const t = { starting_stack: Number(form.stack), count_thinking: !!form.countThinking, levels: playedLevels(form).map((l) => ({ sb: l.sb, bb: l.bb, ante: l.ante || 0, ante_type: l.ante ? l.ante_type : 'none' })) };
  if (form.pace === 'hands') t.level_hands = Number(form.every);
  else if (form.pace === 'time') t.level_minutes = Number(form.every);
  else t.level_hands = 1000000; // one level: it never ends
  const args = { time_ms: form.timeMs, tournament: t };
  if (form.seed != null && form.seed !== '') args.seed = Number(form.seed);
  return args;
}

/** What is wrong with the session form, or null. */
export function sessionProblem(form) {
  const s = Number(form.stackBb);
  if (!(s >= 10 && s <= 200)) return 'Stack: 10 to 200bb';
  if (form.ante === 'custom' && customAnte(form)) return customAnte(form);
  return null;
}

/** play_new's arguments for a cash-style session (every hand starts with the stack). */
export function sessionArgs(form) {
  const args = { stack_bb: Number(form.stackBb), ante: form.ante, time_ms: form.timeMs };
  if (form.ante === 'custom') Object.assign(args, { ante_bb: Number(form.anteBb), ...(form.anteType ? { ante_type: form.anteType } : {}), ante_mode: form.anteMode || 'from_stack' });
  if (form.seed != null && form.seed !== '') args.seed = Number(form.seed);
  return args;
}

// ---------- bet sizes ----------

/** The pot (bb) a size is measured against, and the street's largest bet, from a hand view. */
function potParts(hd) {
  const pot = hd.pot_bb;
  const maxBet = Math.max(hd.bets_bb.you, hd.bets_bb.theta);
  return { pot, maxBet };
}

/**
 * A bet or raise-to (bb) in theta's notation, or '' preflop: bNN (the bet as % of the pot) when nobody has bet,
 * rNN (the raise as % of the pot after calling: Pio's convention) when facing a bet.
 */
export function sizeName(toBb, hd) {
  if (hd.street === 'preflop' || !(toBb > 0)) return '';
  const { pot, maxBet } = potParts(hd);
  if (maxBet <= 0) return `b${Math.round((toBb / pot) * 100)}`;
  const call = maxBet - hd.bets_bb.you;
  return `r${Math.round(((toBb - maxBet) / (pot + call)) * 100)}`;
}

/** The size chips of the bet panel: all-in first, then theta's presets largest first (four at most). */
export function betChips(hd) {
  const l = hd.legal;
  if (!l?.raise) return [];
  const all = l.presets.find((p) => p.label === 'All-in');
  const rest = l.presets.filter((p) => p.label !== 'All-in').sort((a, b) => b.to - a.to).slice(0, 4);
  const out = [];
  if (all) out.push({ kind: 'allin', to: all.to, to_bb: all.to_bb, name: 'All-in' });
  for (const p of rest) out.push({ kind: 'raise', to: p.to, to_bb: p.to_bb, name: sizeName(p.to_bb, hd) });
  return out;
}

/** The size state of the bet panel: clamped, valid, its label and the action it sends. Sizes in chips. */
export function sizeState(hd, toChips) {
  const r = hd.legal.raise;
  const big = hd.big_blind || 200;
  const ok = Number.isFinite(toChips) && toChips >= r.min && toChips <= r.max;
  const allin = ok && toChips >= r.max;
  const word = allin ? 'All-in' : r.is_bet ? 'Bet' : 'Raise to';
  const bbv = toChips / big;
  const name = ok && !allin ? sizeName(bbv, hd) : '';
  return { ok, allin, word, to: toChips, to_bb: bbv, name };
}

/** The bet button's label: "Bet 1bb · b33", "Raise to 6bb", "All-in 38bb"; "Bet" while the size is not valid. */
export function submitLabel(st, unit, big) {
  if (!st.ok) return st.word === 'Raise to' ? 'Raise' : 'Bet';
  const a = amount(st.to_bb, unit, big);
  if (st.allin) return `All-in ${a}`;
  return `${st.word} ${a}${st.name && st.word === 'Bet' ? ` (${st.name})` : ''}`;
}

/** A size typed in the field (bb or chips, separators allowed) as chips, or NaN. */
export function parseSize(text, unit, big) {
  const v = amountIn(String(text).replace(/\s*bb\s*$/i, ''));
  if (v == null || Number.isNaN(v)) return NaN;
  return Math.round(unit === 'chips' ? v : v * big);
}

/** One step of the − / + buttons: half a big blind. */
export const stepChips = (big) => Math.max(1, Math.round(big / 2));

// ---------- the review ----------

const STREET_CARDS = [0, 3, 4, 5];
export const STREET_NAMES = ['Preflop', 'Flop', 'Turn', 'River'];

/** A review action's kind and size from its label ("Raise to 7.5bb", "All-in 100bb", "Call 2bb", "Bet 2.2bb"). */
export function kindOf(label) {
  const n = parseFloat((label.match(/[\d.]+/) || ['0'])[0]);
  if (label.startsWith('All-in')) return { kind: 'allin', size: n, label };
  if (label.startsWith('Bet')) return { kind: 'bet', size: n, label };
  if (label.startsWith('Raise')) return { kind: 'raise', size: n, label };
  if (label.startsWith('Call')) return { kind: 'call', size: n, label };
  if (label.startsWith('Check')) return { kind: 'check', label };
  return { kind: 'fold', label };
}

/** The table move the human made, null where theta's nearest size stands for it. */
export const chosenMove = (d) => (d.mapped ? null : d.moves?.[d.chosen] ?? null);

/**
 * A review label in our notation: postflop bets bNN (amount), raises rNN (amount), preflop "Raise 2.3bb". `move`: the
 * table's move, whose chips are exact (the label's bb have one decimal). NN of a raise: % of the pot after calling, over
 * the bet it raises: the human's own chips on the street plus the chips to call.
 */
export function reviewLabel(label, d, unit = 'bb', big = 200, move = null) {
  const k = kindOf(label);
  if (move?.type === 'raise_to' && move.to > 0) k.size = move.to / big;
  const amt = (x) => amount(x, unit, big);
  if ((k.kind === 'bet' || k.kind === 'raise') && d.street > 0) {
    if (!(d.to_call_bb > 0)) return `b${Math.round((k.size / d.pot_bb) * 100)} (${amt(k.size)})`;
    return `r${Math.round(((k.size - (d.street_bet_bb || 0) - d.to_call_bb) / (d.pot_bb + d.to_call_bb)) * 100)} (${amt(k.size)})`;
  }
  if (k.kind === 'raise') return `Raise ${amt(k.size)}`;
  if (k.kind === 'bet') return `Bet ${amt(k.size)}`;
  if (k.kind === 'allin') return `All-in ${amt(k.size)}`;
  if (k.kind === 'call') return `Call ${amt(k.size)}`;
  return label;
}

/** A decision the review could not grade: its solve had not settled (theta-settled-root). */
export const isUnsettled = (d) => d.settled === false || String(d.verdict).toLowerCase() === 'unsettled';

/** A verdict's label and colour. */
export function verdictOf(d) {
  if (isUnsettled(d)) return { text: 'Unsettled', color: '#595959', cls: 'unsettled' };
  const v = String(d.verdict).toLowerCase();
  if (v === 'best') return { text: 'Best', color: '#2C7A4B', cls: 'best' };
  if (v === 'in mix') return { text: 'In mix', color: '#2C7A4B', cls: 'mix' };
  if (v === 'small mistake') return { text: 'Small mistake', color: '#8A6D1F', cls: 'small' };
  if (v === 'mistake') return { text: 'Mistake', color: '#B4441F', cls: 'mistake' };
  return { text: d.verdict, color: '#595959', cls: 'other' };
}

/** The board cards a decision saw. */
export const boardAt = (board, street) => (board || []).slice(0, STREET_CARDS[street] || 0);

/** The line in the second person ("You check", not "You checks"), amounts in the unit. */
export function lineText(line, unit = 'bb', big = 200) {
  let s = String(line || '').replace(/\bYou (raises|calls|checks|bets|folds|limps|shoves)\b/g, (_, v) => `You ${v.replace(/s$/, '')}`);
  if (unit === 'chips') s = s.replace(/(\d+(?:\.\d+)?)bb/g, (_, x) => num(Math.round(Number(x) * big), 0));
  return s;
}

// ---------- the table ----------

/** What a seat did last this street, as the tag under it: "Posts 1bb", "Checks", "Raises 2.25bb", "Folds". */
export function seatTag(log, who, street, unit = 'bb', big = 200) {
  const mine = (log || []).filter((a) => a.who === who && a.street === street && a.kind !== 'ante');
  const a = mine[mine.length - 1];
  if (!a) return '';
  const amt = (x) => amount(x, unit, big);
  switch (a.kind) {
    case 'small_blind': case 'big_blind': return `Posts ${amt(a.amount_bb)}`;
    case 'check': return 'Checks';
    case 'call': return a.allin ? `All-in ${amt(a.to_bb)}` : `Calls ${amt(a.amount_bb)}`;
    case 'bet': return a.allin ? `All-in ${amt(a.to_bb)}` : `Bets ${amt(a.to_bb)}`;
    case 'raise': return a.allin ? `All-in ${amt(a.to_bb)}` : `Raises ${amt(a.to_bb)}`;
    case 'fold': return 'Folds';
    default: return '';
  }
}

/**
 * Seat centres (% of the table area) for a table of n seats, you at index 0 bottom centre, the others clockwise.
 * Desktop and tablet: an ellipse (heads-up 180° apart, 6-max 60°, 9-max 40°). Phone: a tall felt with seats in a
 * left and a right column and one or two on top. Bets sit toward the centre; the pot pill above the board.
 */
export const TABLE = { cx: 50, cy: 51, rx: 44, ry: 36, pcx: 50, pcy: 50 };
export function seatMap(n) {
  const desk = [];
  for (let i = 0; i < n; i++) {
    const a = ((90 + (360 / n) * i) * Math.PI) / 180;
    desk.push([TABLE.cx + TABLE.rx * Math.cos(a), TABLE.cy + TABLE.ry * Math.sin(a)]);
  }
  return desk.map((d, i) => ({ desk: d, phone: phoneSeats(n)[i] }));
}

function phoneSeats(n) {
  if (n === 1) return [[50, 89]];
  if (n === 2) return [[50, 88], [50, 13]];
  const k = n - 1;
  const top = k % 2 === 1 ? 1 : k >= 4 ? 2 : 0;
  const side = (k - top) / 2;
  const ys = (m) => (m === 1 ? [53] : Array.from({ length: m }, (_, i) => 75 - (44 * i) / (m - 1)));
  const xs = (m) => Array.from({ length: m }, (_, i) => (m >= 3 && i > 0 && i < m - 1 ? 14 : 16));
  const out = [[50, 89]];
  const ly = ys(side); const lx = xs(side);
  for (let i = 0; i < side; i++) out.push([lx[i], ly[i]]);
  if (top === 1) out.push([50, 12]);
  if (top === 2) out.push([35, 12], [65, 12]);
  for (let i = side - 1; i >= 0; i--) out.push([100 - lx[i], ly[i]]);
  return out;
}

/** A point a share t of the way from p toward the centre c. */
export const toward = (p, c, t) => [p[0] + (c[0] - p[0]) * t, p[1] + (c[1] - p[1]) * t];

/** The tank ring's share (0..1) after `ms` of theta's thinking budget. */
export const tankShare = (ms, budget) => Math.max(0, Math.min(1, (ms || 0) / Math.max(1, budget || 10000)));
