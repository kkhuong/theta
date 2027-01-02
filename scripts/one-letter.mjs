#!/usr/bin/env node
// Names of one letter (the owner, 2027-01-02: "most people maintaining this code are poker player full-time and software engineer part-time").
// Counts them in the crates' src and the app's js, in the files that scripts/check-copies.mjs reads (no tests, no references).
//
//   node scripts/one-letter.mjs --counts         how many, crate by crate (the app's js: `app`): scripts/check-repeats.sh holds them to its list
//   node scripts/one-letter.mjs --list [WORD]    each of them, with its place (of a crate, `app`, or with WORD in the path)
//   node scripts/one-letter.mjs --self-test
//
// (Nor does the `f: &mut Formatter` of a `Display`: that is its name in every Rust program.)
// A name counts once where it is made: `let`, `for`, `match` and the parameters of functions and closures; in js `const`, `let`, `var`, `catch` and
// parameters. Two kinds are right and do not count:
//   - the index of a short loop, LOOP_LINES from its first line to its last: `for i in 0..n`, `for (i, seat) in seats.iter().enumerate()` (i, not a letter in
//     seat's place), `(0..n).map(|i| ..)`, `.enumerate().map(|(i, seat)| ..)`; js `for (let i = 0; ..)` and the second parameter of `.map((seat, i) => ..)`
//   - a letter of a formula whose comment says what it is, in these words, FORMULA_LINES above it at most:
//     // pot odds: where b = bet, p = pot before it
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { APP, KEYWORDS, ROOT, rustCode, tokens, workingPaths } from './check-copies.mjs';

/** Five lines and the two that open and close it. */
const LOOP_LINES = 7;
const FORMULA_LINES = 10;
const WALKS = new Set(['map', 'forEach', 'filter', 'flatMap', 'some', 'every', 'find', 'findIndex', 'from']);
const CLOSING = { '(': ')', '[': ']', '{': '}' };

