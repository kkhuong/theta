// What stopped solves return (guard_replay's lines on stdin): by mode and street, the stops short of the target.
// "jumped": the returned strategy is at least 1.25x and 0.02 % of the pot worse than the best check the solve had made.
import { readFileSync } from 'node:fs';
const street = b => ['flop', 'turn', 'river'][b.length / 2 - 3];
const g = new Map();
for (const l of readFileSync(0, 'utf8').trim().split('\n')) {
  const r = JSON.parse(l), k = `${r.kind} ${street(r.board)} | ${r.mode} | ${r.extra} | ${r.cancel ? 'cancel' : 'cap'}`;
  if (!g.has(k)) g.set(k, { n: 0, target: 0, short: 0, jumped: 0, big: 0, unflagged: 0, extended: 0, flagged: 0, worst: 0, w: '' });
  const s = g.get(k); s.n++;
  if (r.target) { s.target++; continue; }
  s.short++; s.extended += r.extended; s.flagged += r.flagged;
  const f = r.pct / r.best;
  if (f >= 1.25 && r.pct >= r.best + 0.02) { s.jumped++; s.unflagged += !r.flagged; if (f >= 2) s.big++; }
  if (f > s.worst) { s.worst = f; s.w = `${r.best.toFixed(2)} -> ${r.pct.toFixed(2)} % at ${r.stopped}, ${r.board} ${r.behind}bb${r.flagged ? ', flagged' : ''}`; }
}
console.log('| spots | mode | extra | stop | stops | reached 0.3 % | stopped short | of these returned from a jump | 2x or more | not flagged | guard waited | flagged | worst returned |');
console.log('|' + '---|'.repeat(13));
for (const [k, s] of g) console.log(`| ${k} | ${s.n} | ${s.target} | ${s.short} | ${s.jumped} | ${s.big} | ${s.unflagged} | ${s.extended} | ${s.flagged} | ${s.w} |`);
