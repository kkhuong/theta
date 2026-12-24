// The checker's own poker rules: cards, range strings, a hand evaluator, equity on every runout and the kinds of hand.
// Written from the definitions in theta-cards' categories.rs header (the words the product prints), not from its code, and
// sharing nothing with theta: the point is a second opinion on what `postflop_why` says.

export const RANKS = '23456789TJQKA';
export const SUITS = 'cdhs';
export const card = (s) => RANKS.indexOf(s[0]) * 4 + SUITS.indexOf(s[1]);
export const cards = (s) => (s.replace(/\s+/g, '').match(/../g) || []).map(card);
export const cardName = (c) => RANKS[c >> 2] + SUITS[c & 3];
export const handName = (h) => cardName(h[0]) + cardName(h[1]);
/** One key per two-card hand, whatever the order of its cards. */
export const key = (a, b) => (a > b ? a * 52 + b : b * 52 + a);

/** "AA-22,AKs-A8s,KQ,T9s:0.5" -> Map key -> { cards, weight }. */
export function parseRange(text) {
  const out = new Map();
  const add = (hi, lo, kind, w) => {
    for (let a = 0; a < 4; a++) {
      for (let b = 0; b < 4; b++) {
        if (hi === lo ? a <= b : (kind === 's' && a !== b) || (kind === 'o' && a === b)) continue;
        const h = [hi * 4 + a, lo * 4 + b];
        out.set(key(...h), { cards: h, weight: w });
      }
    }
  };
  for (const part of text.split(',').map((x) => x.trim()).filter(Boolean)) {
    const [names, w = '1'] = part.split(':');
    const [from, to = from] = names.split('-').map((n) => ({ hi: RANKS.indexOf(n[0]), lo: RANKS.indexOf(n[1]), kind: n[2] || '' }));
    if (from.hi === from.lo) for (let r = Math.min(from.hi, to.hi); r <= Math.max(from.hi, to.hi); r++) add(r, r, '', Number(w));
    else {
      if (from.hi !== to.hi || from.kind !== to.kind) throw new Error(`range part ${part}`);
      for (let r = Math.min(from.lo, to.lo); r <= Math.max(from.lo, to.lo); r++) add(from.hi, r, from.kind, Number(w));
    }
  }
  return out;
}

/** The top rank of the best straight in a set of ranks (bits), -1 without one; the wheel is five-high. */
export function straightTop(mask) {
  for (let top = 12; top >= 3; top--) {
    let ok = true;
    for (let i = 0; i < 5 && ok; i++) ok = (mask >> (top - i < 0 ? 12 : top - i)) & 1;
    if (ok) return top;
  }
  return -1;
}

const COUNT = new Int8Array(13);
/** The value of the best five of 5 to 7 cards: 8 straight flush .. 0 high card, then the ranks that break ties. */
export function value(cs) {
  COUNT.fill(0);
  let mask = 0;
  const suits = [0, 0, 0, 0];
  const bySuit = [0, 0, 0, 0];
  for (const c of cs) {
    COUNT[c >> 2]++;
    mask |= 1 << (c >> 2);
    suits[c & 3]++;
    bySuit[c & 3] |= 1 << (c >> 2);
  }
  const pack = (cat, rs) => { let v = cat; for (let i = 0; i < 5; i++) v = v * 13 + (rs[i] ?? 0); return v; };
  const fs = suits.findIndex((n) => n >= 5);
  if (fs >= 0) {
    const t = straightTop(bySuit[fs]);
    if (t >= 0) return pack(8, [t]);
  }
  let four = -1, three = -1, three2 = -1, two = -1, two2 = -1;
  for (let r = 12; r >= 0; r--) {
    const n = COUNT[r];
    if (n === 4) four = r;
    else if (n === 3) { if (three < 0) three = r; else if (three2 < 0) three2 = r; } else if (n === 2) { if (two < 0) two = r; else if (two2 < 0) two2 = r; }
  }
  const kick = (n, m, ...not) => { const o = []; for (let r = 12; r >= 0 && o.length < n; r--) if ((m >> r) & 1 && !not.includes(r)) o.push(r); return o; };
  if (four >= 0) return pack(7, [four, ...kick(1, mask, four)]);
  if (three >= 0 && (three2 >= 0 || two >= 0)) return pack(6, [three, Math.max(three2, two)]);
  if (fs >= 0) return pack(5, kick(5, bySuit[fs]));
  const t = straightTop(mask);
  if (t >= 0) return pack(4, [t]);
  if (three >= 0) return pack(3, [three, ...kick(2, mask, three)]);
  if (two2 >= 0) return pack(2, [two, two2, ...kick(1, mask, two, two2)]);
  if (two >= 0) return pack(1, [two, ...kick(3, mask, two)]);
  return pack(0, kick(5, mask));
}
export const category = (v) => Math.floor(v / 13 ** 5);

