> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Updates

The program has one version: the whole number in `version.txt`. Every copy checks whether a
newer one was released and offers to update itself. The mechanism is the one of VAULT (the
same author's other program), with the same file format; the two share the public repository
that says which version is current.

## Installing a copy

A copy that can update itself is a `git clone` of the program's repository, built on the
machine it runs on:

    git clone <address of the repository> theta
    cd theta
    # HRC's data files are proprietary and not in the repository: copy them into
    # crates/theta-preflop/data/ (lookup7card.dat, 2wh.dat, 3wh.dat, necombined.range,
    # sklansky.range, structures.json, htmlexport.template, abstractions/). See "Data files".
    cargo build --release
    target/release/theta-website http

git and cargo must be on the PATH of the program for "Update now" to work (and `curl`, which
macOS, Windows 10 and later and Linux bring along). The data files, save files, `target/` and
everything else git does not track are never touched by an update.

**Where copies come from.** theta is developed as the `theta/` folder of the ~/Code monorepo
(one git repository for several projects; `~/Code/CLAUDE.md`). Installed copies are clones of
the public release mirror `github.com/kkhuong/theta`, which holds only this folder: each release pushes
`git subtree split --prefix=theta` of the monorepo to it ("Releasing", below). In the
monorepo the mirror is the remote `mirror-theta`, and `core.hooksPath .githooks` is set at
`~/Code`, whose hook hands theta commits to this folder's `.githooks/pre-commit`.

## How a copy learns of a release

- `version.txt` holds the version. `.githooks/pre-commit` (enabled with `git config
  core.hooksPath .githooks`) raises it by one with every commit **on `main`**. Commits on any
  other branch, commits with no branch and merges leave it alone: agents and branches commit in
  parallel worktrees here, and a number raised on each of them would conflict in every merge.
  So between releases the number may stand still; a release makes up for it (below).
- A release publishes its version to a public file: `theta-version-signed.txt` in the public
  repository `github.com/kkhuong/software-version`, which every copy reads at
  `https://raw.githubusercontent.com/kkhuong/software-version/main/theta-version-signed.txt` with a
  plain web request (`curl`): no git and no GitHub account are needed to learn of an update.
  `release.json` names the file (`versionUrl`) and the repository (`versionRepo`).
- The file is signed (Ed25519), so nobody but the releaser can make a copy show "update
  available": one line, `theta1.` then base64url(signature 64 bytes · `{version, at, title}` as
  JSON); the signature covers `theta-update release v1\n` and the JSON. The public key is built
  into the program (`PUBLIC_KEY`, `crates/theta-update/src/code.rs`). A file that is unsigned,
  signed with another key, changed, or in the old AES format is refused, not misread.
- The private key never lies in the repository. It is the GitHub Actions secret
  `UPDATE_SIGNING_KEY` of kkhuong/theta and, on the releaser's Mac,
  `~/.theta-keys/update-ed25519.key` (mode 600); `scripts/ship.sh` reads it into the environment
  variable `UPDATE_SIGNING_KEY`, and `theta-release` refuses to release with a key that is not
  the built-in public key's, before anything is committed. `scripts/sign-release.sh VERSION
  [TITLE]` prints a signed line from the same variable.

### Signed releases: the transition (2026-12-22, remove after 2027-03-31)

Until 2026-12-22 the file was `theta-version.txt`, sealed with AES-256-GCM under `versionKey`
in `release.json`. That key was public, so anyone could forge the banner (it could never ship
code: updates are `git pull --ff-only`). Installs from before the change still read that file
with that key, so a release keeps writing it too (`legacyVersionFile` / `legacyVersionKey` in
`release.json`, `crates/theta-update/src/legacy.rs`): an old install sees the update once,
pulls, and from then on reads only the signed file. The program never reads the old file
(tests: `legacy::tests::the_new_app_ignores_the_legacy_line`, the publish test).
**After 2027-03-31** remove `legacyVersionFile`, `legacyVersionKey` and `legacyUntil` from
`release.json`, `src/legacy.rs`, `Config::legacy`, its use in `release::publish`, and the
`aes-gcm` dependency; installs older than that update by hand (`git pull`).

- Every running `theta-website` (and the desktop window) reads the file a few seconds after it
  starts and every ten minutes, checks its signature, and compares the number with its own
  `version.txt`. Higher online: the page shows the update line under the top bar, "**Version 12** · you
  have 11 · <the release's title>  [Update now]  Hide" (the GUI's design A, 2026-12-20). `THETA_NO_UPDATE_CHECK=1` turns the
  automatic check off (Help > Check for Updates still asks); `THETA_VERSION_URL` names another
  file, also `file:///path`, for tests.

The check has four answers:

| state | meaning |
|---|---|
| `none` | nothing newer online. Also when the file does not exist (nothing published yet, or removed): that is "no update information yet", not an error |
| `available` | a newer version that "Update now" installs |
| `blocked` | a newer version, but this copy has tracked files that were edited, or is not on a branch: someone works on it, and updates by hand with `git pull` |
| `unsupported` | a newer version, but this copy cannot pull it: it was not installed with `git clone`, or git has no remote `origin` |

A version file that cannot be reached (offline) or whose signature does not check is an error of
the check: the update line stays silent, `theta update check` and Help > Check for Updates say why.

## Updating

"Update now" in the update line (or `theta update apply`) does, in the copy's directory:

1. `git pull --ff-only origin <branch>`: fast-forward only, never a merge. It is not even
   tried while tracked files are edited.
2. checks that `version.txt` now holds the version that was announced (if not, the release
   was published before it was pushed: "try again in a minute");
