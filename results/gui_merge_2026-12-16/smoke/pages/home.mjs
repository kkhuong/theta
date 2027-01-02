// Start page, the top bar, the shortcuts dialog, one light theme (no dark style, no switch, a stored theme
// forgotten) and every page's route.
export async function before(t) {
  await t.setPaused({ myHands: false, playerModels: false });
  // A theme an older version stored: the app ignores it and forgets it.
  localStorage.setItem('pie.pref.theme', '"dark"');
}
export default async function (t) {
  const { $, $$, text, go, check, click, dialog, closeDialogs, key, sleep } = t;
  check('home heading', text('.home h1') || text('main h1'), text('main').slice(0, 80));
  const nav = $$('.nav a').map((a) => a.textContent);
  check('nav has the sections', ['Sims', 'Play', 'Review', 'Tools'].every((p) => nav.includes(p)), nav.join(','));
  check('Sims is the current section', $('.nav a[aria-current="page"]')?.textContent === 'Sims');
  // The Sims home (the redesign's Home board; since 2026-12-20 the Library's layout A): Library and New sim (the four
  // ways to start), Continue, Favourites, Tournaments.
  const starts = () => $$('section[aria-label="New sim"] .lb-chipbtn');
  check('home start cards', ['Tournament spot', 'Postflop spot', 'Cash game', 'Open a file'].every((x) => starts().some((e) => e.textContent === x)), starts().map((e) => e.textContent).join(','));
  check('home Library entry', !!$('section[aria-label="Library"] a[href="#/library"]') && !!$('section[aria-label="Library"] input[type="search"]'));
  check('home Continue, Favourites and Tournaments', !!$('section[aria-label="Continue"]') && !!$('section[aria-label="Favourites"]') && !!$('section[aria-label="Tournaments"]'));
  // Tournament spot opens the Preflop page on the Quick MTT form as the tournament setup; the breadcrumb leads back.
  // (jsdom: a.click() on these cards dispatches nothing; a real click event does.)
  const press = (el) => el?.dispatchEvent(new t.w.MouseEvent('click', { bubbles: true, cancelable: true }));
  press(starts().find((a) => a.textContent === 'Tournament spot'));
  await t.until(() => location.hash === '#/preflop', 3000);
  await go('#/preflop'); // jsdom: the hashchange event
  await sleep(800);
  check('Tournament spot: the tournament setup', localStorage.getItem('theta.preflop.kind') === '"quick"' && /Sims/.test(text('.bar-crumb')) && /Tournament setup/.test(text('.bar-crumb')) && !!$('.ts-page') && !$('.ts-host').hidden, `${localStorage.getItem('theta.preflop.kind')} ${text('.bar-crumb')}`);
  check('Sims stays the section on Preflop', $('.nav a[aria-current="page"]')?.textContent === 'Sims');
  // A solved Quick MTT form is a tournament on the home; a click opens its form, the cross drops it from the list.
  const { noteTournament } = await import(new URL('app/js/simsstore.js', `file://${t.WEB}`).href);
  noteTournament({ name: 'Smoke Main Event', entries: 1200, left: 9, payouts: [100, 60, 40] });
  noteTournament({ name: 'Smoke Main Event', entries: 1200, left: 27, payouts: [100, 60, 40] });
  await go('#/');
  await sleep(600);
  const tour = $$('section[aria-label="Tournaments"] .sh-row');
  check('tournament row', tour.length === 1 && /Smoke Main Event/.test(text(tour[0])) && /Entries\s*1,200/.test(text(tour[0])) && /Paid\s*3/.test(text(tour[0])) && /Saved stages\s*2/.test(text(tour[0])), tour.map((x) => text(x)).join(' | '));
  press(tour[0]);
  await t.until(() => location.hash === '#/preflop', 3000);
  await go('#/preflop');
  check('a tournament opens its form', JSON.parse(localStorage.getItem('theta.preflop.qForm') || '{}').name === 'Smoke Main Event', localStorage.getItem('theta.preflop.qForm')?.slice(0, 60));
  await go('#/');
  await sleep(500);
  press($('section[aria-label="Tournaments"] .sh-row-x'));
  await sleep(100);
  check('a tournament dropped from the list', !$$('section[aria-label="Tournaments"] .sh-row').length);
  // Review and Tools: their pages as tabs beside the sections.
  await go('#/models');
  await sleep(600);
  check('Tools section tabs', ['Tools', 'Range editor', 'Models', 'Files'].every((x) => text('.bar-crumb').includes(x)) && $('.nav a[aria-current="page"]')?.textContent === 'Tools', text('.bar-crumb'));
  await go('#/import');
  await sleep(600);
  check('Review section tabs', /My hands/.test(text('.bar-crumb')) && /Import/.test(text('.bar-crumb')) && $('.nav a[aria-current="page"]')?.textContent === 'Review', text('.bar-crumb'));
  await go('#/');
  await sleep(400);
  key('?', {}, document.body);
  await sleep(200);
  check('shortcuts dialog', /Keyboard shortcuts/.test(text(dialog()?.querySelector('h2, header') || dialog())), text(dialog()).slice(0, 60));
  check('no theme key in the shortcuts', !/Theme/.test(text(dialog())));
  closeDialogs();
  // One light theme (2026-12-16): no dark style anywhere, no switch, T does nothing.
  const css = await fetch('/app/app.css').then((r) => r.text());
  const dark = css.match(/.{0,40}(prefers-color-scheme|data-theme).{0,40}/);
  check('no dark style in app.css', !dark, dark?.[0]);
  check('app.css: color-scheme only light', /color-scheme:\s*only light/.test(css));
  const html = await fetch('/app/index.html').then((r) => r.text());
  check('index.html: only light, no theme script', /name="color-scheme" content="only light"/.test(html) && !/theme\.js/.test(html), html.match(/<meta name="color-scheme"[^>]*>/)?.[0]);
  check('theme.js is gone', (await fetch('/app/js/theme.js')).status === 404);
  check('no theme switch in the top bar', !$('.bar [aria-label="Theme"]') && !$$('.bar button').some((b) => /^Theme/.test(b.title || '')));
  check('a stored theme is forgotten', localStorage.getItem('pie.pref.theme') === null && document.documentElement.dataset.theme === undefined, localStorage.getItem('pie.pref.theme'));
  key('t', {}, document.body);
  await sleep(100);
  check('T sets no theme', document.documentElement.dataset.theme === undefined && localStorage.getItem('pie.pref.theme') === null, document.documentElement.dataset.theme);
  for (const a of $$('.nav a')) {
    await go(a.getAttribute('href'));
    await sleep(600);
    check(`route ${a.getAttribute('href')}`, !/did not load/.test(text('main')), text('main').slice(0, 80));
  }
}
