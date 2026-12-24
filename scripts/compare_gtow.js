#!/usr/bin/env node
// Compare theta with a GTO Wizard reference fixture (fixtures/gtow/, README there).
//   node scripts/compare_gtow.js <fixture.json>... [--theta BIN] [--out DIR] [--turn] [--flop] [--no-river] [--force]
//        [--accuracy PCT] [--light] [--estimate] [--cap N] [--lighter] [--memory-mb MB] [--reuse] [--old-tree] [--solve-only]
//        [--storage f32|compact] [--river-menus saved|preset|RULES.json] [--gtow-rounding]
// --river-menus (turn and flop solves): what sizes the rivers below the solved street get. saved (default): the saved
// river's menu on every river; preset: theta's tree_preset "gtow_library" (GTO Wizard's river sizes by the river's
// starting SPR, two per player); RULES.json: runout_bets rules read from GTO Wizard (fixtures/gtow/k72_exact/).
// --gtow-rounding: GTO Wizard's amounts on the turn and flop: whole-% sizes (33.19 -> 33) with chip_unit 5 (0.05bb
// at 100 chips per bb), as GTO Wizard computes exact % and rounds to 0.05bb (needed for rules naming lines by chips).
// --flop solves each postflop fixture's flop root from GTOW's ranges (GTOW's flop menus; below them the turn sizes
// of the saved turn street and the saved river's sizes, the same % on every runout; --light keeps one turn and one
// river size per player plus all-in, to keep the tree small) and compares the flop root, IP after the check and OOP
// facing the c-bet (1326 combos each).
// Step 1 is always a TREE DIFF: theta's tree is built from the fixture's structure (stacks, blinds, ante and how it
// is posted, sizes) and every node on the saved lines is compared (same actions, same amounts after rounding).
// A spot whose tree differs is reported as a tree difference and its numbers are NOT compared (--force compares anyway,
// marked). Step 2: per action and per hand, strategy, EV (pot share, GTO Wizard's convention), EQ and EQR.
// EQR is compared as theta reports it, with no conversion: since 2026-12-17 theta's EQR uses GTO Wizard's pot P
// (postflop_node's eqr_pot; theta_postflop::eqr::eqr_pot). The EQR CHECK (exit code 1 when it fails) asserts that
// theta's P equals GTOW's (from the node's pot and line) and that GTOW's own EQR is its EV / (EQ x P) for every
// range total and saved combo (the fixture's class EQRs are the collector's, over the whole pot: classes compare
// with GTOW's class EV / (EQ x P)); a combo with EQ 0 has no EQR in theta (null), which GTOW sends as 0.
// Cheap spots run now: heads-up push/fold (theta nash, exact) and the river (and with --turn the turn) root of each
// postflop fixture (theta postflop_solve from GTOW's ranges at that node). The 8-max preflop trees and the flop nodes
// need full solves: listed as "later" (README).
'use strict';
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');

const args = process.argv.slice(2);
const opt = (k, d) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : d; };
const flag = (k) => args.includes(k);
const files = args.filter((a, i) => !a.startsWith('--') && !['--theta', '--out', '--accuracy', '--cap', '--memory-mb', '--storage', '--river-menus'].includes(args[i - 1]));
const RIVER_MENUS = opt('--river-menus', 'saved');
const GTOW_ROUND = flag('--gtow-rounding');
// GTO Wizard's sizes are whole % of the pot (its amounts are rounded, so the ratios read are not): 32.94 -> 33.
const wholePct = (list) => list.split('|').map((lv) => lv.split(',').map((t) => { t = t.trim(); const x = +t; return t && t !== 'a' && Number.isFinite(x) && Math.abs(x - Math.round(x)) <= 0.6 ? String(Math.round(x)) : t; }).join(',')).join(' | ');
const roundStreet = (x) => (x ? { ...x, ...(x.bet != null ? { bet: wholePct(x.bet) } : {}), ...(x.donk != null ? { donk: wholePct(x.donk) } : {}), ...(x.raise != null ? { raise: wholePct(x.raise) } : {}) } : x);
const THETA = opt('--theta', process.env.THETA || 'theta');
const OUT = opt('--out', null);
if (OUT) fs.mkdirSync(OUT, { recursive: true }); // solves save into it
const FORCE = flag('--force');
// --old-tree: the trees of before 2026-12-17 (one raise list for every raise level, no min-raise rule, no GTOW all-in
// threshold), to reproduce
// the first comparison (results/gtow_reference_2026-12-17/).
const OLD_TREE = flag('--old-tree');
const SCALE_PF = 1000; // preflop chips per bb (0.125bb antes are whole chips)
const SCALE_POST = 100; // postflop chips per bb (GTOW sizes are multiples of 0.05bb)
const TOL_BB = 0.05, TOL_REL = 0.02; // a size is "the same after rounding" within 0.05bb or 2%

const R = 'AKQJT98765432';
const ORD = [];
for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) ORD.push(i === j ? R[i] + R[j] : i < j ? R[i] + R[j] + 's' : R[j] + R[i] + 'o');
const RU = '23456789TJQKA';
const thetaIdx = (h) => { const a = RU.indexOf(h[0]), b = RU.indexOf(h[1]); if (h.length === 2) return 14 * a; return h[2] === 's' ? 13 * a + b : 13 * b + a; };
const NC = (h) => (h.length === 2 ? 6 : h[2] === 's' ? 4 : 12);
const cards = []; for (const r of RU) for (const s of 'cdhs') cards.push(r + s);
const COMBOS = []; for (let i = 1; i < 52; i++) for (let j = 0; j < i; j++) COMBOS.push(cards[i] + cards[j]);
const clsOf = (c) => { if (c[0] === c[2]) return c[0] + c[2]; const [h, l] = RU.indexOf(c[0]) > RU.indexOf(c[2]) ? [c[0], c[2]] : [c[2], c[0]]; return h + l + (c[1] === c[3] ? 's' : 'o'); };
const CLS = COMBOS.map(clsOf);

