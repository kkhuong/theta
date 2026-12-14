# The web GUI

The default interface is the theta app in `../app/` (since 2026-12-14; design in `docs/GUI.md`): `app/js/main.js`
is its entry, `app/app.css` its design system (tokens for both themes, the fixed action colours in
`app/js/actions.js`), `app/js/rangeviewer.js` the grid component and `app/js/editor.js` the range editor; its
preflop page reuses Studio's `spot.js`, `cash.js`, `solve.js` and `results.js`. `ui-choice.js` sends `/` there
unless the browser chose Classic, Studio or Lab (`pie.ui`).

This directory is the classic interface. pie-rs Studio, the second one, lives in `../studio/`
(`studio/js/app.js` is its entry; it imports `api.js`, `dom.js` and `hand.js` from here and has
its own pages, grid and styles in `studio/studio.css`). `ui-choice.js`, loaded by `index.html`
before anything else, sends a browser that has not chosen the classic interface to Studio.
`api.js` resolves its requests against the server's root, so both pages can share it.

Plain ES modules, no build step, no framework, no dependency from outside this
directory. `index.html` loads `js/main.js`; everything on the page is built with
`h()` from `dom.js` (never `innerHTML`). The page makes no request to any host but
the server it came from, and never calls `window.alert`, `confirm` or `prompt`:
dialogs are `widgets/modal.js`.

Every file must be listed in `ASSETS` in `../../src/http.rs` (a test fails
otherwise). While working on the GUI, start the server with
`THETA_WEB_DIR=crates/theta-server/web theta-server http`: files are then read from
disk on every request and a reload shows an edit.

