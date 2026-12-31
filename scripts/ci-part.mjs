#!/usr/bin/env node
// One part of the suite of a train (public CI, ci/train-*): which tests it runs, so that it builds only their programs.
//
//   node scripts/ci-part.mjs PART PARTS [--list]     run that part (cargo nextest; --list: print it)
//   node scripts/ci-part.mjs --self-test PARTS       every test program of the workspace is in some part, whatever the times file says
//   node scripts/ci-part.mjs --times JUNIT...        write scripts/ci_part_times.tsv from nextest's reports
//
// Building was half of each part's time: a nextest partition builds all 300 test programs (and 107 examples) to run a twelfth of the tests. Here
// a program goes to one part whole; one that would fill a part alone is cut: its slow tests by name, and "all but those" for the rest, so a new or
// renamed test always runs. The times only balance the parts: a program they don't know counts as DEFAULT seconds. The unit tests (--lib --bins)
// compile every crate again, so few parts get them. theta-check is a job of its own.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';

const here = path.dirname(new URL(import.meta.url).pathname);
const TIMES = path.join(here, 'ci_part_times.tsv');
// Seconds of one of the four tests that run at once; what holds the whole machine counts four times.
const DEFAULT = 5; // seconds of a program without a time
const LINK = 4; // seconds to compile and link one test program
const UNITS_BUILD = 4 * 120; // the crates compiled again as unit tests
const FIRST = 4 * 240; // part 1 also has the doctests, the docs and architecture checks, the smoke test and the saves
const ALONE = 60; // a test this slow may be taken out of its program
const EXCLUDED = 'theta-check';

/** The workspace's test programs as nextest names them: [{ id, unit, name }]. */
function programs() {
  const meta = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1', '--locked'], { cwd: path.join(here, '..'), maxBuffer: 1 << 28 }));
  return meta.packages.filter((p) => p.name !== EXCLUDED).flatMap((p) => p.targets.filter((t) => t.test).map((t) =>
    t.kind.includes('test') ? { id: `${p.name}::${t.name}`, unit: false, name: t.name }
      : t.kind.includes('bin') ? { id: `${p.name}::bin/${t.name}`, unit: true } : { id: p.name, unit: true }));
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
function divide(all, by, parts) {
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
  const out = Array.from({ length: parts }, (_, i) => ({ load: i === 0 ? FIRST : 0, items: [] }));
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
  const all = programs(), n = Number(argv[1]);
  const bad = [...lost(all, divide(all, times(), n)), ...lost(all, divide(all, {}, n))];
  // A program left out is noticed.
  const parts = divide(all, times(), n);
  parts.find((p) => p.items.length).items.pop();
  if (!lost(all, parts).length) bad.push('a program taken out of its part is not noticed');
  bad.forEach((b) => console.log(b));
  if (!bad.length) console.log(`ci-part: ${all.length} test programs, each in one of ${n} parts or cut between them (loads ${divide(all, times(), n).map((p) => Math.round(p.load)).join(' ')} s)`);
  process.exit(bad.length ? 1 : 0);
} else if (Number(argv[0]) >= 1 && Number(argv[0]) <= Number(argv[1])) {
  const all = programs(), part = divide(all, times(), Number(argv[1]))[Number(argv[0]) - 1];
  const run = ['nextest', 'run', '--profile', 'fast-test', '--cargo-profile', 'fast-test', '--locked', '--workspace', '--exclude', EXCLUDED, '--no-fail-fast', ...args(part)];
  console.log(`cargo ${run.join(' ')}`);
  if (argv[2] !== '--list') process.exit(spawnSync('cargo', run, { stdio: 'inherit' }).status ?? 1);
} else {
  console.error('usage: node scripts/ci-part.mjs PART PARTS [--list] | --self-test PARTS | --times JUNIT...');
  process.exit(2);
}
