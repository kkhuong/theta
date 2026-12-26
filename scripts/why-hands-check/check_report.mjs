// Checks a flop report's words: every sentence of "In short" (`in_short`) and every line of its Insights (`why`) against the
// solves behind them. Each flop is solved again on its own with the report's settings and read hand by hand; hand classes
// and flop kinds are the checker's own (poker.mjs).
//
//   node check_report.mjs --bin PATH/theta-website
import { cards, describe } from './poker.mjs';
import { start } from './server.mjs';

const bin = process.argv[process.argv.indexOf('--bin') + 1];
const { call, stop } = await start(bin);
// The report and the solves beside it play the same game: no raise added against a lead (`lead_raise`), no settling.
// BTN against BB, one big-blind ante of 1bb paid by the BB on top, SB folded: pot 5.9, 16.8 behind (20bb stacks).
const spot = { pot: 5.9, stack: 16.8, oop_range: 'JJ-77,AJs-A8s,KQs-KTs,QJs,JTs,T9s,98s,87s,76s,AJo,KQo', ip_range: 'AA-66,AKs-A9s,KQs-KTs,QJs,JTs,T9s,AKo-ATo,KQo',
  bets: { flop: { bet: '33,100', raise: '' }, turn: { bet: '75', raise: '' }, river: { bet: '', raise: '' } }, cap: 1, accuracy: 1, max_iterations: 100, settle: false, threads: 2, device: 'cpu' };
