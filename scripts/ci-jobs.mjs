#!/usr/bin/env node
// Which jobs of .github/workflows/ci.yml run for each kind of ref, by evaluating the workflow's own `if:` and matrix expressions.
//
//   node scripts/ci-jobs.mjs            the table; exit 1 where a kind's jobs are not the ones EXPECTED says (CI's lint job runs it)
//
// A job whose `needs` did not run is not modelled: its own condition says `!cancelled()` or `always()` where that matters.
import fs from 'node:fs';
import path from 'node:path';

const file = path.join(path.dirname(new URL(import.meta.url).pathname), '../.github/workflows/ci.yml');
const push = (ref) => ({ event_name: 'push', ref: 'refs/heads/' + ref, repository: 'kkhuong/theta', event: { before: 'x' } });
const on = (event_name, event = {}, ref = 'refs/heads/main') => ({ event_name, ref, repository: 'kkhuong/theta', event });
const KINDS = {
  'ci/page-*': push('ci/page-1234567'),
  'ci/train-*': push('ci/train-1234567'),
  'ci/full-*': push('ci/full-1234567'),
  'ci/<hash>': push('ci/1234567'),
  'ci/mem*': push('ci/mem-x'),
  'main push': push('main'),
  'pull request': on('pull_request', {}, 'refs/pull/1/merge'),
  'nightly': on('schedule', { schedule: '40 7 * * *' }),
  'weekly': on('schedule', { schedule: '17 6 * * 1' }),
  'on demand': on('workflow_dispatch'),
};
const ALL = 'linux-x86_64 linux-aarch64 macos-arm64 macos-x86_64 windows-msvc';
const EVERY = 'gpu lint satellites setup theta-check windows-first windows-gnu x86-v3';
const EXPECTED = {
  'ci/page-*': ['', 0, 'lint page'],
  'ci/train-*': ['linux-x86_64', 12, 'lint saves-elsewhere theta-check windows-first'],
  'ci/full-*': ['linux-x86_64 linux-aarch64 macos-arm64 windows-msvc', 3, `${EVERY} saves-elsewhere`],
  'ci/<hash>': ['linux-x86_64 linux-aarch64 macos-arm64 windows-msvc', 3, `${EVERY} saves-elsewhere`],
  'ci/mem*': ['', 0, 'gpu mem-xplat'],
  'main push': ['linux-aarch64 macos-arm64 windows-msvc', 3, `${EVERY.replace('theta-check ', '')} kani main-report perf`],
  'pull request': [ALL, 3, `${EVERY} kani saves-elsewhere`],
  'nightly': [ALL, 3, `${EVERY} main-report saves-elsewhere unsafe-checks x86-nightly`],
  'weekly': [ALL, 3, `${EVERY} freebsd kani main-report saves-elsewhere unsafe-checks`],
  'on demand': [ALL, 3, `${EVERY} freebsd kani mem-xplat perf saves-elsewhere unsafe-checks x86-nightly`],
};

// GitHub's expressions in the part of the language this workflow uses are JavaScript's, but that '' is what a missing value equals.
function evaluate(expression, github) {
  const text = expression.trim().replace(/^\$\{\{([\s\S]*)\}\}$/, '$1');
  const names = {
    github, vars: {}, startsWith: (a, b) => String(a ?? '').toLowerCase().startsWith(b.toLowerCase()), fromJSON: JSON.parse,
    format: (f, ...a) => f.replace(/\{(\d)\}/g, (_, i) => a[i]), always: () => true, cancelled: () => false,
  };
  return new Function(...Object.keys(names), `return (${text});`)(...Object.values(names));
}

const jobs = {};
let job = null, folded = false;
for (const line of fs.readFileSync(file, 'utf8').split(/^jobs:$/m)[1].split('\n')) {
  const start = line.match(/^  ([a-z0-9-]+):$/);
  if (start) { job = jobs[start[1]] = { if: 'true' }; folded = false; continue; }
  if (!job) continue;
  if (folded && /^      /.test(line)) { job.if += ' ' + line.trim(); continue; }
  folded = false;
  const condition = line.match(/^    if: (.*)$/), list = line.match(/^        (platform|shard|os): (\$\{\{.*\}\})$/);
  if (condition) { folded = condition[1] === '>-'; job.if = folded ? '' : condition[1]; }
  if (list) job[list[1]] = list[2];
}

let bad = 0;
for (const [kind, github] of Object.entries(KINDS)) {
  const run = Object.keys(jobs).filter((name) => evaluate(jobs[name].if, github));
  const suite = run.includes('test');
  const got = [suite ? evaluate(jobs.test.platform, github).map((p) => p.name).join(' ') : '', suite ? evaluate(jobs.test.shard, github).length : 0,
    run.filter((name) => name !== 'test').sort().join(' ')];
  const want = [...EXPECTED[kind]];
  want[2] = want[2].split(' ').sort().join(' ');
  const same = JSON.stringify(got) === JSON.stringify(want);
  console.log(`${same ? 'ok ' : 'BAD'} ${kind.padEnd(13)} suite: ${got[0] ? `${got[0]}, ${got[1]} parts each` : 'none'}; ${got[2]}`);
  if (!same) { bad = 1; console.log(`    expected      suite: ${want[0] || 'none'}, ${want[1]}; ${want[2]}`); }
}
process.exit(bad);
