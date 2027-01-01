#!/usr/bin/env node
// One part of the suite (public CI: a train's on Linux, `windows-first` on Windows): which tests it runs, so that it builds only their programs.
//
//   node scripts/ci-part.mjs PART PARTS [PROFILE] [--list]   run that part of what the nextest profile runs (default fast-test: the whole suite);
//                                                            --list: print it
//   node scripts/ci-part.mjs --self-test PARTS [PROFILE]     every test program of the workspace that the profile can run is in some part, whatever
//                                                            the times file says
//   node scripts/ci-part.mjs --times JUNIT...        write scripts/ci_part_times.tsv from nextest's reports
//
// Building was half of each part's time: a nextest partition builds all 300 test programs (and 107 examples) to run a twelfth of the tests. Here
// a program goes to one part whole; one that would fill a part alone is cut: its slow tests by name, and "all but those" for the rest, so a new or
// renamed test always runs. The times only balance the parts: a program they don't know counts as DEFAULT seconds. The unit tests (--lib --bins)
// compile every crate again, so few parts get them. theta-check is a job of its own.
// A profile with a default-filter (.config/nextest.toml) names some tests: only the programs that may hold one are built. nextest itself still
// chooses the tests, so a filter read too widely here costs a build, never a test; what of its language is not known here is an error.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync, spawnSync } from 'node:child_process';

const here = path.dirname(fileURLToPath(import.meta.url));
const TIMES = path.join(here, 'ci_part_times.tsv');
// Seconds of one of the four tests that run at once; what holds the whole machine counts four times.
const DEFAULT = 5; // seconds of a program without a time
const LINK = 4; // seconds to compile and link one test program
const UNITS_BUILD = 4 * 120; // the crates compiled again as unit tests
const FIRST = 4 * 240; // part 1 also has the doctests, the docs and architecture checks, the smoke test and the saves
const ALONE = 60; // a test this slow may be taken out of its program
const EXCLUDED = 'theta-check';
const SUITE = 'fast-test'; // the nextest profile that runs everything

/** The workspace's test programs as nextest names them: [{ id, pkg, kind, name, unit }]. */
function programs() {
  const meta = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1', '--locked'], { cwd: path.join(here, '..'), maxBuffer: 1 << 28 }));
  return meta.packages.filter((p) => p.name !== EXCLUDED).flatMap((p) => p.targets.filter((t) => t.test).map((t) => {
    const kind = ['test', 'bin'].find((k) => t.kind.includes(k)) ?? 'lib';
    return { id: { test: `${p.name}::${t.name}`, bin: `${p.name}::bin/${t.name}`, lib: p.name }[kind], pkg: p.name, kind, name: t.name, unit: kind !== 'test' };
  }));
}

/** nextest's filter language, as far as .config/nextest.toml uses it: (program, test?) => true, false, or null where it depends on the test. */
function filter(text) {
  let at = 0;
  const next = (re) => { const m = text.slice(at).match(new RegExp(`^\\s*(?:${re.source})`)); if (m) at += m[0].length; return m; };
  const fail = () => { throw new Error(`ci-part.mjs does not know this of a nextest filter: ${text.slice(at, at + 60).trim() || 'its end'}`); };
  const any = () => { const of = [all()]; while (next(/\|/)) of.push(all()); return (p, t) => { const r = of.map((f) => f(p, t)); return r.includes(true) ? true : r.includes(null) ? null : false; }; };
  const all = () => { const of = [one()]; while (next(/&/)) of.push(one()); return (p, t) => { const r = of.map((f) => f(p, t)); return r.includes(false) ? false : r.includes(null) ? null : true; }; };
  const one = () => {
    let m;
    if (next(/\(/)) { const inner = any(); if (!next(/\)/)) fail(); return inner; }
    if ((m = next(/(package|binary|kind)\(([a-z0-9_-]+)\)/))) { const [, what, name] = m, field = { package: 'pkg', binary: 'name', kind: 'kind' }[what]; return (p) => p[field] === name; }
    const test = (is) => (p, t) => (t === undefined ? null : is(t));
    if ((m = next(/test\(=([\w:]+)\)/))) { const name = m[1]; return test((t) => t === name); }
    if ((m = next(/test\(\/(.*?)\/\)/))) { const re = new RegExp(m[1]); return test((t) => re.test(t)); }
    if ((m = next(/test\(([\w:]+)\)/))) { const part = m[1]; return test((t) => t.includes(part)); }
    return fail();
  };
  const whole = any();
  if (text.slice(at).trim()) fail();
  return whole;
}