const FLOPS = ['As8d3c', 'AhKh5c', 'Ad7d6d', 'Ks7h2d', '9h5c2d', '9s8s6d', '8s7d6c', '7h4h3h', 'JsJd4c', 'Tc5d5s', '7s7h7d', 'QsTs4d'];
let bad = 0; let checks = 0;
const say = (ok, what) => { checks++; if (!ok) { bad++; console.log(`WRONG ${what}`); } };
try {
  const r = await call('postflop_report', { spot, flops: FLOPS, why: true, lead_raise: '', device: 'cpu' });
  const CLASS = { 'Straight flush': 0, Quads: 0, 'Full house': 0, Flush: 0, Straight: 0, Set: 0, Trips: 0, 'Two pair': 0, Overpair: 1, 'Top pair, top kicker': 1, 'Top pair, good kicker': 1, 'Top pair, weak kicker': 1, 'Pocket pair below top pair': 2, 'Middle pair': 2, 'Weak pair': 2, 'Combo draw': 3, 'Flush draw': 3, 'Open-ended (8+ outs)': 3, Gutshot: 3 };
  const GROUPS = ['Two pair or better', 'Overpair / top pair', 'Middle and weak pairs', 'Draws', 'Overcards / high card', 'Air'];
  const groupOf = (board, h) => {
    const k = describe(board, h).name;
    if (k in CLASS) return CLASS[k];
    const top = Math.max(...board.map((c) => c >> 2));
    return k === 'Ace high' || k === 'King high' || h.every((c) => (c >> 2) > top) ? 4 : 5;
  };
  const kindsOf = (flop) => {
    const b = cards(flop); const rk = b.map((c) => c >> 2); const u = [...new Set(rk)]; const s = new Set(b.map((c) => c & 3)).size;
    const low = u.map((x) => (x === 12 ? -1 : x));
    const span = (l) => Math.max(...l) - Math.min(...l);
    const top = Math.max(...rk);
    return [top > 7 ? `${'TJQKA'[top - 8]}-high flops` : '9-high or lower flops', `${['', 'trips', 'paired', 'unpaired'][u.length]} flops`, `${['', 'monotone', 'two-tone', 'rainbow'][s]} flops`,
      ...(u.length === 3 ? [`${span(u) <= 4 || span(low) <= 4 ? 'connected' : 'disconnected'} unpaired flops`] : [])];
  };
  // The solves again, side by side with the report's rows: frequencies, classes and WHY lines per flop.
  const rows = [];
  for (const row of r.flops) {
    const b = cards(row.flop);
    await call('postflop_solve', { ...spot, board: row.flop, handle: 'rep' });
    const out = { flop: row.flop, w: row.weight, side: {} };
    let evs = null;
    for (const [side, line] of [['oop', ''], ['ip', 'c']]) {
      const n = await call('postflop_node', { handle: 'rep', line, hands: true });
      if (line === '') evs = n.players; // the EV share is of the whole flop, IP's too
      const acts = n.actions.map((a) => (a.action === 'check' ? 'check' : /^all-in/i.test(a.label) ? 'all-in' : `b${Math.round((100 * a.amount) / spot.pot)}`));
      const tot = n.hands.reduce((x, h) => x + h.weight, 0);
      const f = {}; const cls = {}; const kind = {};
      for (const h of n.hands) h.strategy.forEach((p, k) => {
        const g = GROUPS[groupOf(b, cards(h.hand))];
        f[acts[k]] = (f[acts[k]] || 0) + (h.weight * p) / tot;
        (cls[acts[k]] ??= {})[g] = (cls[acts[k]][g] || 0) + (h.weight * p) / tot;
      });
      for (const h of n.hands) { const k = describe(b, cards(h.hand)).name; kind[k] = (kind[k] || 0) + h.weight; }
      out.side[side] = { f, cls, kind, ev: evs[side].ev / spot.pot };
    }
    rows.push(out);
  }
  const mean = (list, g) => list.reduce((s, x) => s + x.w * g(x), 0) / list.reduce((s, x) => s + x.w, 0);
  const act = (words) => (/check/.test(words) ? 'check' : /all-in/.test(words) ? 'all-in' : words.match(/b\d+/)[0]);
  for (const [side, key] of [['oop', 'oop'], ['ip', 'ip_after_check']]) {
    const all = rows.map((x) => ({ ...x, s: x.side[side] }));
    const of = (name) => all.filter((x) => kindsOf(x.flop).includes(name));
    for (const l of r.in_short[key].lines) {
      let m;
      let seen = 0;
      const near = (got, want, what) => { seen++; say(Math.abs(got - 100 * want) <= 1, `${l}\n   ${what}: ${(100 * want).toFixed(1)}`); };
      if ((m = l.match(/^\S+ (bets b\d+|checks|goes all-in) most on (.+) \((\d+)% of the time\) and least on (.+) \((\d+)%\)/))) {
        near(+m[3], mean(of(m[2]), (x) => x.s.f[act(m[1])] || 0), m[2]); near(+m[5], mean(of(m[4]), (x) => x.s.f[act(m[1])] || 0), m[4]);
      } else if ((m = l.match(/EV share of the pot is best on (.+) \((\d+)%\) and worst on (.+) \((\d+)%\)/))) {
        near(+m[2], mean(of(m[1]), (x) => x.s.ev), m[1]); near(+m[4], mean(of(m[3]), (x) => x.s.ev), m[3]);
      } else if ((m = l.match(/'s (b\d+ bets|checks|all-ins) come mostly from (.+)\.$/))) {
        const a = act(m[1]); const total = mean(all, (x) => x.s.f[a] || 0);
        for (const [, g, p] of m[2].matchAll(/([A-Z][^(]*?) \((\d+)%\)/g)) near(+p, mean(all, (x) => x.s.cls[a]?.[g] || 0) / total, g);
      } else if (/^Furthest/.test(l)) {
        for (const [, flop, what, p] of l.matchAll(/([2-9TJQKA][cdhs]\S{4}) \((checks|bets b\d+|goes all-in) (\d+)% of the time/g)) near(+p, all.find((x) => x.flop === flop).s.f[act(what)], flop);
      } else for (const [, what, p] of l.matchAll(/(checks|bets b\d+|goes all-in) (\d+)% of the time/g)) near(+p, mean(all, (x) => x.s.f[act(what)] || 0), what);
      say(seen > 0, `not read: ${l}`);
    }
    const w = r.why[key];
    const list = all.filter((x) => { const row = r.flops.find((q) => q.flop === x.flop); return (side === 'oop' ? row.oop.why : row.ip.why_after_check) != null; });
    if (w) {
      const total = list.reduce((s, x) => s + x.w * Object.values(x.s.kind).reduce((a, q) => a + q, 0), 0);
      for (const l of w.lines) {
        const got = list.reduce((s, x) => s + x.w * (x.s.kind[l.kind] || 0), 0) / total;
        say(Math.abs(l.share - got) < 0.003, `Insights ${key} ${l.kind}: ${l.share}, counted ${got.toFixed(4)}`);
      }
      say(w.flops === list.length, `Insights ${key}: ${w.flops} flops`);
    }
    console.log(`${key}: ${r.in_short[key].lines.length} sentences, ${w ? w.lines.length : 0} Insights lines over ${w?.flops ?? 0} flops`);
  }
  console.log(`report of ${FLOPS.length} flops: ${bad} wrong of ${checks} statements`);
} finally { stop(); }
