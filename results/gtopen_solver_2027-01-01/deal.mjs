// Plays a program's push-or-fold strategy with real cards. Worker: node deal.mjs FILE SEED SECONDS. FILE: {h, nodes: {path: {who, acts: [token], f: [[169 by action]]}}}
import { readFileSync } from 'node:fs'; import { post, settle, value } from './rules.mjs';
const [file, seed, secs] = process.argv.slice(2), { h, nodes } = JSON.parse(readFileSync(file)), n = h.stacks.length;
let s0 = (+seed * 2654435761) >>> 0 || 1, s1 = 362436069, s2 = 521288629, s3 = 88675123; const rnd = () => { const t = s0 ^ (s0 << 11); s0 = s1; s1 = s2; s2 = s3; s3 = (s3 ^ (s3 >>> 19) ^ t ^ (t >>> 8)) >>> 0; return s3 / 4294967296; };
// rank of seven cards (c = 4 * rank + suit), bigger is better
const straight = m => { m = (m << 1) | (m >> 12 & 1); for (let k = 9; k >= 0; k--) if ((m >> k & 31) === 31) return k + 1; return 0; }, ST = new Int8Array(8192).map((_, m) => straight(m)), top = (m, k) => { let v = 0; for (let r = 12; r >= 0 && k; r--) if (m >> r & 1) { v = v * 13 + r; k--; } while (k--) v *= 13; return v; };
const cnt = new Int8Array(13), su = new Int32Array(4), sc = new Int8Array(4), M = 371293;
function rank(c, a, b) { cnt.fill(0); su.fill(0); sc.fill(0); let m = 0; for (let i = 0; i < 7; i++) { const x = i < 5 ? c[i] : i === 5 ? a : b, r = x >> 2, q = x & 3; cnt[r]++; su[q] |= 1 << r; sc[q]++; m |= 1 << r; }
  let fl = -1; for (let q = 0; q < 4; q++) if (sc[q] > 4) fl = q; if (fl >= 0) { const t = ST[su[fl]]; if (t) return 8 * M + t; }
  let q4 = -1, t1 = -1, t2 = -1, p1 = -1, p2 = -1; for (let r = 12; r >= 0; r--) { const k = cnt[r]; if (k === 4) q4 = r; else if (k === 3) { if (t1 < 0) t1 = r; else if (t2 < 0) t2 = r; } else if (k === 2) { if (p1 < 0) p1 = r; else if (p2 < 0) p2 = r; } }
  if (q4 >= 0) return 7 * M + q4 * 13 + top(m & ~(1 << q4), 1); if (t1 >= 0 && (t2 >= 0 || p1 >= 0)) return 6 * M + t1 * 13 + Math.max(t2, p1); if (fl >= 0) return 5 * M + top(su[fl], 5); if (ST[m]) return 4 * M + ST[m];
  if (t1 >= 0) return 3 * M + t1 * 169 + top(m & ~(1 << t1), 2); if (p2 >= 0) return 2 * M + (p1 * 13 + p2) * 13 + top(m & ~(1 << p1 | 1 << p2), 1); if (p1 >= 0) return M + p1 * 2197 + top(m & ~(1 << p1), 3); return top(m, 5); }
const cls = (a, b) => { const x = Math.max(a >> 2, b >> 2), y = Math.min(a >> 2, b >> 2); return x === y ? x * 14 : (a & 3) === (b & 3) ? x * 13 + y : y * 13 + x; }; // 22, 32o ..; 32s .. AA: both programs' order
// the tree with the money at its ends
const walk = path => { const nd = nodes[path]; if (nd) return { who: nd.who, f: nd.f.map(x => Float64Array.from(x)), kids: nd.acts.map(a => walk(path ? path + ' ' + a : a)) };
  const s = post(h), put = (i, x) => { s.left[i] -= x; s.inPot[i] += x; s.street[i] += x; }; let p = ''; for (const a of path ? path.split(' ') : []) { const i = nodes[p].who; if (a === 'F') s.folded[i] = true; else if (a[0] === 'C') { const t = Math.max(h.bb, ...s.street); put(i, Math.min(t - s.street[i], s.left[i])); } else put(i, s.left[i]); p = p ? p + ' ' + a : a; }
  const live = s.folded.map((f, i) => f ? -1 : i).filter(i => i >= 0); return { s, live, memo: new Map() }; };
const tree = walk(''), deck = Uint8Array.from({ length: 52 }, (_, i) => i), sum = new Float64Array(n), sq = new Float64Array(n), st = new Int32Array(n); let N = 0; const until = Date.now() + 1000 * secs;
while (N % 4096 || Date.now() < until) { N++; for (let i = 0; i < 2 * n; i++) { const j = i + Math.floor(rnd() * (52 - i)), t = deck[i]; deck[i] = deck[j]; deck[j] = t; }
  let nd = tree; while (nd.kids) { const c = cls(deck[2 * nd.who], deck[2 * nd.who + 1]); let u = rnd(), a = 0; while (a < nd.kids.length - 1 && (u -= nd.f[a][c]) >= 0) a++; nd = nd.kids[a]; }
  let key = 0; if (nd.live.length > 1) { for (let i = 2 * n; i < 2 * n + 5; i++) { const j = i + Math.floor(rnd() * (52 - i)), t = deck[i]; deck[i] = deck[j]; deck[j] = t; } const B = deck.subarray(2 * n, 2 * n + 5); for (const p of nd.live) st[p] = rank(B, deck[2 * p], deck[2 * p + 1]); for (const p of nd.live) { let k = 1; for (const q of nd.live) if (st[q] > st[p]) k++; key = key * 10 + k; } }
  let v = nd.memo.get(key); if (!v) { const place = Array(n).fill(null); let k = key; for (let i = nd.live.length - 1; i >= 0; i--) { place[nd.live[i]] = k % 10 || 1; k = Math.floor(k / 10); } const r = settle(nd.s, place, h.equity?.rake); v = Float64Array.from(value(h, r.end, r.last)); nd.memo.set(key, v); }
  for (let p = 0; p < n; p++) { sum[p] += v[p]; sq[p] += v[p] * v[p]; } }
console.log(JSON.stringify({ N, sum: [...sum], sq: [...sq] }));
