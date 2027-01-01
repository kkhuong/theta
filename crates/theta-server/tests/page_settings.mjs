// Run by tests/page_settings.rs: the Advanced settings of Auto sizes, My hands, Play, models, and the bonus and "solve further"
// requests (web/app/js/pagesettings.js, incentives.js, multiwaymodel.js, practicemodel.js) without a page.
//
//   node tests/page_settings.mjs WEB_APP_JS_DIR            the checks
//   node tests/page_settings.mjs WEB_APP_JS_DIR --cases    JSON for the server: { page: { setting: arguments } }
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

globalThis.document ??= { addEventListener() {}, documentElement: { dataset: {}, style: {}, classList: { toggle() {} } } };
globalThis.window ??= { addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }) };
const kept = new Map();
globalThis.localStorage ??= { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, String(v)), removeItem: (k) => kept.delete(k) };
const [jsDir, mode] = process.argv.slice(2);
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const P = await load('pagesettings.js');
const M = await load('advancedmodel.js');
const B = await load('incentives.js');
const W = await load('multiwaymodel.js');
const R = await load('practicemodel.js');
const T = await load('tunesection.js');
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const refuses = (name, run, says) => { try { run(); bad.push(`${name}: not refused`); } catch (e) { if (!e.message.includes(says)) bad.push(`${name}: ${e.message}`); } };

// setting -> what the page keeps, and the same by hand.
const PAGES = {
  auto: [P.AUTO_SIZE_SETTINGS, {}, { allin: ['choose', { allin: 'choose' }], chooseRaises: ['off', { choose_raises: false }], rounds: [1, { rounds: 1 }], minUse: [5, { min_use: 0.05 }] }],
  hands: [P.MY_HANDS_SETTINGS, { postflop: true }, { accuracy: [3, { accuracy: 3 }], maxIterations: [50, { max_iterations: 50 }], bunching: ['none', { bunching: 'none' }], why: ['off', { why: false }], ranges: [{ open_early: { range: '30' }, open_middle: { range: '35' }, open_late: { range: '55' }, open_sb: { range: '50' }, call_open: { range: '25 %' }, defend_bb: { range: '22+,A2s+,KTo+' }, three_bet: { range: '12' }, call_three_bet: { range: '20' }, four_bet: { range: '5' }, limp: { range: '45' } }, { ranges: { open_early: 0.3, open_middle: 0.35, open_late: 0.55, open_sb: 0.5, call_open: 0.25, defend_bb: '22+,A2s+,KTo+', three_bet: 0.12, call_three_bet: 0.2, four_bet: 0.05, limp: 0.45 } }] }],
  play: [P.PLAY_SETTINGS, {}, { firstButton: ['theta', { first_button: 'theta' }], duplicate: ['on', { duplicate: true }], iterations: [50, { iterations: 50 }], resolve: ['unsafe', { resolve: 'unsafe' }] }],
  vault: [P.VAULT_SETTINGS, {}, { until: ['2026-12-01', { until: '2026-12-01' }], includeHero: ['on', { include_hero: true }], corrections: ['off', { corrections: false }] }],
  model: [P.AS_MODEL_SETTINGS, {}, { streets: ['flop,turn', { streets: ['flop', 'turn'] }], accuracy: [2, { accuracy: 2 }], maxIterations: [0, { max_iterations: 0 }] }],
};
const send = (page, key) => { const [list, form, all] = PAGES[page]; return M.sendSettings(list, { ...form, [key]: all[key][0] }, {}); };

