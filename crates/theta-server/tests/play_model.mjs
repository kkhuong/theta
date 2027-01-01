// Run by tests/play_model.rs: drives Play's model (web/app/js/playmodel.js) in node and prints one JSON object of
// results: every check as {name, got, want}, and the play_new requests the new-match form builds, which the Rust
// side sends to theta-api.
//
//   node tests/play_model.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const M = await import(pathToFileURL(path.join(jsDir, 'playmodel.js')).href);
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });

// Blinds in the one compact form, and back.
eq('blinds: BB ante', M.blindsText({ sb: 100, bb: 200, ante: 200, ante_type: 'bb' }), '100/200(200)');
eq('blinds: ante first is a BB ante too', M.blindsText({ sb: 100, bb: 200, ante: 200, ante_type: 'bb_ante_first' }), '100/200(200)');
eq('blinds: ante from everyone', M.blindsText({ sb: 100, bb: 200, ante: 25, ante_type: 'regular' }), '100(25)/200(25)');
eq('blinds: none', M.blindsText({ sb: 100, bb: 200, ante: 0, ante_type: 'none' }), '100/200');
eq('blinds: thousands', M.blindsText({ sb: 5000, bb: 10000, ante: 10000, ante_type: 'bb' }), '5,000/10,000(10,000)');
eq('read: BB ante', M.parseBlinds('100/200(200)'), { sb: 100, bb: 200, ante: 200, ante_type: 'bb' });
eq('read: everyone', M.parseBlinds('100(25)/200(25)'), { sb: 100, bb: 200, ante: 25, ante_type: 'regular' });
eq('read: none, spaces and separators', M.parseBlinds(' 1,000 / 2,000 '), { sb: 1000, bb: 2000, ante: 0, ante_type: 'none' });
eq('read: sb over bb is not blinds', M.parseBlinds('200/100'), null);
eq('read: parts of a chip are not rounded', M.parseBlinds('0.5/1(0.125)'), null);
eq('read: as live rooms write it', M.parseBlinds('1000/2000/2000'), { sb: 1000, bb: 2000, ante: 2000, ante_type: 'bb' });
eq('a size typed', ['1,5', '2.25', '7bb', '1,000', '1.000', 'x', ''].map((t) => M.parseSize(t, 'bb', 100)), [NaN, 225, 700, 100000, 100, NaN, NaN]);
eq('read: half typed is not blinds', M.parseBlinds('100/'), null);
eq('read: two different antes are not blinds', M.parseBlinds('100(25)/200(50)'), null);
for (const l of [{ sb: 50, bb: 100, ante: 100, ante_type: 'bb' }, { sb: 10, bb: 20, ante: 0, ante_type: 'none' }, { sb: 300, bb: 600, ante: 75, ante_type: 'regular' }]) {
  eq(`round trip ${M.blindsText(l)}`, M.parseBlinds(M.blindsText(l)), l);
}
eq('session blinds: live', M.sessionBlinds('live'), '100/200(200)');
eq('session blinds: online', M.sessionBlinds('online'), '100(25)/200(25)');
eq('session blinds: none', M.sessionBlinds('none'), '100/200');
eq('session blinds: custom BB ante 0.5bb', M.sessionBlinds('custom', { anteBb: 0.5, anteType: 'bb' }), '100/200 BB ante 100');

// Levels from CSV, compact lines and JSON.
eq('csv with a header', M.parseLevels('sb,bb,ante,ante_type\n10,20,0,none\n15,30,30,bb\n20,40,5,regular').levels,
  [{ sb: 10, bb: 20, ante: 0, ante_type: 'none' }, { sb: 15, bb: 30, ante: 30, ante_type: 'bb' }, { sb: 20, bb: 40, ante: 5, ante_type: 'regular' }]);
eq('compact lines', M.parseLevels('100/200(200)\n100(25)/200(25)').levels, [{ sb: 100, bb: 200, ante: 200, ante_type: 'bb' }, { sb: 100, bb: 200, ante: 25, ante_type: 'regular' }]);
eq('json with the structure', M.parseLevels('{"starting_stack": 3000, "level_hands": 12, "levels": [{"sb": 10, "bb": 20, "ante": 0}]}'),
  { levels: [{ sb: 10, bb: 20, ante: 0, ante_type: 'none' }], starting_stack: 3000, level_hands: 12 });
