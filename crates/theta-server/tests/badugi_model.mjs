// Run by tests/badugi_model.rs: drives the Badugi study's model (web/app/js/badugimodel.js) in node on made-up answers
// and prints one JSON object: every check as {name, ok, got, want}.
//
//   node tests/badugi_model.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const load = (file) => import(pathToFileURL(path.join(process.argv[2], file)).href);
const M = await load('badugimodel.js');
const { groupFolds } = await load('simsmodel.js');
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });

const bets = (actor, street, pot, took) => ({ actor, street, drawing: false, pot, stack: null, choices: ['fold', 'call', 'raise'], mix: [0.5, 0.2, 0.3], took });
const draws = (actor, street, pot, took) => ({ actor, street, drawing: true, pot, stack: 180, choices: ['draw 0', 'draw 1', 'draw 2', 'draw 3'], mix: [0.1, 0.4, 0.3, 0.2], took });
const answer = (history, now) => ({ history, over: false, hands: [], ...now });

// 4-max: two folds, a raise, a call, and the big blind draws.
const history = [bets('CO', 'pre-draw', 15, 'fold'), bets('BTN', 'pre-draw', 15, 'fold'), bets('SB', 'pre-draw', 15, 'raise'), bets('BB', 'pre-draw', 30, 'call')];
const full = M.walk(null, answer(history, draws('SB', 'pre-draw', 40)));
const cards = M.stripOf(full, 10);
eq('a card a street and a decision, then what comes next', cards.map((c) => c.street || c.pos || c.kind), ['PRE-DRAW', 'CO', 'BTN', 'SB', 'BB', 'DRAW 1', 'SB', 'next']);
eq('pots in big blinds', cards.filter((c) => c.kind === 'street').map((c) => c.pot), [1.5, 4]);
eq('a stack that is never all in is left out', cards.filter((c) => c.kind === 'seat').map((c) => c.stack), [null, null, null, null, 18]);
eq('most aggressive first', cards[1].acts.map((a) => a.label), ['Raise', 'Call', 'Fold']);
eq('standing pat first', cards[6].acts.map((a) => a.label), ['Stand pat', 'Draw 1', 'Draw 2', 'Draw 3']);
eq('each action keeps its own frequency', cards[1].acts.map((a) => a.freq), [0.3, 0.2, 0.5]);
eq('the one taken', cards[1].acts.filter((a) => a.chosen).map((a) => a.token), ['fold']);
eq('the current card', cards.filter((c) => c.status === 'cur').map((c) => c.index), [4]);
eq('folds in a row are one card', groupFolds(cards).filter((c) => c.kind === 'folds').map((c) => [c.from, c.to, c.count, c.freq]), [['CO', 'BTN', 2, 0.25]]);

// Back to the small blind: what came after stays on the strip.
const back = M.walk(full, answer(history.slice(0, 2), bets('SB', 'pre-draw', 15)));
eq('going back keeps the line', [back.steps.length, back.cur], [5, 2]);
eq('cards after it are still to come', M.stripOf(back, 10).filter((c) => c.kind === 'seat').map((c) => c.status), ['past', 'past', 'cur', 'next', 'next']);
eq('following it again keeps it too', M.walk(back, answer(history.slice(0, 3), bets('BB', 'pre-draw', 30))).cur, 3);
const other = M.walk(full, answer([...history.slice(0, 2), bets('SB', 'pre-draw', 15, 'call')], bets('BB', 'pre-draw', 20)));
eq('another choice starts a new line', [other.steps.length, other.cur], [4, 3]);

const exact = M.walk(full, answer(history.slice(0, 2), { ...bets('SB', 'pre-draw', 15), mix: [0, 1, 0] }));
eq('a better answer replaces the numbers and keeps the line', [exact.steps[2].mix, exact.steps[2].took, exact.steps.length], [[0, 1, 0], 'raise', 5]);

// Everyone folds.
const over = M.walk(full, { history: [...history.slice(0, 2), bets('SB', 'pre-draw', 15, 'fold')], over: true, pot: 15, seats: ['BB'] });
eq('the end is a card', M.stripOf(over, 10).slice(-1), [{ kind: 'end', index: 3, status: 'cur', text: 'BB wins 1.5bb' }]);
eq('back from the end', M.walk(over, answer(history.slice(0, 2), bets('SB', 'pre-draw', 15))).end, { pot: 15, seats: ['BB'] });
eq('a showdown', M.ending({ pot: 80, seats: ['SB', 'BB'] }, (x) => `${x}`), 'Showdown for 80');

eq('boxes', ['A234', 'A23', 'A2', 'A'].map(M.boxOf), [['main', 1, 0], ['main', 0, 1], ['low', 0, 1], ['low', 0, 0]]);
eq('a mix is weighed by the hands', M.sum({ choices: ['fold', 'call'] }, [{ weight: 3, chances: [1, 0] }, { weight: 1, chances: [0, 1] }]), { weight: 4, mix: [0.75, 0.25] });

console.log(JSON.stringify({ checks }));