if (mode === '--cases') {
  writeFileSync(1, JSON.stringify(Object.fromEntries(Object.entries(PAGES).map(([p, [, , all]]) => [p, Object.fromEntries(Object.keys(all).map((k) => [k, send(p, k)]))]))));
  process.exit(0);
}
for (const [page, [list, form, all]] of Object.entries(PAGES)) {
  eq(`${page}: nothing changed, nothing sent`, M.sendSettings(list, { ...form }, {}), {});
  eq(`${page}: every setting is tried`, list.map((s) => s.key).sort(), Object.keys(all).sort());
  for (const [k, [v, want]] of Object.entries(all)) { eq(`${page}, ${k}`, send(page, k), want); if (k !== 'ranges') eq(`${page}, ${k} read back`, M.readSettings(list, want)[k], v); }
}
eq('no flops: their settings are not sent', M.sendSettings(P.MY_HANDS_SETTINGS, { postflop: false, accuracy: 3, why: 'off' }, {}), {});
eq('one player: the own hands are not asked about', M.sendSettings(P.VAULT_SETTINGS, { player: 'x', includeHero: 'on' }, {}), {});
refuses('a share over 100%', () => M.sendSettings(P.MY_HANDS_SETTINGS, { postflop: true, ranges: { limp: { range: '120' } } }, {}), 'at most 100');
refuses('a day', () => M.sendSettings(P.VAULT_SETTINGS, { until: 'May' }, {}), 'a day like');
eq('bonus', B.bonusArgs('h', 'r:0', ['', '0.5', '-1'], true), { handle: 'h', line: 'r:0', incentives: [0, 0.5, -1], all_runouts: true });
refuses('no bonus', () => B.bonusArgs('h', 'r:0', ['', '0']), 'at least one');
refuses('not a number', () => B.bonusArgs('h', 'r:0', ['x']), 'a number in bb');
eq('bonus text', [B.bonusText([]), B.bonusText([1]), B.bonusText([1, 2])], ['', '1 decision has a bonus', '2 decisions have a bonus']);
eq('further', W.furtherArgs('f', '100', '0.4'), { file: 'f', iterations: 100, target_exploitability: 0.4 });
eq('further, as before', W.furtherArgs('f', 100), { file: 'f', iterations: 100 });
eq('further, on the device chosen', W.furtherArgs('f', 100, '', 'cpu'), { file: 'f', iterations: 100, device: 'cpu' });
refuses('further by nothing', () => W.furtherArgs('f', 0), 'whole number');
eq('close hands', R.roundArgs({ review: 1, closeOnly: true, closeBb: '0.1' }).close_bb, 0.1);
eq('close is not asked for', R.roundArgs({ review: 1, closeOnly: false, closeBb: '0.1' }).close_bb, undefined);
const D = await load('devicelabel.js');
const label = (run) => { const d = D.deviceLabel(run); return d && [d.text, d.tip]; };
const unmeasured = 'auto chose the CPU: it was faster on the same tree without nodelocks; `theta tune` measures it (solve/2/turn/small/chipev/none/f32+locked is not measured on this machine)';
eq('device: a kind of solve not measured is said', label({ device: 'cpu', device_note: unmeasured }), ['CPU, GPU not measured', unmeasured]);
eq('device: being measured now', label({ device: 'cpu', device_note: unmeasured.replace('`theta tune` measures it', 'it is being measured in the background') })[0], 'CPU, GPU being measured');
eq('device: chosen without a measurement', label({ device: 'gpu', gpu_kernel: 'cubecl-cuda', device_note: 'why' }), ['GPU', 'Kernel cubecl-cuda\nwhy']);
eq('device: the rest', [label({ device: 'cpu' }), label(null), label({ device: 'cpu', device_note: 'CPU: measured 1.8x faster' }), label({ device: 'cpu', device_note: 'CPU while the GPU is being measured' })?.[0], label({ device: 'cpu', device_note: 'x', device_warning: 'no driver' }), label({ device: 'both', gpu_share: 0.3 })],
  [null, null, ['CPU', 'CPU: measured 1.8x faster'], 'CPU, GPU being measured', ['CPU, GPU unavailable', 'no driver'], ['CPU+GPU', 'GPU share 0.30']]);
eq('tune: not measured', T.tunedText({ state: 'missing' }), 'Not measured yet: the built-in choices are used.');
eq('tune: rows', T.tuneRows({ knobs: { 'a.b': { what: 'threads', value: 4, source: 'tuning file', default: null } } }), [{ id: 'a.b', what: 'threads', now: '4', from: 'tuning file', def: 'not measured' }]);

