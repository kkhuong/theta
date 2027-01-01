// Run by tests/paused_features.rs: the pages with a feature of web/app/js/paused.js hidden, and with it brought back.
// Exits 1 and prints the failures.
//
//   node tests/paused_features.mjs WEB_APP_JS_DIR paused | back
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { Node } from './small_page.mjs';

const [jsDir, state] = process.argv.slice(2);
const paused = state === 'paused';
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };

// The switches as they are in the file decide what people see; the test sets both states itself.
const { PAUSED_FEATURES, pausedPageText } = await load('paused.js');
for (const feature of Object.keys(PAUSED_FEATURES)) PAUSED_FEATURES[feature] = paused;

// ---------- the shell: the sections and the shortcuts ----------
Node.prototype.querySelector = () => new Node('span');
Node.prototype.value = '';
Node.prototype.removeAttribute = function (k) { delete this.attrs[k]; };
Object.defineProperty(Node.prototype, 'options', { get() { return this.kids; } });
Object.assign(globalThis, { HTMLInputElement: Node, sessionStorage: localStorage, location: { hash: '#/hands' }, fetch: () => Promise.reject(new Error('no server')) });
document.getElementById = () => null;
window.history = { state: null, replaceState() {} };
const { offeredShortcuts } = await load('main.js');
const bar = document.body.all();
const links = bar.filter((x) => x.tag === 'a' && /^#\//.test(x.attrs.href)).map((x) => x.attrs.href);
const sections = bar.find((x) => x.attrs['aria-label'] === 'Main').kids.map((x) => `${x.textContent} ${x.attrs.href}`);
eq('the sections, each at its first page', sections, paused
  ? ['Sims #/', 'Play #/play', 'Review #/import', 'Tools #/tools']
  : ['Sims #/', 'Play #/play', 'Practice #/practice', 'Review #/hands', 'Tools #/tools']);
for (const page of ['hands', 'practice', 'models']) eq(`${page}: what a saved link says`, pausedPageText(page) !== null, paused);
eq('no page beside them is paused', ['', 'import', 'play', 'tools', 'nothing'].map(pausedPageText), [null, null, null, null, null]);
if (paused) eq('no link to a paused page', links.filter((x) => pausedPageText(x.slice(2))), []);
const keys = new Map(offeredShortcuts());
eq('the keys of the paused pages', keys.get('Everywhere').map(([k]) => k).filter((k) => 'MXO'.includes(k)), paused ? [] : ['M', 'X', 'O']);
eq('the keys of Practice', keys.has('Practice'), !paused);

// ---------- help, reports, models on a spot ----------
const { TOPICS } = await load('help.js');
eq('help names My hands', /My hands/.test(JSON.stringify(TOPICS)), !paused);
const R = await load('reportsettings.js');
const saved = { villain: 'nit', villainTrust: 50, device: 'both' };
eq('a report offers a player model', R.reportSettings({ models: [{ name: 'nit' }] }).some((s) => s.group === 'model'), !paused);
if (paused) eq('a model kept in the report settings is not sent', R.addReport({}, saved, 'spot'), { device: 'both' });
const Models = await load('models.js');
const seats = { seats: { 0: 'nit' }, hero: null, trust: null };
const before = structuredClone(seats);
eq('a model chosen for a seat is sent', Models.modelsArg(seats), paused ? null : { seats: { 0: 'nit' } });
eq('the seats have a Player models section', !!Models.seatModelsSection(seats, ['BTN', 'SB', 'BB'], () => {}), !paused);
eq('what was chosen is kept', seats, before);

const says = (note) => note && [note.kids[0].textContent, note.all().find((x) => x.tag === 'button').textContent];
const solved = { models: { seats: { BTN: { model: 'nit' } } } };
eq('a hand solved with a model says so', says(Models.seatModelsNote(solved, () => {})), paused
  ? ['BTN plays as nit. Player models are paused for now.', 'Take it off and solve again'] : null);
eq('a hand without one says nothing', Models.seatModelsNote({}, () => {}), null);
const sent = [];
const spot = { handle: () => 'pf1', model: () => ({ player: 'IP', model: 'nit' }), busy: () => false, runJobFn: async (...x) => { sent.push(x); return null; } };
const note = Models.playedModelNote(spot);
eq('an open spot with a model says so', says(note), paused ? ['IP plays as nit. Player models are paused for now.', 'Take it off and solve again'] : null);
note?.all().find((x) => x.tag === 'button').on.click[0]();
eq('and takes it off', sent, paused ? [['postflop_play_as_model', { handle: 'pf1', off: true }]] : []);
eq('a spot without one offers none', !!Models.playAsModelSection({ ...spot, model: () => null }), !paused);

// ---------- no way in that does not ask ----------
// A file that runs an operation of these features or links to a page of them asks paused.js, or is the page itself.
const WAYS_IN = /['"`](my_hands|practice_\w+|model_\w+|preflop_trust|postflop_play_as_model)['"`]|#\/(hands|practice|models)\b/;
const code = (f) => readFileSync(path.join(jsDir, f), 'utf8').split('\n').filter((line) => !/^\s*(\/\/|\/?\*)/.test(line)).join('\n');
const OWN_PAGES = ['myhands.js', 'practice.js'];
const NO_WAY_IN = ['stoprule.js']; // (Names the operations that stop by the accuracy rule, and runs none.)
const unasked = readdirSync(jsDir).filter((f) => f.endsWith('.js') && ![...OWN_PAGES, ...NO_WAY_IN].includes(f) && WAYS_IN.test(code(f)) && !code(f).includes("from './paused.js'"));
eq('files with a way in that never ask paused.js', unasked, []);

if (bad.length) console.error(bad.join('\n'));
else console.log('ok');
process.exit(bad.length ? 1 : 0); // (The shell has a clock that never ends.)
