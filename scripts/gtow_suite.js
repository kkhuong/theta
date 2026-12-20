#!/usr/bin/env node
// Theta's GTO Wizard match suite: solve GTO Wizard library spots on GTO Wizard's own trees and check that Theta lands
// on GTO Wizard's answer, within GTO Wizard's accuracy (its library is solved to 0.3 % of the pot). Run it before a
// release (docs/USAGE.md "GTO Wizard match suite", docs/agents.md).
//
//   node scripts/gtow_suite.js [--theta BIN] [--tier quick|standard|full] [--out DIR] [--only NAME,...] [--threads N]
//
// Tiers (each includes the ones before it):
//   quick     heads-up push/fold 5.125bb (exact) + the river roots of the six 40bb library flops (GTO Wizard's whole
//             river subtree, read node for node): about a minute.
//   standard  + the six turn roots on GTO Wizard's turn street with Theta's tree_preset "gtow_library" for the
//             rivers below (GTO Wizard's river sizes by SPR, approximate), and the Ks7d2c4h turn root on GTO Wizard's
//             exact per-runout tree (all 1,250 decisions read: fixtures/gtow/k72_exact/): about 20 minutes.
//   full      + the six turn roots with the saved river's menu on every river (controls: the tree the preset is
//             measured against; graded for the table, never failing the run): about 5 minutes more.
// Each check runs scripts/compare_gtow.js (tree diff first, then strategies, EV, EQ, EQR) and is graded against the
// thresholds below. Exit code 1 when a check fails. Output: DIR/suite.txt (the table), DIR/suite.json, and each
// check's compare_gtow.txt / .json in DIR/<check>/.
'use strict';
const fs = require('fs');
const path = require('path');
const { spawnSync } = require('child_process');

const args = process.argv.slice(2);
const opt = (k, d) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : d; };
const ROOT = path.resolve(__dirname, '..');
const THETA = opt('--theta', process.env.THETA || 'theta');
const TIER = opt('--tier', 'standard');
const OUT = path.resolve(opt('--out', path.join(ROOT, 'results', 'gtow_suite_' + new Date().toISOString().slice(0, 10), 'run')));
const ONLY = opt('--only', null)?.split(',');
const THREADS = opt('--threads', process.env.THETA_THREADS || '');
const TIERS = ['quick', 'standard', 'full'];
if (!TIERS.includes(TIER)) { console.error(`--tier: ${TIERS.join(', ')}`); process.exit(2); }
const upTo = (t) => TIERS.indexOf(t) <= TIERS.indexOf(TIER);

// Thresholds. GTO Wizard's library is solved to 0.3 % of the pot (its catalog's accuracy for the 8-max library), so
// two equilibria of the same tree may differ by about that much in EV; frequencies of hands that are indifferent can
// differ more (mixes are not unique), so the per-class gap is loose and the root's action totals tighter.
//   exact:  the tree is GTO Wizard's, node for node (rivers; the K72 turn on GTO Wizard's per-runout rules).
//   approx: the street solved is GTO Wizard's but later streets are not (turn roots with preset or saved rivers):
//           the gaps measure the tree, not the solver.
const LIMITS = {
  pushfold: { ev_bb: [0.002, 0.005], freq: [0.1, 0.5] },
  exact: { ev_pct: [0.3, 0.6], freq: [3, 6], cls: [5, 8] },
  approx: { ev_pct: [0.6, 1.2], freq: [8, 12], cls: [10, 15] },
};

const FX = path.join(ROOT, 'fixtures', 'gtow');
const FLOPS = ['Ks7d2c', 'Ah9d4c', 'Qs8s3s', '6d5c4h', 'QsQd5c', 'Th9h6c'];
const flopFile = (b) => path.join(FX, `postflop_lib_8max_40bb_btn_bb_${b}.json`);
const checks = [];
checks.push({ name: 'hu_pushfold_5.125', tier: 'quick', kind: 'pushfold', fixture: path.join(FX, 'pushfold_lib_hu_5.125bb.json'), flags: [] });
for (const b of FLOPS) checks.push({ name: `river_${b}`, tier: 'quick', kind: 'exact', street: 'river', fixture: flopFile(b), flags: [] });
checks.push({ name: 'turn_Ks7d2c_exact', tier: 'standard', kind: 'exact', street: 'turn', fixture: flopFile('Ks7d2c'),
  flags: ['--no-river', '--turn', '--gtow-rounding', '--accuracy', '0.05', '--river-menus', path.join(FX, 'k72_exact', 'runout_bets_turn.json')] });
