#!/usr/bin/env node
// No code twice (the owner, 2027-01-01: "definitely no duplicate code"). Finds copied code in the crates' src and the app's js, renamed copies too.
//
//   node scripts/check-copies.mjs [--base REF]        the check: no crate has more doubled lines than scripts/copies_counts.txt says, and nothing that
//                                                     came after REF is a copy (default: where this branch left origin/main), and every place that
//                                                     docs/ONE_PLACE.md names is there. Exit 1 with a line a fault
//   node scripts/check-copies.mjs --against REF...    the branches that wait for a merge, this one with them: what each brings that main has already, and
//                                                     what two of them bring. Exit 1 when there is any
//   node scripts/check-copies.mjs --list [WORD]       today's copies, longest first (with WORD in a path or a name)
//   node scripts/check-copies.mjs --lower             write the smaller counts into the list (after a clean-up, in the same commit)
//   node scripts/check-copies.mjs --self-test
//
// How. A file is cut into units (a function, a constant; in js a top-level statement) and each unit into tokens: no comments, attributes, imports or
// visibility. Two views of it are compared, each by every run of so many tokens in a row (VIEWS):
//   calls   local names and literals are one and the same; what is called, types and fields keep their names. A short run is enough
//   shape   every name is one and the same: finds a copy with other fields, functions or types. Takes a long run
// A pattern that follows itself directly (match arms, tables, lists of fields) counts once, and of a json!(..) only the values that are code count, so
// lists of like things and schemas are not copies. A small unit that is the same as another from end to end is a copy from WHOLE tokens on.
// A copy is new when its two places were no copy of each other before, and the code stands there more often than before: moving code, renaming it or
// mending both of two old copies is not new.
//
// Not seen: the same job written differently (docs/ONE_PLACE.md is for that), a copy with a change every few tokens, kernels (text in Rust). Not read:
// tests, the references (they judge the real code, so they share nothing with it; theta-api's reference.rs is another thing and is read). Two places that have to stay two: scripts/copies_kept.txt, with the reason.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const COUNTS = 'scripts/copies_counts.txt';
const KEPT = 'scripts/copies_kept.txt';
const MAIN = 'origin/main';
const INDEX = 'docs/ONE_PLACE.md';
/** At most so many lines in the index. */
const INDEX_LINES = 120;

/** The two views: how many tokens in a row make a copy, and what a name is in it. */
const VIEWS = [{ name: 'calls', run: 50, named: true }, { name: 'shape', run: 100, named: false }];
/** A whole unit that is the same as another, in the view `calls`. */
const WHOLE = 24;
/** A unit with fewer tokens is the same as another only when its texts and numbers are too: small code differs in little else. */
const SMALL = 36;
/** How far a crate's doubled lines may pass its number: mending both of two old copies moves it a little. What is new is told by name. */
const SLACK = 25;
/** The longest pattern that is looked for directly behind itself, in tokens. */
const PATTERN = 60;

const APP = 'crates/theta-server/web/app/js/';
const isRead = (path) => (path.startsWith(APP) && path.endsWith('.js'))
  || (/^crates\/[^/]+\/src\/.*\.rs$/.test(path) && !/(_tests|\/tests)\.rs$|\/tests\/|\/reference(\/|\.rs$)/.test(path.replace('theta-api/src/reference.rs', '')));

// ---------- text into tokens ----------

const KEYWORDS = new Set(('as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut ref return self '
  + 'Self static struct super trait true type unsafe use where while catch class default delete do export extends finally from function instanceof new null of '
  + 'switch case this throw try typeof undefined var void yield').split(' '));
const TWO = new Set(['::', '->', '=>', '==', '!=', '<=', '>=', '&&', '||', '+=', '-=', '*=', '/=', '..', '?.', '??', '|=', '&=', '<<']);
const isWord = (c) => /[A-Za-z0-9_$]/.test(c);

