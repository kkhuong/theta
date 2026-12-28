// Run by tests/problems.rs: what the app makes of an error (web/app/js/problem.js, and the forms that check before they send:
// postflopform.js, tourney.js). argv[2] = web/app/js.
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const jsDir = process.argv[2];
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const P = await load('problem.js');
const F = await load('postflopform.js');
const T = await load('tourney.js');
const bad = [];
const eq = (name, got, want) => { if (JSON.stringify(got) !== JSON.stringify(want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const parts = (p) => [p.plain, p.fix, p.field, p.code, p.details];

// The server's fields are shown, the text goes behind "Details".
const told = P.problemOf({ error: 'the OOP range is empty', code: 'range_empty', plain: "OOP's range is empty.", fix: 'Add hands to it.', field: 'oop_range' }, { status: 400 });
eq('told', parts(told), ["OOP's range is empty.", 'Add hands to it.', 'oop_range', 'range_empty', 'the OOP range is empty']);
eq('told: one message', told.message, "OOP's range is empty. Add hands to it.");
eq('told: status', told.status, 400);
// An error nobody described keeps its text, as a sentence, and has no details to repeat.
eq('undescribed', parts(P.problemOf({ error: 'the name is taken' })), ['The name is taken.', '', null, null, '']);
eq('undescribed: a file first', P.problemOf({ error: 'spot.theta: no room left' }).plain, 'spot.theta: no room left.');
// What a program prints is never the message, and never lost.
for (const text of ['the gain is NaN', 'x is undefined', '{"error": 1}', "thread 'x' panicked at y", 'invalid type: null, expected f64']) {
  const p = P.problemOf({ error: text });
  eq(`not words: ${text}`, [p.plain, p.details], [P.INTERNAL.plain, text]);
}
eq('no answer at all', [P.problemOf(null, { status: 502 }).plain, P.problemOf(null, { status: 502 }).details], [P.INTERNAL.plain, 'HTTP 502']);
let own; try { null.x; } catch (e) { own = P.asProblem(e); }
eq('a script fault', [own.plain, /^TypeError: /.test(own.details)], [P.INTERNAL.plain, true]);
eq('a problem stays', P.asProblem(told) === told, true);
eq('plain Error', P.asProblem(new Error('Nothing to save.')).message, 'Nothing to save.');
eq('about', [P.about('Nodelock', told).plain, P.about('Nodelock', told).field], ["Nodelock: OOP's range is empty.", 'oop_range']);
eq('stopped is a note', [P.isStop({ code: 'stopped' }), P.isStop(told)], [true, false]);

// The field's names, the exact one first.
eq('field names', P.fieldNames('bets.river.bet'), ['bets.river.bet', 'bets.river', 'bets']);
eq('field names: none', P.fieldNames(null), []);
const form = ['board', 'oop_range', 'ip_range', 'bets.flop.bet', 'bets.river.bet', 'equity.other_stacks.left equity.other_stacks', 'equity.other_stacks.average equity.other_stacks', 'equity.payouts'].map((arg) => ({ dataset: { arg } }));
const marked = (field) => P.controlsOf(field, form).map((x) => x.dataset.arg.split(' ')[0]);
eq('control: its own', marked('bets.river.bet'), ['bets.river.bet']);
eq('control: the nearest', marked('bets.river.raise'), ['bets.river.bet']);
eq('control: a group', marked('bets'), ['bets.flop.bet']);
eq('control: both ranges', marked('ranges'), ['oop_range', 'ip_range']);
eq('control: one of several names', [marked('equity.other_stacks'), marked('equity.other_stacks.average')], [['equity.other_stacks.left'], ['equity.other_stacks.average']]);
eq('control: none', [marked('device'), marked(null)], [[], []]);

// A solve ended by a person or a limit says how good it is.
eq('stopped', P.stopText({ exploitability_pct: 14.2, run: { cancelled: true } }), 'Stopped. The strategy so far is accurate to 14% of the pot on average.');
eq('time', P.stopText({ exploitability_pct: 0.914, run: { stopped_by: 'time' } }), 'Out of time. The strategy is accurate to 0.91% of the pot on average.');
eq('iterations', P.stopText({ exploitability_pct: 0.914, run: { converged: false } }), 'Out of iterations. The strategy is accurate to 0.91% of the pot on average.');
// The weaker side is the one whose strategy leaves the other's gain open: BTN could gain, so BB.
const uneven = { exploitability_pct: 0.3, worst_gain: { player: 'ip', gain: 0.03, gain_pct: 0.55, seat: 'BTN' }, weaker_side: { player: 'oop', gain_pct: 0.55, seat: 'BB' } };
eq('weaker side: seats', P.weakerSide(uneven), { text: 'weaker side: BB, 0.55%', tip: "BTN could still win 0.55% of the pot more against BB's strategy as it is." });
eq('weaker side: beside', P.stopText({ ...uneven, run: { stopped_by: 'time' } }), 'Out of time. The strategy is accurate to 0.3% of the pot on average (weaker side: BB, 0.55%).');
eq('weaker side: no seats', P.weakerSide({ accuracy: { exploitability_pct: 0.7, worst_gain: { player: 'oop', gain_pct: 1.234 }, weaker_side: { player: 'ip', gain_pct: 1.234 } } }, 1), { text: 'weaker side: in position, 1.2%', tip: 'The player out of position could still win 1.2% of the pot more against the in-position strategy as it is.' });
eq('weaker side: equal to the digits shown', P.weakerBeside({ ...uneven, exploitability_pct: 0.549 }), '');
eq('weaker side: an answer of before', [P.weakerSide({ exploitability_pct: 0.3 }), P.weakerSide(null), P.weakerSide({ weaker_side: null })], [null, null, null]);
eq('stopped before a check', P.stopText({ exploitability_pct: null, run: { cancelled: true } }), 'Stopped. The strategy so far is not measured yet.');
eq('reached', P.stopText({ exploitability_pct: 0.3, run: { converged: true, stopped_by: 'target' } }), null);
eq('settled', P.stopText({ exploitability_pct: 0.3, run: { converged: false, stopped_by: 'settled' } }), null);

// A report's flops nobody can be dealt on.
const out = (n) => ({ skipped_flops: Array.from({ length: n }, (_, i) => ({ flop: `K${i}`, weight: 1, why: 'The two players can never both have a hand here.' })) });
eq('no flop left out', [P.skippedText({ flops: [] }), P.skippedText(null)], [null, null]);
eq('one flop left out', P.skippedText(out(1)), '1 flop left out: K0. On K0: The two players can never both have a hand here.');
eq('many left out', P.skippedText(out(14)).startsWith('14 flops left out: K0, K1, K2, K3, K4, K5, K6, K7, K8, K9, K10, K11 and 2 more.'), true);

// The forms: the field and what to do, before anything is sent.
const caught = (f) => { try { f(); return null; } catch (e) { return [e instanceof P.Problem, e.field, !!e.fix]; } };
const icm = { ...F.DEFAULT_FORM, model: 'icm', stack: 97, payouts: '50, 30, 20' };
eq('icm: fine', caught(() => F.limitArgs(icm)), null);
eq('icm: no payouts', caught(() => F.limitArgs({ ...icm, payouts: '' })), [true, 'equity.payouts', true]);
eq('icm: a word', caught(() => F.limitArgs({ ...icm, payouts: '50, x' })), [true, 'equity.payouts', true]);
eq('icm: all 0', caught(() => F.limitArgs({ ...icm, payouts: '0, 0' })), [true, 'equity.payouts', true]);
eq('icm: others a word', caught(() => F.limitArgs({ ...icm, others: '40, abc' })), [true, 'table.other_stacks', true]);
eq('icm: others negative', caught(() => F.limitArgs({ ...icm, others: '-40' })), [true, 'table.other_stacks', true]);
eq('icm: short', caught(() => F.limitArgs({ ...icm, behind: '20, 97' })), [true, 'table.stacks', true]);
const later = (f) => f().then(() => null, (e) => [e instanceof P.Problem, e.field, !!e.fix]);
const quick = { ...T.defaultQuick(), anteKind: 'bb', ante: 2000, payouts: [50, 30, 20] };
quick.stacks = quick.stacks.map((s, i) => (i === 1 ? 0 : s));
eq('quick: a seat without a stack', await later(() => T.requestOf(quick, null)), [true, 'stacks.1', true]);
eq('quick: no big blind', await later(() => T.requestOf({ ...quick, bb: 0 }, null)), [true, 'big_blind', true]);

// A solve whose file was not written is no answer to a page: what a page does next (show the file, delete the one before, say "Saved")
// happens only after a file was really written. In one place for every call.
const kept = { ev: 1 };
eq('written', P.written(kept) === kept, true);
let unwritten; try { P.written({ ev: 1, save_error: 'x.theta: No space left on device' }); } catch (e) { unwritten = e; }
eq('not written', [unwritten instanceof P.Problem, unwritten?.code, unwritten?.details, !!unwritten?.fix], [true, 'not_saved', 'x.theta: No space left on device', true]);
const A = await load('api.js');
const answer = (body) => { globalThis.fetch = async () => ({ ok: true, status: 200, headers: { get: () => 'application/json' }, json: async () => body, text: async () => JSON.stringify(body) }); };
const failsWith = (f) => f().then(() => null, (e) => e.code);
answer({ result: { save_error: 'No space' } });
eq('a call', [await failsWith(() => A.run('postflop_load_multiway', {})), await failsWith(() => A.call('load', {}))], ['not_saved', 'not_saved']);
answer({ state: 'done', result: { save_error: 'No space' } });
eq('a job', await failsWith(() => A.jobs.status(1)), 'not_saved');
answer({ state: 'done', result: kept });
eq('a job that wrote its file', (await A.jobs.status(1)).result, kept);

// An event of the app's own that is sent has somebody who listens (theta:show-arg had nobody).
const code = readdirSync(jsDir).filter((f) => f.endsWith('.js')).map((f) => readFileSync(path.join(jsDir, f), 'utf8')).join('\n');
const sentEvents = [...code.matchAll(/new CustomEvent\('([^']+)'/g)].map((m) => m[1]);
eq('events are sent', sentEvents.length > 2, true);
eq('events nobody hears', sentEvents.filter((e) => !code.includes(`addEventListener('${e}'`)), []);

if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
