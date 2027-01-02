#!/usr/bin/env node
// An error type with a code (`impl Case` with a `fault()` of its own) that is written into a text loses the code without a word: the sentence
// is right, and the app no longer marks the field (theta 749788b6e: `parse_whole(r).map_err(|e| format!("a locked range: {e}"))`). `.context(..)`
// or `?` keep it. This lists every call of a function that gives such a type whose `map_err` makes a text, or a new error, of it. Work that
// was stopped has one error, with its code: who writes `interrupt::STOPPED` into an error himself is listed too.
//
//   node scripts/lost-codes.mjs              the places; ends with 1 if there is one
//   node scripts/lost-codes.mjs --self-test
//
// What it cannot see: an error taken apart by `match` or `if let`, and one that was put into a variable first.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');

function rustFiles(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const at = path.join(dir, entry.name);
    if (entry.isDirectory() && entry.name !== 'target') rustFiles(at, out);
    else if (entry.name.endsWith('.rs')) out.push(at);
  }
  return out;
}

const withoutComments = (text) => text.replace(/^(\s*)\/\/.*$/gm, '$1');

/** The types whose error can have a code. */
function typesWithCode(texts) {
  const types = new Set();
  for (const text of texts) {
    for (const [, type, body] of text.matchAll(/\nimpl (?:\w+::)*Case for (\w+) \{\n([\s\S]*?)\n\}/g)) {
      if (body.includes('fn fault')) types.add(type);
    }
  }
  return types;
}

