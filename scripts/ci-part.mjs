#!/usr/bin/env node
// One part of the suite in the public CI, on every system: which tests it runs, so that it builds only their programs.
//
//   node scripts/ci-part.mjs PART/PARTS [PROFILE] [--list]   run that part of what the nextest profile runs (default fast-test: the whole suite);
//                                                            --list: print it
//   node scripts/ci-part.mjs --self-test MOST [PROFILE]      on every system, in 1 part, 2 parts ... MOST: every test program of the workspace that the
//                                                            profile can run is in some part, whatever the times file says
//   node scripts/ci-part.mjs --groups SIZE                   the whole suite for plain `cargo test`, a line of arguments per group of at most SIZE test
//                                                            files: what scripts/unsafe-checks.sh --asan-suite builds, runs and deletes at a time
//   node scripts/ci-part.mjs --times SYSTEM LOG...           that system's column of scripts/ci_part_times.tsv, from what nextest printed in its
//                                                            parts (the logs of their jobs: gh api repos/kkhuong/theta/actions/jobs/ID/logs)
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
// How much longer a build takes than on Linux x86_64 (run 53098957093, parts with and without the unit tests).
const BUILD_SLOWER = { 'windows-msvc': 1.4, 'macos-arm64': 1.7, 'macos-x86_64': 1.7 };
// The systems as ci.yml names them, by what node calls them.
const SYSTEM_OF = { 'linux x64': 'linux-x86_64', 'linux arm64': 'linux-aarch64', 'darwin arm64': 'macos-arm64', 'darwin x64': 'macos-x86_64', 'win32 x64': 'windows-msvc' };
const SYSTEMS = Object.values(SYSTEM_OF), HERE = SYSTEM_OF[`${process.platform} ${process.arch}`];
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
  // Several filters joined by `sign`: one that is `decides` settles it; else an open one leaves it open.
  const joined = (part, sign, decides) => () => {
    const of = [part()];
    while (next(sign)) of.push(part());
    return (p, t) => {
      const results = of.map((f) => f(p, t));
      if (results.includes(decides)) return decides;
      return results.includes(null) ? null : !decides;
    };
  };
  const all = joined(() => one(), /&/, false), any = joined(all, /\|/, true);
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

