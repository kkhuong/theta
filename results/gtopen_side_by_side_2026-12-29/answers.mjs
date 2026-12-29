// The same spot in both programs: are the trees the same node by node, and are the answers?
//   node answers.mjs --gtopen PATH/solve-cli --theta PATH/theta-website --out FILE [--target 0.1] [--judge 1|0|gtopen|theta] [--cards N] spot ...
// --cards N: at every deal follow only N cards, spread over the deck (big flops); such a walk cannot be judged.
// --judge gtopen / theta: one direction only, passed on decision by decision, for trees too big to hold as text.
// Judge: each program's whole strategy is measured by the OTHER program.
//  - GTOpen's in Theta: written into every decision (set_strategy), then Theta's exact best response (calc_results).
//  - Theta's in GTOpen: one player held to it (set_strategy locks), GTOpen solves the other one against it to 0.001% of
//    the pot; what the held player then still gets is what the strategy guarantees. Both players in turn.
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { SPOTS } from './spots.mjs';
import { gtopen, gtopenSetup, theta, thetaCall } from './programs.mjs';

const args = process.argv.slice(2), opt = { target: 0.1, judge: 1 }, names = [];
while (args.length) { const a = args.shift(); if (a.startsWith('--')) opt[a.slice(2)] = args.shift(); else names.push(a); }
const num = (rows, label) => { const l = rows.find(x => x.trim().toLowerCase().startsWith(label.toLowerCase())); return l ? parseFloat(l.slice(l.indexOf(':') + 1)) : NaN; };
const row = l => l.trim().split(/\s+/).map(Number);
/** children: [{id, type}] from show_children of either program */
const kids = out => out.flatMap((l, i) => (/^r:0\S*$/.test(l.trim()) ? [{ id: l.trim(), type: out[i + 1].trim() }] : []));
const close = (a, b) => { // two ids with bet amounts at most 0.02 chips apart
  const x = a.split(':'), y = b.split(':');
  return x.length === y.length && x.every((s, i) => s === y[i] || (s[0] === 'b' && y[i][0] === 'b' && Math.abs(s.slice(1) - y[i].slice(1)) <= 0.02)); };

