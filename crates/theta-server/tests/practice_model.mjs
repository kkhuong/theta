// Run by tests/practice_model.rs: drives Practice's model (web/app/js/practicemodel.js) in node on a practice_round
// item, its practice_grade answer and a practice_score (made-up hands, built by the Rust side through theta-api),
// and prints one JSON object: every check as {name, ok, got, want}.
//
//   node tests/practice_model.mjs WEB_APP_JS_DIR DATA_JSON
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, dataFile] = process.argv.slice(2);
const M = await import(pathToFileURL(path.join(jsDir, 'practicemodel.js')).href);
const D = JSON.parse(fs.readFileSync(dataFile, 'utf8'));
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });

// Numbers as the app writes them.
eq('bb: small', M.bb(1.95), '1.95bb');
eq('bb: big', M.bb(36.8), '36.8bb');
eq('bb: sign', M.bb(0.99, { sign: true }), '+0.99bb');
eq('bb: minus', M.bb(-6.31, { sign: true }), '−6.31bb');
eq('bb: zero has no sign', M.bb(0, { sign: true }), '0bb');
eq('bb: none', M.bb(null), '–');
eq('often', M.often(0.724), '72.4% of the time');
eq('cards', M.cardsText('As4s'), 'A♠4♠');
eq('card faces', M.cardFaces('Td').map((c) => c.rank + c.name), ['Tdiamond']);

// The leaks.
const rows = M.leakRows(D.round.leaks);
eq('leaks: worst first and full bar', [rows[0].label, rows[0].bar], ['Flop, facing a c-bet', 100]);
eq('leaks: misses', rows[0].misses, '1/2');
eq('leaks: lost', rows[0].lost, '0.99bb');
eq('drill label', M.leakShort('Flop · facing a c-bet'), 'facing a c-bet');
eq('round args', M.roundArgs({ review: 1, leak: 'x', hands: '7.4', seed: 12.7 }), { review: 1, by: 'spot', hands: 7, mix_right: true, close_only: false, seed: 12, leak: 'x' });
eq('round args: only', M.roundArgs({ review: 1, only: ['a:0'] }).only, ['a:0']);

// The hand as faced.
const it = D.item;
eq('buttons most aggressive first', M.choiceButtons(it).map((c) => c.name), ['All-in 36.8bb', 'r50 (6.8bb)', 'Call 1.95bb', 'Fold']);
eq('buttons keys', M.choiceButtons(it).map((c) => c.key), ['1', '2', '3', '4']);
const st = M.strip(it);
eq('strip heads', st.map((c) => c.head), ['PREFLOP', 'FLOP', 'BB']);
eq('strip preflop line', st[0].lines.map((l) => `${l.seat} ${l.text}`), ['BTN to 2.2bb', 'BB call 1.2bb']);
eq('strip flop', [st[1].cards.map((c) => c.rank), st[1].lines.map((l) => `${l.seat} ${l.text}`)], [['K', '7', '2'], ['BB check', 'BTN b33 (1.95bb)']]);
eq('strip: facing', st[2].lines[0].text, 'facing b33');
eq('spot card', M.spotCard(it).title, 'BB vs BTN');
eq('table facts', M.tableFacts(it).map((f) => `${f.t} ${f.v}`), ['Pot 7.85bb', 'To call 1.95bb', 'Behind 36.8bb', 'Ante 0.125bb each']);
eq('no ante', M.anteFact({ ante: 0, big_blind: 100 }).v, 'none');
eq('who posts an ante is not said', M.anteFact({ ante: 12.5, big_blind: 100 }).v, '0.125bb');
eq('no ante said, a BB ante', [M.anteFact({ ante: null, big_blind: 100 }).v, M.anteFact({ ante: 100, ante_type: 'bb_blind_first', big_blind: 100 }).v], ['not given', 'BB 1bb']);

// Theta's answer.
const g = D.graded;
const ar = M.answerRows(g);
eq('answer rows', ar.map((r) => [r.name, r.often, r.ev, r.cost]), [
  ['All-in 36.8bb', '0.0% of the time', '−6.31bb', '7.3bb'],
  ['r50 (6.8bb)', '27.6% of the time', '+0.95bb', '0.04bb'],
  ['Call 1.95bb', '72.4% of the time', '+0.99bb', '–'],
  ['Fold', '0.0% of the time', '0bb', '0.99bb'],
]);
eq('picked and best', ar.map((r) => [r.picked, r.best]), [[false, false], [false, false], [false, true], [true, false]]);
const v = M.verdict(g);
eq('verdict', [v.ok, v.text, v.table], [false, 'Miss −0.99bb', 'Fold −0.99bb']);
eq('verdict line', v.line, 'Theta: r50 (6.8bb) 27.6% of the time, Call 1.95bb 72.4% of the time');
eq('values', M.valueRows(g).map((x) => `${x.t} ${x.v}`), ['EV +0.98bb', 'EQ 34.6%', 'EQR 86%', 'Pot odds 19.9%']);
eq('as Theta', M.verdict({ ...g, as_theta: true }).text, 'As Theta');

// The round's score.
const p = M.scorePanel(D.score, 3, [false, true]);
eq('score', [p.right, p.done, p.misses], [1, 2, 1]);
eq('dots', p.dots.map((d) => d.state), ['miss', 'ok', 'now']);
eq('score rows', p.rows.map((r) => `${r.t} ${r.v}`), ['EV lost 0.99bb', 'At the table 0.99bb']);
const e = M.latelyEntry('Mix all', D.score, new Date(2026, 11, 21));
eq('lately', [e.d, e.t, e.s], ['Dec 21', 'Mix all', '1/2']);
eq('lately keeps the newest', M.addLately([{ t: 'a' }, { t: 'b' }], { t: 'c' }, 2).map((x) => x.t), ['c', 'a']);

process.stdout.write(JSON.stringify({ checks }));
