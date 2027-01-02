// How good an answer is, in the app's words (web/app/js/qualitymodel.js): node crates/theta-server/tests/quality.mjs

import assert from 'node:assert/strict';
import { goodText, qualityWords, helpLabel, tooNear } from '../web/app/js/qualitymodel.js';

const quality = (more) => ({ verdict: 'rough', text: 'quality: …', gain: { of: 'hand', pct: 1.2, good_pct: 0.2 }, about_equal_ev: 0.1, ...more });

// A good answer, and one that says nothing of itself, have no note.
assert.equal(qualityWords(quality({ verdict: 'good' })), null);
assert.equal(qualityWords(null), null);
// (A flop decision has the number of the whole hand, and says so; its own says "here".)
for (const [of, later, says] of [['hand', true, true], ['hand', false, false], ['decision', true, false]]) assert.equal(qualityWords(quality({ gain: { of, pct: 1, good_pct: 0.05, rough_pct: 2 } }), { later }).text.includes('the whole hand'), says);

const rough = qualityWords(quality({ not_good: [{ what: 'stopped', text: 'it was stopped' }] }));
assert.equal(rough.title, 'Rough');
assert.equal(rough.text, 'This shows which hands do what, not exactly how often. A player could still win 1.2% of the pot by playing differently.');
assert.deepEqual(rough.more, ['It was stopped.']);

// Sampled: the error is in the number, and what still moves is said.
const sampled = qualityWords(quality({ verdict: 'not_converged', gain: { of: 'all_seats', pct: 2, good_pct: 0.4, rough_pct: 1.6, bb: 0.05, bound: 'at_least' }, moved: { pp: 22.4, target_pp: 5, still: false, line: '[]' } }));
assert.match(sampled.text, /^Don't go by these numbers yet\. The players together could still win at least 0\.05bb, 2% of the pot by playing differently, and some actions were still changing by 22 points\.$/);

// What hardly moves any more is no reason.
assert.doesNotMatch(qualityWords(quality({ moved: { pp: 1, target_pp: 5, still: true, line: '[]' } })).text, /changing/);
assert.doesNotMatch(qualityWords(quality({ moved: { pp: 7, target_pp: 5, still: true, line: '[]' } })).text, /changing/, 'a move that is worth next to nothing');

// Nothing measured never reads as good.
const unknown = qualityWords(quality({ verdict: 'not_measured', gain: null }));
assert.equal(unknown.text, 'How good these numbers are is not known.');

// A rare decision has its mark beside the note: said once, and no note where nothing else is wrong.
const rare = { not_good: [{ what: 'rare_line', text: 'hardly any hand comes here' }] };
assert.equal(qualityWords(quality({ ...rare, gain: { of: 'decision', pct: 0.1, good_pct: 0.2 } }), { marked: true }), null);
const ofTheHand = { ...rare, gain: { of: 'all_seats_before_the_flop', pct: 0.1, good_pct: 0.2 }, not_good: [...rare.not_good, { what: 'later_streets', text: 'not measured' }] };
assert.equal(qualityWords(quality(ofTheHand), { marked: true }), null);
assert.deepEqual(qualityWords(quality(rare), { marked: true }).more, []);
assert.equal(qualityWords(quality(rare), { marked: true, gain: false }).text, 'This shows which hands do what, not exactly how often.');

// One hand: about equal is something the solve says, never what it does not know.
const bb = (x) => `${x}bb`;
assert.match(tooNear([1.2, 1.1, null], 0.2, bb), /about equal: this solve tells EVs apart from 0\.2bb on/);
assert.equal(tooNear([1.2, 0.9], 0.2, bb), '');
assert.equal(tooNear([1.2, 1.1], null, bb), '');
assert.equal(tooNear([1.2], 0.2, bb), '');

assert.equal(helpLabel({ do: 'solve_on', text: '', iterations: 27_000_000 }, true), 'Sample 27 million more');
assert.equal(helpLabel({ do: 'solve_on', text: '', iterations: 600 }), 'Solve 600 more rounds');
assert.equal(helpLabel({ do: 'solve_on', text: '', accuracy: 0.5 }), 'Solve on to 0.5%');
assert.equal(helpLabel({ do: 'solve_spot', text: '', accuracy: 0.1 }), 'Solve on from here');
assert.equal(helpLabel({ do: 'measure', text: '' }), '');
const settled = qualityWords(quality({ verdict: 'good_before_the_flop', gain: { of: 'all_seats_before_the_flop', pct: 3.2, good_pct: 4, rough_pct: 16, bb: 0.08, bound: 'at_most' }, not_good: [{ what: 'later_streets', text: 'how well the play after the flop is solved is not measured' }] }));
assert.deepEqual([settled.title, settled.text, settled.more], ['Good before the flop', 'The players together could still win at most 0.08bb, 3.2% of the pot by playing differently before the flop.', ['How well the play after the flop is solved is not measured.']]);
const good = { verdict: 'good', gain: { of: 'hand', pct: 0.0013, good_pct: 0.2, rough_pct: 2 } };
assert.match(goodText(quality(good)), /^Solved\. A player could still win/);
assert.match(goodText(quality({ ...good, moved: { pp: 1, target_pp: 1.5, still: true, line: '[]' } })), /^Good so far\./, 'a sampled hand is not finished by being good');
console.log('quality: ok');