## Layout

    main.js            entry: builds the shell, calls every register*() function, restores the session
    api.js             the server: call()/run() an operation, jobs.*, fs.*, path helpers
    state.js           the event bus, preferences, recent files, the open hands, the session
    commands.js        the command registry, the menu layout, the keyboard, the key tables of the modules
    workspace.js       the tabs of the workspace and the views in them
    shell.js           menu bar, toolbar, tab strip, status line (all drawn from the registries); MENU_LAYOUT
    hand.js            the hand model: tree index, table replay, action names, range notation
    jobs.js            background calculations: runJob(), startRun(), cancelRun()
    live.js            the server's live session of an enumerated hand: attach(), withLive(), settle()
    mclive.js          the server's live session of a Monte Carlo hand: mcSession(), mcRun(), mcView(), mcSave(), handPath()
    visible.js         the part of a Monte Carlo hand's tree the page holds: every result carries the decisions on
                       screen (open rows of the tree, the selected line); ensureVisible()/ensureDecisions() read more
    detail.js          EVs, reach, locks and the display unit of every result; applySteps() and
                       queryHand() for operations on the solved hand; the session of an enumerated hand
    rangeview.js       the range modes (what a 13x13 grid shows) and the data they draw from
    files.js           File menu and hand management: open, save, rename, duplicate, close, session
    dom.js             h(), svg(), field(), number formats, store (localStorage), copyText()
    desktop.js         what the desktop shell (crates/theta-desktop) needs from the page: where a download
                       went, the question before the window closes
    update.js          updates of the program: the banner at the bottom of the page, "Update now", the wait for the
                       restarted server, Help > Check for Updates (styles: ../update.css, loaded by the module)
    memory.js          the memory monitor of the status line; confirmMemory() before a hand is loaded;
                       memoryFigures()/memoryNeedLine()/hrcEstimateLine() read a "memory" object: what this
                       program needs (memory.own + memory.tables) leads, HRC's estimate is the labelled reference

    views/home.js            the home page
    views/wizard.js          hand setup: the frame of the pages below
    views/wizard-basic.js      page "Basic Hand Data"
    views/wizard-mtt.js        page "MTT Stacks"
    views/wizard-betting.js    page "Betting Setup"
    views/run-dialog.js      "Run Nash Calculation" dialog and the run / cancel commands
    views/hand-editor.js     one open hand: head, progress, and the dock with the views below
    views/hand-dock.js         the dock: three areas (left, right, bottom), views as tabs that can be moved,
                               hidden and resized; the Window menu; the layout kept per browser
    views/hand-tree.js         the decision tree (starts left)
    views/hand-range.js        the selected decision: strategy table, 13x13 grid, combos (starts right)
    views/hand-panels.js       detail panels: Players, Table, Hand Settings (start at the bottom)
    views/hm-common.js       shared by the Hand menu's dialogs: sourceOf(), selectionOf(), registerHandCommand(),
                             outputTarget() / textResult() (download or file on the server), boardField(), runHandJob()
    views/node-details.js    "Node Details": Line EV Sampling and Bunching (sampled as jobs, with charts)
    views/hand-exports.js    Bubble Factors, Export Range, Export Strategies (JSON), Pio export, Self-Play Histories
    views/hand-postflop.js   Create Postflop Calculation (a wizard tab), Change Postflop Abstraction, Add Postflop Strategy Data
    views/hand-branch.js     Solve Selected Branch, Add or Replace Action
    views/viewer.js          viewer mode: per-combo strategies of a viewer save, "Viewer Mode..." (what is available)
    views/hand-graph.js        detail panel Quick Graph; the node plots (a workspace tab each)
    views/hand-history.js      detail panel Hand History
    views/node-menu.js         the context menu and local keys of an action
    views/node-commands.js     the node commands: locks, paste, prune, plots, export ..
    views/range-editor.js    the range editor dialog and the saved-ranges library
    views/wizard-settings.js   HRC's *.preflop.js / *.postflop.js files, the grid of a script's settings,
                               the equity model job of "Next"
    views/tools.js           the Tools menu; views/tool-*.js are the tools
    views/tool-ranges.js       Range Equity: two or three ranges; pickSavedRange(), saveRangeAs()
    views/tool-bubble.js       Bubble Factors without a hand
    views/library-manager.js   Structure Manager and Saved Ranges: libraryTool('structures' | 'ranges')
    views/import.js          hand import and Quick Analyze: importFiles(), openImport(), the 'import' view
    views/tracker-import.js  "Import from Database": the filter, HRC's SQL, the import of its rows
    views/preferences.js     the Preferences dialog and what other modules read from it
    views/help.js            Help menu, Keyboard Shortcuts, About, the question before leaving the page

    widgets/modal.js         openModal(), confirmDialog(), messageDialog(), promptDialog()
    widgets/filepicker.js    pickFile({mode: 'open' | 'save' | 'dir'}), downloadFile()
    widgets/tree.js          createTree(): a tree with columns (ARIA treegrid)
    widgets/grid.js          createGrid(): the 13x13 hand grid; CLASS_NAMES, CLASS_INDEX
    widgets/gridcanvas.js    drawGrid() / gridPng(): the same grid on a canvas; saveBlob() for downloads
    widgets/chart.js         createChart(): an SVG line chart with zoom, crosshair, markers, PNG
    widgets/tabs.js          createTabs(): a tab strip inside a view
    widgets/menu.js          popupMenu(), createMenuBar()
    widgets/cards.js         parseCards(), cardEl(), boardEl(), pickBoard()
    widgets/schema-form.js   a form from the JSON schema of an operation: buildProperties(), buildField()
    widgets/toast.js         toast(message, 'info' | 'error')
    widgets/rangewarn.js     createRangeWarnings(): what the range parser ignored (`range_warnings` of a result), under a range input

A table is a plain `<table class="data">` built with `h()`; `.numeric` right-aligns
a column. The classes used across views (`panel`, `field`, `field-row`, `tool-row`,
`hint`, `note`, `error`, `small`, `primary`, `link`, `swatch`, `bar`, `mono`) and
the colour tokens (`--act-fold`, `--act-check`, `--act-call`, `--act-allin`, `--act-bet1..8`
with `--on-act-*`, `--series-1..8`) are in `../style.css`. Both themes come from the tokens: use them,
never a literal colour. `../tools.css` holds the styles of the import, the tools, the
preferences and the help dialogs. `../layout.css` holds the dock, the rules for narrow windows
and what the themes need beyond the tokens.

Narrow windows: the page must not scroll sideways. Below 1100 px every `.panel`, dialog body
and dock view scrolls inside itself, so a wide table needs nothing; a grid of columns needs a
rule that folds it (see the media queries of `style.css` and `layout.css`: 1100, 900, 820, 640
and 480 px). Do not use a CSS container (`container-type`) around a view: it would become the
frame of the `position: fixed` tooltips inside it.

