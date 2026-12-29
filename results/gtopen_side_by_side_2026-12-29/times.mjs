// Times to the same accuracy (0.1% of the pot, mean of the two players' gains), one program at a time, alternating.
//   node times.mjs --configs configs.json --out FILE [--runs 3] [--target 0.1] spot ...
// configs.json: { name: { kind: "gtopen" | "theta", program, env?, args?, call? } }. Every run is a new process under
// /usr/bin/time -v. "solve" is the program's solving alone: for GTOpen from `go` to the answer of `wait_for_solver`
// (its script tool prints no time), for Theta the time of the solve in its answer. "process" is start to end.
import { spawnSync, spawn } from 'node:child_process';
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { SPOTS } from './spots.mjs';
import { gtopenSetup, thetaCall } from './programs.mjs';
const args = process.argv.slice(2), opt = { runs: 3, target: 0.1 }, names = [];
while (args.length) { const a = args.shift(); if (a.startsWith('--')) opt[a.slice(2)] = args.shift(); else names.push(a); }
const configs = JSON.parse(readFileSync(opt.configs, 'utf8'));
const peak = e => +/Maximum resident set size \(kbytes\): (\d+)/.exec(e)[1] / 1024;

function runGtopen(c, s) {
  return new Promise((done, fail) => {
    const start = performance.now(), child = spawn('/usr/bin/time', ['-v', c.program, 'upi', ...(c.args ?? [])], { env: { ...process.env, ...c.env } });
    let err = '', buf = '', go = 0, out = {}; const cmds = [...gtopenSetup(s, opt.target), ...(c.commands ?? []), 'go', 'wait_for_solver', 'exit']; let at = 0, block = [];
    const next = () => { if (at < cmds.length) { if (cmds[at] === 'go') go = performance.now(); child.stdin.write(cmds[at++] + '\n'); } };
    child.stderr.on('data', d => { err += d; });
    child.stdout.on('data', d => { const now = performance.now(); buf += d; let i;
      while ((i = buf.indexOf('\n')) >= 0) { const l = buf.slice(0, i); buf = buf.slice(i + 1);
        if (l !== 'END') { block.push(l); continue; }
        if (block[0]?.startsWith('ERROR')) return fail(new Error(cmds[at - 1] + ' ' + block[0]));
        const n = k => parseFloat(block.find(x => x.startsWith(k))?.split(':')[1]);
        if (cmds[at - 1] === 'wait_for_solver') out = { solve: (now - go) / 1000, iterations: n('iteration'), exploit_pct: n('exploit_pct') };
        block = []; next(); } });
    child.on('close', () => done({ ...out, process: (performance.now() - start) / 1000, peak_mb: peak(err) }));
    next();
  });
}
function runTheta(c, s) {
  const start = performance.now(), r = spawnSync('/usr/bin/time', ['-v', c.program, '--json', 'call', 'postflop_solve', JSON.stringify(thetaCall(s, +opt.target, c.call))],
    { env: { ...process.env, ...c.env }, encoding: 'utf8', maxBuffer: 1 << 28 });
  const total = (performance.now() - start) / 1000; if (r.status) throw new Error(r.stderr.slice(0, 500) + r.stdout.slice(0, 300));
  const o = JSON.parse(r.stdout), run = o.run ?? {};
  return { solve: run.elapsed_ms / 1000, iterate: run.iterate_ms / 1000, iterations: o.iterations ?? run.iterations, exploit_pct: o.exploitability_pct, process: total, peak_mb: peak(r.stderr), storage: run.estimate?.storage, threads: run.estimate?.threads, checks: run.checks?.map(c => [c.iteration, +c.exploitability_pct.toFixed(4)]) };
}
const all = existsSync(opt.out) ? JSON.parse(readFileSync(opt.out, 'utf8')) : [];
for (const name of names) for (let i = 0; i < +opt.runs; i++) {
  const order = Object.keys(configs); if (i % 2) order.reverse(); // alternating, and the first place changes too
  for (const k of order) { const c = configs[k], r = await (c.kind === 'gtopen' ? runGtopen : runTheta)(c, SPOTS[name]);
    all.push({ spot: name, config: k, run: i, ...r }); writeFileSync(opt.out, JSON.stringify(all)); console.log(name, k, i, JSON.stringify(r)); }
}