/** The module of a file: `range` of `src/range.rs` and of `src/range/mod.rs`. */
const moduleOf = (file) => file.replace(/\/mod\.rs$/, '.rs').replace(/^.*\//, '').replace(/\.rs$/, '');

/** The functions that give one of `types`: name, their module, and the type they belong to, if any. */
function functionsGiving(types, files) {
  const found = new Map();
  for (const [file, text] of files) {
    for (const match of text.matchAll(/\bfn (\w+)(?:<[^({]*>)?\(([^{;]*?)-> Result<[^{;]*?, (?:\w+::)*(\w+)>/g)) {
      const [, name, parameters, type] = match;
      if (!types.has(type)) continue;
      const owner = /\nimpl(?:<[^>]*>)? (?:[\w:<>', ]+ for )?(\w+)[^\n]*\{\n(?:(?!\n\}).|\n(?!\}))*$/.exec(text.slice(0, match.index))?.[1];
      const how = /^\s*&?(?:mut )?self\b/.test(parameters) ? 'method' : 'function';
      found.set(`${file} ${owner ?? ''}::${name}`, { name, owner, how, type, file, module: moduleOf(file) });
    }
  }
  return [...found.values()];
}

/** Where the bracket opened at `open` closes. */
function closing(text, open) {
  let depth = 0;
  for (let at = open; at < text.length; at++) {
    if (text[at] === '"') {
      for (at++; at < text.length && text[at] !== '"'; at++) if (text[at] === '\\') at++;
    } else if ('([{'.includes(text[at])) depth++;
    else if (')]}'.includes(text[at]) && --depth === 0) return at;
  }
  return text.length;
}

/** Whether `path` ("range::", or nothing) before a call in `file` leads to the function: many have a name like `check`. */
function leadsTo(path, { name, owner, how, module, file: home }, file, text) {
  if (how === 'method') return path === '.';
  if (path === '.') return false;
  const last = path.replace(/::$/, '').split('::').pop();
  if (owner) return last === owner || (last === 'Self' && file === home);
  if (last) return last === module || last.startsWith('theta_') || new RegExp(`\\b${module}(?:::\\{self)? as ${last}\\b`).test(text);
  return file === home || new RegExp(`\\buse [^;]*\\b${name}\\b`).test(text);
}

/** Whether what `map_err` does loses the code: it makes a text or a new error, and does not keep the old one in it. */
const loses = (does) => /\b(?:format|err)!\(|\bto_string\b|\bError::new\b/.test(does) && !/\.caused_by\(|\.context\(/.test(does);

/** The lines of `text` where the error of one of `functions` becomes a text. */
function lostIn(file, text, functions) {
  const lines = [];
  for (const wanted of functions) {
    const { name, type } = wanted;
    for (const call of text.matchAll(new RegExp(`((?<![\\w:.])(?<!fn )(?:\\w+::)*|\\.)${name}\\(`, 'g'))) {
      if (!leadsTo(call[1], wanted, file, text)) continue;
      let at = closing(text, call.index + call[0].length - 1) + 1;
      // The methods after it, up to the first that handles the error.
      for (let next; (next = /^\s*\.(\w+)\(/.exec(text.slice(at, at + 200))); ) {
        const open = at + next[0].length - 1;
        const end = closing(text, open);
        if (next[1] === 'map_err' && loses(text.slice(open, end))) {
          lines.push({ line: text.slice(0, call.index).split('\n').length, name, type });
        }
        if (next[1] !== 'map' && next[1] !== 'and_then') break;
        at = end + 1;
      }
    }
  }
  return lines;
}

function lost(files) {
  const texts = files.map(([name, text]) => [name, withoutComments(text)]);
  const functions = functionsGiving(typesWithCode(texts.map((t) => t[1])), texts);
  return texts.flatMap(([file, text]) => [
    ...lostIn(file, text, functions).map((place) => ({ file, ...place })),
    ...[...text.matchAll(/\bErr\((?:\w+::)*interrupt::STOPPED\b/g)].map((m) => ({ file, line: text.slice(0, m.index).split('\n').length, name: 'write interrupt::stop_error()', type: 'a stop' })),
  ]);
}

function selfTest() {
  const give = 'pub fn read_hands(text: &str) -> Result<Range, WithCode> {}\npub fn read_plain(text: &str) -> Result<Range, NoCode> {}\n'
    + 'impl Board {\n    pub fn of(text: &str) -> Result<Board, cards::WithCode> {}\n    pub fn add(&mut self, c: u8) -> Result<(), WithCode> {}\n}\n';
  const types = '\nimpl Case for WithCode {\n    fn fault(&self) -> Option<Fault> {\n        Some(said::pot())\n    }\n}\n' + '\nimpl Case for NoCode {}\n';
  const cases = [
    ['hands::read_hands(t).map_err(|e| format!("a range: {e}"))?;', 1],
    ['use theta_cards::read_hands;\n    read_hands(t).map_err(|e| format!("a range: {e}"))?;', 1],
    ['let read_hands = |t| other(t);\n    read_hands(t).map_err(|e| format!("{e}"))?;', 0],
    ['host::read_hands(t).map_err(|e| format!("{e}"))?;', 0],
    ['theta_cards::hands::read_hands(&f(t, ")"))\n    .map(|r| r.0)\n    .map_err(|e| e.to_string())?;', 1],
    ['read_hands(t).map_err(|_| "no".into())?; read_hands(t).context("a range")?;', 0],
    ['read_plain(t).map_err(|e| format!("a range: {e}"))?;', 0],
    ['Board::of(t).map_err(|e| format!("{e}"))?;', 1],
    ['Other::of(t).map_err(|e| format!("{e}"))?;', 0],
    ['board.add(3).map_err(|e| format!("{e}"))?;', 1],
    ['hands::read_hands(t).map_err(|e| err!("x: {e}"))?;', 1],
    ['hands::read_hands(t).map_err(Error::new)?;', 1],
    ['hands::read_hands(t).map_err(|e| Error::new(format_args!("x: {e}")))?;', 1],
    ['use theta_cards::hands as read;\n    read::read_hands(t).map_err(|e| e.to_string())?;', 1],
    ['hands::read_hands(t).map_err(|e| Error::from(e).context(r.to_string()))?;', 0],
    ['hands::read_hands(t).map_err(|e| said::range().error(format!("x: {e}")).caused_by(e))?;', 0],
    ['return Err(theta_runtime::interrupt::STOPPED.into());', 1],
    ['// read_hands(t).map_err(|e| format!("{e}"))?;', 0],
  ];
  for (const [use, expected] of cases) {
    const found = lost([['hands.rs', types + give], ['b.rs', `fn f() {\n    ${use}\n}\n`]]).length;
    if (found !== expected) {
      console.error(`lost-codes: ${found} places, not ${expected}, in: ${use}`);
      process.exit(1);
    }
  }
  console.log('lost-codes: ok');
}

if (process.argv.includes('--self-test')) selfTest();
else {
  const places = lost(rustFiles(path.join(ROOT, 'crates')).map((file) => [path.relative(ROOT, file), fs.readFileSync(file, 'utf8')]));
  for (const { file, line, name, type } of places) console.log(`${file}:${line}: the code of ${type} (${name}) is lost in a text: use .context(..) or ?`);
  process.exit(places.length ? 1 : 0);
}