// Auto sizes measures chip EV: every other payout model is refused, not dropped.
const { requestOf, unusedSettings } = await import(pathToFileURL(path.join(jsDir, 'autosizingmodel.js')).href);
for (const model of ['icm', 'satellite', 'fgs', 'continuation']) {
  let said = '';
  try { requestOf({ board: 'Kh7d2c5s9h', pot: 6, stack: 20, oop: 'AA', ip: 'KK', bets: {}, cap: 2, model }, null, { equity: { model } }); } catch (e) { said = e.message; }
  if (!said.includes('chip EV')) bad.push(`Auto sizes, ${model}: not refused`);
}
eq('Auto sizes: the settings it does not take are named', [unusedSettings({}), unusedSettings({ allinThreshold: 80, runoutBets: undefined })], [[], ['All-in if less than this stays behind']]);

// A typed nodelock frequency is the one locked: the actions left alone take the rest, and 140 % is said, not scaled.
const { fillByEv, filledShares, oneTyped, planOf, sharesOf, shownShares, valued } = await load('frequencies.js');
const near = (xs) => xs.map((x) => Math.round(x * 1e4) / 1e4);
eq('one typed', near(sharesOf([0.1, 0.2, 0.7], [null, '80', null])), [0.025, 0.8, 0.175]);
eq('one typed, the others had nothing', near(sharesOf([0, 1, 0], [null, 40, null])), [0.3, 0.4, 0.3]);
eq('nothing typed', near(sharesOf([0.123, 0.877], [null, null])), [0.123, 0.877]);
eq('all typed', near(sharesOf([0.5, 0.5], ['30', '70'])), [0.3, 0.7]);
eq('all typed, rounded thirds', near(sharesOf([0.4, 0.3, 0.3], ['33.3', '33.3', '33.3'])), [0.3333, 0.3333, 0.3333]);
refuses('140 %', () => sharesOf([0.2, 0.8], ['80', '60']), '140 %');
// "Scale" and "Least exploitable" set one action: 30 / 40 / 30 typed there locked 6 / 64 / 30 until 2026-12-26.
eq('one typed for a fit of one action', [oneTyped([0.1, 0.2, 0.7], [null, '80', null]), oneTyped([0.1, 0.9], ['30', '70']), oneTyped([0.1, 0.9], [null, null])], [1, 0, null]);
eq('typed as the others come out anyway', oneTyped([0.1, 0.2, 0.7], ['2.5', '80', '17.5']), 0 + 1);
refuses('two typed for a fit of one action', () => oneTyped([0.1, 0.2, 0.7], ['30', '40', null]), 'one action');
// "Least EV loss": one field filled is the server's to fit; more, and every number typed is locked, also in proportion to one another.
const solved3 = [0.71, 0.28, 0.01];
eq('ev, one typed: the server', planOf(solved3, [null, null, '50'], 'ev'), { action: 2, share: 0.5 });
eq('ev, all typed, two in proportion: all three', near(planOf([0.71, 0.275, 0.015], ['36', '14', '50'], 'ev').shares ?? []), [0.36, 0.14, 0.5]);
eq('ev, two typed', near(planOf(solved3, ['40', '30', null], 'ev').shares ?? []), [0.4, 0.3, 0.3]);
eq('ev, nothing typed: as it is', near(planOf(solved3, [null, null, null], 'ev').shares ?? []), solved3);
eq('scale, nothing typed: the largest', planOf(solved3, [null, null, null], 'scale'), { action: 0, share: 0.71 });
refuses('scale, two typed', () => planOf(solved3, ['30', '40', null], 'scale'), 'one action');
eq('one typed: the others are the hands\' to set', shownShares(solved3, [null, null, '50'], 'ev'), [null, null, 0.5]);
eq('between two actions the other takes the rest', near(shownShares([0.4, 0.6], ['30', null], 'ev')), [0.3, 0.7]);
eq('two typed: the third takes the rest', near(shownShares(solved3, ['40', '30', null], 'ev')), [0.4, 0.3, 0.3]);
eq('one hand\'s own mix: the numbers', near(shownShares([0.5, 0.25, 0.25], ['20', null, null], null)), [0.2, 0.4, 0.4]);
refuses('all typed, 60 %', () => sharesOf([0.2, 0.8], ['40', '20']), '60 %');
refuses('no number', () => sharesOf([0.2, 0.8], ['-1', null]), '0 to 100');