/** What a profile runs: { all: its programs, by: the times of its tests }. */
function suite(profile) {
  const all = programs(), by = times();
  const section = fs.readFileSync(path.join(here, '../.config/nextest.toml'), 'utf8').split(/^(?=\[)/m).find((s) => s.startsWith(`[profile.${profile}]\n`));
  if (!section) throw new Error(`no profile ${profile} in .config/nextest.toml`);
  if (!/^default-filter/m.test(section)) return { all, by };
  const wanted = filter(section.match(/^default-filter = """([^]*?)"""/m)?.[1] ?? '');
  const mine = all.filter((p) => wanted(p) !== false);
  return { all: mine, by: Object.fromEntries(mine.filter((p) => by[p.id]).map((p) => [p.id, Object.fromEntries(Object.entries(by[p.id]).filter(([t]) => wanted(p, t)))])) };
}

/** { program id: { test: seconds } } */
function times() {
  const by = {};
  if (!fs.existsSync(TIMES)) return by;
  for (const line of fs.readFileSync(TIMES, 'utf8').split('\n')) {
    const [seconds, id, test] = line.split('\t');
    if (test) (by[id] ??= {})[test] = Number(seconds);
  }
  return by;
}

/** The parts: [{ load, items: [{ program, only?, but? }] }]. */
function divide(all, by, parts, first) {
  const sum = (o) => Object.values(o).reduce((a, b) => a + b, 0);
  const cost = (p) => (by[p.id] ? sum(by[p.id]) : DEFAULT);
  const total = all.reduce((a, p) => a + cost(p) + (p.unit ? 0 : LINK), 0);
  const share = total / parts;
  const items = all.flatMap((program) => {
    const link = program.unit ? 0 : LINK;
    if (cost(program) < share / 4) return [{ program, load: cost(program) + link }];
    const slow = Object.entries(by[program.id] ?? {}).filter(([, s]) => s >= ALONE);
    const rest = cost(program) - slow.reduce((a, [, s]) => a + s, 0);
    return [...slow.map(([test, s]) => ({ program, only: test, load: s + link })), { program, but: slow.map(([test]) => test), load: rest + link }];
  }).sort((a, b) => b.load - a.load || (a.program.id + (a.only ?? '') < b.program.id + (b.only ?? '') ? -1 : 1));
  const out = Array.from({ length: parts }, (_, i) => ({ load: i === 0 ? first : 0, items: [] }));
  const lightest = (among) => among.reduce((a, b) => (b.load < a.load ? b : a));
  // The unit tests in the last parts, as many as their time fills.
  const units = items.filter((i) => i.program.unit);
  const few = out.slice(-Math.min(parts, Math.max(1, Math.round(units.reduce((a, i) => a + i.load, 0) / share))));
  few.forEach((p) => { p.load += UNITS_BUILD; });
  for (const [some, among] of [[units, few], [items.filter((i) => !i.program.unit), out]])
    for (const item of some) { const p = lightest(among); p.items.push(item); p.load += item.load; }
  return out;
}

/** What nextest is given for a part. */
function args(part) {
  const names = [...new Set(part.items.filter((i) => !i.program.unit).map((i) => i.program.name))].sort();
  const filter = part.items.map(({ program, only, but }) => {
    const id = `binary_id(=${program.id})`;
    if (only) return `(${id} & test(=${only}))`;
    return but?.length ? `(${id} - (${but.map((t) => `test(=${t})`).join(' | ')}))` : id;
  });
  return [...(part.items.some((i) => i.program.unit) ? ['--lib', '--bins'] : []), ...names.flatMap((n) => ['--test', n]), '-E', filter.join(' | ')];
}

/** A fault for each program that no part runs whole: whole, or its named tests and all but those, each once. */
function lost(all, parts) {
  return all.flatMap((p) => {
    const mine = parts.flatMap((x) => x.items).filter((i) => i.program.id === p.id);
    const rest = mine.filter((i) => !i.only), only = mine.filter((i) => i.only).map((i) => i.only).sort();
    return rest.length === 1 && JSON.stringify([...(rest[0].but ?? [])].sort()) === JSON.stringify(only) ? [] : [`${p.id}: in no part, or not whole`];
  });
}

const argv = process.argv.slice(2);
if (argv[0] === '--times') {
  // (Of a test in several reports, the last one's.)
  const found = argv.slice(1).flatMap((f) => [...fs.readFileSync(f, 'utf8').matchAll(/<testcase name="([^"]*)" classname="([^"]*)" [^>]*?time="([^"]*)"/g)]
    .map(([, test, id, s]) => [Math.round(Number(s)), id, test]));
  const rows = [...new Map(found.map((x) => [x[1] + ' ' + x[2], x])).values()].filter(([s, id]) => s >= 1 && !id.startsWith(EXCLUDED));
  rows.sort((a, b) => (a[1] + a[2] < b[1] + b[2] ? -1 : 1));
  fs.writeFileSync(TIMES, '# Seconds, test program, test (1 s and more), to balance the parts of a train: node scripts/ci-part.mjs --times target/nextest/fast-test/junit.xml\n'
    + rows.map((r) => r.join('\t') + '\n').join(''));
} else if (argv[0] === '--self-test') {
  const n = Number(argv[1]), profile = argv[2] ?? SUITE, { all, by } = suite(profile), first = profile === SUITE ? FIRST : 0;
  const bad = [...lost(all, divide(all, by, n, first)), ...lost(all, divide(all, {}, n, first))];
  // A program left out is noticed.
  const parts = divide(all, by, n, first);
  parts.find((p) => p.items.length).items.pop();
  if (!lost(all, parts).length) bad.push('a program taken out of its part is not noticed');
  // What a filter can reach, and what it runs.
  const [lib, web] = [{ pkg: 'a', kind: 'lib', name: 'a' }, { pkg: 'b', kind: 'test', name: 'web' }];
  for (const [text, p, test, want] of [
    ['package(a)', lib, undefined, true], ['package(a)', web, undefined, false], ['package(b) & (kind(lib) | binary(web))', web, undefined, true],
    ['package(a) & test(/^x::|(y)/)', lib, undefined, null], ['package(a) & test(/^x::|(y)/)', lib, 'x::z', true], ['package(a) & test(/^x::|(y)/)', lib, 'z::x', false],
    ['package(a) & test(/x/)', web, undefined, false], ['package(b)\n| (package(a) & test(=x))', lib, 'xx', false], ['test(x) | package(b)', web, undefined, true],
  ]) if (filter(text)(p, test) !== want) bad.push(`${text} of ${p.name} ${test ?? ''}: not ${want}`);
  for (const text of ['not package(a)', 'package(a) - test(x)', 'package(a', 'package(a) binary(b)', ''])
    try { filter(text); bad.push(`a filter that is not understood passes: ${text}`); } catch { /* as it should */ }
  bad.forEach((b) => console.log(b));
  if (!bad.length) console.log(`ci-part, ${profile}: ${all.length} test programs, each in one of ${n} parts or cut between them (loads ${divide(all, by, n, first).map((p) => Math.round(p.load)).join(' ')} s)`);
  process.exit(bad.length ? 1 : 0);
} else if (Number(argv[0]) >= 1 && Number(argv[0]) <= Number(argv[1])) {
  const list = argv.includes('--list'), profile = argv.slice(2).find((a) => a !== '--list') ?? SUITE;
  const { all, by } = suite(profile), part = divide(all, by, Number(argv[1]), profile === SUITE ? FIRST : 0)[Number(argv[0]) - 1];
  // (Every crate of the profile in each part, as features are chosen by what is built together: the cache's dependencies then fit.)
  const crates = [...new Set(all.map((p) => p.pkg))].flatMap((p) => ['-p', p]);
  const run = ['nextest', 'run', '--profile', profile, '--cargo-profile', 'fast-test', '--locked', ...crates, '--no-fail-fast', ...args(part)];
  console.log(`cargo ${run.join(' ')}`);
  if (!list) process.exit(spawnSync('cargo', run, { stdio: 'inherit' }).status ?? 1);
} else {
  console.error('usage: node scripts/ci-part.mjs PART PARTS [PROFILE] [--list] | --self-test PARTS [PROFILE] | --times JUNIT...');
  process.exit(2);
}