for (const b of FLOPS) checks.push({ name: `turn_${b}_preset`, tier: 'standard', kind: 'approx', street: 'turn', fixture: flopFile(b),
  flags: ['--no-river', '--turn', '--gtow-rounding', '--accuracy', '0.1', '--river-menus', 'preset'] });
for (const b of FLOPS) checks.push({ name: `turn_${b}_saved`, tier: 'full', kind: 'approx', control: true, street: 'turn', fixture: flopFile(b),
  flags: ['--no-river', '--turn', '--gtow-rounding', '--accuracy', '0.1', '--river-menus', 'saved'] });

const grade = (x, [pass, warn]) => (x == null || Number.isNaN(x) ? 'n/a' : x <= pass ? 'pass' : x <= warn ? 'warn' : 'FAIL');
const worst = (gs) => (gs.includes('FAIL') ? 'FAIL' : gs.includes('warn') ? 'warn' : 'pass');

fs.mkdirSync(OUT, { recursive: true });
const rows = [];
for (const c of checks) {
  if (!upTo(c.tier) || (ONLY && !ONLY.some((o) => c.name.includes(o)))) continue;
  const dir = path.join(OUT, c.name);
  const t0 = Date.now();
  const env = { ...process.env, ...(THREADS ? { THETA_THREADS: THREADS } : {}) };
  const r = spawnSync('node', [path.join(__dirname, 'compare_gtow.js'), c.fixture, '--theta', THETA, '--out', dir, ...c.flags],
    { env, encoding: 'utf8', maxBuffer: 1 << 28 });
  const secs = (Date.now() - t0) / 1000;
  let rep;
  try { rep = JSON.parse(fs.readFileSync(path.join(dir, 'compare_gtow.json'), 'utf8')); } catch (e) {
    rows.push({ ...c, verdict: 'FAIL', note: 'compare_gtow failed: ' + (r.stderr || r.stdout || e.message).trim().split('\n').slice(-3).join(' | '), secs });
    console.log(`${c.name}: FAIL (no report)`); continue;
  }
  const eqr = rep.find((x) => x.eqr_check)?.eqr_check;
  const row = { name: c.name, tier: c.tier, kind: c.kind, secs, eqr_fail: eqr ? eqr.failures.length : 0 };
  if (c.kind === 'pushfold') {
    const p = rep.find((x) => x.spots);
    row.tree = p.tree_same ? 'same' : 'DIFF';
    const sp = Object.values(p.spots);
    row.ev = Math.max(...sp.map((s) => s.mean_ev_gap_bb));
    row.freq = Math.max(...sp.flatMap((s) => s.gtow_freq.map((g, i) => Math.abs(g - s.theta_freq[i]))));
    row.cls = Math.max(...sp.map((s) => s.mean_strategy_gap_pts));
    row.grades = [p.tree_same ? 'pass' : 'FAIL', grade(row.ev, LIMITS.pushfold.ev_bb), grade(row.freq, LIMITS.pushfold.freq)];
    row.detail = Object.entries(p.spots).map(([k, s]) => `${k}: ${s.gtow_freq.map((g, i) => `${g.toFixed(2)}/${s.theta_freq[i].toFixed(2)}`).join(' ')}`).join('; ');
  } else {
    const p = rep.find((x) => x.street === c.street);
    const fx = JSON.parse(fs.readFileSync(c.fixture, 'utf8'));
    const rootName = c.street + ' root', root = fx.nodes[rootName], n = p.nodes?.[rootName];
    row.tree = p.tree_same ? 'same' : `DIFF (${p.tree_diff.length})`;
    row.solve = p.solve;
    if (!n || n.skipped) { row.grades = ['FAIL']; row.note = 'root not compared'; }
    else {
      const evPct = (side) => (100 * Math.abs(n.players[side].theta.ev - n.players[side].gtow.ev)) / root.pot;
      row.ev = Math.max(evPct('oop'), evPct('ip'));
      row.ev_bb = { BB: [n.players.oop.gtow.ev, n.players.oop.theta.ev], BTN: [n.players.ip.gtow.ev, n.players.ip.theta.ev] };
      row.freq = Math.max(...n.gtow_freq.map((g, i) => (n.theta_freq[i] == null ? 100 : Math.abs(g - n.theta_freq[i]))));
      row.cls = n.class_strategy_gap_pts;
      row.root = root.actions.map((a, i) => `${a.code} ${a.freq.toFixed(1)}/${n.theta_freq[i] == null ? '-' : n.theta_freq[i].toFixed(1)}`).join(' ');
      // the IP node after the check (river and turn), as a second look
      const ipName = `${c.street} X`, ip = p.nodes?.[ipName];
      const ipf = ip && !ip.skipped ? { gtow: ip.gtow_freq, theta: ip.theta_freq } : p.freq_at?.X;
      if (ipf) {
        row.ip_freq = Math.max(...ipf.gtow.map((g, i) => (ipf.theta[i] == null ? 100 : Math.abs(g - ipf.theta[i]))));
        if (p.freq_at?.X) row.ip = p.freq_at.X.codes.map((c, i) => `${c} ${p.freq_at.X.gtow[i].toFixed(1)}/${p.freq_at.X.theta[i] == null ? '-' : p.freq_at.X.theta[i].toFixed(1)}`).join(' ');
      }
      const L = LIMITS[c.kind];
      row.grades = [p.tree_same ? 'pass' : 'FAIL', grade(row.ev, L.ev_pct), grade(row.freq, L.freq), grade(row.cls, L.cls), ...(row.ip_freq != null ? [grade(row.ip_freq, L.freq)] : [])];
    }
  }
  if (row.eqr_fail) row.grades.push('FAIL');
  row.verdict = worst(row.grades);
  // Controls (the saved river menu on every river: Theta's tree before the preset) are graded for the table but never
  // fail the run: they show what the preset gains.
  if (c.control) row.verdict = `info (${row.verdict})`;
  rows.push(row);
  console.log(`${c.name}: ${row.verdict} (${secs.toFixed(0)} s)`);
}

