// Which API calls of the app are covered by golden_api? Reads the app's modules for operation
// calls (run / call / runJob / jobs.start / live steps and results) and the argument keys written at
// each call site, and the golden cases (crates/theta-api/tests/golden/cases/*.json) for the keys
// each operation is called with there. Prints the operations and keys the GUI uses that no case
// does. Static and approximate: spread arguments (`...args`) are not followed.
//
//   node coverage.mjs [--json]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(here, '../..');
const APP = path.join(ROOT, 'crates/theta-server/web/app/js');
const CASES = path.join(ROOT, 'crates/theta-api/tests/golden/cases');

/** The text of the balanced {...} starting at s[i] (s[i] === '{'). */
function objectAt(s, i) {
  let depth = 0;
  let quote = null;
  for (let j = i; j < s.length; j++) {
    const c = s[j];
    if (quote) { if (c === '\\') { j++; continue; } if (c === quote) quote = null; continue; }
    if (c === "'" || c === '"' || c === '`') { quote = c; continue; }
    if (c === '{' || c === '[' || c === '(') depth++;
    else if (c === '}' || c === ']' || c === ')') { depth--; if (depth === 0) return s.slice(i, j + 1); }
  }
  return null;
}

/** Top-level keys of an object literal's text. */
function keysOf(obj) {
  const keys = new Set();
  let depth = 0;
  let quote = null;
  let token = '';
  let inKey = true; // before the ':' of a property (or a shorthand property)
  const ident = (t) => /^[A-Za-z_$][\w$]*$/.test(t);
  for (let j = 1; j < obj.length - 1; j++) {
    const c = obj[j];
    if (quote) { if (c === '\\') { j++; continue; } if (c === quote) quote = null; else if (inKey && depth === 0) token += c; continue; }
    if (c === "'" || c === '"' || c === '`') { quote = c; continue; }
    if (c === '{' || c === '[' || c === '(') { depth++; continue; }
    if (c === '}' || c === ']' || c === ')') { depth--; continue; }
    if (depth !== 0) continue;
    if (c === ':' && inKey) { const t = token.trim(); if (ident(t)) keys.add(t); inKey = false; token = ''; continue; }
    if (c === ',') { const t = token.trim(); if (inKey && ident(t)) keys.add(t); inKey = true; token = ''; continue; }
    if (c === '?' && !inKey) continue;
    if (inKey) token += c;
  }
  const t = token.trim();
  if (inKey && ident(t)) keys.add(t);
  return [...keys];
}

const gui = new Map(); // op -> Map(key -> Set(files))
const add = (op, key, file) => {
  if (!gui.has(op)) gui.set(op, new Map());
  if (key == null) return;
  if (!gui.get(op).has(key)) gui.get(op).set(key, new Set());
  gui.get(op).get(key).add(file);
};
const CALL = /\b(?:run|call|runJob|start|op|callOp)\(\s*'([a-z_0-9]+)'\s*(,\s*)?/g;
for (const f of fs.readdirSync(APP).filter((x) => x.endsWith('.js'))) {
  const s = fs.readFileSync(path.join(APP, f), 'utf8');
  for (const m of s.matchAll(CALL)) {
    const op = m[1];
    add(op, null, f);
    const at = m.index + m[0].length;
    if (s[at] === '{') { const o = objectAt(s, at); if (o) for (const k of keysOf(o)) add(op, k, f); }
  }
}

const golden = new Map(); // op -> Set(keys)
for (const f of fs.readdirSync(CASES).filter((x) => x.endsWith('.json'))) {
  const c = JSON.parse(fs.readFileSync(path.join(CASES, f), 'utf8'));
  for (const st of c.steps || []) {
    if (!st.op) continue;
    if (!golden.has(st.op)) golden.set(st.op, new Set());
    for (const k of Object.keys(st.args || {})) golden.get(st.op).add(k);
  }
}

const report = [];
for (const [op, keys] of [...gui].sort()) {
  const g = golden.get(op);
  if (!g) { report.push({ op, missing: 'operation', keys: [...keys.keys()] }); continue; }
  const miss = [...keys.keys()].filter((k) => !g.has(k));
  if (miss.length) report.push({ op, missing: 'keys', keys: miss, files: miss.map((k) => [...keys.get(k)].join(',')) });
}
if (process.argv.includes('--json')) console.log(JSON.stringify(report, null, 1));
else {
  console.log(`${gui.size} operations called by the app; ${report.filter((r) => r.missing === 'operation').length} without a golden case; ${report.filter((r) => r.missing === 'keys').length} with argument keys no case uses:`);
  for (const r of report) console.log(`  ${r.op}: ${r.missing === 'operation' ? 'NO CASE' : r.keys.map((k, i) => `${k} (${r.files[i]})`).join(', ')}`);
}
