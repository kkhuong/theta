// theta app: hand classes, combos and range texts.
//
// Class index (the server's): ranks 2 = 0 .. A = 12; a pair at 14*r, a suited hand at 13*hi+lo,
// an offsuit one at 13*lo+hi (22 is 0, AA 168). On the 13x13 grid (row i, column j, A first),
// the class is 13*(12-i) + (12-j) for every cell: pairs on the diagonal, suited above it.

export const RANKS = '23456789TJQKA';
export const SUITS = 'shdc';

export const CLASS_NAMES = Array.from({ length: 169 }, (_, k) => {
  const a = Math.floor(k / 13);
  const b = k % 13;
  if (a === b) return RANKS[a] + RANKS[a];
  return a > b ? `${RANKS[a]}${RANKS[b]}s` : `${RANKS[b]}${RANKS[a]}o`;
});
export const CLASS_INDEX = new Map(CLASS_NAMES.map((n, k) => [n, k]));

export const cellClass = (i, j) => 13 * (12 - i) + (12 - j);
export function cellOf(k) {
  const a = Math.floor(k / 13);
  const b = k % 13;
  return { i: 12 - a, j: 12 - b };
}
export const combosIn = (k) => {
  const a = Math.floor(k / 13);
  const b = k % 13;
  return a === b ? 6 : a > b ? 4 : 12;
};
export const kindOf = (k) => {
  const a = Math.floor(k / 13);
  const b = k % 13;
  return a === b ? 'pair' : a > b ? 'suited' : 'offsuit';
};

/** The combos of a class, as "AsKs" (higher rank first; pairs and offsuit in suit order s, h, d, c). */
export function combosOf(k) {
  const a = Math.floor(k / 13);
  const b = k % 13;
  const out = [];
  if (a === b) {
    for (let x = 0; x < 4; x++) for (let y = x + 1; y < 4; y++) out.push(RANKS[a] + SUITS[x] + RANKS[a] + SUITS[y]);
  } else if (a > b) {
    for (const s of SUITS) out.push(RANKS[a] + s + RANKS[b] + s);
  } else {
    for (const s1 of SUITS) for (const s2 of SUITS) if (s1 !== s2) out.push(RANKS[b] + s1 + RANKS[a] + s2);
  }
  return out;
}

/** "AhKh" in any order -> the canonical name combosOf uses ("AhKh"; "Kh Ah" -> "AhKh"; pairs by suit order). */
export function canonCombo(hand) {
  const c = String(hand).replace(/\s+/g, '');
  let x = c.slice(0, 2);
  let y = c.slice(2, 4);
  const rx = RANKS.indexOf(x[0].toUpperCase());
  const ry = RANKS.indexOf(y[0].toUpperCase());
  x = x[0].toUpperCase() + x[1].toLowerCase();
  y = y[0].toUpperCase() + y[1].toLowerCase();
  if (ry > rx || (rx === ry && SUITS.indexOf(y[1]) < SUITS.indexOf(x[1]))) [x, y] = [y, x];
  return x + y;
}

/** The class index of a combo. */
export function classOfCombo(hand) {
  const c = canonCombo(hand);
  const a = RANKS.indexOf(c[0]);
  const b = RANKS.indexOf(c[2]);
  if (a === b) return 14 * a;
  return c[1] === c[3] ? 13 * a + b : 13 * b + a;
}

const w3 = (w) => (w >= 0.9995 ? '' : `:${Number(w.toFixed(3))}`);

/**
 * A range (169 weights 0..1, or {name: weight}) as text.
 * pio:  "AA,KK,AKs:0.5"      (Pio, and HRC's parser reads it too)
 * gtow: "AA:1,KK:1,AKs:0.5"  (GTO Wizard's paste box: every class with its weight)
 */
