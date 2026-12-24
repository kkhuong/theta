// node label_check.mjs: the data generator's own labels at 2 % / 60 iterations minus its tight labels (0.3 % / 200 iterations), same spots, flops,
// tree A and rounding (../leafnet_teacher_2026-12-21/pod: 30 ICM spots). Range averages, % of the pot's prize-money swing; a spot-player with a |value| above 3 is left out, as the trainer does.
import fs from "fs";
const p = new URL("../leafnet_teacher_2026-12-21/pod/", import.meta.url).pathname, rd = f => JSON.parse(fs.readFileSync(f, "utf8").split("\n")[0]);
const avg = a => a.reduce((x, y) => x + y, 0) / a.length, rows = [];
for (const f of fs.readdirSync(p + "newnormal").filter(f => /^\d+\.jsonl$/.test(f))) { if (!fs.existsSync(p + "teacher/" + f)) continue; const a = rd(p + "newnormal/" + f), b = rd(p + "teacher/" + f);
  if (a.flop !== b.flop || Math.abs(a.spr - b.spr) > 1e-9 || a.oop.some((x, i) => x !== b.oop[i])) throw Error(f);
  const m = (r, q) => { let s = 0, w = 0; r.weight[q].forEach((x, i) => { s += x * r.delta[q][i]; w += x; }); return 100 * s / w; };
  const ok = q => Math.max(...a.delta[q].map(Math.abs), ...b.delta[q].map(Math.abs)) <= 3;
  rows.push({ spr: a.spr, oop: ok(0) ? m(a, 0) - m(b, 0) : null, ip: ok(1) ? m(a, 1) - m(b, 1) : null }); }
const show = (n, r) => { for (const q of ["oop", "ip"]) { const v = r.map(x => x[q]).filter(x => x !== null); if (v.length < 2) continue; const m = avg(v), se = Math.sqrt(v.reduce((s, x) => s + (x - m) ** 2, 0) / (v.length - 1) / v.length);
  console.log(`${n} ${q}: ${v.length} spots, mean ${m.toFixed(2)} +- ${se.toFixed(2)}, mean abs ${avg(v.map(Math.abs)).toFixed(2)}, ${v.filter(x => x < 0).length} below 0`); } };
show("all", rows); show("stack/pot under 3", rows.filter(r => r.spr < 3)); show("stack/pot 3 and up", rows.filter(r => r.spr >= 3));
