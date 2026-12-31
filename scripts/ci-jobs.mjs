#!/usr/bin/env node
// Which jobs of .github/workflows/ci.yml run for each kind of ref, by evaluating the workflow's own `if:` and matrix expressions.
//
//   node scripts/ci-jobs.mjs            the table; exit 1 where a kind's jobs are not the ones EXPECTED says (CI's lint job runs it)
//   node scripts/ci-jobs.mjs --passed   on main's push (job `landed`): the job groups that passed on this very commit in its train's run, as the
//                                       output `passed`: main's push need not repeat them. On any doubt none
//   node scripts/ci-jobs.mjs --room     on main's push: waits while a train runs, at most an hour
//
// A job whose `needs` did not run is not modelled: its own condition says `!cancelled()` or `always()` where that matters.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const workflow = (name) => path.join(path.dirname(fileURLToPath(import.meta.url)), '../.github/workflows', name);
const push = (ref, passed = '') => ({ event_name: 'push', ref: 'refs/heads/' + ref, repository: 'kkhuong/theta', event: { before: 'x' }, passed });
// What a landing's own run leaves to main's push: a full run everything of main's but what only main runs, a train the lint and the first Windows tests.
const AFTER_FULL = ',gpu,lint,satellites,setup,test,windows-first,windows-gnu,x86-v3,', AFTER_TRAIN = ',lint,windows-first,';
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
const ALL = 'linux-x86_64 linux-aarch64 macos-arm64 macos-x86_64 windows-msvc';
const EVERY = 'gpu lint satellites setup theta-check windows-first windows-gnu x86-v3';
const EXPECTED = {
  'ci/page-*': ['', 0, 'lint page'],
  'ci/train-*': ['linux-x86_64', 14, 'lint saves-elsewhere theta-check windows-first'],
  'ci/full-*': ['linux-x86_64 linux-aarch64 macos-arm64 windows-msvc', 3, `${EVERY} saves-elsewhere`],
  'ci/<hash>': ['linux-x86_64 linux-aarch64 macos-arm64 windows-msvc', 3, `${EVERY} saves-elsewhere`],
  'ci/mem*': ['', 0, 'gpu mem-xplat'],
  'main push': ['linux-aarch64 macos-arm64 windows-msvc', 3, `${EVERY.replace('theta-check ', '')} kani landed main-report perf`],
  'main, full': ['', 0, 'kani landed main-report perf'],
  'main, train': ['linux-aarch64 macos-arm64 windows-msvc', 3, 'gpu kani landed main-report perf satellites setup windows-gnu x86-v3'],
  'pull request': [ALL, 3, `${EVERY} kani saves-elsewhere`],
  'nightly': [ALL, 3, `${EVERY} main-report saves-elsewhere unsafe-checks x86-nightly`],
  'weekly': [ALL, 3, `${EVERY} freebsd kani main-report saves-elsewhere unsafe-checks`],
  'on demand': [ALL, 3, `${EVERY} freebsd kani mem-xplat perf saves-elsewhere unsafe-checks x86-nightly`],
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

/** The jobs of a workflow: { id: { if, name, uses, and its matrix's lists `platform`, `shard`, `part`, `os` } }. */
function jobsOf(name) {
  const jobs = {};
  let job = null, folded = false;
  for (const line of fs.readFileSync(workflow(name), 'utf8').split(/^jobs:$/m)[1].split('\n')) {
    const start = line.match(/^  ([a-z0-9-]+):$/);
    if (start) { job = jobs[start[1]] = { if: 'true', name: start[1] }; folded = false; continue; }
    if (!job) continue;
    if (folded && /^      /.test(line)) { job.if += ' ' + line.trim(); continue; }
    folded = false;
    const condition = line.match(/^    if: (.*)$/), list = line.match(/^        (platform|shard|part|os): (\$\{\{.*\}\}|\[.*\])$/), said = line.match(/^    (name|uses): (.*)$/);
    if (condition) { folded = condition[1] === '>-'; job.if = folded ? '' : condition[1]; }
    if (list) (job.matrix ??= {})[list[1]] = list[2].startsWith('[') ? JSON.stringify(list[2].slice(1, -1).split(',').map((x) => x.trim())) : list[2];
    if (said) job[said[1]] = said[2];
  }
  return jobs;
}
const jobs = jobsOf('ci.yml');

/** The names GitHub shows of a job's runs, one for each entry of its matrix. */
function names(job, github) {
  let entries = [{}];
  for (const [key, list] of Object.entries(job.matrix ?? {})) entries = entries.flatMap((e) => evaluate(list, github).map((x) => ({ ...e, [key]: x })));
  return entries.map((matrix) => job.name.replace(/\$\{\{.*?\}\}/g, (x) => evaluate(x, github, { matrix })));
}

/** The groups of main's push that passed, by the jobs [{ name, conclusion }] of a run on the same commit: every job main would start is there and
 *  succeeded. Of a workflow of its own (`uses`): all that ran of it, and the self-test sees that main would start no other. */
function passed(ran) {
  const main = KINDS['main push'], by = new Map(ran.map((j) => [j.name, j.conclusion]));
  return Object.keys(jobs).filter((id) => {
    if (!jobs[id].if.includes(`',${id},'`) || !evaluate(jobs[id].if, main)) return false;
    if (!jobs[id].uses) return names(jobs[id], main).every((n) => by.get(n) === 'success');
    const its = ran.filter((j) => j.name.startsWith(`${id} / `)).map((j) => j.conclusion);
    return its.includes('success') && its.every((c) => c === 'success' || c === 'skipped');
  });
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
if (mode === '--passed' || mode === '--room') {
  const { GITHUB_API_URL, GITHUB_REPOSITORY, GITHUB_SHA, GITHUB_OUTPUT, BEFORE, GH_TOKEN } = process.env;
  const api = async (what) => {
    const got = await fetch(`${GITHUB_API_URL}/repos/${GITHUB_REPOSITORY}/${what}`, { headers: { authorization: `Bearer ${GH_TOKEN}`, accept: 'application/vnd.github+json' }, signal: AbortSignal.timeout(30_000) });
    if (!got.ok) throw new Error(`${what}: ${got.status}`);
    return got.json();
  };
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
  const suite = run.includes('test');
  const got = [suite ? evaluate(jobs.test.matrix.platform, github).map((p) => p.name).join(' ') : '', suite ? evaluate(jobs.test.matrix.shard, github).length : 0,
    run.filter((name) => name !== 'test').sort().join(' ')];
  const want = [...EXPECTED[kind]];
  want[2] = want[2].split(' ').sort().join(' ');
  const same = JSON.stringify(got) === JSON.stringify(want);
  console.log(`${same ? 'ok ' : 'BAD'} ${kind.padEnd(13)} suite: ${got[0] ? `${got[0]}, ${got[1]} parts each` : 'none'}; ${got[2]}`);
  if (!same) { bad = 1; console.log(`    expected      suite: ${want[0] || 'none'}, ${want[1]}; ${want[2]}`); }
}

// What main's push does not repeat, from the jobs a full run and a train start.
const check = (what, got, want) => { const same = JSON.stringify(got) === JSON.stringify(want); console.log(`${same ? 'ok ' : 'BAD'} ${what}${same ? '' : `: ${JSON.stringify(got)}, not ${JSON.stringify(want)}`}`); if (!same) bad = 1; };
const of = (kind) => Object.entries(jobs).filter(([, j]) => evaluate(j.if, KINDS[kind])).flatMap(([id, j]) => (j.uses
  ? Object.values(jobsOf(path.basename(j.uses))).flatMap((x) => names(x, KINDS[kind]).map((name) => ({ name: `${id} / ${name}`, conclusion: evaluate(x.if, KINDS[kind]) ? 'success' : 'skipped' })))
  : names(j, KINDS[kind]).map((name) => ({ name, conclusion: 'success' }))));
const list = (words) => words.split(',').filter(Boolean), full = of('ci/full-*'), sorted = (x) => [...x].sort();
check('after a full run', sorted(passed(full)), list(AFTER_FULL));
check('after a train', sorted(passed(of('ci/train-*'))), list(AFTER_TRAIN));
for (const [name, id] of [['test macos-arm64 2/3', 'test'], ['gpu / gpu cubecl linux-lavapipe', 'gpu'], ['x86-64-v3 windows-2025', 'x86-v3'], ['lint', 'lint']]) {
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
for (const [what, busy, want] of [['no train', () => false, SETTLE], ['a train that starts after two minutes and takes twenty', (m) => m >= 2 && m < 22, 21 + SETTLE], ['trains without end', () => true, LONGEST]]) {
  let m = 0;
  await room(async () => ({ workflow_runs: [{ status: busy(m) ? 'queued' : 'completed', head_branch: 'ci/train-1' }, { status: 'in_progress', head_branch: 'main' }] }), async () => { m++; });
  check(`main waits: ${what}`, m, want);
}
process.exit(bad);