for (const first of ['x,200,0', 'small,100,200']) { let why = ''; try { M.parseLevels(`${first}\n100,200,0`); } catch (e) { why = e.message; } eq(`a first line with a number in it is no header: ${first}`, why.includes('blinds are numbers'), true); }
let err = null;
try { M.parseLevels('nothing here'); } catch (e) { err = e.message; }
eq('no levels is an error', !!err, true);
// Nothing about an ante is assumed.
const refused = (t) => { try { M.parseLevels(t); return 'taken'; } catch (e) { return e.message; } };
eq('a level without its ante, or without who posts it', ['10,20', '[{"sb": 10, "bb": 20}]', '10,20,5', '10,20,5,none', '[{"sb": 10, "bb": 20, "ante": 5}]'].map((t) => /(say the ante|without its type)/.exec(refused(t))?.[0]), ['say the ante', 'say the ante', 'without its type', 'without its type', 'without its type']);
eq('csv with thousands', M.parseLevels('1,000, 2,000, 2,000, bb\n1500\t3,000\t3000\tbb').levels, [{ sb: 1000, bb: 2000, ante: 2000, ante_type: 'bb' }, { sb: 1500, bb: 3000, ante: 3000, ante_type: 'bb' }]);
for (const [t, part] of [['1,000,2,000,2,000', 'A comma stands between the columns'], ['12,5; 25; 0', 'Use a point for decimals: 12.5.'], ['100/200(150)', 'Who posts the ante of 150'], ['10,x,0', '"x" is not a number'], ['10,20,0\nfoo,bar', 'blinds are numbers']]) eq(`refused: ${t}`, refused(t).includes(part), true);
for (const [t, part] of [['1,2,0,5', 'decimals have a point'], ['1,2,0,5,none', 'decimals have a point'], ['1.5,3,3,bb', 'whole chips'], ['100,50,0', 'larger than the big blind'], ['[{"sb":0.5,"bb":1,"ante":0}]', 'whole chips']]) eq(`levels "${t}" refused`, refused(t).includes(part) || refused(t), true);
eq('levels as csv round trip', M.parseLevels(M.levelsCsv([{ sb: 50, bb: 100, ante: 100, ante_type: 'bb' }])).levels, [{ sb: 50, bb: 100, ante: 100, ante_type: 'bb' }]);

// The levels table and the match request.
const live = [[100, 200], [100, 300], [200, 400]].map(([sb, bb]) => ({ sb, bb, ante: bb, ante_type: 'bb' }));
const form = { stack: 20000, pace: 'time', every: 20, countThinking: true, levels: live, timeMs: 10000 };
eq('rows by time', M.levelRows(form).map((r) => [r.blinds, r.at, r.depth]), [['100/200(200)', '0:00', '100bb'], ['100/300(300)', '0:20', '66.7bb'], ['200/400(400)', '0:40', '50bb']]);
eq('rows by hands', M.levelRows({ ...form, pace: 'hands', every: 10 }).map((r) => r.at), ['hand 1', 'hand 11', 'hand 21']);
eq('rows when the blinds stay', M.levelRows({ ...form, pace: 'same' }).map((r) => [r.blinds, r.at]), [['100/200(200)', 'whole match']]);
eq('rows: an hour', M.levelRows({ ...form, every: 30 })[2].at, '1:00');
eq('first 8 rows unless all', M.levelRows({ ...form, levels: Array(12).fill(live[0]) }).length, 8);
eq('all rows', M.levelRows({ ...form, levels: Array(12).fill(live[0]) }, { all: true }).length, 12);
eq('problem: stack', M.matchProblem({ ...form, stack: 40000 }), 'Starting stack: at most 32,767 chips');
eq('problem: half a hand', M.matchProblem({ ...form, pace: 'hands', every: 2.5 }), 'Hands per level: a whole number');
eq('problem: none', M.matchProblem(form), null);
eq('a custom ante is asked for', [{}, { anteBb: 0.2 }, { anteBb: 0.2, anteType: 'bb' }, { anteBb: 0 }].map((x) => [M.sessionProblem({ stackBb: 40, ante: 'custom', anteBb: '', anteType: '', ...x }), M.sessionBlinds('custom', x)]), [['Ante: enter its size, 0 for none', '100/200(?)'], ['Ante: choose who posts it', '100/200(?)'], [null, '100/200 BB ante 40'], [null, '100/200']]);
eq('problem: session stack', M.sessionProblem({ stackBb: 5, ante: 'none' }), 'Stack: 10 to 200bb');
const requests = {
  match_time: M.matchArgs(form),
  match_hands: M.matchArgs({ ...form, pace: 'hands', every: 10, countThinking: false }),
  match_same: M.matchArgs({ ...form, pace: 'same' }),
  session_live: M.sessionArgs({ stackBb: 40, ante: 'live', timeMs: 3000 }),
  session_custom: M.sessionArgs({ stackBb: 60, ante: 'custom', anteBb: 0.2, anteType: 'bb_ante_first', anteMode: 'on_top', timeMs: 1000, seed: 5 }),
};
eq('match by time sends level_minutes', requests.match_time.tournament.level_minutes, 20);
eq('match by hands sends level_hands', requests.match_hands.tournament.level_hands, 10);
eq('fixed blinds: one level', requests.match_same.tournament.levels.length, 1);

