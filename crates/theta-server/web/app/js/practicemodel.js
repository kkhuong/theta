// theta app: Practice's model (no DOM): the words and numbers practice.js draws from the practice_round,
// practice_grade and practice_score operations (theta-study practice.rs). Tested in node by
// tests/practice_model.mjs.
//
// After GTOpen 1.60.0's Practice tab (github.com/MatthewPDingle/GTOpen, Apache-2.0, 52f432edd); Theta's own design
// (the Practice board of the redesign canvas).

/** The leak groupings, as practice_round's `by`: [id, label, tooltip]. */
export const GROUPS = [
  ['spot', 'Spot', 'Street and decision'],
  ['class', 'Class', 'Your hand class at the decision'],
  ['position', 'Position', 'Your seat against the other player\'s'],
  ['street', 'Street', 'Preflop, flop, turn, river'],
];

const SUITS = { s: ['♠', 'spade'], h: ['♥', 'heart'], d: ['♦', 'diamond'], c: ['♣', 'club'] };

/** "As4s" -> [{ rank: 'A', suit: '♠', name: 'spade' }, ...] (T shown as T). */
export function cardFaces(text) {
  const out = [];
  const t = String(text || '');
  for (let i = 0; i + 1 < t.length; i += 2) {
    const s = SUITS[t[i + 1].toLowerCase()];
    if (s) out.push({ rank: t[i].toUpperCase(), suit: s[0], name: s[1] });
  }
  return out;
}

/** "As4s" -> "A♠4♠". */
export const cardsText = (text) => cardFaces(text).map((c) => c.rank + c.suit).join('');

/** Big blinds as the app writes them: "1.9bb", "36.8bb", "−0.99bb" with sign when asked. */
export function bb(x, { sign = false } = {}) {
  if (x == null || !Number.isFinite(x)) return '–';
  const a = Math.abs(x);
  const t = a < 10 ? (Math.round(a * 100) / 100).toFixed(2) : (Math.round(a * 10) / 10).toFixed(1);
  const n = t.replace(/\.?0+$/, '');
  const s = x < 0 && n !== '0' ? '−' : sign && x > 0 && n !== '0' ? '+' : '';
  return `${s}${n}bb`;
}

/** A share as "72.4%". */
export const pct = (x, digits = 1) => (x == null || !Number.isFinite(x) ? '–' : `${(x * 100).toFixed(digits)}%`);

/** A frequency in the owner's words: "72.4% of the time". */
export const often = (f) => `${pct(f)} of the time`;

/** The leak list: label, misses "m/d", EV lost, bar width (share of the worst), tooltip. */
export function leakRows(leaks) {
  const list = leaks || [];
  const top = Math.max(1e-9, ...list.map((l) => l.loss_bb || 0));
  return list.map((l) => ({
    key: l.key,
    label: String(l.key || '').split(' · ').join(', '),
    misses: `${l.misses}/${l.decisions}`,
    lost: bb(l.loss_bb),
    bar: Math.max(0, Math.min(100, ((l.loss_bb || 0) / top) * 100)),
    tip: `${String(l.key || '').split(' · ').join(', ')}: ${l.misses} misses in ${l.decisions} decisions, ${bb(l.loss_bb)} lost (${bb(l.loss_per_decision)} a decision)`,
  }));
}

/** The short name of a leak for the Drill button: "Flop · facing a c-bet" -> "facing a c-bet". */
export const leakShort = (key) => String(key || '').split(' · ').slice(-1)[0];

/** practice_round's arguments from the page's settings. */
export function roundArgs({ review, by = 'spot', leak = null, hands = 12, mixRight = true, closeOnly = false, closeBb = '', seed = 1, only = null }) {
  const a = { review, by, hands: Math.max(1, Math.min(200, Math.round(Number(hands) || 12))), mix_right: !!mixRight, close_only: !!closeOnly, seed: Math.max(0, Math.floor(seed)) };
  if (closeOnly && String(closeBb ?? '').trim() !== '' && Number(closeBb) > 0) a.close_bb = Number(closeBb);
  if (leak) a.leak = leak;
  if (only && only.length) a.only = only;
  return a;
}

