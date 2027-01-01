// A four-player showdown for one pot, two ways: every deal of the three opponents, and the count of docs/design/gtopen_solver_2027-01.md ("Four players without every deal").
// Random ranges, small numbers of cards and strengths so that ties and shared cards are common. Written from the formulas; no code of either program.
const C = 16, rnd = (s => () => (s = (s * 48271) % 2147483647) / 2147483647)(+(process.argv[2] ?? 7));
const hands = n => { const m = new Map(); while (m.size < n) { const a = Math.floor(rnd() * C), b = Math.floor(rnd() * C); if (a !== b) m.set(Math.max(a, b) * C + Math.min(a, b), { a: Math.max(a, b), b: Math.min(a, b), w: rnd() }); } return [...m.values()]; };
const strength = new Map(), rank = x => { const k = x.a * C + x.b; if (!strength.has(k)) strength.set(k, Math.floor(rnd() * 5)); return strength.get(k); };
const meet = (x, y) => x.a === y.a || x.a === y.b || x.b === y.a || x.b === y.b;
let worst = 0, cases = 0;
for (let round = 0; round < 40; round++) { strength.clear(); const opp = [hands(14), hands(14), hands(14)], me = hands(20), contends = [0, 1, 2].map(() => rnd() < 0.7);
  for (const h of me) { const mine = rank(h); let all = 0;
    for (const x of opp[0]) if (!meet(h, x)) for (const y of opp[1]) if (!meet(h, y) && !meet(x, y)) for (const z of opp[2]) if (!meet(h, z) && !meet(x, z) && !meet(y, z)) {
      const live = [x, y, z].filter((_, i) => contends[i]); if (live.some(q => rank(q) > mine)) continue; all += x.w * y.w * z.w / (1 + live.filter(q => rank(q) === mine).length); }
    const at = t => { // the mass of all deals with a tied hand counted t times
      const W = opp.map((o, i) => { const m = Array.from({ length: C }, () => Array(C).fill(0)); for (const x of o) m[x.a][x.b] = m[x.b][x.a] = x.w * (!contends[i] ? 1 : rank(x) < mine ? 1 : rank(x) === mine ? t : 0); return m; });
      const B = W.map(m => m.map(r => r.reduce((a, x) => a + x, 0))), T = B.map(r => r.reduce((a, x) => a + x, 0) / 2);
      const pair = (i, j, D) => { const left = k => { let v = T[k]; D.forEach((c, n) => { v -= B[k][c]; for (let m = 0; m < n; m++) v += W[k][c][D[m]]; }); return v; }, one = (k, c) => B[k][c] - D.reduce((a, d) => a + W[k][c][d], 0);
        let v = left(i) * left(j); for (let c = 0; c < C; c++) if (!D.includes(c)) { v -= one(i, c) * one(j, c); for (let d = 0; d < c; d++) if (!D.includes(d)) v += W[i][c][d] * W[j][c][d]; } return v; };
      let mass = 0; for (let c = 0; c < C; c++) for (let d = 0; d < c; d++) if (W[0][c][d]) mass += W[0][c][d] * pair(1, 2, [c, d]);
      for (let i = 0; i < 3; i++) { const [j, k] = [0, 1, 2].filter(q => q !== i); for (let x = 0; x < C; x++) { if (W[i][h.a][x]) mass -= W[i][h.a][x] * pair(j, k, [h.a, x]); if (x !== h.a && W[i][h.b][x]) mass -= W[i][h.b][x] * pair(j, k, x === h.b ? [h.a, h.b] : [h.a, h.b, x]); } }
      return mass; };
    const quick = (at(0) + 4 * at(0.5) + at(1)) / 6; worst = Math.max(worst, Math.abs(quick - all) / Math.max(1, all)); cases++; } }
console.log(`${cases} hands: largest difference ${worst.toExponential(1)} of the count over every deal`);
