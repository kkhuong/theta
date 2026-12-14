// Runs before the classic interface starts (a classic script, not a module): a browser
// that has not chosen another interface goes to the theta app (app/), the default. The
// choice is kept per browser under "pie.ui" ("studio", "lab" or "classic"); every interface has
// a button that switches and remembers. "?classic" in the address chooses the classic one,
// and a link with a hash (#ranges, #icm, #api) stays here.
(function () {
  var choice = null;
  try {
    if (/[?&]classic\b/.test(location.search)) localStorage.setItem('pie.ui', '"classic"');
    choice = JSON.parse(localStorage.getItem('pie.ui') || 'null');
  } catch (e) {
    /* storage refused: Studio */
  }
  if (choice !== 'classic' && !location.hash) location.replace(choice === 'lab' ? 'lab/' : choice === 'studio' ? 'studio/' : 'app/');
})();
