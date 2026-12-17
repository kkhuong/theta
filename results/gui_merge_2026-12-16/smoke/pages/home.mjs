// Start page, the top bar, the shortcuts dialog, one light theme (no dark style, no switch, a stored theme
// forgotten) and every page's route.
export function before() {
  // A theme an older version stored: the app ignores it and forgets it.
  localStorage.setItem('pie.pref.theme', '"dark"');
}
export default async function (t) {
  const { $, $$, text, go, check, click, dialog, closeDialogs, key, sleep } = t;
  check('home heading', text('.home h1') || text('main h1'), text('main').slice(0, 80));
  const nav = $$('.nav a').map((a) => a.textContent);
  check('nav has the pages', ['Preflop', 'Postflop', 'Ranges', 'Play'].every((p) => nav.includes(p)), nav.join(','));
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
