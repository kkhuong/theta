import { execFileSync } from 'node:child_process'; import { next, play, settle, value } from './rules.mjs';
const R = '23456789TJQKA', rank = c => R.indexOf(c[0]), suits = 'cdhs';
const five = cs => { const r = cs.map(rank).sort((a, b) => b - a), cnt = {}; r.forEach(x => cnt[x] = (cnt[x] || 0) + 1);
  const g = Object.entries(cnt).map(([a, b]) => [b, +a]).sort((a, b) => b[0] - a[0] || b[1] - a[1]), fl = cs.every(c => c[1] === cs[0][1]);
  let st = g.length === 5 && r[0] - r[4] === 4 ? r[0] : g.length === 5 && r[0] === 12 && r[1] === 3 ? 3 : -1;
  const k = g.map(x => x[0]).join(''), cat = st >= 0 && fl ? 8 : k === '41' ? 7 : k === '32' ? 6 : fl ? 5 : st >= 0 ? 4 : k === '311' ? 3 : k === '221' ? 2 : k === '2111' ? 1 : 0;
  return (st >= 0 && (cat === 8 || cat === 4) ? [st] : g.map(x => x[1])).concat([0, 0, 0, 0, 0]).slice(0, 5).reduce((a, x) => a * 13 + x, cat); };