// Bet sizes: bNN as % of the pot, rNN the raise as % of the pot after calling (the owner's example: BB facing b20
// (1.2bb) into 7.3bb, r33 is 4bb and r55 5.9bb).
const flop = { street: 'flop', pot_bb: 3, bets_bb: { you: 0, theta: 0 }, big_blind: 200 };
eq('b75', M.sizeName(2.25, flop), 'b75');
eq('b33', M.sizeName(1, flop), 'b33');
const facing = { street: 'flop', pot_bb: 7.3, bets_bb: { you: 0, theta: 1.2 }, big_blind: 200 };
eq('r33', M.sizeName(4, facing), 'r33');
eq('r55', M.sizeName(5.9, facing), 'r55');
eq('preflop sizes have no name', M.sizeName(2.5, { ...flop, street: 'preflop' }), '');
const hd = {
  ...flop,
  legal: { fold: false, check: true, call: null, raise: { min: 200, max: 7600, min_bb: 1, max_bb: 38, is_bet: true },
    presets: [{ label: '33%', to: 200, to_bb: 1 }, { label: '50%', to: 300, to_bb: 1.5 }, { label: '75%', to: 450, to_bb: 2.25 }, { label: 'Pot', to: 600, to_bb: 3 }, { label: 'All-in', to: 7600, to_bb: 38 }] },
};
eq('chips: all-in first, then largest first', M.betChips(hd).map((c) => c.name), ['All-in', 'b100', 'b75', 'b50', 'b33']);
eq('bet label', M.submitLabel(M.sizeState(hd, 200), 'bb', 200), 'Bet 1bb (b33)');
eq('bet label in chips', M.submitLabel(M.sizeState(hd, 450), 'chips', 200), 'Bet 450 (b75)');
eq('all-in label', M.submitLabel(M.sizeState(hd, 7600), 'bb', 200), 'All-in 38bb');
eq('too small is not a bet', M.sizeState(hd, 100).ok, false);
eq('not a number is not a bet', M.submitLabel(M.sizeState(hd, NaN), 'bb', 200), 'Bet');
const raise = { ...facing, legal: { raise: { min: 480, max: 7600, is_bet: false } } };
eq('raise label', M.submitLabel(M.sizeState(raise, 1200), 'bb', 200), 'Raise to 6bb');
eq('size field in bb', M.parseSize('2.25', 'bb', 200), 450);
eq('size field in chips', M.parseSize('1,450', 'chips', 200), 1450);
eq('size field with a unit', M.parseSize('3bb', 'bb', 200), 600);
eq('size field junk', Number.isNaN(M.parseSize('abc', 'bb', 200)), true);
eq('step is half a big blind', M.stepChips(200), 100);

