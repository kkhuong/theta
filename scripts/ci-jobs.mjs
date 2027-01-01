#!/usr/bin/env node
// Which jobs of .github/workflows/ci.yml run for each kind of ref, by evaluating the workflow's own `if:` and matrix expressions.
//
//   node scripts/ci-jobs.mjs            the table; exit 1 where a kind's jobs are not the ones EXPECTED says (CI's lint job runs it)
//   node scripts/ci-jobs.mjs --passed   on main's push (job `landed`): the job groups that passed on this very commit in its train's run, as the
//                                       output `passed`: main's push need not repeat them. On any doubt none
//   node scripts/ci-jobs.mjs --release TREE   before a release (scripts/ship.sh): exit 1 unless everything the nightly runs passed in one run on theta/ as
//                                       it is in git's TREE
//   node scripts/ci-jobs.mjs --room     on main's push: waits while a train runs, at most an hour
//
// A job whose `needs` did not run is not modelled: its own condition says `!cancelled()` or `always()` where that matters.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const workflow = (name) => path.join(path.dirname(fileURLToPath(import.meta.url)), '../.github/workflows', name);
const push = (ref, passed = '') => ({ event_name: 'push', ref: 'refs/heads/' + ref, repository: 'kkhuong/theta', event: { before: 'x' }, passed });
// What a landing's own run leaves to main's push: a full run everything of main's but what only main runs, a train the lint.
const AFTER_FULL = ',gpu,lint,satellites,setup,test,windows-gnu,x86-v3,', AFTER_TRAIN = ',lint,';
const on = (event_name, event = {}, ref = 'refs/heads/main') => ({ event_name, ref, repository: 'kkhuong/theta', event });
const KINDS = {
  'ci/page-*': push('ci/page-1234567'),
  'ci/train-*': push('ci/train-1234567'),
  'ci/full-*': push('ci/full-1234567'),
  'ci/<hash>': push('ci/1234567'),
  'ci/mem*': push('ci/mem-x'),
  'main push': push('main'),
  'main, full': push('main', AFTER_FULL),
  'main, train': push('main', AFTER_TRAIN),
  'pull request': on('pull_request', {}, 'refs/pull/1/merge'),
  'nightly': on('schedule', { schedule: '40 7 * * *' }),
  'weekly': on('schedule', { schedule: '17 6 * * 1' }),
  'on demand': on('workflow_dispatch'),
};
const MAIN = { 'linux-aarch64': 2, 'macos-arm64': 3, 'windows-msvc': 4 }, FULL = { ...MAIN, 'linux-x86_64': 3 }, ALL = { ...FULL, 'macos-x86_64': 3 };
const EVERY = 'gpu lint satellites setup theta-check windows-gnu x86-v3';
const V3_TESTS = { 'ubuntu-24.04': 1, 'windows-2025': 2 };
// The suite's systems with their parts, the other jobs, and where x86-v3 has the solver crates' tests beside its answers, their parts.
const EXPECTED = {
  'ci/page-*': [{}, 'lint page'],
  'ci/train-*': [{ 'linux-x86_64': 14 }, 'lint saves-elsewhere theta-check windows-first'],
  'ci/full-*': [FULL, `${EVERY} saves-elsewhere`],
  'ci/<hash>': [FULL, `${EVERY} saves-elsewhere`],
  'ci/mem*': [{}, 'gpu mem-xplat'],
  'main push': [MAIN, `${EVERY.replace('theta-check ', '')} kani landed main-report perf`],
  'main, full': [{}, 'kani landed main-report perf'],
  'main, train': [MAIN, 'gpu kani landed main-report perf satellites setup windows-gnu x86-v3'],
  'pull request': [ALL, `${EVERY} kani saves-elsewhere`],
  'nightly': [ALL, `${EVERY} main-report saves-elsewhere unsafe-checks x86-nightly`, V3_TESTS],
  'weekly': [ALL, `${EVERY} freebsd kani main-report saves-elsewhere unsafe-checks`, V3_TESTS],
  'on demand': [ALL, `${EVERY} freebsd kani mem-xplat perf saves-elsewhere unsafe-checks x86-nightly`, V3_TESTS],
};

