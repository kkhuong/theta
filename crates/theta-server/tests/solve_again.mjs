// Run by tests/solve_again.rs: what the nodelock panel and the progress bar go by (web/app/js/stoprule.js, postflopform.js), for nodelocks of a Fast solve.
// Prints { checks: [{ name, ok, got, want }] }.
//
//   node tests/solve_again.mjs WEB_APP_JS_DIR CASES_JSON   (CASES_JSON: [{ form, target, events, run }])
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [jsDir, cases] = process.argv.slice(2);
const { goesTo, heldPct, wayGone } = await import(pathToFileURL(path.join(jsDir, 'stoprule.js')).href);
const { againArgs } = await import(pathToFileURL(path.join(jsDir, 'postflopform.js')).href);
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: got === want, got, want });

for (const { form, target, events, run } of JSON.parse(readFileSync(cases, 'utf8'))) {
  const typed = Number(form.accuracy) || null;
  const names = typed ? `typed ${typed}` : 'nothing typed';
  eq(`${names}: the panel`, goesTo(againArgs(form), target), typed ?? 1.5);
  eq(`${names}: the answer`, run.target_exploitability_pct, typed ?? 1.5);
  const looks = events.filter((event) => heldPct(event, event.accuracy_of) > 0);
  eq(`${names}: the bar`, [...new Set(looks.map((event) => event.target_exploitability_pct))].join(), String(typed ?? 1.5));
  const start = heldPct(looks[0], looks[0].accuracy_of);
  eq(`${names}: the bar is full where it stopped`, wayGone(looks.at(-1), start), 1);
}
eq('before the spot has said its own', goesTo({}, undefined), null);
eq('no target, no way', wayGone({ exploitability_pct: 2 }, 3), null);

console.log(JSON.stringify({ checks }));