const STREETS = ['PREFLOP', 'FLOP', 'TURN', 'RIVER'];

/**
 * The strip above the table, as the Sims strip: the spot card, then each street (its cards and pot) with the
 * actions on it, then the seat to act. Preflop folds before the action are left out.
 */
export function strip(item) {
  if (!item) return [];
  const board = cardFaces(item.board);
  const cards = [[], board.slice(0, 3), board.slice(3, 4), board.slice(4, 5)];
  const out = [];
  const byStreet = [[], [], [], []];
  for (const l of item.line || []) {
    const st = Math.max(0, Math.min(3, Number(l.street) || 0));
    if (st === 0 && l.text === 'fold') continue;
    byStreet[st].push({ seat: l.seat, text: st === 0 ? l.text : String(l.text).replace(/^Check$/, 'check').replace(/^Call /, 'call ') });
  }
  const last = item.street === 'preflop' ? 0 : item.street === 'flop' ? 1 : item.street === 'turn' ? 2 : 3;
  for (let st = 0; st <= last; st++) {
    out.push({ head: STREETS[st], cards: cards[st], lines: byStreet[st] });
  }
  out.push({ head: item.seat, now: true, lines: [{ seat: '', text: facing(item) }] });
  return out;
}

/** What the seat to act faces: "facing b33", "to act". */
export function facing(item) {
  const last = (item.line || []).filter((l) => (l.street || 0) === streetNo(item.street) && l.seat !== item.seat).slice(-1)[0];
  if (item.to_call_bb > 0 && last) return `facing ${String(last.text).split(' (')[0]}`;
  return 'to act';
}

function streetNo(s) {
  return s === 'preflop' ? 0 : s === 'flop' ? 1 : s === 'turn' ? 2 : 3;
}

/** The spot card's lines: "BB vs BTN · 9-max", "Dec 14 · your hand". */
export function spotCard(item) {
  if (!item) return null;
  const date = String(item.date || '').slice(0, 10);
  return {
    title: item.villain ? `${item.seat} vs ${item.villain}` : item.seat,
    sub: `${item.players || 2}-max, ${item.answer?.units === 'prizes' ? 'ICM' : 'chip EV'}`,
    date: date ? `${date}, your hand` : 'your hand',
  };
}

/** The table's facts beside the cards: Pot, To call, Behind, Ante (always said, with how it is paid). */
export function tableFacts(item) {
  if (!item) return [];
  const out = [];
  if (item.pot_bb != null) out.push({ t: 'Pot', v: bb(item.pot_bb), tip: 'In the middle now, every bet included' });
  if (item.to_call_bb > 0) out.push({ t: 'To call', v: bb(item.to_call_bb), tip: 'What there is to call' });
  if (item.behind_bb != null) out.push({ t: 'Behind', v: bb(item.behind_bb), tip: 'Your stack' });
  out.push(anteFact(item));
  return out;
}

/** The ante, always: "none", "0.125bb each", "BB 1bb". */
export function anteFact(item) {
  if (item.ante == null) return { t: 'Ante', v: 'not given', tip: 'This spot does not say its ante' };
  const a = Number(item.ante);
  const big = Number(item.big_blind) || 1;
  if (!a) return { t: 'Ante', v: 'none', tip: 'No ante in this hand' };
  // Exact to 1/1000 bb (0.125bb each, not 0.13).
  const x = (Math.round((a / big) * 1000) / 1000).toFixed(3).replace(/\.?0+$/, '');
  if (String(item.ante_type).startsWith('bb_')) return { t: 'Ante', v: `BB ${x}bb`, tip: 'The big blind posts the ante for the table, as the hand history has it' };
  if (item.ante_type !== 'regular') return { t: 'Ante', v: `${x}bb`, tip: 'The hand does not say who posted it' };
  return { t: 'Ante', v: `${x}bb each`, tip: 'The ante each player put in from the stack, as the hand history has it' };
}