function theta(op, obj) {
  const out = execFileSync(THETA, ['--json', 'call', op, JSON.stringify(obj)], { maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'pipe'] });
  return JSON.parse(out.toString());
}
const f2 = (x) => (x == null || Number.isNaN(x) ? '   -  ' : (x >= 0 ? ' ' : '') + x.toFixed(2));
const lines = [];
// The EQR check (theta's EQR is GTO Wizard's): failures, definition checks passed, and per node range EQRs.
const eqrFails = []; let eqrChecked = 0; const eqrRows = [];
const eqrFail = (msg) => { eqrFails.push(msg); };
const say = (s = '') => { lines.push(s); console.log(s); };
const sameSize = (a, b) => Math.abs(a - b) <= Math.max(TOL_BB, TOL_REL * Math.max(a, b));

// HRC range text -> per class weight
function parseRange(text) {
  const m = {}; const rk = (c) => R.indexOf(c); const pair = (t) => t.length === 2 && t[0] === t[1];
  const expand = (tok) => {
    if (tok.includes('-')) { const [a, b] = tok.split('-'); const o = []; if (pair(a)) { for (let i = rk(a[0]); i <= rk(b[0]); i++) o.push(R[i] + R[i]); } else for (let k = rk(a[1]); k <= rk(b[1]); k++) o.push(a[0] + R[k] + a[2]); return o; }
    if (tok.endsWith('+')) { const t = tok.slice(0, -1); const o = []; if (pair(t)) { for (let i = 0; i <= rk(t[0]); i++) o.push(R[i] + R[i]); } else for (let k = rk(t[0]) + 1; k <= rk(t[1]); k++) o.push(t[0] + R[k] + t[2]); return o; }
    return [tok];
  };
  for (const part of (text || '').split(',').map((s) => s.trim()).filter(Boolean)) {
    const [tok, w] = part.split(':');
    for (const h of expand(tok)) { if (!ORD.includes(h)) throw new Error('range token ' + part); m[h] = w === undefined ? 1 : +w; }
  }
  return m;
}

// ---------------- heads-up push/fold ----------------
function pushfold(fx, name) {
  const t = fx.meta.theta;
  const req = { stacks: t.stacks.map((s) => Math.round(s * SCALE_PF)), big_blind: SCALE_PF, small_blind: SCALE_PF / 2, ante: Math.round(t.ante * SCALE_PF), ante_type: t.ante_type, detail: ['evs', 'eq', 'reach'] };
  const res = theta('nash', req);
  const byPath = Object.fromEntries(res.nodes.filter((n) => n.type === 'decision').map((n) => [n.path, n]));
  // tree diff: GTOW line codes -> theta paths
  say(`\n== ${name}: ${fx.meta.label} (chips: 1bb = ${SCALE_PF})`);
  say(`theta: stacks ${t.stacks.join('/')}, blinds 1/0.5, ante ${t.ante} ${t.ante_type}, from the stack`);
  const diffs = [], map = {};
  for (const [line, m] of Object.entries(fx.tree)) {
    const tp = line === '' ? '[]' : '[' + line.split('-').map((c) => (c === 'F' ? 'F' : c === 'C' ? null : 'R' + Math.round(t.stacks[0] * SCALE_PF - Math.round(t.ante * SCALE_PF)))).join(', ') + ']';
    const n = byPath[tp];
    if (!n) { diffs.push(`${line || 'root'}: no theta decision ${tp}`); continue; }
    map[line] = n;
    const g = m.actions.map((a) => (a.code === 'F' ? 'F' : a.code === 'C' ? 'C' : a.allin ? 'ALLIN' : a.code));
    const th = n.actions.map((a) => (a.action === 'F' ? 'F' : a.action.startsWith('C') ? 'C' : 'ALLIN'));
    const pot = Math.abs((n.eq && n.eq.pot) / SCALE_PF - m.pot) < 1e-6;
    if (g.slice().sort().join() !== th.slice().sort().join()) diffs.push(`${line || 'root'}: GTOW ${g.join(',')} vs theta ${n.actions.map((a) => a.action).join(',')}`);
    if (!pot) diffs.push(`${line || 'root'}: pot GTOW ${m.pot} vs theta ${n.eq.pot / SCALE_PF}`);
  }
  say(diffs.length ? 'TREE DIFF:\n  ' + diffs.join('\n  ') : `tree: same (${Object.keys(map).length} decisions: actions, all-in amounts and pot match)`);
  const rep = { fixture: name, tree_same: !diffs.length, tree_diff: diffs, spots: {} };
  if (diffs.length && !FORCE) { say('numbers not compared (tree differs)'); return rep; }
  for (const [sname, s] of Object.entries(fx.spots)) {
    const n = map[s.line]; if (!n) continue;
    // theta per class strategy from its range text, action EVs (EV minus folding's = GTOW's pot-share EV, fold = 0)
    const acts = s.actions.map((a) => n.actions.findIndex((b) => (a.code === 'F' ? b.action === 'F' : a.code === 'C' ? b.action.startsWith('C') : b.action.startsWith('R'))));
    const thStrat = n.actions.map((a) => parseRange(a.range));
    let sumW = 0, sumF = 0, sumEv = 0, sumEvW = 0;
    const thFreq = acts.map(() => 0), gFreq = acts.map(() => 0);
    const rows = [];
    ORD.forEach((h, gi) => {
      const ti = thetaIdx(h), w = s.reach[gi] * NC(h); if (!(w > 0)) return;
      const gf = s.strategy.map((r) => r[gi] / 100), tf = acts.map((k) => thStrat[k][h] || 0);
      const tsum = tf.reduce((a, b) => a + b, 0); if (tsum > 0) for (let i = 0; i < tf.length; i++) tf[i] /= tsum;
      const d = gf.reduce((a, x, i) => a + Math.abs(x - tf[i]), 0) / 2;
      const tev = acts.reduce((a, k, i) => a + tf[i] * (n.actions[k].ev ? n.actions[k].ev[ti] || 0 : 0), 0) / SCALE_PF;
      const gev = s.hand_ev[gi];
      sumW += w; sumF += w * d; sumEv += w * Math.abs(tev - gev); sumEvW += w;
      gf.forEach((x, i) => (gFreq[i] += w * x)); tf.forEach((x, i) => (thFreq[i] += w * x));
      rows.push({ h, gf, tf, gev, tev, eq: n.eq && n.eq.eq ? n.eq.eq[ti] : null, eqr: n.eq && n.eq.eqr ? n.eq.eqr[ti] : null, d });
    });
    rows.sort((a, b) => b.d - a.d);
    const gT = gFreq.map((x) => (100 * x) / sumW), tT = thFreq.map((x) => (100 * x) / sumW);
    say(`\n${sname} (${s.actor}, line "${s.line}"): per action GTOW vs theta (% of the hands reaching it)`);
    say('  ' + s.actions.map((a, i) => `${a.code === 'C' ? 'C' : a.allin ? 'all-in' : a.code} ${gT[i].toFixed(2)} vs ${tT[i].toFixed(2)}`).join('   '));
    say(`  per hand: mean |strategy gap| ${(100 * sumF / sumW).toFixed(2)} points, mean |EV gap| ${(sumEv / sumEvW).toFixed(4)} bb (weights: combos x reach)`);
    say(`  range EV GTOW ${s.range_ev.toFixed(4)}  theta ${n.eq && n.eq.range ? (n.eq.range.ev / SCALE_PF).toFixed(4) : '-'} bb;  theta range EQ ${n.eq && n.eq.range && n.eq.range.eq != null ? (100 * n.eq.range.eq).toFixed(1) + '%' : '-'}, EQR ${n.eq && n.eq.range && n.eq.range.eqr != null ? (100 * n.eq.range.eqr).toFixed(0) + '%' : '-'} (GTOW: no preflop EQ / EQR)`);
    say('  hand   GTOW strat        theta strat       GTOW EV   theta EV   theta EQ  theta EQR');
    const show = [...rows.slice(0, 6), ...['AA', 'KK', 'A2s', 'K9o', '72o'].map((h) => rows.find((r) => r.h === h)).filter(Boolean)];
    for (const r of [...new Set(show)]) say(`  ${r.h.padEnd(5)}  ${r.gf.map((x) => (100 * x).toFixed(1).padStart(5)).join(' ')}   ${r.tf.map((x) => (100 * x).toFixed(1).padStart(5)).join(' ')}   ${f2(r.gev)}   ${f2(r.tev)}    ${r.eq == null ? '  -  ' : (100 * r.eq).toFixed(1) + '%'}   ${r.eqr == null ? '-' : (100 * r.eqr).toFixed(0) + '%'}`);
    rep.spots[sname] = { gtow_freq: gT, theta_freq: tT, mean_strategy_gap_pts: 100 * sumF / sumW, mean_ev_gap_bb: sumEv / sumEvW, range_ev: { gtow: s.range_ev, theta: n.eq && n.eq.range ? n.eq.range.ev / SCALE_PF : null }, theta_range_eq: n.eq && n.eq.range, worst: rows.slice(0, 10).map((r) => ({ h: r.h, gtow: r.gf, theta: r.tf, gtow_ev: r.gev, theta_ev: r.tev })) };
  }
  return rep;
}