/** Tokens of Rust or js text: { kind: 'word' | 'number' | 'text' | 'sign', text, says (what a text or number holds), line }. */
export function tokens(source, js) {
  const out = [];
  let i = 0, line = 1;
  const push = (kind, text, says = '') => out.push({ kind, text, says, line });
  const skipTo = (end) => { for (; i < end && i < source.length; i++) if (source[i] === '\n') line++; };
  /** The end of a text that opens at `from`, with backslashes read. */
  const closing = (from, quote) => {
    let j = from + 1;
    while (j < source.length && source[j] !== quote) j += source[j] === '\\' ? 2 : 1;
    return j + 1;
  };
  /** A template: its text is one token, the code in its ${} is read as code. */
  const template = () => {
    push('text', '`'); i++;
    while (i < source.length && source[i] !== '`') {
      if (source[i] === '\\') skipTo(i + 2);
      else if (source.startsWith('${', i)) { i += 2; code('}'); i++; } else skipTo(i + 1);
    }
    i++;
  };
  /** A `/` opens a regular expression where a value may begin. */
  const valueMayBegin = () => {
    const last = out.at(-1);
    if (!last) return true;
    return last.kind === 'sign' ? ![')', ']', '}'].includes(last.text) : last.kind === 'word' && ['return', 'typeof', 'case', 'in', 'of'].includes(last.text);
  };
  const code = (until) => {
    let depth = 0;
    while (i < source.length) {
      const c = source[i];
      if (until && depth === 0 && c === until) return;
      if (/\s/.test(c)) skipTo(i + 1);
      else if (source.startsWith('//', i)) { const end = source.indexOf('\n', i); i = end < 0 ? source.length : end; }
      else if (source.startsWith('/*', i)) { const end = source.indexOf('*/', i + 2); skipTo(end < 0 ? source.length : end + 2); }
      else if (c === '"' || (js && c === "'")) { const end = closing(i, c); push('text', '"', source.slice(i + 1, end - 1)); skipTo(end); }
      else if (js && c === '`') template();
      else if (!js && c === "'") {
        const char = /^'(\\(u\{[0-9a-fA-F_]+\}|x..|.)|[^\\'])'/su.exec(source.slice(i, i + 14));
        if (char) { push('text', "'", char[0]); i += char[0].length; } else { i++; while (i < source.length && isWord(source[i])) i++; } // (a lifetime says nothing)
      } else if (!js && /^(b|c)?r#*"/.test(source.slice(i, i + 12))) {
        const open = /^(b|c)?r(#*)"/.exec(source.slice(i, i + 12));
        const end = source.indexOf(`"${open[2]}`, i + open[0].length);
        push('text', '"', source.slice(i + open[0].length, end)); skipTo(end < 0 ? source.length : end + 1 + open[2].length);
      } else if (js && c === '/' && valueMayBegin()) {
        let j = i + 1, inClass = false;
        while (j < source.length && source[j] !== '\n' && (inClass || source[j] !== '/')) {
          if (source[j] === '\\') j++; else if (source[j] === '[') inClass = true; else if (source[j] === ']') inClass = false;
          j++;
        }
        j++;
        while (j < source.length && isWord(source[j])) j++;
        push('text', '/', source.slice(i, j)); i = j;
      } else if (/[0-9]/.test(c)) {
        const number = /^(0[xbo][0-9a-fA-F_]+|[0-9][0-9_]*(\.[0-9][0-9_]*)?([eE][+-]?[0-9]+)?)[a-z0-9]*/.exec(source.slice(i, i + 80));
        push('number', number[0], number[0]); i += number[0].length;
      } else if (isWord(c)) {
        let j = i; while (j < source.length && isWord(source[j])) j++;
        push('word', source.slice(i, j)); i = j;
      } else if (c.charCodeAt(0) > 127) i++;
      else {
        if ('{[('.includes(c)) depth++; else if ('}])'.includes(c)) depth--;
        const two = source.slice(i, i + 2), text = TWO.has(two) ? two : c;
        push('sign', text); i += text.length;
      }
    }
  };
  code('');
  return out;
}

const OPEN = { '{': 1, '[': 1, '(': 1 }, CLOSE = { '}': 1, ']': 1, ')': 1 };
const step = (t) => (t.kind !== 'sign' ? 0 : OPEN[t.text] ? 1 : CLOSE[t.text] ? -1 : 0);
/** The place behind the bracket that closes the one at `i`. */
function behind(list, i) {
  let depth = 0;
  for (; i < list.length; i++) { depth += step(list[i]); if (depth === 0) return i + 1; }
  return i;
}
const is = (t, text) => t !== undefined && t.kind !== 'text' && t.text === text;

/** Without what a json!(..) is made of: its names, texts, numbers and brackets. */
function withoutJson(list) {
  const out = [];
  for (let i = 0; i < list.length;) {
    if (!(is(list[i], 'json') && is(list[i + 1], '!') && OPEN[list[i + 2]?.text])) { out.push(list[i++]); continue; }
    const end = behind(list, i + 2);
    out.push(list[i], list[i + 1]);
    for (i += 2; i < end; i++) if (list[i].kind === 'word' ? !['true', 'false', 'null'].includes(list[i].text) : list[i].kind === 'sign' && !/^[{}[\],:]$/.test(list[i].text)) out.push(list[i]);
  }
  return out;
}

/** Rust: each function, constant and macro with its tokens; code of tests left out. */
function rustUnits(list) {
  const units = [], kept = [];
  for (let i = 0; i < list.length;) {
    if (is(list[i], '#') && (is(list[i + 1], '[') || (is(list[i + 1], '!') && is(list[i + 2], '[')))) {
      const open = is(list[i + 1], '[') ? i + 1 : i + 2, end = behind(list, open);
      const words = list.slice(open, end).filter((t) => t.kind === 'word').map((t) => t.text);
      i = end;
      if ((words[0] === 'cfg' && words.includes('test') && !words.includes('not')) || (words.length === 1 && words[0] === 'test')) {
        while (is(list[i], '#')) i = behind(list, i + 1);
        while (i < list.length && !is(list[i], '{') && !is(list[i], ';')) i = is(list[i], '(') || is(list[i], '[') ? behind(list, i) : i + 1;
        i = is(list[i], '{') ? behind(list, i) : i + 1;
      }
    } else if (is(list[i], 'use')) { while (i < list.length && !is(list[i], ';')) i++; i++; }
    else if (is(list[i], 'pub')) { i++; if (is(list[i], '(') && ['crate', 'super', 'in', 'self'].includes(list[i + 1]?.text)) i = behind(list, i); }
    else kept.push(list[i++]);
  }
  for (let i = 0; i < kept.length;) {
    const t = kept[i], macro = is(t, 'macro_rules');
    if (!macro && !(['fn', 'const', 'static'].includes(t.text) && t.kind === 'word' && kept[i + 1]?.kind === 'word' && kept[i + 1].text !== 'fn')) { i++; continue; }
    const from = i, name = kept[macro ? i + 2 : is(kept[i + 1], 'mut') ? i + 2 : i + 1].text, isFn = is(t, 'fn');
    while (i < kept.length && !is(kept[i], ';') && !((isFn || macro) && is(kept[i], '{'))) i = step(kept[i]) === 1 ? behind(kept, i) : step(kept[i]) === -1 ? kept.length : i + 1;
    const body = is(kept[i], '{');
    i = body ? behind(kept, i) : Math.min(i + 1, kept.length);
    if (body || !isFn) units.push({ name, tokens: kept.slice(from, i) });
  }
  return units;
}