Contrast: text on a fill takes the ink that contrasts more. For an action colour that is
`--on-act-*` (set per theme, at least 4.5 : 1), for a colour mixed at run time `inkOn(css)`.
A colour of the EV scale or of a series used as text (`.pos`, `.neg`) is darkened for the
light theme in `layout.css`; do not write `color: var(--pos)` yourself. A disabled field is
styled there too.

Preferences > Colors overrides tokens on the root element (`applyColors()` in
`views/preferences.js`): `--act-fold`, `--act-check` (follows `--act-call` unless set),
`--act-call`, `--act-allin`, `--act-bet1..8` and their `--on-act-*`, `--act-inactive` (the part
of a hand's cell that no action fills), `--pos` / `--mid` / `--neg` (EV High / Middle / Low),
`--range-high` / `--range-low`, `--on-fill` and `--cell-text` (range font colours). Which token
an action takes is decided in one place, `actionSeries()` of `hand.js` ('fold', 'check', 'call',
'allin', 'bet1'..'bet8'); a view draws it as `var(--act-<series>)` or the class `act-<series>`.
A fill mixed from tokens the user can change takes its text colour from `inkOn(css)` of
`widgets/gridcanvas.js`, not from a fixed token. What is drawn on a canvas is redrawn through
`onThemeChange()` of `detail.js`, which also fires after the colours changed.

## Rules of the house

- **Views never call each other.** They change state through `state.js`
  (`updateHand`, `selectNode`, `prefs.set`, ..) and listen on the bus.
- **Everything a user can start is a command.** Menus, the toolbar and keys are
  drawn from the command registry; nothing is wired into `shell.js`.
- **The server does the work.** A value that the API can compute (a notation, a
  preview, an estimate) is asked for, not reimplemented. `hand.js` only derives
  what is needed on every repaint (the tree index, the table after a line).
- **Errors**: a command that throws raises a toast by itself. Inside a dialog use
  `modal.showError()`, inside the wizard `ctx.showError()`.
- **Keyboard**: every control is reachable with Tab; composite widgets (tree,
  grid, tab strips, menus) take one tab stop and move with the arrow keys.

## Events (`state.js`)

`bus.on(name, fn)` returns a function that unsubscribes; call it in the view's
`dispose()`.

| event | argument | when |
|---|---|---|
| `tabs` | | the set of tabs or the active tab changed |
| `hand` | hand | anything about a hand changed: result, name, file, dirty, run started or ended |
| `select` | hand | the selected decision, action or board changed |
| `run` | hand | a progress report of a running calculation |
| `status` | text | a message for the status line |
| `selection` | text | the selected range and remarks on the selected node of the hand on screen (status line) |
| `error` | text | a failure nobody else shows (becomes a toast) |
| `prefs` | key | a preference changed |
| `recent` | | the recent files changed |
| `commands` | | a command was registered |

## A hand

`state.hands` maps ids to hands; the head of `hand.js` lists the fields. The
important ones:

- `hand.args` are the arguments of the `nash` operation that describe the hand.
- `hand.result` is the last result of `nash` / `load`; `hand.version` counts them. Of a
  Monte Carlo hand it holds **only the decisions on screen** (`visible.js`; such a result
  has `selection` { root, decisions, missing }): `mcRun`/`mcView` add `nodes` for the open
  rows of the tree and the selected line, or for a call with `export`, `plots` or
  `check_branch` none but the first decision. A view that needs a decision nobody shows
  reads it with `ensureDecisions(hand, [paths], depth)`; never look through
  `hand.result.nodes` for the whole tree (the count is `selection.decisions`, the streets
  are in `memory.streets`). Enumerated and viewer hands have whole results.
- `hand.work` is the server-side working `.hrcz` of a Monte Carlo hand. The server
  keeps the hand itself in memory as a live session (`mclive.js`, `hand.live`) and
  writes the working file now and then, so the file may be behind: **an operation
  that reads the solved hand takes `{ path: await handPath(hand) }`** (`"live:<id>"`,
  or `hand.file.path` for a viewer hand, which has no session); one that must work on
  the file writes it first (`await mcSave(hand)`) and reads it back after
  (`reloadHand()` of `hm-common.js`). The user's own file, `hand.file`, changes only on Save.
- `hand.selection = { path, action }` and `hand.board`.
- `handTree(hand)` (cached per version) gives `byPath`, `entryOf(path, index)`,
  `stateOf(path)`, `parentOf(path)`, `first`, `roots`.

Change a hand with `updateHand(hand, patch)` (a new `result` bumps the version and
everybody redraws) and the selection with `selectNode(hand, path, action)`.

An operation that changes a solved Monte Carlo hand is a run on its session with the
arguments of `load` (which gives what `load { path: hand.work, .., save: hand.work }` gave):

    const { result } = await mcRun(hand, { /* the change */, ...viewArgs() });
    updateHand(hand, { result, dirty: true });

`mcRun(hand, args, { onProgress, control, look })` shows the progress, stops on
`control.cancel()` and reads the hand every `look.seconds` while it runs;
`runHandLive(hand, args, status)` of `hm-common.js` does that in the hand's banner.
`mcView(hand, view)` shows the hand as `load` does (detail, display, runout, export).

What HRC does to a hand after its first run is a step of `steps` (lock, unlock,
set_strategy, best_response, frequency_lock, reset, prune, iterate ..). Use
`applySteps(hand, [{ lock: { node: nodeRef(decision), action, range } }])` from
`detail.js`: for a Monte Carlo hand it is a run as above. An enumerated hand has
no file: the server keeps its solver in memory as a live session (`/api/live`,
`live.js`, `hand.live = { id, revision }`) and the step is done to that, one request.
What was done is recorded as the hand's session (`hand.session`: the first run and
every step since), which is kept with the page (`saveSession()`) and is the form that
lasts: when the server no longer has the live session (restart, expiry, too many
hands), `attach()` of `live.js` builds it again from the recorded one, once, and
after a reload `replaySession()` of `jobs.js` reads the hand from the live session or
calculates it again. So whatever changes an enumerated hand must go through
`applySteps()` or record its step in `hand.session` itself and call `remember(hand,
id, revision)` (see `runEnumerated()` in `jobs.js`); `onLive(hand, (id) => ..)` of
`detail.js` runs a request on the hand's live session. `queryHand(hand, { plots: [..] })`
asks about the hand as it is (plots, exports) without changing it.

