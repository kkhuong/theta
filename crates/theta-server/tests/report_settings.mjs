// Run by tests/report_settings.rs: the flop report's Advanced settings, Best size and Patterns (web/app/js/reportsettings.js,
// patternsmodel.js) without a page. Exits 1 and prints the failures.
//
//   node tests/report_settings.mjs WEB_APP_JS_DIR            the checks
//   node tests/report_settings.mjs WEB_APP_JS_DIR --cases    JSON for the solver: what the dialogs send
import { writeFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, mode] = process.argv.slice(2);
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const R = await load('reportsettings.js');
const M = await load('advancedmodel.js');
const P = await load('patternsmodel.js');
const { PAUSED_FEATURES } = await load('paused.js');
PAUSED_FEATURES.playerModels = false; // (The settings with the feature there; paused_features.mjs has them without.)
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const refuses = (name, run, arg, says) => { try { run(); bad.push(`${name}: not refused`); } catch (e) { if (e.arg !== arg || !e.message.includes(says)) bad.push(`${name}: ${e.arg}: ${e.message}`); } };

// A small spot: two short ranges, one pot behind, three flops.
const spot = { pot: 6, stack: 6, oop_range: 'AA,KK,A5s,JTs,98s', ip_range: 'QQ,AKs,KQs,T9s,77', bets: { flop: { bet: '50', raise: 'a' }, turn: { bet: '75', raise: 'a' }, river: { bet: '75', raise: 'a' } }, cap: 2, accuracy: 3, settle: false };
const flops = ['Kh7d2c', '9h8h6c', 'AsAd5c'];
const base = () => ({ spot: structuredClone(spot), flops });
const VALUES = { villain: { villain: 'nit' }, villainPlayer: { villain: 'nit', villainPlayer: 'oop' }, villainAggressor: { villain: 'nit', villainAggressor: 'ip' }, villainTrust: { villain: 'nit', villainTrust: 50 }, leadRaise: { leadRaise: '33' }, noLeadRaise: { leadRaise: 'none' }, device: { device: 'cpu' }, saved: { saved: 'again' } };
const BY_HAND = {
  villain: { villain_model: { model: 'nit' } }, villainPlayer: { villain_model: { model: 'nit', player: 'oop' } }, villainAggressor: { villain_model: { model: 'nit', aggressor: 'ip' } }, villainTrust: { villain_model: { model: 'nit', trust: 0.5 } },
  leadRaise: { lead_raise: '33' }, noLeadRaise: { lead_raise: '' }, device: { device: 'cpu' }, saved: { refresh: true, cache: false },
};

if (mode === '--cases') {
  // A raise against a lead needs chips for more than one size: at the pot behind both are all-in.
  const deep = () => ({ spot: { ...structuredClone(spot), stack: 15 }, flops: ['Kh7d2c'] });
  // One flop: a setting that is not used gives the plain answer there too.
  const one = () => ({ ...base(), flops: ['Kh7d2c'] });
  const report = Object.entries(VALUES).map(([name, more]) => ({ name, args: R.addReport(/lead/i.test(name) ? deep() : one(), more, 'spot') }));
  const at = { flopClass: 'K-high' };
  writeFileSync(1, JSON.stringify({
    plain: one(), deep: deep(), report,
    best: [R.addBestSize(base(), {}), R.addBestSize(base(), { sizePlayer: 'ip', sizeList: '40, 80', sizeRefine: 'on', device: 'cpu', leadRaise: '33', saved: 'again' })],
    patterns: [P.patternArgs(base(), {}, { minFlops: 1 }), P.patternArgs(base(), at, { minFlops: 1, maxFlops: 1, line: 'check, check' }), P.patternArgs(base(), { ...at, turnClass: 'blank' }, { minFlops: 1, maxFlops: 1, line: 'check, check', turnLine: 'check, check', maxTurnCards: 2 })],
  }));
  process.exit(0);
}

