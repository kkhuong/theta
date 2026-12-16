// Start page, the top bar, the shortcuts dialog, the theme switch and every page's route.
export default async function (t) {
  const { $, $$, text, go, check, click, dialog, closeDialogs, key, sleep } = t;
  check('home heading', text('.home h1') || text('main h1'), text('main').slice(0, 80));
  const nav = $$('.nav a').map((a) => a.textContent);
  check('nav has the pages', ['Preflop', 'Postflop', 'Ranges', 'Play'].every((p) => nav.includes(p)), nav.join(','));
  key('?', {}, document.body);
  await sleep(200);
  check('shortcuts dialog', /Keyboard shortcuts/.test(text(dialog()?.querySelector('h2, header') || dialog())), text(dialog()).slice(0, 60));
  closeDialogs();
  const before = document.documentElement.dataset.theme || 'system';
  key('t', {}, document.body);
  await sleep(100);
  check('theme switches', (document.documentElement.dataset.theme || 'system') !== before, `${before} -> ${document.documentElement.dataset.theme}`);
  for (const a of $$('.nav a')) {
    await go(a.getAttribute('href'));
    await sleep(600);
    check(`route ${a.getAttribute('href')}`, !/did not load/.test(text('main')), text('main').slice(0, 80));
  }
}