/** The buttons: each choice, most aggressive first (practice_round orders them), with its key (1-9). */
export function choiceButtons(item) {
  return (item?.choices || []).map((c, i) => ({ name: c.name, kind: c.kind, key: String(i + 1), index: i }));
}

/** Theta's answer as table rows: name, frequency in words, EV, cost; the best and the pick marked. */
export function answerRows(g) {
  return (g?.mix || []).map((m) => ({
    name: m.name,
    kind: m.kind,
    frequency: m.frequency ?? 0,
    often: often(m.frequency ?? 0),
    ev: bb(m.ev_bb, { sign: true }),
    cost: m.best ? '–' : bb(m.cost_bb),
    best: !!m.best,
    picked: !!m.picked,
  }));
}

/** The verdict chip and its line: "Miss · −0.99bb" / "As Theta", "Theta raises ... calls ...". */
export function verdict(g) {
  if (!g) return null;
  const cost = g.loss_bb;
  const line = `Theta: ${(g.theta_does || []).join(', ')}`;
  const table = g.table ? `${g.table.action}${g.table.loss_bb > 0 ? ` −${bb(g.table.loss_bb)}` : ''}` : '';
  if (g.as_theta) return { ok: true, text: 'As Theta', line, table };
  return { ok: false, text: cost != null ? `Miss −${bb(cost)}` : 'Miss', line, table };
}

/** The hand's values: EV with Theta's mix, EQ, EQR (a call faced), pot odds. */
export function valueRows(g) {
  if (!g) return [];
  const rows = [{ t: 'EV', v: bb(g.ev_bb, { sign: true }), tip: 'The hand\'s EV here with Theta\'s mix, in bb, against folding now' }];
  if (g.equity != null) rows.push({ t: 'EQ', v: pct(g.equity), tip: 'Equity against the other player\'s range here' });
  if (g.eqr != null) rows.push({ t: 'EQR', v: pct(g.eqr, 0), tip: 'Equity realization of a call: the share of EQ the call wins, (EV of the call − EV of the fold + the call) ÷ ((pot + call) × EQ)' });
  if (g.pot_odds != null) rows.push({ t: 'Pot odds', v: pct(g.pot_odds), tip: 'The call ÷ (the pot + the call)' });
  return rows;
}

/** The round's side panel: big number, dots (one per hand), rows. */
export function scorePanel(score, total, results) {
  const done = score?.done ?? 0;
  const dots = [];
  for (let i = 0; i < total; i++) {
    const r = results[i];
    dots.push({ state: r == null ? (i === done ? 'now' : 'todo') : r ? 'ok' : 'miss', tip: `Hand ${i + 1}: ${r == null ? 'to come' : r ? 'as Theta' : 'miss'}` });
  }
  return {
    right: score?.as_theta ?? 0,
    done,
    dots,
    rows: [
      { t: 'EV lost', v: bb(score?.loss_bb ?? 0), tip: 'EV given up this round, in bb' },
      { t: 'At the table', v: bb(score?.table_loss_bb ?? 0), tip: 'What the same decisions cost when you played them' },
    ],
    misses: (score?.miss_ids || []).length,
  };
}

/** A finished round for Lately (kept in this browser; no cards, no hand ids). */
export function latelyEntry(name, score, when = new Date()) {
  const d = when.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
  return { d, t: name, s: `${score.as_theta}/${score.done}`, tip: `${score.as_theta} of ${score.done} as Theta, ${bb(score.loss_bb)} lost` };
}

/** Lately: the newest first, at most `keep`. */
export const addLately = (list, entry, keep = 20) => [entry, ...(list || [])].slice(0, keep);