Every result a hand shows should be asked for with `...viewArgs()` (`detail`, and
`display` for HRC's display unit) and marked with `tagged(result)`; one that came
without is read again by `detail.js`, so after `hasDetail(hand)` the nodes carry
`reach`, `frequency_lock` and per action `ev`, `ev_vs_best`, `locked`, and the
result `unit` and `stack_info`. `unitOf(hand)` is the unit, `formatEv()` prints in it.

## How to add ...

### a menu command

    import { registerCommand } from '../commands.js';

    registerCommand({
      id: 'hand.lockNode', title: 'Lock Node', menu: 'Hand', group: 6, order: 10,
      keys: 'Ctrl+L',                               // optional; 'Ctrl+H R' is a chord
      description: 'shown as tooltip',
      enabled: (ctx) => !!ctx.hand && !ctx.hand.run, // ctx = { tab, hand }
      run: async (ctx) => { ... },
    });

`menu` is `'File'`, `'Hand'`, `'Tools'`, `'Help'`, or `'node'` for the context menu
of an action in the decision tree and the range grid (the command then gets
`ctx.node = { hand, entry, decision, action }`; started by its key it has none: use
`ctx.node || selectedNode(ctx.hand)` of `views/node-menu.js`). A node command with
`bar: true` is also a button above the range grid, and `localKeys: 'Ctrl+C'` are keys
that work only while the focus is in the tree or the grid (copy and paste must stay
with the text fields elsewhere). Without `menu` the command has only its key.

**Where it stands in its menu is decided in `MENU_LAYOUT` of `shell.js`**: one list of command
ids per group, a line between groups, for File, Hand, Tools, Help and `node`. Add your id to
the group it belongs to. A command the layout does not name comes after those groups, by its
own `group` and `order`. To put it on the toolbar add its id to `TOOLBAR` there. A new
top-level menu is one more name in `MENUS` (File, Hand, Tools, Window, Help; in a window
below 640 px the bar is one button that lists them). Call the `register...()` function that holds your
commands from the list in `main.js`.

`scope: 'import'` makes a command belong to the tabs of that kind: on such a tab its menu
shows the scoped commands instead of the others (the Hand menu of an import result is Open
Hand, Show History, Quick Analyze), and its toolbar button shows only there.

`enabled` must say when the command does not apply (no hand, a hand that is calculating, a
viewed hand): a disabled entry is how the menu tells the user. A command with `items` (a list
made on the spot) is one disabled entry while it is not enabled.

Browsers keep Ctrl+W, Ctrl+N, Ctrl+T and Ctrl+L to themselves (Chrome also Ctrl+Shift+A);
pick other keys. Two commands with the same key are reported in the console at start and in
Help > Keyboard Shortcuts. On a Mac, Option with a letter is left to the text field that has
the focus, and the keys of `node` commands never fire inside a text field.

### keys that are not a command

A module that handles keys itself (inside a tree, a grid, a dialog) lists them where it
handles them, and Help > Keyboard Shortcuts shows the list:

    import { registerKeys } from '../commands.js';
    registerKeys('Range editor', [['Ctrl+E', 'Filter by Edge'], ['Ctrl+Z', 'Reset']], 40);   // 40: position in the dialog

The dialog is generated: the commands with `keys` by menu, the `node` commands with `keys` or
`localKeys`, these tables, and HRC's bindings with the command each is here (`HRC_KEYS` in
`views/help.js`, the only list written by hand).