const seven = cs => { let b = 0; for (let i = 0; i < 7; i++) for (let j = i + 1; j < 7; j++) b = Math.max(b, five(cs.filter((_, k) => k !== i && k !== j))); return b; };
export const combos = (range, board) => range.split(',').flatMap(t => { const [a, b, s] = t, out = []; for (const x of suits) for (const y of suits) { if (a === b ? x >= y : s === 's' ? x !== y : s === 'o' ? x === y : false) continue; const c = [a + x, b + y]; if (!c.some(k => board.includes(k))) out.push(c); } return out; });
export const theta = (op, a) => { try { return JSON.parse(execFileSync(process.env.THETA, ['--json', 'call', op, JSON.stringify(a)], { encoding: 'utf8', maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'pipe'] })); } catch (e) { throw new Error(String(e.stdout).slice(0, 400)); } };
// g: {board, pot, players:[{stack, range, invested}], equity, rake, bet, raise, others}
export function run(name, g, args = {}) {
  const board = g.board.match(/../g), n = g.players.length;
  const a = { board: g.board, pot: g.pot, players: g.players, bets: { bet: g.bet ?? [50], raise: g.raise ?? [60], allin: true }, ...(g.rake ? { rake: g.rake } : {}), ...(g.equity ? { equity: g.equity } : {}), ...(g.others ? { others: g.others } : {}), round_to: 0.01,
    iterations: 3000, target_exploitability: 0.002, device: 'cpu', bunching: 'none', detail_depth: 30, compress: false, cache: false, ...args };
  let r = args.given; if (!r) try { r = theta('postflop_solve_multiway', a); } catch (e) { console.log(`${name}: REFUSED ${e.message}`); return; }
  const node = new Map(r.nodes.map(x => [x.path, x])), C = g.players.map(p => combos(p.range, board)), S = C.map(cs => cs.map(c => seven([...c, ...board])));
  const key = c => [c[0] + c[1], c[1] + c[0]];
  // chips before the board: what each put in; without it an equal share
  const inv = g.players.map(p => p.invested ?? g.pot / n), hand = { stacks: [...g.players.map((p, i) => p.stack + inv[i]), ...(g.others ?? [])], equity: g.equity && g.others ? { ...g.equity, other_stacks: [...(g.equity.other_stacks ?? []), ...g.others] } : g.equity };
  const h2 = { stacks: g.players.map((p, i) => p.stack + inv[i]), equity: hand.equity };
  const bad = [], start = { n, left: g.players.map(p => p.stack), inPot: [...inv], street: Array(n).fill(0), dead: g.pot - inv.reduce((x, y) => x + y, 0), top: 0, folded: Array(n).fill(false), acted: Array(n).fill(null), full: g.minBet ?? 0, wagers: 0 };
  const clone = s => { const t = { ...s, left: [...s.left], inPot: [...s.inPot], street: [...s.street], folded: [...s.folded], acted: [...s.acted] }; t.bet = () => t.top; return t; };
  const build = (s, path, from) => { const live = s.folded.filter(f => !f).length; let i = live > 1 ? next(s, from) : -1; if (i >= 0 && s.acted[i] === null && s.top === 0 && s.left.filter((x, q) => x > 0 && !s.folded[q]).length < 2) i = -1;
    const t = node.get(path);
    if (i < 0) { if (t) bad.push(`${path}: Theta has a decision, here it is over`); const memo = new Map(); return { end: s, memo }; }
    if (!t) { bad.push(`${path}: player ${i} should act, Theta has no decision`); return { end: s, memo: new Map() }; }
    if (t.player !== (g.players[i].name ?? t.player)) bad.push(`${path}: ${t.player} acts, here ${g.players[i].name}`);
    const strat = C[i].map(c => { const k = key(c).find(k => t.strategy[k]); const q = k && t.strategy[k], z = q ? q.reduce((a, x) => a + x, 0) : 0; return z > 0 ? q.map(x => x / z) : t.actions.map(() => 1 / t.actions.length); });
    return { who: i, strat, kids: t.actions.map(act => { const u = clone(s), e = play(u, i, act === 'x' ? 'X' : act === 'f' ? 'F' : act === 'c' ? 'C' + Math.min(s.top - s.street[i], s.left[i]) : 'R' + act.slice(1)); if (e) bad.push(`${path}-${act}: ${e}`); return build(u, path ? path + '-' + act : act, i + 1); }) }; };
  const tree = build(clone(start), '', 0);
  const pay = (nd, hs) => { const f = nd.end.folded, st = hs.map((h, p) => f[p] ? -1 : S[p][h]), sorted = [...new Set(st.filter(x => x >= 0))].sort((a, b) => b - a), place = st.map(x => x < 0 ? null : 1 + sorted.indexOf(x)), k = place.join();
    if (!nd.memo.has(k)) { const { end, last } = settle(nd.end, place, g.rake); nd.memo.set(k, value(h2, end, last).map((v, p) => g.equity && g.equity.model !== 'chip_ev' ? v : v - g.players[p].stack)); } return nd.memo.get(k); };
  // all deals
  const deals = []; (function rec(p, hs, used) { if (p === n) { deals.push(hs); return; } C[p].forEach((c, h) => { if (!c.some(x => used.includes(x))) rec(p + 1, [...hs, h], [...used, ...c]); }); })(0, [], []);
  const ev = (nd, D, w) => { if (nd.end) return D.reduce((a, d, k) => { if (w[k]) { const v = pay(nd, d); for (let p = 0; p < n; p++) a[p] += w[k] * v[p]; } return a; }, Array(n).fill(0));
    const out = Array(n).fill(0); nd.kids.forEach((kid, a) => ev(kid, D, w.map((x, k) => x * nd.strat[D[k][nd.who]][a])).forEach((v, p) => out[p] += v)); return out; };
  const br = (nd, p, w) => { const out = Array(C[p].length).fill(0); if (nd.end) { deals.forEach((d, k) => { if (w[k]) out[d[p]] += w[k] * pay(nd, d)[p]; }); return out; }
    if (nd.who === p) { const v = nd.kids.map(kid => br(kid, p, w)); return out.map((_, h) => Math.max(...v.map(x => x[h]))); }
    nd.kids.forEach((kid, a) => br(kid, p, w.map((x, k) => x * nd.strat[deals[k][nd.who]][a])).forEach((v, h) => out[h] += v)); return out; };
  const one = deals.map(() => 1), E = ev(tree, deals, one).map(x => x / deals.length), B = E.map((_, p) => br(tree, p, one).reduce((a, x) => a + x, 0) / deals.length);
  const dE = Math.max(...E.map((x, p) => Math.abs(x - r.players[p].ev))), dG = Math.max(...E.map((x, p) => Math.abs(B[p] - x - r.players[p].best_response_gain)));
  console.log(`${name}: ${r.nodes.length} decisions, ${deals.length} deals; EV here ${E.map(x => x.toFixed(4))} ${args.given ? 'GTOpen' : 'Theta'} ${r.players.map(p => p.ev.toFixed(4))}; gain counted ${E.map((x, p) => (B[p] - x).toFixed(5))} Theta ${r.players.map(p => p.best_response_gain.toFixed(5))}${dE > 2e-3 || dG > 2e-3 ? '   <<<<<< DIFFER' : ''}${bad.length ? `  ${bad.length} LINES: ${bad.slice(0, 3).join(' | ')}` : ''}${r.warnings ? '  says: ' + JSON.stringify(r.warnings).slice(0, 260) : ''}`);
  return r;
}