// GitHub's expressions in the part of the language this workflow uses are JavaScript's, but that '' is what a missing value equals.
function evaluate(expression, github, more = {}) {
  const text = expression.trim().replace(/^\$\{\{([\s\S]*)\}\}$/, '$1');
  const names = {
    github, vars: {}, startsWith: (a, b) => String(a ?? '').toLowerCase().startsWith(b.toLowerCase()), fromJSON: JSON.parse,
    format: (f, ...a) => f.replace(/\{(\d)\}/g, (_, i) => a[i]), always: () => true, cancelled: () => false,
    contains: (text, part) => String(text ?? '').includes(part), needs: { landed: { outputs: { passed: github.passed ?? '' } } }, ...more,
  };
  return new Function(...Object.keys(names), `return (${text});`)(...Object.values(names));
}

/** The jobs of a workflow: { id: { if, name, uses, and its matrix's lists `platform`, `part`, `os`, or its entries `include` } }. */
function jobsOf(name) {
  const jobs = {};
  let job = null, folded = null; // (the value that goes on in the next lines: { of, key, indent })
  for (const line of fs.readFileSync(workflow(name), 'utf8').split(/^jobs:$/m)[1].split('\n')) {
    const start = line.match(/^  ([a-z0-9-]+):$/);
    if (start) { job = jobs[start[1]] = { if: 'true', name: start[1] }; folded = null; continue; }
    if (!job) continue;
    if (folded && line.startsWith(folded.indent)) { folded.of[folded.key] += ' ' + line.trim(); continue; }
    folded = null;
    const condition = line.match(/^    if: (.*)$/), list = line.match(/^        (platform|part|os): (\$\{\{.*\}\}|\[.*?\])(?: #.*)?$/), said = line.match(/^    (name|uses): (.*)$/);
    const entry = line.match(/^          - \{ (.*) \}$/);
    if (condition) { job.if = condition[1]; if (condition[1] === '>-') { job.if = ''; folded = { of: job, key: 'if', indent: '      ' }; } }
    if (list) (job.matrix ??= {})[list[1]] = list[2].startsWith('[') ? JSON.stringify(list[2].slice(1, -1).split(',').map((x) => x.trim())) : list[2];
    if (line === '        include: >-') { job.include = ''; folded = { of: job, key: 'include', indent: '          ' }; }
    if (line === '        include:') job.include = [];
    if (entry && Array.isArray(job.include)) job.include.push(Object.fromEntries(entry[1].split(',').map((x) => x.trim().split(': '))));
    if (said) job[said[1]] = said[2];
  }
  return jobs;
}
const jobs = jobsOf('ci.yml');

/** The entries of a job's matrix. */
function entries(job, github) {
  if (job.include) return Array.isArray(job.include) ? job.include : evaluate(job.include, github);
  return Object.entries(job.matrix ?? {}).reduce((all, [key, list]) => all.flatMap((e) => evaluate(list, github).map((x) => ({ ...e, [key]: x }))), [{}]);
}

/** The names GitHub shows of a job's runs, one for each entry of its matrix. */
const names = (job, github) => entries(job, github).map((matrix) => job.name.replace(/\$\{\{.*?\}\}/g, (x) => evaluate(x, github, { matrix })));

/** How many parts each system has in a matrix whose entries say `part: 2/3`; an error where one of them is missing or there twice: its tests
 *  would run nowhere, and nothing else would say so. */
function partsOf(matrix) {
  const by = {};
  for (const { part, system, os } of matrix.filter((e) => /^\d+\/\d+$/.test(e.part))) (by[system ?? os ?? ''] ??= []).push(part);
  return Object.fromEntries(Object.entries(by).map(([system, parts]) => {
    const count = Number(parts[0].split('/')[1]), want = Array.from({ length: count }, (_, i) => `${i + 1}/${count}`);
    if (parts.length !== count || want.some((p) => !parts.includes(p))) throw new Error(`${system}: parts ${parts.join(' ')}`);
    return [system, count];
  }));
}

/** Whether a group passed, by the jobs [{ name, conclusion }] of a run: every job that this kind of run would start of it is there and succeeded. Of
 *  a workflow of its own (`uses`): all that ran of it. */
function groupPassed(id, ran, kind) {
  const by = new Map(ran.map((j) => [j.name, j.conclusion]));
  if (!jobs[id].uses) return names(jobs[id], kind).every((n) => by.get(n) === 'success');
  const its = ran.filter((j) => j.name.startsWith(`${id} / `)).map((j) => j.conclusion);
  return its.includes('success') && its.every((c) => c === 'success' || c === 'skipped');
}

/** The groups of main's push that passed in a run on the same commit. (The self-test sees that main would start no other job of a workflow.) */
const passed = (ran) => Object.keys(jobs).filter((id) => jobs[id].if.includes(`',${id},'`) && evaluate(jobs[id].if, KINDS['main push']) && groupPassed(id, ran, KINDS['main push']));

/** Why theta/ as it is in TREE may not be released yet; '' where one run passed on it with everything the nightly has. By the tree, not the commit:
 *  the public repository has other commits than this one. */
async function notReady(api, tree) {
  // (main-report only sums up, and a run on demand has none.)
  const nightly = Object.keys(jobs).filter((id) => id !== 'main-report' && evaluate(jobs[id].if, KINDS.nightly)), trees = {}, tried = [];
  for (const event of ['schedule', 'workflow_dispatch']) {
    const { workflow_runs: runs } = await api(`actions/workflows/ci.yml/runs?event=${event}&status=completed&per_page=20`);
    for (const run of runs) {
      trees[run.head_sha] ??= (await api(`git/commits/${run.head_sha}`)).tree.sha;
      if (trees[run.head_sha] !== tree) continue;
      const { total_count: count, jobs: ran } = await api(`actions/runs/${run.id}/jobs?per_page=100`);
      const missing = nightly.filter((id) => !groupPassed(id, ran, KINDS.nightly));
      if (count === ran.length && !missing.length) return '';
      tried.push(`${run.html_url}: ${missing.join(' ') || 'more than 100 jobs, not read'}`);
    }
  }
  return tried.length ? `not everything passed on this version:\n  ${tried.join('\n  ')}` : 'no finished run on this version has everything the nightly has';
}

const TRAIN = /^ci\/(train|full)-/;
/** main's groups that need no second run of commit SHA; [] on any doubt. `api` answers a path of the repository. */
async function landed(api, sha, before) {
  // main's runs save the caches every branch starts from: new dependencies or a new compiler need them to run.
  const changed = await api(`compare/${before}...${sha}`);
  const fills = ({ filename, patch }) => /^rust-toolchain/.test(filename) || (/(^|\/)Cargo\.lock$/.test(filename) && !(patch && !/^[-+](source|checksum) = /m.test(patch)));
  if (changed.status !== 'ahead' || changed.files.length >= 300 || changed.files.some(fills)) return [];
  const { workflow_runs: runs } = await api(`actions/workflows/ci.yml/runs?event=push&head_sha=${sha}&per_page=100`);
  const found = new Set();
  for (const run of runs.filter((x) => x.head_sha === sha && x.status === 'completed' && TRAIN.test(x.head_branch))) {
    const { total_count: count, jobs: ran } = await api(`actions/runs/${run.id}/jobs?per_page=100`);
    if (count !== ran.length) continue;
    const its = passed(ran);
    console.log(`${run.html_url} (${run.head_branch}): ${its.join(' ') || 'nothing main needs'}`);
    its.forEach((id) => found.add(id));
  }
  return [...found];
}

/** Until no train has run or waited for SETTLE minutes (the next one starts a few minutes after a landing), at most LONGEST. */
const SETTLE = 4, LONGEST = 60;
async function room(api, minute) {
  for (let waited = 0, quiet = 0; ; waited++, quiet++) {
    const { workflow_runs: runs } = await api('actions/workflows/ci.yml/runs?event=push&per_page=50');
    const trains = runs.filter((x) => x.status !== 'completed' && TRAIN.test(x.head_branch)).map((x) => x.head_branch);
    if (trains.length) quiet = 0;
    if (quiet >= SETTLE || waited >= LONGEST) return `${waited} minutes waited${trains.length ? `; ${trains} still runs` : ''}`;
    await minute();
  }
}

const mode = process.argv[2];
const { GITHUB_API_URL = 'https://api.github.com', GITHUB_REPOSITORY = 'kkhuong/theta', GITHUB_SHA, GITHUB_OUTPUT, BEFORE, GH_TOKEN } = process.env;
/** GitHub's answer on a path of the repository. (Without a token, as on the releaser's computer: what is public, 60 questions an hour.) */
async function api(what) {
  const headers = { accept: 'application/vnd.github+json', ...(GH_TOKEN && { authorization: `Bearer ${GH_TOKEN}` }) };
  const got = await fetch(`${GITHUB_API_URL}/repos/${GITHUB_REPOSITORY}/${what}`, { headers, signal: AbortSignal.timeout(30_000) });
  if (!got.ok) throw new Error(`${what}: ${got.status}`);
  return got.json();
}
if (mode === '--release') {
  // (No answer is no: a release is never so urgent.)
  const why = await notReady(api, process.argv[3]).catch((e) => `GitHub did not say: ${e.message}`);
  if (why) console.error(`No release: ${why}\nStart one: https://github.com/${GITHUB_REPOSITORY}/actions/workflows/ci.yml, "Run workflow" on main`);
  process.exit(why ? 1 : 0);
}
if (mode === '--passed' || mode === '--room') {
  // (An answer that does not come or has another shape: nothing passed, no wait. Main then tests everything, at once.)
  try {
    if (mode === '--room') console.log(await room(api, () => new Promise((done) => { setTimeout(done, 60_000); })));
    else {
      const list = await landed(api, GITHUB_SHA, BEFORE);
      console.log(`not repeated: ${list.join(' ') || 'nothing'}`);
      fs.appendFileSync(GITHUB_OUTPUT, `passed=,${list.join(',')},\n`);
    }
  } catch (e) { console.log(`::warning::ci-jobs.mjs ${mode}: ${e.message}`); }
  process.exit(0);
}

let bad = 0;
for (const [kind, github] of Object.entries(KINDS)) {
  const run = Object.keys(jobs).filter((name) => evaluate(jobs[name].if, github));
  let parts = {}, fault = '';
  try { parts = Object.fromEntries(run.map((id) => [id, partsOf(entries(jobs[id], github))])); } catch (e) { fault = e.message; }
  const list = (its = {}) => Object.keys(its).sort().map((s) => `${s} in ${its[s]}`).join(', ') || 'none';
  const words = (suite, others, v3) => `suite: ${list(suite)}; x86-64-v3's tests: ${list(v3)}; ${others.sort().join(' ')}`;
  const got = words(parts.test, run.filter((name) => name !== 'test'), parts['x86-v3']), want = words(EXPECTED[kind][0], EXPECTED[kind][1].split(' '), EXPECTED[kind][2]);
  const same = got === want && !fault;
  console.log(`${same ? 'ok ' : 'BAD'} ${kind.padEnd(13)} ${got}${fault && ` (${fault})`}`);
  if (!same) { bad = 1; console.log(`    expected      ${want}`); }
}

// What main's push does not repeat, from the jobs a full run and a train start.
const check = (what, got, want) => { const same = JSON.stringify(got) === JSON.stringify(want); console.log(`${same ? 'ok ' : 'BAD'} ${what}${same ? '' : `: ${JSON.stringify(got)}, not ${JSON.stringify(want)}`}`); if (!same) bad = 1; };
const of = (kind) => Object.entries(jobs).filter(([, j]) => evaluate(j.if, KINDS[kind])).flatMap(([id, j]) => (j.uses
  ? Object.values(jobsOf(path.basename(j.uses))).flatMap((x) => names(x, KINDS[kind]).map((name) => ({ name: `${id} / ${name}`, conclusion: evaluate(x.if, KINDS[kind]) ? 'success' : 'skipped' })))
  : names(j, KINDS[kind]).map((name) => ({ name, conclusion: 'success' }))));
const list = (words) => words.split(',').filter(Boolean), full = of('ci/full-*'), sorted = (x) => [...x].sort();
check('after a full run', sorted(passed(full)), list(AFTER_FULL));
check('after a train', sorted(passed(of('ci/train-*'))), list(AFTER_TRAIN));
for (const [name, id] of [['test macos-arm64 2/3', 'test'], ['gpu / gpu cubecl linux-lavapipe (solves)', 'gpu'], ['x86-64-v3 windows-2025 answers', 'x86-v3'], ['lint', 'lint']]) {
  const without = list(AFTER_FULL).filter((x) => x !== id);
  for (const conclusion of ['failure', 'cancelled']) check(`${name}: ${conclusion}`, sorted(passed(full.map((j) => (j.name === name ? { name, conclusion } : j)))), without);
  if (!jobs[id].uses) check(`${name} is missing`, sorted(passed(full.filter((j) => j.name !== name))), without);
}
for (const [id, j] of Object.entries(jobs).filter(([id, x]) => x.uses && AFTER_FULL.includes(`,${id},`)))
  check(`${id} is the same on main as in a full run`, Object.entries(jobsOf(path.basename(j.uses))).filter(([, x]) => evaluate(x.if, KINDS['main push']) !== evaluate(x.if, KINDS['ci/full-*'])).map(([x]) => x), []);
const answers = ({ files = [{ filename: 'crates/a/src/lib.rs' }, { filename: 'Cargo.lock', patch: ' [[package]]\n+ "serde",' }], status = 'ahead', run = {}, count = full.length }) => async (what) => (what.startsWith('compare/') ? { status, files }
  : what.includes('/jobs?') ? { total_count: count, jobs: full } : { workflow_runs: [{ id: 1, head_sha: 'S', status: 'completed', head_branch: 'ci/full-1', html_url: 'a run', ...run }] });
for (const [what, given, want] of [['the same commit', {}, list(AFTER_FULL)], ['another commit', { run: { head_sha: 'T' } }, []], ['a run that is not over', { run: { status: 'in_progress' } }, []],
  ['a branch that is no train', { run: { head_branch: 'ci/x' } }, []], ['jobs on another page', { count: 101 }, []], ['new dependencies', { files: [{ filename: 'crates/x/Cargo.lock', patch: '-checksum = "1"\n+checksum = "2"' }] }, []], ['a lock file too long to show', { files: [{ filename: 'Cargo.lock' }] }, []],
  ['a new compiler', { files: [{ filename: 'rust-toolchain.toml' }] }, []], ['main set back', { status: 'diverged' }, []]]) check(what, sorted(await landed(answers(given), 'S', 'R')), want);
// Before a release: everything the nightly has, in one run, on this very tree.
const night = of('nightly'), ready = (ran, { tree = 'T', count = ran.length } = {}) => notReady(async (what) => (what.startsWith('git/commits/') ? { tree: { sha: tree } }
  : what.includes('/jobs?') ? { total_count: count, jobs: ran } : { workflow_runs: what.includes('event=schedule') ? [{ id: 1, head_sha: 'S', html_url: 'a run' }] : [] }), 'T');
for (const [what, got, want] of [['all of the nightly passed', ready(night), true], ['a run on demand, which has no main-report', ready(night.filter((j) => j.name !== 'main-report')), true], ['another version', ready(night, { tree: 'U' }), false],
  ['a full run is not enough', ready(full), false], ['more jobs than were read', ready(night, { count: 101 }), false],
  ...['x86-64-v3 windows-2025 2/2', 'test linux-aarch64 1/2', 'gpu / gpu cubecl linux-lavapipe (suites)', 'unsafe-checks ubuntu-24.04 modules'].map((name) => [`${name} failed`, ready(night.map((j) => (j.name === name ? { name, conclusion: 'failure' } : j))), false])])
  check(`release: ${what}`, (await got) === '', want);
for (const [what, parts, want] of [['all there', ['1/2', '2/2'], 2], ['one missing', ['1/3', '3/3'], null], ['the last missing', ['1/3', '2/3'], null], ['one twice', ['1/2', '1/2'], null]]) {
  let got = null;
  try { got = partsOf(parts.map((part) => ({ system: 'a', part }))).a; } catch { /* as it should, where null is wanted */ }
  check(`parts: ${what}`, got, want);
}
for (const [what, busy, want] of [['no train', () => false, SETTLE], ['a train that starts after two minutes and takes twenty', (m) => m >= 2 && m < 22, 21 + SETTLE], ['trains without end', () => true, LONGEST]]) {
  let m = 0;
  await room(async () => ({ workflow_runs: [{ status: busy(m) ? 'queued' : 'completed', head_branch: 'ci/train-1' }, { status: 'in_progress', head_branch: 'main' }] }), async () => { m++; });
  check(`main waits: ${what}`, m, want);
}
process.exit(bad);