### a command of the Hand menu that works on the solved hand

`registerHandCommand(command, { group, order })` from `views/hm-common.js` registers it in the
Hand menu and, with the second argument, also in the context menu of the tree (the row is
selected first). `sourceOf(hand)` is the file to pass as `path` (also for a viewed hand),
`isComplete(hand)` / `isSolved(hand)` say whether it is a complete save or any Monte Carlo
hand with a file, `selectionOf(hand)` gives `{ tree, decision, action, entry }`, and
`nodeArg(path)` the node as operations take it. A file the server writes is offered with
`outputTarget()` (download, or a file dialog on the server), a text with `textResult()`.
`handmenu.css` holds the styles of these dialogs; `ensureStyles()` loads it.

### a dialog

    import { openModal } from '../widgets/modal.js';

    const value = await openModal({
      title: 'Lock strategy', width: 520,
      body: h('div', null, field('Frequency', input)),
      buttons: [
        { label: 'Cancel', value: null },
        { label: 'Lock', primary: true, onClick: (modal) => {
            if (bad) { modal.showError('why'); return false; }   // stays open
            return theValue;                                     // closes with it
        } },
      ],
    }).result;                                                   // undefined after Esc

Enter in an input presses the primary button, Esc closes, the focus is kept inside
and returns to where it was. `confirmDialog(text, { okLabel })` resolves to a
boolean, `promptDialog({ title, label, value, validate })` to the text or null.
For a file use `pickFile()` (`multiple: true` resolves to several paths), for cards
`pickBoard()`, for a tournament structure `pickStructure()` of `views/wizard-basic.js`, for a
saved range `pickSavedRange()` of `views/tool-ranges.js`. A field of a dialog that handles
Enter itself carries `data-own-enter`, or Enter presses the dialog's main button.

### a detail panel of the hand editor (a view of the dock, at the bottom until the user moves it)

    import { registerHandPanel } from './hand-editor.js';

    registerHandPanel({
      id: 'graph', title: 'Quick Graph', order: 40,
      create: (ctx) => {                       // once per open hand, when first shown
        const el = h('div');
        return { el, update(reason) { ... } }; // 'result' | 'select' | 'hand'
      },
    });

`ctx = { hand, tree(), selected() }`; `selected()` returns `{ decision, entry, path,
action }`. `update` runs only while the panel is visible and again when it is shown
after something changed. The panel is a view of the dock (`hand-dock.js`) and appears under
Window > Show View by itself; it may end up in a narrow area or a wide one, so lay it out for both. Register before the first hand opens: call
`registerHandPanel` from a `register...()` function of your module and add that
function to the list in `main.js`.