/** The letters that a comment explains, by the lines they hold for. */
function explained(source) {
  const letters = new Map();
  if (!/\bwhere [A-Za-z] = /.test(source)) return letters;
  const lines = source.split('\n'), comment = (text) => /^\s*(?:\/\/|\/?\*)(.*)/.exec(text)?.[1];
  for (let at = 0; at < lines.length; at++) {
    const from = /\/[/*].*?\bwhere ([A-Za-z] = .*)|^\s*\*.*?\bwhere ([A-Za-z] = .*)/.exec(lines[at]);
    if (!from) continue;
    let said = from[1] ?? from[2], end = at;
    while (comment(lines[at]) !== undefined && comment(lines[end + 1] ?? '') !== undefined) said += ` ${comment(lines[++end])}`;
    for (const [, letter] of said.matchAll(/(?<![\w.])([A-Za-z]) = [A-Za-z]{2}/g)) {
      for (let line = at + 1; line <= end + 1 + FORMULA_LINES; line++) letters.set(`${line} ${letter}`, true);
    }
    at = end;
  }
  return letters;
}

/** Each name of one letter that is made in a file: { name, line }. */
function oneLetterNames(path, source) {
  const js = path.endsWith('.js'), all = tokens(source, js), list = js ? all : rustCode(all), letters = explained(source), found = [];
  const sign = (at, text) => list[at]?.kind === 'sign' && list[at].text === text;
  const word = (at, text) => list[at]?.kind === 'word' && list[at].text === text;
  // The bracket that belongs to each bracket.
  const partner = new Int32Array(list.length).fill(-1), waiting = [];
  list.forEach((token, at) => {
    if (token.kind !== 'sign') return;
    if (CLOSING[token.text]) waiting.push(at);
    else if (')]}'.includes(token.text) && waiting.length) { const opened = waiting.pop(); partner[opened] = at; partner[at] = opened; }
  });
  const next = (at) => (partner[at] > at ? partner[at] + 1 : at + 1);
  /** The first place from `at` on, outside brackets, where `here` holds; the end of what is around it otherwise. */
  const until = (at, here) => {
    while (at < list.length && !here(at) && !(list[at].kind === 'sign' && ')]}'.includes(list[at].text))) at = next(at);
    return at;
  };
  const isShort = (from, end) => list[Math.min(end, list.length - 1)].line - list[from].line < LOOP_LINES;

  /** The names that the pattern from `at` to `end` makes; `index`: the place of one that is the index of a short loop. */
  const made = (at, end, index = -1) => {
    const names = new Set(); // (`A(x) | B(x)` makes one.)
    for (; at < end; at++) {
      const token = list[at];
      if (js && sign(at, '=')) { at = until(at, (place) => sign(place, ',')) - 1; continue; } // (what it is when nothing is given)
      if (token.kind !== 'word' || token.text.length !== 1 || at === index || !(js ? /[A-Za-z]/ : /[a-z]/).test(token.text)) continue;
      const isField = (at + 1 < end && sign(at + 1, ':')) || sign(at + 1, '(') || sign(at + 1, '{') || sign(at + 1, '::') || sign(at - 1, '::') || (sign(at - 1, '.') && !sign(at - 2, '..'));
      if (isField || names.has(token.text) || letters.has(`${token.line} ${token.text}`)) continue;
      names.add(token.text);
      found.push({ name: token.text, line: token.line });
    }
  };
  /** The parameters between two brackets or bars: of each its pattern, not its type. */
  const parameters = (at, end, index) => {
    while (at < end) {
      const stop = Math.min(until(at, (place) => place >= end || sign(place, ',') || (!js && sign(place, ':'))), end);
      const isFormatter = !js && [3, 5, 7].map((words) => stop + words).some((place) => place < end && word(place, 'Formatter')) && word(at, 'f');
      if (!isFormatter) made(at, stop, index);
      at = stop;
      while (at < end && !sign(at, ',')) at = sign(at, '<') ? behindAngles(at) : next(at);
      at++;
    }
  };
  const behindAngles = (at) => {
    for (let depth = 0; at < list.length; at = next(at)) { if (sign(at, '<')) depth++; else if (sign(at, '>') && --depth === 0) return at + 1; }
    return at;
  };
  const expressionEnd = (at) => (sign(at, '{') ? partner[at] : until(at, (place) => sign(place, ',') || sign(place, ';')) - 1);
  const hasRange = (from, end) => { for (let at = from; at < end; at = next(at)) if (sign(at, '..')) return true; return false; };
  /** Whether the places before the `(` at `open` walk over a range (1) or count what they walk over (2); calls without an argument may stand between. */
  const walkedOver = (open) => {
    let at = open - 2;
    while (sign(at, '.') && sign(at - 1, ')')) {
      const before = partner[at - 1];
      if (before < 0) return 0;
      if (before === at - 2 && word(before - 1, 'enumerate')) return 2;
      if (before !== at - 2) return hasRange(before + 1, at - 1) && list[before - 1]?.kind !== 'word' ? 1 : 0;
      at = before - 2;
    }
    return 0;
  };
  const rust = (at) => {
    if (word(at, 'let')) made(at + 1, until(at + 1, (place) => sign(place, '=') || sign(place, ':') || sign(place, ';')));
    else if (word(at, 'for') && !sign(at + 1, '<')) {
      const over = until(at + 1, (place) => word(place, 'in') || sign(place, '{'));
      if (!word(over, 'in')) return; // (`impl Trait for Type`)
      const body = until(over, (place) => sign(place, '{')), short = body < list.length && isShort(at, partner[body]);
      const counts = sign(at + 1, '(') && word(body - 3, 'enumerate');
      made(at + 1, over, !short ? -1 : counts ? at + 2 : hasRange(over, body) ? at + 1 : -1);
    } else if (word(at, 'fn') && list[at + 1]?.kind === 'word') {
      const open = sign(at + 2, '<') ? behindAngles(at + 2) : at + 2;
      if (sign(open, '(')) parameters(open + 1, partner[open]);
    } else if (word(at, 'match')) {
      const body = until(at + 1, (place) => sign(place, '{'));
      for (let arm = body + 1; body < list.length && arm < partner[body];) {
        const arrow = until(arm, (place) => sign(place, '=>'));
        made(arm, until(arm, (place) => place >= arrow || word(place, 'if')));
        arm = expressionEnd(arrow + 1) + 1;
        if (sign(arm, ',')) arm++;
        if (arm <= arrow) break;
      }
    } else if (sign(at, '|') && (list[at - 1]?.kind === 'sign' ? !')]}?'.includes(list[at - 1].text) : ['move', 'mut', 'return', 'else', 'in', 'async'].includes(list[at - 1]?.text))) {
      const end = until(at + 1, (place) => sign(place, '|'));
      if (!sign(end, '|')) return;
      const over = sign(at - 1, '(') ? walkedOver(at - 1) : 0;
      // (Only a closure: the bars of a match arm's patterns hold no names that count twice.)
      if (sign(end + 1, '=>') || list[at + 1]?.kind === 'text' || list[at + 1]?.kind === 'number') return;
      const short = over && isShort(at, expressionEnd(end + 1));
      parameters(at + 1, end, !short ? -1 : over === 1 ? at + 1 : sign(at + 1, '(') ? at + 2 : -1);
    }
  };
  const app = (at) => {
    if ((word(at, 'const') || word(at, 'let') || word(at, 'var')) && !sign(at - 1, '.')) {
      const inLoop = sign(at - 1, '(') && (word(at - 2, 'for')), body = inLoop ? partner[at - 1] + 1 : 0;
      const counts = inLoop && (word(at + 2, 'in') || (sign(at + 2, '=') && sign(until(at, (place) => sign(place, ';')), ';')));
      let index = counts && isShort(at, sign(body, '{') ? partner[body] : expressionEnd(body)) ? at + 1 : -1;
      for (let from = at + 1; from < list.length;) {
        const ends = until(from, (place) => [',', ';', '='].some((text) => sign(place, text)) || word(place, 'of') || word(place, 'in'));
        made(from, ends, index);
        const comma = until(ends, (place) => sign(place, ',') || sign(place, ';'));
        if (!sign(comma, ',')) break;
        from = comma + 1;
      }
    } else if (sign(at, '=>')) {
      if (!sign(at - 1, ')')) { made(at - 1, at); return; }
      const open = partner[at - 1];
      let index = -1;
      if (isShort(open, expressionEnd(at + 1))) {
        const call = sign(open - 1, '(') ? open - 1 : open - 1 >= 0 && sign(open - 1, ',') ? until0(open - 1) : -1;
        const second = until(open + 1, (place) => sign(place, ','));
        if (call > 0 && WALKS.has(list[call - 1]?.text) && sign(second, ',')) index = second + 1;
      }
      parameters(open + 1, at - 1, index);
    } else if (sign(at, '(') && sign(partner[at] + 1, '{') && list[at - 1]) {
      const before = list[at - 1];
      const isFunction = before.kind === 'word' && (['function', 'catch'].includes(before.text) || !KEYWORDS.has(before.text));
      if (isFunction && !['if', 'while', 'for', 'switch', 'of'].includes(before.text)) parameters(at + 1, partner[at]);
    }
  };
  /** The `(` around the argument before the comma at `at`. */
  const until0 = (at) => { while (at >= 0 && !sign(at, '(')) at = partner[at] >= 0 && partner[at] < at ? partner[at] - 1 : at - 1; return at; };
  for (let at = 0; at < list.length; at++) (js ? app : rust)(at);
  return found;
}

function selfTest() {
  const wrong = [];
  const expect = (name, path, source, names) => {
    const got = oneLetterNames(path, source).map((x) => x.name).join('');
    if (got !== names) wrong.push(`one-letter self-test: ${name}: ${got || 'none'}, not ${names || 'none'}`);
  };
  const rs = (name, body, names) => expect(name, 'a.rs', `fn f() {\n${body}\n}\n`, names), js = (name, source, names) => expect(name, 'a.js', source, names);
  const long = '    work();\n'.repeat(6);
  rs('let, tuples, types', 'let a = 1; let (b, mut c): (u8, x::d) = (e, g); let pot = h; let Some(k) = m else { return };', 'abck');
  rs('fields are no names', 'let Point { x: across, y } = p; if let Shape::A(s) = q {}', 'ys');
  expect('parameters', 'a.rs', 'impl<F: Fn(u8) -> u8> A for B { fn f<T: Into<u8>>(&self, a: &[(u8, T)], stack: u8, (b, c): (u8, u8)) -> u8 { 1 } fn g(d: HashMap<u8, u8>, e: u8); }', 'abcde');
  expect('the formatter', 'a.rs', 'fn fmt(&self, f: &mut fmt::Formatter<\'_>) -> fmt::Result { g(f) } fn say(f: &mut Formatter, x: u8) {} fn h(f: u8) {}', 'xf');
  rs('closures', 'v.iter().map(|x| x + 1).fold(0, |a, b| a | b); let add = move |c: u8| c; let z9 = a | b | c; each(&mut |d| d);', 'xabcd');
  rs('match arms', 'match x { Some(a) if a > b => 1, Kind::One { c, .. } | Kind::Two(c) => { match y { d => 2 } } "k" | "m" => 3, _ => 4 }', 'acd');
  rs('the index of a short loop', 'for i in 0..n { work(i); }\nfor (i, x) in v.iter().enumerate() { work(i, x); }\nfor s in seats { work(s); }', 'xs');
  rs('the index of a long loop', `for i in 0..n {\n${long}}\nfor (k, seat) in v.iter().enumerate() {\n${long}}`, 'ik');
  rs('a walk over a range', `(0..n).map(|i| i).collect(); (0..n).into_par_iter().map(|h| h); v.iter().enumerate().map(|(k, x)| k); v.iter().map(|y| y); (0..n).map(|j| {\n${long}});`, 'xyj');
  rs('a formula that is explained', '// pot odds: where b = bet,\n// p = pot before it\nlet (b, p, c) = odds();', 'c');
  rs('an explanation far above', `// where b = bet\n${'work();\n'.repeat(12)}let b = 1;`, 'b');
  rs('a letter without a word', '// where b = 2\nlet b = 1;', 'b');
  expect('tests are left out', 'a.rs', 'fn f(a: u8) {}\n#[cfg(test)]\nmod tests { fn g(b: u8) { let c = 1; } }\n#[test]\nfn h(d: u8) {}\n', 'a');
  js('js: what is declared', 'const a = 1, pot = f(b, c), { d, e: stack, g: h = k } = m, [x] = y; let z;', 'adhxz');
  js('js: parameters', 'function f(a, { b }, ...c) {} const g = (d, e = h) => d; const k = m => m; class A { go(n) { if (o) { run(p); } } } try {} catch (q) {}', 'abcgdekmnq');
  js('js: an index', `for (let i = 0; i < n; i++) go(i); for (const s of seats) go(s); seats.map((x, i) => x); Array.from({ length: 2 }, (_, i) => i); seats.sort((a, b) => a - b); for (let j = 0; j < n; j++) {\n${long}}`, 'sxabj');
  js('js: a formula', '/** where b = bet */\nconst share = (b, p) => b / p;', 'p');
  return wrong;
}

const everything = () => workingPaths().flatMap((path) => oneLetterNames(path, readFileSync(join(ROOT, path), 'utf8')).map((name) => ({ ...name, path })));
const crateOf = (path) => (path.startsWith(APP) ? 'app' : path.split('/')[1]);
const [flag, filter = ''] = process.argv.slice(2);
if (flag === '--self-test') {
  const wrong = selfTest();
  console.log(wrong.join('\n') || 'one-letter: ok');
  process.exitCode = wrong.length ? 1 : 0;
} else if (flag === '--list') {
  for (const { path, line, name } of everything()) if (filter === crateOf(path) || (filter !== 'app' && path.includes(filter))) console.log(`${path}:${line}: ${name}`);
} else if (flag === '--counts') {
  const counts = new Map();
  for (const { path } of everything()) counts.set(crateOf(path), (counts.get(crateOf(path)) ?? 0) + 1);
  for (const [crate, count] of counts) console.log(crate, 'one-letter', count);
} else { console.error('usage: node scripts/one-letter.mjs [--counts | --list [WORD] | --self-test]'); process.exitCode = 2; }