// Amounts: units with no space.
eq('bb', M.amount(7.3), '7.3bb');
eq('bb trims zeros', M.amount(38), '38bb');
eq('chips', M.amount(2.25, 'chips', 200), '450');
eq('signed', M.signedAmount(-52, 'bb'), '−52.0bb');
eq('signed chips', M.signedAmount(1, 'chips', 200), '+200');
eq('clock', M.clock(872000), '14:32');

// The review: labels in our notation, an unsettled decision shown, not graded.
const dflop = { street: 1, pot_bb: 3, to_call_bb: 0 };
eq('review bet', M.reviewLabel('Bet 2.2bb', dflop), 'b73 (2.2bb)');
eq('review raise', M.reviewLabel('Raise to 4bb', { street: 1, pot_bb: 7.3, to_call_bb: 1.2 }), 'r33 (4bb)');
eq('review preflop raise', M.reviewLabel('Raise to 2.5bb', { street: 0, pot_bb: 2.5, to_call_bb: 0.5 }), 'Raise 2.5bb');
eq('review in chips', M.reviewLabel('Bet 2.2bb', dflop, 'chips', 200), 'b73 (440)');
eq('verdict', M.verdictOf({ verdict: 'small mistake' }).text, 'Small mistake');
eq('unsettled by the verdict', M.verdictOf({ verdict: 'unsettled', settled: false }).text, 'Unsettled');
eq('unsettled by settled', M.isUnsettled({ verdict: 'best', settled: false }), true);
eq('settled', M.isUnsettled({ verdict: 'best', settled: true }), false);
eq('old reviews have no settled field', M.isUnsettled({ verdict: 'mistake' }), false);
eq('line in the second person', M.lineText('You calls 0.5bb, theta checks | Flop, You bets 2.2bb'), 'You call 0.5bb, theta checks | Flop, You bet 2.2bb');
eq('board at the turn', M.boardAt(['Ah', 'Ac', '9h', '2d', '3s'], 2), ['Ah', 'Ac', '9h', '2d']);

// Seats: you bottom centre; the 9-max phone felt of the design (PhonePlay9); heads-up opposite.
const r2 = (p) => p.map((x) => Math.round(x * 100) / 100);
eq('heads-up desktop', M.seatMap(2).map((s) => r2(s.desk)), [[50, 87], [50, 15]]);
eq('heads-up phone', M.seatMap(2).map((s) => s.phone), [[50, 88], [50, 13]]);
eq('9-max phone', M.seatMap(9).map((s) => s.phone.map((x) => Math.round(x))), [[50, 89], [16, 75], [14, 53], [16, 31], [35, 12], [65, 12], [84, 31], [86, 53], [84, 75]]);
eq('9-max desktop: 40 degrees apart', r2(M.seatMap(9)[1].desk), r2([50 + 44 * Math.cos((130 * Math.PI) / 180), 51 + 36 * Math.sin((130 * Math.PI) / 180)]));
eq('6-max has six seats on both', M.seatMap(6).filter((s) => s.desk && s.phone).length, 6);
eq('bets toward the centre', M.toward([50, 15], [50, 51], 0.5), [50, 33]);

// Seat tags.
const log = [
  { who: 'theta', street: 'preflop', kind: 'small_blind', amount_bb: 0.5, to_bb: 0.5 },
  { who: 'you', street: 'preflop', kind: 'big_blind', amount_bb: 1, to_bb: 1 },
  { who: 'you', street: 'preflop', kind: 'ante', amount_bb: 1, to_bb: 1 },
  { who: 'theta', street: 'preflop', kind: 'raise', amount_bb: 2, to_bb: 2.5 },
  { who: 'you', street: 'flop', kind: 'check', amount_bb: 0, to_bb: 0 },
];
eq('tag: posts (the ante is not a tag)', M.seatTag(log, 'you', 'preflop'), 'Posts 1bb');
eq('tag: raises to', M.seatTag(log, 'theta', 'preflop'), 'Raises 2.5bb');
eq('tag: checks', M.seatTag(log, 'you', 'flop'), 'Checks');
eq('tag: nothing yet', M.seatTag(log, 'theta', 'flop'), '');
eq('tank ring', M.tankShare(2500, 10000), 0.25);

process.stdout.write(JSON.stringify({ checks, requests }));
