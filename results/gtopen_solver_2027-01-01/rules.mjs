// The rules of a tournament hand, written from the rule books, sharing nothing with either solver. Exact where money is (rationals are not needed: all amounts are multiples of 1/2520 of a hundredth).
export function post(h) { // h: {stacks, sb, bb, ante, anteType, straddle}
  const n = h.stacks.length, left = [...h.stacks], inPot = Array(n).fill(0), street = Array(n).fill(0); let dead = h.splash ?? 0;
  const SB = n === 2 ? 0 : n - 2, BB = n - 1;
  const bet = (i, x) => { const p = Math.min(x, left[i]); left[i] -= p; street[i] += p; inPot[i] += p; };
  const bbAnte = () => { const p = Math.min(h.ante, left[BB]); left[BB] -= p; dead += p; };
  const type = h.anteType ?? 'regular';
  if (type === 'regular') for (let i = 0; i < n; i++) { const p = Math.min(h.ante ?? 0, left[i]); left[i] -= p; inPot[i] += p; }
  if (type === 'bb_ante_first') bbAnte();
  bet(SB, h.sb); bet(BB, h.bb);
  if (type === 'bb_blind_first') bbAnte();
  let top = h.bb; const st = h.straddle ?? 'off';
  const str = (i, x) => { bet(i, x - street[i]); top = Math.max(top, x); };
  if (st === 'single') str(0, 2 * h.bb); if (st === 'double') { str(0, 2 * h.bb); str(1, 4 * h.bb); } if (st === 'button') str(n - 3, 2 * h.bb);
  const first = { off: 0, single: 1, double: 2, button: n - 2 }[st];
  return { n, left, inPot, street, dead, top, first, folded: Array(n).fill(false), acted: Array(n).fill(null), full: top, wagers: 0, bb: h.bb, shortStraddle: st !== 'off' };
}
// Who acts next, or -1. Somebody acts while he has chips and has not answered the bet, or has not acted at all.
export function next(s, from) {
  const due = i => !s.folded[i] && s.left[i] > 0 && (s.acted[i] === null || s.street[i] < s.bet());
  for (let k = 0; k < s.n; k++) { const i = (from + k) % s.n; if (due(i)) return i; }
  return -1;
}
export function play(s, i, a) { // returns an error text or null
  const bet = s.top, owe = bet - s.street[i], err = [];
  const put = x => { s.left[i] -= x; s.street[i] += x; s.inPot[i] += x; };
  if (a[0] === 'F') s.folded[i] = true;
  else if (a[0] === 'X') { if (Math.max(...s.street) > s.street[i] + 1e-9) err.push('check facing a bet'); }
  else if (a[0] === 'C') { let want = Math.min(owe, s.left[i]); if (s.shortStraddle && s.wagers === 0) want = Math.min(Math.max(s.bb, ...s.street) - s.street[i], s.left[i]); if (Math.abs(want - +a.slice(1)) > 1e-6) err.push(`call ${a} should be ${want}`); put(want); }
  else { const to = +a.slice(1), up = to - bet, all = Math.abs(to - s.street[i] - s.left[i]) < 1e-9;
    const reach = Math.max(...s.left.map((x, q) => q === i || s.folded[q] ? 0 : x + s.street[q])), covers = Math.abs(to - reach) < 1e-9;
    if (up <= 1e-9) err.push(`raise ${a} is no raise over ${bet}`);
    if (up < s.full - 1e-9 && !all && !covers) err.push(`raise ${a}: least is ${bet + s.full}`);
    if (s.acted[i] !== null && bet - s.acted[i] < s.full - 1e-9) err.push(`raise ${a} though the betting is not open`);
    if (to > reach + 1e-9) err.push(`raise ${a} above what anybody can call (${reach})`);
    put(to - s.street[i]); s.top = to; s.wagers++; if (up >= s.full - 1e-9) s.full = up; }
  s.acted[i] = s.top; return err.length ? err.join('; ') : null;
}
// place[i]: 1 best; folded players null.
export function settle(s, place, rake) {
  const put = [...s.inPot], n = s.n, end = [...s.left], sorted = [...put].sort((a, b) => b - a);
  const big = put.indexOf(sorted[0]); if (sorted[0] > sorted[1]) { end[big] += sorted[0] - sorted[1]; put[big] = sorted[1]; }
  const last = Array(n).fill(null); let from = 0, taken = 0, dead = s.dead, carry = 0;
  const levels = [...new Set(s.folded.map((f, i) => f ? null : put[i]).filter(x => x !== null))].sort((a, b) => a - b);
  for (const lv of levels) {
    let pot = dead; dead = 0; for (let i = 0; i < n; i++) pot += Math.max(0, Math.min(put[i], lv) - from);
    const payers = put.filter(x => x > from + 1e-12).length;
    const can = [...Array(n).keys()].filter(i => !s.folded[i] && put[i] >= lv - 1e-12), best = Math.min(...can.map(i => place[i])), win = can.filter(i => place[i] === best);
    if (rake && payers > 1) { const r = Math.min(pot * rake.fraction, rake.cap - taken); taken += r; pot -= r; }
    for (const w of win) end[w] += pot / win.length; for (const i of can) last[i] = win; from = lv;
  }
  const over = put.reduce((a, x) => a + Math.max(0, x - from), 0) ; if (over > 1e-9) throw new Error('folded chips above every live player: ' + over);
  return { end: end.map(x => Math.abs(x) < 1e-9 ? 0 : x), last };
}
export function icm(stacks, prizes) { // every finishing order, by the players still to be placed
  const n = stacks.length, memo = new Map(), full = (1 << n) - 1;
  const rec = left => { if (!left) return Array(n).fill(0); if (memo.has(left)) return memo.get(left);
    const place = n - popcount(left), total = stacks.reduce((a, x, i) => a + (left >> i & 1 ? x : 0), 0), out = Array(n).fill(0);
    if (place < prizes.length) for (let i = 0; i < n; i++) if (left >> i & 1) { const p = stacks[i] / total, r = rec(left & ~(1 << i)); for (let j = 0; j < n; j++) out[j] += p * r[j]; out[i] += p * prizes[place]; }
    memo.set(left, out); return out; };
  return rec(full);
}
const popcount = x => { let c = 0; while (x) { c += x & 1; x >>>= 1; } return c; };
// Value of an end: prizes by ICM for who is left, places for who is out (more chips before the hand: higher place), bounties.
export function value(h, end, last) {
  const e = h.equity; if (!e || e.model === 'chip_ev') return end;
  const n = end.length, others = e.other_stacks ?? [], prizes = e.model === 'satellite' ? Array(e.seats).fill(e.seat_value).concat(e.extra ?? []) : e.payouts;
  const alive = [...Array(n).keys()].filter(i => end[i] > 0), out = Array(n).fill(0);
  const eq = (alive.length + others.length > 11 ? icmMany : icm)([...alive.map(i => end[i]), ...others], prizes); alive.forEach((i, k) => out[i] = eq[k]);
  const gone = [...Array(n).keys()].filter(i => end[i] <= 0), base = alive.length + others.length, pay = k => prizes[k] ?? 0;
  for (const i of gone) { const above = gone.filter(j => h.stacks[j] > h.stacks[i]).length, same = gone.filter(j => h.stacks[j] === h.stacks[i]).length; for (let k = 0; k < same; k++) out[i] += pay(base + above + k) / same; }
  if (e.bounty) { const b = e.bounty, head = b.type === 'knockout' ? Array(n).fill(b.amount) : b.bounties, share = b.type === 'knockout' ? 1 : b.factor ?? 0.5;
    let pool = head.reduce((a, x) => a + x, 0) + others.length * (b.type === 'knockout' ? b.amount : e.other_bounty ?? 0);
    for (const i of gone) { const cash = head[i] * share; pool -= cash; for (const w of last[i]) out[w] += cash / last[i].length; }
    const chips = [...end, ...others].reduce((a, x) => a + x, 0); for (const i of alive) out[i] += pool * end[i] / chips; }
  return out;
}
// The same by another road for many players: each leaves at a random time, exponential with his chips as the rate; the first to go is first. Trapezoid over the log of the time.
export function icmMany(stacks, prizes) { const n = stacks.length, mean = stacks.reduce((a, x) => a + x, 0) / n, s = stacks.map(x => x / mean), K = Math.min(prizes.length, n), out = Array(n).fill(0), d = 0.08;
  for (let y = -14; y < 5.5; y += d) { const t = Math.exp(y), g = s.map(x => Math.exp(-x * t)); let all = new Float64Array(K); all[0] = 1; for (let j = 0; j < n; j++) for (let k = K - 1; k >= 0; k--) all[k] = all[k] * g[j] + (k ? all[k - 1] * (1 - g[j]) : 0);
    for (let i = 0; i < n; i++) { let v = 0; if (g[i] > 1e-3) { let prev = 0; for (let k = 0; k < K; k++) { prev = (all[k] - prev * (1 - g[i])) / g[i]; v += prev * prizes[k]; if (1 - g[i] > g[i]) { v = NaN; break; } } } else v = NaN;
      if (Number.isNaN(v)) { const q = new Float64Array(K); q[0] = 1; for (let j = 0; j < n; j++) if (j !== i) for (let k = K - 1; k >= 0; k--) q[k] = q[k] * g[j] + (k ? q[k - 1] * (1 - g[j]) : 0); v = 0; for (let k = 0; k < K; k++) v += q[k] * prizes[k]; }
      out[i] += v * s[i] * g[i] * t * d; } }
  return out; }
