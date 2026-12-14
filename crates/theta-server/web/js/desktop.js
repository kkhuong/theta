// What the desktop shell (crates/theta-desktop) needs from the page. A webview is not a browser:
// it shows no download bar, and it closes its window without the question a browser asks
// before a page with unsaved work is left. The shell has no access to the page but to run a
// line of script in it, and the page none to the shell but to navigate, so:
//
//   - after a download the shell dispatches `theta-desktop-download` on the window
//     (detail: { name, path, success }), and the page says where the file went;
//   - when the user closes the window the shell calls `window.pieDesktop.requestClose()`,
//     and the page answers by navigating to `theta-desktop://close`, which the shell takes as
//     "close now" (the navigation itself never happens).
//
// In a browser nothing calls these, and they do nothing.

import { prefs } from './state.js';
import { unsavedWork } from './views/help.js';
import { confirmDialog } from './widgets/modal.js';
import { toast } from './widgets/toast.js';

export function installDesktop() {
  window.addEventListener('theta-desktop-download', (event) => {
    const { name, path, success } = event.detail || {};
    if (success) toast(path ? `Saved ${path}` : `Saved ${name || 'the file'} to the Downloads folder`, 'info', 8000);
    else toast(`${name || 'The file'} could not be saved to the Downloads folder.`, 'error');
  });

  let asking = false;
  const close = () => { window.location.href = 'theta-desktop://close'; };
  window.pieDesktop = {
    /** The window is being closed: asks if work would be lost, then tells the shell to go on. */
    async requestClose() {
      if (asking) return;
      if (prefs.get('confirmLeave') === false || !unsavedWork()) {
        close();
        return;
      }
      asking = true;
      try {
        const leave = await confirmDialog('A calculation is running or a hand has results that are not saved. Close the program and lose them?', { okLabel: 'Close the program' });
        if (leave) close();
      } finally {
        asking = false;
      }
    },
  };
}
