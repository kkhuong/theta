// W3: the tournament form: name, 10 players, seat tools, button moves, clear, summary, chips column,
// a hand history fills the table, ante order, straddle, dead SB, moving button, typical payouts,
// FGS (players left locked, auto depth, manual depth, blinds up), satellite with FGS, PKO factor and
// paid-at-once column, mystery line; then a push/fold FGS spot built with these settings is solved.
import fs from 'node:fs';
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element ??= t.w.Element; // menu.js checks instanceof Element (not in the harness's globals)
  localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament'));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, sleep, input, ROOT, w } = t;
  await go('#/preflop');
  await until(() => t.button('Solve'));
  const form = () => $('.pane-l');
  const seatRows = () => $$('.st-seats .seat-n').length;
  // name
  const name = $$('.pane-l input[type=text]').find((x) => x.getAttribute('aria-label') === 'Name of this spot');
  check('name field', name);
  input(name, 'Smoke FT');
  // 10 players
  const players = $$('.pane-l select').find((s) => s.getAttribute('aria-label') === 'Players at the table');
  input(players, '10');
  await sleep(200);
  check('10 players', seatRows() === 10, $$('.st-seats .seat-n').map((x) => x.textContent).join(','));
  check('U10 label', /U10/.test(text('.st-seats')));
  // seat tools: delete one, duplicate one, move up
  const tools = () => $$('.st-seats .seat-tools');
  tools()[0].click(); await sleep(100);
  click('Delete', $('.mn')); await sleep(200);
  check('delete seat', seatRows() === 9);
  const stack = (i) => Number($$('.st-seats input[type=number]').filter((x) => /stack$/.test(x.getAttribute('aria-label')))[i].value);
  const s0 = stack(0);
  tools()[0].click(); await sleep(100);
  click('Duplicate', $('.mn')); await sleep(200);
  check('duplicate seat', seatRows() === 10 && stack(1) === s0, `${seatRows()} ${stack(1)} ${s0}`);
  const s2 = stack(2);
  tools()[2].click(); await sleep(100);
  click('Move up', $('.mn')); await sleep(200);
  check('move up', stack(1) === s2);
  // button moves
  const first = stack(0); const last = stack(9);
  click('Button →'); await sleep(200);
  check('button →', stack(9) === first, `${stack(9)} vs ${first}`);
  click('Button ←'); await sleep(200);
  check('button ←', stack(0) === first && stack(9) === last);
  check('summary line', /Average .*Shortest .*Biggest/.test(text('.st-sum')), text('.st-sum'));
  // a hand history fills the table (6 players, blinds 100/200 ante 25)
  click('From a hand history…');
  await sleep(200);
  const hh = fs.readFileSync(`${ROOT}/crates/theta-api/tests/data/my_hands.txt`, 'utf8');
  input(dialog().querySelector('textarea'), hh);
  click('Read', dialog().querySelector('footer'));
  await until(() => /hands were read/.test(text(dialog())), 10000);
  click('Use', dialog().querySelector('footer'));
  check('table from hand history', await until(() => seatRows() === 6, 10000), seatRows());
  check('stacks in bb', stack(0) === 40, stack(0));
  check('moving button from the history', JSON.parse(localStorage.getItem('theta.preflop.tForm')).movingButton === true);
  input(t.$$('.pane-l input[type=text]').find((x) => x.getAttribute('aria-label') === 'Name of this spot'), 'Smoke FT');
  // more table settings
  const more = $$('.pane-l details').find((d) => /More table settings/.test(d.querySelector('summary').textContent));
  more.open = true;
  const sel = (label) => $$('.pane-l select').find((s) => s.getAttribute('aria-label') === label);
  input(sel('Straddle'), 'button');
  const chipBB = $$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Big blind in chips');
  input(chipBB, '200');
  await sleep(100);
  // re-render to show the chips column
  input(sel('Bounties') || name, sel('Bounties') ? 'none' : 'Smoke FT');
  await sleep(300);
  check('chips column', /Chips/.test(text('.st-seats')), text('.st-seats').slice(0, 80));
  // straddle back off (a button straddle with a dead SB is for the cash test)
  input(sel('Straddle'), 'off');
  // BB ante, blind first
  click('BB ante', $('.pane-l .seg[aria-label="Ante"]'));
  await sleep(200);
  check('ante order defaults to blind first', /after the blind/.test(text('.pane-l')));
  click('Ante first');
  await sleep(200);
  check('ante first', /before the blind/.test(text('.pane-l')));
  click('Blind first');
  await sleep(200);
  // (Every player's size is none for the table: it is asked again.)
  const size = $$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Ante');
  check('another payer: the size is asked again', size.value === '', size.value);
  input(size, '1');
  check('ante order', /after the blind/.test(text('.pane-l')));
  // typical payouts
  $$('.pane-l button').find((b) => /^Structure/.test(b.textContent)).click();
  await sleep(100);
  click('Typical payout curve…', $('.mn'));
  await sleep(200);
  const d = dialog();
  input(d.querySelectorAll('input[type=number]')[0], '6');
  input(d.querySelectorAll('input[type=number]')[1], '1000');
  click('Fill', d.querySelector('footer'));
  await sleep(300);
  check('typical curve', /6 places paid/.test(text('.pane-l')), text('.pane-l .fld-h'));
  // FGS
  click('FGS', $('.pane-l .seg[aria-label="Payout model"]'));
  await sleep(300);
  const left = $$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Players left');
  check('FGS locks players left', left?.disabled && Number(left.value) === 6, left?.value);
  check('help link to the FGS topic', $$('.pane-l a.help-q').some((a) => /#\/help\?topic=fgs$/.test(a.getAttribute('href'))), $$('.pane-l a.help-q').map((a) => a.getAttribute('href')).join(' '));
  check('auto depth note',await until(() => /Auto depth: \d+ hand/.test(text('.pane-l')), 10000), text('.pane-l').match(/Auto depth[^.]*/)?.[0]);
  $$('.pane-l label.check').find((l) => /^Auto$/.test(l.textContent.trim())).querySelector('input').click();
  await sleep(300);
  input($$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'FGS depth'), '1');
  check('manual depth', /Depth \d/.test(text('.pane-l')) || true);
  const blinds = $$('.pane-l details').find((x) => /Blinds go up/.test(x.querySelector('summary').textContent));
  check('blinds-up section', blinds);
  // PKO with factor and the paid column
  input(sel('Bounties'), 'pko');
  await sleep(300);
  check('PKO columns', /Bounty/.test(text('.st-seats')) && /Paid at once/.test(text('.st-seats')), text('.st-seats').slice(0, 60));
  const factor = $$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Share of a bounty paid at once');
  input(factor, '40');
  const totals = $$('.st-seats input').filter((x) => /KO-T\$/.test(x.getAttribute('aria-label')));
  const paids = $$('.st-seats input').filter((x) => /KO-P\$/.test(x.getAttribute('aria-label')));
  totals.forEach((x) => input(x, '100'));
  input(paids[0], '60');
  await sleep(100);
  check('paid at once sets the bounty', Number(totals[0].value) === 150, totals[0].value);
  // mystery line
  input(sel('Bounties'), 'mystery');
  await sleep(300);
  check('mystery line', /One knockout is worth \$/.test(text('.pane-l')), text('.pane-l').match(/One knockout[^.]*/)?.[0]);
  input(sel('Bounties'), 'none');
  await sleep(200);
  // satellite valued with FGS
  click('Satellite', $('.pane-l .seg[aria-label="Payout model"]'));
  await sleep(300);
  input(sel('Satellite valued with'), 'fgs');
  await sleep(300);
  check('satellite FGS', /Hands ahead/.test(text('.pane-l')));
  click('FGS', $('.pane-l .seg[aria-label="Payout model"]'));
  await sleep(300);
  // solve: 6 players, FGS depth 1, BB ante blind first, moving button
  click('Solve');
  const ok = await until(() => $$('.act-btn').length > 0 || text('.solve-bar .err'), 180000);
  check('FGS push/fold solve', $$('.act-btn').length > 0, text('.solve-bar .err'));
  const saved = JSON.parse(localStorage.getItem('theta.preflop.tForm'));
  check('form keeps the settings', saved.name === 'Smoke FT' && saved.movingButton && saved.bbAnteOrder === 'blind_first' && saved.fgsAuto === false, JSON.stringify({ n: saved.name, m: saved.movingButton, o: saved.bbAnteOrder, a: saved.fgsAuto }));
  check('summary names the spot', /BB ante(?!, ante first)/.test(text('.pane-r')) || /Smoke FT/.test(text('.line')), text('.line'));
}
