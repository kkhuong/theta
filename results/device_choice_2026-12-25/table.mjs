#!/usr/bin/env node
// The table of every cell of a scripts/device-times.mjs file, as Markdown: node table.mjs raw/device_times/m3pro.jsonl
// Whole calls, medians of the runs; "an iteration": the solve loop's own time per iteration, where the devices stopped at different checks.
import { readFileSync } from 'node:fs';
const rows = readFileSync(process.argv[2], 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((r) => r.cell);
const by = Object.fromEntries(rows.map((r) => [r.cell, r.devices]));
const ms = (x) => (x == null ? '–' : x >= 100 ? Math.round(x).toLocaleString('en') : x.toFixed(1));
const x = (a, b) => (a && b ? (a / b).toFixed(2) : '–');
const cell = (d) => (d == null ? '–' : d.wall_ms == null ? 'refused' : ms(d.wall_ms));
const why = {};
console.log('| Cell | CPU ms | GPU ms | GPU over CPU | Iterations | Against the solve without it: CPU, GPU |\n|---|---|---|---|---|---|');
for (const r of rows) {
  const { cpu: c, gpu: g, both: b } = r.devices, o = by[r.base] || {};
  for (const [d, v] of Object.entries(r.devices)) if (v.wall_ms == null) (why[`${d}: ${v.refused || v.error}`] ||= []).push(r.cell);
  const [ci, gi] = [c?.iterations, g?.iterations];
  const each = ci && gi && ci !== gi ? `; ${x(g.solve_ms / gi, c.solve_ms / ci)} an iteration` : '';
  const its = r.op !== 'postflop_solve' ? '' : gi && ci !== gi ? `${ci} / ${gi}` : `${ci ?? '–'}`;
  console.log(`| ${r.cell} | ${cell(c)} | ${cell(g)}${b ? `; both ${cell(b)}` : ''} | ${x(g?.wall_ms, c?.wall_ms)}${each}${b ? `; both ${x(b.wall_ms, c?.wall_ms)}` : ''} | ${its} | ${r.base ? `${x(c?.wall_ms, o.cpu?.wall_ms)}, ${x(g?.wall_ms, o.gpu?.wall_ms)}` : ''} |`);
}
console.log('\nNot run on a device, and what it said:\n');
for (const [w, cells] of Object.entries(why)) console.log(`- ${w}\n  - ${cells.join('; ')}`);