/** js: each top-level statement. */
function jsUnits(list) {
  const units = [];
  let from = 0;
  for (let i = 0; i < list.length;) {
    const s = step(list[i]);
    const block = is(list[i], '{');
    i = s === 1 ? behind(list, i) : i + 1;
    const last = list[i - 1], next = list[i];
    const ends = is(last, ';') || (block && next && next.line > last.line && next.kind === 'word') || i >= list.length;
    if (!ends) continue;
    const all = list.slice(from, i);
    from = i;
    if (is(all[0], 'import')) continue;
    const own = all.filter((t, k) => !(k < 2 && (is(t, 'export') || is(t, 'default'))));
    if (own.length) units.push({ name: own.find((t) => t.kind === 'word' && !KEYWORDS.has(t.text))?.text ?? '', tokens: own });
  }
  return units;
}

// ---------- tokens into the two views ----------

const numbers = new Map();
const idOf = (text) => { let n = numbers.get(text); if (n === undefined) { n = numbers.size + 1; numbers.set(text, n); } return n; };
const NAME = idOf('a name'), NUMBER = idOf('a number'), TEXT = idOf('a text');

function word(list, i, named) {
  const { text } = list[i];
  if (KEYWORDS.has(text)) return idOf(`k ${text}`);
  if (!named) return NAME;
  const before = list[i - 1]?.text, after = list[i + 1]?.text;
  if (before === 'fn' || before === 'function') return NAME;
  const keeps = before === '.' || before === '?.' || before === '::' || after === '::' || after === '(' || after === '!' || /^[A-Z]./.test(text);
  return keeps ? idOf(`n ${text}`) : NAME;
}
const ids = (list, named) => Int32Array.from(list, (t, i) => (t.kind === 'word' ? word(list, i, named) : t.kind === 'number' ? NUMBER : t.kind === 'text' ? TEXT : idOf(`s ${t.text}`)));

/** The tokens that stay when a pattern that directly follows itself counts once. */
function once(shape) {
  const kept = [];
  for (let i = 0; i < shape.length;) {
    let skip = 0;
    for (let p = 2; p <= PATTERN && p <= kept.length && i + p <= shape.length && !skip; p++) {
      if (shape[kept[kept.length - p]] !== shape[i]) continue;
      let k = 1;
      while (k < p && shape[kept[kept.length - p + k]] === shape[i + k]) k++;
      if (k === p) skip = p;
    }
    if (skip) i += skip; else kept.push(i++);
  }
  return kept;
}

/** Without fields that are given a plain text or number (`label: 'Seed', min: 0,`): what a list of settings says is no code. */
function withoutPlainFields(list) {
  const out = [];
  for (let i = 0; i < list.length; i++) {
    const plain = list[i].kind === 'word' && is(list[i + 1], ':') && ['text', 'number'].includes(list[i + 2]?.kind) && (is(list[i + 3], ',') || is(list[i + 3], '}'));
    if (plain) i += is(list[i + 3], ',') ? 3 : 2; else out.push(list[i]);
  }
  return out;
}

/** A file's units: { path, name, lines, views: [ids, ids], says }. */
export function unitsOf(path, source) {
  const js = path.endsWith('.js');
  return (js ? jsUnits : rustUnits)(tokens(source, js)).flatMap(({ name, tokens: all }) => {
    const list = withoutPlainFields(js ? all : withoutJson(all)), shape = ids(list, false), kept = once(shape), named = ids(list, true);
    if (list.length < WHOLE) return [];
    return [{ path, name, runs: [], lines: kept.map((k) => list[k].line), views: [Int32Array.from(kept, (k) => named[k]), Int32Array.from(kept, (k) => shape[k])],
      says: Int32Array.from(all.filter((t) => t.says), (t) => idOf(`says ${t.says}`)) }];
  });
}

// ---------- copies ----------

