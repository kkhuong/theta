// Entry point: builds the frame, registers the views and commands of every
// module, and restores the last session. See README.md in this directory for
// the structure and for how to add a view, a dialog or a command.

import { getOperations } from './api.js';
import { installKeys, registerCommand, setContextProvider } from './commands.js';
import { registerDetail } from './detail.js';
import { installDesktop } from './desktop.js';
import { registerLive } from './live.js';
import { registerVisible } from './visible.js';
import { showError } from './dom.js';
import { registerFileCommands, restoreSession } from './files.js';
import { buildShell } from './shell.js';
import { installMemoryMonitor } from './memory.js';
import { hands } from './state.js';
import { installUpdates } from './update.js';
import { registerHandEditor } from './views/hand-editor.js';
import { registerHandBranch } from './views/hand-branch.js';
import { registerHandExports } from './views/hand-exports.js';
import { registerHandPostflop } from './views/hand-postflop.js';
import { registerNodeDetails } from './views/node-details.js';
import { registerViewer } from './views/viewer.js';
import { registerHome } from './views/home.js';
import { registerNodeCommands } from './views/node-commands.js';
import { registerRangeEditor } from './views/range-editor.js';
import { registerHelp } from './views/help.js';
import { registerImport } from './views/import.js';
import { registerPreferences } from './views/preferences.js';
import { registerRunCommands } from './views/run-dialog.js';
import { registerTools } from './views/tools.js';
import { registerTrackerImport } from './views/tracker-import.js';
import { registerWizard } from './views/wizard.js';
import { activateTab, activeTab, openTab, savedTabs, setHost } from './workspace.js';

const shell = buildShell(document.body);
setHost(shell.views);
setContextProvider(() => {
  const tab = activeTab();
  return { tab, hand: tab?.params?.handId ? hands.get(tab.params.handId) || null : null };
});

getOperations().then(async (operations) => {
  for (const register of [registerHome, registerWizard, registerHandEditor, registerTools, registerFileCommands, registerRunCommands,
    registerDetail, registerLive, registerVisible, registerNodeCommands, registerRangeEditor,
    registerNodeDetails, registerHandExports, registerHandPostflop, registerHandBranch, registerViewer,
    registerImport, registerTrackerImport, registerPreferences, registerHelp, installMemoryMonitor, installDesktop, installUpdates]) {
    try {
      register(operations);
    } catch (e) {
      console.error(e);
      showError(shell.fatal, `Part of the page failed to start: ${e.message}`);
    }
  }
  registerCommand({ id: 'help.home', title: 'Home Page', menu: 'Help', group: 1, order: 10, run: () => activateTab('home') });
  installKeys();

  const saved = savedTabs();
  openTab({ kind: 'home', id: 'home', closable: false, activate: false });
  await restoreSession();
  for (const tab of saved.open) {
    if (tab.id === 'home') continue;
    if (tab.kind === 'hand' && !hands.has(tab.params?.handId)) continue;
    try {
      openTab({ ...tab, activate: false });
    } catch (e) {
      console.error(e);
    }
  }
  // Links of the earlier one-page GUI: #ranges, #icm, #api.
  const legacy = { '#ranges': 'ranges', '#icm': 'icm', '#api': 'console' }[location.hash];
  if (legacy) openTab({ kind: 'tool', id: `tool:${legacy}`, params: { tool: legacy } });
  else activateTab(saved.active || 'home');
  if (!activeTab()) activateTab('home');
}, (e) => showError(shell.fatal, e.message));