// The hands of those frequencies: by EV, and the share asked for also where the action has no EV because nobody takes it (after
// "always check" a bet of 50 % locked 0 %).
const deco3 = [{ index: 2 }, { index: 1 }, { index: 0 }]; // all-in, bet, check: the node's order is check, bet, all-in
const got = (hands, shares) => { const f = fillByEv(hands, deco3, shares); const w = hands.reduce((t, x) => t + x.weight, 0); return near([0, 1, 2].map((a) => hands.reduce((t, x) => t + (f[x.hand]?.[a] || 0) * x.weight, 0) / w)); };
const hand = (h, weight, ...action_ev) => ({ hand: h, weight, action_ev });
const three = [hand('AhKh', 1, 1, 3, 2), hand('7h7d', 0.5, 2, 1, 0), hand('5h4h', 1, 0, 0.5, 1)];
eq('filled by EV', got(three, [0.1, 0.5, 0.4]), [0.4, 0.5, 0.1]);
eq('the best hand bets first', near(fillByEv(three, deco3, [0, 0.4, 0.6]).AhKh), [0, 1, 0]);
const never = three.map((x) => ({ ...x, action_ev: [x.action_ev[0], null, null] }));
eq('bets nobody makes', got(never, [0.1, 0.5, 0.4]), [0.4, 0.5, 0.1]);
eq('every hand as often', near(fillByEv(never, deco3, [0, 0.5, 0.5])['7h7d']), [0.5, 0.5, 0]);
eq('one hand without the EV', got([{ ...three[0], action_ev: [1, null, 2] }, three[1], three[2]], [0.1, 0.6, 0.3]), [0.3, 0.6, 0.1]);
// An action a hand never took is worth its best play afterwards (postflop_exploit), as the server's own nodelock has it: fold 50 % where nobody
// folds took half of every hand, deuces full and kings alike.
const always = [['2h2d', 1, 200], ['KhKd', 1, 75], ['3h3d', 0, null]].map(([h, weight, call]) => ({ ...hand(h, weight, null, call), strategy: [0, 1] }));
let askedFor = 0;
const worth = await valued(always, async () => { askedFor++; return { hands: [{ hand: '2h2d', values: [0, 200] }, { hand: 'KhKd', values: [0, 75] }] }; });
eq('the hand that loses least folds', fillByEv(worth, [{ index: 0 }, { index: 1 }], [0.5, 0.5]), { '2h2d': [0, 1], KhKd: [1, 0] });
eq('asked once, and not where every EV is there', [await valued(three, async () => { askedFor++; }), askedFor], [three, 1]);
eq('no answer: the hands as they are', await valued(always, async () => { throw new Error('no'); }), always);

// The nuts never fold, whatever is typed (the server names them): the others make up for them, as far as they can.
const facing = [{ index: 0, token: 'f' }, { index: 1, token: 'c' }];
const river3 = [['8s6s', 9], ['KhKd', 5], ['2h2d', -4]].map(([hand, call]) => ({ hand, weight: 1, action_ev: [0, call] }));
eq('the fold asked for, from the others', fillByEv(river3, facing, [2 / 3, 1 / 3], { unbeaten: ['8s6s'] }), { '8s6s': [0, 1], KhKd: [1, 0], '2h2d': [1, 0] });
// They are placed first: with the calls given to a set of kings first, the straight had only the raise left, and 80 % was missed.
const three80 = [['8s6s', 9, 12], ['KhKd', 5, -9], ['2h2d', -4, -20], ['3h3d', -5, -20], ['4h4d', -6, -20]].map(([hand, call, raise]) => ({ hand, weight: 1, action_ev: [0, call, raise] }));
eq('a rate within reach is reached', fillByEv(three80, [...facing, { index: 2, token: 'b20' }], [0.8, 0.2, 0], { unbeaten: ['8s6s'] }), { '8s6s': [0, 1, 0], KhKd: [1, 0, 0], '2h2d': [1, 0, 0], '3h3d': [1, 0, 0], '4h4d': [1, 0, 0] });
eq('all of it asked', near(fillByEv(river3, facing, [1, 0], { unbeaten: ['8s6s'] })['8s6s']), [0, 1]);
eq('no EV of a fold', near(fillByEv(river3.map((x) => ({ ...x, action_ev: [null, 1] })), facing, [1, 0], { unbeaten: ['8s6s'] })['8s6s']), [0, 1]);
// A bet the solve hardly ever makes: the EVs of the solve are against the few hands it happened to leave there. The server's worth of the call
// says who folds, and a raise nobody makes does not keep a hand from it.
const rareBet = [['QsQh', -3, -40], ['AhTc', 6, 90]].map(([hand, call, raise]) => ({ hand, weight: 1, action_ev: [0, call, raise] }));
eq('folds go by the call alone', fillByEv(rareBet, [...facing, { index: 2, token: 'b20' }], [0.5, 0.5, 0], { call_value: { QsQh: 20, AhTc: -10 } }), { QsQh: [0, 1, 0], AhTc: [1, 0, 0] });
eq('the shares in the node\'s order', filledShares([{ index: 1 }, { index: 0 }], [0.3, 0.7]), [0.7, 0.3]);