/** A number for each run of `run` tokens (two rolling sums, 52 bits); one for the whole where there are fewer. */
function runs(view, run) {
  const n = view.length, size = Math.min(run, n);
  let a = 0, b = 0, topA = 1, topB = 1;
  for (let i = 1; i < size; i++) { topA = Math.imul(topA, 16777619); topB = Math.imul(topB, 1664525); }
  const out = new Float64Array(n - size + 1);
  for (let i = 0; i < n; i++) {
    if (i >= size) { a = (a - Math.imul(view[i - size], topA)) | 0; b = (b - Math.imul(view[i - size], topB)) | 0; }
    a = (Math.imul(a, 16777619) + view[i]) | 0; b = (Math.imul(b, 1664525) + view[i]) | 0;
    if (i >= size - 1) out[i - size + 1] = (((a ^ (a >>> 15)) >>> 0) * 1048576 + ((b ^ (b >>> 13)) >>> 12));
  }
  return out;
}

/** The runs of a unit in the view `v`. A unit shorter than a run is one of its own. */
function runsOf(unit, v) {
  if (unit.runs[v]) return unit.runs[v];
  const view = unit.views[v], { run, named } = VIEWS[v];
  if (view.length >= run) return (unit.runs[v] = runs(view, run));
  return (unit.runs[v] = named ? runs(Int32Array.of(...view, ...(view.length < SMALL ? [0, ...unit.says] : [])), Infinity).map((h) => -h) : new Float64Array(0));
}

/** How often each run stands in the units. */
function counted(units, v) {
  const all = new Map();
  for (const u of units) for (const h of runsOf(u, v)) all.set(h, (all.get(h) ?? 0) + 1);
  return all;
}

/** The runs that stand in the units more than once, with their places. */
function doubled(units, v) {
  let n = 0;
  for (const u of units) n += runsOf(u, v).length;
  const sorted = new Float64Array(n);
  n = 0;
  for (const u of units) { sorted.set(runsOf(u, v), n); n += runsOf(u, v).length; }
  sorted.sort();
  const places = new Map();
  for (let i = 1; i < sorted.length; i++) if (sorted[i] === sorted[i - 1]) places.set(sorted[i], []);
  for (const u of units) { const r = runsOf(u, v); for (let i = 0; i < r.length; i++) places.get(r[i])?.push({ u, i }); }
  return places;
}

/** Every two of the places (a list for each run, in the view `v`) that are a copy of each other, each as long as it goes: { a, b, i, j, length (runs), v }.
 *  With `mine`: one of the two is among those units (which stand first in each list). */
function pairs(places, v, mine) {
  const found = [], seen = new Set();
  for (const list of places.values()) {
    for (let x = 0; x < list.length && (!mine || mine.has(list[x].u)); x++) {
      // (Code that stands in many places: each with the next one is enough to name them all.)
      const last = list.length > 12 ? Math.min(x + 2, list.length) : list.length;
      for (let y = x + 1; y < last; y++) {
        const { u: a } = list[x], { u: b } = list[y], ra = runsOf(a, v), rb = runsOf(b, v);
        let { i } = list[x], { i: j } = list[y], length = 1;
        // (Within one unit the two places may not overlap.)
        if (a === b && Math.abs(j - i) < VIEWS[v].run) continue;
        // (One that began a run earlier is found from there, where that run is looked at.)
        if (i > 0 && j > 0 && ra[i - 1] === rb[j - 1] && places.has(ra[i - 1])) continue;
        while (i > 0 && j > 0 && ra[i - 1] === rb[j - 1]) { i--; j--; }
        const key = `${number(a)} ${i} ${number(b)} ${j}`;
        if (seen.has(key)) continue;
        seen.add(key);
        while (i + length < ra.length && j + length < rb.length && ra[i + length] === rb[j + length] && !(a === b && i + length >= j)) length++;
        found.push({ a, b, i, j, length, v });
      }
    }
  }
  return found;
}
let unitCount = 0;
const number = (u) => (u.number ??= ++unitCount);

/** Every copy among the units. */
export const copies = (units) => VIEWS.flatMap((_, v) => pairs(doubled(units, v), v));

const tokensOf = (c) => Math.min(c.length + VIEWS[c.v].run - 1, c.a.views[c.v].length);
const linesOf = (u, i, c) => [u.lines[i], u.lines[Math.min(i + tokensOf(c), u.lines.length) - 1]];
const unitKey = (u) => `${u.path}:${u.name}`;
const pairKey = (a, b) => [unitKey(a), unitKey(b)].sort().join(' ');
const place = (u, i, c, named) => { const [from, to] = linesOf(u, i, c); return `${u.branch && named ? `${u.branch} ` : ''}${u.path}:${from}-${to} (${u.name})`; };
const sentence = (c, more = []) => `${tokensOf(c)} tokens twice: ${place(c.a, c.i, c)} and ${[c, ...more].map((x) => place(x.b, x.j, x)).join(', ')}`;
/** A line for each place `a`, with every other place of it. */
function sentences(list) {
  const byPlace = new Map();
  for (const c of list) byPlace.set(unitKey(c.a), [...(byPlace.get(unitKey(c.a)) ?? []), c]);
  return [...byPlace.values()].map(([first, ...more]) => sentence(first, more));
}

/** One copy a pair of units, the longest (the view `calls` before `shape`), longest first. */
function longest(list) {
  const best = new Map();
  for (const c of list) {
    const key = `${c.a.branch ?? ''} ${c.b.branch ?? ''} ${pairKey(c.a, c.b)}`, old = best.get(key);
    if (!old || tokensOf(c) > tokensOf(old)) best.set(key, c);
  }
  return [...best.values()].sort((x, y) => tokensOf(y) - tokensOf(x));
}