/** What a profile runs of the workspace's programs: { all: its programs, by: the times of its tests on a system }. */
function suite(all, profile, system) {
  const by = times(system);
  const section = fs.readFileSync(path.join(here, '../.config/nextest.toml'), 'utf8').split(/^(?=\[)/m).find((s) => s.startsWith(`[profile.${profile}]\n`));
  if (!section) throw new Error(`no profile ${profile} in .config/nextest.toml`);
  if (!/^default-filter/m.test(section)) return { all, by };
  const wanted = filter(section.match(/^default-filter = """([^]*?)"""/m)?.[1] ?? '');
  const mine = all.filter((p) => wanted(p) !== false);
  return { all: mine, by: Object.fromEntries(mine.filter((p) => by[p.id]).map((p) => [p.id, Object.fromEntries(Object.entries(by[p.id]).filter(([t]) => wanted(p, t)))])) };
}

/** The times file: { systems: its columns, rows: { 'program<tab>test': { system: seconds } } }. */
function table() {
  const lines = fs.readFileSync(TIMES, 'utf8').split('\n').filter((l) => l && !l.startsWith('#')).map((l) => l.split('\t'));
  const systems = lines.shift().slice(0, -2);
  return { systems, rows: Object.fromEntries(lines.map((l) => [l.slice(-2).join('\t'), Object.fromEntries(systems.map((s, i) => [s, Number(l[i])]))])) };
}

/** { program id: { test: seconds } } on a system; one without a column of its own takes Linux x86_64's. */
function times(system) {
  const { systems, rows } = table(), column = systems.includes(system) ? system : 'linux-x86_64', by = {};
  for (const [key, seconds] of Object.entries(rows)) {
    const [id, test] = key.split('\t');
    if (seconds[column]) (by[id] ??= {})[test] = seconds[column];
  }
  return by;
}

/** Writes a system's column from what nextest printed: "PASS [  12.3s] (1/99) theta-api::spots a_test". The logs of all its parts are needed: a
 *  test that is in none of them counts as under a second. */
function record(system, logs) {
  const { systems, rows } = table(), all = [...new Set([...systems, system])];
  const line = /(?:PASS|FAIL|LEAK|SLOW-PASS) \[ *([\d.]+)s\] (?:\([^)]*\) )?(theta-\S+) (\S+)/;
  const printed = logs.map((f) => fs.readFileSync(f, 'utf8').replace(/\x1b\[[0-9;]*m/g, ''));
  const ran = printed.map((l) => l.match(/ci-part\.mjs (\d+)\/(\d+)/)?.slice(1).map(Number)).filter(Boolean), count = ran[0]?.[1];
  if (!count || Array.from({ length: count }, (_, i) => i + 1).some((n) => !ran.some(([part, of]) => part === n && of === count)))
    throw new Error(`these logs are of the parts ${ran.map((r) => r.join('/')).join(' ') || '(none)'}: all of a system's are needed`);
  const found = printed.flatMap((l) => l.split(/\r?\n/)).map((l) => l.match(line)).filter((m) => m && !m[2].startsWith(EXCLUDED));
  for (const row of Object.values(rows)) row[system] = 0;
  for (const [, seconds, id, test] of found) (rows[`${id}\t${test}`] ??= {})[system] = Math.round(Number(seconds));
  const kept = Object.entries(rows).filter(([, r]) => all.some((s) => r[s] >= 1)).sort(([a], [b]) => (a < b ? -1 : 1));
  fs.writeFileSync(TIMES, '# Seconds of each test on each system (0: under one, or not run there), to balance the parts of the public CI: node scripts/ci-part.mjs --times\n'
    + [[...all, 'program', 'test'].join('\t'), ...kept.map(([key, r]) => [...all.map((s) => r[s] ?? 0), key].join('\t'))].join('\n') + '\n');
}

/** The parts: [{ load, items: [{ program, only?, but? }] }]. */
function divide(all, by, parts, profile, system) {
  const slower = BUILD_SLOWER[system] ?? 1, oneLink = LINK * slower;
  const sum = (o) => Object.values(o).reduce((a, b) => a + b, 0);
  const cost = (p) => (by[p.id] ? sum(by[p.id]) : DEFAULT);
  const total = all.reduce((a, p) => a + cost(p) + (p.unit ? 0 : oneLink), 0);
  const share = total / parts;
  const items = all.flatMap((program) => {
    const link = program.unit ? 0 : oneLink;
    if (cost(program) < share / 4) return [{ program, load: cost(program) + link }];
    const slow = Object.entries(by[program.id] ?? {}).filter(([, s]) => s >= ALONE);
    const rest = cost(program) - slow.reduce((a, [, s]) => a + s, 0);
    return [...slow.map(([test, s]) => ({ program, only: test, load: s + link })), { program, but: slow.map(([test]) => test), load: rest + link }];
  }).sort((a, b) => b.load - a.load || (a.program.id + (a.only ?? '') < b.program.id + (b.only ?? '') ? -1 : 1));
  const units = items.filter((i) => i.program.unit), others = items.filter((i) => !i.program.unit);
  const lightest = (among) => among.reduce((a, b) => (b.load < a.load ? b : a));
  const slowest = (dealt) => Math.max(...dealt.map((p) => p.load));
  // The unit tests go to the last parts: to as many as make the slowest part the shortest.
  const deal = (few) => {
    const out = Array.from({ length: parts }, (_, i) => ({ load: i === 0 && profile === SUITE ? FIRST * slower : 0, items: [] }));
    const last = out.slice(-few);
    last.forEach((p) => { p.load += UNITS_BUILD * slower; });
    for (const [some, among] of [[units, last], [others, out]])
      for (const item of some) { const p = lightest(among); p.items.push(item); p.load += item.load; }
    return out;
  };
  return Array.from({ length: parts }, (_, i) => deal(i + 1)).reduce((a, b) => (slowest(b) < slowest(a) ? b : a));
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

/** The suite in groups for plain `cargo test`, as its arguments: the unit tests, the test files by name (one in two crates runs in both), the doctests. */
function groups(all, size) {
  const names = [...new Set(all.filter((p) => !p.unit).map((p) => p.name))].sort();
  const files = Array.from({ length: Math.ceil(names.length / size) }, (_, i) => names.slice(i * size, (i + 1) * size));
  return [['--lib', '--bins'], ...files.map((some) => some.flatMap((name) => ['--test', name])), ['--doc']];
}

/** A fault for each program that no part runs whole: whole, or its named tests and all but those, each once. */
function lost(all, parts) {
  return all.flatMap((p) => {
    const mine = parts.flatMap((x) => x.items).filter((i) => i.program.id === p.id);
    const rest = mine.filter((i) => !i.only), only = mine.filter((i) => i.only).map((i) => i.only).sort();
    return rest.length === 1 && JSON.stringify([...(rest[0].but ?? [])].sort()) === JSON.stringify(only) ? [] : [`${p.id}: in no part, or not whole`];
  });
}

/** The faults of a profile's parts on a system, and their loads. */
function check(workspace, parts, profile, system) {
  const { all, by } = suite(workspace, profile, system), bad = [];
  // With the times and without any.
  for (const known of [by, {}]) bad.push(...lost(all, divide(all, known, parts, profile, system)));
  // A program left out is noticed.
  const mine = divide(all, by, parts, profile, system), less = divide(all, by, parts, profile, system);
  less.find((p) => p.items.length).items.pop();
  if (!lost(all, less).length) bad.push('a program taken out of its part is not noticed');
  return { bad: bad.map((b) => `${profile} on ${system}: ${b}`), says: `ci-part, ${profile} on ${system}: ${all.length} test programs, each in one of ${parts} parts or cut between them (loads ${mine.map((p) => Math.round(p.load)).join(' ')} s)` };
}

const argv = process.argv.slice(2), [part, parts] = (argv[0] ?? '').split('/').map(Number);
if (argv[0] === '--times' && SYSTEMS.includes(argv[1]) && argv[2]) {
  record(argv[1], argv.slice(2));
} else if (argv[0] === '--groups' && Number(argv[1]) >= 1) {
  for (const group of groups(programs(), Number(argv[1]))) console.log(group.join(' '));
} else if (argv[0] === '--self-test') {
  const counts = Array.from({ length: Number(argv[1]) }, (_, i) => i + 1), all = programs(), checked = SYSTEMS.flatMap((system) => counts.map((n) => check(all, n, argv[2] ?? SUITE, system))), bad = checked.flatMap((c) => c.bad);
  // What a filter can reach, and what it runs.
  const [lib, web] = [{ pkg: 'a', kind: 'lib', name: 'a' }, { pkg: 'b', kind: 'test', name: 'web' }];
  for (const [text, p, test, want] of [
    ['package(a)', lib, undefined, true], ['package(a)', web, undefined, false], ['package(b) & (kind(lib) | binary(web))', web, undefined, true],
    ['package(a) & test(/^x::|(y)/)', lib, undefined, null], ['package(a) & test(/^x::|(y)/)', lib, 'x::z', true], ['package(a) & test(/^x::|(y)/)', lib, 'z::x', false],
    ['package(a) & test(/x/)', web, undefined, false], ['package(b)\n| (package(a) & test(=x))', lib, 'xx', false], ['test(x) | package(b)', web, undefined, true],
  ]) if (filter(text)(p, test) !== want) bad.push(`${text} of ${p.name} ${test ?? ''}: not ${want}`);
  for (const text of ['not package(a)', 'package(a) - test(x)', 'package(a', 'package(a) binary(b)', ''])
    try { filter(text); bad.push(`a filter that is not understood passes: ${text}`); } catch { /* as it should */ }
  (bad.length ? bad : checked.map((c) => c.says)).forEach((l) => console.log(l));
  process.exit(bad.length ? 1 : 0);
} else if (part >= 1 && part <= parts) {
  const list = argv.includes('--list'), profile = argv.slice(1).find((a) => a !== '--list') ?? SUITE;
  const { all, by } = suite(programs(), profile, HERE), mine = divide(all, by, parts, profile, HERE)[part - 1];
  // (Where the other work of part 1 is longer than a part. --self-test has seen that no test is lost by it.)
  if (!mine.items.length) { console.log('no test falls to this part'); process.exit(0); }
  // (Every crate of the profile in each part, as features are chosen by what is built together: the cache's dependencies then fit.)
  const crates = [...new Set(all.map((p) => p.pkg))].flatMap((p) => ['-p', p]);
  const run = ['nextest', 'run', '--profile', profile, '--cargo-profile', 'fast-test', '--locked', ...crates, '--no-fail-fast', '--status-level', 'pass', ...args(mine)];
  console.log(`cargo ${run.join(' ')}`);
  if (!list) process.exit(spawnSync('cargo', run, { stdio: 'inherit' }).status ?? 1);
} else {
  console.error('usage: node scripts/ci-part.mjs PART/PARTS [PROFILE] [--list] | --self-test MOST [PROFILE] | --groups SIZE | --times SYSTEM LOG...');
  process.exit(2);
}
