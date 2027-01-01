// Run by tests/tourney_form.rs: loads every GTOW ICM spot file into the quick tournament form's
// model (web/app/js/tourney.js) and prints, per spot, whether the form's nash request equals the
// file's theta_request (from the spot and from the theta_request alone), the form's ladder text, its
// players left / places paid, its seat names and the model it solves with.
//
//   node tests/tourney_form.mjs WEB_APP_JS_DIR FIXTURES_DIR
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, fixtures] = process.argv.slice(2);
const { formFromSpotFile, requestOf, standing, modelOf } = await import(pathToFileURL(path.join(jsDir, 'tourney.js')).href);
const { seatLabels } = await import(pathToFileURL(path.join(jsDir, 'positions.js')).href);
const { readLobby } = await import(pathToFileURL(path.join(jsDir, 'typed.js')).href);
const noGenerate = () => { throw new Error('a spot file lists its field; nothing should be generated'); };
const out = [];
for (const name of fs.readdirSync(fixtures).filter((f) => f.endsWith('.json') && f !== 'spots.json').sort()) {
  const spot = JSON.parse(fs.readFileSync(path.join(fixtures, name), 'utf8'));
  const want = spot.theta_request.args;
  const form = formFromSpotFile(spot);
  const got = await requestOf(form, noGenerate);
  const fromRequest = await requestOf(formFromSpotFile(spot.theta_request), noGenerate);
  out.push({
    name, equal: isDeepStrictEqual(got, want), equal_from_request: isDeepStrictEqual(fromRequest, want),
    got: isDeepStrictEqual(got, want) ? null : got,
    left: standing(form).left, paid: standing(form).paid, ladder: readLobby(form.ladderText).map(({ first, last, prize }) => ({ first, last, prize })),
    players: form.players, seats: seatLabels(form.players), model: modelOf(form),
  });
}
process.stdout.write(JSON.stringify(out));
