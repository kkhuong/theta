// Runs before the page is drawn (a classic script, not a module): puts the theme chosen
// in either interface on the root element, so the page never flashes the other one.
// The preference is shared with the classic interface ("pie.pref.theme").
(function () {
  try {
    var theme = JSON.parse(localStorage.getItem('pie.pref.theme') || '"system"');
    if (theme === 'light' || theme === 'dark') document.documentElement.dataset.theme = theme;
  } catch (e) {
    /* storage refused: the system's scheme */
  }
})();
