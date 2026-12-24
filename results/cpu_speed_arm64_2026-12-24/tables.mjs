#!/usr/bin/env node
// Tables of the README from the raw runs: node tables.mjs [--checks] FILE.jsonl ... (ab.mjs's output; several files are
// several machines of one kind, their rounds pooled). Per spot and thread count, each build's median ratio to `base` in the
// same round (quartiles; lowest-highest), the rounds faster than the base, and whether every fingerprint agrees.
import { readFileSync } from "node:fs";
const checks = process.argv.includes("--checks"), key = checks ? "check_s" : "iterate_s", spots = new Map();
for (const [i, f] of process.argv.slice(2).filter((a) => !a.startsWith("--")).entries())
  for (const l of readFileSync(f, "utf8").split("\n").filter(Boolean)) {
    const r = JSON.parse(l), k = `${r.kind} ${r.board} | ${r.storage} | ${r.threads}`;
    if (checks && !r.checks) continue;
    const s = spots.get(k) ?? spots.set(k, { rounds: new Map(), bits: new Set(), n: r[key] }).get(k);
    s.bits.add(r.bits);
    const id = `${i}:${r.round}`;
    (s.rounds.get(id) ?? s.rounds.set(id, {}).get(id))[r.build] = r[key];
  }
const q = (v, p) => { const s = [...v].sort((a, b) => a - b), i = (s.length - 1) * p, l = Math.floor(i); return (s[l] + (s[Math.min(l + 1, s.length - 1)] - s[l]) * (i - l)).toFixed(2); };
const names = [...new Set([...spots.values()].flatMap((s) => [...s.rounds.values()].flatMap((r) => Object.keys(r))))].filter((n) => n !== "base");
console.log(`| spot | storage | threads | base s | ${names.join(" | ")} | bits |\n|${"---|".repeat(names.length + 5)}`);
for (const [k, s] of spots) {
  const full = [...s.rounds.values()].filter((r) => r.base);
  const cells = names.map((n) => {
    const v = full.filter((r) => r[n]).map((r) => r[n] / r.base);
    return v.length ? `**${q(v, 0.5)}** (${q(v, 0.25)}-${q(v, 0.75)}; ${q(v, 0)}-${q(v, 1)}) ${v.filter((x) => x < 1).length}/${v.length}` : "-";
  });
  console.log(`| ${k} | ${q(full.map((r) => r.base), 0.5)} | ${cells.join(" | ")} | ${s.bits.size === 1 ? "same" : "DIFFER"} |`);
}
