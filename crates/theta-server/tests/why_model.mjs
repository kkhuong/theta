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
const { bet, bigger, raise, call, node, suited } = JSON.parse(fs.readFileSync(file, 'utf8'));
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

// ---------- who asks for it (slowquestions.js) ----------
{
  const { slowQuestions, isGivenUp } = await import(pathToFileURL(path.join(jsDir, 'slowquestions.js')).href);
  const sleep = (ms) => new Promise((go) => { setTimeout(go, ms); });
  let sent = [];
  /** A server that works for 60 ms and stops when it is hung up on. */
  const send = (operation, { line }, signal) => new Promise((done, failed) => {
    sent.push(line);
    const over = setTimeout(() => (line === 'bad' ? failed(new Error('refused')) : done({ line })), 60);
    signal.addEventListener('abort', () => { clearTimeout(over); sent.push(`${line} given up`); failed(new DOMException('', 'AbortError')); });
  });
  const slow = slowQuestions({ send, pause: 20 });
  let screen = 'a';
  const ask = (line, wanted = () => screen === line) => slow.ask('postflop_why', line, { line }, wanted);
  const outcome = (answer) => answer.then((r) => r.line, (e) => (isGivenUp(e) ? 'given up' : e.message));
  const a = outcome(ask('a'));
  eq('nothing is asked before the pause', sent, []);
  eq('the same decision drawn again asks nothing new', ask('a') === ask('a'), true);
  await sleep(40);
  eq('asked once', [...sent], ['a']);
  // The next decision is read: the count ends at once, before its own WHY is asked.
  screen = 'b';
  const read = slow.before(() => sleep(50));
  eq('the running count is given up', [...sent], ['a', 'a given up']);
  const b = outcome(ask('b'));
  eq('the decision that was left', await a, 'given up');
  await read;
  eq('nothing is asked while the decision is read', [...sent], ['a', 'a given up']);
  await sleep(40);
  // Something else of the same decision is asked: it goes first, and the count starts again.
  slow.before(async () => {});
  eq('the answer comes all the same', await b, 'b');
  eq('counted again', sent.slice(2), ['b', 'b given up', 'b']);
  eq('nobody looks any more: never asked', [await outcome(ask('c', () => false)), sent.includes('c')], ['given up', false]);
  eq('a refusal is said', await outcome(ask('bad', () => true)), 'refused');
  eq('and asked again the next time', [await outcome(ask('bad', () => true)), sent.filter((x) => x === 'bad').length], ['refused', 2]);
  eq('an answer is kept', [await outcome(ask('b')), sent.filter((x) => x === 'b').length], ['b', 2]);
  // Two slow questions of one decision: one after the other, and both come back after a click that stays on it.
  sent = [];
  const both = [outcome(slow.ask('postflop_turn_cards', 'd', { line: 'cards' }, () => true)), outcome(ask('d', () => true))];
  await sleep(40);
  eq('one at a time', [...sent], ['cards']);
  slow.before(async () => {});
  eq('both answered', await Promise.all(both), ['cards', 'd']);
  eq('in their turn', sent, ['cards', 'cards given up', 'cards', 'd']);
  // The spot is solved on from here: no old answer stays, and none comes late.
  sent = [];
  const late = outcome(ask('e', () => true));
  await sleep(40);
  slow.forget();
  eq('a count of the old spot is given up', [await late, [...sent]], ['given up', ['e', 'e given up']]);
  eq('an old answer is not shown', [await outcome(ask('d', () => true)), sent.slice(2)], ['d', ['d']]);
}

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
for (const [name, rows] of cells) {
  const r = [bet, bigger, raise].find((x) => name === `${x.target.label} ${cls(rows[0].hand)}`);
  const v = M.classWhy(r.classes[cls(rows[0].hand)]);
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
const cell = (kinds, bets) => M.classWhy({ gain: 1, kinds, bets, parts: { value: 1 } });
eq('a cell\'s costs are one row', M.classWhy({ gain: -2, kinds: [], bets: [], parts: { bluff: 1, pays: -2, lost: -1 } }).parts.costs, -3);
eq('heading: the most common combos first', M.classHeading('A5s', [{ name: 'b33', v: cell(['Ace high', 'Flush'], ['bluff', 'value bet']) }]), 'A5s, ace high / flush, bluff / value bet');
eq('heading: each size its own kind of bet', M.classHeading('A5s', [{ name: 'b33', v: cell(['Flush'], ['value bet']) }, { name: 'b100', v: cell(['Flush'], ['none']) }]), 'A5s, flush, b33 value bet, b100 no gain');
eq('heading: not in the range', M.classHeading('72o', [{ name: 'b33', v: M.classWhy(undefined) }]), '72o, not in range here');

// ---------- averages of EVs: by how often a hand is dealt ----------
// Counted here from the opponent's range, card by card, not from the server's ev_weight. `suited`: a range of hearts, so that the combos of a
// class are dealt unlike often.
const at = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
globalThis.document ??= { addEventListener() {}, documentElement: { dataset: {}, style: {}, classList: { toggle() {} } } };
globalThis.window ??= { addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }) };
globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {} };
const [C, { comboIndex }, { whyView }] = [await at('handcells.js'), await at('range.js'), await at('exploit.js')];
const deck = [...RANKS].flatMap((r) => [...'cdhs'].map((s) => r + s));
const reach = (x) => x.weight;
const mean = (rows, weight, value) => { let s = 0; let w = 0; for (const x of rows) if (x.weight > 0) { const d = weight(x); s += d * value(x); w += d; } return w > 0 ? s / w : null; };
const near = (name, got, want) => checks.push({ name, ok: Math.abs(got - want) < 2e-3, got, want });
for (const [name, r] of Object.entries({ wide: { bet, node }, suited })) {
  const theirs = deck.flatMap((x, i) => deck.slice(0, i).map((y) => ({ x, y, w: r.node.players.ip.range[comboIndex(x + y)] }))).filter((o) => o.w > 0);
  const dealt = (x) => { const [a, b] = [x.hand.slice(0, 2), x.hand.slice(2)]; return x.weight * theirs.reduce((s, o) => ([a, b].includes(o.x) || [a, b].includes(o.y) ? s : s + o.w), 0); };
  const classes = [...new Set(r.bet.hands.map((x) => cls(x.hand)))].map((k) => { const rows = r.bet.hands.filter((x) => cls(x.hand) === k); return { k, got: M.classWhy(r.bet.classes[k])?.gain, want: mean(rows, dealt, (x) => x.gain), wrong: mean(rows, reach, (x) => x.gain) }; }).filter((x) => x.want != null);
  const off1 = classes.reduce((a, b) => (Math.abs(b.got - b.want) > Math.abs(a.got - a.want) ? b : a));
  near(`${name}: one hand's WHY is its gain over the deals, the worst: ${off1.k}`, off1.got, off1.want);
  if (name === 'suited') eq('by reach it would not be (else the check above checks nothing)', classes.some((x) => Math.abs(x.wrong - x.want) > 0.1), true);
  // The WHY view: what each reason is worth, over the hands that bet for it (the share of the reasons that gain).
  const view = whyView(r.bet);
  const forIt = (x, q) => { const gains = M.REASONS.reduce((s, y) => s + Math.max(0, x.parts?.[y.key] ?? 0), 0); return gains > 1e-9 ? (x.frequency * Math.max(0, x.parts?.[q.key] ?? 0)) / gains : 0; };
  M.REASONS.forEach((q, i) => {
    const want = mean(r.bet.hands, (x) => dealt(x) * forIt(x, q), (x) => x.parts?.[q.key] ?? 0);
    if (want != null) near(`${name}: the WHY view's legend: ${q.key}`, C.actionTotals(view.actions, view.cells).per[i].ev, want);
  });
  const legend = (hands) => C.actionTotals(r.node.actions.map((_, index) => ({ index })), C.filteredCells(hands, r.node.actions.length)).per;
  const some = r.node.hands.filter((x) => /[AK]/.test(x.hand));
  r.node.actions.forEach((a, i) => {
    near(`${name}: the legend over every hand says what the solver does: ${a.label}`, legend(r.node.hands)[i].ev, a.ev);
    near(`${name}: the legend under a filter counts the deals: ${a.label}`, legend(some)[i].ev, mean(some, (x) => dealt(x) * x.strategy[i], (x) => x.action_ev[i]));
  });
}

console.log(JSON.stringify({ checks }));
