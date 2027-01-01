import { execFileSync } from 'node:child_process'; import { post, next, play, settle, value } from './rules.mjs';
const two = [[1, 1], [1, 2], [2, 1]], three = [[1,1,1],[1,1,3],[1,3,1],[1,2,2],[1,2,3],[1,3,2],[2,1,2],[2,2,1],[2,1,3],[2,3,1],[3,1,1],[3,1,2],[3,2,1]];
const T = op => a => JSON.parse(execFileSync(process.env.THETA, ['--json', 'call', op, JSON.stringify(a)], { encoding: 'utf8', maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'pipe'] }));
export function check(name, h, extra = {}) {
  const args = { stacks: h.stacks, big_blind: h.bb, small_blind: h.sb, ante: h.ante ?? 0, ante_type: h.anteType ?? 'regular', ...(h.straddle ? { straddle: h.straddle } : {}), ...(h.splash ? { splash: h.splash } : {}), equity: h.equity ?? { model: 'chip_ev' }, tree: h.tree ?? { type: 'push_fold' }, iterations: 1, full: true, ...extra };
  let r; try { r = T('nash')(args); } catch (e) { console.log(`${name}: REFUSED ${(e.stderr || e.message).split('\n').join(' ').slice(0, 300)} ${String(e.stdout).slice(0, 300)}`); return; }
  let ends = 0, outcomes = 0, worstChips = 0, worstValue = 0, at = '', bad = [];
  for (const nd of r.nodes) {
    const s = post(h); s.bet = () => s.top; let from = s.first, fail = null;
    for (const a of nd.path === '[]' ? [] : nd.path.slice(1, -1).split(', ')) { if (a === 'C0') continue; /* a blind already all-in */ if (a === 'X' && s.folded.filter(f => !f).length < 2) continue; /* the last one left */ const i = next(s, from); if (i < 0) { fail = `nobody to act before ${a}`; break; } const e = play(s, i, a); if (e) fail ??= `player ${i}: ${e}`; from = i + 1; }
    const who = next(s, from), live = s.folded.filter(f => !f).length;
    if (!fail && nd.type === 'decision' && live > 1 && who !== nd.player && s.left[nd.player] > 0) fail = `Theta: ${nd.player} acts, here ${who}`;
    if (fail) { bad.push(`${nd.path}: ${fail}`); continue; }
    if (nd.type === 'decision') continue;
    ends++; const seats = s.folded.map((f, i) => f ? -1 : i).filter(i => i >= 0), places = seats.length === 1 ? [[1]] : seats.length === 2 ? two : three;
    places.forEach((pl, o) => { const place = Array(s.n).fill(null); seats.forEach((q, k) => place[q] = pl[k]); const { end, last } = settle(s, place, h.equity?.rake), v = value(h, end, last); outcomes++;
      end.forEach((x, i) => { const d = Math.abs(x - nd.stacks[o][i]); if (d > worstChips) { worstChips = d; at = `${nd.path} ${pl} stacks here ${end.map(x=>+x.toFixed(4))} Theta ${nd.stacks[o]}`; } });
      v.forEach((x, i) => { const q = nd.equity[i]; const d = Math.abs(x - q[q.length === 1 ? 0 : o]); if (d > worstValue) { worstValue = d; if (d > 1e-3 && worstChips < 0.01) at = `${nd.path} ${pl} player ${i}: here ${x} Theta ${q[o] ?? q[0]} stacks ${end}`; } }); });
  }
  console.log(`${name}: ${r.nodes.length} nodes, ${ends} ends, ${outcomes} outcomes; largest difference: chips ${worstChips.toExponential(1)}, value ${worstValue.toExponential(1)}${worstChips > 0.011 || worstValue > 1e-3 ? '  AT ' + at : ''}${bad.length ? `  ${bad.length} LINES NOT LEGAL: ${bad.slice(0, 3).join(' | ')}` : ''}`);
  return r;
}
