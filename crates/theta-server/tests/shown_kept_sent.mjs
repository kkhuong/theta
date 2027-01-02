// Run by tests/shown_kept_sent.rs: what a field of the Postflop or the 3-way page shows is what is kept and what is sent (docs/design/one_state_app_2027-01.md, commit 1).
// Every setting of both tables, each value of a menu, at three big blinds: written into the form, kept as JSON and read again, sent, read from what was sent into an
// untouched form (a file, Show), and sent again. What fails today stands in FAILS with its reason: a list that may only get shorter.
// The fields that are in no table yet (pot, stacks, ranges, sizes, payouts) come in here as they move into one.
//
//   node tests/shown_kept_sent.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const jsDir = process.argv[2];
const load = (file) => import(pathToFileURL(path.join(jsDir, file)).href);
const Settings = await load('advancedmodel.js');
const Amounts = await load('amounts.js');
const Multiway = await load('multiwaymodel.js');
const Postflop = await load('postflopform.js');
const { MULTIWAY_SETTINGS } = await load('multiwaysettings.js');
const { POSTFLOP_SETTINGS } = await load('postflopsettings.js');

/** What is known to fail: 'page setting at a big blind of N: what'. Mended: taken out, or the test says so. @type {Record<string, string>} */
const FAILS = {};

/** A value of a setting that is not its default, in the game's chips. */
const NUMBERS = { allinThreshold: 300, commitFlop: 65, commitTurn: 15, commitRiver: 15, maxRaises: 2, spikeGrace: 10, memoryMb: 4000, samples: 500, timeLimit: 90, settleBand: 2, settleFloor: 0.5, settleMin: 200, gpuShare: 40 };
const CHIPS = { maxBet: 5, maxBetTotal: 12, increment: 2, minBet: 4, roundTo: 1, chipUnit: 1 };
const TEXTS = { runoutBets: '[{"line":"r:0:c:c","flop":"Kh7d2c","bet":"50"}]' };
function valuesOf(setting, big_blind) {
  if (setting.kind === 'select') return setting.options.map(([value]) => value).filter((value) => String(value) !== String(setting.def ?? ''));
  if (setting.kind === 'grid') return setting.rows.slice(0, 1).flatMap(([row]) => setting.cols.slice(-1).map(([column]) => ({ [row]: { [column]: '40' } })));
  if (setting.key in CHIPS) return [CHIPS[setting.key] * big_blind];
  return [NUMBERS[setting.key] ?? TEXTS[setting.key]];
}

const RANGES = ['AA,KQs,QJs,76s,99', 'KK,AKs,JTs,A5s', '77,AQs,T9s,KJs'];
const bets = { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', '100'] };
const PAGES = {
  postflop: {
    settings: POSTFLOP_SETTINGS,
    form: (big_blind) => Postflop.spotForm(Postflop.freshForm(), { board: 'Kh7d2c', pot: 9 * big_blind, stack: 20 * big_blind, oop: RANGES[0], ip: RANGES[1], oopPos: 'BB', ipPos: 'BTN', bets, cap: 2, bunching: 'none' }),
    // (As postflop/setup.js argsNow puts a question together.)
    send: (form) => {
      const args = { board: form.board, pot: form.pot, stack: form.stack, oop_range: form.oop, ip_range: form.ip, bets: { river: { bet: '75,a', raise: '100' } }, cap: 2, settle: 'early', seats: { oop: form.oopPos, ip: form.ipPos } };
      return Amounts.sayBlinds(form, Settings.sendSettings(POSTFLOP_SETTINGS, form, Object.assign(args, Postflop.limitArgs(form))));
    },
    read: (args, form) => Postflop.spotForm(form, Postflop.solveSpotFields(args, 1, form.amounts).fields),
  },
  multiway: {
    settings: MULTIWAY_SETTINGS,
    form: (big_blind) => Multiway.spotForm(null, { board: 'Kh7d2c5s9h', pot: 9 * big_blind, players: ['BB', 'CO', 'BTN'].map((pos, at) => ({ pos, stack: (20 + 5 * at) * big_blind, range: RANGES[at], put: '' })), bets, cap: 2, bunching: 'none' }),
    send: (form) => Multiway.requestOf(form),
    read: (args, form) => Multiway.spotForm(form, { ...Multiway.requestFields(args).fields, amounts: form.amounts }),
  },
};

const failed = [];
let tried = 0;
/** Two values of a field: numbers by what they are, whatever was typed. */
const isSame = (one, other) => isDeepStrictEqual(one, other) || (typeof one !== 'object' && String(one) === String(other));
for (const [page, { settings, form: untouched, send, read }] of Object.entries(PAGES)) {
  for (const big_blind of [1, 100, 0.5]) {
    const plain = () => { const form = untouched(big_blind); Amounts.setBlinds(form, { sb: big_blind / 2, bigBlind: big_blind }); form.amounts = big_blind === 1 ? 'bb' : 'chips'; form.ante = 0; form.anteType = 'none'; return form; };
    for (const setting of settings) for (const value of valuesOf(setting, big_blind)) {
      const name = `${page} ${setting.key}=${JSON.stringify(value)} at a big blind of ${big_blind}`;
      const say = (what) => failed.push(`${name}: ${what}`);
      if (value === undefined) { say('this test has no value for it: give it one'); continue; }
      const form = { ...plain(), [setting.key]: value };
      // (A setting that does not count here is not sent: its reason is shown beside it.)
      if (Settings.reasonOff(setting, form) || !Settings.isThere(setting, form)) continue;
      tried++;
      try {
        const kept = JSON.parse(JSON.stringify(form));
        if (!isSame(kept[setting.key], value)) say(`kept as ${JSON.stringify(kept[setting.key])}`);
        const sent = send(structuredClone(kept));
        const without = send(plain());
        if (isDeepStrictEqual(sent, without)) { say('shown, and not sent'); continue; }
        const shown = read(structuredClone(sent), plain());
        if (!isSame(shown[setting.key], value)) say(`sent as ${JSON.stringify(Object.fromEntries(Object.entries(sent).filter(([key, one]) => !isDeepStrictEqual(one, without[key]))))}, shown as ${JSON.stringify(shown[setting.key])}`);
        const again = send(structuredClone(shown));
        if (!isDeepStrictEqual(again, sent)) say(`sent again with other words: ${[...new Set([...Object.keys(sent), ...Object.keys(again)])].filter((key) => !isDeepStrictEqual(again[key], sent[key])).map((key) => `${key} ${JSON.stringify(sent[key])}, then ${JSON.stringify(again[key])}`).join('; ')}`);
      } catch (error) { say(`refused: ${error.message}`); }
    }
  }
}
const unknown = failed.filter((one) => !Object.keys(FAILS).some((known) => one.startsWith(known)));
const mended = Object.keys(FAILS).filter((known) => !failed.some((one) => one.startsWith(known)));
if (unknown.length || mended.length) {
  console.error([...unknown, ...mended.map((known) => `mended, take it out of FAILS: ${known}`)].join('\n'));
  process.exit(1);
}
console.log(`ok: ${tried} values, ${Object.keys(FAILS).length} known to fail`);
