// The other kinds of game both programs have: a river with tournament prizes, a three-player river, push or fold.
// GTOpen by its server's API (started here from its own folder, on this machine only), Theta by `theta call`.
//   node extras.mjs --server PATH/gto-server --cwd GTOPEN_FOLDER --theta PATH/theta --out FILE
import { spawn, execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { SPOTS } from './spots.mjs';
const opt = {}; for (let i = 2; i < process.argv.length; i += 2) opt[process.argv[i].slice(2)] = process.argv[i + 1];
const PORT = 3791, base = `http://127.0.0.1:${PORT}`, out = {};
const server = spawn(opt.server, [], { cwd: opt.cwd, env: { ...process.env, PORT: String(PORT) }, stdio: 'ignore' });
const wait = ms => new Promise(r => setTimeout(r, ms));
const ask = async (p, body) => { const r = await fetch(base + p, body && { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }), t = await r.text(); if (!r.ok) throw new Error(`${p}: ${t}`); return JSON.parse(t); };
const theta = (op, a) => JSON.parse(execFileSync(opt.theta, ['--json', 'call', op, JSON.stringify(a)], { encoding: 'utf8', maxBuffer: 1 << 28 }));
const done = async p => { for (;;) { const s = await ask(p); if (s.state !== 'running') { if (s.state !== 'done') throw new Error(`${p} ${s.state} ${s.error ?? ''}`); return s; } await wait(50); } };
try {
  for (let i = 0; ; i++) { try { await ask('/api/version'); break; } catch (e) { if (i > 100) throw e; await wait(100); } }

  // 1. river with prizes: 34 bb behind each, 12 bb in the pot, a third player with 25 bb elsewhere, prizes 50/30/20
  const s = SPOTS.river_srp, icm = { payouts: [50, 30, 20] }, size = { bet: '33,75,125,a', raise: '60,a', donk: '' };
  await ask('/api/spot', { board: s.board, range_oop: s.oop, range_ip: s.ip, starting_pot: 12, effective_stack: 34, oop: [size, size, size], ip: [size, size, size], allin_threshold: 100, max_raises: 10, icm: { ...icm, others: [25] } });
  await ask('/api/solve', { max_iterations: 20000, target_exploit_pct: 0.01 }); const gi = await done('/api/status'), gn = await ask('/api/node', { path: [] });
  const ti = theta('postflop_solve', { board: s.board, pot: 12, stack: 34, oop_range: s.oop, ip_range: s.ip, bets: { river: { bet: size.bet, raise: size.raise, donk: '' } }, cap: 10, chip_unit: 0.0001, bunching: 'none', device: 'cpu', cache: false,
    accuracy: 0.002, accuracy_of: 'mean gain', max_iterations: 20000, equity: { model: 'icm', payouts: icm.payouts }, table: { stacks: [34, 34], other_stacks: [25] }, hands: true });
  out.icm_river = { gtopen: { gap_pct: gi.exploit_pct, iterations: gi.iteration, actions: gn.actions, players: gn.players.map(p => { const h = p.hands.filter(x => x.reach * x.valid > 0), w = h.reduce((a, x) => a + x.reach * x.valid, 0);
      return { ev: h.reduce((a, x) => a + x.reach * x.valid * x.ev, 0) / w, freq: h[0].strategy?.map((_, k) => 100 * h.reduce((a, x) => a + x.reach * x.valid * x.strategy[k], 0) / w) }; }) },
    theta: { ...ti, run: { iterations: ti.iterations }, root: { ...ti.root, hands: undefined, players: undefined } } };

  // 2. three-player river, 9 bb in the pot, 20 bb behind each, bets 50 % and all-in, raises all-in
  const three = ['22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+', '55+,A8s+,KTs+,QTs+,JTs,T9s,AJo+,KQo', '22+,A5s+,K9s+,Q9s+,J9s+,T9s,98s,AJo+,KQo'];
  await ask('/api/mw/spot', { board: 'Qh9c5d2s7h', ranges: three, starting_pot: 9, stacks: [20, 20, 20], sizes: ['', '', '50,a'].map(bet => ({ bet, raise: bet ? 'a' : '' })), allin_threshold: 100, max_raises: 10 });
  await ask('/api/mw/solve', { max_iterations: 20000, target_exploit_pct: 0.02, engine: 'cpu' }); const gm = await done('/api/mw/status'), gmn = await ask('/api/mw/node', { path: [] });
  const tm = theta('postflop_solve_multiway', { board: 'Qh9c5d2s7h', pot: 9, players: three.map((range, i) => ({ name: 'ABC'[i], stack: 20, range })), bets: { bet: [50], raise: [], allin: true }, cap: 10, iterations: 20000, target_exploitability: 0.02, device: 'cpu', bunching: 'none', cache: false });
  out.three_river = { gtopen: { status: { ...gm, history: undefined }, actions: gmn.actions, players: gmn.players.map(p => { const h = p.hands.filter(x => x.reach * x.valid > 0), w = h.reduce((a, x) => a + x.reach * x.valid, 0);
    return { ev: h.reduce((a, x) => a + x.reach * x.valid * x.ev, 0) / w, freq: h[0].strategy?.map((_, k) => 100 * h.reduce((a, x) => a + x.reach * x.valid * x.strategy[k], 0) / w) }; }) }, theta: tm };

  // 3. push or fold, 10 bb each, blinds 0.5/1, no ante: chips, then prizes 50/30/20 with a third player of 10 bb waiting
  for (const [name, prizes] of [['push_fold_chips', null], ['push_fold_icm', { payouts: [50, 30, 20], field: [10] }]]) {
    await ask('/api/preflop/spot', { positions: ['SB', 'BB'], stack: 10, posts: [0.5, 1], ante: 0, limp: false, open_raises: [], raise_mults: [], max_raises: 1, add_allin: true, card_removal: true, ...(prizes ? { icm: prizes } : {}) });
    await ask('/api/preflop/solve', { iterations: 20000, target_gap: 0.0000001, check_every: 100 }); const st = await done('/api/preflop/status');
    const share = async (path, kind) => 100 * (await ask('/api/preflop/node', { path })).actions.find(a => a.kind === kind).freq;
    const t = theta('nash', { stacks: [10, 10], big_blind: 1, small_blind: 0.5, ante: 0, tree: { type: 'push_fold' }, iterations: 20000, equity: prizes ? { model: 'mtt_icm', payouts: prizes.payouts, other_stacks: prizes.field } : { model: 'chip_ev' }, cache: false });
    const f = (p, a) => 100 * t.nodes.find(n => n.path === p).actions.find(x => x.action === a).frequency;
    out[name] = { gtopen: { push: await share([], 'jam'), call: await share([1], 'call'), status: { ...st, history: undefined } }, theta: { push: f('[]', 'R10'), call: f('[R10]', 'C9'), ev: t.ev, exploitability: t.exploitability } };
  }
} catch (e) { console.error(e.message.slice(0, 700)); } finally { server.kill(); writeFileSync(opt.out, JSON.stringify(out)); }
for (const [k, v] of Object.entries(out)) console.log(k, JSON.stringify(v).slice(0, 1500));