/** The runs of `now` that stand there more often than in `before`, a set for each view. */
const broughtRuns = (before, now) => VIEWS.map((_, v) => {
  const was = counted(before, v);
  return new Set([...counted(now, v)].filter(([h, n]) => n > (was.get(h) ?? 0)).map(([h]) => h));
});

const byKey = (units) => { const map = new Map(); for (const u of units) map.set(unitKey(u), [...(map.get(unitKey(u)) ?? []), u]); return map; };
/** Whether two lists of units have a run in common. */
const share = (a, b) => VIEWS.some((_, v) => { const had = new Set(a.flatMap((u) => [...runsOf(u, v)])); return b.some((u) => runsOf(u, v).some((h) => had.has(h))); });

/** The copies that a change brings: `before` and `now` are the units of the files it touches, `rest` those of all others. */
export function newCopies(rest, before, now) {
  const fresh = broughtRuns(before, now), mine = new Set(now), found = [], old = byKey(before);
  const asItWas = (u) => (mine.has(u) ? old.get(unitKey(u)) ?? [] : [u]);
  for (let v = 0; v < VIEWS.length; v++) {
    const places = new Map([...fresh[v]].map((h) => [h, []]));
    for (const u of [...now, ...rest]) { const r = runsOf(u, v); for (let i = 0; i < r.length; i++) places.get(r[i])?.push({ u, i }); }
    for (const c of pairs(places, v, mine)) found.push(c);
  }
  return longest(found.filter((c) => !share(asItWas(c.a), asItWas(c.b))));
}

/** The copies between what several changes bring: each { branch, before, now } (the units of the files it touches). */
export function sharedCopies(changes) {
  const fresh = new Map(), here = new Map(), brought = [];
  const old = byKey(changes.flatMap((c) => c.before));
  for (const { branch, before, now } of changes) {
    fresh.set(branch, broughtRuns(before, now));
    here.set(branch, byKey(now));
    for (const u of now) if (VIEWS.some((_, v) => runsOf(u, v).some((h) => fresh.get(branch)[v].has(h)))) brought.push(u);
  }
  return longest(copies(brought).filter(({ a, b, i, length, v }) => {
    // (The same function of the same file is one change that both have, or a conflict that git shows.)
    if (a.branch === b.branch || unitKey(a) === unitKey(b)) return false;
    if (!runsOf(a, v).subarray(i, i + length).some((h) => fresh.get(a.branch)[v].has(h) && fresh.get(b.branch)[v].has(h))) return false;
    // (Two places that were a copy before, one old place that both changed, or two that one of the branches has both: newCopies tells those.)
    const was = (x, y) => share(old.get(unitKey(x)) ?? [], [y, ...(old.get(unitKey(y)) ?? [])]);
    const has = (branch, x, y) => share([x], here.get(branch).get(unitKey(y)) ?? []);
    return !was(a, b) && !was(b, a) && !has(a.branch, a, b) && !has(b.branch, b, a);
  }));
}

/** Lines that stand in a copy, by crate (the app's js: `app`). */
function counts(list) {
  const lines = new Map();
  for (const c of list) {
    for (const [u, i] of [[c.a, c.i], [c.b, c.j]]) {
      const crate = u.path.startsWith(APP) ? 'app' : u.path.split('/')[1];
      if (!lines.has(crate)) lines.set(crate, new Set());
      const [from, to] = linesOf(u, i, c);
      for (let n = from; n <= to; n++) lines.get(crate).add(`${u.path}:${n}`);
    }
  }
  return new Map([...lines].map(([crate, set]) => [crate, set.size]));
}

// ---------- files ----------

const git = (...args) => execFileSync('git', args, { cwd: ROOT, encoding: 'utf8', maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'ignore'] });
const tryGit = (...args) => { try { return git(...args).trim(); } catch { return ''; } };
const rows = (text) => text.split('\n').filter(Boolean);
/** The path of theta/ in the repository it is checked out from (the public one is theta/ itself). */
const PREFIX = tryGit('rev-parse', '--show-prefix');