// ---------------- postflop: river (and turn) root subtrees ----------------
function deriveBets(tree, prefix) {
  // Per player: bet % (facing nothing), raise % (facing a bet; % of the pot after calling) by raise level, and
  // all-in, as theta's per-street, per-player lists; cap = bets + raises per street. GTOW's library trees use other
  // raise sizes at deeper levels (turn: 33% / 55% first, then only all-in; river: OOP raises 33% first, 75% later),
  // so the raise list is given by level (theta's "L1 | L2 | ...", 2026-12-17; the last level repeats). --old-tree:
  // one list for every level (each player's first level), as theta could only build before raise levels.
  const P = { OOP: { bet: new Set(), raise: new Map(), a: false }, IP: { bet: new Set(), raise: new Map(), a: false } };
  let cap = 0;
  for (const [k, m] of Object.entries(tree)) {
    if (!k.startsWith(prefix) || m.not_served) continue;
    const line = k.slice(prefix.length).replace(/\|.*$/, '');
    const level = line.split('-').filter((c) => c && c[0] === 'R').length;
    const who = m.actor === 'BB' ? 'OOP' : 'IP';
    const facing = m.actions.some((a) => a.code === 'F');
    // A level exists where the player may raise (sized or all-in); a level with only an all-in has no sizes.
    if (facing && m.actions.some((a) => a.code[0] === 'R') && !P[who].raise.has(level)) P[who].raise.set(level, new Set());
    for (const a of m.actions) {
      if (['X', 'C', 'F'].includes(a.code)) continue;
      if (a.allin) { P[who].a = true; continue; }
      const pct = +(100 * a.pct).toFixed(2);
      if (!facing) P[who].bet.add(pct);
      else P[who].raise.get(level).add(pct);
    }
    cap = Math.max(cap, level + (m.actions.some((a) => a.code[0] === 'R') ? 1 : 0));
  }
  // GTOW rounds each amount (to about 0.05bb), so one size shows as 32.96 / 33.19 / 35.69% at different nodes: sizes
  // within 3 points are one size (their median); the tree diff then checks every node's amount within tolerance.
  const cluster = (set) => { const v = [...set].sort((x, y) => x - y), out = []; let g = [];
    for (const x of v) { if (g.length && x - g[0] > 3) { out.push(g[Math.floor(g.length / 2)]); g = []; } g.push(x); }
    if (g.length) out.push(g[Math.floor(g.length / 2)]); return out; };
  const list = (set, a) => { const c = cluster(set); return c.join(',') + (a ? (c.length ? ',a' : 'a') : ''); };
  const raises = (p) => {
    const lv = [...P[p].raise.keys()].sort((x, y) => x - y);
    if (!lv.length) return list(new Set(), P[p].a);
    if (OLD_TREE) return list(P[p].raise.get(lv[0]), P[p].a);
    // Levels 1..deepest; a level GTOW never shows for this player repeats the one before it.
    const out = [];
    for (let l = 1; l <= lv[lv.length - 1]; l++) out.push(P[p].raise.has(l) ? list(P[p].raise.get(l), P[p].a) : out.length ? out[out.length - 1] : list(P[p].raise.get(lv[0]), P[p].a));
    while (out.length > 1 && out[out.length - 1] === out[out.length - 2]) out.pop(); // the last level repeats anyway
    return out.join(' | ');
  };
  return { oop: { bet: list(P.OOP.bet, P.OOP.a), raise: raises('OOP') }, ip: { bet: list(P.IP.bet, P.IP.a), raise: raises('IP') }, cap };
}