// The quiz: an action without an EV was "close", at no loss.
const { grade, postflopDeal, preflopDeal, worthOf } = await load('trainer.js');
eq('the quiz compares the actions by the server\'s word', worthOf([{ hand: '2h2d', action_ev: [0, null] }, { hand: 'KhKd', action_ev: [0, 75] }], { hands: [{ hand: '2h2d', values: [9, 9], worth: [0, 200] }] }).map((x) => x.action_ev), [[0, 200], [0, 75]]);
eq('and by what it has where the server says nothing', worthOf(always, null), always);
const verdicts = (...x) => { const g = grade(...x); return [g.verdict, g.loss]; };
eq('never played, no EV', verdicts([0, 1], [null, 200], 0, 1), ['mistake', 0]);
eq('never played, by its best play', verdicts([0, 1], [0, 200], 0, 1), ['mistake', 200]);
eq('rare and cheap', verdicts([0.01, 0.99], [199.5, 200], 0, 1), ['close', 0.5]);
eq('the best one', verdicts([0, 1], [null, 200], 1, 1), ['best', 0]);
eq('cheap goes by the pot in the EVs\' own unit', [postflopDeal({ hands: always, pot: 300, pot_value: 4 }, []).closeLoss, postflopDeal({ hands: always, pot: 300 }, []).closeLoss], [0.04, 3]);

eq('a nodelocked call that loses is no best play', verdicts([0, 1, 0], [0, -5, 7], 1, 0.15, true), ['mistake', 12]);
eq('nor a call the nodelock leaves out a mistake where it is best', verdicts([1, 0], [0, 4], 1, 0.15, true), ['best', 0]);

// A hand of the quiz comes as often as it is dealt against the other range, not by the player's own reach alone.
const often = (deal, is) => { const real = Math.random; let n = 0; try { for (let i = 0; i < 1000; i++) { Math.random = () => (i + 0.5) / 1000; n += is(deal()) ? 1 : 0; } } finally { Math.random = real; } return n; };
const two = { hands: [{ ...hand('AhKh', 1, 1), ev_weight: 1, strategy: [1] }, { ...hand('7h7d', 1, 1), ev_weight: 4, strategy: [1] }] };
eq('after the flop', often(() => postflopDeal(two, []), (x) => x.cards === '7h7d'), 800);
const classes = [{ w: 1, s: [1], aev: [1] }, { w: 1, s: [1], aev: [1] }];
eq('before it', [null, [1, 3]].map((dealt) => often(() => preflopDeal(classes, [], () => 6, ['22', '32o'], dealt), (x) => x.label === '32o')), [500, 750]);

