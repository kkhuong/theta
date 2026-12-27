// The first 3-way solve of a new theta folder, from the page (#/multiway, js/multiway.js): its file needs a folder that nobody has made yet
// (work/open). Runs first (its name), and in scripts/app-smoke.sh always: only a page asks for the folder and then saves into it.
const SMALL = { anteType: 'none', board: 'Kh7d2c5s9h', pot: 7.5, players: [{ pos: 'BB', stack: 20, range: 'QQ,99,A9s', put: '' }, { pos: 'CO', stack: 20, range: 'JJ,AKs', put: '' }, { pos: 'BTN', stack: 20, range: 'TT,KQs', put: '' }],
  bets: { flop: ['33', ''], turn: ['66', ''], river: ['66', ''] }, cap: 1, iterations: 60, bunching: 'none' };
export async function before() { localStorage.setItem('theta.multiway.form', JSON.stringify(SMALL)); }
export default async function (t) {
  const $ = (s) => document.querySelector(s);
  const last = () => JSON.parse(localStorage.getItem('theta.multiway.last') || 'null')?.file || '';
  location.hash = '#/multiway';
  await t.until(() => $('.solve-bar .btn.primary'), 8000);
  $('.solve-bar .btn.primary').click();
  await t.until(() => last() || !$('.solve-bar .err')?.hidden, 60000);
  t.check('solved', !!last(), $('.solve-bar .err')?.textContent);
  const stat = await fetch(`${t.SERVER}api/fs/stat?path=${encodeURIComponent(last())}`).then((r) => r.json());
  t.check('its file is there, in the page\'s own folder', stat.exists && /[\\/]open[\\/]3way-[^\\/]*$/.test(last()), JSON.stringify(stat));
}
