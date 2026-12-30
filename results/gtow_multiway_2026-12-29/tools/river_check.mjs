// river_check.mjs: a finished river of 2 to 5 players, judged from scratch. Nothing here comes from a solver: own hand ranking, own betting
// rules and side pots, own walk of the tree. Chip EV. For every player: the EV (final stack minus the stack at the start of the spot) and the gain
// of the best change of strategy against the others' fixed strategies.
// spot: {board:"Ks7d2c5hJc", pot, stacks:[..], names:[..], ranges:[{AhKh: weight}..], nodes:{line:{player, actions:[..], strategy:{hand:[..]}, pot?}}}
// line: actions joined by "-"; F fold, X check, C call, R<street total> bet or raise. Players in the order they act.
const RK = '23456789TJQKA', SU = 'cdhs'; const card = (s) => RK.indexOf(s[0]) * 4 + SU.indexOf(s[1]);
export const cardsOf = (s) => s.match(/../g).map(card);
export function rank7(cs) { // bigger is better; ties equal
  const n = new Array(13).fill(0), su = [0, 0, 0, 0], sm = [0, 0, 0, 0]; let m = 0; for (const c of cs) { const r = c >> 2, s = c & 3; n[r]++; su[s]++; sm[s] |= 1 << r; m |= 1 << r; }
  const straight = (x) => { for (let h = 12; h >= 4; h--) if (((x >> (h - 4)) & 31) === 31) return h; return (x & 0b1000000001111) === 0b1000000001111 ? 3 : -1; };
  const top = (x, k) => { const o = []; for (let r = 12; r >= 0 && o.length < k; r--) if (x >> r & 1) o.push(r); return o; }, code = (t, l) => { let v = t; for (let i = 0; i < 5; i++) v = v * 13 + (l[i] ?? 0); return v; };
  const f = su.findIndex((x) => x >= 5); if (f >= 0) { const h = straight(sm[f]); if (h >= 0) return code(8, [h]); }
  const by = (k) => { const o = []; for (let r = 12; r >= 0; r--) if (n[r] === k) o.push(r); return o; }, q = by(4), t = by(3), p = by(2); const no = (...x) => x.reduce((a, r) => a & ~(1 << r), m);
  if (q.length) return code(7, [q[0], ...top(no(q[0]), 1)]); if (t.length && (t.length > 1 || p.length)) return code(6, [t[0], Math.max(t[1] ?? -1, p[0] ?? -1)]);
  if (f >= 0) return code(5, top(sm[f], 5)); const h = straight(m); if (h >= 0) return code(4, [h]); if (t.length) return code(3, [t[0], ...top(no(t[0]), 2)]);
  if (p.length > 1) return code(2, [p[0], p[1], ...top(no(p[0], p[1]), 1)]); if (p.length) return code(1, [p[0], ...top(no(p[0]), 3)]); return code(0, top(m, 5));
}
// what player p gets back from the pot: put[] on this street, folded[], better(i): the live player i against p: 1 worse, 0 the same, -1 better than p. The pot of the start belongs to the first layer.
export function share(p, pot, put, folded, cmp) {
  if (folded[p]) return 0; const N = put.length; let got = 0, last = 0, first = true;
  const caps = [...new Set(put.filter((_, i) => !folded[i]))].sort((a, b) => a - b);
  for (const c of caps) { let layer = first ? pot : 0; first = false; for (let i = 0; i < N; i++) layer += Math.max(0, Math.min(put[i], c) - last); if (c === caps[caps.length - 1]) for (let i = 0; i < N; i++) if (folded[i]) layer += Math.max(0, put[i] - c);
    last = c; if (put[p] < c) break; let tied = 1, lost = false; for (let i = 0; i < N; i++) if (i !== p && !folded[i] && put[i] >= c) { if (cmp[i] < 0) { lost = true; break; } if (cmp[i] === 0) tied++; } if (!lost) got += layer / tied; }
  return got;
}
// the prize money each stack is worth (Malmuth-Harville): places won with chance stack / chips left; players who are out took the last places, the bigger stack before the hand the better place
export function icm(stacks, before, prizes) { const n = stacks.length, out = Array(n).fill(0), gone = stacks.map((s, i) => i).filter((i) => stacks[i] <= 1e-9).sort((a, b) => before[a] - before[b]); let place = n - 1; for (let i = 0; i < gone.length; ) { let j = i; while (j < gone.length && Math.abs(before[gone[j]] - before[gone[i]]) < 1e-9) j++; let m = 0; for (let q = i; q < j; q++) m += prizes[place--] ?? 0; for (let q = i; q < j; q++) out[gone[q]] = m / (j - i); i = j; }
  const go = (left, k, w, sum) => { if (!left.length || !(prizes[k] > 0 || prizes.slice(k).some((x) => x > 0))) return; for (const i of left) { const q = (w * stacks[i]) / sum; out[i] += q * (prizes[k] ?? 0); go(left.filter((x) => x !== i), k + 1, q, sum - stacks[i]); } }; const L = stacks.map((_, i) => i).filter((i) => stacks[i] > 1e-9); go(L, 0, 1, L.reduce((a, i) => a + stacks[i], 0)); return out; }