export function rangeText(weights, format = 'pio') {
  const parts = [];
  // Order players read: pairs high to low, then suited, then offsuit, each by high card.
  for (const k of displayOrder()) {
    const w = weights[k] || 0;
    if (w < 0.0005) continue;
    parts.push(format === 'gtow' ? `${CLASS_NAMES[k]}:${Number(w.toFixed(3))}` : CLASS_NAMES[k] + w3(w));
  }
  return parts.join(',');
}

let order = null;
function displayOrder() {
  if (order) return order;
  order = [];
  for (let r = 12; r >= 0; r--) order.push(14 * r);
  for (let a = 12; a >= 1; a--) for (let b = a - 1; b >= 0; b--) order.push(13 * a + b);
  for (let a = 12; a >= 1; a--) for (let b = a - 1; b >= 0; b--) order.push(13 * b + a);
  return order;
}

/** Share of all 1326 combos a range holds. */
export function rangeShare(weights) {
  let s = 0;
  for (let k = 0; k < 169; k++) s += (weights[k] || 0) * combosIn(k);
  return s / 1326;
}

/** Combos (weighted) of a range. */
export function rangeCombos(weights) {
  let s = 0;
  for (let k = 0; k < 169; k++) s += (weights[k] || 0) * combosIn(k);
  return s;
}

/** {className: w} -> Float64Array(169) */
export function fromNamed(map) {
  const out = new Float64Array(169);
  for (const [name, w] of Object.entries(map || {})) {
    const k = CLASS_INDEX.get(name);
    if (k != null) out[k] = typeof w === 'number' ? w : Number(w?.weight ?? w?.combos ?? 0);
  }
  return out;
}

// ---------- combos (1326, theta's order: card = rank*4 + suit with suits c d h s; combo hi*(hi-1)/2 + lo) ----------

const SUIT_ORDER = 'cdhs';
export const cardIndex = (card) => RANKS.indexOf(card[0].toUpperCase()) * 4 + SUIT_ORDER.indexOf(card[1].toLowerCase());
export function comboIndex(hand) {
  const a = cardIndex(hand.slice(0, 2));
  const b = cardIndex(hand.slice(2, 4));
  const hi = Math.max(a, b);
  const lo = Math.min(a, b);
  return (hi * (hi - 1)) / 2 + lo;
}
/** The 1326 indexes of a class's combos, in combosOf(k)'s order. */
const comboCache = new Map();
export function comboIndexes(k) {
  if (!comboCache.has(k)) comboCache.set(k, combosOf(k).map(comboIndex));
  return comboCache.get(k);
}
/** 1326 weights -> 169 class means. */
export function classMeans(w1326) {
  const out = new Float64Array(169);
  for (let k = 0; k < 169; k++) {
    const idx = comboIndexes(k);
    let s = 0;
    for (const i of idx) s += w1326[i];
    out[k] = s / idx.length;
  }
  return out;
}
/** 169 class weights -> 1326. */
export function expandClasses(w169) {
  const out = new Float64Array(1326);
  for (let k = 0; k < 169; k++) for (const i of comboIndexes(k)) out[i] = w169[k] || 0;
  return out;
}
/** 1326 weights as text: classes where every combo is alike, single combos elsewhere. */
export function comboRangeText(w1326, format = 'pio') {
  const parts = [];
  for (const k of displayOrderList()) {
    const idx = comboIndexes(k);
    const ws = idx.map((i) => w1326[i]);
    const same = ws.every((x) => Math.abs(x - ws[0]) < 0.0005);
    if (same) {
      if (ws[0] >= 0.0005) parts.push(format === 'gtow' ? `${CLASS_NAMES[k]}:${Number(ws[0].toFixed(3))}` : CLASS_NAMES[k] + w3(ws[0]));
    } else {
      combosOf(k).forEach((hand, n) => {
        if (ws[n] >= 0.0005) parts.push(format === 'gtow' ? `${hand}:${Number(ws[n].toFixed(3))}` : hand + w3(ws[n]));
      });
    }
  }
  return parts.join(',');
}
export const displayOrderList = () => displayOrder();
