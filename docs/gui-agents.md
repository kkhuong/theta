# Brief for agents extending the web GUI

Repo: a Rust reimplementation of HoldemResources Calculator (HRC) 4.1.0, a poker solver. The
engine and API are done and verified against HRC; the web GUI (crates/theta-server: Rust HTTP
server in `src/`, static front end in `web/`) is being built out so that a user can do in the
browser everything HRC's desktop interface offers. This is new construction, laid out sensibly
for the web, not a pixel copy.

Read first:
- `crates/theta-server/web/js/README.md`: the front end's structure and how to add a command,
  dialog, hand panel, range view mode, view, tool, wizard page, endpoint. Follow it.
- `docs/gui-checklist.md`: 185 rows (A1..T1), each a function of HRC's interface with the
  theta-api operation behind it and the GUI's status. Your task names the rows you own.
- `README.md`: "Server and GUI", "Operations behind the interface", "Hand views and node
  commands", and whatever section covers your operations.
- `target/release/pie --json ops` lists every operation with its JSON schema (build first with
  `cargo build --release`); `pie call <op> '<json>'` or `pie call <op> @file.json` runs one.
- HRC's decompiled UI classes (`re/build`, `re/decompiled`; `re/build/index.tsv` maps names)
  show what a screen contains: columns, options, labels, menu entries.

Rules:
- Plain HTML/CSS/ES modules. No build step, no frameworks, no CDN or other network
  dependencies, no external requests from the GUI.
- Never use `window.alert`, `confirm` or `prompt`; use the in-page modal widget.
- pie-rs is the `pie-rs/` folder of the ~/Code monorepo (`~/Code/CLAUDE.md`). Work in your own
  worktree of it (`git -C ~/Code worktree add ../code-wt-<task>`, then work in
  `../code-wt-<task>/pie-rs`). Proprietary files (`re/build`, `re/decompiled`,
  `re/decompiled-preflopdata`, `re/extracted`, `re/input`, `re/tools/jdk`, `re/tools/*.jar`,
  `crates/theta-core/data/*`) are git-ignored and missing there: symlink them from
  `/Users/kkhuong/Code/pie-rs`, and never `git add` them. Stage `pie-rs/` files by name only.
- Other agents extend the GUI at the same time in other modules. Put your work in new
  modules/files; keep edits to shared files (`main.js`, `commands.js`, `shell.js`, `index.html`,
  `style.css`, `http.rs`, `theta-api`) small, additive and local so they merge. In
  `docs/gui-checklist.md` edit only the status cells of your own rows, and do not touch its
  summary counts.
- If an operation lacks something you need, add it minimally in `theta-api`/`theta-core` and say so
  in the report. Do not touch licence or update code.
- It must work end to end. Build and run the server on a free port with a scratch workspace
  directory (`target/release/theta-server http --help`), exercise every screen you build, stop
  the server afterwards. Use the browser automation tools (`mcp__claude-in-chrome__*`, loaded
  with one ToolSearch call) if you have them: create your own tab, never touch other tabs,
  close yours at the end. Otherwise test with node and curl and say so.
- Keyboard-usable, works at 1280 px wide, light and dark themes.
- `cargo build --release && cargo test --release` must pass before each commit. Commit in steps
  on your worktree branch, messages starting with `pie:` and with no Co-Authored-By or other
  Claude attribution lines. Do not push, and never run `scripts/ship.sh`.

Final report: what each screen does; exactly what you tested and how, and what you could not
test; rows done / partial / missing among yours, with what is missing; server and API changes;
shared files edited.