/** What a hand is on a board: { name (the words `kind` uses), made (bool: a pair or better of its own), fd, sd }. */
export function describe(board, hole) {
  const all = [...board, ...hole];
  const river = board.length === 5;
  const v = value(all);
  const own = !river || v > value(board); // the hole cards improve on the board
  const cat = category(v);
  const ranks = board.map((c) => c >> 2);
  const on = (r) => ranks.filter((x) => x === r).length;
  const levels = [...new Set(ranks)].sort((a, b) => b - a);
  const [a, b] = hole.map((c) => c >> 2).sort((x, y) => y - x);
  const suitsAll = [0, 1, 2, 3].map((s) => all.filter((c) => (c & 3) === s).length);
  const holeSuits = [0, 1, 2, 3].map((s) => hole.filter((c) => (c & 3) === s).length);
  let made = null;
  if (own && cat === 8) made = 'Straight flush';
  else if (own && cat === 7 && !levels.some((r) => on(r) === 4)) made = 'Quads';
  else if (own && cat === 6) made = 'Full house';
  else if (own && cat === 5 && holeSuits.some((n, s) => n > 0 && suitsAll[s] >= 5)) made = 'Flush';
  else if (own && cat === 4) made = 'Straight';
  else if (a === b) {
    if (on(a) === 1) made = 'Set';
    else {
      const above = levels.filter((r) => r > a).length;
      made = above === 0 ? 'Overpair' : above === 1 ? 'Pocket pair below top pair' : above === 2 ? 'Middle pair' : 'Weak pair';
    }
  } else if (on(a) === 2 || on(b) === 2) made = 'Trips';
  else if (on(a) === 1 && on(b) === 1) made = 'Two pair';
  else if (on(a) === 1 || on(b) === 1) {
    const [pair, kicker] = on(a) === 1 ? [a, b] : [b, a];
    const above = levels.filter((r) => r > pair).length;
    if (above === 0) {
      let better = 0;
      for (let r = kicker + 1; r < 13; r++) if (r !== pair && on(r) === 0) better++;
      made = better === 0 ? 'Top pair, top kicker' : better <= 2 ? 'Top pair, good kicker' : 'Top pair, weak kicker';
    } else made = above === 1 ? 'Middle pair' : 'Weak pair';
  }
  // Draws: deal every next card and see what the hole cards make.
  let fd = false;
  let ranksIn = 0;
  if (!river) {
    const hasFlush = suitsAll.some((n) => n >= 5);
    fd = !hasFlush && [0, 1, 2, 3].some((s) => suitsAll[s] === 4 && holeSuits[s] > 0);
    const bits = (cs) => cs.reduce((m, c) => m | (1 << (c >> 2)), 0);
    const [ma, mb] = [bits(all), bits(board)];
    if (straightTop(ma) < 0 && !['Straight flush', 'Quads', 'Full house', 'Flush', 'Straight'].includes(made)) {
      for (let r = 0; r < 13; r++) if (straightTop(ma | (1 << r)) > straightTop(mb | (1 << r))) ranksIn++;
    }
  }
  const sd = ranksIn > 0;
  const name = made ?? (fd && sd ? 'Combo draw' : fd ? 'Flush draw' : ranksIn > 1 ? 'Open-ended (8+ outs)' : ranksIn === 1 ? 'Gutshot' : a === 12 ? 'Ace high' : a === 11 ? 'King high' : 'Nothing');
  return { name, made: made != null, draw: fd || sd };
}

/** Equity and share of splits of every hand of `A` against every hand of `B` over all runouts of `board`, and who is
 *  ahead on the board as it lies: { eq, tie, now } as flat arrays [i * B.length + j]; eq NaN where the two clash. */
export function matchups(board, A, B) {
  const used = new Set(board);
  const free = [...Array(52).keys()].filter((c) => !used.has(c));
  const runs = [];
  if (board.length === 5) runs.push([]);
  else if (board.length === 4) free.forEach((c) => runs.push([c]));
  else for (let i = 0; i < free.length; i++) for (let j = i + 1; j < free.length; j++) runs.push([free[i], free[j]]);
  const [n, m] = [A.length, B.length];
  const win = new Float64Array(n * m), tie = new Float64Array(n * m), all = new Float64Array(n * m);
  const strengths = (H, run) => Float64Array.from(H, (h) => (run.includes(h[0]) || run.includes(h[1]) ? -1 : value([...board, ...run, ...h])));
  for (const run of runs) {
    const [x, y] = [strengths(A, run), strengths(B, run)];
    for (let i = 0; i < n; i++) {
      if (x[i] < 0) continue;
      for (let j = 0; j < m; j++) {
        if (y[j] < 0) continue;
        const k = i * m + j;
        all[k]++;
        if (x[i] > y[j]) win[k]++;
        else if (x[i] === y[j]) tie[k]++;
      }
    }
  }
  const now = new Int8Array(n * m);
  const [vx, vy] = [A.map((h) => value([...board, ...h])), B.map((h) => value([...board, ...h]))];
  const eq = new Float64Array(n * m), split = new Float64Array(n * m);
  for (let i = 0; i < n; i++) {
    for (let j = 0; j < m; j++) {
      const k = i * m + j;
      const clash = A[i].some((c) => B[j].includes(c));
      eq[k] = clash ? NaN : (win[k] + tie[k] / 2) / all[k];
      split[k] = clash ? NaN : tie[k] / all[k];
      now[k] = Math.sign(vx[i] - vy[j]);
    }
  }
  return { eq, tie: split, now };
}