eq('nothing changed, nothing sent', R.addReport(base(), {}, 'spot'), base());
for (const [k, more] of Object.entries(VALUES)) eq(`${k}: as written by hand`, R.addReport(base(), more, 'spot'), { ...base(), ...BY_HAND[k] });
eq('a lead raise with GTO Wizard sizes is not sent', R.addReport(base(), { leadRaise: '33' }, 'gtow'), base());
const kept = { more: { villain: 'nit', villainPlayer: 'oop', device: 'cpu' }, positions: 'BB BTN' };
eq('a player model stays with its positions', R.forPositions(structuredClone(kept), { oop: 'BB', ip: 'BTN' }), kept);
eq('and goes with others', R.forPositions(structuredClone(kept), { oop: 'BB', ip: 'CO' }), { more: { device: 'cpu' }, positions: 'BB CO' });
eq('who plays without a model is not sent', R.addReport(base(), { villainPlayer: 'oop', villainTrust: 50 }, 'spot'), base());
refuses('CPU and GPU with a half-trusted read', () => R.addReport(base(), { villain: 'nit', villainTrust: 50, device: 'both' }, 'spot'), 'device', 'solved on the CPU');
eq('CPU and GPU with a model', R.addReport(base(), { villain: 'nit', device: 'both' }, 'spot').device, 'both');
refuses('trust', () => R.addReport(base(), { villain: 'nit', villainTrust: 120 }, 'spot'), 'villain_model.trust', 'at most 100');
eq('best size', R.addBestSize({}, { sizePlayer: 'ip', sizeList: '80 40', sizeRefine: 'on' }), { player: 'ip', sizes: [80, 40], refine: true });
// Under a payout model an EV is prize money, not big blinds; and a player model Best size does not take is said.
eq('best size: what a size loses', [{}, { equity: { model: 'icm' } }, { equity: { model: 'chip_ev' } }].map((spot) => R.lossText('0.012', spot)), ['0.012 bb a hand', '0.012 in prize money a hand', '0.012 bb a hand']);
eq('best size: the player model', [R.notInBestSize({}), /not take the player model \(Nit\)/.test(R.notInBestSize({ villain: 'Nit' }))], ['', true]);
eq('best size: how it is solved', R.addBestSize({}, { device: 'cpu', leadRaise: '33', saved: 'again' }), { device: 'cpu', lead_raise: '33', refresh: true });
eq('best size: the menu has its own raises', R.addBestSize({}, { leadRaise: '33' }, 'gtow'), {});
refuses('one size', () => R.addBestSize({}, { sizeList: '33, 33' }), 'sizes', 'two or more');
const list = R.reportSettings({ models: [{ name: 'nit', kind: 'preset' }], pos: { oop: 'BB', ip: 'BTN' } });
eq('models and positions in the choices', [list[0].options[1][1], list[1].options[0][1]], ['nit (preset)', 'IP (BTN)']);
for (const [k, more] of Object.entries(VALUES)) { const all = M.readSettings(list.filter((s) => !s.best), R.addReport(base(), more, 'spot')); eq(`${k} read back`, Object.fromEntries(Object.entries(more).map(([x]) => [x, all[x]])), more); }

eq('patterns: the flop level takes no line', P.patternArgs({ ...base(), sizes: 'gtow', lead_raise: '33', villain_model: { model: 'nit' }, why: true }, {}, { line: 'check, check' }), { ...base(), level: 'flop', sizes: 'gtow', lead_raise: '33' });
eq('patterns: the river level', P.patternArgs(base(), { flopClass: 'low', turnClass: 'blank' }, { turnLine: 'check, check' }), { ...base(), level: 'river', flop_class: 'low', turn_class: 'blank', turn_line: 'check, check' });
eq('patterns: names', ['b33', 'allin', 'r55', 'check'].map(P.actionName), ['Bet 33%', 'All-in', 'Raise 55%', 'Check']);
const r = { level: 'flop', actions: { oop: ['check', 'b33'], ip: ['check'] }, overall: { class: 'all', flops: 3, share: 1, oop: { check: 0.4, b33: 0.6 }, ip: { check: 1 }, eqr: null }, classes: [{ class: 'low', flops: 1, share: 0.3, oop: { check: 1 }, ip: null }, { class: 'low rainbow', same_as: 'low', flops: 1 }] };
eq('patterns: rows', P.patternRows(r).map((x) => [x.name, x.flops, x.oop, x.ip]), [['All flops', 3, [0.4, 0.6], [1]], ['low', 1, [1, null], [null]]]);
eq('patterns: where', P.crumbs({ flopClass: 'low', turnClass: 'blank' }, { turn: { line: 'check, check' } }).map((x) => x[0]), ['All flops', 'low: check, check', 'Blank']);

if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