function postflop(fx, name, street) {
  const rootName = street + ' root', root = fx.nodes[rootName];
  if (!root) return null;
  const board = root.board.replace(/\s/g, '');
  const pre = street === 'river' ? `${board} ${root.flop}|${root.turn}|` : street === 'turn' ? `${board} ${root.flop}|` : `${board} `; // tree keys: "<board> <flop>|<turn>|<river>"
  const b = deriveBets(fx.tree, pre);
  const stackBB = Math.min(...root.players.map((p) => p.behind));
  const oop = root.range.find((r) => r.oop_ip === 'OOP'), ip = root.range.find((r) => r.oop_ip === 'IP');
  let rvCap = 0;
  // --light: the first bet size and the first raise size of each list, plus all-in (turn and river below a flop).
  const light = (x) => { if (!flag('--light')) return x; const one = (l) => { const v = l.split(',').filter((t) => t && t !== 'a'); return (v.length ? v.slice(0, 1) : []).concat(l.split(',').includes('a') ? ['a'] : []).join(','); }; return { ...x, bet: one(x.bet), raise: x.raise.split('|').map((l) => one(l.trim())).join(' | ') }; };
  const bets = street === 'river' ? { oop: { river: b.oop }, ip: { river: b.ip } }
    : street === 'flop' ? (() => {
      const tr = fx.nodes['turn root'], rr = fx.nodes['river root'];
      const tv = deriveBets(fx.tree, `${tr.board.replace(/\s/g, '')} ${tr.flop}|`), rv = deriveBets(fx.tree, `${rr.board.replace(/\s/g, '')} ${rr.flop}|${rr.turn}|`);
      rvCap = Math.max(tv.cap, rv.cap);
      say(`note: below the flop, every turn uses the saved turn street's sizes and every river the saved river's (same % of the pot on every runout; GTOW picks river sizes per runout)${flag('--light') ? '; --light: one bet and one raise size per player plus all-in on the turn and river' : ''}`);
      let to = light(tv.oop), ti = light(tv.ip), ro = light(rv.oop), ri = light(rv.ip);
      // --lighter: on the turn and river, raises are all-in only and the BB never leads (GTOW's BB leads the turn
      // rarely: 2-17% on these boards).
      if (flag('--lighter')) { const ao = (x) => ({ ...x, raise: 'a' }); to = { ...ao(to), bet: to.bet }; ti = ao(ti); ro = ao(ro); ri = ao(ri); to.noDonk = ro.noDonk = true; }
      // --light also keeps, on the flop, only the c-bet size of the saved line (the BTN's most used) and the first
      // raise size, plus all-in: GTOW's other flop sizes are left out (a tree difference the diff reports).
      let fo = { ...b.oop }, fi = { ...b.ip };
      if (flag('--light')) {
        const cb = fx.nodes[Object.keys(fx.nodes).find((k) => k.startsWith('flop OOP vs c-bet'))];
        const pct = cb ? +(100 * fx.tree[`${board} X||`].actions.find((x) => 'X-' + x.code === cb.flop).pct).toFixed(2) : null;
        fi = light({ ...b.ip, bet: pct != null ? `${pct},a` : b.ip.bet }); fo = light(fo);
      }
      const dk = (x) => { const { noDonk, ...y } = x; return noDonk ? { ...y, donk: '' } : { ...y, donk: y.bet }; };
      return { oop: { flop: { ...fo, donk: fo.bet }, turn: dk(to), river: dk(ro) }, ip: { flop: fi, turn: ti, river: ri } };
    })()
    : (() => { const rr = fx.nodes['river root']; const rv = deriveBets(fx.tree, `${rr.board.replace(/\s/g, '')} ${rr.flop}|${rr.turn}|`); rvCap = rv.cap;
      // GTOW picks one river size per player per runout; only the saved river's menu is known, so it is used on every
      // river. The turn root's mix depends on it (results/k72_gtow_gap_2026-12-19: Ks7d2c4h BB checks 75.3 % with the
      // saved river's BB b20 everywhere, 85.5 % with b75 everywhere, 82.1 % with both, GTOW 82.7 %; EVs move 0.03bb).
      say('note: the river below each turn line uses the sizes of the saved river (same % of the pot); GTOW picks river sizes per runout and those were not read, so the turn root\'s frequencies are approximate (BB check 75 % to 86 % on Ks7d2c4h depending on the BB\'s river size alone: results/k72_gtow_gap_2026-12-19); compare EVs, not exact mixes');
      return { oop: { turn: { ...b.oop, donk: b.oop.bet }, river: { ...rv.oop, donk: rv.oop.bet } }, ip: { turn: b.ip, river: rv.ip } }; })();
  if (GTOW_ROUND) for (const side of ['oop', 'ip']) for (const st of ['flop', 'turn']) if (bets[side][st]) bets[side][st] = roundStreet(bets[side][st]);
  // Rivers below a turn or flop solve: the saved river's menu (bets), the preset, or rules read from GTO Wizard.
  // A river root with --river-menus preset: the preset's river menus for the root's SPR instead of GTOW's (a tree
  // that differs on purpose: compare with --force to measure the preset).
  if (street === 'river' && RIVER_MENUS === 'preset') say('river root on tree_preset gtow_library (its menus, not GTOW\'s): compare with --force');
  const riverMenus = street === 'river' ? (RIVER_MENUS === 'preset' ? { tree_preset: 'gtow_library' } : {}) : RIVER_MENUS === 'preset' ? { tree_preset: 'gtow_library' }
    : RIVER_MENUS === 'saved' ? {} : { runout_bets: { file: path.resolve(RIVER_MENUS) } };
  if (street !== 'river' && RIVER_MENUS !== 'saved') say(`rivers below: ${RIVER_MENUS === 'preset' ? 'tree_preset gtow_library (river sizes by SPR)' : 'runout_bets ' + RIVER_MENUS}`);
  // theta's own save (.theta): a .cfr of a tree with caps (the min-raise rule) does not load back (2026-12-17: the
  // .cfr reader rebuilds the tree without the caps); --old-tree keeps the .cfr of the first comparison.
  const cfr = path.join(OUT || '.', `${name.replace(/\.json$/, '')}_${street}.${OLD_TREE ? 'cfr' : 'theta'}`);
  // GTO Wizard's postflop solutions leave the folded players' cards random: bunching off, said outright.
  const req = { bunching: 'none', board, pot: Math.round(root.pot * SCALE_POST), stack: Math.round(stackBB * SCALE_POST), oop_range: { combos: oop.range }, ip_range: { combos: ip.range }, ...(street === 'river' && RIVER_MENUS === 'preset' ? {} : { bets }), cap: opt('--cap', null) != null ? +opt('--cap') : Math.max(b.cap, rvCap, 1),
    accuracy: +opt('--accuracy', street === 'river' ? 0.05 : street === 'turn' ? 0.2 : 0.3), max_iterations: 5000, ...(flag('--solve-only') ? {} : { save: cfr }), cache: false,
    // No-limit's min-raise (a raise is at least the bet or raise it faces), as GTOW builds it: theta's plain trees
    // (Pio's) do not enforce it; the caps' min_bet of one chip turns it on (BB facing b10.6 raises to 21.2, not 20.5).
    ...(OLD_TREE ? {} : { caps: { min_bet: 1 } }),
    // GTOW's all-in threshold (its trees' allin_threshold 65): a bet or raise putting in at least 65% of the chips
    // behind becomes all-in. Measured on the six library turns (kept up to 63.6%, dropped from 65.5%); the library's
    // river menus keep bigger raises (a 90% re-raise on Ks7d2c), so the river has none.
    ...(OLD_TREE || street === 'river' ? {} : { allin_commit: street === 'flop' ? { flop: 0.65, turn: 0.65 } : { turn: 0.65 } }),
    ...(opt('--memory-mb', null) != null ? { memory_mb: +opt('--memory-mb') } : {}),
    ...riverMenus, ...(GTOW_ROUND ? { chip_unit: 5 } : {}),
    // --storage compact: 8-bit river regrets, no sums (postflop_solve's storage; results/speed_pass_2026-12-17).
    ...(opt('--storage', null) != null ? { storage: opt('--storage') } : {}) };
  say(`\n== ${name} ${street} root: board ${board}, pot ${root.pot}bb, ${stackBB}bb behind (chips: 1bb = ${SCALE_POST})`);
  say(`theta bets: ${JSON.stringify(bets)} cap ${req.cap}`);
  if (flag('--estimate')) { const e = theta('postflop_solve', { ...req, estimate_only: true }); say(`estimate: ${JSON.stringify(e).slice(0, 400)}`); return { fixture: name, street, estimate: e }; }
  const t0 = Date.now();
  // --reuse: read an earlier solve's save in --out instead of solving again (same settings).
  const res = flag('--reuse') && fs.existsSync(cfr) ? (say(`(--reuse: reading ${cfr})`), { iterations: NaN, exploitability_pct: NaN }) : theta('postflop_solve', req);
  say(`theta solved: ${res.iterations} iterations, exploitability ${res.exploitability_pct.toFixed(3)}% of the pot, ${((Date.now() - t0) / 1000).toFixed(1)} s`);
  // --solve-only: the solve's size and time, no node reads (measurements: results/raise_levels_2026-12-17/).
  if (flag('--solve-only')) { const t = res.tree || {}, e = res.run?.estimate || {}; say(`size: ${t.nodes} nodes, estimate ${(e.memory_bytes / 2 ** 20).toFixed(0)} MB (isomorphic ${t.isomorphic}), theta's tree ${t.memory_mb} MB`); return { fixture: name, street, iterations: res.iterations, exploitability_pct: res.exploitability_pct, seconds: (Date.now() - t0) / 1000, nodes: t.nodes, estimate_mb: e.memory_bytes / 2 ** 20, tree_mb: t.memory_mb }; }
  // walk GTOW's saved nodes of this street, mapping GTOW codes to theta tokens
  const node = (toks, hands) => theta('postflop_node', { file: cfr, line: toks.join(', '), hands });
  const diffs = [], pairs = [], badLines = new Set(), freqAt = {};
  const bad = (ra, msg) => { diffs.push(msg); badLines.add(ra); };
  const keys = Object.keys(fx.tree).filter((k) => k.startsWith(pre)).sort((a, b) => a.length - b.length);
  const tokFor = {}; tokFor[''] = [];
  for (const k of keys) {
    const ra = k.slice(pre.length).replace(/\|.*$/, ''); const gm = fx.tree[k]; // turn spot: keys "<flop>|<turn>|<river>"
    if ((street === 'turn' || street === 'flop') && k.slice(pre.length).split('|')[1]) continue; // nodes of later streets: not this solve's street
    if (gm.not_served) { say(`  (${ra}: GTOW serves no data here, a line its solution never reaches: not compared)`); continue; }
    if (!(ra in tokFor)) { diffs.push(`${ra}: parent not mapped`); continue; }
    const tn = node(tokFor[ra], false);
    if (tn.type !== 'decision') { diffs.push(`${ra || 'root'}: theta has no decision here (${tn.type})`); continue; }
    const streetBase = 0; // only the spot's first street is walked: theta's `to` = chips put in on it
    const used = new Set(), rows = [];
    // Sized actions: GTOW sizes that theta has (within the rounding tolerance) are paired first, so a theta tree with
    // fewer sizes (--light) pairs its size with the same GTOW size; the rest pair with the nearest unused one.
    const sized = (x) => (x.action === 'bet' || x.action === 'raise') && !x.allin;
    const exact = new Map();
    for (const a of gm.actions) {
      if (['F', 'X', 'C'].includes(a.code) || a.allin) continue;
      const i = tn.actions.findIndex((x, k) => sized(x) && ![...exact.values()].includes(k) && sameSize((x.to - streetBase) / SCALE_POST, a.size));
      if (i >= 0) exact.set(a, i);
    }
    for (const a of gm.actions) {
      let j = -1;
      if (a.code === 'F') j = tn.actions.findIndex((x) => x.action === 'fold');
      else if (a.code === 'X') j = tn.actions.findIndex((x) => x.action === 'check');
      else if (a.code === 'C') j = tn.actions.findIndex((x) => x.action === 'call');
      else if (a.allin) j = tn.actions.findIndex((x) => x.allin);
      else if (exact.has(a)) j = exact.get(a);
      else { let best = 1e18; tn.actions.forEach((x, i) => { if (sized(x) && !used.has(i) && ![...exact.values()].includes(i)) { const d = Math.abs((x.to - streetBase) / SCALE_POST - a.size); if (d < best) { best = d; j = i; } } }); }
      if (j < 0) { bad(ra ? ra + '-' + a.code : a.code, `${ra || 'root'} (${gm.actor}): GTOW ${a.code} ${a.size}bb has no theta action`); continue; }
      used.add(j);
      const x = tn.actions[j];
      if (x.to != null && !a.allin && !['X', 'C', 'F'].includes(a.code)) {
        const ts = (x.to - streetBase) / SCALE_POST;
        if (!sameSize(ts, a.size)) bad(ra ? ra + '-' + a.code : a.code, `${ra || 'root'} (${gm.actor}): GTOW ${a.code} = ${a.size}bb vs theta ${x.token} = ${ts.toFixed(2)}bb`);
        rows.push(`${a.code}~${x.token}(${ts.toFixed(2)})`);
      } else rows.push(`${a.code}~${x.token}`);
      if (!a.end && a.code !== 'F' && a.code !== 'C') { const key = ra ? ra + '-' + a.code : a.code; tokFor[key] = [...tokFor[ra], x.token]; }
    }
    tn.actions.forEach((x, i) => { if (!used.has(i)) bad(ra, `${ra || 'root'} (${gm.actor}): theta has an extra action ${x.label}`); });
    // Action totals at every decision of the saved street where GTOW's tree kept them (turnTree's menus carry `freq`),
    // paired with theta's (same pairing as the numbers below): the suite's look at nodes with no saved hands.
    if (gm.actions.every((a) => a.freq != null)) {
      const tf = gm.actions.map((a) => { const t = rows.find((r) => r.startsWith(a.code + '~')); const tok = t ? t.split('~')[1].replace(/\(.*$/, '') : null; const k = tn.actions.findIndex((x) => x.token === tok); return k >= 0 && tn.actions[k].frequency != null ? 100 * tn.actions[k].frequency : null; });
      freqAt[ra] = { actor: gm.actor, codes: gm.actions.map((a) => a.code), gtow: gm.actions.map((a) => a.freq), theta: tf };
    }
    pairs.push({ ra, gm, tokens: tokFor[ra], map: rows });
  }
  say(diffs.length ? `TREE DIFF (${diffs.length}):\n  ` + diffs.join('\n  ') : `tree: same (${pairs.length} decisions on GTOW's saved lines: actions and sizes within ${TOL_BB}bb / ${100 * TOL_REL}%)`);
  const rep = { fixture: name, street, tree_same: !diffs.length, tree_diff: diffs, solve: { iterations: res.iterations, exploitability_pct: res.exploitability_pct, bets, cap: req.cap }, nodes: {}, freq_at: freqAt };
  if (diffs.length && !FORCE) { say('numbers not compared (tree differs)'); return rep; }
  if (diffs.length) say('(--force: comparing anyway)');
  // numbers per saved node
  for (const p of pairs) {
    const gname = street !== 'flop' ? (p.ra ? `${street} ${p.ra}` : rootName)
      : p.ra === '' ? rootName : p.ra === 'X' ? 'flop IP after check' : `flop OOP vs c-bet ${p.ra.slice(2)}`;
    const g = fx.nodes[gname]; if (!g) continue;
    const under = [...badLines].find((b) => p.ra === b || p.ra.startsWith(b + '-'));
    if (under !== undefined) { say(`\n${gname}: not compared (at or below the differing node "${under}")`); rep.nodes[gname] = { skipped: 'tree differs at ' + under }; continue; }
    const tn = node(p.tokens, true);
    const inv = tn.invested;
    // GTOW's EQR pot from GTOW's node (2026-12-17; GTOW's range totals on all 148 turn / river nodes): the street's
    // starting pot + the player's chips on this street + his chips on it at his latest decision (the current one for
    // the player to act: facing a bet, his chips once more; a re-raiser: his chips before the re-raise). The line is
    // replayed from the node's name (BB acts first postflop). theta reports its own P (eqr_pot); the EQR check below
    // requires the two to be equal.
    const street0 = g.pot - g.players.reduce((t, x) => t + x.in_pot, 0);
    const own = (pos) => g.players.find((x) => x.pos === pos).in_pot;
    const decided = { BB: 0, BTN: 0 };
    { const c = { BB: 0, BTN: 0 }, order = ['BB', 'BTN'], acts = p.ra ? p.ra.split('-') : [];
      acts.forEach((a, k) => { const who = order[k % 2]; decided[who] = c[who]; if (a[0] === 'R' && Number.isFinite(+a.slice(1))) c[who] = +a.slice(1); else if (a[0] === 'R') c[who] = own(who); else if (a === 'C') c[who] = Math.max(c.BB, c.BTN); });
      decided[g.actor] = own(g.actor); }
    const gPot = (pos) => street0 + own(pos) + decided[pos];
    // theta per class strategy of the actor (weights = the actor's range at the node)
    const tw = {}; for (const h of tn.hands || []) { const c = clsOf(h.hand); const w = h.weight; (tw[c] ||= { w: 0, f: g.actions.map(() => 0) }); tw[c].w += w; }
    const order = g.actions.map((a) => { const t = p.map.find((s) => s.startsWith(a.code + '~')); const tok = t ? t.split('~')[1].replace(/\(.*$/, '') : null; return tn.actions.findIndex((x) => x.token === tok); });
    for (const h of tn.hands || []) { const c = clsOf(h.hand); order.forEach((k, i) => { if (k >= 0) tw[c].f[i] += h.weight * h.strategy[k]; }); }
    let sW = 0, sD = 0;
    const gFreq = g.actions.map((a) => a.freq), tFreq = order.map((k) => (k >= 0 ? 100 * tn.actions[k].frequency : null));
    for (const [h, gs] of Object.entries(g.strategy)) { const t = tw[h]; if (!t || !(t.w > 0)) continue; const w = g.range.find((r) => r.pos === g.actor).classes[h].w; const d = gs.f.reduce((a, x, i) => a + Math.abs(x - (100 * t.f[i]) / t.w), 0) / 2; sW += w; sD += w * d; }
    // per player EV (pot share), EQ, EQR: ranges and per class (weights = each player's range at the node)
    const pl = {};
    for (const side of ['oop', 'ip']) {
      const pos = side === 'oop' ? 'BB' : 'BTN';
      const gp = g.range.find((r) => r.pos === pos), tp = tn.players[side];
      const I = (inv[side] || 0) / SCALE_POST;
      const P = tn.eqr_pot?.[side] != null ? tn.eqr_pot[side] / SCALE_POST : NaN, Pg = gPot(pos);
      // theta's P follows the same rule on theta's tree: equal to GTOW's up to GTOW's rounding of the bet amounts
      // (the tree diff's 0.05bb per size; a deep line has up to four sizes).
      if (!(Math.abs(P - Pg) <= Math.max(0.011, Math.min(0.25, 0.005 * Pg)))) eqrFail(`${gname} ${pos}: EQR pot theta ${P} vs GTOW ${Pg}`);
      // GTOW's own EQR must be its EV / (EQ x P) (where GTOW's EQ is not 0), up to the rounding of the saved EV and EQ
      // (4 decimals: half a unit each, which matters for hands with almost no equity).
      const defOk = (ev, eq, eqr, what) => {
        if (!(eq > 1e-9) || ev == null || eqr == null) return;
        const want = ev / (eq * Pg);
        const tol = 0.001 + 5e-5 / (eq * Pg) + Math.abs(want) * 5e-5 / eq + 5e-5;
        if (Math.abs(want - eqr) > tol) eqrFail(`${gname} ${pos} ${what}: GTOW EQR ${eqr.toFixed(4)} but EV / (EQ x P) = ${want.toFixed(4)} (EV ${ev}, EQ ${eq}, P ${Pg})`); else eqrChecked++;
      };
      defOk(gp.ev, gp.eq, gp.eqr, 'range');
      let w = 0, dEv = 0, dEq = 0, dEqr = 0, nEqr = 0;
      const tcl = {};
      tp.range.forEach((r, i) => { if (!(r > 0)) return; const c = CLS[i]; (tcl[c] ||= { w: 0, ev: 0, eq: 0 }); tcl[c].w += r; tcl[c].ev += r * (tp.hand_ev[i] / SCALE_POST + I); tcl[c].eq += r * tp.hand_equity[i]; });
      for (const [h, gc] of Object.entries(gp.classes)) {
        const t = tcl[h]; if (!t || !(t.w > 0)) continue;
        const tev = t.ev / t.w, teq = t.eq / t.w;
        w += gc.w; dEv += gc.w * Math.abs(tev - gc.ev); dEq += gc.w * Math.abs(teq - gc.eq);
        // theta's own class EQR, no conversion. The fixture's class EQR is not GTOW's: the collector (gtow_ref.js)
        // computed it as EV / (EQ x the whole pot), so GTOW's class EQR is rebuilt from its class EV and EQ with P.
        const teqr = tp.class_values?.[h]?.eqr;
        if (teqr != null && gc.eq > 0.02) { dEqr += gc.w * Math.abs(teqr - gc.ev / (gc.eq * Pg)); nEqr += gc.w; }
      }
      const tv = tp.values || {};
      const tev = tv.ev != null ? tv.ev / SCALE_POST + I : null;
      pl[side] = { pos, eqr_pot: { theta: P, gtow: Pg }, whole_pot: tn.pot / SCALE_POST, gtow: { ev: gp.ev, eq: gp.eq, eqr: gp.eqr }, theta: { ev: tev, eq: tv.eq, eqr: tv.eqr }, class_gaps: { ev_bb: dEv / w, eq_pts: (100 * dEq) / w, eqr_pts: nEqr ? (100 * dEqr) / nEqr : null } };
      // per combo where GTOW saved it (roots)
      if (gp.hand_ev) {
        let W = 0, e1 = 0, e2 = 0, e3 = 0, n3 = 0, eq0 = 0;
        gp.range.forEach((r, i) => {
          if (!(r > 0)) return;
          defOk(gp.hand_ev[i], gp.hand_eq[i], gp.hand_eqr[i], COMBOS[i]);
          if (!(tp.range[i] > 0)) return;
          W += r; e1 += r * Math.abs(tp.hand_ev[i] / SCALE_POST + I - gp.hand_ev[i]); e2 += r * Math.abs(tp.hand_equity[i] - gp.hand_eq[i]);
          const te = tp.hand_eqr?.[i];
          // EQ 0: theta has no EQR (null), GTOW sends 0. Same answer.
          const tEq0 = !(tp.hand_equity[i] > 0), gEq0 = !(gp.hand_eq[i] > 0);
          if (te != null && tEq0) eqrFail(`${gname} ${pos} ${COMBOS[i]}: theta EQR ${te} with EQ 0 (must be null)`);
          if (te == null && !tEq0 && tp.hand_ev[i] != null) eqrFail(`${gname} ${pos} ${COMBOS[i]}: theta EQR null with EQ ${tp.hand_equity[i]}`);
          if (te == null || gEq0) { if (te == null && gEq0 && !gp.hand_eqr[i]) eq0++; return; }
          if (tp.hand_equity[i] > 0.02 && gp.hand_eq[i] > 0.02) { e3 += r * Math.abs(te - gp.hand_eqr[i]); n3 += r; }
        });
        pl[side].combo_gaps = { ev_bb: e1 / W, eq_pts: (100 * e2) / W, eqr_pts: n3 ? (100 * e3) / n3 : null, eq0_combos: eq0 };
      }
      const rangeGap = tv.eqr != null && gp.eqr != null ? 100 * Math.abs(tv.eqr - gp.eqr) : null;
      pl[side].range_eqr_gap_pts = rangeGap;
      eqrRows.push({ fixture: name, street, node: gname, pos, off_path: false, P, Pg, whole_pot: tn.pot / SCALE_POST, gtow: gp.eqr, theta: tv.eqr, gap_pts: rangeGap, eq_gap_pts: tv.eq != null ? 100 * Math.abs(tv.eq - gp.eq) : null });
    }
    const reachC = g.range.find((r) => r.pos === g.actor).combos, offPath = reachC < 1;
    say(`\n${gname} (${g.actor} to act, pot ${g.pot}bb, ${reachC.toFixed(1)} combos reach it${offPath ? ': OFF-PATH, strategies there are arbitrary' : ''}): GTOW vs theta, % of the time`);
    say('  ' + g.actions.map((a, i) => `${a.code} ${gFreq[i].toFixed(1)} vs ${tFreq[i] == null ? '-' : tFreq[i].toFixed(1)}`).join('   '));
    say(`  per class: mean |strategy gap| ${(sD / sW).toFixed(2)} points (actor's range weights)`);
    for (const side of ['oop', 'ip']) {
      const x = pl[side];
      say(`  ${x.pos.padEnd(3)} range  EV ${f2(x.gtow.ev)} vs ${f2(x.theta.ev)} bb   EQ ${(100 * x.gtow.eq).toFixed(1)} vs ${x.theta.eq == null ? '-' : (100 * x.theta.eq).toFixed(1)}%   EQR ${(100 * x.gtow.eqr).toFixed(1)} vs ${x.theta.eqr == null ? '-' : (100 * x.theta.eqr).toFixed(1)}% (P ${x.eqr_pot.theta.toFixed(2)}${Math.abs(x.whole_pot - x.eqr_pot.theta) > 1e-9 ? `, whole pot ${x.whole_pot.toFixed(1)}` : ''})   class gaps: EV ${x.class_gaps.ev_bb.toFixed(3)}bb EQ ${x.class_gaps.eq_pts.toFixed(2)}pt EQR ${x.class_gaps.eqr_pts == null ? '-' : x.class_gaps.eqr_pts.toFixed(1) + 'pt'}` + (x.combo_gaps ? `   combo gaps: EV ${x.combo_gaps.ev_bb.toFixed(3)}bb EQ ${x.combo_gaps.eq_pts.toFixed(2)}pt EQR ${x.combo_gaps.eqr_pts == null ? '-' : x.combo_gaps.eqr_pts.toFixed(1) + 'pt'}` : ''));
    }
    for (const r of eqrRows) if (r.node === gname && r.fixture === name && r.street === street) r.off_path = offPath;
    rep.nodes[gname] = { combos: reachC, off_path: offPath, gtow_freq: gFreq, theta_freq: tFreq, class_strategy_gap_pts: sD / sW, players: pl };
  }
  return rep;
}

const report = [];
for (const f of files) {
  const fx = JSON.parse(fs.readFileSync(f, 'utf8'));
  const name = path.basename(f);
  if (fx.meta.street === 'preflop' && fx.meta.players === 2) report.push(pushfold(fx, name));
  else if (fx.meta.street === 'postflop') {
    if (!flag('--no-river')) report.push(postflop(fx, name, 'river'));
    if (flag('--turn')) report.push(postflop(fx, name, 'turn'));
    if (flag('--flop')) report.push(postflop(fx, name, 'flop'));
  } else { say(`\n== ${name}: ${fx.meta.players}-handed preflop tree: needs a full theta preflop solve of GTOW's tree (later; README "Later")`); report.push({ fixture: name, later: true }); }
}
if (eqrRows.length || eqrFails.length) {
  const on = eqrRows.filter((r) => !r.off_path && r.gap_pts != null);
  const gaps = on.map((r) => r.gap_pts).sort((a, b) => a - b);
  say(`\n== EQR check: theta's EQR (GTO Wizard's pot P) vs GTOW's, ${eqrRows.length} range EQRs at ${new Set(eqrRows.map((r) => `${r.fixture} ${r.street} ${r.node}`)).size} nodes`);
  const eq0 = report.flatMap((r) => Object.values(r.nodes || {})).flatMap((n) => Object.values(n.players || {})).reduce((t, x) => t + (x.combo_gaps?.eq0_combos || 0), 0);
  say(`  P: theta's eqr_pot vs GTOW's pot rule on every node and player; GTOW's EQR = its EV / (EQ x P) on ${eqrChecked} range totals and combos; ${eq0} EQ-0 combos: theta null = GTOW 0`);
  if (gaps.length) say(`  range EQR gap theta vs GTOW (on-path nodes, ${gaps.length}): median ${gaps[gaps.length >> 1].toFixed(2)} pts, max ${gaps[gaps.length - 1].toFixed(2)} pts`);
  // Where the two solvers bring the same range to the node (range EQ within 1 point), the EQR gap is solver noise only;
  // elsewhere (rare deep raise lines, where the strategies before them differ) the ranges themselves differ.
  const same = on.filter((r) => r.eq_gap_pts != null && r.eq_gap_pts <= 1).map((r) => r.gap_pts).sort((a, b) => a - b);
  const facing = on.filter((r) => r.eq_gap_pts != null && r.eq_gap_pts <= 1 && Math.abs(r.Pg - r.whole_pot) > 0.011).map((r) => r.gap_pts).sort((a, b) => a - b);
  if (same.length) say(`  same range at the node (EQ within 1 pt, ${same.length}): median ${same[same.length >> 1].toFixed(2)} pts, max ${same[same.length - 1].toFixed(2)} pts; of them where P is not the whole pot (a bet outstanding, ${facing.length}): median ${facing.length ? facing[facing.length >> 1].toFixed(2) : '-'} pts, max ${facing.length ? facing[facing.length - 1].toFixed(2) : '-'} pts`);
  report.push({ eqr_check: { failures: eqrFails, definition_checks: eqrChecked, ranges: eqrRows } });
  if (eqrFails.length) { say(`EQR CHECK FAILED (${eqrFails.length}):\n  ` + eqrFails.slice(0, 30).join('\n  ')); process.exitCode = 1; } else say('EQR CHECK: pass');
}
if (OUT) {
  fs.mkdirSync(OUT, { recursive: true });
  fs.writeFileSync(path.join(OUT, 'compare_gtow.txt'), lines.join('\n') + '\n');
  fs.writeFileSync(path.join(OUT, 'compare_gtow.json'), JSON.stringify(report, null, 1));
}
