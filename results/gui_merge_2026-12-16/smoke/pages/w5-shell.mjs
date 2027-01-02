// W5 shell: the ⋯ menu (settings, help, shortcuts, check for updates, about), the Settings dialog
// (every section, FGS rules described by the server, save, ⌘,), the Help page and its topics, the
// update line, the leave guards (beforeunload, pieDesktop.requestClose), the desktop download
// toast, no "Other views" any more, the start page (tools, version, theta folder).
// jsdom: the harness does not expose Element (menu.js tests instanceof Element).
export function before(t) {
  globalThis.Element = t.w.Element;
  localStorage.setItem('theta.tracker.offered', 'true'); // (Hidden until it has read a real database: tracker.js.)
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, key, sleep, w, input } = t;
  check('no Other views button', !t.button('Other views'));
  const more = $('.sh-more');
  check('⋯ menu button', more);
  more?.click();
  await sleep(150);
  const items = $$('.mn .mn-item').map((b) => b.textContent);
  check('menu items', ['Settings', 'Help', 'Keyboard shortcuts', 'Check for updates', 'About theta'].every((x) => items.some((i) => i.startsWith(x))), items.join('|'));

  // Settings
  click(/^Settings/, $('.mn'));
  check('settings dialog', await until(() => /Settings/.test(text(dialog()?.querySelector('h2'))), 5000));
  const d = dialog();
  check('settings sections', ['general', 'fgs', 'files', 'tracker'].every((s) => d?.querySelector(`[data-section="${s}"]`)));
  check('fgs rules described', await until(() => /Auto depth by players: 2: 3/.test(text(d)), 15000), text(d.querySelector('[data-section="fgs"] [role="status"]')));
  check('fgs rules rows (HRC defaults)', d.querySelectorAll('.sh-rules tbody tr').length === 2, d.querySelectorAll('.sh-rules tbody tr').length);
  click('Add rule', d);
  await sleep(100);
  check('rule added', d.querySelectorAll('.sh-rules tbody tr').length === 3);
  click('Restore HRC', d);
  check('restore defaults', await until(() => d.querySelectorAll('.sh-rules tbody tr').length === 2, 5000));
  // (The default depth is not 1 or 0 where it is not read: nothing is described.)
  const asked = () => t.requests.filter((r) => /fgs_depth/.test(r)).length;
  const depth = d.querySelector('input[aria-label="Default depth"]');
  const [deep, before] = [depth.value, asked()];
  input(depth, '1,5');
  click(d.querySelector('[data-section="fgs"] input[type="checkbox"]'));
  await sleep(200);
  check('no rules are described with a depth that is not read', asked() === before && /Default depth: Use a point/.test(text(d.querySelector('[data-section="fgs"] > [role="status"]'))), text(d.querySelector('[data-section="fgs"] > [role="status"]')));
  input(depth, deep);
  // A cell of a rule that is refused stays so when a row is added before, moved or taken away.
  const cell = () => [...d.querySelectorAll('.sh-rules .num-in')].find((x) => x.dataset.unread !== undefined);
  input(d.querySelector('.sh-rules .num-in'), '1,5');
  const row = () => [...d.querySelectorAll('.sh-rules tbody tr')].findIndex((x) => x.contains(cell()));
  click('Add rule', d);
  check('a refused cell stays when a rule is added', row() === 0);
  click('↓', d.querySelector('.sh-rules tbody tr'));
  check('and goes along when its rule is moved', row() === 1, row());
  click('Remove', d.querySelectorAll('.sh-rules tbody tr')[1]);
  check('and goes with its rule', row() === -1, row());
  click('Restore HRC', d);
  await until(() => d.querySelectorAll('.sh-rules .num-in')[1].value === '4', 5000);
  input(depth, deep);
  click(d.querySelector('[data-section="fgs"] input[type="checkbox"]'));
  const threads = d.querySelector('input[aria-label="Threads"]');
  input(threads, 3);
  const port = d.querySelector('input[aria-label="PostgreSQL port"]');
  input(port, '5433');
  check('tracker command', /theta-tracker databases/.test(text(d.querySelector('[data-section="tracker"] pre'))));
  click(/^Save$/, d.querySelector('footer'));
  await until(() => localStorage.getItem('theta.settings.tracker'), 8000);
  check('settings saved', JSON.parse(localStorage.getItem('theta.settings.threads')) === 3 && JSON.parse(localStorage.getItem('theta.settings.tracker'))?.port === 5433, localStorage.getItem('theta.settings.tracker'));
  check('fgs rules saved as text', /^2,4,3;5,7,2;2,10,1$/.test(JSON.parse(localStorage.getItem('theta.settings.fgsRules') || '""')), localStorage.getItem('theta.settings.fgsRules'));
  // A bad value keeps the dialog open with the reason.
  key(',', { ctrlKey: true }, document.body);
  check('⌘, opens settings', await until(() => /Settings/.test(text(dialog()?.querySelector('h2'))), 5000));
  input(dialog().querySelector('input[aria-label="Threads"]'), -2);
  click(/^Save$/, dialog().querySelector('footer'));
  check('validation error shown', await until(() => /Threads/.test(text(dialog()?.querySelector('.dlg-err:not([hidden])'))), 5000), text(dialog()?.querySelector('.dlg-err')));
  closeDialogs();
  await sleep(200);

  // About
  more.click(); await sleep(100);
  click('About theta', $('.mn'));
  check('about dialog', await until(() => /release/.test(text(dialog())) && /Operations/.test(text(dialog())), 8000), text(dialog()).slice(0, 120));
  check('about memory and live', /used by theta-website/.test(text(dialog())) && /Live solves/.test(text(dialog())));
  closeDialogs();

  // Check for updates
  more.click(); await sleep(100);
  click(/^Check for updates/, $('.mn'));
  check('check for updates dialog', await until(() => /Check for updates/.test(text(dialog()?.querySelector('h2'))) && /(theta is up to date|No update information|not been checked|did not work|available)/.test(text(dialog())), 15000), text(dialog()).slice(0, 120));
  closeDialogs();
  check('update line hidden when nothing to say', $('.up-line')?.hidden !== false || /Update|Updated|files are/.test(text('.up-line')), text('.up-line'));

  // Help page
  more.click(); await sleep(100);
  click(/^Help/, $('.mn'));
  check('help page', await until(() => /Help/.test(text('main h1')), 5000));
  check('help topics', ['chipev', 'icm', 'fgs', 'satellite', 'bubble', 'pko', 'mystery', 'engines', 'montecarlo', 'exploit', 'abstraction', 'pio', 'evs', 'rake', 'caps', 'review'].every((id) => $(`#help-${id}`)), $$('.help-topic').length);
  await go('#/help?topic=fgs');
  check('help topic link', await until(() => $('#help-fgs.on'), 3000));
  check('help shortcuts', /Keyboard shortcuts/.test(text('#help-keys')) && $$('#help-keys kbd').length > 10);

  // Leave guards
  const ev = new w.Event('beforeunload', { cancelable: true });
  w.dispatchEvent(ev);
  check('no leave question when idle', !ev.defaultPrevented);
  check('pieDesktop.requestClose', typeof w.pieDesktop?.requestClose === 'function');
  let navigated = null;
  // A busy page (a progress bar showing) asks first.
  const pb = document.createElement('div'); pb.className = 'pb'; $('main').append(pb);
  const ev2 = new w.Event('beforeunload', { cancelable: true });
  w.dispatchEvent(ev2);
  check('leave question while busy', ev2.defaultPrevented);
  w.pieDesktop.requestClose();
  check('close question while busy', await until(() => /Close theta/.test(text(dialog()?.querySelector('h2'))), 3000));
  click('Keep working', dialog());
  pb.remove();
  void navigated;
  w.dispatchEvent(new w.CustomEvent('theta-desktop-download', { detail: { name: 'x.theta', path: '/Downloads/x.theta', success: true } }));
  check('desktop download toast', await until(() => /Saved \/Downloads\/x.theta/.test(text('.toasts')), 3000));

  // Start page: tools, version, folder
  await go('#/');
  check('start page: the ways to start', $$('section[aria-label="New sim"] .lb-chipbtn').length === 4);
  check('start page version and folder', await until(() => /theta folder/.test(text('.sh-home-about')) && /release/.test(text('.sh-home-about')), 5000), text('.sh-home-about'));
  check('no classic card', !/Classic interface/.test(text('main')));
}