const f = (x, d = 2) => (x == null || Number.isNaN(x) ? '-' : x.toFixed(d));
const lines = [];
lines.push(`Theta vs GTO Wizard match suite, tier ${TIER}, ${new Date().toISOString().slice(0, 16)}Z, theta ${THETA}`);
lines.push('Spots: GTO Wizard library MTTGeneral 8-max ChipEV, no rake, ante 0.125bb from every player (from the stack); BTN opens 2.3bb, SB folds, BB calls (40.125bb); heads-up MTTHUGeneral 5.125bb.');
lines.push(`Limits (pass / warn): exact trees EV ${LIMITS.exact.ev_pct.join(' / ')} % of the pot, root action ${LIMITS.exact.freq.join(' / ')} pts, class mean ${LIMITS.exact.cls.join(' / ')} pts; approximate trees ${LIMITS.approx.ev_pct.join(' / ')} %, ${LIMITS.approx.freq.join(' / ')} pts, ${LIMITS.approx.cls.join(' / ')} pts; push/fold EV ${LIMITS.pushfold.ev_bb.join(' / ')}bb, ${LIMITS.pushfold.freq.join(' / ')} pts. Tree differences and EQR-check failures fail.`);
lines.push('');
lines.push('| check | tree | kind | EV gap (% pot; push/fold bb) | root: action gap (pts) | IP after check (pts) | class gap (pts) | root GTOW / Theta (% of the time) | verdict | s |');
lines.push('|---|---|---|---|---|---|---|---|---|---|');
for (const r of rows) lines.push(`| ${r.name} | ${r.tree || '-'} | ${r.kind || '-'} | ${f(r.ev, r.kind === 'pushfold' ? 4 : 3)} | ${f(r.freq, 1)} | ${f(r.ip_freq, 1)} | ${f(r.cls, 1)} | ${r.root || r.detail || r.note || ''}${r.ip ? '; IP after check: ' + r.ip : ''} | ${r.verdict} | ${f(r.secs, 0)} |`);
const fails = rows.filter((r) => r.verdict === 'FAIL').length, warns = rows.filter((r) => r.verdict === 'warn').length, infos = rows.filter((r) => r.verdict.startsWith('info')).length;
lines.push('');
lines.push(`${rows.length} checks: ${rows.length - fails - warns - infos} pass, ${warns} warn, ${fails} fail${infos ? `, ${infos} controls (info)` : ''}`);
const txt = lines.join('\n') + '\n';
fs.writeFileSync(path.join(OUT, 'suite.txt'), txt);
fs.writeFileSync(path.join(OUT, 'suite.json'), JSON.stringify({ tier: TIER, theta: THETA, limits: LIMITS, rows }, null, 1));
console.log('\n' + txt);
if (fails) process.exitCode = 1;
