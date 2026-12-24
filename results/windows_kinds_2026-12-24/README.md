# What fails only on Windows, by kind (2026-12-24)

Branch `theta-windows-kinds`. The question: not one Windows failure at a time, but each kind once, everywhere, and a check that finds new ones before
CI does. Start: 69 failures of 2026-12-19 to 24 that the public CI showed only on its Windows jobs, sorted by eye.

## The 69, read again from their logs and from the trees that failed

| Kind | Failures | Cause as the logs show it |
|---|---|---|
| Paths as text | 28 | 19: `canonicalize` gives `\\?\C:\...`, where git cannot make a folder and `/name` cannot be joined (the update tests). 7: `repeat_runs` looked for `/cache/ladders/` in a path with `\`. 2: an id made of a path (`ref:C:\...`, `api_golden`) |
| An open, mapped or read-only file | 9 | ledger: `set_len` on a handle opened with `append(true)` (6, error 5); `sync_all` on a handle opened for reading (2, error 5); a write to a file still mapped (1, error 1224) |
| Clock | 6 | `working_file_and_limits` 4 (a fixed sleep of 1.6 s or 0.3 s, then the check), `a_fast_gpu_takes_the_tail` 2 |
| What the system writes | 6 | `cli_golden` 4 (`theta.exe` in help; three times the test's own `\` to `/` mask on help texts), the C text of an error (1), "made by DOS" in a zip (1, `file_formats`) |
| Socket | 1 | error 10054 where Unix ends quietly |
| Chance | 1 | `a_hand_read_back_deals_new_hands` |
| WARP, the software GPU | 14 | known, refused |
| **Not a Windows failure** | 4 | `every_web_file_is_embedded`, `serves_the_app_...` (twice each): `practice.js` was missing from the table of web files; Linux failed in the same runs |

Two corrections to the first sorting: the four web-file failures above, and `file_formats`. That one was the zip's "made by" byte. Theta's zips have no
clock in them (the `time` feature of the zip crate is off, so every date is 1980), so no zip can cross a two-second step.

## The sweep: what was fragile, most likely first

All 725 Rust files, the scripts Windows runs, and the workflows, by kind. "User": whether somebody running Theta on Windows meets it.

| # | Likely | User | What | Done |
|---|---|---|---|---|
| 1 | high | yes | **Saving over a file another program holds** (virus scanner, indexer, OneDrive, Excel): 17 places with their own "write, then rename", none tried again; six used one fixed `.tmp` name, so two writers of one path mixed; most left the `.tmp` behind on an error | `theta_runtime::files` (`write_whole`, `write_whole_with`, `replace`), used by all of them; tries again for 2 s on Windows only |
| 2 | high | yes | **The GPU's name**: read with `wmic`, which Windows 11 24H2 and Server 2025 no longer install, so `theta tune` and the device notes know no GPU | PowerShell where `wmic` is missing; the parser has a test on every system |
| 3 | high | generator only | **The spot ledger read while another process writes**: a file lock is mandatory on Windows, so the lock-free look fails with error 33 | the look waits for the lock |
| 4 | high | no | **Fixed sleeps and time bars in tests**: worker queue (5 tests), cache eviction, autosave, report queue, ledger lease, Pio's `take_a_break` | an event, a count, the stored time or a clock of the test's own |
| 5 | medium | yes | **Names from people**: an upload called `10:30.hrcz` goes into a hidden stream of a file `10` and is reported as saved; hands and player models could get names Windows cannot hold (`a:b`, `CON`) | `files::name_problem`; uploads get `_`, the others an error |
| 6 | medium | yes, every system | **Two ladders of one handle in the same second** wrote their steps into one folder | a folder of its own |
| 7 | medium | no | **Python's cp1252**: `perf_ci.py`, `bench_util.py`, `same-bits.sh`, the memory check: a processor's name with a `®` or a character that cannot be read stops the job | `encoding="utf-8"` everywhere; output with `\n` |
| 8 | medium | from source | **`python3` on Windows opens the Store**: `bench.sh` and `same-bits.sh` took it when it was on the PATH | the first Python that runs |
| 9 | low | no | Test folders made by hand (6) stay behind after a failure | `TempDir` |
| 10 | low | known | Free disk space unknown (`df`): only `THETA_CACHE_MB` limits the cache | open, `docs/PLATFORMS.md` item 8 |

Looked at and left, each with its reason in the source (`scripts/check-windows.sh --allowed`): bars of 10 s and more that only end a test that hangs;
sleeps after which nothing may have happened; `canonicalize` where two paths are only compared; error texts for a missing file, which Windows' C library
writes the same way.