/** What a module of tests is called, by the line that names it (`#[cfg(all(test, ..))] mod gpu_multiway_check;`): `crates/x/src/gpu_multiway_check`. */
export function testModules(path, source) {
  const folder = /\/(lib|main|mod)\.rs$/.test(path) ? dirname(path) : path.replace(/\.rs$/, '');
  return [...source.matchAll(/^#\[cfg\((?:all\()?test\b.*\]\n(?:#\[.*\n)*(?:pub(?:\([a-z]+\))? )?mod (\w+);/gm)].map((m) => `${folder}/${m[1]}`);
}
let tests;
function isTests(path) {
  tests ??= new Set(rows(git('ls-files', 'crates')).filter((p) => isRead(p) && p.endsWith('.rs') && existsSync(join(ROOT, p))).flatMap((p) => testModules(p, readFileSync(join(ROOT, p), 'utf8'))));
  for (let at = path.replace(/\.rs$/, ''); at.includes('/src/'); at = dirname(at)) if (tests.has(at)) return true;
  return false;
}
/** The files of a list that are read. */
const read = (paths) => paths.filter((p) => isRead(p) && !isTests(p));

const workingPaths = () => read(rows(git('ls-files', '--cached', '--others', '--exclude-standard', 'crates'))).filter((p) => existsSync(join(ROOT, p)));
const working = (paths) => paths.flatMap((p) => unitsOf(p, readFileSync(join(ROOT, p), 'utf8')));
/** The units of each file that was read from a commit, by its path and what git calls its content: branches share most of them. */
const known = new Map();
/** Files as they are in a commit, read in one go; each unit says which branch it is of. */
function inCommit(ref, paths, branch) {
  if (!paths.length) return [];
  const out = execFileSync('git', ['cat-file', '--batch'], { cwd: ROOT, input: paths.map((p) => `${ref}:${PREFIX}${p}\n`).join(''), maxBuffer: 1 << 30 });
  const units = [];
  let at = 0;
  for (const p of paths) {
    const end = out.indexOf(10, at), head = out.toString('utf8', at, end);
    at = end + 1;
    if (head.endsWith(' missing')) continue;
    const [content, , bytes] = head.split(' '), size = Number(bytes), key = `${p} ${content}`;
    if (!known.has(key)) known.set(key, unitsOf(p, out.toString('utf8', at, at + size)));
    units.push(...known.get(key).map((u) => ({ ...u, branch })));
    at += size + 1;
  }
  return units;
}
const changedPaths = (...range) => read(rows(git('diff', '--name-only', '--no-renames', '--relative', ...range, '--', 'crates')));

const fields = (file, n) => rows(readFileSync(join(ROOT, file), 'utf8')).filter((l) => !l.startsWith('#')).map((l) => { const w = l.split(/\s+/); return [...w.slice(0, n), w.slice(n).join(' ')]; });
/** Pairs of units that stay two, `FILE:NAME FILE:NAME the reason`. */
const keptPairs = () => new Set(fields(KEPT, 2).map(([a, b]) => [a, b].sort().join(' ')));
function keptFaults(units) {
  const there = new Set(units.map(unitKey));
  return fields(KEPT, 2).flatMap(([a, b, why]) => [...[a, b].filter((k) => !there.has(k)).map((k) => `${KEPT}: no ${k} any more: take the line out`), ...(why ? [] : [`${KEPT}: ${a} ${b} gives no reason`])]);
}

function countFaults(now) {
  const allowed = new Map(fields(COUNTS, 1).map(([crate, n]) => [crate, Number(n)]));
  return [...now].filter(([crate, n]) => n > (allowed.get(crate) ?? 0) + SLACK)
    .map(([crate, n]) => `${crate}: ${n} doubled lines, ${allowed.get(crate) ?? 0} and ${SLACK} allowed (${COUNTS}): node scripts/check-copies.mjs --list ${crate === 'app' ? 'web/app' : crate}`);
}

/** What docs/ONE_PLACE.md names and is not there: `file: names` in backquotes, a file of crates/ or of the app's js/. */
export function indexFaults(text, sourceOf) {
  const faults = [];
  text.split('\n').forEach((line, i) => {
    const places = [...line.matchAll(/`((?:theta-[a-z]+\/src|js)\/[\w/]+\.(?:rs|js))(?:: ([\w, ]+))?`/g)];
    const at = `${INDEX}:${i + 1}`;
    if (line.startsWith('- ') && !places.length) faults.push(`${at}: a job without its place (\`file: names\`)`);
    for (const [, file, names] of places) {
      const source = sourceOf(file.startsWith('js/') ? APP + file.slice(3) : `crates/${file}`);
      if (source === undefined) { faults.push(`${at}: no file ${file}`); continue; }
      for (const name of names?.split(', ') ?? []) {
        if (!new RegExp(`\\b(fn|struct|enum|trait|type|const|static|mod|function|class|let)\\s+(mut )?${name}\\b`).test(source)) faults.push(`${at}: no ${name} in ${file}`);
      }
    }
  });
  if (text.split('\n').length > INDEX_LINES + 1) faults.push(`${INDEX}: more than ${INDEX_LINES} lines: nobody reads it then`);
  return faults;
}

/** The commit this branch is compared with; '' where there is none (a clone with one commit). */
function baseOf(ref) {
  const named = tryGit('rev-parse', '--verify', '-q', `${ref}^{commit}`);
  if (!named) return '';
  return tryGit('merge-base', named, 'HEAD') || named; // (two clones of one commit each: the trees themselves)
}

function check(ref) {
  const units = working(workingPaths()), kept = keptPairs();
  const open = copies(units).filter((c) => !kept.has(pairKey(c.a, c.b)));
  const sourceOf = (path) => (existsSync(join(ROOT, path)) ? readFileSync(join(ROOT, path), 'utf8') : undefined);
  const faults = [...keptFaults(units), ...countFaults(counts(open)), ...indexFaults(readFileSync(join(ROOT, INDEX), 'utf8'), sourceOf)];
  const base = baseOf(ref ?? MAIN);
  if (!base) {
    if (ref) faults.push(`no commit ${ref} to compare with`);
    else console.error(`check-copies: no ${MAIN} here, so new copies were not looked for`);
  } else {
    const changed = new Set([...changedPaths(base), ...read(rows(git('ls-files', '--others', '--exclude-standard', 'crates')))]);
    const rest = units.filter((u) => !changed.has(u.path)), now = units.filter((u) => changed.has(u.path));
    const found = newCopies(rest, inCommit(base, [...changed]), now).filter((c) => !kept.has(pairKey(c.a, c.b)));
    faults.push(...sentences(found).map((t) => `new copy, ${t}: make it one (docs/ONE_PLACE.md)`));
  }
  return faults;
}

function against(refs) {
  const kept = keptPairs();
  const main = inCommit(MAIN, read(rows(git('ls-tree', '-r', '--name-only', MAIN, 'crates'))));
  const changes = ['HEAD', ...refs].flatMap((ref) => {
    const base = tryGit('merge-base', MAIN, ref);
    if (!base) throw new Error(`no common commit of ${MAIN} and ${ref}`);
    const paths = changedPaths(base, ref);
    return paths.length === 0 ? [] : { branch: ref.replace(/^origin\//, ''), paths: new Set(paths), before: inCommit(base, paths), now: inCommit(ref, paths, ref.replace(/^origin\//, '')) };
  });
  const both = sharedCopies(changes).filter((c) => !kept.has(pairKey(c.a, c.b))).map((c) => `two branches bring the same, ${tokensOf(c)} tokens: ${place(c.a, c.i, c, true)} and ${place(c.b, c.j, c, true)}`);
  const again = new Map(); // what is brought, with the branches that bring it (several may have one commit)
  for (const { branch, paths, before, now } of changes) {
    for (const c of newCopies(main.filter((u) => !paths.has(u.path)), before, now).filter((x) => !kept.has(pairKey(x.a, x.b)))) {
      const key = pairKey(c.a, c.b);
      again.set(key, { c, branches: [...(again.get(key)?.branches ?? []), branch] });
    }
  }
  const byBranches = new Map();
  for (const { c, branches } of again.values()) byBranches.set(branches.join(', '), [...(byBranches.get(branches.join(', ')) ?? []), c]);
  return [...both, ...[...byBranches].flatMap(([branches, list]) => sentences(list).map((t) => `new in ${branches}, ${t}`))];
}

// ---------- the program ----------

function lower() {
  const kept = keptPairs(), now = counts(copies(working(workingPaths())).filter((c) => !kept.has(pairKey(c.a, c.b))));
  const text = readFileSync(join(ROOT, COUNTS), 'utf8').split('\n').map((l) => {
    const [crate, n] = l.split(/\s+/);
    return l.startsWith('#') || !crate ? l : `${crate} ${Math.min(Number(n), now.get(crate) ?? 0)}`;
  });
  writeFileSync(join(ROOT, COUNTS), text.join('\n'));
}

function selfTest() {
  const wrong = [];
  const expect = (name, ok) => { if (!ok) wrong.push(`check-copies self-test: ${name}`); };
  const rs = (text, path = 'a.rs') => unitsOf(path, text), js = (text, path = 'a.js') => unitsOf(path, text);
  const sum = (f, x, field = 'pot', call = 'share') => `/// Doc of ${f}.\npub fn ${f}(${x}: &[Seat]) -> f64 {\n    let mut total = 0.0; // ${x}\n    for seat in ${x}.iter().filter(|s| !s.folded) {\n`
    + `        let part = seat.${field} * 0.5;\n        if part > 1.0 && seat.stack >= part { total += part.min(seat.stack) * ${call}(seat, "a"); } else { total -= seat.stack / 3.0; }\n    }\n    total\n}\n`;
  // The two readers of a list of numbers that stood in preflopsettings.js and reportsettings.js on 2027-01-01.
  const list = (name, x) => `/** @param {unknown} ${x} */\nconst ${name} = (${x}) => String(${x}).split(/[,;\\s]+/).filter(Boolean).map((y) => Number(y.replace(/%$/, '')));\n`;
  expect('a renamed copy is found', copies([...rs(sum('f', 'seats')), ...rs(sum('g', 'players'), 'b.rs')]).length > 0);
  expect('a renamed one-line copy in js is found', copies([...js(list('numbers', 'text')), ...js(list('sizesIn', 's'), 'b.js')]).length > 0);
  expect('other code is no copy', copies([...rs(sum('f', 'seats')), ...rs('fn g(a: u32) -> u32 { let b = a + 1; while b > 3 { h(b); } if a == b { k(a, b) } else { b * a + 7 } }', 'b.rs')]).length === 0);
  const arms = (of) => `fn word(x: ${of}) -> &'static str { match x { ${[...'ABCDEFGHIJKLMNOPQRST'].map((c) => `${of}::V${c} => "${c}",`).join(' ')} } }`;
  expect('match arms are no copy', copies([...rs(arms('Street')), ...rs(arms('Device'), 'b.rs')]).length === 0);
  const table = (name) => `const ${name}: [(f64, f64); 30] = [${'(1.0, 2.5), '.repeat(30)}];`;
  expect('tables are no copy', copies([...rs(table('ONE')), ...rs(table('TWO'), 'b.rs')]).length === 0);
  const schema = (name) => `fn ${name}() -> Value { json!({"type": "object", "properties": {${[...'abcdefgh'].map((c, i) => `"${c}": ${i % 3 ? '{"type": "string", "default": "x"}' : '{"enum": ["a", "b"], "minimum": 1}'},`).join(' ')}}, "required": ["a", "b"]}) }`;
  expect('schemas are no copy', copies([...rs(schema('one')), ...rs(schema('two'), 'b.rs')]).length === 0);
  const settings = (name) => `export const ${name} = [${[...'abcdefghijkl'].map((c, i) => `{ key: '${c}', label: '${c}', ${i % 3 ? "min: 0, max: 9," : ''} kind: 'num', ${i % 2 ? "def: ''," : 'def: 5, how: true,'} help: 'x' }`).join(', ')}];`;
  expect('lists of settings are no copy', copies([...js(settings('ONE')), ...js(settings('TWO'), 'b.js')]).length === 0);
  const escape = (name, one) => `fn ${name}(text: &str) -> String { text.replace('&', "${one}").replace('<', "b").replace('>', "c") }`;
  expect('a small function with other texts is no copy', copies([...rs(escape('f', 'a')), ...rs(escape('g', 'd'), 'b.rs')]).length === 0);
  expect('a small function with the same texts is', copies([...rs(escape('f', 'a')), ...rs(escape('g', 'a'), 'b.rs')]).length === 1);
  expect('modules of tests', testModules('crates/a/src/lib.rs', '#[cfg(all(test, unix))]\n#[path = "x.rs"]\npub(crate) mod check;\n#[cfg(unix)]\nmod real;\n').join() === 'crates/a/src/check');
  expect('code of tests is not read', rs(`#[cfg(test)]\nmod tests {\n${sum('f', 'seats')}}\n`).length === 0);
  const words = tokens("let a = 'x'; let b: &'a str = r#\"fn \" {\"#; /* { */ c('\\'', \"\\\"{\");", false).map((t) => t.text).join(' ');
  expect('texts and comments of Rust', words === 'let a = \' ; let b : & str = " ; c ( \' , " ) ;');
  const template = tokens('x = `a${f(`}`)}b` + /[/}]"/g.test(y) / 2; // {', true).map((t) => t.text).join(' ');
  expect('templates and regular expressions of js', template === 'x = ` f ( ` ) + / . test ( y ) / 2 ;');
  const f = rs(sum('f', 'seats')), moved = rs(sum('f', 'seats'), 'c.rs'), g = rs(sum('g', 'players'), 'b.rs');
  expect('a new copy is told', newCopies(f, [], g).length === 1);
  expect('moved code is not new', newCopies(g, f, moved).length === 0);
  const edit = (units) => units.map((u) => rs(sum(u.name, 'x').replace('/ 3.0', '/ 3.0 + seat.ante'), u.path)).flat();
  expect('two old copies changed alike are not new', newCopies([], [...f, ...g], [...edit(f), ...edit(g)]).length === 0);
  const change = (branch, before, now) => ({ branch, before, now: now.map((u) => ({ ...u, branch })) });
  const index = (line) => indexFaults(line, (path) => (path === 'crates/theta-x/src/a.rs' ? 'pub fn one() {}\nconst TWO: u8 = 2;' : undefined)).length;
  expect('the index', index('- a job: `theta-x/src/a.rs: one, TWO`') === 0 && index('- a job: `theta-x/src/a.rs: three`') === 1 && index('- a job: `js/b.js`') === 1 && index('- a job') === 1);
  const a = change('a', [], f), b = change('b', [], g);
  expect('two branches that bring the same', sharedCopies([a, b]).length === 1);
  expect('one change that two branches have', sharedCopies([a, change('b', [], f)]).length === 0);
  expect('what one of two branches has both of is its own', sharedCopies([a, change('b', [], [...f, ...g])]).length === 0);
  expect('two old copies that two branches change', sharedCopies([change('a', [...f, ...g], edit(f)), change('b', [...f, ...g], edit(g))]).length === 0);
  expect('one old function that one changed and the other renamed', sharedCopies([change('a', f, edit(f)), change('b', f, rs(sum('h', 'seats').replace('/ 3.0', '/ 3.0 + seat.ante')))]).length === 0);
  expect('what one only moved', sharedCopies([a, change('b', rs(sum('g', 'players'), 'c.rs'), g)]).length === 0);
  return wrong;
}

const [flag, ...rest] = process.argv.slice(2);
let faults = [];
if (flag === '--self-test') { faults = selfTest(); if (!faults.length) console.log('check-copies: ok'); }
else if (flag === '--list') {
  const kept = keptPairs();
  for (const c of longest(copies(working(workingPaths())).filter((x) => !kept.has(pairKey(x.a, x.b))))) { const s = sentence(c); if (!rest[0] || s.includes(rest[0])) console.log(s); }
} else if (flag === '--lower') lower();
else if (flag === '--against' && rest.length) faults = against(rest);
else if (!flag || (flag === '--base' && rest.length === 1)) faults = check(rest[0]);
else { console.error('usage: node scripts/check-copies.mjs [--base REF | --against REF... | --list [WORD] | --lower | --self-test]'); process.exit(2); }
for (const f of faults) console.log(f);
process.exitCode = faults.length ? 1 : 0;
