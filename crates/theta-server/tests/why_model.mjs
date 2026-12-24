// Run by tests/why_model.rs: what the pages say about WHY splits (web/app/js/whymodel.js), on splits the test ran through
// theta-api. Prints one JSON object: every check as {name, ok, got, want}.
//
//   node tests/why_model.mjs WEB_APP_JS_DIR WHY_JSON
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, file] = process.argv.slice(2);
const M = await import(pathToFileURL(path.join(jsDir, 'whymodel.js')).href);
const { bet, bigger, raise, call } = JSON.parse(fs.readFileSync(file, 'utf8'));
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });
const PARTS = [...M.REASONS, ...M.COSTS].map((q) => q.key);
eq('every part of the split has words', [...PARTS].sort(), [...bet.parts].sort());

// ---------- the action the split is against, and the street ----------
eq('baseOf', ['Check', 'Call 2', 'Fold', 'Bet 2 (33%)', 'Raise 6 (100%)', undefined].map(M.baseOf), ['check', 'call', 'fold', 'bet', 'raise', 'check']);
for (const [name, r] of Object.entries({ bet, bigger, raise, call })) {
  const ctx = { river: r.river, closes: !!r.closes, base: M.baseOf(r.base.label) };
  const all = PARTS.map((p) => { const w = M.partWords(p, ctx); return `${w.label}: ${w.tip}`; });
  eq(`${name}: a river split says nothing of cards to come`, all.filter((t) => /card|outdraw|equity denial|draw|by the river/i.test(t)), []);
  if (ctx.base !== 'check') eq(`${name}: compared with a ${ctx.base}, not "the check"`, all.filter((t) => /the check/i.test(t)), []);
  eq(`${name}: no claim of who is ahead now`, all.filter((t) => /\bnow\b/i.test(t)), []);
}
for (const river of [false, true]) eq(`a raise is not called a bet (river: ${river})`, PARTS.map((p) => M.partWords(p, { river, base: 'raise' }).tip).filter((t) => /\bbet\b/i.test(t)), []);
eq('a flop bet may deny equity', M.partWords('denial', { base: 'check' }).label, 'Equity denial');

// ---------- Best (My Hands) ----------
eq('Best stands by the other action, not the louder one', [{ best: true, yours: 'target' }, { best: true, yours: 'base' }, { best: false, yours: 'target' }, {}].map(M.bestSide), ['base', 'target', null, null]);

// ---------- who is named ----------
const split = { parts: { value: 4, bluff: 0.004, pays: -1 }, who: { value: [{ kind: 'Weak pair', amount: 0.1 }, { kind: 'Top pair', amount: 3.9 }], bluff: [{ kind: 'Quads', amount: 0.004 }], pays: [{ kind: 'Set', amount: -0.4 }, { kind: 'Flush', amount: -0.6 }] } };
eq('a kind that brings 2.5 % of the value is not named', M.handNames(split, 'value'), ['Top pair']);
eq('nobody is named for a thousandth of the split', M.handNames(split, 'bluff'), []);
eq('a cost names its hands, the largest first', M.handNames(split, 'pays'), ['Flush', 'Set']);
eq('a line names the same way', M.lineNames({ bet_parts: split.parts, from: split.who }, 'value'), ['Top pair']);

// ---------- a grid cell ----------
const RANKS = '23456789TJQKA';
const cls = (h) => { const [a, b] = [h.slice(0, 2), h.slice(2)].sort((x, y) => RANKS.indexOf(y[0]) - RANKS.indexOf(x[0])); return a[0] + b[0] + (a[0] === b[0] ? '' : a[1] === b[1] ? 's' : 'o'); };
const cells = new Map();
for (const r of [bet, bigger, raise]) for (const h of r.hands) { const k = `${r.target.label} ${cls(h.hand)}`; if (!cells.has(k)) cells.set(k, []); cells.get(k).push(h); }
let off = 0; let mixed = 0; let hidden = 0; let split9 = 0;
for (const rows of cells.values()) {
  const v = M.classWhy(rows);
  if (!v) continue;
  if (Math.abs(Object.values(v.parts).reduce((s, x) => s + x, 0) - v.gain) > 1e-3) off++;
  if (Math.abs(v.parts.split) > 0.005) split9++;
  const kinds = new Set(rows.filter((x) => x.weight > 0).map((x) => x.kind));
  if (kinds.size > 1) mixed++;
  if (![...kinds].every((k) => v.kinds.includes(k))) hidden++;
}
eq('the rows of every cell add up to its gain', off, 0);
eq('some cells have a split part (else the check above checks nothing)', split9 > 0, true);
eq('some cells hold different hands (a flush and none)', mixed > 0, true);
eq('every kind in a cell is named', hidden, 0);
const two = [{ weight: 1, gain: 1, kind: 'Flush', bet: 'value bet', parts: { value: 1 } }, { weight: 3, gain: -1, kind: 'Ace high', bet: 'bluff', parts: { bluff: 1, pays: -2 } }, { weight: 0, gain: 9, kind: 'Set', bet: 'none', parts: {} }];
eq('heading: the most common combos first', M.classHeading('A5s', [{ name: 'b33', v: M.classWhy(two) }]), 'A5s, ace high / flush, bluff / value bet');
eq('heading: each size its own kind of bet', M.classHeading('A5s', [{ name: 'b33', v: M.classWhy(two.slice(0, 1)) }, { name: 'b100', v: M.classWhy([{ ...two[0], bet: 'none' }]) }]), 'A5s, flush, b33 value bet, b100 no gain');
eq('heading: not in the range', M.classHeading('72o', [{ name: 'b33', v: M.classWhy([]) }]), '72o, not in range here');

console.log(JSON.stringify({ checks }));