for (const name of names) {
  const s = SPOTS[name], t0 = Date.now(), say = m => console.error(`${name} ${((Date.now() - t0) / 1000).toFixed(0)}s: ${m}`);
  const g = gtopen(opt.gtopen), t = theta(opt.theta); await t.start();
  const upi = async cs => (await t.call('upi', { handle: 'x', commands: cs })).replies.map(r => {
    if (r.reply.startsWith('ERROR')) throw new Error(`Theta ${r.command.slice(0, 80)}: ${r.reply.slice(0, 200)}`);
    return r.reply.split('\n'); });
  const many = cs => Promise.all(cs.map(c => c)).then(async l => { const out = []; for (const c of l) out.push(await g.ask(c)); return out; });
  for (const c of gtopenSetup(s, opt.target)) await g.ask(c);
  await g.ask('go'); await g.ask('wait_for_solver');
  const gRes = await g.ask('calc_results');
  const tRun = await t.call('postflop_solve', thetaCall(s, +opt.target, { handle: 'x' }));
  say('both solved');
  const order = (await g.ask('show_hand_order'))[0].trim(), [tOrder] = await upi(['show_hand_order']);
  if (order !== tOrder[0].trim()) throw new Error('not the same order of hands');
  const hands = order.split(' ');

  // 1. the trees, node by node, chance cards included (Theta reads a suit twin through its twin; GTOpen too)
  const decisions = [], diffs = []; let nodes = 0, level = [['r:0', 'r:0']];
  while (level.length) {
    const next = [];
    for (let i = 0; i < level.length; i += 2000) {
      const part = level.slice(i, i + 2000), a = await many(part.map(p => `show_children ${p[0]}`)), b = await upi(part.map(p => `show_children ${p[1]}`));
      part.forEach((p, j) => {
        const x = kids(a[j]), y = kids(b[j]); nodes += x.length;
        if (x.length !== y.length || x.some(k => !y.some(m => close(k.id, m.id)))) { diffs.push([p[0], x.map(k => k.id), y.map(k => k.id)]); return; }
        const card = x.length > 0 && !/:(c|f|b[\d.]+)$/.test(x[0].id);
        if (x.length && !card) {
          if (x.some((k, n) => !close(k.id, y[n].id))) p.push(x.map(k => y.findIndex(m => close(k.id, m.id)))); // same actions, another order
          decisions.push(p);
        }
        const follow = card && opt.cards ? x.filter((_, n) => n % Math.ceil(x.length / opt.cards) === 0) : x;
        for (const k of follow) if (!k.type.startsWith('END')) next.push([k.id, y.find(m => close(k.id, m.id)).id]);
      });
    }
    level = next;
  }
  say(`${nodes + 1} nodes, ${decisions.length} decisions, ${diffs.length} differ`);

  // 2. values: the whole ranges and every hand
  const readG = async () => { const o = []; for (const p of ['OOP', 'IP']) { const [e, m] = await g.ask(`calc_ev ${p} r:0`), [r] = await g.ask(`show_range ${p} r:0`); o.push({ ev: row(e), w: row(m).map((x, i) => x * row(r)[i]) }); } return o; };
  // (Theta's second row has the hand's own weight in it already, as Pio's; GTOpen's has not)
  const readT = async () => { const o = []; for (const p of ['OOP', 'IP']) { const [e] = await upi([`calc_ev ${p} r:0`]); o.push({ ev: row(e[0]), w: row(e[1]) }); } return o; };
  const G = await readG(), T = await readT();
  const avg = (v, w) => { let a = 0, b = 0; w.forEach((x, i) => { if (x > 0) { a += x * v[i]; b += x; } }); return a / b; };
  const pct = x => 100 * x / s.pot;
  const players = [0, 1].map(p => {
    const d = G[p].ev.map((e, i) => (T[p].w[i] > 0 ? Math.abs(e - T[p].ev[i]) : 0)), worst = d.indexOf(Math.max(...d));
    return { ev_gtopen: avg(G[p].ev, G[p].w), ev_theta: avg(T[p].ev, T[p].w), hand_mean_pct: pct(avg(d, T[p].w)), hand_max_pct: pct(d[worst]), hand_max: hands[worst], hand_max_ev: [G[p].ev[worst], T[p].ev[worst]] };
  });

  // 3. strategies at the first decisions: the range's frequency of every action, and how far apart single hands are
  const first = [];
  for (const [x, y, perm] of decisions.filter(d => d[0].split(':').length <= 3).slice(0, 8)) {
    const who = (await g.ask(`show_node ${x}`))[1].startsWith('OOP') ? 0 : 1, P = ['OOP', 'IP'][who];
    const gs = (await g.ask(`show_strategy ${x}`)).map(row), ts = (await upi([`show_strategy ${y}`]))[0].filter(l => l.trim()).map(row);
    const gw = row((await g.ask(`show_range ${P} ${x}`))[0]).map((v, i) => v);
    const m = row((await g.ask(`calc_ev ${P} ${x}`))[1]), tm = row((await upi([`calc_ev ${P} ${y}`]))[0][1]);
    const of = perm ?? gs.map((_, k) => k), W = gw.map((v, i) => v * m[i]), V = tm;
    const apart = W.map((w, i) => (w > 0 && V[i] > 0 ? gs.reduce((q, r, k) => q + Math.abs(r[i] - ts[of[k]][i]), 0) / 2 : 0));
    const top = apart.map((v, i) => [v, i]).sort((a, b) => b[0] - a[0])[0];
    first.push({ node: x, player: P, actions: kids(await g.ask(`show_children ${x}`)).map(k => k.id.split(':').pop()), gtopen: gs.map(r => +(100 * avg(r, W)).toFixed(2)), theta: gs.map((_, k) => +(100 * avg(ts[of[k]], V)).toFixed(2)),
      hands_apart_mean_pct: +(100 * avg(apart, V)).toFixed(2), most: [hands[top[1]], gs.map(r => +r[top[1]].toFixed(3)), gs.map((_, k) => +ts[of[k]][top[1]].toFixed(3))] });
  }

  // 4. each program's strategy measured by the other
  let judge = null; const own = (await upi(['calc_results']))[0];
  if (['gtopen', 'theta'].includes(opt.judge) && !diffs.length && !opt.cards) {
    const inverse = d => (d[2] ? d[2].map((_, k) => d[2].indexOf(k)) : null);
    if (opt.judge === 'gtopen') {
      for (let i = 0; i < decisions.length; i += 1000) {
        const part = decisions.slice(i, i + 1000), a = await many(part.map(p => `show_strategy ${p[0]}`));
        await upi(part.map((p, j) => `set_strategy ${p[1]} ${(inverse(p) ?? a[j].map((_, k) => k)).map(k => a[j][k].trim()).join(' ')}`));
      }
      judge = { gtopen_in_theta: (await upi(['calc_results']))[0].filter(l => l.trim()) };
    } else {
      const holds = [];
      for (const p of [0, 1]) {
        await g.ask('clear_locks');
        for (let i = 0; i < decisions.length; i += 1000) {
          const part = decisions.slice(i, i + 1000), kind = await many(part.map(d => `show_node ${d[0]}`)), mine = part.filter((_, j) => kind[j][1].startsWith(['OOP', 'IP'][p]));
          if (!mine.length) continue;
          const b = await upi(mine.map(d => `show_strategy ${d[1]}`));
          await many(mine.map((d, j) => { const y = b[j].filter(l => l.trim()); return `set_strategy ${d[0]} ${(d[2] ?? y.map((_, k) => k)).map(k => y[k].trim()).join(' ')}`; }));
        }
        await g.ask(`set_accuracy ${opt.hold ?? 0.01}%`); await g.ask('go 3000'); const w = await g.ask('wait_for_solver'), r = await g.ask('calc_results');
        holds.push({ oop: num(r, 'OOP EV'), ip: num(r, 'IP EV'), left_pct: num(r, 'exploit_pct'), iterations: num(w, 'iteration') }); say(`Theta's ${['OOP', 'IP'][p]} held`);
      }
      judge = { theta_in_gtopen: holds, theta_gain_pct: s.rake ? null : pct((s.pot - holds[0].oop - holds[1].ip) / 2) };
    }
  }
  if (opt.judge == 1 && !diffs.length && !opt.cards) {
    const text = v => v.map(r => r.join(' ')).join(' '), gAll = [], tAll = [];
    for (let i = 0; i < decisions.length; i += 100) {
      const part = decisions.slice(i, i + 100), types = await many(part.map(p => `show_node ${p[0]}`));
      const a = await many(part.map(p => `show_strategy ${p[0]}`)), b = await upi(part.map(p => `show_strategy ${p[1]}`));
      part.forEach((p, j) => { const x = a[j].map(l => l.trim()), y = b[j].filter(l => l.trim()).map(l => l.trim()), of = p[2] ?? x.map((_, k) => k);
        const back = of.map((_, k) => of.indexOf(k)); gAll.push(back.map(k => x[k]).join(' ')); tAll.push([types[j][1].startsWith('OOP') ? 0 : 1, of.map(k => y[k]).join(' ')]); });
    }
    say('strategies read');
    // Theta's guarantee, by GTOpen: hold one player to Theta's strategy, solve the other
    const holds = [];
    for (const p of [0, 1]) {
      await g.ask('clear_locks');
      for (let i = 0; i < decisions.length; i++) if (tAll[i][0] === p) await g.ask(`set_strategy ${decisions[i][0]} ${tAll[i][1]}`);
      await g.ask(`set_accuracy ${opt.hold ?? 0.001}%`); await g.ask('go 3000'); const w = await g.ask('wait_for_solver'), r = await g.ask('calc_results');
      holds.push({ oop: num(r, 'OOP EV'), ip: num(r, 'IP EV'), left_pct: num(r, 'exploit_pct'), iterations: num(w, 'iteration') });
      say(`Theta's ${['OOP', 'IP'][p]} held`);
    }
    // GTOpen's strategy, by Theta's best response
    for (let i = 0; i < decisions.length; i += 50) await upi(decisions.slice(i, i + 1000).map((p, j) => `set_strategy ${p[1]} ${gAll[i + j]}`));
    const r = (await upi(['calc_results']))[0];
    judge = { gtopen_in_theta: r.filter(l => l.trim()), theta_in_gtopen: holds,
      theta_gain_pct: s.rake ? null : pct((s.pot - holds[0].oop - holds[1].ip) / 2) };
  }
  const out = { name, target: +opt.target, nodes: nodes + 1, decisions: decisions.length, cards_followed: opt.cards ?? 'all', tree_differences: diffs.slice(0, 5), tree_differences_count: diffs.length,
    gtopen: gRes, theta_own: own.filter(l => l.trim()), theta_run: { iterations: tRun.iterations ?? tRun.run?.iterations, exploitability_pct: tRun.exploitability_pct }, players, first, judge };
  const all = existsSync(opt.out) ? JSON.parse(readFileSync(opt.out, 'utf8')) : {}; all[['gtopen', 'theta'].includes(opt.judge) ? `${name}/${opt.judge}` : name] = out; writeFileSync(opt.out, JSON.stringify(all, null, 1));
  say('done'); g.end(); t.end();
}
