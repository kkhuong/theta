// Per spot, storage, threads and solver: the fastest and the median run of a round, in ms, and the median look at the accuracy.
// node summary.mjs raw/rounds.jsonl
import fs from 'node:fs';

const runs = fs.readFileSync(process.argv[2], 'utf8').trim().split('\n').map((line) => JSON.parse(line));
const bySpot = Map.groupBy(runs, (run) => [run.board, run.storage, run.reduced, `${run.threads} threads`, run.solver, run.label ?? ''].join(' '));
const sorted = (group, field) => group.map((run) => run[field]).sort((a, b) => a - b);
const median = (values) => values[values.length >> 1];
for (const [spot, group] of [...bySpot].sort(([a], [b]) => a.localeCompare(b))) {
  const rounds = sorted(group, 'round_ms');
  console.log(spot.padEnd(52), 'fastest', rounds[0].toFixed(3), 'median', median(rounds).toFixed(3), 'accuracy', median(sorted(group, 'check_ms')).toFixed(3), 'memory', group[0].memory_mb, 'MB');
}