export function check(spot, { brute = false } = {}) {
  const N = spot.stacks.length, bd = cardsOf(spot.board), H = spot.ranges.map((r) => { const o = { a: [], b: [], w: [], k: [], name: [] }; for (const [h, w] of Object.entries(r)) { const [x, y] = cardsOf(h); if (!(w > 0) || bd.includes(x) || bd.includes(y)) continue; o.a.push(x); o.b.push(y); o.w.push(w); o.k.push(rank7([...bd, x, y])); o.name.push(h); } return { a: Int32Array.from(o.a), b: Int32Array.from(o.b), w: Float64Array.from(o.w), k: Float64Array.from(o.k), name: o.name, n: o.a.length }; });
  let nodes = 0, ends = 0; const faults = [];
  // the walk: state of the betting is kept here, the solver's word on who acts and what is in the pot is only compared with it
  function build(line, st) {
    const live = st.fold.filter((x) => !x).length, top = Math.max(...st.put); let at = -1;
    if (live > 1) for (let j = 1; j <= N; j++) { const y = (st.at + j) % N; if (!st.fold[y] && st.put[y] < spot.stacks[y] - 1e-9 && (!st.acted[y] || st.put[y] < top - 1e-9)) { at = y; break; } }
    if (at >= 0 && st.put[at] >= top - 1e-9 && st.fold.every((f, i) => f || i === at || st.put[i] >= spot.stacks[i] - 1e-9)) at = -1; // (nobody left to bet against)
    if (at < 0) { ends++; return { end: true, put: st.put, fold: st.fold, live }; }
    const d = spot.nodes[line]; if (!d) throw new Error(`no decision at "${line}"`); nodes++;
    if (d.player !== spot.names[at]) faults.push(`${line}: ${d.player} acts, by the rules ${spot.names[at]}`); const inPot = spot.pot + st.put.reduce((a, b) => a + b, 0); if (d.pot != null && Math.abs(d.pot - inPot) > 0.02 * Math.max(1, spot.pot / 10)) faults.push(`${line}: pot ${d.pot}, counted ${inPot}`);
    const kids = d.actions.map((a) => { const n = { put: [...st.put], fold: [...st.fold], acted: [...st.acted], at }; n.acted[at] = true; if (a === 'F') n.fold[at] = true; else if (a === 'C') n.put[at] = Math.min(top, spot.stacks[at]); else if (a[0] === 'R') { const x = +a.slice(1); if (x <= top || x > spot.stacks[at] + 1e-6) faults.push(`${line}: ${a} is no raise`); n.put[at] = x; n.acted = n.acted.map((_, i) => i === at); } else if (a !== 'X' || top > st.put[at]) faults.push(`${line}: ${a}?`); return build(line ? `${line}-${a}` : a, n); });
    const h = H[at], s = d.actions.map((_, i) => Float64Array.from(h.name, (x) => d.strategy[x]?.[i] ?? 0)); for (let i = 0; i < h.n; i++) { let t = 0; for (const x of s) t += x[i]; if (t > 0) for (const x of s) x[i] /= t; } // (rows are rounded; a hand without a row never gets here)
    return { at, kids, s };
  }
  const root = build('', { put: Array(N).fill(0), fold: Array(N).fill(false), acted: Array(N).fill(false), at: N - 1 });
  // for every hand of p: the sum over the others' hands of weight times what p nets
  function end(p, t, R) {
    const me = H[p], out = new Float64Array(me.n), o = [...Array(N).keys()].filter((i) => i !== p), pay = (c) => { const cmp = Array(N).fill(0); o.forEach((i, j) => (cmp[i] = c[j])); return share(p, spot.pot, t.put, t.fold, cmp) - t.put[p]; }, full = (rk) => { const fin = rk.map((_, i) => spot.stacks[i] - t.put[i] + share(i, spot.pot, t.put, t.fold, rk.map((x) => Math.sign(rk[i] - x)))); return icm([...fin, ...(spot.others ?? [])], [...spot.stacks, ...(spot.others ?? [])], spot.prizes)[p]; }, sg = (x) => (x > 0 ? 1 : x < 0 ? -1 : 0);
    if (N === 3 && !brute && !spot.prizes) { const [A, B] = o, x = H[A], y = H[B], T = [-1, 0, 1].map((i) => [-1, 0, 1].map((j) => pay([i, j]))), tot = new Float64Array(3), per = new Float64Array(156), ix = spot.ix[B];
      for (let i = 0; i < me.n; i++) { const a = me.a[i], b = me.b[i], k = me.k[i]; tot.fill(0); per.fill(0); for (let j = 0; j < y.n; j++) { const w = R[B][j]; if (w === 0) continue; const c = y.a[j], d = y.b[j]; if (c === a || c === b || d === a || d === b) continue; const g = k > y.k[j] ? 2 : k < y.k[j] ? 0 : 1; tot[g] += w; per[c * 3 + g] += w; per[d * 3 + g] += w; }
        let v = 0; for (let j = 0; j < x.n; j++) { const w = R[A][j]; if (w === 0) continue; const c = x.a[j], d = x.b[j]; if (c === a || c === b || d === a || d === b) continue; const row = T[k > x.k[j] ? 2 : k < x.k[j] ? 0 : 1]; let z = 0; for (let g = 0; g < 3; g++) z += row[g] * (tot[g] - per[c * 3 + g] - per[d * 3 + g]); const both = ix[c * 52 + d]; if (both >= 0) z += row[k > y.k[both] ? 2 : k < y.k[both] ? 0 : 1] * R[B][both]; v += w * z; } out[i] = v; } return out; }
    const memo = new Map(); for (let i = 0; i < me.n; i++) { const used = new Uint8Array(52); used[me.a[i]] = used[me.b[i]] = 1; const c = [], raw = []; const go = (j, w) => { if (j === o.length) { let key, v; if (spot.prizes) { const rk = Array(N); rk[p] = me.k[i]; o.forEach((x, y) => (rk[x] = raw[y])); const u = [...new Set(rk)].sort((x, y) => x - y), z = rk.map((x) => u.indexOf(x)); key = z.join(); v = memo.get(key); if (v === undefined) memo.set(key, (v = full(z))); } else { key = c.join(); v = memo.get(key); if (v === undefined) memo.set(key, (v = pay(c))); } out[i] += w * v; return; } const y = H[o[j]], r = R[o[j]]; for (let q = 0; q < y.n; q++) { if (r[q] === 0 || used[y.a[q]] || used[y.b[q]]) continue; used[y.a[q]] = used[y.b[q]] = 1; c.push(sg(me.k[i] - y.k[q])); raw.push(y.k[q]); go(j + 1, w * r[q]); c.pop(); raw.pop(); used[y.a[q]] = used[y.b[q]] = 0; } }; go(0, 1); } return out;
  }
  spot.ix = H.map((h) => { const m = new Int32Array(2704).fill(-1); for (let i = 0; i < h.n; i++) m[h.a[i] * 52 + h.b[i]] = m[h.b[i] * 52 + h.a[i]] = i; return m; });
  function walk(p, t, R) { // [as played, played best] for each hand of p
    if (t.end) { const v = end(p, t, R); return [v, v]; } const n = H[p].n;
    if (t.at === p) { const e = new Float64Array(n), b = new Float64Array(n).fill(-Infinity); t.kids.forEach((k, a) => { const [x, y] = walk(p, k, R); for (let i = 0; i < n; i++) { e[i] += t.s[a][i] * x[i]; if (y[i] > b[i]) b[i] = y[i]; } }); return [e, b]; }
    const e = new Float64Array(n), b = new Float64Array(n); t.kids.forEach((k, a) => { const r = Float64Array.from(R[t.at], (w, i) => w * t.s[a][i]); if (!r.some((w) => w > 0)) return; const Q = [...R]; Q[t.at] = r; const [x, y] = walk(p, k, Q); for (let i = 0; i < n; i++) { e[i] += x[i]; b[i] += y[i]; } }); return [e, b];
  }
  const R0 = H.map((h) => h.w), one = { end: true, put: Array(N).fill(0), fold: Array(N).fill(false) }, keep = spot.pot; spot.pot = 0; one.put = one.put.map(() => 0); const Z = (() => { let z = 0; const o = [1, 2, 3, 4].slice(0, N - 1); const h = H[0]; if (N === 3) { const [x, y] = [H[1], H[2]], per = new Float64Array(52); let tot = 0; for (let j = 0; j < y.n; j++) { tot += y.w[j]; per[y.a[j]] += y.w[j]; per[y.b[j]] += y.w[j]; } const g = (a, b) => { const i = spot.ix[2][a * 52 + b]; return i < 0 ? 0 : y.w[i]; }; for (let i = 0; i < h.n; i++) for (let j = 0; j < x.n; j++) { const c = [h.a[i], h.b[i], x.a[j], x.b[j]]; if (c[0] === c[2] || c[0] === c[3] || c[1] === c[2] || c[1] === c[3]) continue; let s = tot; for (const q of c) s -= per[q]; for (let q = 0; q < 4; q++) for (let r = 0; r < q; r++) s += g(c[q], c[r]); z += h.w[i] * x.w[j] * s; } return z; } const used = new Uint8Array(52), go = (j, w) => { if (j === N) { z += w; return; } const y = H[j]; for (let q = 0; q < y.n; q++) { if (used[y.a[q]] || used[y.b[q]]) continue; used[y.a[q]] = used[y.b[q]] = 1; go(j + 1, w * y.w[q]); used[y.a[q]] = used[y.b[q]] = 0; } }; go(0, 1); return z; })(); spot.pot = keep;
  const players = spot.names.map((name, p) => { const [e, b] = walk(p, root, R0); let ev = 0, br = 0; for (let i = 0; i < H[p].n; i++) { ev += H[p].w[i] * e[i]; br += H[p].w[i] * b[i]; } return { name, ev: ev / Z, gain: (br - ev) / Z }; });
  return { players, sum: players.reduce((a, p) => a + p.ev, 0), nodes, ends, faults };
}
// Theta's answer (postflop_solve_multiway with detail_depth 99) and its call -> spot
export function fromTheta(call, r) { const tok = (a) => (a[0] === 'b' ? `R${a.slice(1)}` : a.toUpperCase()), nodes = {}; for (const n of r.nodes) nodes[n.path.split('-').filter(Boolean).map(tok).join('-')] = { player: n.player, actions: n.actions.map(tok), strategy: n.strategy ?? {}, pot: n.pot }; return { board: call.board.replace(/ /g, ''), pot: call.pot, stacks: call.players.map((p) => p.stack), names: call.players.map((p) => p.name), ranges: call.players.map((p) => p.hands), nodes }; }