// Two windows that solve in the same millisecond get two work files: one name for both held one of the spots, and the answer cache
// kept that file for the other one too.
const { unique } = await load('api.js');
const now = Date.now;
Date.now = () => 1;
eq('names made in the same millisecond differ', new Set(Array.from({ length: 50 }, unique)).size, 50);
Date.now = now;
for (const f of readdirSync(jsDir)) for (const line of readFileSync(path.join(jsDir, f), 'utf8').split('\n')) {
  if (/joinPath\(.*Date\.now\(\)|saveTo:.*Date\.now\(\)/.test(line)) bad.push(`${f}: a file named by the time alone (api.js, unique): ${line.trim().slice(0, 90)}`);
}

// The server's classes run from 22 up, the grid from AA down: a class's place on it is range.js cellOf / cellClass, never its index divided.
for (const f of readdirSync(jsDir)) for (const line of readFileSync(path.join(jsDir, f), 'utf8').split('\n')) {
  if (/k % 13\) \*|k \/ 13\) \*/.test(line)) bad.push(`${f}: a hand class drawn at its index (range.js, cellOf): ${line.trim().slice(0, 90)}`);
}

// Windows that share a last solve: a thing goes when no living window shows it, and not before.
const { make, GRACE = 20000 } = await load('holders.js');
const shared = new Map();
const storage = { getItem: (k) => shared.get(k) ?? null, setItem: (k, v) => shared.set(k, v) };
const held = new Map(); // the browser's Web Locks: name -> { over: it is let go, end: lets it go }
const locks = {
  request: async (name, f) => {
    while (held.has(name)) await held.get(name).over;
    let end; const over = new Promise((r) => { end = r; });
    held.set(name, { over, end: () => { held.delete(name); end(); } });
    try { return await Promise.race([f(), over]); } finally { held.delete(name); end(); }
  },
  query: async () => ({ held: [...held.keys()].map((name) => ({ name })) }),
};
let clock = 1e12;
const opened = (id, l = locks) => make({ id, storage, locks: l, now: () => clock });
/** The window shows it no more; whether it goes then. */
const lets = async (w, thing) => { await w.release(thing); return (await w.sweep([], thing)).length === 1; };
const close = (id) => held.get(`theta-window-${id}`).end();
const [winA, winB] = [opened('a'), opened('b')];
await winA.hold('file:1'); await winB.hold('file:1');
eq('another window shows it', await lets(winA, 'file:1'), false);
eq('the last one lets it go', await lets(winB, 'file:1'), true);
await winA.hold('file:2'); await winA.hold('spot:x'); await winB.hold('file:3');
eq('all alive: nothing is left behind', await winB.sweep(), []);
// A reload: the lock is away for a moment, and another window opens or solves on just then.
close('a');
eq('the first sight of a missing lock clears nothing', await winB.sweep(), []);
eq('and asks for another look', winB.unsure?.(), true);
await winB.hold('file:2');
eq('nor does the last one that is sure to live', await lets(winB, 'file:2'), false);
clock += GRACE - 1;
eq('nor a look too soon', await winB.sweep(), []);
const backA = opened('a'); await backA.hold('file:2'); await backA.hold('spot:x');
clock += GRACE;
eq('back from the reload it shows its thing again', [await winB.sweep(), await lets(winB, 'file:2')], [[], false]);
close('a');
eq('its next reload is not counted from the one before', await winB.sweep(), []);
clock += GRACE;
eq('a closed window\'s things, but for what a page shows again', await winB.sweep(['spot:x']), ['file:2']);
eq('nothing left to wait for', winB.unsure?.(), false);
eq('and then those', await winB.sweep(), ['spot:x']);
await winB.hold('file:4'); await opened('c').hold('file:4'); await winB.hold('file:7'); await opened('e').hold('file:7'); await opened('e2').hold('file:8');
close('e'); close('e2');
await opened('e').hold('file:9'); await opened('e2').hold('file:9');
eq('a reloaded window that shows another thing now holds the old one no more', [await winB.sweep(), await lets(winB, 'file:7')], [['file:8'], true]);
close('c');
await winB.sweep();
clock += GRACE;
eq('beside it only a closed window shows it: goes', await lets(winB, 'file:4'), true);
await winB.hold('file:6');
await winB.hold('file:10'); await winB.release('file:10'); await opened('n').hold('file:10');
eq('a window that opens just then keeps it', await winB.sweep([], 'file:10'), []);
eq('one that no other window ever showed goes at once', await lets(winB, 'file:6'), true);
const { ownWorkFile, holders, letGo } = await load('api.js');
// A 2-way spot is closed at once, and letGo says when: its memory is what the next solve is given (the server looks at what is free).
const sent = [];
globalThis.fetch = async (url, init) => { sent.push(`${String(url).split('/api/').pop()} ${init?.body || ''}`); return { ok: true, status: 200, json: async () => ({ result: {} }) }; };
await holders.hold('spot:h1');
const began = performance.now();
await letGo('spot:h1');
eq('the spot is closed', sent, ['postflop_close {"handle":"h1"}']);
eq('and without a wait', performance.now() - began < 200, true);
kept.set('theta.holders', JSON.stringify({ 'spot:h2': ['another'] }));
await holders.hold('spot:h2'); await letGo('spot:h2');
eq('not while another window shows it', sent.length, 1);
eq('only files the page named itself are deleted', ['/w/open/3way-1798272000000-ab12cd.theta', 'C:\\w\\open\\3way-1798272000000-ab12cd.theta', '/w/3way-1798272000000-ab12cd.theta', '/w/open/3way-Kh7d2c5s9h.theta', '/w/open/my spot.theta'].map((f) => ownWorkFile?.(f)), [true, true, false, false, false]);
const plain = opened('d', null);
shared.set('theta.holders', JSON.stringify({ 'file:5': ['gone'] }));
await plain.hold('file:5');
eq('without locks every window counts as alive', [await lets(plain, 'file:5'), await plain.sweep()], [false, []]);

