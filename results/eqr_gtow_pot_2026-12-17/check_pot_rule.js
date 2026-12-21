// Refined rule: P_i = street start + c_i + c_i at player i's last decision on the street (the current one if he acts).
const fs = require('fs');
let ok = 0, bad = 0, okOld = 0;
for (const f of process.argv.slice(2)) {
  const fx = JSON.parse(fs.readFileSync(f, 'utf8'));
  for (const [name, g] of Object.entries(fx.nodes)) {
    if (!/^(river|turn)/.test(name)) continue;
    const street = name.split(' ')[0];
    const line = name.slice(street.length + 1);
    if (line === 'root') continue;
    const acts = line === '' ? [] : line.split('-');
    // replay: BB acts first on the river/turn
    const order = ['BB', 'BTN'];
    const c = { BB: 0, BTN: 0 }, last = { BB: 0, BTN: 0 };
    acts.forEach((a, k) => { const who = order[k % 2]; last[who] = c[who]; if (a[0] === 'R') c[who] = +a.slice(1); else if (a === 'C') c[who] = Math.max(c.BB, c.BTN); });
    const actor = order[acts.length % 2]; last[actor] = c[actor];
    const S = g.pot - c.BB - c.BTN;
    for (const pos of order) {
      const gp = g.range.find((r) => r.pos === pos);
      if (!(gp.eq > 0) || !gp.eqr) continue;
      const P = gp.ev / (gp.eq * gp.eqr);
      const mine = S + c[pos] + last[pos];
      const facing = c[order[1 - order.indexOf(pos)]] > c[pos];
      const old = S + c[pos] + (facing ? c[pos] : 0);
      if (Math.abs(P - mine) < 0.03) ok++; else { bad++; console.log(f.split('_').pop(), name, pos, 'P', P.toFixed(3), 'rule', mine.toFixed(2)); }
      if (Math.abs(P - old) < 0.03) okOld++;
    }
  }
}
console.log({ ok, bad, okOld });
