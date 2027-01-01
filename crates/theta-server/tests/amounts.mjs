// Run by tests/amounts.rs: the answers of a spot in chips, shown in big blinds (web/app/js/answerunit.js), against the same spot asked in big blinds; and
// what the page does when the form changes while a solve runs. Exits 1 and prints the failures.
//
//   node tests/amounts.mjs WEB_APP_JS_DIR ASKED_JSON
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [jsDir, file] = process.argv.slice(2);
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const V = await load('answerunit.js');
const U = await load('amounts.js');
const bad = [];
/** The first numbers that are not alike, times taken left out; names of lines and bets are in each spot's own chips. */
const SKIP = new Set(['spot', 'file_info', 'saved', 'loaded', 'run', 'ms', 'elapsed_ms', 'seconds', 'cpu_seconds', 'gpu_seconds', 'handle', 'file', 'estimate', 'memory_mb', 'memory_mb_compressed', 'est_seconds', 'round_to', 'chip_unit', 'tree']);
function differ(a, b, at, out) {
  if (typeof a === 'number' && typeof b === 'number') { if (Math.abs(a - b) > 0.012 * Math.max(1, Math.abs(a) / 20)) out.push(`${at}: ${a} asked in big blinds, ${b} shown`); return; }
  if (Array.isArray(a) && Array.isArray(b)) { a.forEach((x, i) => differ(x, b[i], `${at}[${i}]`, out)); return; }
  if (a && b && typeof a === 'object') { const [ka, kb] = [Object.keys(a), Object.keys(b)]; ka.forEach((k, i) => { if (!SKIP.has(k) && !k.endsWith('seconds')) differ(a[k], b[k] ?? b[kb[i]], `${at}.${k}`, out); }); }
}
let seen = 0;
for (const { payouts, bb, chips } of JSON.parse(readFileSync(file, 'utf8'))) {
  bb.forEach(([op, , want], i) => {
    const [, args, got] = chips[i];
    // The page: a form in big blinds that has been changed since the question was sent. The answer goes by the question.
    U.showIn({ amounts: 'bb', bigBlind: 77 }, chips[0][1]);
    const raw = structuredClone(got);
    const shown = V.inView(op, args, structuredClone(got));
    const out = [];
    differ(want, shown, `${op} ${args.line ?? ''}${payouts ? ' (prizes)' : ''}`, out);
    bad.push(...out.slice(0, 6));
    seen += 1;
    // Switched to chips and back: what the server said, and what was shown.
    if (args.pot || got.spot) {
      const was = V.arrived(args.pot ? args : got.spot);
      U.showIn({ amounts: 'chips' }, args.pot ? args : got.spot);
      const now = V.reUnit(structuredClone(shown), was);
      const back = [];
      differ(raw, now, `${op}, switched to chips`, back);
      bad.push(...back.slice(0, 3));
      // In chips nothing is divided.
      const plain = [];
      differ(raw, V.inView(op, args, structuredClone(got)), `${op}, in chips`, plain);
      bad.push(...plain.slice(0, 3));
    }
  });
}
if (seen < 15) bad.push(`only ${seen} answers`);
if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
