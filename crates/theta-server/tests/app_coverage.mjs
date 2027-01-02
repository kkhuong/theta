// Run by tests/app_coverage.rs: every operation and every argument of the schema (theta_api::operations) has its
// line in tests/data/app_coverage.tsv: a place in the app, or a reason why not. Exits 1 and prints what is wrong.
//
//   node tests/app_coverage.mjs OPS_JSON WEB_APP_JS_DIR TABLE.tsv              check
//   node tests/app_coverage.mjs OPS_JSON WEB_APP_JS_DIR TABLE.tsv --markdown   the list, as Markdown (results/)
//
// A line of the table: name <tab> state <tab> where or why. The name is the operation, or operation.argument with nested
// ones by dots ("postflop_solve.caps.max_bet", "[]" for a list's entries). States:
//   app    in the app; where: the module that sends it ("postflopform.js", "postflop/side.js", or "postflopform.js#word" when the code names
//          it by another word, or a function makes it). The module must make an argument of that name (function holds
//          below), or hold that other word, outside comments.
//   part   in the app but fixed, or only some of its values; where as for app, then " | " and what is missing
//   todo   not in the app yet, and it should be; what for
//   out    not in the app on purpose; the reason
//   as     like another block of the schema, name for name (load.tree as nash.tree); a name the other does not have is missing
// "argument=value" (out): a value of a choice the app does not send.
// "name.*" stands for everything under name (out, todo and as only); the longest name wins.
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { appFiles } from './app_files.mjs';

const [opsFile, jsDir, tableFile, mode] = process.argv.slice(2);
const STATES = ['app', 'part', 'todo', 'out', 'as'];
const bad = [];

/** Every name of the schema -> its schema (the operation itself included). */
function names(ops) {
  const out = new Map();
  const walk = (s, at) => {
    for (const [k, v] of Object.entries(s?.properties || {})) {
      if (!out.has(at + k)) out.set(at + k, v);
      walk(v, `${at}${k}.`);
      if (v.items && !Array.isArray(v.items)) walk(v.items, `${at}${k}[].`);
    }
    for (const c of ['oneOf', 'anyOf', 'allOf']) for (const x of s?.[c] || []) walk(x, at);
  };
  for (const o of ops) { out.set(o.name, o); walk(o.input_schema, `${o.name}.`); }
  return out;
}

const all = names(JSON.parse(readFileSync(opsFile, 'utf8')).operations);
const source = new Map(appFiles(jsDir)
  .map((f) => [f, readFileSync(path.join(jsDir, f), 'utf8').replace(/\/\*[\s\S]*?\*\//g, ' ').replace(/(^|\s)\/\/.*$/gm, ' ')]));

const table = new Map();
readFileSync(tableFile, 'utf8').split(/\r?\n/).forEach((line, i) => {
  if (!line || line.startsWith('#')) return;
  const [name, state, text] = line.split('\t');
  if (!STATES.includes(state) || !text?.trim()) return bad.push(`line ${i + 1}: "${line}": name, state (${STATES.join(', ')}) and where or why, separated by tabs`);
  if (table.has(name)) bad.push(`line ${i + 1}: ${name} twice`);
  table.set(name, { state, text: text.trim(), used: false });
});

/** The table's line for a name: its own, else the closest "parent.*". */
function lineOf(name) {
  if (table.has(name)) return [name, table.get(name)];
  for (let at = name; at.includes('.');) {
    at = at.slice(0, at.lastIndexOf('.'));
    for (const n of [`${at}.*`, `${at.replace(/\[\]$/, '')}.*`]) if (table.has(n)) return [n, table.get(n)];
  }
  return [null, null];
}

/** Whether a module names a word where an argument is made: a key of an object ("word: x", "{ word, ..."), a property set
 *  (".word = x"), or a word in quotes (keys taken from a list, an operation's name). Reading ".word" is not enough. */
function holds(text, word) {
  const w = word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(`[{,(\\n]\\s*(?:\\.\\.\\.)?${w}\\s*(?::(?!:)|,|\\}|\\s\\})|\\.${w}\\s*=(?!=)|['"\`]${w}['"\`]`).test(text);
}

/** The text values of a choice, wherever its schema lists them. */
const valuesOf = (s) => [...(s?.enum || []), ...['oneOf', 'anyOf'].flatMap((c) => (s?.[c] || []).flatMap((x) => x.enum || []))].filter((x) => typeof x === 'string' && x !== '');

const list = new Map();
for (const name of all.keys()) {
  const [at, l] = lineOf(name);
  if (!l) { bad.push(`${name}: no line. Put it in the app and name the module, or give the reason why it is not there (out)`); continue; }
  l.used = true;
  if (l.state === 'as') {
    const base = at.replace(/\.\*$/, '');
    const twin = l.text.split(' | ')[0] + name.slice(base.length);
    if (!all.has(twin)) bad.push(`${name}: as ${twin}, which the schema does not have: give it its own line`);
    list.set(name, { state: 'as', text: twin });
    continue;
  }
  list.set(name, { state: l.state, text: l.text });
  if (l.state !== 'app' && l.state !== 'part') continue;
  if (at !== name) { bad.push(`${name}: "${at}" cannot say app or part for everything under it: a line each`); continue; }
  const [file, other] = l.text.split(' | ')[0].split('#');
  const word = other ?? name.split('.').at(-1).replace('[]', '');
  if (l.state === 'part' && !l.text.includes(' | ')) bad.push(`${name}: part: say what is missing after " | "`);
  if (!source.has(file)) bad.push(`${name}: no module ${file}`);
  else if (!(other ? new RegExp(`(?<![\\w$])${other}(?![\\w$])`).test(source.get(file)) : holds(source.get(file), word))) bad.push(`${name}: ${file} does not send "${word}"`);
}
// Every value of a choice the app has: named somewhere in its modules, or a line "argument=value" with the reason.
const everything = [...source.values()].join('\n');
for (const [name, l] of list) {
  if (l.state !== 'app') continue;
  for (const v of valuesOf(all.get(name))) {
    const own = table.get(`${name}=${v}`);
    if (own) own.used = true;
    else if (!holds(everything, v)) bad.push(`${name}: the app never sends its value "${v}": put it in, or give the reason in a line ${name}=${v}`);
  }
}
for (const [name, l] of table) if (!l.used) bad.push(`${name}: in the table, not in the schema (renamed or removed?)`);

if (mode === '--markdown') {
  const count = (s) => [...list.values()].filter((x) => x.state === s).length;
  const own = list.size - count('as');
  console.log(`${[...all.values()].filter((x) => x.input_schema).length} operations, ${list.size} names with every nested argument; ${count('as')} of them repeat another block. Of the other ${own}: in the app ${count('app')}, partly ${count('part')}, missing ${count('todo')}, left out ${count('out')}.\n`);
  for (const [state, title] of [['todo', 'Missing'], ['part', 'Partly'], ['out', 'Left out, with the reason'], ['app', 'In the app']]) {
    console.log(`## ${title}\n\n| Argument | ${state === 'app' ? 'Module' : 'Note'} |\n|---|---|`);
    const seen = new Map();
    for (const [name, x] of list) if (x.state === state) { const [at] = lineOf(name); if (!seen.has(at)) seen.set(at, x.text); }
    for (const [name, text] of seen) console.log(`| \`${name}\` | ${text.replaceAll('|', ';')} |`);
    console.log('');
  }
}
if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
