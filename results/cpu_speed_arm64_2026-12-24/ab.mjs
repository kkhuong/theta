#!/usr/bin/env node
// Rotated A/B/... of builds of theta-postflop's example `cpu_speed` (this folder's README). Node built-ins only.
//
//   node ab.mjs ROUNDS THREADS OUT.jsonl NAME=[VAR=VALUE,...@]PATH ... -- CASE ...
//
// CASE = kind:board:storage:iterations:checks (examples/cpu_speed.rs). The first build is the reference. Every round runs
// every build once, a fresh process each; the start of the round moves on by one and every other cycle runs backwards,
// so no build keeps a place. Prints a Markdown row per case and build: median seconds, the median of the rounds' ratios
// to the reference (lowest-highest; quartiles), how many rounds were faster, and whether all fingerprints agree.
// A build given twice under two names shows the machine's noise.
import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";

const [rounds, threads, out, ...rest] = process.argv.slice(2);
const cut = rest.indexOf("--");
if (!(Number(rounds) > 0) || cut < 1) throw new Error("usage: ab.mjs ROUNDS THREADS OUT NAME=[VAR=VALUE,...@]PATH ... -- CASE ...");
const builds = rest.slice(0, cut).map((b) => {
  const [, name, vars, path] = /^([^=]+)=(?:([^@]*)@)?(.+)$/.exec(b);
  return { name, path, env: Object.fromEntries((vars || "").split(",").filter(Boolean).map((v) => v.split("="))) };
});
const quant = (v, q) => {
  const s = [...v].sort((a, b) => a - b), i = (s.length - 1) * q, l = Math.floor(i);
  return s[l] + (s[Math.min(l + 1, s.length - 1)] - s[l]) * (i - l);
};
const f = (x) => x.toFixed(2);
let bad = 0;
console.log(`| spot | storage | threads | build | iterations s | ratio (range; quartiles) | faster | checks s | ratio (range) | bits |`);
console.log(`|---|---|---|---|---|---|---|---|---|---|`);
for (const c of rest.slice(cut + 1)) {
  const args = c.split(":");
  const runs = Object.fromEntries(builds.map((b) => [b.name, []]));
  for (let r = 0; r < Number(rounds); r++) {
    const n = builds.length;
    let order = builds.map((_, i) => builds[(i + r) % n]);
    if (Math.floor(r / n) % 2) order = order.reverse();
    for (const [place, b] of order.entries()) {
      const text = execFileSync(b.path, args, { env: { ...process.env, ...b.env, RAYON_NUM_THREADS: threads }, encoding: "utf8" });
      const row = { ...JSON.parse(text), build: b.name, round: r, place, threads: Number(threads) };
      runs[b.name].push(row);
      appendFileSync(out, JSON.stringify(row) + "\n");
    }
  }
  const same = new Set(Object.values(runs).flat().map((x) => x.bits)).size === 1;
  if (!same) bad = 1;
  for (const b of builds) {
    const cell = (key) => {
      if (key === "check_s" && !Number(args[4])) return ["-", "-", "-"];
      const v = runs[b.name].map((x) => x[key]);
      if (!v.some(Boolean)) return ["-", "-", "-"];
      const q = v.map((x, i) => x / runs[builds[0].name][i][key]);
      return [quant(v, 0.5).toFixed(3), `**${f(quant(q, 0.5))}** (${f(Math.min(...q))}-${f(Math.max(...q))}; ${f(quant(q, 0.25))}-${f(quant(q, 0.75))})`, `${q.filter((x) => x < 1).length}/${q.length}`];
    };
    const [a, q, w] = cell("iterate_s"), [ca, cq] = cell("check_s");
    console.log(`| ${args[0]} ${args[1]} | ${args[2]} | ${threads} | ${b.name} | ${a} | ${q} | ${w} | ${ca} | ${cq} | ${same ? "same" : "DIFFER"} |`);
  }
}
process.exit(bad);
