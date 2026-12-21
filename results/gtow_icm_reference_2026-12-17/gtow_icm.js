// GICM: build and read GTOW custom ICM preflop trees for theta's ICM reference spots (2026-12-17).
// Variant of poker-coach/tools/gtow_ref.js (GREF, 8-max ChipEV library) for custom ICM trees at 9/8/6/3-handed.
// Needs GW (poker-coach/tools/gw.js 2.36+) in the GTOW tab. Per spot: GW.build with the spot's exact inputs
// (stacks bb, ante, icm {left, others, payouts, entrants}), BB-ante patch (only the BB posts, GTOW BB_ANTE) for the
// live events, GW.create (1 GTOW run), then reads (free): every seat's RFI, BB and SB vs each open (main size and
// all-in when used >= 0.5%), BB vs SB limp. Per hand by name in grid order (AA AKs ... A2s / AKo KK ... / ... 22):
// freq per action (%), EV per action and hand EV (GTOW's ICM EV, bb-equivalent), reach. Cell checks per node: AA
// never folds, landmark hands by name and index, range-weighted totals rebuilt from the 169 cells = the node's
// totals (within 1.5 pts), as gtow_ref.js / GW.charts.check do.
window.GICM = (() => {
  const R = 'AKQJT98765432', HN = [];
  for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) HN.push(i === j ? R[i] + R[j] : i < j ? R[i] + R[j] + 's' : R[j] + R[i] + 'o');
  const W = (h) => (h.length === 2 ? 6 : h[2] === 's' ? 4 : 12);
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const out = {}, S = { log: [] };
  async function spot(line, T, tries = 6) {
    let e;
    for (let i = 0; i < tries; i++) { try { return await GW.spot(line, T); } catch (x) { e = x; await sleep(3000); } }
    throw e;
  }
  function grid(d, line) {
    const n = GW.node(d), acts = n.actions;
    const g = { line, actor: n.actor, stack: n.stack, combos: n.combos, ev: n.ev, pot: +d.game.pot,
      actions: acts.map((a) => ({ code: a.code, name: a.name, size: a.size, allin: !!a.allin, freq: a.freq })),
      reach: [], hand_ev: [], f: acts.map(() => []), evs: acts.map(() => []) };
    for (const h of HN) {
      const x = GW.hand(d, h);
      g.reach.push(x ? x.reach : 0); g.hand_ev.push(x ? x.handEV : null);
      acts.forEach((a, k) => { g.f[k].push(x && x.reach > 0 ? x.actions[a.code].freq : 0); g.evs[k].push(x && x.reach > 0 ? x.actions[a.code].ev : null); });
    }
    // checks
    const iss = [], fi = acts.findIndex((a) => a.code === 'F');
    if (HN[0] !== 'AA' || HN[1] !== 'AKs' || HN[13] !== 'AKo' || HN[163] !== '72o' || HN[167] !== '32o' || HN[168] !== '22') iss.push('grid order');
    if (fi >= 0 && g.reach[0] > 0.5 && g.f[fi][0] > 1) iss.push('AA folds ' + g.f[fi][0]);
    const tot = acts.map((a, q) => g.f[q].reduce((s, v, k) => s + (v / 100) * W(HN[k]) * g.reach[k], 0));
    const all = tot.reduce((a, b) => a + b, 0) || 1;
    acts.forEach((a, q) => { const r = (100 * tot[q]) / all; if (Math.abs(r - a.freq) > 1.5) iss.push(`${a.code} rebuilt ${r.toFixed(1)} vs node ${a.freq}`); });
    g.rebuilt = acts.map((a, q) => +((100 * tot[q]) / all).toFixed(2));
    g.landmarks = Object.fromEntries(['AA', 'AKs', 'AKo', '72o', '32o', '22'].map((h) => [h, { idx: HN.indexOf(h), f: acts.map((a, k) => g.f[k][HN.indexOf(h)]) }]));
    g.check = iss.length ? iss : 'ok';
    return g;
  }
  // inp = {id, stacks_bb, positions, bbAnte (bb, live) | ante (bb per player, online), icm:{left, others, payouts, entrants}}
  async function run(inp) {
    const n = inp.stacks_bb.length, t0 = Date.now();
    const spec = { stacks: inp.stacks_bb, ante: inp.bbAnte ? inp.bbAnte / n : inp.ante, icm: inp.icm, name: 'theta icm ' + inp.id };
    const b = GW.build(spec);
    if (inp.bbAnte) {
      const walk = (x) => { if (Array.isArray(x)) return x.forEach(walk); if (x && typeof x === 'object') { if (Array.isArray(x.players) && x.players[0] && 'ante' in x.players[0]) x.players.forEach((p) => (p.ante = p.position === 'BB' ? (+inp.bbAnte).toFixed(3) : '0.000')); Object.values(x).forEach(walk); } };
      walk(b.payload); b.payload.ante_distribution_method = 'BB_ANTE';
    }
    const o = { id: inp.id, input: inp, payload: JSON.parse(JSON.stringify(b.payload)), warn: b.warn, rules: b.rules, nodes: {} };
    out[inp.id] = o;
    const r = await GW.create(b.payload, 60000, { open: false });
    if (!r.treeId) { o.error = 'create: ' + JSON.stringify(r).slice(0, 300); return o.error; }
    o.tree = r.treeId; o.sol = r.solutionId; o.created = new Date().toISOString();
    const T = { tree: r.treeId, sol: r.solutionId };
    const root = await spot('', T);
    o.root_players = root.players_info.map((p) => ({ pos: p.player.position, stack: +p.player.stack, behind: +p.player.current_stack, in_pot: +p.player.chips_on_table, ante: p.player.ante, total_ev: +p.total_ev, total_eq: +p.total_eq, pot_share: p.pot_share, tournament_evs_converter: p.tournament_evs_converter }));
    o.url = `https://app.gtowizard.com/solutions?solution_type=custom&custree_id=${r.treeId}&cussol_id=${r.solutionId}&history_spot=0`;
    o.root_game = { pot: +root.game.pot, keys: Object.keys(root.game).join(',') };
    o.root_extra = Object.keys(root).filter((k) => !['action_solutions', 'players_info', 'game'].includes(k)).join(',');
    o.players_info_keys = Object.keys(root.players_info[0]).join(',');
    const pos = inp.positions;
    // RFI per seat (everyone before folds), then BB / SB vs each open.
    for (let i = 0; i < n - 1; i++) {
      const pre = Array(i).fill('F').join('-');
      const d = i === 0 ? root : await spot(pre, T);
      const g = grid(d, pre); o.nodes[pos[i] + ' RFI'] = g;
      const opens = g.actions.filter((a) => a.code[0] === 'R' && a.freq >= 0.5);
      if (pos[i] === 'SB') { const c = g.actions.find((a) => a.code === 'C'); if (c && c.freq >= 0.5) opens.push(c); }
      for (const a of opens) {
        const label = a.code === 'C' ? 'limp' : a.allin ? 'jam' : 'open ' + a.size;
        const line = (pre ? pre + '-' : '') + a.code;
        const lines = [];
        if (i < n - 2) lines.push(['SB', line + '-' + Array(n - 2 - i - 1).fill('F').concat([]).join('-')]);
        lines.push(['BB', line + '-' + Array(n - 2 - i).fill('F').join('-')]);
        for (const [who, l0] of lines) {
          const l = l0.replace(/--+/g, '-').replace(/-$/, '');
          try { const d2 = await spot(l, T); o.nodes[`${who} vs ${pos[i]} ${label}`] = grid(d2, l); }
          catch (e) { o.nodes[`${who} vs ${pos[i]} ${label}`] = { line: l, error: String(e.message || e).slice(0, 200) }; }
        }
      }
    }
    o.seconds = Math.round((Date.now() - t0) / 1000);
    const bad = Object.entries(o.nodes).filter(([, g]) => g.check && g.check !== 'ok' || g.error).map(([k]) => k);
    return `${inp.id}: tree ok, ${Object.keys(o.nodes).length} nodes, ${o.seconds}s, issues: ${bad.join('; ') || 'none'}`;
  }
  function download(name, ids) {
    const data = { format: 'theta-gtow-icm-dump/1', date: new Date().toISOString(), gw: GW.VER, grid_order: HN, spots: {} };
    for (const id of ids || Object.keys(out)) data.spots[id] = out[id];
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([JSON.stringify(data)], { type: 'application/json' }));
    a.download = name; document.body.appendChild(a); a.click(); a.remove();
    return Object.keys(data.spots).length + ' spots';
  }
  return { HN, out, S, run, grid, download, spot };
})();
'GICM ok';
