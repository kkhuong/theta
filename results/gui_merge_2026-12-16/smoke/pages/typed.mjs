// What a person types: read whole or refused with the place, on the forms themselves (js/typed.js, js/rangetext.js; their tables are tests/typed.mjs and theta-library gtow.rs).
export default async function ({ $$, text, go, until, click, input, check, dialog, closeDialogs }) {
  const shownErr = () => $$('.solve-bar .err').filter((x) => !x.hidden && !x.closest('[hidden]')).map(text).join(' | ');
  const kept = (key) => JSON.parse(localStorage.getItem(`theta.${key}`) || 'null');
  const seen = (label) => $$(`[aria-label="${label}"]`).find((x) => !x.closest('[hidden]'));

  const solve = () => click($$('.solve-bar button').find((x) => /^Solve/.test(text(x)) && !x.closest('[hidden]')));

  // ---------- a range pasted into the Postflop form ----------
  await go('#/postflop');
  await until(() => seen('Pot'));
  const paste = async (t) => {
    click(/^Paste$/, $$('.rin')[0]);
    await until(() => dialog());
    input(dialog().querySelector('textarea'), t);
    click(/^Use range$/, dialog());
    const refused = () => dialog() && $$('.err', dialog()).find((x) => !x.hidden);
    await until(() => !dialog() || refused(), 5000);
    const said = refused() ? text(refused()) : '';
    if (dialog()) click(/^Cancel$/, dialog());
    closeDialogs();
    return said;
  };
  for (const t of ['AsKs', 'AsAh', 'AA,AsKd:0.5']) {
    const said = await paste(t);
    check(`${t} stays as it is`, !said && await until(() => kept('postflop.form')?.oop === t, 3000), `${said} ${kept('postflop.form')?.oop}`);
  }
  for (const [t, part] of [['AA,KK,AKx,22-', 'AKx'], ['AA:1.5', 'AA:1.5'], ['22+, A2z+', 'A2z+']]) {
    const said = await paste(t);
    check(`${t}: "${part}" is named and the range is not taken`, said.includes(part) && kept('postflop.form').oop === 'AA,AsKd:0.5', `${said} ${kept('postflop.form').oop}`);
  }

  // ---------- an amount ----------
  input(seen('Board'), 'Js8s4s2d7h');
  input(seen('Ante'), 'none');
  input(seen('Pot'), '5,5');
  input(seen('Effective stack'), '11');
  check('5,5 is 5.5, and the SPR follows', kept('postflop.form').pot === 5.5 && $$('#main p').some((x) => text(x) === 'SPR 2.0'), `${kept('postflop.form').pot} ${$$('#main p').map(text).filter((x) => x.startsWith('SPR'))}`);
  input(seen('Pot'), '1.000');
  solve();
  await until(() => shownErr());
  check('1.000 can be read in two ways: no solve, and the pot is named', /^Pot: "1\.000" can be 1,000 or 1\./.test(shownErr()), shownErr());

  // ---------- blinds and stacks of Quick MTT ----------
  localStorage.setItem('theta.preflop.show', '"setup"');
  localStorage.setItem('theta.preflop.kind', '"quick"');
  await go('#/preflop');
  const blinds = await until(() => seen('Blinds'), 5000);
  input(blinds, '1000/2000/25');
  solve();
  await until(() => shownErr());
  check('1000/2000/25: who posts it is asked, and nothing is solved', /^Blinds: Who posts the ante of 25/.test(shownErr()), shownErr());
  input(blinds, '250/500/500');
  const q = kept('preflop.qForm');
  check('250/500/500 is a big blind ante', q.sb === 250 && q.bb === 500 && q.ante === 500 && q.anteKind === 'bb', JSON.stringify([q.sb, q.bb, q.ante, q.anteKind]));
  check('what Solve said goes with the next change', !shownErr(), shownErr());

  // ---------- payouts ----------
  click($$('.ts-kinds [role=radio]').find((x) => text(x) === 'Tournament'));
  const payouts = await until(() => seen('Payouts'));
  const line = () => text(payouts.parentElement.querySelector('.fld-h'));
  input(payouts, '$1,000 $500 $250');
  check('$1,000 $500 $250', line() === '3 places paid, 1,750 in prizes', line());
  input(payouts, '20, 30, 50');
  check('prizes that rise are questioned', /place 2 pays 30, more than the 20 above it/.test(line()), line());
  input(payouts, '500,300,200');
  check('500,300,200 is refused', /can be one number/.test(line()), line());
}