### a view mode of the range grid

    import { registerRangeMode, seriesColor } from './hand-range.js';

    registerRangeMode({
      id: 'mine', title: 'My mode', short: 'Mine', order: 70, needs: 'evs',   // needs: optional
      cell: (view, classIndex) => ({ fraction, color, on, value, describe }) || null,
      legend: (view) => 'what the cells mean',
    });

`view = { hand, decision, action, actions: [{ word, series, frequency, classes, ev,
evBest, locked }], reach, unit, combos }`; `classes`, `ev` and `reach` are per hand
class in the order of `CLASS_NAMES`. A cell may also return `segments` or `pie`
(`[{ fraction, color }]`) and `dim` (a hand removed earlier); `widgets/grid.js` and
`widgets/gridcanvas.js` draw the same specs, so a mode also works in the strategy
column of the tree, the info popup and the PNG export. The built-in modes are in
`rangeview.js`.

### a chart

    import { createChart } from '../widgets/chart.js';
    const chart = createChart({ label: 'Quick Graph', height: 300 });
    chart.setData({ xLabel, yLabel, zeroLine: true, series: [{ id, name, color: 'var(--series-1)', points: [[x, y], ..] }] });

Zoom, crosshair, markers, the series checkboxes and "Save as PNG" come with it. Call
`chart.redraw()` from `onThemeChange()` (`detail.js`): its colours are resolved when
it is drawn, as are those of a canvas grid.

### a view (a new kind of workspace tab)

    import { openTab, registerView } from '../workspace.js';

    registerView('editor', {
      title: (params) => 'text on the tab',
      create: (tab) => ({ el, onShow() {}, onParams(params) {}, canClose: async () => true, dispose() {} }),
      canClose: async (tab) => true, dispose(tab) {},   // optional: for a tab that is closed before it was ever shown
    });
    openTab({ kind: 'editor', id: 'editor:h3', params: { handId: 'h3' } });

Opening a tab whose id exists activates it. `params` must be JSON: tabs are
restored after a reload (pass `persist: false` for a tab that should not be). A view
is created when its tab is first shown, so a restored tab that the user closes without
looking at it has none: what must happen then (a hand's working file removed, its place in
the session given up) belongs in the kind's own `canClose(tab)` / `dispose(tab)`. A tab
with `params.handId` makes that hand the `ctx.hand` of commands while it is active.

### a tool

    import { registerTool } from './tools.js';
    registerTool({ id: 'bunching', title: 'Bunching', order: 30, description: '...', init: (operations, root) => { ... } });

adds the entry to the Tools menu and the home page and opens the tool in a tab of
its own; `init` fills `root` once. A tool that is a plain form over one operation
can build it with `buildProperties(schema)` from `widgets/schema-form.js`.

### a page of the wizard

A page is `{ id, title, el, show(model), leave(model), enter?(model) }` (see the
head of `views/wizard.js`): `leave` writes the inputs into `model.args` and throws
an `Error` naming what is wrong. Add it to the `pages` array in `createWizard`.

### a preference

Give it a default in `PREF_DEFAULTS` of `state.js`, read it with `prefs.get('name')` where it
is used, and add its control to a page of `views/preferences.js` (a page is a function that
builds the controls and pushes one function onto `save`, which checks and stores them when the
dialog is closed with OK). What exists: `threads`, `refreshSeconds`, `singleSamplingJob`,
`memoryMonitor`, `confirmLeave`, `theme`, `infoPopup` (the info popup of the decision tree; the
checkbox in the tree's head is the same setting), `equityDisplay` (HRC's Equity Display:
`equityDisplay()` of `detail.js`; `displayUnit()` there is what the hand views ask for, which is
this preference unless "Base unit" was chosen in a hand, kept under `display`),
`fgsRules`, `fgsRulesEnabled`, `fgsDepth`, `fgsDepth3way` (`fgsPrefs()`), `defaultHandConfig`,
`lastDir`, `importDir`, `structureLibrary`, `rangesLibrary` (`structuresLibraryPath()`,
`rangesLibraryPath()`), `colors`, `tracker` (`trackerSettings()`), `quickAnalyze`.

### a server endpoint

Calculations are operations of `theta-api` and need nothing here: `run('name', args)`.
Only what is not a calculation (files) has endpoints of its own, in
`../../src/files.rs`, with a wrapper in `api.js` and a test in `../../tests/http.rs`.
