// Run by tests/paused_features.rs: the pages with a feature of web/app/js/paused.js hidden, and with it brought back.
// Exits 1 and prints the failures.
//
//   node tests/paused_features.mjs WEB_APP_JS_DIR paused | back
import { readFileSync } from 'node:fs';
import { appFiles } from './app_files.mjs';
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
const { PAGES_OF_FEATURES, PAUSED_FEATURES, OPERATIONS_OF_FEATURES, isOperationPaused, linkTo, pausedPageText } = await load('paused.js');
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
for (const page of Object.keys(PAGES_OF_FEATURES)) eq(`${page}: what a saved link says, and a link to it`, [pausedPageText(page) !== null, linkTo(page)], paused ? [true, null] : [false, `#/${page}`]);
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
const solved = { seats: ['BU', 'SB', 'BB'], models: { seats: { BU: { model: 'nit' } } } };
eq('a hand solved with a model says so', says(Models.seatModelsNote(solved, () => {})), paused
  ? ['BTN plays as nit. Player models are paused for now.', 'Take it off and solve again'] : null);
eq('a hand without one says nothing', Models.seatModelsNote({}, () => {}), null);
const panel = Models.preflopModelsPanel({ ...solved, models: { ...solved.models, nodes: [] } }, '[]', { takeOff() {} }).textContent;
eq('beside the decision too, its seat in our name', [/Take it off and solve again/.test(panel), /BTN: nit/.test(panel)], [paused, true]);
const sent = [];
const spot = { handle: () => 'pf1', model: () => ({ player: 'IP', model: 'nit' }), toStudy: () => false, busy: () => false, runJobFn: async (...x) => { sent.push(x); return null; } };
const note = Models.playedModelNote(spot);
eq('an open spot with a model says so', says(note), paused ? ['IP plays as nit. Player models are paused for now.', 'Take it off and solve again'] : null);
note?.all().find((x) => x.tag === 'button').on.click[0]();
eq('and takes it off', sent, paused ? [['postflop_play_as_model', { handle: 'pf1', off: true }]] : []);
const toStudy = Models.playedModelNote({ ...spot, toStudy: () => true });
eq('a file to study has no button that can only fail', toStudy && [toStudy.textContent, toStudy.all().some((x) => x.tag === 'button')], paused ? ['IP plays as nit. Player models are paused for now. Solve it again to take the model off.', false] : null);
eq('a spot without one offers none', !!Models.playAsModelSection({ ...spot, model: () => null }), !paused);

// ---------- no way in that does not ask ----------
// Every match counts, not every file: a link asks linkTo, a page's module is loaded by main.js alone, and of models.js other pages take only
// the parts that ask paused.js themselves (tested above). The pages and their modules are read from paused.js and main.js.
const source = (f) => readFileSync(path.join(jsDir, f), 'utf8').split('\n').filter((line) => !/^\s*(\/\/|\/?\*)/.test(line)).join('\n');
const pages = Object.keys(PAGES_OF_FEATURES);
const moduleOf = Object.fromEntries(pages.map((page) => [page, new RegExp(`^ +${page}: .*import\\('\\./(\\w+\\.js)'\\)`, 'm').exec(source('main.js'))?.[1]]));
eq('every page that can be paused is one of main.js', Object.entries(moduleOf).filter(([, file]) => !file), []);
const MODEL_PARTS = ['seatModelsSection', 'seatModelsNote', 'modelsArg', 'preflopModelsPanel', 'playAsModelSection', 'playedModelNote'];
// My hands and Practice link to each other: both are there or neither.
const MAY_LINK = [moduleOf.hands, moduleOf.practice];
const modules = Object.values(moduleOf).join('|').replaceAll('.', '\\.');
const ADDRESS = new RegExp(`#/(${pages.join('|')})\\b`, 'g');
const LOADED = new RegExp(`import\\(\\s*['"\`]\\.{1,2}/(${modules})`, 'g');
const TAKEN = new RegExp(`(?:import|export)\\s+([^;]*?)\\s+from\\s+['"]\\.{1,2}/(${modules})['"]`, 'g');
// An operation of these features is run by their own pages, or on a line that asks.
const operations = Object.values(OPERATIONS_OF_FEATURES).flat();
const OPERATION = new RegExp(`['"\`](${operations.join('|')})['"\`]`, 'g');
const families = [...readFileSync(path.join(jsDir, '../../../types/operations.d.ts'), 'utf8').matchAll(/^ {2}(my_hands|practice_\w+|model_\w+|preflop_trust|postflop_play_as_model): /gm)].map((m) => m[1]);
eq('the operations are all of the server\'s', [...operations].sort(), [...new Set(families)].sort());
eq('the API console leaves them out', operations.filter(isOperationPaused), paused ? operations : []);
eq('and no other', ['nash', 'postflop_trust', 'postflop_lock'].filter(isOperationPaused), []);
const RUNS_NO_WAY_IN = {
  'main.js': ['my_hands', 'model_list', 'postflop_play_as_model', 'preflop_trust'], // the server has them: NEEDS_OPERATIONS
  'stoprule.js': ['my_hands'], // it stops by the accuracy rule
  'preflop.js': ['preflop_trust'], // the trust panel of preflopModelsPanel, which asks
};
/** The ways into a page that can be paused, in the code of `file`, that do not ask. */
function waysIn(file, text) {
  const links = MAY_LINK.includes(file) ? [] : [...text.matchAll(ADDRESS)].map((m) => m[0]);
  const loads = file === 'main.js' || MAY_LINK.includes(file) ? [] : [...text.matchAll(LOADED)].map((m) => m[0]);
  const takes = [...text.matchAll(TAKEN)].filter(([, names]) => !/^\{.*\}$/s.test(names) || names.slice(1, -1).split(',').some((x) => x.trim() && !MODEL_PARTS.includes(x.trim()))).map((m) => m[0]);
  const runs = Object.values(moduleOf).includes(file) ? [] : text.split('\n').filter((line) => !line.includes('isPaused('))
    .flatMap((line) => [...line.matchAll(OPERATION)].map((m) => m[1])).filter((name) => !RUNS_NO_WAY_IN[file]?.includes(name));
  return [...links, ...loads, ...takes, ...runs].map((way) => `${file}: ${way}`);
}
const files = appFiles(jsDir).filter((f) => f !== 'paused.js');
eq('ways in that do not ask paused.js', files.flatMap((f) => waysIn(f, source(f))), []);
// The check itself: each of these, put into any file but the pages' own, is found.
for (const file of files.filter((f) => !MAY_LINK.includes(f))) {
  const forgotten = [...pages.map((page) => `location.hash = '#/${page}';`), "import { modelsPage } from './models.js';", "import * as hands from './myhands.js';", "import * as hands from '../myhands.js';", ...(file === 'main.js' ? [] : ["import('./myhands.js');"]), ...(file === moduleOf.models ? [] : ["run('practice_round', {});"])];
  for (const way of forgotten) if (waysIn(file, `${source(file)}\n${way}`).length !== 1) bad.push(`the check misses ${way} in ${file}`);
}

if (bad.length) console.error(bad.join('\n'));
else console.log('ok');
process.exit(bad.length ? 1 : 0); // (The shell has a clock that never ends.)