// When a 2-way solve is exact enough: one setting, in every call that takes it, and never over one the call names.
const S = await load('stoprule.js');
const { settings: kept2, stopRule } = await load('settings.js');
eq('each player is the default', stopRule(), 'largest gain');
kept2.set('accuracyOf', 'mean gain');
eq('the saved setting', [stopRule(), S.ruleNow()], ['mean gain', 'mean gain']);
kept2.set('accuracyOf', 'something of a later Theta');
eq('a word nobody knows is the default', stopRule(), 'largest gain');
for (const op of ['postflop_solve', 'postflop_auto_sizing', 'my_hands', 'play_new']) {
  eq(op, S.withStopRule(op, { a: 1 }, 'mean gain'), { a: 1, accuracy_of: 'mean gain' });
}
// An open spot goes on by its own rule: what is done with it names none, whatever the setting says.
for (const op of ['postflop_lock', 'postflop_ladder', 'postflop_trust', 'postflop_resolve', 'postflop_play_as_model']) eq(`${op}: the spot's own`, S.withStopRule(op, { handle: 'h' }, 'mean gain'), { handle: 'h' });
for (const op of ['postflop_report', 'postflop_patterns', 'postflop_best_size']) eq(op, S.withStopRule(op, { spot: { pot: 1 } }, 'mean gain'), { spot: { pot: 1, accuracy_of: 'mean gain' } });
eq('exact flop solves of a preflop hand', S.withStopRule('nash', { postflop: { type: 'realization' } }, 'mean gain').postflop, { type: 'realization', accuracy_of: 'mean gain' });
for (const [op, args] of [['nash', { postflop: { type: 'leafnet' } }], ['nash', {}], ['postflop_node', { handle: 'h' }], ['postflop_solve_multiway', { pot: 1 }]]) eq(`${op} takes none`, S.withStopRule(op, args, 'mean gain'), args);
eq('the call goes first', S.withStopRule('postflop_solve', { accuracy_of: 'mean gain' }, 'largest gain').accuracy_of, 'mean gain');
const both = { exploitability_pct: 0.3, worst_gain: { gain_pct: 0.55 } };
eq('above the target', [S.above(both, 'largest gain', 0.5), S.above(both, 'mean gain', 0.5), S.above(both, 'largest gain', 0), S.above(both, 'largest gain', undefined)], [true, false, false, false]);
eq('the number held', [S.heldPct(both, 'largest gain'), S.heldPct(both, 'mean gain'), S.heldPct({ exploitability_pct: 0.3 }, 'largest gain')], [0.55, 0.3, 0.3]);

if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