3. `cargo build --release` (the desktop window also builds `crates/theta-desktop`);
4. the server restarts itself: it replaces its own process by the new program with the same
   arguments, on the same port. The page waits, finds the new server and reloads itself.

A restart stops every calculation that is running. Update now's tooltip says so, and while calculations
run the update asks first, in a dialog. Open hands come back as after any restart of the
server: the working file of a Monte Carlo hand lies in the work directory and is read again,
an enumerated hand is calculated again from its recorded session.

If the build fails after the pull, nothing is lost: the program that is running stays the old
one and keeps working, the line reads "Update failed · <the compiler's first errors>" and offers "Try again"
(its tooltip says how to finish by hand), which only builds. By hand it is `cargo build --release` in the copy's directory and a
restart. A server whose files are newer than the program it runs (a `git pull` by hand,
`theta update apply` next to a running server) says so in the line ("Files are version 12 · running 11") and offers "Build and restart"; a page that
finds its server restarted with another version offers "Reload the page".

`theta version` prints the version the program was built from. `theta update check` prints the
state (`--json` for the fields: `state`, `current`, `latest`, `behind`, `title`, `why`,
`published`, `built`, `rebuild`, `manual`, `instructions`), `theta update apply` pulls and builds; a running server must
then be restarted by hand. Over HTTP: `GET /api/update` (what the last check found; it never
waits for the network), `POST /api/update/check` (check now), `POST /api/update/apply`
(starts the update, `GET /api/update` then reports `"state": "updating"` with `step`,
`"restarting"`, or `"failed"` with `why` and `recover`; 409 with `running` while calculations
run, unless the body is `{"force": true}`). They are protected like every other route: the
`Host` must be the server's, and a `POST` must not come from another site.

**Every system updates the same way.** Windows cannot overwrite a program that runs, but it can
rename one: before the build, the `.exe` files of `target/release` (and its `deps`) that run
are renamed to `<name>.<n>.theta-old`, the build writes new ones in their place, and the old files
are deleted at the next build or when the new program starts; if the build fails they are moved
back. Unix replaces the running program in place (`exec`); Windows starts the new one, which
waits for the port, and the old one exits.

**Updating by hand** (`THETA_UPDATE_MANUAL=1`, any system; the tests use it, and
`Updater::manual`): the check works as always and the line shows the version, but in
place of "Update now" the two commands, `git pull`, then `cargo build --release` (the tooltip: close theta, run them
in its folder, and start it again). `GET /api/update` reports `"manual": true` and
those steps as `"instructions"`; `POST /api/update/apply` answers 409 with them, and `theta update
apply` prints them and exits with status 1, pulling and building nothing.

Limits: the desktop window restarts itself only when it runs from
`crates/theta-desktop/target/release/` (`cargo run --release` there); an app bundle made by
`cargo tauri build` is updated and built, but the bundle must be made again by hand.

## Releasing

    scripts/ship.sh < message.txt            # or: echo "What changed" | scripts/ship.sh
    scripts/ship.sh --no-checks < message.txt

Before anything else `ship.sh` asks GitHub whether the public CI passed on this very version (the same files, whatever the commit) in one run with
everything the nightly has: every system's suite, Intel macOS and x86-64-v3's tests too, the graphics kernels, Miri. It refuses otherwise, with
`--no-checks` too, and where `theta/` has changes that are not committed. Such a run is the nightly, or one started by hand: on GitHub, Actions, ci, "Run
workflow" on `main` (several hours: it also has the whole suite under AddressSanitizer). `theta/` on `main` must stay as it is until the release: a landing meanwhile is
another version, and needs a run of its own.

`ship` (the `theta-release` program of `crates/theta-update`), run on `main`:

1. sets `core.hooksPath` to `.githooks` if it is not;
2. checks: `cargo build --release` and `cargo test --release` must pass, and the lock files of
   the workspaces that build does not cover (`crates/theta-desktop`, `crates/theta-tracker`) are
   brought up to date (`--no-checks` skips all of this). A release with a stale `Cargo.lock`
   would have every copy's build rewrite it, and a copy with an edited tracked file is not
   updated again;
3. sets the release's version to one more than the highest of: this copy's `version.txt`,
   the last commit's, and the version that is published now. The published number therefore
   only ever goes up, whatever the hook did or did not do in between;
4. commits everything with the message from standard input (its first line is the title the
   update line shows);
5. pushes to `main`;
6. publishes the signed version, and only now: no copy is told about a version its
   repository does not have. If this last step fails, `theta-release publish` repeats it.

The public repository keeps a single commit, replaced with every release (an orphan branch,
message "Update", author `release <release@localhost>`, force-pushed), so its history does
not count releases. Because other programs keep their files there, the publisher first reads
what the repository holds at that moment and carries every other file over unchanged; only
`theta-version.txt` is replaced. Before the push the publisher compares its commit with what
the repository held: if any path but `theta-version.txt` differs, nothing is pushed. The push goes through only if nobody published in between
(`--force-with-lease`), else it reads again. Its clone is kept in
`~/.theta-release/software-version`.

VAULT's publisher (`hand-vault/scripts/publish-version.mjs`) works the same way, so neither
program's release removes the other's file.

`theta-release status` prints this copy's version and the published one; `theta-release seal` and
`theta-release open` make and check a signed line (`seal` signs with `UPDATE_SIGNING_KEY`;
`open --public-key HEX` checks against another key than the built-in one);
`theta-release key FILE` writes a new private key to FILE (mode 600) and prints its public key.
