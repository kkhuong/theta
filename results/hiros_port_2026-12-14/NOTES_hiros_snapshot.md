# What we know about PioSOLVER 3 (edge)

Findings ledger for hiros. Each item says how we know it: **[strings]** = read from the binary's
strings, **[imports]** = PE import table, **[data]** = decoded data file, **[harness]** =
confirmed by running Pio side by side, **[ghidra]** = Ghidra 12.2 pseudocode of the generic
edge build (not Pio's source, and not a harness result), **[unverified]** = a guess to check
in the harness.

Rule: translate Pio's behavior from the named pseudocode in `re/build/named/`. A
straight-line function with visible stores, sound Ghidra types, no SIMD, and no
function-pointer call is translated directly and locked with one test. SIMD, a union
payload at `node+0`, and a body Ghidra failed to type are checked against the bytes.
The Microsoft C runtime is a guideline: record the call-site arguments. A live Pio run
is the ground truth when a fixture or a licence exists; until then a finding is
labelled [ghidra] or [strings].

## Artifacts (`re/bin/`, git-ignored)

| File | Notes |
|---|---|
| `PioSOLVER3-edge.exe` | generic x86-64 build (PE32+, console) |
| `-avx2`, `-znver1..5`, `-oldCPU`, `-ancientCPU` | same program compiled per CPU target |
| `-6plus.exe` + `pf_tables_6plus.dat` | short-deck (6+) edition and its preflop table |

SHA-1s in `re/bin/SHA1SUMS`. The `pio/` download had a second, byte-identical copy of most files
(`6plus_NEWLINE_…`, `CustomBuilds_NEWLINE_…`); those were dropped.

## Program map

One console program. `PioSOLVER3-edge.exe` is a PE32+ x86-64 image, 3,666,446 bytes,
SHA-256 `d8f1710630fcb883a589775812c36caa41773e94421c94845f7265a121281fc4`. No export
table, no Authenticode, no debug directory. ASLR, high-entropy VA and NX are on; CFG is off.
Evidence: `inspect_binary_hardening` `ev_8d6b03e5743a766f57f632c0295d52d32617075846d9c6df53ff3469e08287e4`,
`inspect_native_exports` `ev_38d4ffa3c79cfcc3804885516ac25f99d2b7f7aa5a5ac6b4f500310d085f1cf4`,
`inspect_pe_imports` `ev_7a502dc107c6f65651e0cdf6574b278abda2e5f88024d63800be8e4a11027369`
(16 DLLs, 238 imports, coverage complete). The other `PioSOLVER3-edge-*.exe` files are the
same program rebuilt for a CPU target; only the generic binary was inspected.

Startup, in the order the strings and imports imply. This is not a trace of `main`.

1. Refuse the build if the CPU lacks its instruction set (`Your CPU doesn't support this executable`). [strings]
2. When doing side-by-side comparisons, load `TurboActivate.dll` and check a key in `edge.piokey` (`TA_IsActivated`, `TA_IsGenuine`, `TA_CheckAndSavePKey`, and six other `TA_*` imports). [imports, strings]
3. Scan running processes (`CreateToolhelp32Snapshot`, `Process32First/Next`) against `pokersites.txt`, and quit if a listed poker client is open. [imports, strings]
4. The 6+ build loads `pf_tables.dat` / `pf_tables_6plus.dat`. [strings, data]
5. Read UPI from stdin, one command per line, until `exit`. `set_end_string` prints a terminator after each reply. [strings]

Decompiled with Ghidra 12.2 through REA (`binary_overview`
`ev_17cc1732cd84e6b6dc23f631e491395955382b2d3ad98e3602e6c85d724a9654`, final export
`ev_e556a961f3e6a4fb29aaf20dab23285b8947237fab30795e976f643dc8b09f18`). Image base
`0x140000000`. Ghidra's inventory is 2,966 procedures and 2,414 defined strings. That inventory
does not prove every function or string was found. Pseudocode is in `re/build/decompiled/`
(git-ignored with the rest of `re/build/`): 2,733 files under `functions/`, named by address,
plus `decompile-index.json` and `decompile-journal.jsonl`. 233 procedures are external imports
and have no file. Zero decompile failures. This is Ghidra pseudocode, not Pio's source, and it
is the input to the port, not source to paste into the crates.

Ghidra left one local name, `entry` at `0x14000105f`. It clears one global and calls
`FUN_14000108e`. Human names are in `re/names.tsv` (50 functions, 26 globals).
`snake re/tools/apply_names.sn` writes `re/build/named/`. That tree is git-ignored.
`re/tools/catalog.sn` writes `re/build/catalog.tsv` (one row per
function), `commands.tsv` and `proposed.tsv`. Those three stay git-ignored: the string column
is an excerpt of the binary. `commands.tsv` misses any command whose check is
`if (strcmp != 0) else { body }`. [ghidra]

`FUN_1400f2350` (`upi_dispatch`, about 64,339 bytes, non-contiguous, `char *` argument) is the
stdin command loop. It tokenizes with `strtok` and `strcmp`s the first token. The same function
holds the `v4_small` string references (trace
`ev_e4793fa8ab062a35d84724a75483bb22335dfd2c5fd9510acb66556a689c95bb`: 8 string matches, 10
references, not truncated; two sites, `0x140360588` and `0x140364f4b`, have no containing
procedure). A second compare walks the 18-name block list at `0x14035f0c0` (through
`0x14035f150`). A command absent from both the `strcmp` list and that block list is not
proven absent. [ghidra]

## Build and platform
- GCC/MinGW, UCRT (`api-ms-win-crt-*`), plus `KERNEL32`. OpenMP is inside the exe (GOMP strings); `libgomp` is not an imported DLL. [imports, strings]
- Other imports: `USER32!MessageBoxA` (the poker-client warning), `dbghelp!MakeSureDirectoryPathExists` (save directories), `TurboActivate.dll` (9 functions, listed above). [imports]
- Windows-only: job objects, toolhelp snapshots, `GlobalMemoryStatusEx`, `GetLogicalProcessorInformationEx`. [imports]
- Version strings sitting together in the image: `3.12.2.1`, `Nov 24 2026`, `09:57:51`, format `PioSOLVER-%s %s (%s, %s)`, edition token `edge`. [strings] `show_version`'s only callee puts the line `3.12.2.1` and returns. The fuller banner is not printed there. [ghidra]
## The UPI command surface [strings]
Pio is driven by text commands on stdin, one per line; replies can be terminated by a
configurable end string (`set_end_string`, `reset_end_string`). About 170 commands, grouped:

- **Tree setup:** `set_range`, `set_board`, `set_pot`, `set_stacks`, `set_eff_stack`,
  `set_bet_sizes`, `set_donk_bet`, `add_line`, `remove_line`, `force_line`, `clear_lines`,
  `show_all_lines`, `build_tree`, `estimate_tree`, `free_tree`, `set_isomorphism`, `set_rake`,
  `set_icm`, `set_icm_point`, `set_buckets`, `add_schematic_tree`.
- **Preflop/multiway:** `add_preflop_line`, `remove_preflop_line`, `clear_preflop_lines`,
  `build_preflop_tree`, `calc_eq_preflop`, `calc_eq_preflop_icm`, `go_cfr` (needs a multiway tree).
- **Solving:** `go` (see below), `stop`, `wait_for_solver`, `is_ready`, `take_a_break`, `skip_if_done`,
  `set_accuracy`, `set_threads`, `set_algorithm`, `list_algorithms`, `set_info_freq`,
  `set_recalc_accuracy`, `set_first_iteration_player`, `solve_partial`, `solve_all_splits`,
  `solve_zero_reach`, `set_zero_reach_resolve`.
- **Reading results:** `show_node`, `show_children`, `show_strategy`, `show_range`, `calc_ev`,
  `calc_eq`, `calc_eq_node`, `calc_results`, `calc_global_freq`, `calc_line_freq`, `show_cats`,
  `show_categories`, `show_hand_order`, `show_tree_info`, `node_count`, `show_memory`.
- **Node locking:** `lock_node`, `unlock_node`, `combo_lock_node`, `lock_line`, `unlock_line`,
  `unlock_all`, `set_strategy`, `show_locked_combos`, `undo_edit`, `undo_all_edits`.
- **Saves:** `dump_tree` (options `full`, `no_rivers`, `no_turns`, `no_compress`, `drop_locks`),
  `dump_partial_tree`, `load_tree` (`full`/`fast`), `rebuild_forgotten_streets`, `rebuild_tree`,
  `estimate_rebuild_tree`, `show_metadata`, `show_save_version`. Save extension `.cfr`.
- **Settings/info:** `show_settings`, `show_tree_params`, `show_version`, `show_build_version`,
  `show_cpu_info`, `set_compression_level` (1–21), `set_compression_precision` (6–16).

hiros implements a growing subset (`hiros help`); names are kept identical so one script drives
both programs.

## Solver algorithms [strings]
`list_algorithms` puts four lines, verbatim:

- `v4_small,Pio 4.0, Pio 4.0 Algorithm; converges very well on all trees; `
- `v4_large,Pio 4.0 Large, Pio 4.0 Algorithm 2x RAM; identical algorithm as Pio 4.0; uses 2x more RAM; can be faster on some machines;`
- `pio_cfr,PIO_CFR,More volatile but faster and much better at low exploitabilities `
- `original_pio,Original Pio algorithm (about 2x faster than in 1.10),Uses less RAM; converges smoothly; less precise around 0 `

`small_strats` is incompatible with v4. Blocked lines (`add_block`) only solve with `v4_small`.
- Accuracy can be given in chips, as a pot percentage, in bb/100, or as `standard`/`high`. [strings]
- The solve log reports iterations, exploitability, accuracy and time. [strings]
- The four names are not four copies of one kernel, and none of the reduced paths is
  DCFR. `set_algorithm` stores an id and a flag. Build ORs that flag onto every node's
  `+0x18` (`sub_140054e50` for the type-4 root, `sub_1400542e0` for the nodes under it).
  `sub_140161720` (`0x140161720`) loads the flag qword at `0x1404d9410` and replaces
  it with `0x80000000` only when that qword is 0, so `auto` is built as `v4_small`.
  `original_pio` (`0x1000000`), `pio_cfr` (`0x8000`), `v4_large` (`0x40000000`), and
  `v4_small` (`0x80000000`) pass through unchanged. The postflop call targets are in
  the next section. hiros `go` follows the id stored at build or rebuild:
  `auto` and `v4_small` call `iterate_v4_small`, `v4_large` calls
  `iterate_v4_large`, and the other two call their own walks. `Game::iterate`
  is not one of those four. A later `set_algorithm` does not change the walk
  until `rebuild_tree`, because `0x1400f0820` reads the tree flag. [assembly]
- `set_algorithm` writes two places. A small integer goes to `DAT_1403460a0`: `auto` 0,
  `original_pio` 1, `pio_cfr` 2, `v4_large` 3, `v4_small` 4. The same branch calls
  `set_algorithm_flag` (`0x140161740`), which only stores its argument: `auto` 0, `pio_cfr`
  `0x8000`, `original_pio` `0x1000000`, `v4_large` `0x40000000`, `v4_small` `0x80000000`.
  The flag selects the per-node stride in `estimate_rebuild_tree` below. The benchmark
  path ORs the same four constants into a local. [ghidra]
- Extra string literals from the same trace: `estimated tree size (v4_small): %llu MB`,
  `blocked node %s: storage the solver can't step (rebuild_tree with the v4_small algorithm first)`,
  and the token `V4_SMALL_ALG`. [ghidra]

## Which input reaches which update [assembly]

The solver thread is `0x1400f1d70`. It waits until the dword at `0x14033d820` is 1,
then reads the tree at `0x14033d828`:

- Bit `0x20` of `tree+0x1a` calls `0x1400f1ad0`. That is the multiway iteration.
  Byte `+0x1a` is bits 16–23 of the qword at `+0x18`, so the tested bit is
  flag `0x200000`. The preflop success arm's `orq $0x20` at `0x140054f1f`
  sets bit 5 of that qword. It does not set byte `+0x1a`. The built root's
  street byte is 0, so a clear `0x200000` takes `step_done`.
- Otherwise a street byte `+0x25` of 2 or less calls `step_done` (`0x1400f1410`).
  Street bytes 3, 4, and 5 (flop, turn, river) call `0x1400f0820`. A hiros board
  is 3 to 5 cards, so a hiros tree takes `0x1400f0820`. Street 0 is what a built
  preflop root carries. Hiros does not build that root. See "Who writes the street byte".

`0x1400f0820` reads `tree+0x18` once per iteration. The first matching bit wins:

| `set_algorithm` before `build_tree` | bit on `tree+0x18` | call |
| --- | --- | --- |
| `pio_cfr` | `0x8000` | `0x1400af0f0` twice. It follows child 0 while the node is type 2 and the child count is nonzero, then tail-calls `0x14009f0c0`, or `0x1400976e0` when `tree+0x19` bit `0x20` is set. |
| `v4_large` | `0x40000000` | `0x140198530` once. It clears six 1,326-float buffers, calls `0x14032b550` twice (player slot 0, then 1), then calls `0x14002f200`. |
| `auto`, `v4_small` | `0x80000000` | `0x14018c8b0`. The one-thread arm loops `0x140188ef0`, passing the tree and the counter as a float. |
| `original_pio` | `0x1000000` (no `0x8000` and no v4 bit) | `0x1400af0f0` once, which calls `0x14008f4e0`, or `0x1400a70d0` when `tree+0x19` bit `0x20` is set. |

`0x140198530` returns the type byte left in `eax` by `0x14002f200`
(`ret` at `0x14002f20c`, `0x14002f220`, and `0x14002f23c`). Type 2 clears
flag bits 0 and 1 (`andq $-3`) and, when `node+8` is non-null, stores 0
at that pointer. Type 4 stores 0 at `(node+8)+0x28` when that pointer is
non-null. Any other type stores nothing. The same function has 29 direct
callers, so it is not named for `v4_large`. [assembly]

Build ORs that flag on the type-4 root at `0x140054f04`, and on a decision whose
strategy pointer is null at `0x140054593`. The same four-way test is inside
`0x1400af0f0` and `0x1400ae430`, on the walked node's `+0x18`. When bit 15
of that qword is clear, either v4 bit prints
`ERROR: KUBA ALG SHOULD GO DIFFERENT ROUTE!!` (`0x140359158`) and `exit(1)`.
Bit 15 set truncates the float argument and takes the tail call instead.
A type-4 node stores `(byte +0x18 >> 5) & 1` at `0x1403951c0`; any other
type stores 0 (`0x1400af158`). Postflop v4
does not call those two functions. The street-byte-≤-2 path does: `step_done`'s
chance arm calls `0x1400ae430`.

`step_done` (`0x1400f1410`) loads the tree at `0x14033d828`. `rbx`
is the qword at `tree+8`. It prints `SOLVER: started`
(`0x14035afab`, `puts` at `0x1400f1558`). When the dword at
`0x140346024` is 1, `je` at `0x1400f158c` is taken.
`0x1400f1a88` is `vmovss (%rbx), %xmm6` and `jmp 0x1400f159a`.
`rbx` is still `*(tree+8)` from `0x1400f14b1`. The other edge
loads `0x14034601c`, `1.0` in this image. Equal to 0,
including unordered, replaces `xmm6` with `0.2`
(`0x14035f7b8`, bits `0x3e4ccccd`, `vblendvps` at
`0x1400f15c0`). The loop then adds 1 to the dword at
`[rbx+4]` (`0x1400f16c8`). At most 20 skips every `vminss`
(`jle` at `0x1400f16d4`). `vmaxss` of `0x14035f838` (`0.001`)
at `0x1400f1732` then stores `xmm6` at `[rbx]`
(`0x1400f1742`). A zero dword and a zero float therefore
enter the first `step_done_1` as `0.2`. The blend at `0x1400f15c0`
is after the mode-1 join at `0x1400f159a`, so a fresh zero float
becomes 0.2 on that edge as well. The `0x3c` block at
`tree+8` is the bump at `0x140148260`: the in-slab `ret` at
`0x1401483ba` does not store the user floats. A new slab is
`0x14015e700`, which tail-jumps through `0x14054cc20` with
`ecx = 0`, `r8d = 0x3000`, and `r9d = 4`. Nothing between
`movq %rax, 0x8(%rbx)` at `0x1400551af` and `0x140054f1b`
writes that pointer. The three calls after that allocation do not
write it either. `0x1400518d0` on a type-4 node replaces the walked
node with child 0 (`0x140051c00`) and does not store through `+8`.
`sort_tree_actions` has no store of its own through `ret`
`0x14002f06f`, and the tails `0x14002f1a8` and `0x14002f1c0` only
recurse. `0x140029d90` on type 4 only executes `andq $-9, +0x18`
(`0x140029ee3`). `0x14013b4f0` on type 4 copies `*(node)` into the
caller's buffer and returns at `0x14013bc39` without a store to
`+8`. The bump's in-slab `ret` stores the slab pointer in the 8
bytes before the returned pointer and does not write the returned
bytes, so a zero first float and a zero dword at `+4` are still
in place when `go` starts, and the first `step_done` stores
`0.2`. During that pass `0x14002f200` stores 0 at
`(node+8)+0x28` only (`0x14002f219`) and does not clear the
float just stored at offset 0. The print interval is the dword
at `0x140346008`, or `0x19` when that dword is 0. The image
dword is 0. The prologue loads that count into `r9d`
(`0x1400f1627`) and jumps to `0x1400f16c8`, so the first pass
adds 1 and calls `step_done_1` without testing the step limit
and without calling `0x140030320`. Later passes enter at
`0x1400f1678`. A zero remainder of that count divided by the
interval calls `0x14015e6b0`, adds `0.5` (`0x14035f2b0`) to the
`-1.0` in `xmm12`, and takes `0x1400f1858` when the time is
ordered above that sum. That is the only edge into
`0x140030320`. A nonzero remainder skips it. The same pass then
stops at `0x1400f1970` when the time is ordered above or equal
to the double at `0x140346010`, and at `0x1400f1a98` when the
count is ordered above or equal to the dword at `0x140346018`.
`0x1400f1a98` copies the 16 bytes at `0x14035f810` to
`rsp+0x860` and the 16 bytes at `0x14035f820` to `rsp+0x86e`,
which is `required number of steps done`, and jumps to the
`SOLVER: stopped (%s)\n` print. It does not call `0x140030320`.
Each pass adds 1 to the dword at `[rbx+4]`. Above
20, 40, 60, 80, 100, and 150 that float is the min of itself
and `0.1`, `0.05`, `0.03`, `0.02`, `0.01`, `0.0075`
(`0x14035f7a0`, `0x14035f7a8`, `0x14035f830`, `0x14035f7d4`,
`0x14035f798`, `0x14035f834`). Above 200 it becomes
`1.0 / count` (`0x14035f2a0`). `vmaxss` then raises it to
`0.001` (`0x14035f838`), and it is stored at `[rbx]`
(`0x1400f1742`). Two `0x2a4`-byte buffers (`169` floats) are
zeroed and `0x14012d290` is called with the sixth dword 0.
Two more are zeroed and it is called with the sixth dword 1.
The seventh slot is that stored float. The eighth is the
return of `0x14003e580` on the first call and of `0x14003e8b0`
on the second. Both callees are the quotients in the acting-writeback
section below, and `0x14012d290` is `step_done_1`.
`step_done_1` saves the incoming nonvolatile `xmm7` at `-0xa0(%rbp)`
(`0x14012d2ee`) and then loads this eighth argument with
`vmovss 0x38(%r10), %xmm7` (`0x14012d2fc`). The street-0 acting
store begins at `0x1401302e3` with `vxorps %xmm7, %xmm7, %xmm7`
(`0x140130311`) before `vdivss %xmm8, %xmm11, %xmm4` (`0x1401303ae`).
That quotient does not read the eighth. Later `xmm7` uses in the
lane are reloads from the strategy and regret rows. The only store
of this register as the eighth is `vmovss %xmm7, -0x9a04(%rbp)` at
`0x14012e1cf`, on the chance arm, and that displacement is not
reloaded. Each recursive `step_done_1` still receives the eighth.
[assembly]
Both calls pass the qword at `0x14033d828` as `rdx` and as `r8`
(`movq 0x8(%rsi)` at `0x1400f16c4` and `0x1400f17b6`, with `rsi`
the address `0x14033d820`). The first call's `rcx` is `rsp+0x60`,
its fourth argument is `rsp+0x960`, and its fifth is the buffer
just zeroed through `%r14`. The second call's fourth argument is
`rsp+0xec0` and its fifth is the buffer just zeroed through `%r13`.
The sixth dword is 0, then 1.
A double from `0x14015e6b0` that is ordered above `1.0`
(`-1.0` at `0x14035f7b0` plus `2.0` at `0x14035f840`) prints
`[LOG]step %d done\n` (`0x140359b71`, `0x14035afed`) with the
count. The pass repeats while the count stays below the dword
at `0x140346018` (`0x7fffffff` here), `0x14033d820` stays 0,
and the timer stays below the double at `0x140346010`
(`+inf` here). A zero remainder against the interval zeroes
`0x50000` bytes at `rsp+0x1420` and calls `0x140030320` with
the tree and that buffer, then prints `SOLVER:`,
`running time: %.3f\n`, and `%s` of the buffer. The float
that call returns is compared with the float at `0x140346000`
(`0.0` here) when the dword at `0x140346004` is 0. Ordered
greater continues. Otherwise the stop text is the overlap of
`0x14035f7e0` and `0x14035f7f0`, which is
`required accuracy reached`. The other overlap, of
`0x14035f810` and `0x14035f820`, is
`required number of steps done`. `timeout reached` is
`0x14035f800`. The bytes `requested` are stored at
`0x1400f1990`. The `jb` at `0x1400f1965` falling through stores the
16 bytes at `0x14035f800` (`timeout reached`) at `rsp+0x860`.
The block at `0x1400f1a98` stores the two overlaps and jumps to
`0x1400f1981`. A nonzero dword at `0x14033d820` writes
`requested` over that buffer (`movabsq` at `0x1400f1990`, word
`0x64` at `0x1400f19a8`). Either way the path calls
`0x1400c1ab0`, then `0x14015e670` with `edx = 0xbb8` and
`rcx = 0x140479938`, then `printf_stdout` of
`SOLVER: stopped (%s)\n` (`0x14035afbb`) with that buffer,
stores 1 at `0x14033d820`, calls the qword at `rsp+0x58` with
`ecx = 1`, passes that return to `0x1403089e8`, calls
`0x14015e680` on `0x140479938`, and returns at `0x1400f1a6d`.
`0x1400f1ad0` is the other entry. It stores 1 at `0x14033d824`
(`0x1400f1b3d`) and prints the same start line, then calls
`0x14015d420` with the tree and `0x186a0` while `0x14033d820`
is 0. The printed counter starts at `0x186a0` and grows by
that amount (`%d iters done!\n`, `0x14035affd`). After each
chunk, `vcomisd` at `0x1400f1bc1` compares the new return of
`0x14015e6b0` with the double at `0x140346010`. `jae` leaves
when that return is ordered above or equal, or unordered.
A chunk count at least the dword at `0x140346018` also leaves.
`esi` is incremented before that compare, so a limit of 0
still runs one chunk. On the way out, `vcomisd` at
`0x1400f1c85` compares the entry timer subtracted from the
new return with the double at `0x14035f7d8`. `jb`, including
unordered, skips the indirect call through `0x14054d128`.
A nonzero return from that call calls `0x140308af0` with
`ecx` 1, which was not entered. The timer exit copies
`0x14035f800` into the stop buffer. The count exit copies
`0x14035f810` and `0x14035f820`. A nonzero dword at
`0x14033d820` then stores `requested` over that buffer
(`movabsq` at `0x1400f1d08`, word `0x64` at `0x1400f1d1d`)
and joins the same print. It prints `SOLVER: stopped (%s)\n`
(`0x14035afbb`), stores 1 at `0x14033d820`, and returns at
`0x1400f1d00`. That body does not call `0x14012d290`.
`0x1400f1d70` is the next function.

`set_first_iteration_player` stores `OOP` as 0 and `IP` as 1 at `0x1403460a4`
(`0x1400f47d4`, `0x1400f47a1`). The image value is 0. It does not change which of
the four functions runs. On the `pio_cfr` entry the first call's integer argument
is that dword.

hiros `Game::iterate` is the public DCFR of Brown & Sandholm (`crates/hiros-core/src/solver.rs`):
positive regrets use `t^1.5 / (t^1.5 + 1)`, negative regrets use `0.5` (their β = 0),
and the average uses `(t / (t + 1))^2`. The double `1.5` at `0x140360b18` is one rung
of a threshold ladder at `0x14016b42e`. `0x14009f0c0`, `0x14008f4e0`, `0x140188ef0`,
and `0x1400f0820` do not load it.

The only f32 `1.5` (`0x14035f794`) with a code reference is the load at `0x1400f1357`.
It runs when `set_adjust_strat`'s mode dword `0x140346024` is 1 (the image value) and
the street byte is 3. `0x140034550` returns the max of a per-node chip ratio and the
same value on the children. At least `0.52` (`0x14035f7bc`) selects multiplier `1.0`
(`0x14035f2a0`); below that selects `1.5`. The product with the return of `0x14003f530`
stays in `xmm7`, and `0.15` is stored as the stack threshold. A turn stores `0.65` and
`0.1`. A river stores `0.5` and `0.01`. That block is the shared step setup in front of
the four-way split. It is not `t^1.5 / (t^1.5 + 1)`.

`0x14003f530` loads two 1,326-float rows through `0x14013b4f0`, then returns a
clamped polynomial of the integer from `0x1400b75c0`. That integer is the number
of lanes in which the two rows are not both `+0.0`. The vector body covers every
lane except 1,324 and 1,325, and those two are the scalar tail. The arm at
`0x14003f595` runs when `0x14003ee90` returns greater than 1. With `x` that
integer as f32, it returns `0.85 * (0.8 + 0.2 * min(x * 0x3ada740e, 1.0))`. The
constants are `0x140357460`, `0x140357444` (1.0), `0x140357464`, `0x140357468`,
and `0x14035746c`. The other arm returns f32(`0.2 * f64(min(x * 0x3b23d70a, 1.0))
+` the f64 at `0x140357480`). `0.2` is the f64 at `0x140357478`. `0x14003ee90`
counts children whose chip-short order is the reverse of the parent's (a tied
parent counts any untied child) and returns the max of that count over the
tree. Chance and a type-4 node follow child 0. `0x140034550` returns the max of
`(child 0's acting short - the parent's other short) / (packed pot + 2 * min of
the parent's shorts)` and the same value on the children. Terminals return 0.
Chance follows child 0. The driver calls both on the tree at `0x14033d828`.
Street byte 3 multiplies the polynomial by `1.5` (`0x14035f794`) when the ratio
is ordered and below `0.52` (`0x14035f7bc`), and by `1.0` (`0x14035f2a0`)
otherwise, including unordered. Street byte 4 stores `0.65` (`0x14035f79c`).
Street byte 5 stores `0.5` (`0x14035f73c`). The product is not a regret discount.
Hiros has no type-4 node, so the two rows are the starting ranges, and the
shorts are the node's invested chips. [assembly]

`pio_cfr`'s node is the layout with room for a regret row (`(2n - 1) * width` floats).
The acting update is the `pio_cfr` section below. It is not the three DCFR factors.
`original_pio` stores
`(n - 1) * width` floats and moves the strategy in `0x14008f4e0`. From `0x140188ef0`
up to its caller `0x14018c8b0`, the v4_small step loads the encoder's `0.5`
(`0x140360ce0`) and does not reference `0x14035f794`. Nine calls go to `0x140179320`,
which returns `(double)A * (double)W` plus the same value on each descendant. A type
byte of 3 returns `2 * (double)W` and does not descend. `A == 0` returns 0.
`0x14032b550` (`v4_large_step`) is the callee `0x140198530` calls twice, player slot
0 then 1. Its type byte `+0x26` selects the arm. Type 2 walks the children, then
multiplies one 1,326-float buffer by `1 / (48 - street)`. The constants are `1.0`
at `0x1403611c0` and `48.0` at `0x140361434` (`0x14032b84b`–`0x14032b86b`). It does
not load `0x14035f794`, and that scale is not a regret discount. The function
continues past the `ret` at `0x14032bae7`. Neither v4 step was reduced to the three
DCFR factors. `go` calls `iterate_original_pio` for a tree built as id 1,
`iterate_pio_cfr` for id 2, `iterate_v4_large` for id 3, and
`iterate_v4_small` for id 0 and id 4. [assembly]

## `pio_cfr` acting update [assembly]

`0x14009f0c0` is the walk `0x1400af0f0` tail-calls when `tree+0x19` bit `0x20`
is clear. With `set_first_iteration_player` not equal to 1 (the image dword
`0x1403460a4` is 0), `0x1400f0a58` sets the first player to 0 and the second
to 1. The two calls are `0x1400f0d7c` and `0x1400f0e03`. The dispatcher writes
0 into the sixth dword and the truncated iteration into the seventh, so the
first visit is `t = 1`.

A child count of 1 peels to child 0 and does not update (`0x14009f4e4`).
Type byte 3 calls `0x14007ec70`. When the sixth dword is 0 and the first
`0x1400038c0` returns 0, `0x14007f560` writes the matchup of argument 4 into
argument 2 through `0x14000f250`, and the payoff multiply then uses that
buffer. The cap below loads the same argument 2, so the cap mass is that
matchup. hiros uses `fold_values` with payoff 1 for the mass.

The acting arm is the type byte equal to the player (`0x14009f782` jumps to
`0x1400a1bf9`). Every child is called with both reach buffers unchanged
(`0x1400a1d05`). The sixth dword is 0 only for child 0 when the incoming
sixth was 0 (`setne` at `0x1400a1cee`). Flag bit `0x4000000` clear
(`testb $0x4, 0x1b` at `0x1400a1d54`), a zero child count, or a zero width
jumps to `0x1400a211c`, the strategy combine. The set path broadcasts each
float at `(node+8)+0x530` and adds `incentive * arg2` into the child-value
scratch (`vmulps` / `vaddps` at `0x1400a1e8b`, scalar `vmulss` / `vaddss` at
`0x1400a2066`). `%rdi` there is the prologue's arg2, restored at
`0x1400a1d46`. `%rax` is the first scratch, the rows the children wrote.
Child 0 with a zero sixth is the fold on a facing decision, and its terminal
writes `matchup(arg4)` into that arg2. Later children do not refill it.
`iterate_pio_cfr` does the add, in f32, on a check node as well. The
non-acting arm calls child 0 in place on that same arg2 (`movl $0`
at `0x14009fc6d`, `callq` at `0x14009fc7d`) and adds each later line
whose reach sum is greater than 0 (`movl $0` at `0x1400a01ee`,
`vaddps` at `0x1400a02a3` and `0x1400a02cf`). The played weights sum
to 1, so the buffer is still `matchup(arg4)`. There is no lock
test between `0x14013ed70` (`0x1400a2d46`) and the regret stores. A zero
width skips them (`0x1400a2d4e`).

The played weight of a stored action is that plane. The last action is
`1 - sum` with no floor (`vbroadcastss` of `0x14035918c` at `0x1400a2170`).
A zero plane therefore plays the last action. The node value is the
strategy-weighted sum of the child values.

`t` is the float of the seventh argument (`vcvtsi2ss` at `0x1400a2d9a`).
`75.0` is `0x140359204`. `vcomiss` then `ja` at `0x1400a2db2` is taken when
`t < 75`. On that arm `0x1400a501d` selects `0.35` (`0x140359240`) when
`t >= 25` (`0x140359248`, `vcmpgess` imm `0x0d`) and `0.15` (`0x140359244`)
otherwise. The cap is `factor * pot * (argument 2)`. Pot is the chip sum
`uint16(+0x38)<<16 | uint16(+0x32)` plus `uint16(+0x2e)` plus `uint16(+0x30)`
(`0x1400a2d72`). The delta is clamped with `vminps` then `vmaxps` against
the negated cap (`0x140359260` at `0x1400a5155`). At `t >= 75` the delta is
`action_value - node_value` with no cap (`vsubps` at `0x1400a2e75`).

Regret is `max(old + delta, 0)` stored at the regret plane (`vmaxps` at
`0x1400a2e9a`, store at `0x1400a2ea2`). The side weight is
`max(regret + 0.075 * delta, 0)`. `0.075` is `0x140359220` (`vmulps` at
`0x1400a2e7a`). The first action assigns that weight into the sum
(`0x1400a2ebe`). Later actions add to it (`vaddps` at `0x1400a3fcb` on the
capped last action). The last action has a regret and a side weight and no
stored plane of its own. `n < 2` skips the normalise (`js` at `0x1400a3a24`).
Otherwise `uniform = 1 / n` (`vdivss` at `0x1400a3a71`). The vector body takes
one Newton step on `vrcpps` (`0x1400a3afb`) and keeps `1/n` where the sum
compares equal to 0 (`vblendvps` at `0x1400a3b34`). The scalar tail does the
same with `vcomiss` / `je` (`0x1400a3d9b`) and an exact `vdivss` otherwise.
A NaN sum takes `1/n` because `je` is taken on unordered. Exact division
stands in for that Newton step.

The non-acting arm loads the strategy at `0x140134630` (`0x14009f7cb`).
Each stored row builds `strategy * argument 4` and `remainder - strategy`
(`vmulps` at `0x14009f875`, `vsubps` at `0x14009f857`). The last action
multiplies the remainder by argument 4 (`vmulps` at `0x1400a0eb6`). A
horizontal sum that is not greater than 0 skips that child (`jae` at
`0x1400a01c8`). Child 0 is called in place (`0x14009fc7d`) with argument 2
unchanged, argument 4 equal to the product, player and iteration kept, and
sixth dword 0. Later children use private buffers and their value and
argument 2 are added back (`vaddps` at `0x1400a02a3` and `0x1400a02cf`).
That is the opponent reach split. The returned values are summed, not
weighted again.

`iterate_pio_cfr` follows this. It overwrites `strat_sum` with the current
strategy, all `n` actions. Regrets stay the CFR+ row. A locked node is
updated. Bit `0x20` of `tree+0x19` (`0x1400976e0`) is the same regret step
with a u16 strategy store, recorded below. The facing incentive add above
is on the bit-clear body. `original_pio` (`0x14008f4e0`) is not this update.

`small_strats on` sets bit `0x2000`. The float update stays. `pio_cfr`'s
`0x140133fc0` writes actions `0 .. n-2` as `trunc(x * 65520)`
(`0x14014a630`, scale `0x140360014`). `0x140134080` expands them with
`0x14014a640` (`0x140360018`) and sets the last action to `max(0, 1 - sum)`
after an f32 subtract (`vsubps` at `0x140134361`, `vsubss` at
`0x140134556`), a convert to f64, `vmaxpd` / `vmaxsd` with 0, and a
convert back. `original_pio`'s `0x1400a70d0` loads and stores
`(n - 1) * width` lanes as float16 (`vcvtph2ps` at `0x1400a7806` and
`0x1400aadc9`, `vcvtps2ph $0` at `0x1400ada2f`). A value above `0.5`
(`0x140359294`) is stored as `x * 65536 +` the bias `0x140359298`
(`0xc7800001`). The expand multiplies by `2^-16` (`0x14035929c`) and,
when that float16 value is negative, adds `0x1403592a0`. The compare
sees the zeroed `ymm0` from `vpxor` at `0x1400a70f8`. `0x1402f3750`
does not write ymm. Immediate 0 on `vcvtps2ph` follows MXCSR,
round-nearest-even. [assembly]

## Who writes the street byte [assembly]

Eight direct byte stores to `+0x25` (no SIB). A SIB store would not be in this list.
A `movw` to `+0x24` writes the same byte as its high half. `apply_board`
(`0x140054990`) does that from the caller's 6-byte record (`movw %di, 0x24(%rcx)`
at `0x1400549bf`). `alloc_node` and the `add_preflop_line` scaffold do it too.

| site | function | what is stored |
| --- | --- | --- |
| `0x14005333e` | `0x140053300` `expand_node` | 4th integer argument (`movl %r9d, %esi`) |
| `0x1400537f8` | same | `%sil` again, then type `!= 3` jumps back to `0x14005334a` |
| `0x140055324` | `0x1400552e0` | 2nd integer argument (`movl %edx, %esi`) |
| `0x1400555ab` | same | `%sil` again, on the child just linked (`movq (%rbx), %rbx` at `0x1400555a4`) |
| `0x140055883` | `0x140055820` `add_line` | 5th argument, from `0xa0(%rsp)`, and only when `+0x10` is non-null |
| `0x140055bed` | `0x140055bb0` `add_preflop_line` | immediate `0`, when `+0x10` is already non-null |
| `0x140055e4c` | same | immediate `0`, when `+0x10` is null and the type is 2 or 3 |
| `0x140056e0e` | `0x140056df0` `clone_schematic_node` | the source node's street, copied onto the destination |

`add_line`'s only caller (`0x1400f6c16`) passes the byte at `0x1403401a5` as that
5th argument. That byte is the card count in the 6-byte record at `0x1403401a0`.
The image bytes there are 0. No rip-relative instruction stores the byte. `set_board`
(`strcmp` at `0x1400f3ad0`, handler `0x1400f4232`) passes the record and the next
token to `parse_board` (`0x14003c2f0`). A missing token is the bad-arg exit and
does not call it. Eight `E8` sites call `parse_board`; the other seven were not
opened.

`parse_board` returns at `0x14003c34e` or `0x14003c6fa`. `0x14003c760` is the next
function. A null token zeros the record and returns 0. The length test is
`andl $-3` then `cmpl $8`, or `cmpl $6` on the raw length. Lengths 6, 8, 9,
10, and 11 enter the card loop. Any other length zeros the record and returns
1 at `0x14003c34e`. Each length that enters stores `length >> 1` at byte `+5`
(`movb %cl, 0x5(%rbx)` at `0x14003c37e`), so those five lengths store a count
of 3, 4, 4, 5, or 5, then reads two characters per card. The rank bytes are
`AKQJT98765432` (the qword `8765432` overlaps the trailing `87`) and the suit
bytes are `shdc`. `0x140308b48` returns a pointer into those bytes, or null. The
stored card is `rank_index * 4 + suit_index` (`leal (%rax,%rdi,4)` at
`0x14003c3ee`). A null pointer stores `0xff`. A card above 51, a repeated card,
or a stored count outside 3..5 jumps to `0x14003c32a`, which zeros the record
and returns 1. Success returns 0 and leaves the count at `+5`. `set_board` takes
return 0 to `reply_ok` (`0x1400f2bde`) and any other return to the bad-arg exit
(`0x1400f2b07`). A failed `set_board` leaves the count at 0. A successful one
leaves 3, 4, or 5. `add_line` therefore receives 0 until a parse has succeeded.
[assembly]

The same `add_line` handler creates the saved tree at `0x140340210`. After the
chip tokens, `0x1400c1f20` runs with the chip buffer, the token count, and the
buffer at `-0x50070(%rbp)`. A nonzero return is `reply_error` of that buffer and
the abort exit `0x1400f26da` (`0x1400f7340`). `0x1400c1f20`
(`ret` `0x1400c202b` and `0x1400c202e`) reads the ushort at
`0x140340200`. A zero word returns 0 and writes nothing.
Otherwise each int in the chip buffer is compared with that
word. Signed-greater (`jg` at `0x1400c1f48` and the same
sites through `0x1400c2004`) calls `0x1402f7410` with the
caller buffer, `edx = 0xa0`, the format at `0x140359c20`,
the failing chip still in `r9`, and that ushort at
`[rsp+0x20]`. The format is `a bet of %d chips is above the
effective stack %d (set_eff_stack: each player's chips in
the hand, set_pot's included)`. The callee is in the CRT
range and was not entered. `eax` is then 1. Every other
chip returns 0. `0x1400c2050` is the next function and was
not folded.
A 33rd token is `Line is too long (maybe you inserted very small or 0% raise)`
(`0x14035e4f0`). A chip above 65535 (`cmpl $0xffff; jg` at `0x1400f6b13`, so
65535 itself passes) is `Both stack sizes and the starting pot should be below
65535 (consider dividing stacks/pot by 10 or 100)` (`0x14035e288`). No tokens
and a zero `set_eff_stack` is the bad-arg exit. A failed chip parse is the same
exit.

If `0x140340210` is null, the handler compares the `set_pot` ushorts
(`cmpw` of `0x1403401d8` against `0x1403401da` at `0x1400f7323`). An IP value
below the OOP value is `set_pot: OOP has put in more than IP (OOP acts first
postflop)` (`0x14035ca90`) and aborts. Otherwise `alloc_node` (`0x1400523c0`)
is called with type 4, the `set_pot` pointer, and the board record
`0x1403401a0`. Type 4 sets child count 1, width `0x52e`, `+0x27` = 2, and a
null child list (`0x140052450`). The street is the board count byte. The
pointer is stored at `0x140340210` (`0x1400f736c`), `alloc_node_payload` is
called, and the handler joins the insert at `0x1400f6bef`. A type-4 node takes
the payload function's "any other type" return, so that call does not allocate.
If the pointer already exists, its street must equal the board count byte.
A mismatch is `the lines were added for a board of another street: clear_lines
and add them again` (`0x14035c2e0`) and aborts. The insert then runs on that
node. Return 0 is `reply_ok`. Return 4 is the same too-long sentence
`add_preflop_line` uses (`0x14035cad0`). Any other code goes through the
line-error table.

`add_line` (`0x140055820`) calls `0x1400552e0` only when `+0x10` is null and the
type is not 3 (`0x140055af0`), with `edx` equal to the street argument. The
only other call is the recursive one at `0x14005546f`. The function stores that
street, then branches on the type. Type 4 sets the child count to 1, allocates
one 8-byte slot, and allocates one 0x40-byte child. The child's `+0x20` is
`0x0200000000000000` (type 0, `+0x27` = 2). The same street is then written
onto that child and the type dispatch continues on it (`0x1400555ab`). No card
is stored. Type 2 increments the street, allocates one slot and one 0x40-byte
child with the same type-0 header, sets its own child count to 1, and re-enters
so the child receives `street + 1` (`addl $1, %esi` at `0x140055602`). That is
one child, not a 52-way deal. Type 0 or 1 allocates one 0x40-byte node whose
board is 0. Its type is 3 when the incoming limit equals the max of `+0x2e`
and `+0x30`. Otherwise it is 1 when those ushorts are equal and the parent type
is 0, and 2 in the other street-not-5 cases. Street 5 yields 1 for that equal
type-0 case and 3 otherwise. A second node, type 3, is added when a type-0
parent has `+0x2e < +0x30`, or a type-1 parent has `+0x30 < +0x2e`
(`jb` at `0x14005543d`, header `0x0203000000000000` at `0x140055780`). The
child array is 16 slots either way. A type above 4 prints
`INCORRECT NODE TYPE %d` (`0x1403578b4`) and `exit(1)`. The first flop
`add_line` therefore hangs one type-0 node, street 3, under the type-4 root.
A later type-2 node in this walk has one child on the next street. It does not
deal the flop. [assembly]

`add_preflop_line` forces street 0 on a node that already has children. The type-4
root takes that store: after it attaches its first child it jumps to `0x140055bed`
(`0x140056349`). A non-null child list whose type is above 4, when the
chip index is not the count, prints `INCORRECT NODE TYPE %d`
(`0x1403578b4`) and `exit(1)` (`0x1400563e3`). Type 4 on that path
replaces the node with child 0. A null child list whose type is above
4 does not print. It takes the create path.

The append helper is `insert_sized_child` (`0x140052ed0`). `add_line` calls it at
`0x140055abf` and `add_preflop_line` calls it at `0x140055e24`. The chip is `r8`.
The parent type must be 0 or 1 (`cmpl $1, %ecx; jne 0x140052ff0`); any other type
returns 5 and stores nothing. The unsigned max of `+0x2e` and `+0x30` must be
strictly below the chip (`cmpl %ebx, %r11d; setl` at `0x140052f11`). Return 0
stores the new node at `children[old count]`. The helper does not increment the
count. The caller does `addw $1, +0x28`.

A type-0 parent (`0x140053008`) allocates one 0x40-byte node. The qword at `+0x20`
is the bytes `00 00 00 00 00 00 01 02`, so the street is 0, the type is 1, and
`+0x27` is 2. The qword at `+0x2e` puts the chip's low 16 bits at `+0x2e`, the
parent's `+0x30` and `+0x32` next, and the chip's high 16 bits at `+0x34`.
`+0x10`, `+0x18`, and `+0x28` are 0. No card is stored.

A type-1 parent (`0x140052f35`) allocates one 0x40-byte node. The qword at `+0x20`
is the bytes `00 00 00 00 00 00 00 02`, so the street is 0, the type is 0, and
`+0x27` is 2. `+0x2e` is the parent's `+0x2e` and `+0x30` is the chip's low 16
bits (`movl %edx, 0x2e(%rax)` at `0x140052f9a`). `+0x36` is the chip's high 16
bits. `+0x32` and `+0x38` come from the parent. `+0x10`, `+0x18`, and `+0x28`
are 0. No card is stored.

The search reads `child + 0x2e + 2*type`, so a type-0 parent matches `+0x2e` and a
type-1 parent matches `+0x30`. A match reuses that child. The match and a
successful append both continue on that child with the chip index increased
by 1 (`addl $1, %esi` at `0x14005620c`). A type-3 node returns 4 when the
index is not the count, whether or not `+0x10` is null (`movl $4` at
`0x140055eb2`, `shll $2` at `0x140055e5c`).

When `+0x10` is null and the type is not 2, 3, or 4, the same visit allocates 16
child pointers (`movl $0x80` at `0x140055ee5`) and one child. `M` is the unsigned
max of `+0x2e` and `+0x30`. The ushort at `0xc0(%rsp)` is the limit when it is
nonzero. When it is zero, the limit is the int at `chip_buffer + 4*index - 4`
(`0x140055f2d`). The flag byte is `(index > 0) | (limit == M)` (`setg` at
`0x140055f3b`, `sete` at `0x140055f35`). `+0x2e < +0x30` yields type 1, or type 3
when the flag is set (`cmovel` at `0x140056368`). `+0x30 < +0x2e` yields type 0,
or type 3 when the flag is set. Equal ushorts yield type 3 when the flag is set,
otherwise 1 if the parent type is 0 and 0 if it is not (`cmovel` at `0x140055f6e`).
The new child's `+0x2e` and `+0x30` are both that max (`vmovd` at `0x140055fe5`).
`+0x32` and `+0x38` are the parent's. The dword at `+0x34` is 0. `+0x10`,
`+0x18`, and `+0x28` are 0.
The child street is 0 (`movw` of 0 to `+0x24` at `0x140056005`) and `+0x27` is 2.
A type-4 node with null children builds one child whose type is 1 when
`+0x30 < +0x2e` and 0 otherwise (`setb` at `0x140056238`), again with street 0.
Both paths jump to `0x140055bed` (`0x140056349`) without adding 1 to
the chip index. A type-4 node that already has children does the same
by replacing itself with child 0, whether or not the index equals the
count (`0x140055e72`, `0x14005641a`).

When the chip index is 0, the new child's count word is incremented
and a null `+0x10` allocates `0x80` bytes (`0x140056043`,
`0x140056389`). The `0x40`-byte node stored at that array's slot 0
has the bytes `00 00 00 00 00 00 03 02` at `+0x20` (`0x1400560cd`),
so its street is 0, its type is 3, and `+0x27` is 2. `+0x2e` and
`+0x30` are both `M`. `+0x32` and `+0x38` are the parent's, and the
dword at `+0x34` is 0. A nonzero index skips that node and still
runs the following compare. For a parent of type 0 or 1, that
compare builds one more sibling when `+0x2e` and `+0x30` differ
(`jae` at `0x1400560f2` is not taken). The sibling has the same
`+0x20` bytes, and `+0x2e`, `+0x30`, `+0x32`, `+0x34`, `+0x36`, and
`+0x38` are copied from the parent (`movq` at `0x1400561d0`). The
type-4 child copies those same six shorts (`movq` at `0x14005630c`,
`movw` at `0x1400562d0` and `0x1400562dd`).

A type-2 node is not created here. Type 2 is only an input: both the null-child
arm and the non-null arm return 0 and allocate nothing. The constant 2 stored at
`+0x27` is not the type.

Success is `xorl %eax, %eax` at `0x140055e80`. The caller takes 0 to `reply_ok`
(`0x1400f71de`). Return 4 is `Specified line is too long. Some actions were not
included in the tree.` (`0x14035cad0`). `cmpw $0xf` at `0x140055e03` takes `ja` only when the child-count ushort
is above 15, so a count of 15 still appends and the node can hold 16
children. The next miss returns 2 (`movl $2` at `0x14005639f`). A nonzero return from the helper becomes 5 (`movl $5` at
`0x1400563b6`). Returns other than 0 and 4 go through `0x14015e140`. Its eight
slots, from `0x140360340`, are `OK!`, `FAIL`, `Too many bet sizes.`, `Line ends
but the actions doesn't.`, `Line is too long.`, `Incorrect bet size.`,
`Incorrect node_id.`, and `Invalid tree.`. Returns 2, 4, and 5 do not roll back
nodes already linked.

`clone_schematic_node` (`rcx` destination, `rdx` schematic source) copies the street,
then switches on the destination type:

- Type 4 sets child count 1 (`movw` at `0x140057021`), allocates 8 bytes
  (`ecx = 8` at `0x14005701c`), and stores that pointer at destination
  `+0x10` (`movq` at `0x14005702a`). The one child is a separate `0x40`-byte
  node stored in that slot (`movq` at `0x14005713a`). Before the continue,
  that child's street word is 0, its own child-count word is 0, and its
  width is `0x52e` only when the source child's type byte is 4
  (`cmovel` at `0x1400570fa`, `movw` at `0x140057113`). The continue is
  `jmp 0x140056e04` with the destination equal to that new child and the
  source equal to schematic child 0.
- Type 0 or 1 copies the source child count and clones each child with a recursive call.
  A new child's width is `0x52e` only when the source child's type is 4. Otherwise the
  width is 0. Byte `+0x27` is set to 2.
- Type 3 and street 0 sets width `0xa9` (169). A non-zero street skips that store.
  Child count is cleared. Flags at `+0x18` are copied. A non-null source `+8` is cloned
  for `0x18` bytes.
- Type 2 and street 0 returns without children (`testl %ecx, %ecx` at `0x140056fa0`).
- Type 2 and any other street sets child count to `52 - street` and allocates that
  many children. Each shell is type 0 with street 0. The recursive call passes
  schematic child 0 for every index, so the entry copies that child's street and,
  because the shell type is 0, builds that child's actions. It does not deal another
  chance, and it does not store the loop index.
- Any other type `puts` `INCORRET NODE TYPE` (`0x1403578cc`) and `exit(1)`.

`clone_schematic` in `crates/hiros-cli/src/preflop.rs` is this copy. [assembly]

`expand_node` returns at `0x1400536ad`. `0x140053950` is the next function. Type 2
sets child count to `52 - street` (`movl $0x34` minus the street at `0x140053360`).
Each child is a recursive call whose 4th argument is `street + 1` (`leal 1(%rsi)`
saved at `0x3c(%rsp)`, reloaded into `r9` at `0x140053436`). The child is type 0:
`movabsq $0x0200000000000000` stored at `+0x20` makes `+0x26` 0 and `+0x27` 2. There
is no test that turns street 0, 1, or 2 into another chance, and no card is stored.
`+0x20` through `+0x24` are 0. The chip ushorts are copied from the parent. The loop
index is only the slot. The recursive entry therefore takes the decision arm at
`street + 1`. A decision's own recursive call keeps the same street
(`movl %esi, %r9d` at `0x14005362c`).

That arm runs only for a parent type of 0 or 1. The child type stored at `+0x26`
(`movb %r15b, 0x26(%rax)` at `0x14005359c`) is 1, 2, or 3. `%cx` is `uint16` at
`+0x2e` and `%r11w` is `uint16` at `+0x30`. `cmovael` at `0x140053524` leaves
`max` of those two in `%r15d`. If that max equals the `int32` at `rdx + 4*r8 - 4`
(`cmpl` at `0x140053532`, `je 0x140053822`), the type is 3. Street and the parent
type are not read for that match. The one external caller copies the 16 bytes at
`0x14035f8f0` (`vmovdqa` at `0x1400f3e08`) and passes `r8 = 4`, so the compared
dword is the fourth: 30, 100, 300, 900 are the four dwords, and this caller tests
900. Recursive calls keep that `r8`. If the max does not equal that dword, street 5
(`cmpl $5, %esi` at `0x14005353d`, `je 0x140053540`) yields 3, except equal ushorts
and parent type 0 yield 1 (`cmpb $1` / `sbbl` / `leal 3(%r10), %r15d` at
`0x140053920`). Street 5 does not yield 2. Any other street, including 0 and 1,
yields 2 (`movl $2, %r15d` at `0x140053546`), except equal ushorts and parent type
0 yield 1 (`sbbb $-1, %r15b` at `0x14005355c` after `cmpb $1, 0x26(%rbx)`). Equal
ushorts and parent type 1 stay 2. Unequal ushorts stay 2 for either parent. A
street-0 or street-1 decision can therefore create a type-2 child, and the
recursive call keeps that street, so the chance arm then runs at street 0 or 1.
The only caller outside this function is still `set_zero_reach_resolve`
(`0x14035bfd7` at `0x1400f3961`), which passes 3 (`movl $3, %r9d` at `0x1400f3e13`).
A bad type `puts` `INCORRECT NODE TYPE` (`0x1403578a0`) and `exit(1)`.

After the first child is stored, `cmpl $1` / `adcq` selects the other of
`{+0x2e, +0x30}` and `jb 0x140053830` when `uint16` at `+0x2e + 2*parent_type` is
below that other ushort. The taken path allocates a second 0x40-byte node and adds
2 to the child count (`addl $2, %edi` at `0x14005383b`); the other path adds 1
(`0x14005360d`). The second node's qword at `+0x20` is `0x0203000000000000`
(`movabsq` at `0x1400538ad`), so its type is 3, its street is 0, and `+0x27` is 2.
That store does not change the first child's type. The second node's
ushort at `+0x2e` through `+0x34` and the ushorts at `+0x36` and
`+0x38` are copied from the parent (`movq` at `0x140053907`, `movw`
at `0x1400538cb` and `0x14005390b`). `+0x2c` and `+0x3e` are 0.
`+0x3a` and `+0x3c` stay 0. `xmm6` was cleared at `0x140053332`,
and the `jb` at `0x140053607` reaches this store before the
epilogue reloads `xmm6`.

Street 0 on a built root is the `step_done` input. It is the schematic byte, copied
by `clone_schematic_node`. `build_preflop_tree` still calls `0x140054e50`,
`sort_tree_actions`, and `0x140029d90` after that clone. The sort and the strategy
walk are reduced under Payload size. `0x140054e50` runs through `0x1400552e0`
and does not write a street or a card. `0x1400542e0` returns at `0x140054365`.
It does not store a street, a card, a type, or a width, and it does not allocate a
child. Type 4 ORs `r9` into `+0x18` (`0x140054378`) and, when `r8d` is nonzero,
ORs bit `0x20` (`0x140054397`). A null `+0x08` allocates `0x3c` bytes on type 4
(`0x140054640`) and `0x5338` bytes on type 2 (`0x140054660`), the second of those
before the street test. Type 2 with street 0 returns after that allocation
(`je 0x140054355` at `0x1400543eb`). Type 0 or 1 with a null payload ORs `r9` into
`+0x18` and clears bit `0x2000` when the street is 0. Removing a child decrements
`+0x28` and slides the pointer array through `0x140053950`. Type 3 jumps to
`0x140033dd0`. That tail returns immediately when `+0x08` is already set. When it
is null, the tail allocates `0x18` bytes and writes three floats. With
`packed = uint16(+0x32) + (uint16(+0x38) << 16)`, offset `+0x00` is
`float(uint16(+0x30) + packed)` and both `+0x04` and `+0x08` are
`float(uint16(+0x2e) + packed)` (`vmovlps` at `0x140033e3c`, `vmovss` at
`0x140033e40`). Bytes `+0x0c` through `+0x17` are left unwritten. Type 4 then
jumps to `fill_strategy_walk`.

`fill_strategy_walk` (`0x1400518d0`) stores nothing on the node and allocates no
child. Type 0 or 1 walks each child, then calls `0x140141b90` with the node in
`rdx`. Type 4 follows child 0. Type 3 and any type above 4 return. Type 2 with
street 0 returns. Type 2 with street 3 calls `0x1402ca500` on the callback at
`0x1400521e0`, which slices the children already present and runs the same walk.
Any other nonzero street recurses on those children. No card is written.

`apply_board` (`0x140054990`) copies the caller's 6-byte record onto the node
before the type test, so the street moves as the high byte of the word at `+0x24`.
Type 0, 1, or 3 sets the width to `0x52e` minus the return of `0x14000b500` and,
when the child count is nonzero, calls itself on each child with the same record.
Type 4 does that width store and calls itself on child 0 only. Type 2 sets the
width to `0x52e`. Street 0 sets the record's count byte to 1 and starts the card
probe (`movl $1, %r12d` at `0x140054dc7`). A nonzero street copies `street` bytes
and sets the count byte to `street + 1`. `board_contains_card` (`0x1400264c0`) is called with the card in `edx` and the
6-byte record in `rcx`. It returns 1 when that card equals one of the first
`byte 5` cards, and 0 otherwise (`movl $1` at `0x140026520`, `xorl %eax, %eax`
at `0x140026518`). A count of 0 returns 0 without a compare. A zero return
writes that card at `board[street]` and calls `apply_board` on the next existing
child (`movb %r12b, 0x5a(%rsp,%rsi)` at `0x140054bf6`). A nonzero return tries
the next card. The probe stops once the card index reaches `0x2e`
(`cmpl $0x2e, %esi` at `0x140054bb2`). This arm does not allocate a child.
`0x14000b500` returns 0 when byte 5 of its record is not 5
(`cmpb` / `ret` at `0x14000b500`). When that byte is 5 it orders
bytes 3 and 4 into `river_slot` and returns the dword at
`[0x140389708 + 0x2b18 + 4 * slot]` (`movl` at `0x14000b53f`).
That global is null, so a 5-card record faults. A record whose
count byte is 1, which is what street 0 writes above, takes the
zero return, and the width store is `0x52e`.

`deal_indexed_child` (`0x140057310`) has no `E8` or `E9` caller. Its address is
taken at `0x140057e34` and `0x1400589b6`. `rcx` points at a block. `+0x00` is the
parent node, `+0x18` is the `clone_schematic_node` source, and `+0x20` is an int
array. For each index bounded by the dwords at `0x60(%rsp)` and `0x64(%rsp)`
across the unread call `0x1402c7130`, it allocates a 0x40-byte node, stores the
bytes `00 00 00 00 00 00 00 02` at `+0x20` (type 0, street 0, `+0x27` = 2), copies
the parent's chip ushorts, and clones from `+0x18`. It then writes
`array[index]`'s low byte at `board[parent street]` and stores `parent street + 1`
at byte 5 (`movb %r13b, 0x6a(%rsp,%rcx)` at `0x1400574e4`, `movb %bpl, 0x6f(%rsp)`
at `0x1400574ef`). `apply_board` installs that record, so `+0x26` stays 0 and
`+0x27` stays 2. The node is stored at `parent.children[index]`. The child-pointer
array is not allocated here. The two `leaq` instructions are at `0x140057e33`
and `0x1400589b5`. The first is in `0x140057c30`. The second is in
`0x140058040`. Both are type-2 arms (`cmpb $0x2` / `je` at `0x140057c70` and
`0x14005819f`). In `0x140057c30` the deal also requires flag bit `0x4`
(`andl $0x4` / `jne` at `0x140057d1f`), a return above `0x3f` from the unread
`0x1402c6d00`, street byte 3 (`cmpb $0x3, 0x25(%rbx)` at `0x140057dbf`), and a
zero return from the unread `0x1402ca7a0`. `0x140058040` has the same street
compare at `0x140058347` and again at `0x14005893b`. The callback record's
`+0x00` is that type-2 node, `+0x18` is its old child 0, `+0x20` is the int
buffer, `+0x28` is bit `0x20` of the incoming context's `+0x18`, and `+0x2c`
is the child-count word. After the callback, `0x140053950` runs on that old
child 0. `build_preflop_tree`'s success arm does not call either walk.

`collect_missing_cards` (`0x140050b80`) is what fills the int buffer. It frees
the old `+0x10`, allocates `(0x34 - street) * 8` bytes there, and sets the
width to `0x52e` (`movw` at `0x140050bca`). A null `+0x08` allocates `0x5338`
bytes, stores that pointer, and rejoins (`0x140050f9f`). `edx == 0` appends a
card when `board_contains_card` returns 0. `edx != 0` calls `0x140120bf0`, then keeps a card only when that probe
returns 0 and the dword at `+0x08 + 0x52e4 + 16 * suit` is not `-1`.
`suit` is `card_suit` (`0x1400ba660`). For a card id in `0..51` that is
`id & 3`, the suit (`As` is 0). The signed path is C's toward-zero `% 4`,
which these ids do not take. The four dwords are the first dword of each
16-byte record in the `0x5338` block. `0x140120bf0` zeros those `0x40`
bytes, copies the 6-byte board, and calls `suits_match` (`0x140120a10`).
`rcx` is the board, `edx` is suit A, and `r8d` is suit B. The function
saves the count byte, stores 3, calls `0x1400ba840`, and restores the
count. Count 0 compares two zeroed five-dword lists and returns 1. Each
later card whose suit is A is appended to the list at `0x20(%rsp)`, and
each card whose suit is B is appended to the list at `0x40(%rsp)`. The
stored rank is `card_rank` (`0x1400ba640`) plus 2. For an id in `0..51`,
`card_rank` is `12 - (id >> 2)`, so the stored value is `14 - (id >> 2)`:
an ace stores 14 and a deuce stores 2. A negative id takes arithmetic
`>> 2` of `id + 3` inside that same `12 -` formula. These callers pass
`0..51`. After the third card, a count still above 3 stores the dword
`1` in both lists before the turn card (`movl` at `0x140120adc` and
`0x140120ae4`). The return is 1 when all five dwords match. Any difference
in the first four returns 0 (`xorl %eax, %eax` at `0x140120be0`); the
fifth dwords are compared only after those four match (`sete` at
`0x140120b74`). `0x140120bf0` calls the pairs `(0,1)`, `(0,2)`, and
`(0,3)`. The return of `(0,1)` is the slot written by `(0,2)`, and a hit
there advances the slot before `(0,3)`. A return of 1 on those three
writes the suit number into that slot and the qword `-1, 0` at `+0x10`,
`+0x20`, or `+0x30` (`movq` at `0x140120c52`, `0x140120d04`,
`0x140120ccd`). The `-1` is a `movl` to a 32-bit register, so the high
dword stays 0. Those low dwords are the suit-1, suit-2, and suit-3 slots
this filter reads, and they are the same groups `iso_profile` prints.
The suit-0 dword is stored as 1, 2, or 3. Count 0 makes the first three
pairs return 1, which is the empty profile `1 2 3 0` and three
`-1 0 0 0` rows. When the dword at `+0x10` is still 0 the function also
calls `(1,2)` and `(1,3)`, and a hit stores `movabsq $0x1ffffffff`
(`-1, 1`) at `+0x20` or `+0x30`. When the dword at `+0x20` is still 0 it
calls `(2,3)`, and a hit stores `movabsq $0x2ffffffff` (`-1, 2`) at
`+0x30` and writes 3 at `+0x20`. `0x140120bf0` returns at `0x140120deb`.
`order_board_ranks` (`0x1400ba840`) returns at once when the count is 0 or
1. For a count of 2, 3, 4, or 5 it orders those cards by `-(byte >> 2)`,
highest rank first, and a tie keeps the earlier card. The two-card swap is
the `movw` at `0x1400bab93`. The function returns at `0x1400baaa9`. Its
only caller is `suits_match`, which has forced the count to 3, so only the
flop moves. A count above 5 compares `-(count >> 2)` as a key (`shrl` at
`0x1400ba9d0`). Both arms
probe ids 0 through 51. The loop stops after the pass
whose second id is `0x30`, and that pass includes 47 through 51. The accepted
count is stored at `+0x28` (`movw %si, 0x28(%rbx)` at `0x140050d3b`). On the
deal path the street is already 3, so the pointer array is 49 slots, while
`+0x28` is the number of ids kept. The `edx` passed in is the context bit
above, so either arm can run. This is a turn deal on a node that already has
three cards. It is not the preflop build.

`0x140057950` is the exit when that deal does not run. The call at
`0x140057e93` runs when the street is not 3, and again when `0x1402ca7a0`
returns nonzero. `0x140058363` is the same pair of misses in `0x140058040`.
The function allocates one `0x40`-byte node and copies the source type into
`+0x26`. The width at `+0x2a` is `0x52e` only when that type is 4 (`cmovel`
at `0x140057a2f`); any other type stores 0. `+0x27` is 2 and `+0x28` is 1.
`+0x18`, `+0x08`, and `+0x00` are 0. The qword at `+0x2e` is the source
ushorts `+0x2e`, `+0x30`, `+0x32`, `+0x34` in that order, and `+0x36` and
`+0x38` are copied. `+0x3a` through `+0x3e` stay 0. The board dword and the
word at `+0x24` are copied from the source (`movl` at `0x140057a62`, `movw`
at `0x140057a6f`). One 8-byte slot receives the source's old child 0, and
the source's child-pointer array is freed (`0x140147f80`).
`clone_schematic_node` is then called with the source as the destination and
this temporary as the schematic. `apply_board` runs on the source with the
source's own `+0x20`. The temporary is tail-freed by `0x140053950`. For a
type-2 node whose street is not 3, that free walks each child, and these
call sites have just rejected street 3, so the temporary's one child (the
old child 0) is freed with it. The new children come from
`clone_schematic_node`, which allocates `52 - street` of them only when the
destination is type 2 and the street is not 0. `0x140057950` itself does
not allocate that array.

The only immediate store of type 2 is `force_chance` (`0x140052900`): free the
old `+0x08`, `movb $2, 0x26(%rbx)`, clear `+0x18`, and allocate `0x5338` bytes at
`+0x08`. It does not write a street or a card. Its only caller is
`add_schematic_tree` at `0x1400fff8f`. The command requires the node in
`0x140340210` to have street 3. Any other street is the same other-street
sentence as `build_tree` (`0x1400f5095`, `0x14035c2e0`). The path node
(`0x14002df60`) must be type 3 and street 0, with `+0x2e == +0x30`, and those
ushorts must match the street-3 node's `+0x2e`, `+0x30`, and `+0x32`. A pot
mismatch is `the lines' set_pot differs from this preflop end's pot`
(`0x14035dd50`, `0x140101e17`). The matching path reaches `0x1400fff82` with
`ecx` holding the street-3 node's `+0x2e`, which equals the path node's
`+0x30`, and the call runs. The path node becomes type 2, receives one child
(that street-3 node), and gets flag bit `0x100`. `0x140340210` is cleared. A
path node that is already type 2, street 0, with that flag set, takes
`0x140101dce` instead: `0x140053950` runs on the old child 0, the current
`0x140340210` node is stored in that slot, the saved pointer is cleared, and
the reply is `ok!`. A type other than 2 or 3, or a street other than 0, is
`needs a preflop end where the betting closed with a call` (`0x14035dd88`).
A null `0x140340210` is `no postflop lines to add (add_line first)`
(`0x14035dd20`).

`add_schematic_tree` (`0x1400ffe31`) is installed for those rejects. A missing tree is `missing/incorrect tree` before the token. A running solver is the running error. A missing token is `incorrect or missing argument`. A path count of `-1` or a null node is `incorrect path`. A null schematic aborts with the sentence above. A schematic street other than 3 aborts at `0x1400f5095` with `the lines were added for a board of another street: clear_lines and add them again`. A street of 3 on a hiros node aborts with `needs a preflop end where the betting closed with a call` (`0x14035dd88`). The pot compare at `0x1400fffdf` and the attach at `0x1400fff8f` are not installed. The name stays out of help. Test: `session::tests::add_schematic_tree_rejects_until_a_preflop_end`. [assembly]

`add_preflop_line` still never builds a type-2 node, and the
clone of a type-2 node at street 0 still returns with no children. The
type-2 node this insert builds under the saved tree has one child, so attaching
it still does not deal 52 cards. `go` on a street-0 root takes
`step_done`.
The clone
leaves an ordinary decision width at 0. `0x140054e50`, which the success
arm calls after the clone, stores width `0xa9` on a street-0 node that is
not type 4. The session stores that clone. `go` runs the street-0 walk
under the zero-tail model below, and only when the checked count is not a
positive multiple of 25. `set_board` stays 3 to 5 cards. `Game::iterate` stays the public
DCFR schedule.

The success arm after the asymmetry check does call the clone. Return 0 from
`ranges_match_class` at `0x1400f5cb1` calls `reply_error` with `rdx` at
`0x14035e5a0` and `rcx = r12`, then `jmp 0x1400f26d8`. Return nonzero is
`0x1400f5ce5`. Its `edx` is the dword at `0x140346078`. Nothing in this
arm writes that dword. `small_strats` (`0x14035c049`, match at
`0x1400f3a88`) does. `on` stores 1 (`0x1400f5333`), `off` stores 2
(`0x1400f4517`), and `auto` stores 0 (`0x1400f44b7`). Each of those
three jumps to `0x1400f2bde`. Another token jumps to `0x1400f30c7`.
A null token jumps to `0x1400f2b07`. That block is `reply_error` of
`incorrect or missing argument` (`0x14035e266`) and `jmp 0x1400f26da`.
`0x1400f30c7` clears `ebx` and jumps to the same block. `0x1400f2bde` is
`reply_ok` and `jmp 0x1400f26f1`. The three stores do not read another token. `rcx` is `rbp-0x928b0`. The dword there and the
word at `+4` (`rbp-0x928ac`) are stored as 0 before the call, so byte
`+5` is 0. `r8` is `0x140346070`. The call is `0x14003c280`. After it
returns, `alloc_node` (`0x1400523c0`) gets type 4, `rdx` at `0x1403401d8`,
and `r8` at `rbp-0x50070`, whose dword and following word were just stored
as 0. The returned node is stored over `current_tree`. The `set_eff_stack`
ushort at `0x140340200` is copied into `0x140479940`, then `0x14013d110`,
`0x14013cb70`, `clone_schematic_node` of `0x140340218`, `0x140054e50` with
`edx = 1` and `r8` reloaded from `0x140346070`, `0x14002ef20`, `0x140029d90`,
and `reply_ok`.
The `0x14013cb70` call at `0x1400f5d7c` passes `rdx = 0x14033d830`
(`0x14033ece8 - 0x14b8`) and `r8 = 0x14033ece8`. `reply_ok` is
`0x1401e9020` with `rcx = r12`, then `jmp 0x1400f26f1` at `0x1400f5dcf`.
`alloc_node` writes the type byte, copies nine ushorts from its second argument to
`+0x2e`, and copies a 6-byte record to `+0x20`. This call passes type 4, the
`set_pot` ushorts, and a zeroed record, so `+0x25` is 0 before the clone runs.
Type 4 also sets child count 1 and width `0x52e`. `0x14003c280` loads the qword
through `r8` and stores it back through `r8`. `edx == 1` sets bit `0x2000`.
`edx == 2` clears it. `edx == 0` sets it, then `cmovneq` keeps the cleared
copy when byte `+5` of `rcx` is nonzero. Any other `edx` passes
`Wrong argument in ss_flag!` (`0x14035722b`) to `0x140308a50` and calls
`0x140308af0` with `ecx = 0`. The success arm stores through `0x140346070`.
`0x140054e50` ORs that qword onto the
type-4 root at `+0x18` (`0x140054f04`), calls `0x1400542e0` on child 0
with that same `r12` as `r9` (`movq` at `0x140054efe`) and the incoming
`edx` as `r8d`, and, when
`+0x8` is null, allocates `0x3c` bytes there (`0x1400551a0`). That
`edx = 1` is the `movl` at `0x1400f5d9b` in this same preflop arm, and
the call is `0x1400f5da7`. `edi != 0` then executes `orq $0x20, 0x18(%rbx)` at
`0x140054f1f` and calls `0x1400518d0`. That `orq` sets bit 5 of the flag
qword. The selector for `0x1400976e0` / `0x1400a70d0` is bit `0x20` of byte
`+0x19`, which is bit 13 (`0x2000`), so this store does not select those
bodies. When the type is below 3 and not 2 and `*(node)` is 0, `je` at
`0x140054ea1` enters `0x1400550e0`. That arm ORs `r12` into the old
`+0x18`, clears bit `0x2000` with `andb $-0x21, %ah`, and the `cmovneq`
at `0x1400550f8` keeps the uncleared OR when `+0x25` is nonzero. The
store is `movq %rax, 0x18(%rbx)` at `0x1400550fc`. A nonzero dword at
`0x140395124` skips `alloc_node_payload`. A zero dword calls it on this
node. Both exits jump to `0x140054ea7`, which then walks the children
already stored at `+0x10`, bounded by `+0x28`. Type 3 calls
`0x140033dd0` at `0x140054f43` and jumps to the epilogue. That tail's
three floats are the ones already recorded above. A type-2 node whose street is not 0 and whose incoming
`edx` is 0 jumps to `0x140055120`. That block saves `0x140395124`,
stores 1 there, or bit 2 of `+0x18` when `0x140395124` was 0 and
`0x140395120` is nonzero, calls `0x1400542e0` on each existing child,
restores the saved dword, and jumps to the epilogue. This preflop
call passes `edx = 1`, so that block is not the call at
`0x1400f5da7`. The build root is type 4, so it also does not take
the type-2 arm at `0x140054f50` (`je` at `0x140054e97` when the
type byte is 2). On that arm a null payload allocates `0x5338`
and rejoins (`0x1400551c0`). Street 0 returns at `0x140054f61`.
Incoming `edi == 0` jumps to the child walk above. Nonzero `edi`
sets `rcx` to `payload+0x52e4` before the flag test. When
`0x140395120` is nonzero and bit 2 of `+0x18` is set, `0x140055250`
copies the dword at `+0x20` and the word at `+0x24` to `rsp+0x40`,
calls `0x140120bf0` with that `rcx` still live, loads the child
count, and jumps to `0x140055125`. It does not test the suit
dwords. The other arm copies the same six bytes, calls
`0x140120bf0`, and walks the child pointers from the last index
down. The card byte is `child+0x20+street`, where street is the
type-2 node's `+0x25`. `card_suit` (`0x1400ba660`) of that byte
selects the dword at `payload+0x52e4+16*suit`. A value of `-1`
frees that child (`0x140053950`) and, when the index is below
`count-1`, slides the later pointers down one slot
(`0x140308b40`), then stores `count-1` at `+0x28`. The three
sites are `0x140055086`, `0x1400551e0` (the pointer at
`array+r14-8`), and `0x140055280`. Any other dword keeps the
child. A child count of 0, after that `0x140120bf0`, jumps to
`0x140055274`, reloads `0x140395124`, and joins the restore at
`0x14005516c` with no child call. After the downward walk the
arm joins `0x140055120`. No street and no card is stored. This
arm does not allocate 52 children. `0x1400552e0` is the next
function (`subq $0xa8`) and this arm does not fall into it.
The only direct branches to that entry are the calls at
`0x14005546f` and `0x140055af0`. No rip-relative `lea` of it
was found. The body is the `add_line` paragraph above, re-read
from `0x1400552e0` through the `exit(1)` at `0x14005580c`. A type-2 node
whose street is 0 returns at `0x140054f61` without walking children. A null `+0x8`
on that arm allocates `0x5338` bytes first (`0x1400551c0`). The only `ret` is
`0x140054ee6`. `0x14013d110` is `alloc_node_payload`. `0x14002ef20` is
`sort_tree_actions`. `0x140029d90` loads a strategy and walks.
The file qword at `0x140346070` is 0, and the dword at `0x140346078` is 0.
`0x14003c280` with that zero `edx` and a zero byte at `rcx+5` sets bit
`0x2000` and leaves every algorithm bit clear. `alloc_node` stores 0 at
`+0x18` (`0x14005242e`) before `0x140054f04` ORs that qword into the
type-4 root. The `orq $0x20` at `0x140054f1f` runs after `0x1400542e0`
on child 0, so the decision does not receive it. That callee clears bit
`0x2000` when the street byte is 0. `0x140141b90` therefore takes
`0x14013df40` on the decision, not `v4_small_equal`. `0x140161720` is
not in this arm. [assembly]

## Payload size [assembly]

`alloc_node_payload` (`0x14013d110`) writes the pointer at node `+0` and returns at
`0x14013d1dc`. It does not read `rdx`. A node that is not type 4 and whose street
is 0 gets width `0xa9` first (`0x14013d12a`). Type 0 or 1 with child count 1 stores
a null pointer and does not allocate (`0x14013d1d0`). Type 0 or 1 with bit `0x20`
of `+0x19` set calls `0x1401487f0` with element size 2 (`0x14013d15c`), so the byte
count is `payload_count * 2`. That thunk tail-jumps to `0x140148510` and keeps
`r8d`. Every other allocation goes through `0x140148440`
with element size 4 (`ecx` count, product passed to `0x140148260`). Type `0xc`
uses `byte(+0x27) * 169` as that count. Any other type returns after the possible
width store.

`payload_count` (`0x140131240`) for a type 0 or 1 node:

- Flag `0x80000000` jumps to `0x140188120`. `edx` is the child count and `ecx` is
  the width. The result is `v4_small_count` in `pio_mem.rs`: 0 when `n <= 1`,
  otherwise `(i2 + width + 1) / 2 + 1 + 2 * (i1 >> 2) + 2 * ((i2 + 1) >> 1)` with
  `i2 = (n - 1) * width` and `i1 = width + 3` (or `width + 6` when that sum is
  negative). The `ret` is `0x140188166`.
- Flag `0x40000000` jumps to `0x140197ff0`. The result is `width * (1 + 3 * (n - 1))`,
  and 0 when `n < 2` (`cmpl $2, %ecx; cmovll` at `0x140198002`). That is
  `v4_large_count`.
- Flag `0x8000` and more than one child, with bit `0x2000` clear: `(2 * n - 1) * width`.
  That is the pio_cfr row count. The `addl %edx, %eax` is at `0x140131348`.
  With bit `0x2000` set the same arm does not take that jump (`0x140131302`).
  It returns `align16((n - 1) * width) + align16(2 * n * width)` halfword
  slots (`0x140131304` through `0x14013134a`). The first
  `align16(2 * n * width)` slots are the `n * width` regret floats padded
  to 32 bytes. The strategy halfwords start at that boundary.
- No algorithm flag, bit `0x2000` clear: `(n - 1) * width` (`0x140131293`). One child
  returns 0, and the caller stores a null pointer instead (`0x14013d1d0`).
- Bit `0x2000` rounds that count up to a multiple of 16 (`0x1401312b4`).
- Bit 33 (`btq $0x21`, value `0x200000000`) returns `n * width`.

Type 4 returns the constant `0xa5c` (2652), which is `2 * 1326`. The allocation is
`0x2970` bytes, two blocks of `0x14b8`. Type `0xc` returns `byte(+0x27) * 169`. Any
other type returns 0.

`payload_byte_count` (`0x140133e40`) is that length in bytes. Type 4 returns
`0x2970`. Type `0xc` returns `4 * 169 * byte(+0x27)`. Types 2 and 3, and any
other type above 4, return 0. Type 0 or 1 calls `payload_count`. A child
count of 1 then returns 0. Bit 33 (`btq $0x21`, value `0x200000000`) returns
the ushort at `+0x3e` instead. Otherwise the return is `4 *` the count, or
`2 *` the count when flag bit 13 is set. Bit 30 calls `0x140197ff0` and bit
31 calls `0x140188120`, then a type byte that is still 0 or 1 does not
return those results. [assembly]

`node_byte_size` (`0x14013d4a0`) is the byte count beside that float count.
`rcx` is the node, `edx` is the width, and `r8` is the flag qword. A type 0
or 1 node with no children returns `0x50`, and one child returns `0x70`.
More than one child, with bit 33 of `r8` clear, adds `4 * (n - 1) * width`
to the pointer block `(8 * n + 0x6f) & ~0xf` when none of `0x8000`,
`0x40000000`, and `0x80000000` is set. Flag `0x8000` adds
`4 * (2 * n - 1) * width`. Flag `0x40000000` adds four times the
`v4_large_count` from `0x140197ff0`, and flag `0x80000000` adds four times
the `v4_small_count` from `0x140188120`. The addend goes through the
`+ 0x1f` alignment at `0x14013d4f9`. Width 1081 and two actions produce
the 4464, 13104, 17424, and 10960 byte nodes. Bit 33 set (`btq $0x21`)
ignores the width and adds the ushort at `+0x3e` when that word is
nonzero. Type 2 with children returns `0x5338 + 0x88 + ((8 * n - 1) & ~0xf)`.
Type 3 with children returns `0x18 + 0x88 +` that same term. No children
returns `(base + 0x6f) & ~0xf`: `0x53a0` for type 2 and `0x80` for type 3.
The bases are the qwords at `0x14035fd40` (`0x5338`, `0x18`, `0x3c`).
Type 4 with children returns `(8 * n + 0x6f) & ~0xf + 0x2970 + 0x60`, and
with none returns `0x2a20`. A type above 4 returns the pointer block, or
`0x50` when it has no children.

`0x1400542e0` reaches the store at `0x1400545a4` only when the type byte is
below 3, not 2, and `*(node)` is 0 (`je` at `0x14005431d`). `rsi` there is the
incoming `r9` (`movq` at `0x140054303`). The block ORs that `r9` into the qword
at `+0x18`, then `andb $-0x21, %ah` at `0x140054599` clears bit `0x2000`.
`cmovneq` at `0x1400545a0` keeps the uncleared OR when street byte `+0x25` is
not 0, and `movq` at `0x1400545a4` stores the result. This function does not
load `0x140346070`. When dword `0x140395124` is 0 it calls `alloc_node_payload`
at `0x1400545b1` and then joins the child walk at `0x140054323`. A nonzero
dword skips that call and takes the same walk. `alloc_node_payload`, for a node
that is not type 4 and whose street is 0, stores width `0xa9` (`0x14013d12a`).
A type-4 root skips that store. The preflop root therefore keeps width 1326 and
gets the 2652-float payload. A street-0 decision reached from `0x1400545b1`
gets width 169 and `(n - 1) * 169` floats when no algorithm bit is set. Type
above 3 that is not 4 returns at `0x140054355`. Type 4 ORs the same incoming
`r9` into `+0x18` at `0x140054378` with no bit-`0x2000` clear, then calls
itself on child 0 (`movq (%rdx), %rcx` at `0x14005437c`, with `rdx` loaded
from `+0x10`).

`sort_tree_actions` (`0x14002ef20`) returns at `0x14002f06f`. Type below 2 calls
`sort_actions` (`0x14002ec30`) and then recurses on every child. Type 2 recurses
and does not sort. Type 4 replaces the node with child 0 and dispatches that child.
Any other type returns. The function itself stores nothing on the node.
`sort_actions` swaps two child pointers so the larger `uint16(+0x2e) + uint16(+0x30)`
moves earlier (`cmovg` at `0x14002ecff`, stores at `0x14002eeb3` and `0x14002eeb7`).
It does not write the street or the width.

`0x140029d90` calls the strategy load `0x14013b4f0` into a stack buffer of 1326
qwords and does not fill that buffer itself. Its only node store is on type 4:
`andq $-9, +0x18` clears bit 3. A decision then calls `0x140141b90`. A child is
`0x140029620`. The function returns at `0x140029e35` or, for type 4, `0x140029eff`.
On a type-4 root the dword at `*(0x1403700b0)` is passed as `r8d` when it is
nonzero (`0x140029ea5` otherwise uses the street byte), and `0x140029620` is
called on each child. `0x140029620` returns at `0x1400296a3`. Type 0 or 1 calls
`0x140141b90` on that node and then recurses on every child. Type 3, and any
type above 4, returns with no store. Type 4 recurses on every child and then
clears bit 3 of `+0x18`. The preflop decision is therefore filled by the
street-0 init before `go`. Its count-1 call child takes the init's count test
and stores nothing. Its type-3 fold stores nothing. The next function begins
at `0x1400297b0` and was not folded. [assembly]

`dispatch_strategy_layout` (`0x140141b90`) reads the flags at `rdx+0x18` and only dispatches. Bit `0x8000` goes to `0x140141050`.
Bit `0x40000000` goes to `0x1401977f0`. Bit `0x80000000` goes to `v4_small_equal`
(`0x140186200`). Anything else goes to `0x14013df40`, which divides `1.0`
(`0x14035fd98`) by the child count and by `child count - 1` (`0x14013e01b`,
`0x14013e01f`). Those quotients are `xmm5 = 1 / n` and `xmm2 = 1 / (n - 1)`
when bits `0x81` of `+0x18` are clear and bit `0x4000` is clear. Street 0
branches at `0x14013e042`. A child count of at most 1 leaves at
`0x14013e4e4` without a store in this window. A greater count calls
`0x1400295e0`. That returns 0 when the type byte is above 1. For type 0
or 1 it returns 1 only when the last child's ushort at `+0x2e + 2 * type`
is strictly below the ushort at `+0x2e + 2 * (type xor 1)`. Type 1 skips
the test (`cmpl $1, %r13d` at `0x14013e538`). The continuing arm writes actions `0 .. n-2` of that stack buffer.
Hand 0 of each row is `1 / (n - 1)` and hands `1 .. width-1` are
`1 / n`. The row stride is `0x52e` floats. The copy into the payload
and the street-5 arm are recorded with the flag-0 init below.
Street 5 with more than one child branches at `0x14013e039`.

`v4_small_equal` returns at `0x1401864d3` with no write when the child count is
0 or 1. Otherwise it clears a slice of the payload at `+0` through `memset`
(`0x1403088b8`) and stores one 0 dword past that slice. With
`n = (child count - 1) * width`, the slice starts at index
`((n + 1) & ~1) + 2 * ((width + 3) >> 2)` and covers `(width + 1 + n) >> 1`
dwords. Bit 0 of `+0x18` returns after that clear. A zero width computes the u16
and does not store it. The u16 is `0xffff` when `1 / actions >= 0.5`, which is
two actions (`jae` at `0x1401862d7`, `edx` loaded as `0xffffffff`). Otherwise it
is `trunc(sqrt(2 / actions) * 65535 + 0.5)` (`vcvttss2si` at `0x1401862f1`). The
floats are `1.0` at `0x140360d00`, `0.5` at `0x140360ce0`, and `65535.0` at
`0x140360d50`. With `H = (n + 1) >> 1` and `Q = (width + 3) >> 2`, a written
lane `L` stores byte 0 at `payload + 4*H + L` and at
`payload + 4*(Q + 2*H) + L`. Action `k` in `0 .. actions-2` stores that same
u16 at `payload + 2*(k*width + L)` and at
`payload + 4*(Q + H) + 2*(k*width + L)`. The action count is `actions - 1`,
not capped at 16. Those stores sit before the memset slice. A null mask pointer writes every lane. A zero mask byte
writes that lane, and a nonzero byte skips it. A type byte above 1 takes that
pattern. A type of 0 or 1, with a non-null `+0x8` whose u16 at `+0x52e` is
nonzero, tail-calls `0x1401707b0` (`0x14018667b`). Its
second argument is the qword at `+0x8` when bit `0x80` is set, and 0 when the bit
is clear. A null pointer writes every lane. A zero byte writes that lane. A
nonzero byte skips it, and this function does not zero the skipped lane. With
`A` the uint16 at `+0x28`, `W` the uint16 at `+0x2a`, `n = (A - 1) * W`,
`H = (n + 1) >> 1` for `n >= 0`, and `Q = (W + 3) >> 2`, a written lane `L`
stores the selector byte at `payload + 4*H + L` and at
`payload + 4*(Q + 2*H) + L`. `A <= 1` stores no halfword. Otherwise each action
`k` in `0 .. min(A - 2, 15)` stores the u16 from the caller's
`rsp+0x80 + 2*k` twice. For `k` in `0 .. 3` the two addresses are
`payload + 2*(k*W + L)` and `payload + 4*(Q + H) + 2*(k*W + L)`. The
later actions in that unroll were not given the same address check.
Actions `16 .. A - 2` are not written when `A > 17`. The selector byte
is the byte `0x14016f300` left at `rsp+0x7f`. [assembly]

`0x14016f300` on a zero second argument stores that selector byte as 0.
For `A >= 2` it writes one u16 at its third argument for indexes
`0 .. A - 2`: `0xffff` when `1/A >= 0.5`, otherwise
`trunc(sqrt(2/A) * 65535 + 0.5)`. `1.0` is `0x140360d00`, `0.5` is
`0x140360ce0`, and `65535.0` is `0x140360d50`. `A` of 0 or 1 stores the
byte and no u16. The tail above passes the nonzero u16 at `(node+8)+0x52e`
as that second argument, so it does not take this zero-mask fill. [assembly]

On that nonzero second argument, `A == 0` takes the same byte-0 return.
Otherwise `clear_count` is the number of clear bits in bits `0 .. A-1`
of the mask word. `btl` uses the low 5 bits of the index, so this count
is those bits only for `A <= 32`. A zero count is not rejected before
`vdivss` at `0x14016f75d`. Bit 0 set stores `+0.0` as action 0's float
(`vxorps` at `0x14016fa40`). Bit 0 clear stores `1/clear_count` (`1.0`
at `0x140360d00`) at `(%rsp)`. For `A == 2` the selector byte is 0 when
action 0's float is above or equal to action 1's, and 1 when action 0's
float is below. The scalar `movw` at `0x14016fe0e` encodes its stack
float as 0 when the float is at most 0, as `0xffff` when it is at least
`0.5`, and otherwise as `trunc(sqrt(2p) * 65535 + 0.5)`. Each later
action is the same test. A clear mask bit stores `1/clear_count` and a
set bit stores `+0.0`, for indexes `0 .. 15`. The selector byte is the
lowest index whose float is strictly greater than the running max.
The 8-wide tail at `0x14016fb9e` is that same halfword: `vrsqrtps` of
`2p`, one Newton step with `-0.5` (`0x140360d40`) and `-3.0`
(`0x140360d30`), times `65535`, plus `0.5`, then `vcvttps2dq`. Exact
`sqrt` stands in for that step. `p <= 0` stores 0 and `p >= 0.5` stores
`0xffff` (`vcmpleps`). [assembly]

## Replies and a few commands [ghidra]
Spaces outside quotes are rewritten to newlines, quotes are removed, and `strtok` then splits
on CR and LF. A line whose first token starts with `#` returns with no reply.

- `reply_ok` (`0x1401e9020`, next function `0x1401e9040`) loads the
  dword at `0x14053a818`. That address is in `.bss`, so the image value
  is 0. Nonzero returns that dword and prints nothing (`ret`
  `0x1401e902a`). Zero tail-jumps to `printf_stdout` with the format
  `%s ok!\n` (`0x140364a2a`) and `rdx` equal to the incoming `rcx`.
  The function stores nothing. [assembly]
- `reply_error` (`0x1401e8fc0`) prints `"ERROR: %s %s\n"`.
- Both go through `printf_stdout` (`0x1402f7390`): lock stdout, print, unlock.
- `go` is not a `strcmp`. The dispatcher tests the first token as `'g'`, `'o'`, `'\0'`.
  Every other command is the true branch of that test and leaves by `goto`. The code after
  the test is `go`: it requires `current_tree`, rejects a blocked node
  (`find_blocked_node`), sets `go_deadline` to INFINITY and `go_step_limit` to INT_MAX,
  then accepts an optional count plus `seconds` or `steps` (`seconds` stores now + count
  in `go_deadline`). It sets `solver_state` to 1, sleeps until `solver_started` is set,
  and `reply_ok`. [ghidra]
- The same 18 command names, `go` included, are a block list at `0x14035f0c0` (the pointer
  array ends at `0x14035f150`). While the tree has edits, a token on that list is refused.
  The string `go` has that one reference. [ghidra]
- `go_cfr`, when the tree's node-type byte is not `0x0c` or a flag bit is clear, calls
  `reply_error` with `"needs a multiway tree"`.
- `stop` runs in the dispatcher. It sets `stop_request`, waits until `solver_state` is 0,
  then `reply_ok`. The callee at `0x14015e920` only returns 1.
- `show_settings` prints accuracy, `chips` or `fraction`, thread count, info frequency,
  step, hopeless threshold, adjust mode, three recalc accuracies, two isomorphism flags,
  the memory-check flag (the format string spells it `ignore mememory check`), `algorithm:`
  plus the name, compression level and precision, and zero-reach. The case-0 name is the
  bytes `auto`. [ghidra]
- `reply_error` messages seen so far: `missing/incorrect tree`,
  `Can't do that when solver is running`, `incorrect or missing argument`,
  `This command doesn't accept as many arguments`, `can't do that on incomplete tree`,
  `can't do that on compressed tree`. An unknown token prints
  `ERROR: Command %s not recognized` instead. [ghidra]
- Image defaults at the settings globals: accuracy 0 chips, info frequency 0, step 1,
  hopeless threshold 0.2, adjust mode 1, recalc 0.0025 / 0.001 / 0.0005, isomorphism 1 0,
  ignore-mem 0, algorithm id 0, compression level 11, compression precision 11,
  zero-reach on with rare 0.05 and time 60. The thread-count dword is 0 in the image and
  no other write of it was found, so a fresh hiros session uses the machine's parallelism
  until `set_threads`. [ghidra]
- `set_end_string` copies at most 62 bytes of the next token. `reset_end_string` clears
  the buffer. A missing token is `incorrect or missing argument`. [ghidra]
- `set_compression_level` clamps to 1..21 and `set_compression_precision` clamps to 6..16.
  A bad number still succeeds and logs the lower bound. The precision log spells
  `set to u%u`. [ghidra]
- `go` (`0x1400f2889`) requires the bytes `g`, `o`, `\0`. A null
  `0x14033d828` jumps to `0x1400f305a`. The arm stores
  `0x7fffffff` at `0x140346018` and the `+inf` double at
  `0x14035f8e0` into `0x140346010` (`0x1400f2926`, `0x1400f2930`).
  No further token jumps to `0x1400f2a06` and leaves that limit.
  One `%lld` (`0x14035986e`) plus the bytes `steps` (`0x14035bcb0`)
  adds the parsed count to the signed dword at `(tree+8)+4` and
  stores the sum, or `0x7fffffff` when the sum is above
  `0x7ffffffe` (`0x1400f384d`, `0x1400f2a00`). The bytes `seconds`
  (`0x14035bca8`) add the count as a double to `0x14015e6b0` and
  store that at `0x140346010`, leaving the step limit at
  `0x7fffffff`. A fresh count of 0 and a step count of 1 through
  24 therefore runs that many passes and stops at `0x1400f1a98`
  without calling `0x140030320`. A step count of 25 reaches that
  call when the stored count is 25, before the limit compare.
  `go` with no count stores `0x7fffffff` and reaches it the same
  way. The reply is `reply_ok`. A bare `go` and `go N seconds`
  still depend on the unread call. `go N steps` is wired when the
  checked count is not a positive multiple of 25. [assembly] That
  sentence is `step_done` only. Postflop `go` is `0x1400f0820`.
  Adjust mode `0x140346024` is 1 in this image, so `je` at
  `0x1400f09ba` enters `0x1400f1300`. Street 4 stores `0x14035f7a0`
  and jumps to `0x1400f0e86`. Street 5 uses the dword at
  `0x140346008`, or 100 when it is 0, and jumps to `0x1400f09f0`.
  Street 3 calls `0x140034550` and `0x14003f530` and joins
  `0x1400f0e86`. There a nonzero `0x140346008` is the interval
  (`0x1400f0e86`). Zero selects 25, 50, or 100 from street byte 3,
  4, or 5 (`movl $0x19` / `$0x32` / `$0x64` at `0x1400f0e9d`,
  `0x1400f0eb2`, `0x1400f0ec6`). After the chunk, a nonzero
  remainder of the counter at `(tree+8)+4` skips the accuracy call
  (`jne` at `0x1400f0b0c`). A zero remainder adds `0.5`
  (`0x14035f2b0`) and `ja` at `0x1400f0b22` calls `0x140030320`
  for every algorithm. The strict path also requires bit 7 of
  `tree+0x1b` (`testb $0x80` at `0x1400f0b28`) and a strictly
  positive accuracy (`jae` at `0x1400f0b41`). Image accuracy at
  `0x140346000` is 0, so that path skips. The square test at
  `0x1400f0b64` was not copied. Returned `xmm0` is
  `0.5 * ((xmm6 + xmm9) - (xmm7 + xmm8))` (`vmulss` of
  `0x140357440`, file bytes `00 00 00 3f`, at `0x140030520`,
  then `vmovaps` at `0x14003054c`). Those four registers are the
  four printed floats. `0x140346004` is 0 in this image, so
  `jbe` at `0x1400f0bc1` stops when the return is at or below
  accuracy, or unordered. `set_accuracy` stores that dword at
  `0x1400f547b`: `sete` after `strcmp` of `fraction`
  (`0x14035ba96`) writes 1, and `chips` (`0x14035ba90`) writes 0.
  The float at `0x140346000` is the parsed accuracy. When the
  dword is 1, `[rsp+0x54]` times that accuracy is compared with
  the `0x140030320` return. `[rsp+0x54]` is the f32 of
  `(uint16 at tree+0x38 << 16) | uint16 at tree+0x32`
  (`vcvtsi2ss` at `0x1400f08c0`). It is not the sum with `+0x2e`
  and `+0x30`. `jb` at `0x1400f0ef4` continues when the product
  is below the return or unordered. Any other nonzero dword
  skips the compare. `build_tree` at `0x1400f482e` puts
  `0x14033d820` in `rdi`. The count `<= 0` arm stores `alloc_node`'s
  return at `[rdi+8]`, which is `0x14033d828` (`movq` at
  `0x1400f4ae2`). The count `> 0` arm stores it with `movq` at
  `0x1400f4c2c`. `alloc_node` copies 16 bytes from `0x1403401d8`
  to `node+0x2e` (`vmovdqu` at `0x1400523fe`) when the new node is
  not within 12 bytes of that record (`jbe` at `0x1400523f8` is
  not this call). `+0x32` is `set_pot` word 2. `+0x38` is word 5.
  The `set_pot` loop stores 0 at words 3 through 8 (`movw` at
  `0x1400f461a`, `cmpq $9` at `0x1400f4623`). Word 5 is 0, so the
  converted int is the dead ushort in `0..65535`. The type-4 arm
  of `0x140056df0` copies those ushorts onto the new child
  (`movq` at `0x140057100`) and jumps to `0x140056e04` before
  `movw` at `0x14005728e`. `0x1401a28f0` (`ret` `0x1401a2aa3`)
  stores only `node+0x18`. `0x14019f800` (`ret` `0x14019ffda`,
  last jump `0x1401a100f`, next function `0x1401a1020`) does not
  write `+0x32` or `+0x38`. `build_tree` reaches it with arg5 0,
  arg8 0, `0x1404d9454` already 1, and `0x1404d9450` already 0.
  A matched node stores the low 16 bits of its child bitmask at
  `payload+0x52e` (`movw` at `0x1401a04a5`). The build call's
  arg5 is 0, so `sete` at `0x14019fa0b` stores 1 at `0x88(%rsp)`,
  and `r12d` is 1 (`movl` at `0x14019fa02`). `0x1404d9454` is
  already 1, so `jne` at `0x14019fa93` reaches `0x14019fe40`.
  A null arg8 skips the two calls through `r13`. A type byte
  above 1 prints `%s is not a player's decision...`
  (`0x140361750`). A root street at or above the node street
  prints `%s has no dealt card above it...` (`0x1403617a8`).
  A child count outside 2..16 prints `not available for this
  tree (%s)` (`0x1403617f8`). Flag bit 0 or bit 7 then prints
  `%s is locked...` (`0x140361820`), because that `0x88` byte
  is nonzero. The dword at `0x60(%rsp)` is 0 when `node+8` is
  null and the old halfword otherwise. The pointer at
  `0xa0(%rsp)` is the byte after the last colon. `strcmp` of
  it with `bets` (`0x140361867`) zero takes the `0x14002b000`
  loop. Nonzero copies that tail through `%s` (`0x14036146b`)
  into `0x110(%rsp)` with length `0x100`. An empty first byte
  prints `no action given` (`0x1403618cf`). Otherwise the copy
  is split on `,`. Each piece calls `0x14002bc30` with the
  node. A negative return prints `%s has no action %s...`
  (`0x140361888`). A nonnegative return ORs bit `eax & 31`
  into the mask (`shll` of the 1 in `r12d`). A 0 byte after a
  comma ends the list. Both arms join `0x14019fb5a`. Arg5 0
  then compares `(dword at 0x60 | mask)` with
  `(1 << child_count) - 1` (`shll` at `0x14019fb73`). Equal
  prints `every action at %s would be blocked` (`0x1403618e0`)
  and does not store. The apply loop, still with arg5 0 and a
  live `node+8`, ORs that saved mask into the old halfword
  (`orl` at `0x1401a048c`, old loaded at `0x1401a0787`). The
  `notl` / `andl` at `0x1401a079b` runs only when arg5 is
  nonzero, and that arm jumps to `0x1401a07a6` before the
  street test. A type above 1 in the apply loop zeros the old
  halfword first (`xorl` at `0x1401a047e`). The match does not
  put a type above 1 into the array. A null `node+8` is
  `0x1401484d0` with `ecx = 1` and `edx = 0x574`
  (`0x1401a0bc6`), then the same store. That call multiplies
  the two arguments (`imulq` at `0x140148503`) and tail-jumps
  to `0x140148260`. The product is `0x574`. The slot is
  `0x1404d3a20 + 48 *` the signed dword at the pointer
  `0x1402f3820` returns for `0x14034f840`. The bump rounds
  `0x574` up to `0x580` and returns a 16-byte-aligned
  pointer. The qword at `pointer-8` is the slab. Those
  `0x574` bytes are not written here. A zero mask and a live
  payload whose flags lack `0x4000080` frees that payload
  (`0x140147f80` at `0x1401a0d13`) and stores 0 at `node+8`
  when the first `0x574` bytes are 0. The store increments
  the dword at the pointer loaded from `0x140370560` when
  `ebp` is 0 (`addl` at `0x1401a04b1`): the old halfword on a
  live payload, and 0 after the null-payload zero. Street
  byte 4 calls `0x14019de30` on each child whose bit is set
  in `stored & ~old` (`notl` at `0x1401a04ce`). `0x14017caa0`
  and `0x140186200` do not run while `0x1404d9454` is 1. The
  call of `0x14019f3c0` at `0x1401a083f` sits in the
  arg5-nonzero arm (`je` at `0x1401a02bf`). The build call
  does not take it. Success stores 0 at `0x8c(%rsp)`
  (`0x1401a0159`) and returns it.
  `0x14019de30` (`ret` `0x14019deff`; type 3 is `ret`
  `0x14019e078` with no frame; next function `0x14019e370`)
  returns on type 3, and on type 2 whose street byte is not 4.
  Type 2, street 4, child count above 1, flag bit `0x2000000`
  clear, flag bit 2 clear, and a nonzero `0x14019a230` then ORs
  bit 2 into `+0x18`, replaces `+0x10`, and stores child count 1
  (`0x14019e05a`, `0x14019e064`, `0x14019e068`). It does not write
  `+0x32` or `+0x38`. `0x14019a230` (`ret` `0x14019aa52` and
  `0x14019ab59` / `0x14019ab65`; next function `0x14019ab80`)
  returns 0 when a type 0 or 1 node has a non-null `+8` or flag
  bits `0x81`. It returns 1 when no visited decision has either.
  A 0 from its own recursive call returns 0. A built decision
  payload makes that 0, so this caller's rewrite does not run.
  `0x140148a00` returns at `0x140148a05` when `r8d` is not
  positive. The build call's `r8d` is the dword at `0xa20(%rsp)`,
  written only by that rewrite. `0x140199df0` (`ret`
  `0x140199e1c` when dword arg2+8 is not positive; the positive
  arm joins that exit at `0x140199ff6`, and `0x14019a110` is the
  next function) frees `*(arg2)` and zeroes 16 bytes at arg2.
  The build call passes the stack record at `0x110(%rsp)`, zeroed
  in this function. A positive count instead sorts 16-byte pairs
  and calls `0x140058040`, or `0x140057c30` when either allocation
  is null. `0x14002b000` (`ret` `0x14002b035`, `0x14002b049`,
  and `0x14002b08d`; next function `0x14002b090`) is the
  `"bets"` test. Heads-up (bit `0x20` of `+0x1a` clear) reads
  unsigned ushorts `A` at the parent `+0x2e`, `B` at the parent
  `+0x30`, `C` at the child `+0x2e`, and `D` at the child
  `+0x30`. `B < A` returns 1 when `C < D`. `A == B` returns 1
  when `C != D`. `B > A` returns 1 when `D < C`. The loop sets
  child bit `i` when the return is nonzero (`cmovnel` at
  `0x14019fb45`). A zero child count jumps to the no-bet error
  and does not call it. The multiway arm calls unread
  `0x1400598b0` with `rcx` at parent `+0x2e` and `edx` the child
  byte at `+0x27`. It returns 0 when that `eax` is signed
  `>=` the ushort at `child + 0x2e + 2 * (parent byte +0x26)`,
  and returns that ushort otherwise. `0x1401ef700` (`leave` /
  `jmp 0x1401e9270` at `0x1401ef80d`; next function
  `0x1401ef820`) is called with `rcx` the root, `rdx` the
  `0x238` record plus 8, `r8d` the dword at record `+0x208`,
  `r9` the display-iso pointer, arg5 the `0xa10` buffer, and
  arg6 `0x400`. `0x1402f7410` writes `r` (`0x140364c83`). A
  count `<= 0`, or a length already at least `0x400`, skips
  the names. Each signed dword at `rdx` selects
  `children[index]` of the current node, `0x14002b470` writes
  that child's name, and `:%s` (`0x140364c8f`) appends it. The
  next index uses that child as the current node. The tail
  calls `0x1401e9270` with `r8d = 1`. That function returns at
  once when its second argument is null, and this call passes
  the file qword `0x140345fe8`, which is 0. The caller ignores
  the return. `vpxor` / `vmovdqa` at `0x1401a03f3` and
  `movq $0` at `0x1401a03fc` zero 16 bytes at `0xa10` and 8
  bytes at `0xa20` before the apply loop, so `0x14019de30`
  sees those fields clear. Path bytes above `0xa28` stay.
  Error prints that pass `0xa10` as `%s` run before that zero.
  `0x14002aed0` (`ret` `0x14002af5d`; next function
  `0x14002af80`) reads two bytes. A 0 byte returns `-1`.
  Otherwise `strchr` (`0x140308b48`, IAT `0x14054cdd8`) against
  `AKQJT98765432` and against `shdc` returns
  `suit + 4 * rank`, ace and `s` at index 0, or `-1` on a miss.
  `0x140198e40` (`ret` `0x14019932c` with eax 0 or `-1`; next
  function `0x140199430`) does not store a node. `strlen`
  (`0x1403088e0`) above `0x3ff` prints `the pattern is too long`
  (`0x140361453`) and returns `-1`. `strrchr` (`0x140308b50`,
  IAT `0x14054cde0`) finds the last `:`. No colon, an empty
  tail, a tail that is exactly `?`, or a two-byte tail whose
  `0x14002aed0` return is `>= 0`, prints `the pattern ends with
  the action to %s` (`0x140361470`). Arg4 0 selects `block`
  (`0x140361448`); a nonzero arg4 selects `unblock`
  (`0x140361440`). The build call passes 0. Success stores the
  byte after that colon at `*(arg6)` and zeros the colon in
  the arg5 copy. `strchr` then splits the copy. A segment is
  appended to arg7 with `%s%s` (`0x1403614e2`), a leading empty
  string (`0x140361452`) on the first segment and `:`
  (`0x140361450`) after it, truncated to 31 bytes (`%.*s`,
  `0x1403614dd`). A segment that is exactly `?` increments the
  `?` count and is appended as `?`. A two-byte segment whose
  card return is `>= 0` is appended as `?` and does not
  increment that count. Any other segment is appended as
  itself. A list count above `min(that count, 8)` prints
  `one card list per ? in the pattern (%d given, the pattern
  has %d)` (`0x1403614e8`) and returns `-1`. A count `<= 0`
  returns 0 without reading lists. Each other list stores one
  qword at arg8. `*` with a 0 second byte stores `-1`. Length
  0, an odd length, or a pair whose card return is above 51
  prints `not a card list (cards like 5d5s7h, or *): %s`
  (`0x140361530`) and returns `-1`. A pair in `0..51` ORs
  `1 << id` into that qword. `0x140043d30` (`ret`
  `0x140043e3c`; `-1` is `movl $0xffffffff` at `0x140043e2b`;
  later returns jump `0x140043e30` and keep eax; next function
  `0x140044400` was not read) is the build call at
  `0x14019f912`. `rcx` is the root, `rdx` is the `0x210` copy,
  `r8` is the `0xd0` mask buffer when the list count is not 0
  and 0 otherwise (`cmovneq` at `0x14019f8da`), `r9d` is that
  count, arg5 is 0, arg6 is `&0xa8`, arg7 is `&0x9c`, and arg8
  is the `0xb0` buffer. It zeroes `*arg6` and `*arg7`, then
  `0x1402f7410` writes the pattern into arg8 with `%s`
  (`0x140357113`) and a size of `0x20`. The scan reads the
  original pattern. A byte whose bit is set in
  `0x400000000000401` ends a segment: NUL, `\n`, or `:`. Each
  segment is stored at `rsp+0x4e0 + index * 32`, at most 31
  bytes. An empty segment, a 32nd byte, or an index of 128
  returns `-1`. A terminator other than `:` requires the first
  segment's word to be `r\0` (`cmpw $0x72` at `0x140043e20`).
  Any other first segment returns `-1`. The root type byte
  `+0x26` must be 4 (`0x140043e40`); a hiros decision root
  returns `-1` here. `js` at `0x14019f91d` sends every negative
  return to `0x1401a0d25`, which reads the saved eax at
  `0x50(%rsp)`. A segment count of 1 skips the classifier.
  Otherwise each later segment that is exactly `?` ORs 1 into
  `*arg7` and stores an incrementing id at `rsp+0x2dc`
  (the first `?` stores 0). Any other segment stores `-1`
  there. It then zeroes `0x440` bytes at `rsp+0xa0` and calls
  `0x14002c490` with that record, the root, `r8d` 0, a copy of
  root `+0x20` and the word at `+0x24`, arg5 0, arg6 `&rsp+0x98`,
  and arg7 the f64 1.0 at `0x140357408`. A nonzero return is
  freed at `rsp+0x2b8` and returned as eax. A zero return
  reads the match count at `rsp+0x2c0`. Count 0 frees that
  pointer. A null mask pointer then returns `-1`; a non-null
  mask returns `-6` (`sbbl` / `orl $-6` at `0x1400440b6`).
  Count above 0 with arg5 0 stores the pointer at `*arg6` and
  returns the count. Arg5 nonzero qsorts with `0x140020070`,
  adds the f64 at `+0x210` when the first qword repeats, and
  memcpy's `0x238` bytes when it does not. The build call's
  arg5 is 0, so that dedup does not run. `0x14002c490`
  (`ret` `0x14002c56b`; next function `0x14002d010`) on a
  decision token stores the landed node. Its input `+0` is the
  root, `+8` is the segment-1 pointer, `+0x10` is the last
  segment index, `+0x218` is the record allocation, `+0x220`
  is the count, `+0x224` is the capacity, and `+0x228` is the
  pointer to the 32-byte pattern buffer. A starting index equal
  to the last index emits the current node with a count of 0,
  so a pattern that is only `r` lands on the root. A null
  `node+0x10` or a zero child count returns `-3` with no copy
  (`0x14002c54b`). Type byte 2 jumps to `0x14002c6a8`. An exact
  `?` on any other type copies the token with `%s` into the
  `+0x228` buffer and returns `-5` (`0x14002cc68`). It does
  not walk children. Any other token calls `0x14002bc30`. A
  return of `-1`, and a null child (`0x14002ccc0`, eax `-3`),
  copy that token into the same buffer and return that code.
  A live child stores the child index at input `+0x14 +
  index * 4`. The last token emits: the record's first qword
  is the landed node (`movq` at `0x14002c5e1`), `4 * count`
  bytes are memcpy'd to record `+8`, the count is stored at
  `+0x208`, and two f64 1.0 values are stored at `+0x210`.
  Equal count and capacity grow through `0x140308bd0`. A zero
  count uses size `0x8e00` and capacity `0x40`; any other
  count doubles. A null grow returns `-4`. The root street
  byte equals byte 5 of the `+0x20` copy on this call, so
  `jge` at `0x14002c61f` stores 0 at record `+0x230` and
  returns 0. The four-byte copy below that jump does not run
  for this caller. When the root street is strictly below byte 5
  of this call's board pointer, that `jge` is not taken. `r12`
  is that pointer (`movq` at `0x14002c49c`). The copy then stores
  up to four zero-extended bytes, starting at offset `root street`,
  into record `+0x220`, `+0x224`, `+0x228`, and `+0x22c`.
  Record `+0x230` is how many of those bytes were stored, from 1
  to 4. A later byte is stored only when its offset is strictly
  below the saved byte 5 (`jle` at `0x14002c644`, `0x14002c663`,
  and `0x14002c682`). The chance frame whose byte 5 is
  `root street + 1` stores one byte, the candidate at offset
  `root street`, and `+0x230` is 1. Type 2 with flag bits `0x2000004` set, or
  with a street byte other than 3 or 4, returns `-3` with no
  copy. A type-2 token that is not an exact `?` is parsed as
  an edge card (`strchr` of `AKQJT98765432` and `shdc`,
  `suit + 4 * rank`). Length other than 2, a miss, or an id
  above 51 returns `-1` after the token copy. An id equal to
  one of the first `root street` bytes of root `+0x20` followed
  by the word at `+0x24` (street 0 checks none; a street above
  4 also checks the fifth byte and no sixth) returns `-2`
  after the copy when that id's bit in arg5 is clear. The
  build call passes arg5 0. A type-2 exact `?`, and a type-2
  card token that was not rejected, both reach the candidate
  loop at `0x14002c725`. The candidate `edi` runs from 0 while
  it is below `0x34`. An id equal to one of those same leading
  board bytes is skipped (`0x14002c7a5`, `0x14002ce89`). A
  non-null mask pointer, a `?` id that is not negative, and a
  list count above that id skip the candidate when its bit in
  `mask[id]` is clear (`btq` at `0x14002c83f`, `jae`
  `0x14002c770`). Reaching 52 returns 0 and adds no record
  (`0x14002c69a`, `0x14002ce96`). A zero child count, or no
  child whose byte at `child+0x20 + street` equals the compare
  byte, returns `-3` with no copy. Bit 5 of the root `+0x18`
  clear makes that compare byte the candidate. Bit 5 set
  replaces it with eax from `0x140120eb0` before the child
  walk. `0x140120eb0` (`ret` `0x140120ee0`; next function
  `0x140120ef0`) takes the base in `rcx` and the card id in
  `edx`. `0x1400ba660` (`ret` `0x1400ba670`) returns `edx % 4`
  toward zero, so an id in `0..51` yields `edx & 3`. A dword
  at `base + suit * 16` other than `-1` makes `0x140120eb0`
  return the id. A `-1` dword makes it return
  `id - suit + dword[base + suit * 16 + 4]`. A live `node+8`
  uses base `node+8 + 0x52e4`. A null `node+8` uses the buffer
  `0x140120bf0` filled. A null child is
  skipped. The matched child is `children[index]`. The walk
  stores that index at input `+0x14 + token_index * 4`, writes
  the candidate at byte offset `root street` of a stack copy
  of the board record, stores `root street + 1` at that copy's
  byte 5 when the candidate store does not overlap it, and
  calls `0x14002c490` again (`0x14002cbc6`) with `rcx` the same
  input, `rdx` the matched child, `r8d` the next token index,
  and `r9` the updated board copy. A zero return continues
  with the next candidate, so one `?` can append more than one
  record. A nonzero return is returned as eax. The recursive
  emit uses the same record store. Its high f64 at `+0x210`
  is the arg7 of that call, and its low f64 stays the 1.0 at
  `0x140357408`. A null `node+8` passes the current arg7
  through. A live `node+8` reads four dwords at
  `node+8 + 0x52e4 + 4 * i + 16 * eax` for `i` = 0, 1, 2, 3,
  where eax is the return of `0x1400ba660` on the candidate.
  A zero dword multiplies arg7 by `i + 1`. All four nonzero
  multiply arg7 by the f64 at `0x140357410` (file bytes
  `00 00 00 00 00 00 14 40`). The suit in that address is
  the same `0x1400ba660` return. `0x140120e90` (`ret`
  `0x140120eab`) returns the larger argument when the smaller
  is 0, and otherwise `ecx + edx + 1`. The `-1` dword arm
  stores that return at `rsp+0xc8 + 4 * (street - 3)` and the
  child walk does not read it. `0x140120ef0` returns `ecx`
  when `r8d` is not 4 or 5 (`ret` `0x140120eff`). `r8d == 4`
  returns the dword at `0x140346140 + 4 * (ecx + 52 *
  int32[rdx])` (`ret` `0x140120f3c`). `r8d == 5` returns the
  dword at `0x140346140 + 4 * (table[ecx + 52 * int32[rdx+4]]
  + 52 * int32[rdx])` (`ret` `0x140120f24`). The next function
  is `0x140120f40`, which was not read. The call at
  `0x14002ceff` passes `r8d` 4. It runs only when bit 5 is
  set, the chance street is 4, and the signed dword at
  `*arg6` is positive. The build call's `*arg6` is 0, so that
  `jg` is not taken on the first frame. `0x140120bf0` (`ret`
  `0x140120cef` and `0x140120deb`; next function
  `0x140120df0`) zeroes `0x40` bytes at `rcx` and then calls
  `0x140120a10`. That callee temporarily stores 3 at byte 5,
  calls `0x1400ba840`, and restores the byte. `0x1400ba840`
  returns at `0x1400baab0` when byte 5 is 0 or 1. Its other
  arm reorders the card bytes and ends at `ret`
  `0x1400baaa9`; the next function is `0x1400babe0`. The
  0 or 1 return and the three-card reorder are the contract
  already recorded for this callee under `collect_missing_cards`.
  `0x1400ba640` (`ret` `0x1400ba650`) returns
  `12 - (ecx >> 2)` for a nonnegative `ecx`. The top-level
  call's two f64 1.0 stores are the case where arg7 is still
  that 1.0. No install. `0x1401a0d25` (`jmp` `0x1401a0d65`; the function's
  last instruction is the `jmp` at `0x1401a100f`) prints when
  r13 is null, which this build call leaves null. `-1` prints
  `not in the tree: ` (`0x140361660`). `-2` prints `this card
  can't be dealt there...` (`0x1403615c0`). `-5` prints `?
  stands for a dealt card only, not an action: `
  (`0x140361630`). `-4` prints `out of memory`
  (`0x14036173b`). `-6` prints `the card lists leave no
  runout` (`0x140361610`). `-3` and any other negative print
  `the pattern's streets must be in memory...`
  (`0x1403616f0`). The reply is `%s%s` (`0x1403614e2`) of that
  text plus the empty prefix at `0x140361452`. `0x140361678`
  is the text only when r13 is non-null. `0x140198760`
  (`ret` `0x140198b41` and `0x140198bbf`; next function
  `0x140198e40`) is the `qsort` at `0x14019f9e7`. The base
  is the record block, the count is the `0x140043d30`
  return, and the width is `0x238`. It compares the signed
  dwords at record `+8` for the smaller of the two counts
  at `+0x208`. The first difference returns 1 when the
  first record's dword is greater and -1 when it is
  smaller. A matching prefix returns 1 when the first
  count is greater, -1 when it is smaller, and 0 when the
  counts match. A count `<= 0` compares the counts only.
  `0x14019d380`, `0x14019d060`, and `0x1400598b0` were
  not entered. The prologue of `0x14019d060` was seen
  and its body was not reduced. `0x140148490` tails
  into `0x140148260` with its `rcx` as the byte count.
  `0x140199430` (`ret`
  `0x1401994ca`; the other exits jump there; next function
  `0x140199df0`) returns at once when `0x1404d9450` is
  nonzero. The build path stores 0, so that return is not
  this call. The call at `0x14019fe16` also requires a
  non-null arg8, which this path leaves null. The call at
  `0x1401a06cc` runs when bit 5 of the root flags is set.
  Its arg6 is 0. It calls `0x140043d30` again with the root,
  the `0x610` buffer, `r8` 0, `r9` 0, and arg5 0. A return
  `<= 0` restores the saved registers and returns. A positive
  return allocates `0x100` bytes. Because arg6 is 0, every
  remainder test jumps to the size walk and never reaches
  `0x140199667`. The function then frees that allocation and
  the pointer `0x140043d30` left at `0x88(%rsp)`, and returns.
  The record compare, the halfword copy at `0x140199d9c`, and
  the `0x1401e9270` call at `0x140199d35` all sit in the
  nonzero-arg6 arm. No install.
  `0x14019f3c0` (`ret` `0x14019f476`; next function
  `0x14019f680`) takes the root in `rcx` and a node in `rdx`
  at the call above. Its own instructions do not store
  `+0x32` or `+0x38`. Type 3, a null child pointer, or a zero
  child count returns 0. Type 2 with street byte not 4 returns
  0. Any other type sums a recursive call on each non-null
  child whose bit is clear in `edi`. Type 0 or 1 loads `edi`
  from the u16 at `payload+0x52e` when `node+8` is live, and
  uses 0 when it is null. Type 4 and above use 0, so every
  non-null child is summed. Type 2, street 4, and a non-null
  child pointer return 0 unless `(flags & 0x2000004) == 4`
  (bit 2 set and bit 25 clear). That arm counts card ids 0
  through 51 on the 6-byte record at `node+0x20`. A card
  counts when `board_contains_card` returns 0 and either bit
  5 of the first argument's `+0x18` is clear, `node+8` is
  null, or the dword at `payload+0x52e4 + 16*suit` is not
  `-1`. Suit is `0x1400ba660`. The groups are four ids, and
  `cmpl $0x31` leaves after the group whose second id is 49.
  The return is that count times `0x14019ea50` of child 0,
  with no null test on the child. `0x14019ea50` (`ret`
  `0x14019eee1`; the other exits join it; the last
  instruction is the `jmp` at `0x14019f3bb`; next function
  `0x14019f3c0`) reads only `rcx`. A child count of 0
  contributes `0x50`. A positive count contributes the
  16-byte round-up of `0x60 + 8 * count`. Type 3 adds `0x30`
  when `node+8` is non-null and does not walk children. Type
  0 or 1 calls `0x14013d2d0`. A nonzero return replaces the
  base with the 16-byte round-up of `base +` that return;
  the two further calls return the same value because that
  callee only reads its pointer. The type byte is compared
  again and is still at most 1, so a non-null child pointer
  and a positive count add the children's returns. Eight
  nested child walks do this, and the eighth walk's node
  calls `0x14019ea50` on each child. A null child slot is
  not tested. No instruction stores `+0x32` or `+0x38`.
  `0x14019f680` (`ret` `0x14019f737`; next function
  `0x14019f800`) is not called from `0x14019f800`. Type 3
  returns 0. Type above 1 sums a recursive call over the
  non-null children, or returns 0 when the child pointer is
  null or the count is 0. Its street-4 bit loop starts from
  a zero mask, so it does not call `0x14019f3c0`. Type 0 or
  1 loads the u16 at `payload+0x52e`, or 0 when `node+8` is
  null. Street 4 and a positive count calls `0x14019f3c0`
  on each child whose bit is set, with no null test, and
  then still adds the recursive sum. Neither function stores
  `+0x32` or `+0x38`. `0x1401a1160` (`ret` `0x1401a11f6`,
  `0x1401a120e`, and `0x1401a1250`; next function
  `0x1401a1290`) follows `0x1401a1020`. These dumps show no
  call of it from `0x14019f800`. Bit 4 of the first
  argument's `+0x18` returns 0. A type above 1 returns 0.
  Type 0 or 1 with a null `node+8` does the same. A live
  payload uses the u16 at `payload+0x52e` masked with
  `~arg3`. Street byte 4 and a positive child count adds
  `0x14019f3c0` for each child whose bit is set, with no
  null test. Any other street returns 0. It does not store
  `+0x32` or `+0x38`. No install.
  `0x1401a2c10` (`ret` `0x1401a2cac` and `0x1401a2e89`; next
  function `0x1401a3080`) and `0x1401a3080` (`ret` `0x1401a3092`
  and `0x1401a30cf`; next function `0x1401a31c0`) were read.
  Neither function's own instructions store `+0x32` or `+0x38`.
  `0x14019b2c0` and `0x14019c7c0`, which those two call, also
  do not. `0x140186200` writes the payload already recorded for
  `v4_small_equal` and does not address these ushorts. `go`
  loads them and does not store them.
  The stop `%s` is the stack overlap of
  `0x14035f7e0` and `0x14035f7f0`, `required accuracy reached`.
  The five-line buffer is the earlier `%s`. Time stops at
  `0x1400f0c9d` against `0x140346010` (file bytes
  `00 00 00 00 00 00 f0 7f`, `timeout reached`). The step limit
  stops at `0x1400f0cae` (`required number of steps done`). A
  nonzero dword at `0x14033d820` stops with `requested`
  (`0x1400f0cc2`). Accuracy is before time and before the step
  limit, including `go N steps`. Hiros compares that fifth float,
  from its own average EV and MES, on every such interval, for
  every algorithm. Chips stops when the float is at or below
  accuracy, or unordered. Fraction stops when accuracy times the
  dead ushort copied at `build_tree` is at or above the float, and
  an unordered float continues. A later `set_pot` does not change
  that copy. It does not
  copy the 0.5-second `ja` or the bit-7 strict test, so a later
  interval can stop as soon as the float has crossed. A bare
  `go` caps the counter at `0x7fffffff`. [assembly] `go N steps` and `go N seconds` take an integer
  count; a bare `go N` is a bad argument. `stop` sets the stop flag and waits until
  `solver_state` is 0. Pio also checks TurboActivate there; hiros does not. `wait_for_solver`
  waits for the same idle state. `calc_results`, `calc_ev`, `free_tree`, `build_tree`, `go`, and
  `set_first_iteration_player` refuse while `solver_state` is 1. [ghidra]
- `is_tree_present` puts `true` or `false`. `show_category_names` prints 19 made-hand
  names (including `set`) and 7 draw names, each followed by a space. `show_iters` prints
  the iteration count with `%d`. `show_step` prints the tree step with `%f`; `change_step`
  writes that float and does not change the `show_settings` step. `set_isomorphism` stores
  two signed ints. `set_recalc_accuracy` stores three floats. `ignore_mem_check` is `on`
  or `off`. `set_zero_reach_resolve on` takes optional `rare` and `time` (defaults 0.05
  and 60, both must be >= 0); `off` rejects further tokens. `set_stacks` takes 2 to 9
  chip counts, each at most 65535. `go_cfr` on a heads-up tree replies `needs a multiway
  tree`. `show_memory` prints total, available, and available-for-a-new-tree in MB.
  [ghidra]
- Error epilogues (`reply_error`, and the "not supported" printf) set a flag that makes
  `load_script` read the rest of the file without running it. The flag is cleared at the
  start of every command. An unknown command and the two removed-command messages do not
  set it; they still print the end string. `load_script` itself returns after
  `load_script ok!` and does not print another end string. Nesting past 8 levels prints
  `scripts nested more than 8 levels deep`. A missing file uses `couldn't open` plus
  `strerror`. `verbose_mode` prints `not supported in edge version.` [ghidra]
- `set_always_recalc` stores a signed int (as a float) and a finite float; neither is in
  `show_settings`. `set_donk_bet` stores one signed int (image 0). `set_adjust_strat`
  writes its two floats over `step` and `hopeless_thres` and its int over `adjust_mode`.
  `small_strats` is `auto` 0, `on` 1, `off` 2 (image 0). `set_twins_average` and
  `set_load_repair_twins` default to on; with no argument they print that word, and
  `on`/`off` store 1/0. `add_info_line` appends the token and a newline, capped at 100 MB;
  `show_tree_info` prints that text, or a single newline when it was reset. `take_a_break`
  sleeps one second before it checks the deadline, so a count of 0 still waits that
  second. `test_sums` prints nothing but the end string. `test_iso` answers
  `needs set_display_iso first` until a display map exists. `clear_preflop_lines` refuses
  while the solver is running and otherwise replies ok. `reset_subset` zeroes the
  subset count and replies ok. `reset_display_iso` replies ok; the display-iso bit
  is not in the tree yet. [ghidra]
- `show_preflop_order` prints the 169 class names from the image table at
  `0x14033d120`, each with `%s `, then a newline. The list starts `AA AKs AKo`
  and ends `32o 32s 22`. Extra tokens are ignored. There is no `ok!`. [ghidra]
- `undo_all_edits` frees the edit array and replies ok. No tree jumps to
  `missing/incorrect tree` (the decompiler dropped that `je`; the instruction is
  at `0x1400f7c50`). Extra tokens are ignored. It does not check `solver_state`.
  `show_edits` uses the same no-tree jump. A tree that is not the `load_tree`
  identity (`DAT_140479890`, set only after that command's own load) prints
  `edits 0` from the constant at `0x14035f910` `(0, -1, 0, 0)` and no further
  lines. The identity arm, which lists `unlock_all`, `clear_incentives`,
  `clear_blocks`, `lock_up_to`, and each edit, is not taken for a built tree.
  [assembly]
- `add_to_subset` stores up to 2000 boards. The first token is `%f` (Inf and NaN
  are rejected; trailing junk is kept). The next tokens are cards, ace-first and
  suit order `shdc`, case-sensitive, and only the first two bytes of a token are
  read. A sixth card is consumed and ignored. Length must be 3, 4, or 5, with no
  repeated card and every id below 52. A non-positive weight is `a board's weight
  must be above 0`. A positive subnormal is `a board's weight the solver's float
  holds as a denormal`. The same cards in any order are `the board is in the
  subset already (the same cards)`. The 2001st board prints
  `ERROR: add_to_subset the subset holds at most 2000 boards` and aborts the
  script. `show_subset` prints `%f` and each card with a trailing space, then
  a blank line and `%d flops total`. No tree is required and there is no `ok!`.
  [assembly]
- `set_range` at `0x1400f4310` reads one player token, then 1,326 floats. A null
  player token, a zero return from the `%f` conversion (`0x1400c0990` calls
  `0x1402f74d0` with `%f` at `0x140359900`, then `0x1400263e0` rejects an all-ones
  exponent), or an ordered negative (`vcomiss` of the stored float against 0,
  `ja` to `0x1400f30c7`) is `incorrect or missing argument`. The conversion body
  was not entered, so a token that is not a bare finite float is not claimed.
  A nonzero return from the player parse is `reply_error` of `incorrect player`
  (`0x14035e38b`) at `0x1400f51fe`. Exact `OOP` (`0x140359d23`), `hero`
  (`0x140359d27`), and `0` store 0 and `memcpy` `0x14b8` bytes onto `0x14033d830`.
  Exact `IP` (the bytes `I`, `P`, `0` in the parse), `villain` (`0x140359d2c`),
  and `1` store 1. Any other stored value that returned 0 takes `0x1400f51f2`
  and copies onto `0x14033ece8`. A single digit `2`–`9` or the token `10` stores
  that number and returns 0 only when `current_tree` (`0x14033d828`) is non-null
  and byte `+0x1a` has bit `0x20` set; otherwise the return is 1 and the range
  is not written. Any other token returns 1 and does not store. Success at
  `0x1400f5212` is that copy and `reply_ok`. It does not read another token,
  does not check the running flag, and does not write a node. `0x14013cb70`
  copies these two globals into a type-4 root at build. [assembly]
- `solver_time` prints seconds since process start (`%f`). Main stores the performance
  counter in `DAT_140340208` before the UPI loop. The only other use copies that double
  to `0x1404d91c0` and starts watchdog thread `0x1401610e0`. Elapsed time there is a
  fresh counter minus the copy, compared with the constant 10. The taken side exits
  the process or arms the deadline double at `0x14034f940`. Those stores are not a
  strategy, a regret, an EV, or the accuracy block. `show_ticks` does not read this
  double. [assembly] `show_ticks` prints the start/stop
  cycle delta, a measured-part counter, that ratio, a hand counter, and cycles per hand.
  Those two counters stay 0 until a solver writes them. A zero denominator is a NaN `%f`.
  `show_cpu_info` prints the affinity popcount, then the image defaults used when the
  OpenMP control block is absent: max threads 1, thread limit 2147483647, affinity 0.
  `show_board_no_iso` prints each tree card with a trailing space, or `---` when the
  count byte is 0, and `missing/incorrect tree` when there is no tree. `file_checksum`
  is djb2 (seed 5381, multiplier 33, 32-bit wrap) printed with `%lu`. A missing path
  uses `couldn't open` and `strerror`. [ghidra]
- `random_deck` fills card ids 0..51 and shuffles with the xorshift pair main stores
  before the UPI loop (`0x0317d5c7bfe61e67`, `0xcc42c76530153863`). Each step is
  `sum = a + b`, then `b = rotl(a xor b, 37)`, `a = rotl(a, 24) xor x xor (x << 16)`.
  Fisher-Yates from 51 down to 1 takes the first non-overlapping bit field of
  `floor(log2(i))+1` bits that is `<= i`, and draws another word when none fits.
  The stores after each band repeat the last swap. Names are `As Ah Ad Ac … 2c`.
  The line is five names, a space, then pairs, and the last card alone. No `ok!`.
  [assembly]
- While `skip_until_label` is set, a line whose first token does not start with
  `LABEL` returns before the command and prints nothing, including no end string.
  `skip_if_done` with a missing file (`ENOENT`) replies `ok!` and does not arm a
  label. Any other open result stores the next token (`ok!`) or, with no token,
  `incorrect or missing argument`. `LABEL:` with nothing armed prints only the
  end string. A matching token clears the pointer; a different token leaves it.
  `show_label` is `Label is: %s`. The pointer starts null; hiros prints `(null)` for
  that case, which is the usual C-library text and was not checked on a live edge
  process. [assembly]
- `node_count` needs a tree and does not care if the solver is running. It counts
  nodes by type byte and board length: type 0 hero decision, 1 villain decision,
  2 split, 3 end, 4 root; columns are flop, turn, river, and preflop when the
  board byte is 0. Each group is `%s: %d` then `  %-5s %d` for FLOP, TURN, RIVER,
  then `TOTAL: %d`. A hiros root is the first decision, so the ROOT row is 0.
  [assembly]
- `average_twins` with no tree is `missing/incorrect tree`, and while running is
  the usual running error. A multiway flag bit is `heads-up trees only (this is a
  multiway tree)`. The walk returns without printing unless the root type byte is
  4, which a hiros tree is not, so the reply is only the end string. [assembly]
- `estimate_rebuild_tree` adds `(max_threads + 70) << 21` to `max(0, new_size - old_size)`.
  With OpenMP's control block absent, max threads is 1, so the margin print is 142 MB.
  Only a decision with at least two actions changes size with the algorithm flag.
  `auto` and `v4_small` use flag `0x80000000` (not the 0 `set_algorithm auto` stores).
  For width 1081 and two actions the node is 10960 bytes (`v4_small`), 13104 (`pio_cfr`),
  4464 (`original_pio` or flag 0), 17424 (`v4_large`). A river decision uses width 1081
  because a 5-card board blocks 245 combos and the strength table starts at index 245;
  a shorter board uses 1326. The per-pair table that `sub_140054990` reads was not dumped.
  Both the success line and the not-enough-memory line are followed by `ok!`, and neither
  aborts. [assembly]
- `calc_eq` / `calc_eq_pp` equity is `(wins + 0.5 * ties) / matchups` against the other
  player's range, summed over every runout, with card removal. A flop doubles both
  buffers before the `* 0.5` on the numerator, so the ratio is unchanged and the weight
  line doubles. `calc_eq` then zeroes a matchup below half the smallest positive villain
  weight, zeroes the denominator where the requested range is 0, and prints two `%.9g`
  lines (ratio, then denominator times hero weight). A bad board does not abort.
  `calc_eq_pp` prints `EV: %f` (the weight-average of the percents, skipping non-finite
  products) and `%s: %.2f; %.2f` in descending equity/weight. Ties in that sort are not
  ordered by Pio's comparator, which returns -1 both ways; hiros keeps combo order.
  [ghidra]
- `set_mes`'s only private callee, `0x14008c8e0`, zeros three 1,326-float
  buffers and calls `0x140089720`. The fill writes a pure strategy: at the
  named player's nodes the action is the strict
  maximum of the child values, a tie keeps the lowest index, and the row is 1 and 0s in
  `strat_sum`. Regrets are not written, so the next DCFR iteration still regret-matches
  the old regrets. The fill's chance node multiplies by `1 / (48 - street)`; that scale
  was not copied, so a flop or turn uses hiros's card-removal chance weight. The `pio_cfr`
  layout branch of the fill was not copied. [ghidra] [assembly]
- `step_done` shrinks a step-size float, stores it, and passes it into `step_done_1`.
  A street-0 `go` applies this schedule. The postflop worker does not. The float starts as `step_size`, or as the value
  read when `adjust_mode == 1`. A compare-equal to 0 replaces it with 0.2 (`0x3e4ccccd`).
  Let n be the counter after it increments. Then `min` with 0.1 once n > 20, 0.05 once
  n > 40, 0.03 (`0x3cf5c28f`) once n > 60, 0.02 (`0x3ca3d70a`) once n > 80, and 0.01
  (`0x3c23d70a`) once n > 100. Once n > 150, `min` with 0.0075 (`0x3bf5c28f`) while
  n < 201, otherwise replace the float with `1/n`. Then `max` with 0.001 (`0x3a83126f`).
  That float is the `step` in the acting-player smoother below (`xmm6`). It is not the
  Brown–Sandholm discount. It does not appear in `sub_14008f4e0`. [ghidra] [assembly]

## Iteration [assembly]

On a flop, turn, or river the solver thread calls `0x1400f0820`, not `step_done`.
The four targets are in "Which input reaches which update" above. `step_done`
(`0x1400f1410`) runs when the tree's street byte is 2 or less. It caps the step
float and calls `step_done_1` (`0x14012d290`) twice, player 0 then player 1.
`step_done` does not compare `0x8000`, `0x1000000`, `0x40000000`, or `0x80000000`.
`step_done_1`'s own compares do not either. The callees do.

`step_done_1` switches on the type byte at `+0x26`:

- 3, terminal, at `0x14012f31a`. The value copied out is `0x7ec` bytes.
- greater than 3, the type-4 root, at `0x14012f012`.
- 2, chance, at `0x14012da4d`. The prefix matches the decision arm
  through the second `0x14014c650`: two `0x2a4` zeros, `0x14013b4f0`
  with only `rcx = rbp-0x2a30` and `rdx` the saved second argument,
  the same two `fold_class_mean` plane selects, then `0x14014c650`
  with `rdx = rbp-0x7d30`. `r15` is `rbp-0x94a8` and `r13` is
  `rbp-0x9208`. The `0x140` stride from `rbp-0x9488` stores `ymm0`
  at `rbp-0xa270`. The float at `rbp-0x9208` is copied into `xmm6`,
  `memset` zeros `0x7ec` at `rbp-0x99f0`, and `0x14014c650` is called
  with `rdx = rbx`. The group count
  `((r13 - r15 - 0x20) >> 5) + 1` is 21. `andl $7` leaves 5, so the
  `je` at `0x14012dc6d` takes the five-group peel into `ymm0`. Residue
  0 jumps to the `0x100` loop at `0x14012dd09`. Residues 1 through 6
  add that many 32-byte pairs (`r12` starts at `rbp-0x94a8`) and join
  the loop. Residue 6 falls through at `0x14012dc73`. Residue 7
  takes that `jne` to `0x140130a35`. That stub loads 32 bytes from
  `(%r15)` into `ymm0`, sets `r12` to `r15 + 0x20`, and jumps to
  `0x14012dc79`. Residue 6's fall-through and that jump both add
  one 32-byte group from `r12` into `ymm0` there. Residues 5, 4,
  3, 2, and 1 each add one more group and then test `r12 == r13`.
  The loop leaves when `r12 == r13`. At
  `0x14012ddc7` the reloaded stride sum `ymm5` is stored at
  `rbp-0xa290` and the peel sum `ymm0` at `rbp-0xa270`. The float at
  `rbp-0x9208` is copied into `xmm11`, then `memset` zeros `0x7ec`
  again. `cmpw $0, 0x28(%rsi)` / `je` at `0x14012de03` is the child
  count 0 path already below. A nonzero count zeros `0x2970` bytes at
  `rbp-0x7d30`, loads the qword at the saved second argument's `+0x18`
  into `r15`, and calls `0x1400b4870`. No argument register is set for
  that call in this window. A second `cmpw $0, 0x28(%rsi)` / `je` at
  `0x14012de3d` goes to `0x14012e7aa` when the count is 0. The nonzero fall-through reloads `ymm4` from
  `rbp-0xa290`, sets `r10` to `rbp-0x91f0`, shifts `r15` right by 5,
  and finishes both 169-lane sums. Lanes 0 through 167 are the
  ymm reduction. Lane 168 of the stride sum is the float saved in
  `xmm6` before the second `0x14014c650`. Lane 168 of the peel sum
  is the float saved in `xmm11` after that peel. The quotient of
  those sums is divided by the quotient plus `0.05`
  (`0x3d4ccccd` at `0x14035fc94`) and multiplied by `1.05`
  (`0x3f866666` at `0x14035fc98`). The product stays in `xmm12`.
  Child 0 is `*(*(node+0x10))`. `memset` zeros `0x2970` bytes at
  `rbp-0x53b0`. `0x14013b4f0` copies the saved second argument into
  `rbp-0x2a30`. `0x140001770` is called with `rcx = child+0x20`,
  `rdx = rbp-0x2a30`, `r8 = rbp-0x1578`, and `r9d = 0`.
  `0x1400b7df0` is called with `rcx = rbp-0x91f0` and `rdx` the
  fifth argument saved before `rbx` became the child. `edi` is the
  child street. `0x1400b4870` (`ret` `0x1400b487d`, next function
  `0x1400b4880`) returns 1 when the qword at `0x1403b3c20` is
  nonzero and 0 otherwise. A nonzero return jumps to
  `0x14012ff1c`. That block calls `0x1400b4f70` with
  `rcx = child+0x20` and `rdx = rbp-0x91f0`, then jumps to
  `0x14012df73`. A zero return falls into that same sum.
  The sum reads the bytes from
  `rbp-0x91f0` to `rbp-0x7d50` in 15 trips of `0x160`, then adds
  the four floats at `rbp-0x7d50` and the two at `rbp-0x7d40`.
  `vcomiss` against 0 takes `jae 0x14012e788` when that sum is
  ordered and at least 0. A sum below 0,
  or an unordered sum, divides `1326.0` (`0x44a5c000` at
  `0x14035fc9c`) by the sum and multiplies that broadcast through
  the same span, including the pair at `rbp-0x7d40`. The sum is
  stored at `rbp-0x99f4`. `0x1402ca500` is called with
  `rcx = 0x140124fe0`, `rdx = rbp-0x9a20`, `r8d = 0`, and
  `r9d = 0`. That call was not entered. On return the sum is
  multiplied by the float at `0x14035fca0` (`01 b2 45 3a`,
  f32(`1/1326`)). A multiply of `rbp-0x53b0` by that broadcast,
  and a `vmaxps` against 0 of the plane `0x14b8` bytes later,
  starts at `0x14012e230`. `rdi` begins at `rbp-0x53b0` and
  `rdx` is `rbp-0x3f10`, so the `0x160` stride runs 15 trips and
  leaves when `rdi == rdx` (`jne` at `0x14012e4b3`). The four
  tail floats at `rbp-0x2a58`, `rbp-0x2a48`, `rbp-0x3f10`, and
  `rbp-0x3f00` are then multiplied by the same `1/1326` broadcast.
  The first two of those products are `vmaxps` against 0. A
  nonzero `r14d` jumps to `0x14012ff48`, which calls `0x1400b5420`
  twice (`rdx = rbp-0x53b0`, then `rdx = rbp-0x3ef8`, both with
  `rcx = r12`) and jumps to `0x14012e51c`. A zero `r14d` falls
  into that address. `rbx` there is still `rbp-0x53b0`, set at
  `0x14012e1e5`. The scale loop advances `rdi`, not `rbx`, and
  both calls preserve `rbx`. `xmm11` at this join is the float
  loaded at `0x14012df17` from `*(child+8)+0x570`, not the
  earlier quotient. The loop at `0x14012e540` multiplies groups
  from `rbx` by a broadcast of `xmm11` and adds them into `r12`,
  which starts at `rbp-0x7d30`. Both pointers advance by `0xa0`.
  It leaves when `r12 == rbp-0x6890` (`jne` at `0x14012e70a`).
  Each trip also reads and writes `0x14b8` bytes ahead of those
  pointers; those lanes were not listed one by one. The tail
  adds the same broadcast times the next 16 bytes at
  `rbp-0x3f10` and the next 8 bytes at `rbp-0x3f00` into
  `rbp-0x6890` and `rbp-0x6880`. It also adds the broadcast
  times the 8 bytes at `rbp-0x2a48` into the 8 bytes at
  `rbp-0x53c8`, and times the 8 bytes at `rbp-0x2a58` into
  `rbp-0x53d8`. The store at `rbp-0x53d8` is 16 bytes and the
  high 8 stay the old value. Execution falls through into
  `0x14012e788`. `r14d` is still the return of `0x1400b4870`
  on the path that tested it, so the `0x14012ff48` call is the
  nonzero-global path. An ordered sum of at least 0
  (`0x14012e788`) adds 1 to the child index and jumps back to the
  child load at `0x14012def8` while the index is below the child
  count. That block does not run the `xmm11` add. The finished
  walk, and the earlier zero-count jump, both reach
  `0x14012e7aa`. `rbx` is reloaded from `rbp-0xa270` and `rdi`
  from `rbp-0xa2d0`. Those slots were stored at `0x14012deae`
  and `0x14012debd`, before the child loop, and they are still
  the fifth and fourth arguments. The loop at `0x14012e7c0`
  reads six sign-extended dwords per trip from the qword at
  `0x140370020` and advances that pointer by `0x18`. `r13`
  starts at `rbp-0x7d30` and also advances by `0x18`. It leaves
  when `r13 == rbp-0x6878` (`jne` at `0x14012e979`), which is
  221 trips and 1,326 dwords. For combo `i` the float at
  `rbp-0x7d30 + 4*i` is added into `(rbp-0x974c)[id]` and the
  float at `rbp-0x7d30 + 0x14b8 + 4*i` is added into
  `(rbp-0x94a8)[id]`, where `id` is that dword. `memset` then
  zeros `0x2a4` bytes at `rbp-0x53b0` and at `rbp-0x2a30`.
  `0x14014c650` is called with `rcx` the qword at
  `0x14036fff0`, `rdx` the fifth argument, `r8 = rbp-0x2a30`,
  and `r9 = rbp-0x53b0`. `rdi` is copied into `rbx` after `rdx`
  is set. A multiply of `(%rdi)` into the 169-float groups
  starts at `0x14012e9d5`. `r13` starts at `rbp-0x972c`
  and `r15` is `rbp-0x94ac`. The loop adds `0xa0` to `r13`
  and leaves when `r13 == r15` (`jne` at `0x14012eb5f`),
  four trips. `rdi` is then replaced with `rbp-0x53b0`.
  `rdx` is set to `rbp-0x974c` at `0x14012eb65`. `ymm8` and
  `ymm0` are zeroed, `xmm12` is loaded from `rbp-0x94ac`, and
  `xmm11` is loaded from `rbp-0x9208`. `r12` is `rbp-0x5110`.
  `rax` copies `rdx`. `ymm4` copies the zero `ymm8`. `xmm7`
  is loaded from `0x2a0(%rdi)` while `rdi` is still the fourth
  argument, and `rdi` is then replaced with `rbp-0x53b0`. The
  loop at `0x14012eba2` adds `0x60` to `rdi`, `rax`, and `rbx`
  on every trip. `rbx` on entry to that add was not re-read
  here. Each trip takes `vrcpps` and one Newton step
  `y*(2-x*y)`, masked by `vcmpneqps` against the zeroed
  `ymm4`, and writes the products through `rax`. `cmpq %r12, %rdi`
  / `jne 0x14012eba2` at `0x14012ed48` repeats while
  `rdi != rbp-0x5110`, which is seven trips. `rdx` is not
  written in the body, so it stays `rbp-0x974c`. After the
  loop the low lane of `xmm11` is the sum of the eight `ymm0`
  lanes. The float at `rbp-0x9208` is reloaded into `xmm0`.
  `vcomiss` against 0 takes `jne 0x1401302ca` at `0x14012ed7f`
  when that float is ordered and nonzero. That edge loads
  the float at `rbp-0x5110`, divides it by `xmm0`, sets
  `xmm3` to `xmm0` times the quotient, replaces `xmm0` with
  the quotient, and jumps to `0x14012ed89`. Equal or
  unordered falls through `0x14012ed85`, which copies the
  reloaded float into `xmm3`. Both edges multiply `xmm3` by
  `xmm7`, store `xmm3` to `rbp-0x9208`, store `xmm0` times
  the float at `rbp-0x94ac` back to `rbp-0x94ac`, and add
  `xmm3*xmm7` onto the `ymm0` sum. `vcomiss` of that sum
  against f32 `1e-6` (`0x14035fc70`) takes `jbe
  0x14012f00a` at `0x14012edb2` when the sum is ordered at
  most `1e-6` or unordered. The ordered-above path reduces
  `ymm9` into `xmm12`, `ymm10` into `xmm6`, and `ymm8` into
  `xmm0`, after multiplying the register copies of
  `rbp-0x94ac` and `rbp-0x9208` by `xmm7`. It divides
  `xmm12` by `xmm6` and `xmm0` by `xmm11`, and broadcasts
  the difference of those quotients. `r8` is 21, so
  `andl $3` leaves 1 and only the one-group peel at
  `0x14012eedd` runs. The 169 floats that begin at
  `rbp-0x974c` are increased by that broadcast times the
  169 floats that begin `0x2a4` bytes later, at
  `rbp-0x94a8`. The first 32 bytes are the peel. `rdx`
  then advances by `0x80` from `rbp-0x972c` until it equals
  `rbp-0x94ac`, which is five trips. Lane 168 is the scalar
  at `0x14012eff2`: the float at `rbp-0x94ac` is increased
  by the broadcast times the float at `rbp-0x9208`. The
  `jbe` target is the `vzeroupper` at `0x14012f00a`, and
  the finished scale falls into it. That joins
  `0x14012f4a5`, which calls
  `clear_type2_bits01_or_type4_dword` with `rcx = rsi`,
  copies `0x7ec` bytes from `rbp-0x99f0` onto the saved
  first argument, and jumps to the epilogue at
  `0x14012f35d`. `0x140124fe0` (`pushq %r12`, tail `jmp
  0x1402c6990`) reads its `rcx` as a record. It calls `0x1402ca8c0`
  and, when `al` is 0, skips to that tail. Otherwise a float at
  `record+0x2c` that is ordered-below `1.0` (`0x14035fc68`) makes
  the stack float 0. Every other compare passes
  `0.65` (`0x3f266666` at `0x14035fc6c`) divided by `record+0x1c`
  and multiplied by `record+0x20`. Both arms call `0x1400ae430`.
  `0x1402ca500`, `0x1402ca8c0`, and `0x1402c6990` were not entered.
  The worker body is the chance-arm section below.
- 0 or 1, a decision. The fall-through at `0x14012d33f` zeros
  `0x2a4` bytes at `rbp-0x7d30` and at `rbp-0x53b0`, calls
  `0x14013b4f0` with `rcx = rbp-0x2a30` and `rdx` the saved
  second argument, then calls `fold_class_mean` twice. The
  first source is `rbp-0x2a30 + player * 0x14b8` and the
  destination is `rbp-0x53b0`. The second destination is
  `rbp-0x7d30` and its source is `rbp-0x2a30 + 0x14b8` when
  the player dword is 0, otherwise `rbp-0x2a30` (`cmpl $1` /
  `sbb` / `andl $0x14b8` at `0x14012d3b0`). It then calls
  `0x14014c650` with those two destinations, `r8 = rbp-0x974c`,
  and `r9 = rbp-0x94a8`. A pointer walks from `rbp-0x9488` by
  `0x140` until it equals `rbp-0x9208`, adding the ymm groups
  along that stride. `r12` stays `rbp-0x94a8` from `0x14012d355`.
  The sum `ymm9` is stored at `rbp-0xa270`. The float at
  `rbp-0x9208` is copied into `xmm8`, then `memset` zeros `0x7ec`
  at `rbp-0x99f0` (through `rbp-0x9204`). `0x14014c650` is called
  again with `rcx = rbp-0x53b0`, `rdx = rbx`, `r8 = rbp-0x974c`,
  and `r9 = rbp-0x94a8`. The group count
  `((r13 - (rbp-0x94a8) - 0x20) >> 5) + 1` is 21. `andl $7` leaves
  5, and the `je` at `0x14012d57c` takes the five-group peel.
  Residue 0 jumps to the `0x100` loop at `0x14012d61c`. Residues
  1 through 6 add that many 32-byte pairs into `ymm1` and join the
  loop. Residue 7 takes `jne` at `0x14012d586` to `0x140130a21`.
  That stub is the load-and-jump named with the product peel
  below, and its target falls into this same `r12 == r13`
  store. The loop leaves when `r12 == r13`. At
  `0x14012d6d8` the reloaded stride sum is stored at `rbp-0xa290`
  and `ymm1` at `rbp-0xa270`. The float at `rbp-0x9208` is copied
  into `xmm11`, then `memset` zeros `0x7ec` again. The uint16 at
  `node+0x28`, times `0x14b8`, is rounded up to a multiple of 16
  and passed in `rax` to `0x1402f3750`. `0x14013b4f0` is then called
  with `rcx = rsp+0x40` and `rdx` the node. `movzbl 0x26(%rsi)`
  compared with the player at `0x14012d74b` takes `je 0x14012f4cb`
  when the type byte equals the player. That is the arm a river
  decision runs. A river tree has no chance node. When the type
  does not match, `cmpw $0, 0x28(%rsi)` / `je` at `0x14012d759`
  goes to `0x140130a60` if the child count is 0. That target is
  `vzeroupper` and `jmp 0x14012da28`, the shared `0x7ec` copy,
  with no multiply walk. Otherwise `r12` is the new stack buffer, `r13d` is
  cleared, and a multiply walk starts at `0x14012d75f`. Its first
  store is the first 32 bytes of that buffer times the first 32
  bytes of `rbx`, written at `(%r15)`. `r15` is still `rbp-0x7d30`.
  The products run through lane 167 (`r9 == 0x2a0` at
  `0x14012d986`). Lane 168 is the scalar product of `0x2a0(%rbx)`
  and `0x2a0(%r12)`, stored at `rbp-0x7a90`. The arm then calls
  `0x14012d290` on that child: `rcx = rbp-0xa230`, `rdx` the saved
  second argument, `r8` the child, `r9` the fourth argument, the
  fifth argument `rbp-0x7d30`, the sixth the player, and the last
  two the saved `xmm6` and `xmm7`. `0x140308b38` copies `0x7ec`
  bytes from `rbp-0xa230` to `rbp-0x2a30`. `0x140003630` is called
  with `rcx = rbp-0x99f0` and `rdx = rbp-0x2a30`. It adds the
  second and third 169-float groups of `rdx` into the same groups
  of `rcx` and leaves the first group unchanged. The second group
  starts at `+0x2a4` and the third at `+0x548`. A ymm pair covers
  `+0x2a4` and `+0x548` before the loop. The loop starts `rax` at
  `rcx+0x2c4` and `r8` at `rdx+0x2c4`, adds `0x80` to both, and
  adds 32-byte groups from `r8` into `rax` on each plane. `r10`
  is `rcx+0x544`. `jne` at `0x14000385a` repeats from
  `0x1400036c0` while `rax != r10`, five trips, through
  `+0x543` and through `+0x7e7`. One `vaddss` then adds
  `0x544(%rdx)` into `0x544(%rcx)` and `0x7e8(%rdx)` into
  `0x7e8(%rcx)`. `vzeroupper` and `ret` are at `0x140003890`
  and `0x140003893`. `r12` advances by `0x14b8` and the child index advances
  by 1. `jg` at `0x14012da22` repeats while the index is below the
  child count. The finished arm copies `0x7ec` bytes from
  `rbp-0x99f0` to the saved first argument, restores `rsp` from
  `rbp-0xa2f0`, and jumps to the epilogue at `0x14012f35d`.
  `0x14012f4cb` rounds `child count * 0x2a4` and
  `child count * 0x14b8` up to multiples of 16, probes each, and
  keeps `rsp+0x40` of the first probe at `rbp-0xa2e0` and of the
  second at `rbp-0xa2e8`. A zero child count jumps to `0x140130ab6`.
  That stub loads `node+0x18` into `rbx`, stores it at `rbp-0xa2d8`,
  clears `eax`, and jumps to `0x14012fe78`, the flag-bit test. It
  does not take the saves that follow the `je`. The other edge saves
  the old `rbx` at `rbp-0xa2f8` and
  `rbx` becomes the node-copy pointer from `rsp+0x40` of the
  decision arm. A zero width at `node+0x2a` jumps to `0x14012ff30`.
  Widths 1 through 7 (`width - 1 <= 6`) jump to `0x140130a68`.
  That stub clears `r10d` and `eax` and jumps to `0x14012f8a5`,
  where `r9d` is still the width. `r11d` becomes that width.
  `jbe` at `0x14012f8b3` takes the scalar products at `0x14012f8e9`
  when `width - 1` is at most 2. A wider value in that range takes
  the four-float product and then the same scalar. A wider node shifts the width right
  by 3 and peels that count masked with 7. Residue 7 is
  `0x1401309ef`. It multiplies one 32-byte group from `rdi`
  by one from `rbx`, stores the product at `(%r15)`, sets `r14d` to `0x20`
  and `rdx` to `rbp-0x7d10`, and jumps to `0x14012f5ea`.
  That target multiplies the next 32 bytes of `rdi` and
  `rbx` at `r14`, stores the product at `rbp-0x7d10`, adds
  `0x20` to `r14`, and falls into the next peel. It does
  not leave the product loop. The fall-through into the
  same address, when the masked peel count is 6, still has
  `r14` at 0 and `rdx` equal to the `r15` copied at
  `0x14012f590`. `0x140130a21` loads 32 bytes from `rax`,
  sets `r12` to `rax+0x20`, and jumps to `0x14012d58c`.
  That target adds 32-byte groups from `r12` into `ymm1`
  until `r12 == r13`, then falls into the store at
  `0x14012d6d8`. Each peel block in this window
  multiplies 32 bytes from the fourth argument (`rdi`) by 32 bytes
  from `rbx` and stores the product at `rbp-0x7d30` upward. The
  `0x100` loop leaves when the byte cursor equals
  `(width >> 3) << 5`. A width that is a multiple of 8 jumps to
  `0x14012ff30`, and so does a zero width. That block stores two
  ymm values and jumps to the call at `0x14012f975`. A remainder
  of at least 4 multiplies four floats
  from `rdi` and from the node copy into `rbp-0x7d30`. At most
  three scalar products follow. The arm then calls `0x14012d290`
  on child 0: `rcx = rbp-0xa230`, `rdx` the saved second argument,
  `r9 = rbp-0x7d30`, the fifth argument the saved original `rbx`,
  and the sixth the player. `0x140308b38` copies `0x7ec` bytes
  from `rbp-0xa230` to `rbp-0x2a30`. Flag bit `0x4000000` of
  `node+0x18` jumps to `0x14012ff6e`. A zero width there jumps to
  `0x1401311d6`: `r12` gains 1, and while `r12` is below
  the uint16 at `node+0x28` it jumps to `0x140130ad9`.
  Otherwise `r12` is reloaded from `rbp-0xa2e8` and
  execution jumps to `0x14012fe8c`. `0x140130ad9` adds
  `0x14b8` to `rbx`, stores `r12d` at `rbp-0xa248`, adds
  `0x52e` to `rbp-0xa270` and `0x2a4` to `rbp-0xa290`, and
  jumps to `0x14012f975`. `0x14012fe8c` calls `0x14013d6c0`
  with `rcx` that reloaded `r12` and `rdx` the node, then
  `0x140139180` with `rcx` the node and `rdx` `r13`, then
  `0x14013d6e0` with `rcx` the same `r12` and `rdx` the
  node. `rsp` is restored from `rbp-0xa308` and execution
  jumps to `0x14012da28`. A width whose predecessor
  is at most 6 clears `r10d` and `r11d` and joins the
  remainder at `0x140130204`. A wider width broadcasts
  the float at `([node+8]) + 0x530 + 4 * (dword at
  rbp-0xa248)` and adds that times group 2 of the block
  at `rbp-0x2a30` into group 1. Group 2 is `+0x548` and
  group 1 is `+0x2a4`. The group count is `width >> 3`.
  A width that is a multiple of 8 jumps to `0x14012fa23`.
  The other widths run a remainder of at most seven lanes,
  the same add, and jump to `0x14012fa12`. That address
  is the width test that jumps to `0x140130aac` when
  `width - 1` is at most 6. When that flag bit is clear, a
  zero width jumps to `0x140130ac8`. That stub reloads the child count,
  adds 1 to `r12`, and `jle`s to `0x14013118f` when `r12` is at
  least the count. `0x14013118f` reloads `r12` from `rbp-0xa2e8`,
  stores `r11` at `rbp-0xa2d8`, reloads `ymm1` from `rbp-0xa2b0`
  and `ymm0` from `rbp-0xa2d0`, and jumps to `0x14012fe78`.
  Otherwise the stub adds `0x14b8` to `rbx`, stores `r12d` at
  `rbp-0xa248`, adds `0x52e` to `rbp-0xa270` and `0x2a4` to
  `rbp-0xa290`, and jumps to `0x14012f975`. Widths 1 through 7
  jump to `0x140130aac`, which clears `eax` and `r11d` and jumps
  to `0x14012fc75`. `r10d` is still the width stored at
  `0x14012fa16`. The subtract of the cleared `eax` leaves that
  width, and `width - 1 <= 2` takes the scalar at `0x14012fd03`
  with `r11d` still 0. A wider width shifts right by 3. `r9d`
  is that width, reloaded from `node+0x2a` at `0x14012f9d0`.
  The peel at `0x14012fa5e` runs when bit 0 of `width >> 3` is
  set. Otherwise execution jumps to the `0x40` loop at
  `0x14012fb18`. `r11` is `rbx + ((width >> 3) << 5)`. The loop
  leaves when `rcx == r11` (`jne` at `0x14012fc5a`). One trip
  covers 16 floats. The eight floats at the child cursor are
  multiplied by the eight floats at `+0x2a4` of `rbp-0x2a30`
  and added into `rbp-0x974c`, and multiplied by the eight
  floats at `+0x548` and added into `rbp-0x94a8`. The `+0x2a4`
  source is also stored through the cursor that starts at
  `rbp-0xa290`. The next eight floats in the same trip repeat
  that pair. `eax = (width >> 3) << 3`
  then `je`s to `0x140130a72` when that equals `r10d`.
  `0x140130a72` reloads the child count from `node+0x28`, adds 1
  to `r12`, and `jle`s to `0x14012fe71` when `r12` is at least
  the count. That target reloads `r12` from `rbp-0xa2e8` and
  falls into the flag test. Otherwise it adds `0x14b8` to `rbx`,
  stores `r12d` at `rbp-0xa248`, adds `0x52e` to `rbp-0xa270`
  and `0x2a4` to `rbp-0xa290`, and jumps to `0x14012f58d`. A
  remainder of 1, 2, or 3 jumps to the scalar at `0x14012fd03`.
  A larger remainder multiplies four floats from `rbp-0x2a30`
  and from the node copy into `rbp-0x974c` and `rbp-0x99f0`,
  and stores the `rbp-0x2a30` group through the pointer at
  `rbp-0xa2e0`. The `0xa9 * r12` term there is the second probe
  pointer, not a child index. A remainder divisible by 4 jumps
  to `0x14012fe43`. The scalar does one pair of products with
  strides `0x52e * (rbp-0xa248)` and `0xa9 * (rbp-0xa248)`.
  `rbp-0xa248` is the 0 stored at the start of this arm.
  `r9d` at `0x14012fd7e` is still the width. `jge` there goes
  to `0x14012fe43` when the next index is at least the width.
  Otherwise one more product runs, `r11d` grows by 2, and a
  second `jge` skips a third product on the same test. All of
  those edges join `0x14012fe43`. That block adds 1 to `r12`,
  adds `0x14b8` to `rbx`, adds `0x52e` to `rbp-0xa270`, and
  adds `0x2a4` to `rbp-0xa290`. `jg` at `0x14012fe6b` repeats
  from `0x14012f562` while `r12` is below the child count.
  `r12` was cleared at `0x14012f53e`, so the repeat is the
  next child. After the last child, flag bit 0 of
  `node+0x18` is tested (`andl $1` at `0x14012fe7f`). Clear
  jumps to `0x1401302e3`. On that edge `r11d` is 0 and
  `eax` is still the child count from `node+0x28` at
  `0x14012fe43`. A zero width jumps to `0x14012fe89`, the
  `vzeroupper` and the three calls below. A nonzero width
  adds the horizontal sum of `ymm0` into `xmm8` and the
  horizontal sum of `ymm1` into `xmm11`. `ebx` is
  `(uint16 at node+0x38 << 16) | uint16 at node+0x32`, plus
  the uint16s at `node+0x2e` and `node+0x30`. `xmm4` is
  `xmm11 / xmm8` before `ebx` is converted, and `xmm10`
  becomes `(xmm4 / (xmm4 + 0.02)) * 1.02`. The f32 `0.02` is
  at `0x14035fc74` and the f32 `1.02` is at `0x14035fc78`.
  `vcvtsi2ss` then writes `ebx` into `xmm11`. That conversion
  is not an input of the quotient. Execution jumps to
  `0x1401303fe` and skips the increment, so the index in
  `r11` starts at 0. `rsi` is reloaded from `rbp-0xa300`,
  which was set to `rbp-0x99f0` at `0x14012d404` and is not
  stored again before this walk. The float at `rsi+0x548`
  is lane `r11` of the 169 floats at `rbp-0x94a8`. It is
  compared with f32 `0.01` at `0x14035fc7c`. `jbe
  0x1401303e1` when it is ordered at most `0.01` or
  unordered. A non-null `node+8`, saved at `rbp-0xa290`,
  whose byte at index `r11` is nonzero also takes that
  advance, and so does a zero `eax`. A null `node+8` does
  not itself advance. The advance adds 1 to `r11` and 4 to
  `rsi`, `r10`, `r8`, and `rdx`. `r8` started as the pointer
  at `rbp-0xa2e0`, `rdx` is a copy of `r13`, and `r10` is
  `r13 + eax * 0x14b8`. `jle 0x140130a4a` when the width is
  at most the new index, so the indices run through
  `0 .. width-1`. `0x140130a4a` reloads `r12` from `rbp-0xa2d0`
  and `rsi` from `rbp-0xa248`. Those slots were stored at
  `0x14013031e` and `0x140130335` from the `r12` loaded at
  `0x14012fe71` and from the node, before `rsi` became
  `rbp-0xa300`. It then `vzeroupper`s and jumps to
  `0x14012fe8c`, the `0x14013d6c0` call, skipping the
  `vzeroupper` at `0x14012fe89`. A lane that
  is not skipped and whose saved `eax - 1` is at most 6
  jumps to `0x14013117e`. That block clears `ebx`, `ecx`,
  `xmm0`, and `xmm7`, then jumps to `0x1401306d8`. The
  bytes after that jump are other targets. A larger child
  count tests bit `0x20` of `(eax >> 3) * 0x1520`. That
  bit is clear when `eax >> 3` is even, and the clear edge
  jumps to `0x14013052a`. The odd edge first updates eight
  floats at stride `0x2a4` from the current `r8`. Each
  float is reduced by the broadcast of `rsi+0x2a4`, which
  is the same lane of the 169 floats at `rbp-0x974c`. The
  difference is stored back, and `max(difference, 0)` is
  kept. `ymm9` is the zero written at `0x1401303a3`. The
  quotient in `xmm10` is not an input of this subtract.
  The even loop at `0x14013052e` does the same update on
  two groups of eight and adds `0x2a40` to `rbx`. It
  leaves when `rbx` equals `r8 + (eax >> 3) * 0x1520`.
  The sum of those `max(difference, 0)` groups is then
  reduced to the low lane of `xmm0`. `r15d` is
  `(eax >> 3) << 3` from `0x140130396`. `ebx` becomes that
  same value at `0x1401306b8`. When `r15d` equals `eax`,
  `je` at `0x1401306cf` goes to `0x140130802`. Otherwise
  `ecx` is `r15d` and `edi` is `eax - ebx`. `jbe` at
  `0x1401306e4` goes to `0x14013077d` when `edi - 1` is at
  most 2, so the remainder count is at most 3. That edge
  skips the four-lane block and the `addl` at `0x14013077a`.
  A larger remainder broadcasts `xmm8` and builds
  `r12 + 4 * (r15d * 0xa9 + r11)`. `r12` is the copy of
  `rbp-0xa2e0` made at `0x1401303ab`. `r11` is still the
  lane index: it is not written between `0x1401303fe` and
  this address, and `0x14013042e` has stored that index at
  `rbp-0xa238`. The four lanes sit at offsets `0`, `0x2a4`,
  `0x548`, and `0x7ec`. Each is reduced by the broadcast.
  The difference is stored back and `max(difference, 0)` is
  kept. Those four maxima are added onto the four-wide
  partial from `0x1401306b4` and reduced into `xmm0`,
  replacing the scalar sum from `0x1401306d0`. `andl $3`
  at `0x14013070f` is the last flag write before `je` at
  `0x140130774`. That `je` goes to `0x140130802` when the
  remainder count is a multiple of 4. Otherwise `ecx` gains
  the multiple-of-4 part and execution falls into
  `0x14013077d`. There the dword reloaded from `rbp-0xa238`
  is the lane index stored at `0x14013042e`, not the second
  argument. Up to three lanes, at `ecx`, `ecx+1`, and
  `ecx+2`, load `r12 + 4 * (index * 0xa9 + lane)`, subtract
  `xmm8`, add `max(difference, 0)` into `xmm0`, and store
  the raw difference. `jle` or `jge` leaves for `0x140130802`
  when the next index would reach `eax`. `0x140130802`
  zeroes `xmm7` and `vcomiss`es it with `xmm0`. `je` at
  `0x14013080a` returns to the lane advance at `0x1401303e1`
  when that sum is ordered-equal to 0 or unordered. The
  ordered-nonzero edge copies `r10` to `rbx`, `rdx` to `rcx`,
  and `r8` to `r9`. Those three registers are not written
  between the lane setup at `0x140130325`–`0x1401303c0` and
  this copy, except the `addq $4` that advances them after
  a finished lane. `rcx` is therefore the node-copy cursor,
  `r9` is the `rbp-0xa2e0` cursor, and `r10` is
  `r13 + child_count * 0x14b8` plus the same lane shift.
  `xmm12` is reloaded as f32 `1.0` (`0x14035fc68`) and
  `xmm5` as f32 `-0.001` (`0x14035fc84`). `xmm8` becomes
  `1.0 - xmm6`. `xmm6` is not written on the equal-player
  path before this point. The low 2 bits of
  `(((r10 - rdx - 0x14b8) >> 3) * 0x1d26ff9d26ff9d27 + 1)`
  select a peel of 0, 1, 2, or 3 lanes. That product is not
  reduced further. A peel lane compares the float at `r9`
  with f32 `0.001` (`0x14035fc80`). Ordered-above stores
  `b + xmm6 * (1 - b)` at the `rcx` cursor, where `b` is the
  float already there. Otherwise `jbe` skips the store when
  `-0.001` is ordered at most that `r9` float or the compare
  is unordered. The remaining edge stores `b * xmm8`. The
  cursors then gain `0x2a4` and `0x14b8`. `je` at
  `0x1401308f2` enters `0x140130b67` when `rcx` has reached
  `r10`. The other edge enters the four-lane loop at
  `0x1401309c5`. Each trip uses the same test on four pairs.
  The compared floats advance by `0x2a4` and the stored
  floats by `0x14b8`. `rcx` gains `0x52e0` and `r9` gains
  `0xa90`. `je` at `0x1401309bf` goes to `0x140130b63`,
  which copies `xmm0` into `xmm1` and falls into
  `0x140130b67`. The ordered-above blend for lanes 2, 3,
  and 4 of a trip is at `0x14013093a`, `0x140130b42`, and
  `0x140130b02`. `0x140130b67` restarts the same three
  cursors: `rbx = r10`, `rcx = rdx`, `r9 = r8`. `xmm8` is
  reloaded as f32 `0.1` (`0x14035fc88`). `xmm5` becomes
  `xmm1 * xmm11`, then `xmm1` is replaced by f32 `-0.005`
  (`0x14035fc8c`) and `xmm4` by f32 `5e-5` (`0x14035fc90`).
  `xmm7` becomes `0.1 * xmm10`. `xmm10` is still the quotient
  stored at `0x1401303d7`. `xmm11` is still the `vcvtsi2ss`
  of `ebx` at `0x1401303b3`. Neither is written again before
  `0x140130b78`. `xmm1` at that multiply is the float loaded
  from `rsi+0x548` at `0x1401303fe`. The four-lane edge copies
  it to `xmm0` at `0x1401308f8` and back at `0x140130b63`.
  The peel-end edge at `0x1401308f2` does not write `xmm1`.
  The ordered-above stub at `0x140131219` writes `xmm4`,
  `xmm0`, `xmm7`, and `xmm2`, stores `b + xmm6 * (1 - b)`,
  and jumps to `0x140130883`. It does not write `xmm1`.
  `xmm12` is still the f32 `1.0` loaded at `0x140130819`.
  `vdivss` at `0x140130bae` sets `xmm0` to `xmm12 / xmm5`
  with no test of `xmm5`, then `xmm5` is cleared. The same
  magic peel selects 0, 1, 2, or 3 lanes. A peel lane sets
  `product` to the `r9` float times `xmm0`. `jbe` skips the
  add when `-0.005` is ordered at most `product` or the
  compare is unordered. The other edge adds
  `max(product * xmm7, -0.001)` to the float at `rcx` and
  stores it. `jbe` then skips the zero when `5e-5` is
  ordered at most that stored float or the compare is
  unordered. The other edge stores 0. The first peel lane's
  skip-zero copies the stored float into `xmm5`
  (`0x1401311fa`) and jumps to `0x140130c06`. The second and
  third add the stored float into `xmm5` (`0x140131175`,
  `0x14013116c`). A stored 0 does not update `xmm5`. The
  four-lane body at `0x140130d97` uses the same two tests.
  Its skip-zero adds the stored float into `xmm5`. Its zero
  edge does not. `rcx` gains `0x52e0` and `r9` gains `0xa90`
  on the path through `0x140130d84`. `je` when `rcx` reaches
  `r10` enters `0x140130dea`. There `vdivss` sets `xmm12` to
  `xmm12 / xmm5` with no test of `xmm5`. `jbe` at
  `0x140130df5` goes to `0x1401311f3` when the dword at
  `rbp-0xa270` is at most 6. That dword is `eax - 1` from
  `0x140130353`, and `eax` is not written on this walk, so
  the edge is a child count of at most 7. It clears `edi`
  and joins the scalar at `0x140131051`. The other edge
  broadcasts `xmm12` and multiplies groups of 8 floats at
  stride `0x14b8` from `rdx`. The group count is
  `eax >> 3`. One leading group runs when bit `0x40` of
  `(eax >> 3) * 0xa5c0` is set, which is when `eax >> 3`
  is odd, because `0xa5c0 = 0x40 * 0x297` and `0x297` is
  odd. The following loop adds `0x14b80` to `rcx` and
  leaves when `rcx` equals `rdx + (eax >> 3) * 0xa5c0`.
  `edi` then becomes `(eax >> 3) << 3`. Equal to `eax`
  jumps to the lane advance at `0x1401303e1`. The scalar
  remainder multiplies `r13 + 4 * (index * 0x52e + lane)`
  by `xmm12`. The lane is the dword at `rbp-0xa238`. The
  chain covers at most the seven indices `edi` through
  `edi + 6` and then jumps to `0x1401303e1`. It does not
  loop. `0x1401311d6` is reached from a zero width at
  `0x14012ff72`. It reloads the child count, adds 1 to
  `r12`, and jumps to `0x140130ad9` while `r12` is below
  that count. `0x140130ad9` advances `rbx` by `0x14b8`
  and jumps to `0x14012f975`. The other edge reloads `r12`
  from `rbp-0xa2e8` and jumps to `0x14012fe8c`, the
  `0x14013d6c0` / `0x140139180` / `0x14013d6e0` finish.
  The small child-count jump at `0x14013117e` enters at
  `0x1401306d8`, so the copy of `r15d` into `ecx` is skipped
  and both `ebx` and `ecx` stay 0. A re-read of that entry and of
  the eight-wide body at `0x140130443` stores the same per-child
  difference: the lane minus the float at `rsi+0x2a4`, written
  back, with `max(difference, 0)` added into the sum. `vmulss`
  at `0x140130ba1` is `0.1 * xmm10`. `acting_lane` in
  `crates/hiros-cli/src/street0.rs` is that store. It is not
  called from `build_preflop_tree` or from `go`.
  The rows it reads are filled earlier in the same arm. `0x14012d731`
  calls `0x14013b4f0` into `rsp+0x40` before `je` at `0x14012d74e`.
  On a street-0 decision that call is the `0x14013bf40` jump, and
  `testb $0x20, 0x19(%rdx)` / `je` at `0x1401360de` enters
  `0x140136e40` because bit `0x2000` is clear. Type 0 or 1 takes
  `jbe` at `0x140136e4d` to `0x14013766c`. A zero width returns at
  `0x140136dd1` with no store. Otherwise `r8` becomes the child
  count minus 1 (`subl $1` at `0x140137679`) and the copy at
  `0x140136e69` runs. `rcx` is the caller plus `(count - 1) * 0x14b8`.
  The 8-wide body, taken when the width is above 7, and the scalar
  remainder at `0x140137290`, copy `width` floats from `*(node)` into
  the caller at lane indices `0 .. width-1` and write `1.0 - source`
  at the same indices of that last slot. The 1.0 is the broadcast of
  `0x14035fd98`. There is no `vmaxps` in that subtract. Type at most 1
  then takes `jbe` at `0x140137300` to `0x140138388`. A count of at
  most 2 jumps to `0x140137306`, which stores `max(0, lane)` back
  onto that last slot for `width` lanes. The zero is `xmm4` from
  `vpxor` at `0x140136e45`. A count above 2 enters `0x140137c28`
  while the row index runs from 1 up to, but not including,
  `count - 1`. `r13` is still the width (`movl %ebx, %r13d` at
  `0x1401360a1`; this edge does not pass through `movl %ebx, %r13d`
  at `0x140137314`). Each trip copies the next payload row, source
  stride `width` floats (`rsi + width * 4`, then `addq` of that
  byte count), into the caller at output stride `0x14b8`, and
  subtracts that row from the running last slot. `rcx` is not one
  of the pointers advanced at `0x140138030`. The loop then jumps to
  the same `0x140137306` max. The last action the product reads is
  therefore `max(0, 1 - row 0)` when the count is 2, and
  `max(0, 1 - sum of rows 0 .. count-2)` when the count is above 2.
  The max is only that final pass. Lanes `width .. 1325` of each
  1326-float slot are not written. The bit-`0x2000` clear path
  jumps to `0x140136e40` at `0x1401360de`, before the `memset` of
  `0x14b8` bytes at `0x140136100`. That `memset` targets `rsp+0xa0`
  on the other arm. The decision arm does not `memset` `rbp-0x2a30`
  before the load at `0x14012d378`. `fold_class_mean` still adds
  `src[i]` for every combo through 1325, so lanes `width .. 1325`
  contribute whatever bytes are already in the caller buffer.
  The street-0 product reads the `width` lanes.
  On a count of 2 the two width prefixes are `[rbp-0x2a30, rbp-0x278c)`
  and `[rbp-0x1578, rbp-0x12d4)`. Player 0's two `fold_class_mean`
  calls, at `0x14012d3ab` and `0x14012d3c9`, read `[rbp-0x2a30, rbp-0xd0)`
  before any later store into those tails. The stores that exist
  before the first of those calls are the xmm saves at `rbp-0xb0`
  through `rbp-0x40`, the `0x7ec` zero at `rbp-0x99f0` (through
  `rbp-0x9204`), the `0x2a4` zero at `rbp-0x7d30` (through `rbp-0x7a8c`),
  the `0x2a4` zero at `rbp-0x53b0` (through `rbp-0x510c`), and the
  qwords at `rbp-0xa240`, `rbp-0xa238`, and `rbp-0xa2f0`. None of
  those ranges meet `[rbp-0x278c, rbp-0x1578)` or `[rbp-0x12d4, rbp-0xd0)`.
  The prologue zeros `0x7ec` bytes, not the `0xa310` frame.
  `step_done` zeros `0x50000` bytes at `rsp+0x1420` before any
  child (`memset` at `0x1400f14a1`, end `rsp+0x51420`). The
  decision buffer is in the nested frame, allocated below that
  `rsp`. The zero does not cover these tails. `vmovups`
  at `0x14012fa83` later reads `rbp-0x278c` as a child-return group.
  That address is the first byte of the first tail, and the load is
  after both class-mean calls. Those two results are what
  `0x14012d3e6` and `0x14012d52d` scale. `xmm8` and `xmm11` at
  `vdivss` `0x1401303ae` are the sums of those two outputs. A lane
  that passes the test at `0x140130406` multiplies the strategy
  row by that quotient.
  The tails are still an input of the stored row. The second
  `0x14013b4f0`, at `0x14012d731`, stores into `rsp+0x40`
  (`leaq 0x40(%rsp), %r13` at `0x14012d729`). The two sums are
  already in `rbp-0xa290` and `rbp-0xa270` (`vmovaps` at
  `0x14012d6d8` and `0x14012d6f0`) and are reloaded at
  `0x14012d73b` and `0x14012d743`. That load does not rewrite
  the quotient. [assembly]
  [model] The Rust walk takes lanes `169..1325` of each strategy slot as 0.
  That is not an instruction. A later pass reuses the same frame after a
  child return has been written into the start of that tail; this model
  does not replay that reuse. Lanes `0..167` stay the exact divide.
  `go` runs the walk only when no checked count is a positive multiple
  of 25, so `0x140030320` is not entered. The stored row is this model's row.
  `r15` is `rbp-0x7d30` from `leaq` at `0x14012d33f` on the type-below-2
  entry. `0x14012ff30` only saves `ymm0` and `ymm1`, then jumps to the
  call. `0x14012f58d` writes `fourth[lane] * strategy[child][lane]` at
  that buffer for lanes `0 .. width-1` and `movq %r15, %r9` at
  `0x14012f980` passes it as the child's fourth argument. The 8-wide
  product uses `%rbx`, which starts as the strategy base and then
  advances by `0x14b8` at `0x14012fe4b`. The child's fifth argument is
  this decision's fifth, saved at `rbp-0xa2f8`. `memcpy` then puts the child's `0x7ec` return at
  `rbp-0x2a30`. `0x14012fa23`, and the scalar remainder at `0x14012fd03`,
  add `strategy[child][lane] * group1[lane]` into `rbp-0x974c` and
  `strategy[child][lane] * group2[lane]` into `rbp-0x94a8`, and store
  the raw `group1` lane at the regret row. `group1` starts at
  `rbp-0x278c` and `group2` at `rbp-0x24e8`. Both running sums start at
  0: `memset` of `0x7ec` at `0x14012d6f8` is before the child loop.
  A terminal writes its formula over `rbp-0x974c` and leaves the matchup
  source at `rbp-0x94a8`, so the parent regret is that formula and
  `block2` is weighted by that source. With bits 0 and 7 of `node+0x18`
  clear, `0x14013d6c0` and `0x14013d6e0` return without a store. The
  direct `0x140139180` at `0x14012fe9d` copies updated rows
  `0 .. count-2` into `*(node)` at stride `width` and does not write
  row `count-1`. A count of at most 1 or a zero width returns at
  `0x1401391e2` with no store. On the first decision under a type-4
  root the call at `0x14012d3e6` passes `rcx = rbp-0x53b0` and
  `rdx = r15`. Those buffers are the two `fold_class_mean` results
  just written: the player strategy row, then the other strategy row.
  The call at `0x14012d52d` passes that same `rcx` and `rdx = rbx`.
  `rbx` is still the fifth argument loaded at `0x14012d2d7`. The
  type-4 call at `0x14012f0bf` stores `rbp-0x7d30` at `0x20(%rsp)`
  after `fold_class_mean` of the range row selected by the player
  test, so the fifth is a range class mean. It is not the strategy
  class mean in `r15`. Equal ranges do not make those two
  fourth-argument sums the same value. Nothing tests `xmm8`
  before `vdivss` at `0x1401303ae`. The quotient is 1 only when
  the two sums compare equal. The uniform test passes one sum as
  both arguments. That pair is not these two calls.
  A zero sum still forms `xmm10` from the IEEE quotient. A lane
  reads that factor only after `block2` is ordered above `0.01`,
  the gate byte passes, the child count is nonzero, and the
  positive-part sum is ordered and nonzero (`je` at `0x14013080a`
  on an equal or unordered sum). A zero opponent class mean makes
  every `block2` fail that test, so the factor is not written into
  a strategy row and the stored prefix stays the build-time init.
  `acting_child_sums` and `stored_acting_rows` are this fill and this
  prefix. `go` calls them on a street-0 decision under the zero-tail model.
  A type other than the player, with a nonzero child count, multiplies
  the fifth argument by strategy row `k` and passes that product as
  the child's fifth (`0x14012d765` through `0x14012d9d0`). The child's
  fourth stays this node's fourth (`movq %rdi, %r9` at `0x14012d997`).
  `0x140003630` (`ret` at `0x140003893`) then adds the child's second
  and third 169-float blocks into `rbp-0x99f0`. The first pair of
  stores is at `+0x2a4` and `+0x548`, and the scalar lanes are
  `+0x544` and `+0x7e8`. It does not multiply and it does not touch
  the first 169 floats. The next function starts at `0x1400038a0`
  and was not folded. One child added into that zeroed buffer
  returns the child's two groups.
  A non-acting node whose child count is 0 takes `je` at
  `0x14012d759` to `0x140130a60`, which jumps to `0x14012da28`.
  That copies the prologue's zeroed `0x7ec` bytes to the output
  and does not call `0x1401250b0`. The synthetic terminal at
  `0x14012f3a7` is the other zero-count edge, `je` at
  `0x14012de03`.
  `insert` of chip `100` on shorts `50` and `100` builds a type-0
  decision whose children are a type-1 call (shorts `100`, `100`, one
  type-3 grandchild) and a type-3 fold (shorts `50`, `100`).
  `sort_actions` moves the larger short-sum earlier, and `200` is
  already ahead of `150`, so the call stays child 0. Player 0 acts
  there. The acting test is `cmpl %r14d, %r8d` / `je 0x14012f4cb` at
  `0x14012d74b`. `%r8d` is the byte at `+0x26` and `%r14d` is the sixth
  argument, so a type-0 node is acting only for player 0. A child count
  of at most 1 never reaches `0x140136040`. `cmpw $1, 0x28(%rdx)` /
  `jbe 0x14013bc58` at `0x14013b52c` is before those flag tests. A zero
  width returns at `0x14013bc2d` with no store. A nonzero width writes
  the broadcast of `0x14035fd98` into the caller for `width` lanes and
  does not read `*(node)`. Width 169 is 21 groups of eight
  (`vmovups` at `0x14013bcc3`) and the scalar lane at `0x14013bdf7`.
  The call node therefore loads ones. Its terminal's dotted vector is
  the IP class mean times that row. The terminal scale is the 169 ones
  addressed by the qword at `0x14036fff0` (image value `0x1403367c0`).
  A direct type-3 child does not read the acting product. `0x14012f328`
  passes `%rbx`, the fifth, as `%r8` of `0x1401250b0`, and `%rdi` is
  not an argument of that call. The fold is unequal for player 0 and
  writes `group1 = group2 * -float(50)`. The call is equal and writes
  `group1[i] = other * arg3[i] + float(100) * (arg3[i] - arg4[i])`,
  with `other` the float at `[node+8]+8`. Both group2 values are
  `arg4` of `matchup` with scale 1 and that IP mean. The unequal store
  writes only the destination, so group2 stays that fourth-argument
  product. The stored prefix is row 0 after `acting_lane`. The same
  pass then calls `step_done_1` with the sixth dword 1. The type-0
  node is not acting for that player. The type-1 node is, and its
  count is 1, so `0x1401391e2` stores nothing. The bytes left on the
  node are the player-0 prefix. The test
  `facing_call_row_after_one_player_zero_pass` is this prefix for
  uniform weights with one sum passed as both quotient arguments.
  `go` uses the zero-tail pair instead. The file bytes at `0x14033d830` and `0x14033ece8`
  are 1326 zeros each (`.data` file offset `0x33c630`, `0x2970`
  bytes). A first pass on those ranges has a zero block, so the
  stored prefix stays the build-time init. The uniform test is a
  different input. Those image zeros never reach that walk.
  `0x1400be5d0` returns 1 on them and the command script-aborts
  before `0x1400f5ce5`. A built tree's ranges are non-empty and
  class-matched. Lanes `0 .. 167` of those class means are one
  `vrcpps` Newton step, and only lane 168 is `vdivss`, so the
  exact-divide uniform prefix is not established as the stored
  bits. The decision-entry quotient is the pair of calls above,
  not one sum passed as both arguments. [assembly]
  The lane index is already
  in `rbp-0xa238`. Bit 0 clear takes `je` at `0x14012fe83` into
  the writeback at `0x1401302e3`, and `0x140130a4a` jumps to
  `0x14012fe8c`. Bit 0 set falls through to that address and does
  not run the writeback first. `0x14012fe8c` calls `0x14013d6c0`
  with `rcx` the pointer saved at `rbp-0xa2e8` and `rdx` the node,
  then `0x140139180` with `rcx` the node and `rdx` equal to `r13`,
  then `0x14013d6e0` with that same saved pointer in `rcx` and the
  node in `rdx`. `r13` is the strategy scratch from
  `leaq 0x40(%rsp), %r13` at `0x14012d729`, the buffer
  `0x14013b4f0` just filled. The acting `je` at `0x14012d74e`
  skips `xorl %r13d` at `0x14012d762`, and the writeback does not
  assign `r13`. The regret difference is stored at stride `0xa9`
  in the buffer saved at `-0xa2e0(%rbp)` (`movq` into `%r12` at
  `0x1401303ab`). The strategy update is stored at stride `0x14b8`
  through the `rdx` copied from that `r13` at `0x140130325`.
  Flag-0 type 0 or 1 of `0x140139180` reads the same scratch at
  `row * 0x14b8` (`imulq $0x14b8` at `0x140139269` and again at
  `0x140139761`) and writes `width` lanes into `*(node)` at
  destination stride `width`. The row index starts at 0. The
  type-at-most-1 continue at `0x14013970a` runs while that index
  is below `count - 1`, so the stored rows are `0 .. count-2`.
  Row `count-1` is not written. Bit `0x2000` at `0x1401391b0`
  leaves toward `0x140131370` and is not this street-0 arm.
  `rsp` is restored from
  `rbp-0xa308` and execution jumps to `0x14012da28`, the
  copy of `0x7ec` bytes from `rbp-0x99f0` onto the saved
  first argument and the epilogue. `0x14013d6c0` tests
  byte `0x81` against `0x18(%rdx)`. Neither bit 0 nor bit 7
  returns. Either bit tail-jumps to `0x14013b4f0` with the
  same `rcx` and `rdx`. `0x14013d6e0` loads `0x18(%rdx)` and
  uses the same test. Neither bit returns at `0x14013d788`.
  Bit 0 is tested first. It calls `0x140139180` with `rcx`
  the original `rdx` and `rdx` the original `rcx`, then the
  epilogue at `0x14013d736`. Bit 7 is reached only when bit
  0 is clear, at `0x14013d790`. `r14` is the node and `rsi` is the first argument. `edx` is the uint16 at `node+0x28`. `r13` is the entry `rsp`. Before the call to `0x1402f3750`, `rax` is that count times `0x14b8`, rounded up to a multiple of 16. The probe was not entered. After it, `r9` is the qword at `node+8`, `edi` is the uint16 at `node+0x2a`, and `rsp` is reduced by the `rax` the probe left. `r11` is `rsp+0x20`. `0x14013b4f0` is called with `rcx = r11` and `rdx` the node. `r11` is reloaded from `rbp-0xb8` after that call. `edx` becomes the width minus 1. `jbe` at `0x14013d84e` takes the scalar loop at `0x14013de4c` when that predecessor is at most 14, so the width is at most 15. The scalar loop leaves a lane unchanged when the byte at `[node+8] + lane` is 0. A nonzero byte copies the float at the first-argument row into the same lane of `r10`. `rax` runs from 0 while it is below the width. `r10` and `r8` then advance by `0x14b8`, `r12` advances by 1, and the walk repeats while `r12` is not the child count stored at `rbp-0xbc`. The byte cursor `r9` is not advanced, so the same bytes gate every child. That walk copies `rcx` into `r13` and jumps to `0x14013ddc0`. On the narrow entry, `rcx` is still the entry `rsp` and `r14` is still the node. A wider width stores the node at `0x18(%rbp)` and the entry `rsp` at `rbp-0xb8`, then compares the byte range with the stack row. `r10 >= [node+8] + width`, or `[node+8] >= r10 + 4 * width`, is required to stay on the vector walk. Otherwise, and when `r10 - 4 - r8` is at most `0x38`, execution reloads `r14` from `0x18(%rbp)` and takes the same scalar loop. The vector walk compares 16 bytes with zero and compares that mask with zero, so a mask lane is set on a nonzero byte. It masked-loads the first-argument row and blends into the stack row. The scalar loop is which float is kept. `rcx` advances by `0x20`, and `rax` and `rdx` by `0x80`, while `rcx` is not `rdi`. The remainder uses the same nonzero test. After the last child the vector walk reloads `r13` from `rbp-0xb8` and `r14` from `0x18(%rbp)` and falls into `0x14013ddc0`. No instruction in this body writes `r11` after the reload at `0x14013d7de`. `retq` is at `0x14013d772`. The bytes past `0x14013df3d` are a different frame and were not part of this body.
  A zero child count or a zero width there jumps to
  `0x14013ddc0`. That target calls `0x140139180` with
  `rcx = r14` and `rdx = r11`, copies `r13` to `rsp`, and
  jumps to the epilogue at `0x14013d736`.

Type above 4, reached by the `jne` at `0x14012f015`, `puts`
`impossible node_type` (`0x14035fc50`) and calls `0x140308af0` with
`ecx = 1` (`0x140131203`). Type 4 calls `0x14013b4f0` into
`rbp-0x2a30` with the node in `rsi`. Child 0 is `*(*(node+0x10))`.
When that child's type byte is 4, the arm zeroes `0x2a4` bytes at
`rbp-0x53b0` and at `rbp-0x7d30` (`memset` at `0x14012fecb` and
`0x14012fedf`), calls `0x14012d290` on that child with the saved
first argument as `rcx`, the zeroed `rbp-0x7d30` as `r9`, and the
zeroed `rbp-0x53b0` as the fifth argument, then jumps to the
epilogue at `0x14012f35d`. It does not call
`clear_type2_bits01_or_type4_dword`. Otherwise it calls
`fold_class_mean` twice. The first destination is `rbp-0x7d30` and
its source is `rbp-0x2a30` plus `0x14b8` when the player is 0, and
plus 0 otherwise (`cmpl $1` / `sbb` / `andl $0x14b8` at
`0x14012f042`). The second destination is `rbp-0x53b0` and its
source is `rbp-0x2a30 + player * 0x14b8`. The recursive call passes
`rcx = rbp-0xa230`, `rdx` the saved second argument, `r8` child 0,
`r9 = rbp-0x53b0`, and the fifth argument `rbp-0x7d30`. `memcpy`
then copies `0x7ec` bytes from `rbp-0xa230` to `rbp-0x99f0`. That
block is three groups of 169 floats. The first group,
`rbp-0x99f0`, is not a destination of the stores below. The second
starts at `rbp-0x974c` and the third at `rbp-0x94a8`. For the first
eight lanes the third group is multiplied by the 169 floats at
`rbp-0x53b0` and stored back over itself, and the second group is
multiplied by one Newton step of `vrcpps` on the original third
group, `y * (2 - x * y)`, and stored back (`0x14012f0dd`). The loop
at `0x14012f150` adds `0x80` to that second-group cursor and repeats
while the cursor is not `rbp-0x94ac`, five trips. Each trip
covers the next 32 lanes, so the five trips are lanes 8
through 167. The cursor starts at `rbp-0x972c`. Before the
add, `(%r15)` is eight lanes of the second group. After
`r15` and the plane cursor advance, `0x224(%r15)` is those
same lanes of the third group (`0x2a4` bytes later) and
`-0x80(%r10)` is those lanes of `rbp-0x53b0`. The second
group is multiplied by one Newton step of `vrcpps` on the
original third group and stored back. The third group is
then multiplied by the plane and stored back. The other
three chunks of the trip are the same pair at the next
three 8-lane steps (`-0x60`, `-0x40`, and `-0x20` on both
cursors, and `0x244`, `0x264`, and `0x284` on `r15`).
Lane 168 is exact: the float at `rbp-0x9208`
times the float at `rbp-0x5110` is stored back to `rbp-0x9208`, and
the float at `rbp-0x94ac` divided by the original `rbp-0x9208` is
stored back to `rbp-0x94ac` (`vdivss` at `0x14012f2fe`). `rbp-0x5110`
is lane 168 of the second `fold_class_mean`. The arm then calls
`clear_type2_bits01_or_type4_dword` (`0x14002f200`) on the node,
copies the `0x7ec` bytes from `rbp-0x99f0` to the saved first
argument, and takes the same epilogue. This is not wired into `go`.
[assembly]

A type byte of 3 takes `je` at `0x14012d32a` to `0x14012f31a`.
The prologue has zeroed `0x7ec` bytes at `rbp-0x99f0`, and this
arm does not store there before the call. The bit-`0x1000`-clear
arm of `0x1401250b0` calls `0x14014c650` before the pot formula,
and that call writes `rbp-0x974c` and `rbp-0x94a8`, which sit
inside the zeroed block. A zero dotted vector makes both products
zero, so the equal-short store and the unequal `src * xmm0` store
stay zero. The top-level fifth argument is that zero buffer. The
type-4 call does not pass it. It calls `0x1401250b0`
with `rcx` the node, `rdx` the qword at `0x14036fff0`, `r8` the
fifth argument (`0x20(%r10)` saved in `rbx`), `r9 = rbp-0x974c`,
the fifth stack argument `rbp-0x94a8`, and the sixth the player
in `r14d`. It does not call `0x14002f200`. The `memcpy` then
copies those `0x7ec` bytes onto the saved first argument and
the arm returns at `0x14012f3a6`. This is not the child-count-0
record built at `0x14012f3a7`. Nothing here is wired into `go`.
[assembly]

Child count 0 on that same function, `cmpw $0, 0x28(%rsi)` / `je` at
`0x14012de03`, is reached after `memset` of `0x7ec` at `rbp-0x99f0`
and goes to `0x14012f3a7`. The block builds a record at `rbp-0x2a30`.
Its `+8` pointer is `rbp-0x53b0`. Its `+0x20` dword is the node's
`+0x20` dword. Its `+0x24` word is the node's `+0x24` word. The byte
at `+0x26` is 3. The byte at `+0x27` is the node's `+0x27`. The word
at `+0x2a` is `0xa9`. Sixteen bytes at `+0x2e` are copied from the
node's `+0x2e`, and the word at `+0x3e` is the node's `+0x3e`. It
then calls `0x1401250b0` with `rcx` that record, `rdx` the qword at
`0x14036fff0`, `r8` the `rbx` saved at `0x14012f3b9`, `r9 = rbp-0x974c`,
the fifth argument `r15`, and the sixth `r14d`. On return it calls
`clear_type2_bits01_or_type4_dword` on the node, copies `0x7ec` from
`rbp-0x99f0` to the saved first argument, and takes the epilogue at
`0x14012f35d`. `0x1401250b0` is not named. `movq 0x18(%rcx), %rdi` /
`andl $0x1000, %edi` / `jne 0x1401255c0` tests bit 12 of the low
32 bits of the qword at `record+0x18`. That target stores the sixth
argument and the fifth-argument pointer and tail-jumps to
`0x140124100`. The jump is taken before `rdx`, `r8`, or `r9` is
written. `rsi` and `r13d` were loaded from those two slots, and the
tail writes them back, so the six arguments are the ones
`0x1401250b0` received. The scaled vector is that `rdx` and the
dotted vector is that `r8`. The qword at `0x14036fff0` is
`0x1403367c0`, and each of its first 169 floats is `1.0`, so this
call's three products are the doubles `A`, `C`, and `B` converted
to float. That body takes the record in the first argument, the destination in the fourth, the source in the fifth, and a dword in the sixth. The three floats are loaded from `*(record+8)`: offsets `0`, `8`, and `0x10` when the sixth argument is 0, and offsets `4`, `0xc`, and `0x14` when it is not. Call them `c0`, `c1`, and `c2` in that offset order. `0x1402f3750` was not entered. It then calls `0x14014d280` with the original second argument, the original third, `rsp+0x30`, `rsp+0x14f0`, and the source as the fifth argument. That fill, below, writes `S`, `T`, and the source before either store. It then calls `compare_pot_shorts` (`0x1400038c0`) on the record. A return of 2, the equal ushorts at `record+0x2e` and `record+0x30`, reads the uint16 at `record+0x2a`. A zero width returns at `0x14012464c` with no store. Otherwise lane `i` is `S[i] * c0 + T[i] * c2 + c1 * (src[i] - S[i] - T[i])`, where `S` is the float buffer at `rsp+0x30` and `T` is the float buffer at `rsp+0x14f0`. The store of `S * c0 + T * c2` is overwritten by that sum. Width at most 3, and a destination in the byte range `[source - 31, source + 31]`, take the scalar loop at `0x140124900` through lane `width - 1`. Width at most 7 takes the 4-wide body at `0x1401244e5` and then that scalar. A wider count takes the 8-wide body. A multiple of 8 returns from `0x140124865`. The scalar peel stores its first lane before comparing the next index with the width, so a width whose remainder modulo 8 is 4 also writes lane `width`. The record built at `0x14012f3a7` sets the width word to `0xa9`, and that count uses the 8-wide body plus the one scalar lane at index 168. A return other than 2 calls `compare_pot_shorts` again. When that second return equals the sixth argument, `c1` is replaced by `c0`. That arm writes 169 lanes of `dest[i] = src[i] * c1` and does not read the width word: the wide loop stops at byte `0x2a0` and lane 168 is the scalar product at that byte. Its overlap exit `0x14012486d` is the same product one float at a time through byte `0x2a4`. The epilogue is `0x140124620`. The next function starts at `0x140124b70` and was not entered. Nothing here is wired into `go`.

`0x14014d280` (`ret` at `0x14014d8cb`) is that fill. Its first argument is the 169-float vector that is scaled. Its second is the 169-float vector that is dotted or gathered. Its third is `S`, its fourth is `T`, and its fifth is the source. `0x1402f3750` was not entered. It zeros 169 doubles at `rsp+0x40`, `rsp+0x5a0`, and `rsp+0xb00`, and 1,326 floats at `rsp+0x1060` and `rsp+0x2520`. It calls `0x14014c4c0` with the second argument, `rsp+0x40`, and `rsp+0x5a0`. `0x14014c4c0` (`ret` at `0x14014c645`) adds one dot per lane onto those buffers. `0x1400b4860` supplies the base. A null return from `0x1400b4860` makes `cmoveq` at `0x14014c4ef` replace `rdx` with the qword at `0x1404d67a0`. The `leaq 0x37c88(%rax)` just before that compare is not the null start. `r9` is `rdx + 0x37c88`. Each of 169 rows, stride `0x548`, adds the dot of the 169 floats with that row into the first buffer and the dot with the row `0x37c88` bytes later into the second buffer. `cmpq %rdx, %r9` stops when `rdx` reaches the second plane, so a null base reads plane 0 into the first buffer and plane 1 into the second. It does not read `base + 2 * 0x37c88`. The caller has just zeroed both buffers, so each stored double is that dot. Call the results `A0` and `B`. A non-null base starts at `base + 0x37c88`, and its second buffer reads `base + 2 * 0x37c88`. The non-null rows dotted into `C` start one block later, at `base + 0xa7598`. It then calls `0x1400b4860`. A non-null return is advanced by `0xa7598` and each of 169 rows of 169 f64 is dotted with the second argument. The dot replaces the zeroed doubles at `rsp+0xb00`. A null return is `je` at `0x14014d342` to `0x14014d8cc`, which is past `ret` `0x14014d8cb` and is still this function. It gathers the second argument through the class ids at `0x140370020` into `rsp+0x2520`, zeroes six bytes at `rsp+0x3a` (`movl` and `movw` of a cleared `ebx`), and calls `0x14000f250` with `rcx` that buffer, `rdx` = `rsp+0x1060`, and `r8` = `rsp+0x3a`. Byte `r8+5` is 0, so the street-0 store already recorded below runs: `second[i] = total + first[i] - (stack[a] + stack[b])`. Each of those floats is added, as an f64, into `rsp+0xb00` at that combo's class id. `jmp` at `0x14014db5d` joins `0x14014d56e`. A zero second argument writes a zero `C`. Both arms then set `A[i] = C[i] - (A0[i] + B[i])` on the 169 lanes, where `C` is `rsp+0xb00`. Lane `i` of `S` is `(float)(arg1[i] * A[i])`, lane `i` of the fifth argument is `(float)(arg1[i] * C[i])`, and lane `i` of `T` is `(float)(arg1[i] * B[i])`. The overlap exit `0x14014db62` is those three products one float at a time through lane 168. The next function starts at `0x14014dd00` and was not entered. Nothing here is wired into `go`. Otherwise it calls
`0x14014c650` and then `compare_pot_shorts`. A return of 2 writes
169 lanes of `dest[i] = other * dest[i] + scale * (dest[i] - src[i])`
and returns at `0x14012535b`. `scale` is the float of the uint16 at
`record+0x2e`. `other` is the float at `[[record+8]+8]`. `dest` is
the fourth argument and `src` is the fifth. The 8-wide loop stops at
byte offset `0x2a0` and lane 168 is scalar `vmulss` / `vaddss` of the
same formula. The overlap exit `0x1401255e8` (`jbe` at `0x14012512d`)
is that formula one float at a time: lane 0, then eight floats per
step of `0x20` until the cursor is `0x2a4`, then the epilogue at
`0x14012534d`. A return other than 2 calls `compare_pot_shorts`
again. Equal to the sixth argument loads `xmm0` from
`[[record+8] + 4*eax]` at `0x1401255dd` and joins `0x14012537d`.
The other arm negates the uint16 at `record+0x2e + 2*sixth`,
converts it with `vcvtsi2ss`, and joins the same point. From
`0x14012537d` through the `ret` at `0x1401255bd`, including the
bytes after `0x1401253fa`, every lane is `dest[i] = src[i] * xmm0`.
The wide loop stops at byte `0x2a0` and lane 168 is `vmulss` by the
same `xmm0`. The overlap exit `0x14012572b` does that multiply one
float at a time through `0x2a4` and jumps to the epilogue
`0x14012534d`. Nothing here is wired into `go`. [assembly]

Chance arm, flop and turn. The scale in front of the worker is `(r/(r+0.05))*1.05`.
The constants are `0x14035fc94` (`0.05`) and `0x14035fc98` (`1.05`). One OpenMP call,
at `0x14012e20a`, runs the body at `0x140124fe0` on the record at `rbp-0x9a20`.
`0x1402ca8c0` and `0x1402c6990` were not entered. A zero `al` from the first skips
the worker and tail-jumps to the second. Otherwise `vcomiss` of `1.0`
(`0x14035fc68`) against the float at `record+0x2c` takes `ja` when that float is
ordered-below `1.0`, and the sixth stack argument is 0. Every other compare,
including equal and unordered, passes `0.65` (`0x14035fc6c`) divided by the float
at `record+0x1c` and multiplied by the float at `record+0x20`. After the call the
sum is multiplied by `1/1326` (`0x14035fca0`). The record at that call is:
`+0` the address `rbp-0x91f0`, `+8` the address `rbp-0x53b0`, `+0x10` child 0
(`*(*(node+0x10))`, `r15` is 0 at `0x14012df0b`), `+0x18` the player dword
(`step_done_1`'s sixth argument, `0x28(%r10)`), `+0x1c` `step_done_1`'s eighth
argument (`vmovss 0x38(%r10), %xmm7` at `0x14012d2fc`; this window does not
write `xmm7` again), `+0x20` the scale in `xmm12`, `+0x24` child 0's street
byte (`child+0x25`, zero-extended), and `+0x28` bit `0x20` of the node's flag
qword (`shrq $5` at `0x14012de52`, `andl $1` at `0x14012de94`). `record+0x2c` is `rbp-0x99f4`,
the 1326-sum. The worker is `0x1400ae430`. It has no `ret`. The next function
starts at `0x1400ae520`. It sets the node to `**((third argument)+0x10)` and,
while that node's type byte is 2 and the uint16 at `+0x28` is nonzero, replaces
it with `**(node+0x10)`. It stores the eighth stack argument at `0x1403951c0`
before reading the walked node's flags. On this call that dword is the node's
flag bit `0x20`. The switch is on the walked node's `+0x18`, and the `0x2000`
test is byte `+0x19` of the third argument (child 0), not of the walked node:

- Bit 15 set (`0x8000`, `pio_cfr`) truncates the sixth stack argument with
  `vcvttss2si` into the seventh slot, stores 0 in the sixth, and tail-jumps to
  `0x1400976e0` when child 0's flag `0x2000` is set. The clear bit tail-jumps
  to `0x14009f0c0`. The eighth slot is left as it was. Those tails are the
  walks in the algorithm table.
- Bit 15 clear and either bit 30 or bit 31 (`0x40000000` or `0x80000000`)
  prints `ERROR: KUBA ALG SHOULD GO DIFFERENT ROUTE!!` (`0x140359158`, bytes
  checked) and calls `0x140308af0` with `ecx = 1`. The store to `0x1403951c0`
  has already run. v4 is not this worker.
- Bit 15 clear and neither of those bits copies the original seventh argument
  into the sixth slot, stores 0 in the seventh, copies the sixth-argument
  float into the eighth, and tail-jumps to `0x1400a70d0` when child 0's flag
  `0x2000` is set. The clear bit tail-jumps to `0x14008f4e0`.

The first argument stays `rbp-0x53b0`. The second stays `rbp-0x3ef8`
(`rbp-0x53b0 + 0x14b8`). The third stays child 0. The fourth stays
`rbp-0x91f0`. The fifth stays the player dword. Nothing here is wired into
`go`. [assembly]

A default tree is built with `0x80000000` on the node, so this worker aborts if a flop
or turn reaches it. Postflop v4 does not call it. The flop and turn step for that flag
is the `0x14018c8b0` row in "Which input reaches which update".
`sub_1400b4870` is only `DAT_1403b3c20 != 0`. When that global is set, the chance arm
calls `0x1400b4f70` and then still runs the byte sum. A negative sum still reaches
the OpenMP call. After that call the same nonzero flag calls `0x1400b5420` twice.
The global is not
the algorithm flag. Strategy load (`sub_14013b4f0`) and store (`sub_140139180`) also
branch on the same flag bits: `0x8000`, `0x40000000`, `0x80000000`, and the flag-0
copy.

A decision, before the acting compare at `0x14012d74e`, calls
`fold_class_mean` (`0x1400b77a0`) on both rows of the buffer
`0x14013b4f0` wrote at `rbp-0x2a30`. The first row is `player * 0x14b8`
(`imul` at `0x14012d395`). The second is the other row: `0x14b8` when
the player is 0, and 0 otherwise (`cmpl $1` / `sbb` / `andl $0x14b8`
at `0x14012d3b0`). `fold_class_mean` zeros `0x2a4` bytes, then
`dest[class[i]] += src[i]` for `i` in `0 .. 1325`. The loop cursor
starts at byte `0xc` and steps `0x24` until `0x14b8` (`jne` at
`0x1400b78ed`), after three scalar adds for combos 0, 1, and 2.
`class` is the int table addressed by the qword at `0x140370020`.
The image sets that qword to `0x140335300`. It then divides each of
the 169 floats by the dword at the table addressed by `0x140370010`.
The image sets that qword to `0x140335040`. Those 169 dwords are 78
fours, 13 sixes, and 78 twelves, and they sum to 1326. The vector
divide is one Newton step on `vrcpps`, `y * (2 - c * y)`, stored at
`0x1400b7931`. The last lane, offset `0x2a0`, is an exact `vdivss`
at `0x1400b7ad5`. The class index is Pio's combo order. Combos
`0 .. 168` of the 1,326 ints at `0x140335300` (file `0x334100`)
are only 25 classes: 80, 97, 98, 99, 116 through 120, 137 through
143, and 160 through 168. Classes 0 through 79 do not occur in
that prefix, so those 169 lanes are not one weight per class.
Both results are arguments of `0x14014c650` (`0x14012d3e6` and
`0x14012d52d`). The second call's other input is the 169-float
5th argument. `step_done` zeros that argument for the call it
makes (`memset` of `%r14`, then of `%r13`, before the two calls
at `0x1400f178c` and `0x1400f17e3`). That call is the root. A
type-4 root passes its child `rbp-0x7d30` at `0x14012f0bf`, the
opponent range class mean, not those zeros. The
168-lane sums of the fourth-argument outputs are stored at
`rbp-0xa290` (first call, `vmovaps %ymm4` at `0x14012d6d8`) and
`rbp-0xa270` (second call, `vmovaps %ymm1` at `0x14012d6f0`).
Lane 168 of the first output is copied into `%xmm8` at
`0x14012d4fe`, and lane 168 of the second into `%xmm11` at
`0x14012d6e8`, both from `rbp-0x9208` and both before the
`memset` that wipes the 169 floats. The child walk reuses
`rbp-0xa290` and `rbp-0xa270` as pointers (`addq` at
`0x14012fe52` and `0x14012fe5d`). Before that reuse,
`0x14012d73b` reloads the second sum into `%ymm1` and
`0x14012d743` reloads the first sum into `%ymm0`. The acting
arm saves those two registers at `rbp-0xa2b0` and `rbp-0xa2d0`
(`0x14012ff30`, and the scalar tail at `0x14012f952`) and
reloads them after the recursive call (`0x14012fa02`,
`0x14012ff95`, `0x14013119d`). No instruction of this function
writes `%ymm0`, `%ymm1`, `%xmm8`, or `%xmm11` on that path
before the ratio, other than the two stack probes at
`0x14012f4ea` and `0x14012f511`. Those bodies were not entered.
[assembly]

`0x1400b7c80` uses the same class and count qwords. Its only `ret`
is `0x1400b7de1`. For each combo `i` in `0 .. 1325` it stores
`src[class[i]] / (float)count[class[i]]` with `vdivss`. `rcx` is
the 1,326-float destination and `rdx` is the source indexed by the
class id. The call at `0x14010f3d0` passes `rsp+0x2c68` and
`rsp+0x4668`, and only when the byte in `cl` at `0x14010f350` is 0.
The `0x2970` bytes copied to `rdi` at `0x14010f31b` are `rsp+0x17b0`.
`jbe` at `0x14010f27d` enters `0x14010f350` when the street byte
of the node `0x14010f090` returned is at most 2. `0x1400b7df0` returns at
`0x1400b7ede` and stores `src[class[i]]` with no divide. The call
at `0x14010f3e5` passes destination `rsp+0x17b0` and source
`rsp+0x43c4`. The gather writes `0x14b8` bytes. The other half of
the `0x2970` copy was not read here. `0x1400b7ee0` is the next
function. These stores are not installed. [assembly]

`0x1400b4860` returns the qword at `0x1403b3c18`. `0x14014c650`
uses that pointer as rows of 169 f64. A null return is replaced by
the qword at `0x1404d67a8` (`cmoveq` at `0x14014c6fc`). Each of 169
rows is the dot of that row with the 169 floats in the second
argument, added to the f64 already at `rsp+0x40`, which the
function has just zeroed. The row stride is `0x548`. The float
cursor runs through offset `0x2a0`, and the last lane is `vmulsd`
of the f64 at offset `0x540` in the row with the float at offset
`0x2a0` in the second argument (`0x14014c8d5`). It then calls
`0x1400b4860` again. Null jumps to `0x14014ce7b`. A non-null
pointer is advanced by `0xa7598`, three blocks of 169 by 169 f64,
and the same dot begins at `rsp+0x5a0`. `rsi`, `rdi`, and
`r12` are still the first, third, and fourth arguments. At
`0x14014cb48` each of the 169 doubles at `rsp+0x5a0` minus the
double at the same slot of `rsp+0x40` is written back over
`rsp+0x40`. The first argument's 169 floats times those
differences are stored to the third argument. The same floats
times the doubles left at `rsp+0x5a0` are stored to the fourth
argument. The last lane is `vcvtsd2ss` at `0x14014ce3a` and
`0x14014ce52`. The function returns at `0x14014ce7a`. A null
table takes `0x14014ce7b`. It gathers 1,326 floats from the
second argument through the class ids at `0x140370020` into
`rsp+0x1fc0`, calls `0x14000f250` (`rcx` = that buffer, `rdx` =
`rsp+0xb00`, `r8` = a zeroed byte at `rsp+0x3a`), and adds each
float at `rsp+0xb00` onto the second-dot double indexed by that
combo's class id. It then joins the same store at `0x14014cb48`
(`jmp` at `0x14014d10c`). The six bytes at `rsp+0x3a` are zero
(`movl` and `movw` of a cleared `ebx`), so byte `r8+5` is 0 and
the street-0 store runs. A zero second argument writes zeros,
and the fourth-argument product of those class sums is zero.
[assembly]

The qword at `0x1403b3c18` is stored at `0x1400b6fa9`. `malloc`
(`0x140308bc8`) is called with `0xdf220`, and `memcpy`
(`0x140308b38`) copies that many bytes from four bytes past a
pointer whose first dword is `0x1be44` (`cmpl` at `0x1400b6f5e`).
That count is 4 times 169 times 169. The pointer is `rcx` plus the
qword at `0x1403a6a08`. That qword is in `.bss`. The `jne` at
`0x1400b6f67` skips the copy. The function begins at `0x1400b5850`.
`rcx` is saved in `rsi` and `rdx` in `rbx`. A null `rbx`, a byte
at `+0x26` other than 4, or bit 1 of `+0x1c` clear returns 0
(`ret` at `0x1400b58c3`). An 8-byte `fread` compared with
`PIOBUNCH` (`movabsq` at `0x1400b616f`) jumps on a match to
`0x1400b6a5b`, which clears `r12` and joins the 0x10-byte header
read at `0x1400b62ff`. A second 8-byte compare with `PIOXTEND`
is at `0x1400b61cf`. The path that reaches the `cmpl` has `fread`
0x10 bytes. The first dword is 1 or 2. A 2 requires the dword at
`rsp+0x8c` to be at most 1, reads 4 more bytes, and adds
`4 + 8 * that dword` to the allocation. Bit 0 of `rsp+0x8c` reads
another dword and adds `4 + dword * 0x14c0`. Both joins land at
the `malloc` at `0x1400b63ab`. Otherwise the third dword is a
mask whose bits above 7 must be clear, and `malloc` of
`(popcnt(mask) + 2) * 0x14b8 + 0x18` is stored at `0x1403a6a08`
(`0x1400b63cc`). `0x1400b0fe0` `fread`s that many bytes into the
block after calling the import at `0x14054cee0`. Before the bit loop the allocation size is stored at
`0x1403a6a10`, the mask at `0x1403a6a18`, and the header dword
at `rsp+0x84` at `0x1403a6a1c`. The source cursor starts at
`block + 0x18` and the destination cursor starts at
`0x1403a6a20`. `ebx` runs from 0. A clear bit of the mask adds
`0x14b8` to the destination and does not read the source. A set
bit `memcpy`s `0x14b8` bytes from the source cursor to the
destination cursor (`0x1400b647b`), then adds `0x14b8` to both.
When `ebx` reaches 8, `0x2970` bytes are copied to
`0x1403b0fe0` (`0x1400b6b76`). A zero mask skips the rest. A
street byte `+0x25` other than 0 skips it too. Street 0 with
header dword 2 joins the `popcnt` at `0x1400b6f2a`. Street 0
with any other header prints `[LOG] the save's folded ranges
come without their preflop tables: its cards are dealt without
their card removal` (`0x140359328`, `printf_stdout` at
`0x1400b6bc1`). A nonzero `r12` then enters `0x1400b6224`.
Otherwise `0x1400b6186` loads the dword at `0x1403b3950` into
`r8d`, zeros `r9d` and `r10d`, and joins `0x1400b597c`.
`0x1400b6224` compares the qword at `rsp+0x90` with `r10`.
Equal goes to `0x1400b6490`. There `r8` is still that qword. The qword at `rsp+0x68` minus `0x14` is compared with `r10`, and unsigned below jumps to `0x1400b6235`. The dword at `rsp+0x98` is kept in `r12d`. Its low two bits are an unrolled prefix: 0 reads no record and leaves the count at 0, 1 reads one, 2 reads two, and 3 reads three. Each record seeks with `0x14015e540` (`rcx` = `rsi`, `rdx` = the cursor, `r8d` = 0) and `fread`s (`0x140308a20`) one-byte elements, count `0x10`, into `rsp+0xb0`. A nonzero seek, or a return other than `0x10`, jumps to `0x1400b6235`. The qword at `rsp+0xb8` must be at most `(rsp+0x68) - 0x24 - cursor`; unsigned below fails the same way. The cursor then advances by `0x10` plus that qword. The next record is read only when `(rsp+0x68) - 0x14 - cursor` is greater than `0xf`. While the count is not the full dword and that remainder is still greater than `0xf`, `0x1400b6cc8` reads four more records the same way, adds 4 to the count, and jumps to the compare at `0x1400b66dc`. A short remainder takes `0x1400b66ff`, which restores `rbx` and `r13` and jumps to `0x1400b6235`. A matching count requires the cursor to equal `rsp+0x68 - 0x14`. Any other cursor restores `r13` at `0x1400b6728` and fails. The qword stored at `0x1403b3960` is that cursor minus the qword at `rsp+0x90`. Zero stores the count at `0x1403b3968` and 1 at `0x1403b3950`, sets `r8d`, `r9d`, and `r10d` to 1, and jumps to `0x1400b5985`. A nonzero span `malloc`s that many bytes, stores the pointer at `0x1403b3958`, seeks to the qword at `rsp+0x90`, and `fread`s that many one-byte elements into the buffer. A null pointer, a nonzero seek, or a short read fails at `0x1400b6728`. A full read joins the same stores and the same jump. `0x1400b5985` is past the `r8d` test at `0x1400b597c`. The 16-byte headers are not inspected in this arm. `0x14015e540` was not entered. Unequal
`free`s the qword at `0x1403b3958`, stores 0 over
`0x1403b3950`, `0x1403b3968`, `0x1403b3958`, and `0x1403b3960`,
then sets `r9d` and `r10d` to 1 and joins the same address with
`r8d` 0. A zero `r8d`, and a zero qword at `0x1403b3960`, both
skip the record walk and arrive at `0x1400b5d58` with `edi`,
`r12`, and `r11` clear. Otherwise the walk reads 16-byte
records from the block at `0x1403b3958` until the cursor reaches
that qword. The first dword `FLCK` (`0x4b434c46`) with second
dword 1, and only while `0x1403b3970` is still 0, stores the
qword at record+8 to `0x1403b3978` and the address of the
following byte to `0x1403b3970`. The first dword `ZTAB`
(`0x4241545a`), and only the first such record, keeps that
following address, the second dword, and the qword at record+8.
The cursor then advances by that qword. After the walk, a mask
at `0x1403a6a18` whose saved header dword at `0x1403a6a1c` is
not 1 stores 0 to `0x1403b3990`. A mask with that dword equal
to 1 continues only when the street byte is 3 or 4, and then
stores 1 to `0x1403b3990`. On that path a missing `ZTAB`
record prints `[LOG] the save's folded ranges come without
their deal table: later cards are dealt without their card
removal` (`0x140359400`, `printf_stdout` at `0x1400b61fa`).
A present `ZTAB` whose second dword is not 1, or whose size
qword is at most `0x27`, takes the return of `0xd` at
`0x1400b6080`. The bytes that do continue must match the street
at payload+0, 1 at payload+6, and 4 or 3 at payload+7 as the
street is 3 or 4. Payload+1, +2, and +3 match the node bytes
at `+0x20`, `+0x21`, and `+0x22`. Street 4 also matches
payload+4 with the node byte at `+0x23`. The low half of the
qword at payload+8 must be `52` minus the street, and its high
half must be `popcnt` of the mask. The qword at payload+0x10
must be the sum of `C(52 - street, k)` for `k` from 0 through
the payload+7 byte. The bytes of the block at `0x1403a6a08`,
for the length at `0x1403a6a10`, are folded by xor then multiply
by `0x100000001b3` from `0x14650fb0739d0383`, and that product
must equal the qword at payload+0x18. The qword at payload+0x20
must be 4 times the binomial sum. That match `malloc`s the same
count twice at `0x1400b6be5`. A null from either sets `edi` to 1
at `0x1400b6ea9`. Both non-null call `0x1402787d0`, then `error_in_range`.
`0x1402787d0` calls `0x140308bc8` with `ecx = 0x176f0`.
A null allocation returns `-0x40`. Otherwise it stores 0
across the allocation, stores 1 at `+0x75e0`, and runs
`cpuid`. When leaf 0 returns `eax` above 6 it runs leaf 7
and stores 1 at `+0x75e4` only when `(ebx & 0x108)` is 0.
The other path stores 0 there. It then calls `0x1402c68b0`,
which was not entered, then `0x140277db0` with `rcx` the
allocation, `rdx` the original first argument, `r8` the
original second, `r9` the original third, and the original
fourth on the stack. `0x140275d90` is then called with
`rcx` the allocation. Its other registers were not set
again in this window. The return is the `rax` from
`0x140277db0`. Neither callee was entered. The next frame
is `0x1402789a0` and was not part of this body. A nonzero return, or `%rdi`
differing from that return, also sets a nonzero `edi`. `edx`
then starts at 0. While `rdx < r13`, four bytes are written at
the second buffer plus `4 * rdx`. Byte `k` comes from
`(first + rdx) + k * r13`. The resulting dword is rejected when
every exponent bit is set: `notl` then `testl $0x7f800000` at
`0x1400b6ca9` jumps to `0x1400b6e9f`, which sets `edi` to 1.
A negative dword sets `edi` from `setne` after `addl %ecx, %ecx`.
A nonzero `edi` frees both pointers (`0x140308bc0`) and jumps to
`0x1400b6080`. When `rdx` reaches `r13` with `edi` still 0, only
the first pointer is freed. The second is stored at
`0x1403b3980` and `r13` at `0x1403b3988` (`0x1400b6eed`,
`0x1400b6ee6`). `0x1400b2790` is then called with `rcx = rbx + 0x20`,
`rdx` the second pointer, `r8 = 0x1403b3998`, and `r9d` 1. A
nonzero return jumps to `0x1400b68bb`. A zero return jumps to
`0x1400b5d75`. Neither target was read. The `0xd` path calls `0x14015e540` and
`0x1400b3ad0`, then returns `0xd`. [assembly]

`0x1400b2790` keeps `rcx` as the board, `rdx` as the float buffer,
`r8` as the output, and `r9d` at `[rbp+0x28]`. It calls `0x1400b05f0`
with that board and `&[rsp+0xd0]`, then `malloc`s `0x2970` bytes and
`calloc`s `4` by `0x10d58`. The calloc pointer is stored at
`[output+0xd8]`. A null from either frees the malloc pointer and
returns 1. The calloc pointer is left in place on that exit.
`0x1400b05f0` ORs `1 << byte[board+i]` for `i` in `0 .. count-1`.
`count` is `byte[board+5]`. A zero count uses an empty mask
(`xorl` at `0x1400b0f9b`). A count of 1, 2, 3, or 4 stops after that
many bytes. Any other count ORs five bytes. The 52 ints at the
output are `-1` when that card's bit is set, and otherwise the number
of clear bits below it. The group ends when `r8 == 52` (`cmpq $0x34`
at `0x1400b07a1`). `r12` is then the number of clear bits, called `N`
below. One byte per combo is stored at `[output+0xd0+i]` for
`i` in `0 .. 1325`. The byte is 1 when both ints from
`qword[0x14036ffc0]` and `qword[0x14036ffd0]` are `<= 51` and neither
card's bit is set. Those qwords are `0x140339140` and `0x140337c80`.
Combo `i` holds the lower card and the higher card. With `L` the
lower and `H` the higher, `i = (50-L)*(51-L)/2 + (51-H)`. The same
`0..51` numbers are the board shift counts. Bit 0 of the dword at
`0x1403a6a18` jumps to `0x1400b0f84`, which was not followed. With
that bit clear the function stores 0 at `[output+0x600]`. Bit 1
appends the dword 1 and rejoins the later bits. Bits 2 through 7
append their own index. The function then writes 53 records of
`0x30` bytes at `0x1403a6000`. Record `k` holds `C(k,0)` through
`C(k,5)` at `+0`, `+8`, `+0x10`, `+0x18`, `+0x20`, and `+0x28`.
It stores 0 at `0x1403a5fc0`. It stores `C(N,0)` at `0x1403a5fc8`,
then that plus `C(N,1)` at `0x1403a5fd0`, and the same running sum
through `C(N,4)` at `0x1403a5fd8`, `0x1403a5fe0`, and `0x1403a5fe8`.
While the dword at `0x1403951e0` is 0 it also fills the `52*52` u16
table at `0x1403a4aa0`: both orders of a pair receive combo `i`.
It then writes 24 planes of 1326 u16s at `0x140395200`, stride
`0xa5c`. Plane `p` replaces each card's low two bits through row `p`
of the 24 permutations of `{0,1,2,3}` at `0x140359500`, and stores
the combo the pair table gives for the two new cards. It then stores
1 at `0x1403951e0`. A later call skips those two tables and still
rewrites the binomial records and the five sums. The dword stored at
`[output+0x604]` (`movl` at `0x1400b0e8f`) is the bitset built after
that. Its zero-count arm was not reduced to a single mask. The
function returns with no `eax` write (`retq` at `0x1400b0ea6`).
Back in `0x1400b2790`, the probed float is `buf[qword[0x1403a5fc0]]`,
which this call just set to `buf[0]`. Ordered `<= 0` zero-fills the
`0x2970` byte buffer through `0x1403088b8` and skips the gather.
Otherwise each combo with a nonzero byte stores
`max(0, buf[C(hi,2) + lo + C(N,0) + C(N,1)] / buf[0])` as an f64.
`lo` and `hi` are the ordered dense ints. `1.0` is `0x140359698`.
A zero byte stores `+0.0`. The loop's last compare is `rax == 0x14b0`.
The 1326 f64s are then reduced with `vmaxpd`, including the pair at
`+0x2960`. `0x1400af200` is called with the f64 buffer, the six board
bytes copied to `rsp+0x80`, and the dword from `[output+0x604]`.
Street byte 0 forces that mask to 0 and does not read the id
bytes (`xorl` at `0x1400af845`). A nonzero street ORs `1 << id`
for the first `min(count, 5)` bytes. The scan of the third
argument starts at bit 1. When the mask equals the suit-row OR,
the bit index is appended (`movl` at `0x1400af4c0`). A count of
0 writes no doubles (`je` at `0x1400af4d1`). Otherwise, for
`i` in `0 .. 1325`, `double[i]` becomes `double[m]`
(`vmovsd` at `0x1400af725`), where `m` is the signed minimum of
`i` and each int16 at `0x140395200 + 2 * (s * 1326 + i)` for a
saved index `s`. Bit 1 set (`0x1400af757`) builds a
different OR: for each of those id bytes, suit is `byte & 3`
and the shift is the dword at `0x140359510 + 4 * suit` plus
`(byte >> 2) * 4`. A count of 0 uses mask 0. An equal compare
stores the dword 1 and sets the list count to 1 (`0x1400af834`),
then both results continue at `0x1400af295`. `48.0` (`0x1403596a0`) minus `byte[board+5]`
is passed in `xmm3` to `0x1400af860` after `0x1402c8e20`. That call is
inside `0x1402c0000`–`0x1402fffff` and was not entered. `0x1400af860`
adds each f64 whose two cards are `<= 51` into a 52-wide sum, once
per card, and adds the f64 and its square into two totals. The stores
past that sum were not read. The f64 buffer is then freed. A zero
incoming `r9d` returns 0. A nonzero `r9d` with `byte[board+5] != 3`
also returns 0. Street 3 calls `0x1402ca500` on `0x1400b1cf0` and
returns the dword at `rsp+0xa0`, which was 0 before that call. The
two jump targets in the bunch reader are still unread. This is not a
printed solve number. [assembly]

`load_preflop_tables` (`0x140150250`) fills the one-block fallback.
The only call is at `0x140311802`, and `rcx` there is the string
`pf_tables.dat` (`0x14035edaf`). The function saves that argument.
It frees a non-null qword at `0x1404d67a0`, then `calloc_or_die`
(`0x140148890`) of `0xdf22` by 8, and stores the pointer at
`0x1404d67a0`. `0xdf22` is 2 times 169 times 169. It frees a
non-null qword at `0x1404d67a8` and stores `calloc_or_die` of
`0x6f91` by 8 there. `0x6f91` is 169 times 169. Both
out-of-memory names are the string `preflop tables`
(`0x140360030`). `fopen` (`0x140308a08`) is called with the saved
path and mode `rb` (`0x140360072`). A null FILE jumps to
`0x140150945`. Otherwise `fread` (`0x140308a20`) reads `0xdf22`
units of 8 bytes into the first buffer and `fclose`
(`0x1403089d0`) closes the FILE. The compare at `0x140150361` is
`out - plane1 + 0x37c80` against `0x37c98`. Above that, each of
the 169 rows stores $(plane_1 \cdot 0.5 + plane_0) \cdot c$ into
the buffer at `0x1404d67a8`. `plane0` is the first 169 by 169 f64s
and `plane1` is the next. `0.5` is the f64 at `0x1403600c0`. `c`
is the f64 at `0x1403600c8` (`0x3ea398982817714c`). The `jbe` at
`0x140150368` is the same per-lane formula, scalar, and it rejoins
the row advance at `0x140150515`. After those 169 rows, both source
planes are scaled in place by $c$. `ymm0` is still the broadcast of
$c$ from `0x14015031b`. The scale walks `rdx` from the pointer at
`0x1404d67a0` until it reaches `rsi`, which was set to that pointer
plus `0x37c88`. The last lane of each row is `vmulsd` by `xmm3`.
Success returns 0 at `0x140150944`. A null FILE prints
`ERROR: couldn't open %s: %s\n` (`0x140360075`) through `_errno`,
`strerror`, and `printf_stdout`, and returns 1. The caller `jne`
at `0x140311809` prints `Failed to load %s file, make sure the
file is in your Pio folder\n` (`0x14035edc0`) with `pf_tables.dat`
and jumps to `0x140311771`. That target was not reduced. [assembly]

Acting-player arm. For each child it writes `reach[i] * strategy[action][i]`, recurses,
and copies back `0x7ec` bytes (three blocks of 169 floats). It folds that return into
a scratch. If `+0x18` bit `0x4000000` is set, it also adds
`weight * block2` into `block1`, with one weight float at `(node+8)+0x530+4*action`.
Bit 0 of `+0x18` is not one of the four algorithm flags. The only writer found is
`write_edits_into_tree`, so a normal build leaves it clear. The clear path is the
writeback at `0x1401302e3`. The set path stores the strategy through `sub_140139180`
and does not run this smoother.

The writeback loops `i` from 0 to the width at `+0x2a`, minus one. Strategy rows have
stride `0x52e` (1326 floats). The centered scratch has stride `0xa9` (169 floats).
For an `i` that passes the gate:

- The float `0x548` bytes into the accumulator, `block2[i]`, must be greater than
  `0.01` (`0x14035fc7c`). If `node+8` is not null, the byte at `(node+8)[i]` must be
  0. That byte is the class scatter recorded with this same gate.
- `centered = scratch - baseline`, stored back signed, and the positive part is
  summed. `baseline` is the float `0x2a4` bytes into the same accumulator. If the
  positive sum is 0, the strategy is left as it was.
- If `centered > 0.001`, `s = s + step*(1-s)`. If `centered < -0.001`,
  `s = (1-step)*s`. `0.001` and `-0.001` are `0x14035fc80` and `0x14035fc84`.
  `step` is the capped schedule float.
- `factor = (ratio/(ratio+0.02))*1.02*0.1`. The constants `0.02`, `1.02`, and `0.1`
  are `0x14035fc74`, `0x14035fc78`, and `0x14035fc88`. At the
  writeback, `vdivss` at `0x1401303ae` sets `ratio` to `xmm11 / xmm8`
  after `vaddss` of a horizontal reduction of `ymm0` into `xmm8`
  (`0x140130391`) and of `ymm1` into `xmm11` (`0x14013039e`).
  `ymm0` plus the saved `xmm8` is the sum of the 169 floats the
  first `0x14014c650` wrote as its fourth argument. That call's
  scale is the player strategy class mean and its dotted vector
  is the other strategy row's class mean. `ymm1` plus the saved
  `xmm11` is the same sum for the second call, whose dotted
  vector is `step_done_1`'s 5th argument. `step_done` passes a 169-float buffer it has just
  zeroed, and the acting recursive call passes that same pointer.
  The pointer is this frame's fifth argument, saved at
  `rbp-0xa2f8` (`movq` at `0x14012f52d`) and passed at
  `0x14012f9b2`. On the acting path the only use of `rbx` before
  that save is `movq %rbx, %rdx` at `0x14012d51c`. Nothing stores
  through the pointer before the child call. The top-level calls
  pass a buffer `step_done` has just zeroed, so a decision entered
  from `step_done` dots zeros and its numerator sum is 0. The
  type-4 call at `0x14012f0bf` does not. Its fourth argument is
  `rbp-0x53b0` (the player range class mean) and its fifth is
  `rbp-0x7d30` (the opponent range class mean). The numerator is
  the fourth-argument sum of the call that dots that fifth. The
  denominator's dotted vector is the other strategy row.
  The second `0x14014c650` at `0x14012d52d` passes `rdx = rbx`.
  `movq %rbx, %rdx` at `0x14012d51c` is that fifth argument.
  `rbx` was loaded at `0x14012d2d7` and is not written before
  this `movq`. Callees keep it. The first call at `0x14012d3e6`
  passes `rdx = r15` after the second `fold_class_mean` has
  written `rbp-0x7d30`, and `rcx = rbp-0x53b0` for both calls.
  `r15` is the strategy class mean. `rbx` on the type-4 child
  is the range class mean stored at `0x20(%rsp)` by `0x14012f0b3`.
  Those dotted vectors are not the same pointer, and equal
  ranges do not make the fourth-argument sums match. `vdivss`
  at `0x1401303ae` returns 1 only when the sums compare equal.
  The zero numerator is the decision `step_done` enters with a
  zeroed fifth, not this child. A zero
  169-float vector still expands through `0x14000f250` to a
  zero 1,326-float buffer, and those class sums stay zero.
  On this null global the derived plane at `0x1404d67a8` is the first
  dot, stored as the difference in the third argument, and it
  is not either side of the quotient.
- The gate byte is `cmpb $0, (%rdi,%r11)` at `0x14013041c`.
  A nonzero byte skips the lane (`jne` at `0x140130421`).
  `%rdi` is `node+8`, saved at `0x14013037c` from `0x8(%rsi)`.
  A null pointer does not skip. The uncovered `combo_lock_node`
  arm passes that pointer as `%rdx` to `0x14000ba50`
  (`0x1400fde8f`, `0x1400fded2`). The kind byte is `%r8+5`, and
  this call's record stores `uint16 [node+0x24]` at byte 4, so
  the kind is `node+0x25`, the street. Street 0 takes the class
  scatter: `movb` of source combo `i` to `(node+8)[class[i]]`,
  with `class` the int table at `0x140370020` (`0x14000ba80`
  through `0x14000bb38`). Combos run `0 .. 0x52d` once each, so
  a class slot keeps the source byte of the highest combo index
  of that class. Streets 3 and 4 copy `0x52e` source bytes onto
  `node+8` (`0x14000bb3f` through `0x14000bd0d`). The writeback
  index still runs `0 .. width-1`. `alloc_node_payload` stores
  width `0xa9` on a street-0 decision, so this loop is lanes
  `0 .. 168`. `apply_board` is the store of width `0x52e`, and
  that store is not the `build_preflop_tree` success arm. The
  scatter still writes every class from combos `0 .. 1325`. `show_locked_combos` mode 2 prints these bytes when
  bit 7 (`COMBO_LOCKED`) is set. The walk is not installed.
- `scale = 1 / (block2[i] * pot_term)`. `pot_term` is the float of
  `(uint16 at +0x38 << 16 | uint16 at +0x32) + uint16 at +0x2e + uint16 at +0x30`.
- If `scale*centered < -0.005` (`0x14035fc8c`), add `max(factor*scale*centered, -0.001)`
  to `s`.
- If `s < 5e-5` (`0x14035fc90`), `s` becomes 0. The stored floats that were not
  replaced by 0 are summed, and `vdivss` at `0x140130df1` divides `1.0` by that sum
  with no test of the sum. Each child row at this lane is then multiplied by the
  quotient. A child count of at most 7 takes only the scalar chain.

This overwrites a scratch with `scratch - baseline`. It does not add into a stored
regret, and the step moves the strategy, not a positive or negative regret. It is not
DCFR and not CFR+.

The scratch stride is 169 floats. The loop bound is the node width, which is 1081 on
a river and 1326 on a flop or turn decision. The allocation is `nchildren * 169`
floats. Combo `i >= 169` does not land in its own row. This writeback is the
preflop decision arm of `step_done_1`. On a flop, turn, or river the solver
thread calls `0x1400f0820`, not `step_done`. A v4 flag in the worker prints
`ERROR: KUBA ALG SHOULD GO DIFFERENT ROUTE!!` and exits. The 169-stride
scratch is not a postflop stored write, so it is not wired into `go`.

## `original_pio` acting update [assembly]

`0x14008f4e0` is the walk `0x1400af0f0` calls when neither v4 bit is set and byte
`tree+0x19` bit `0x20` is clear. It is the strategy update for that flag, not a
chance-only tail, and not a v4 node. The type byte is tested first. A decision
whose child count is 1 is then replaced by that child (`0x14008f8ee`). Type byte
`+0x26` above 4 prints and exits. Type 3 calls `0x14007ec70`. Type 2, when the
street byte is not the 6th integer, walks every child in series, adds with
`0x14000c8a0`, then writes the matchup. The street-equals arm at `0x14008fa44`
allocates `actions * 0x52e` floats and queues `0x1402cef10` once per child.
The worker `0x140096fe0` deals with `0x14000d7d0` and recurses into this
walk. `0x1402cef10` is the GOMP task runtime and is not a strategy store.
After the join, `0x14000c8a0` adds each child and the arm jumps to the
same matchup at `0x14008f65c`. The acting arm is the type byte equal
to the player (`cmpl` at `0x14008fb83`, taken to `0x14009263d`). The incentive
add is the one in the `pio_cfr` acting section. After that add, `movl 0x1403951c0, %r13d` at `0x140092b7d` and `testl`
at `0x140092b84` skip the suit average when the dword is 0.
A nonzero dword subtracts 3 from byte `+0x25` and `cmpb $1; jbe` at
`0x140092b92` enters `0x1400966f8` on street 3 or 4. That arm copies the node's
6-byte board, calls `0x140120bf0` and `0x140122ea0`, and on a non-null table
calls `0x140123630` once per child-value row (ushort `+0x28`) and then on the
matchup. `pio_cfr` uses the same test at `0x1400a211c`. The 16-bit walk uses
it at `0x14009a503`. The stored write is the suit-isomorphism paragraph.

Prologue: `rcx` is the value buffer, `rdx` is the reach buffer, `r8` is the node,
`r9` is a third buffer. The 5th argument is the player. The dispatcher passes 0 as
the 7th. The 8th float is the scale numerator. The driver arm at `0x1400f1158`
(bits 15, 30, and 31 clear) zeros three 1,326-float buffers and passes
`xmm7 / xmm12`. With `set_first_iteration_player` at its image 0, the first call's
divisor is the return of `0x14003e580` and the second call's is the return of
`0x14003e8b0`. `xmm7` is the step the setup left in that register. The river case
of that setup (0.5, threshold 0.01) is the paragraph above.

`0x14003e1f0` returns one type-3 node, or null. A type-3 node is returned only
when `uint16 +0x2e == uint16 +0x30`. Chance (type 2) follows child 0 unless the
child count is 0, the child pointer is null, or byte `+0x1b` bit `0x2` is set,
in which case it returns null. Type 4 follows child 0. A decision (type 0 or 1)
calls itself on every child and keeps the returned node with the greatest chip
sum below. No child, or every child null, returns null. A type above 4 exits.

`0x14003e580` runs that selector on each child of its argument and keeps the
pointer whose chip sum
`(uint16 +0x38 << 16 | uint16 +0x32) + uint16 +0x2e + uint16 +0x30` is greatest.
A null pointer, or byte `+0x19` bit `0x10` clear on the winner, returns 1.0
(`0x140357444`). Otherwise the return is the f32 at `[node+8]` minus the f32 at
`[node+8]+8`, divided by that chip sum. `0x14003e8b0` is the same walk with the
f32 at `[node+8]+4` minus the f32 at `[node+8]+12`. Those four floats are the same quotient `show_icm_mult` prints. A terminal
with byte `+0x19` bit `0x10` clear makes both divisors 1.0, which is the hiros
terminal, so the driver's float is the step register on that tree.

On the acting arm the node allocates three scratches of `n * 1326` floats. Each
child is called with its own value row, the same reach buffer, the same player,
and a 7th argument that is 0 only for child 0 when the incoming 7th is 0. After
the children, `ymm1` is 0. The pointer at node+0 holds `n - 1` strategy rows,
stride `uint16 +0x2a`. The last action is not stored.

For each action, `weight = p / (p + 0.07)` (`0x1403591a0`). The vector body takes
one Newton step on `vrcpps`; the scalar tail is `vdivss`. The last action's `p` is
`max(1 - sum of the stored rows, 0)`. `EV` is the sum of `p * child_value`, written
into the caller's value buffer. `pos = max(child_value - EV, 0)` replaces that
action's value row. `sum_pos` adds `pos`. `acc` adds `abs(child_value - EV) * weight`.

The scale is `xmm6 * 1.07 * street_factor / den`. `1.07` is `0x1403591f0`. The
street factor is 1.8 (`0x140359194`) when byte `+0x25` is not 5, and 1.44
(`0x140359198`) when it is. `den` is `max(uint16 child0+0x30, uint16 child0+0x2e)`
plus the float of `(uint16 node+0x38 << 16 | uint16 node+0x32)`. `alpha` is
`min(0.7, scale * acc / reach)` when the reach float is greater than f64 `5e-5`
(`0x1403591f8`), and 0 otherwise, including unordered. `0.7` is `0x1403592c0`. The
reciprocal is one Newton step on `vrcpps`. Reach is the second argument.
The driver zeros that buffer at `0x1400f1187`. The dispatcher then stores 0
as this walk's 7th (`movl $0` at `0x1400af1a2`) and the scale float as the
8th. A type-2 node whose street is not the 6th writes the matchup of its
arg4 into its arg2 at `0x14008f660` (`rcx = %r12`, `rdx = %rdi`) after the
children return. A type-3 node reaches `0x14008f902` with the walk's arg4
(`%r12`) as the terminal's second argument and the walk's arg2 (`%rdi`) as
the terminal's fourth. The terminal's 6th is the walk's 7th. When that 6th
is 0, `0x14007f560` calls `0x14000f250` with source = the saved terminal
arg2 (`0x40(%rsp)`, from `%rdx` in the prologue) and destination = the
terminal arg4 (`%r13`, from `%r9`). The matchup of the walk's arg4 is stored
into the walk's arg2. An acting decision calls child 0 with that same arg2
(`0x140092757`) and with arg4 still the decision's arg4 (`movq %r12, %r9`
at `0x140092713`, before `%r12` is reused). The child's 7th is 0 when the
incoming 7th is 0 (`setne` of `child_index | incoming_7th` at
`0x14009274b`). A terminal under that child fills the denominator before
the divide at `0x1400942cd`. `%rdi` there is the arg2 saved at
`0x140092716` and restored at `0x140093e3f`; nothing assigns `%rdi` between
that restore and `vmovups (%rdi)`. The driver's zeros do not survive the
child. The root call's own arg4 is the buffer zeroed at `0x1400f116a`. The
type-4 worker below is what substitutes a copied range row for that arg4.

`target` is `pos / sum_pos` when `sum_pos > 2e-5` (`0x140359200`), and 0 otherwise.
Unordered takes the 0. The vector divide is one Newton step; the scalar tail is
`vdivss`. The store into the node+0 rows is
`old * (1 - alpha) + alpha * target`. `0x14013d6c0` runs after `alpha` is written
and before that store. It receives the third scratch and the node. Byte `+0x18`
bits 0 and 7 clear (`testb $0x81`) return at `0x14013d6c6` with no store. The
set arm tail-jumps to `0x14013b4f0`. A normal decision takes the return, and
the blend after the call is the strategy store.

The non-acting arm (`0x14008fb8c`, street byte not equal to the 6th integer)
splits arg4 by the stored rows. `edx` is still the child count from
`0x14008f8e0`. Row 0 writes `arg4 * strategy` at `-0x1570` and `1 - strategy`
at `-0x53b0`. Each later stored row does the same multiply and subtracts that
row from the remainder. There is no `max(0, )` and no float compare on this
arm, so no child is skipped. The last action's product is `arg4 * remainder`,
and the child is index `n - 1`. Child 0, when the 7th argument is 0, is called
in place: value = arg1, reach = arg2, arg4 = the product, 7th passed as 0.
When the 7th is not 0, that same call passes reach = `-0x2a30`, which this
path has not stored to. Later children, including the last, use value
`-0x3ef0` and reach `-0x2a30`, and the parent then adds those two scratches
into arg1 and arg2. The add is not multiplied by the strategy. Width above 7
takes the vector body. The width-at-most-3 tail at `0x140095b3e` (`cmpl $2`
of `width - 1` at `0x14008fbce`, and the overlap `jbe` at `0x14008fbea`)
stores that same first row: `arg4 * strategy` at `-0x1570` and
`1 - strategy` (`0x14035918c`) at `-0x53b0`, then jumps to `0x14008ff52`.
The later-row tail at `0x140092225` (the same width test at `0x14008fffc`)
multiplies `arg4` by the next stored row and subtracts that row from the
remainder, then jumps to `0x140090406`. Neither tail floors or skips a
child. [assembly]

A type-4 node whose first child is also type 4 memsets 1,326 floats and
recurses into that child (`0x14008fa3d`). Otherwise it calls `0x14013b4f0`
into a stack buffer and, when the 6th integer is 0, replaces that integer
with the street byte. The parallel call is `0x1402ca500` with worker
`0x1400970c0`. That worker calls `0x1402ca8c0` and walks child 0 only when
the returned byte is nonzero. The walk's arg4 is the copied row at `+0x14b8`
when the player is 0 and at `+0` when the player is 1 (`cmpl $1` / `sbbq` /
`andl $0x14b8`). Its reach is still the driver's second buffer. Street 5 of
the worker memsets three buffers, calls `gather_river_row`, and passes the
gathered row as arg4. After the walk the worker divides the value by the
reach (one Newton step on `vrcpps`, exact `vdivss` on the tail) and
multiplies the reach by the other copied row, then tail-jumps to
`0x14002f200`. The street-equals-6th decision arm at `0x140095437` allocates
`actions * 0x14b8` bytes, loads the strategy with `0x14013b4f0`, zeros arg2
for `width` floats, and zeros arg1 when the 7th is 0. It queues one
`0x1402cef10` task per action. That callee reads the GOMP pointers at
`0x140370180` and `0x1403703f0` and does not store a strategy. The worker
`0x140096b10` writes `reach * loaded_row` and calls this walk on that child
with the 7th forced to 0. After `0x1402cdb50` the parent adds each action's
value plane into arg1 and its reach plane into arg2 (`vaddps` at
`0x140095729` and `0x140096233`, scalar `vaddss` at `0x140095e24` and
`0x140095ff3`). A node with no algorithm bits loads through `0x140136040`,
whose last action is `max(0, 1 - sum)`. The sequential arm's last action is
`1 - sum` with no floor. The two products match while the stored fronts sum
to at most 1, which the acting blend keeps. This arm stores no strategy.
`0x140133df0` is still only the type-4 count times `0x14b8`. Bit `0x20` of
byte `+0x19` is bit `0x2000`, the `small_strats` walks in the `pio_cfr`
section. The incentive add is the later bullet. [assembly]

`0x14013df40` is the flag-0 strategy init, not a store inside this walk.
`dispatch_strategy_layout` sends a node with none of bits `0x8000`,
`0x40000000`, and `0x80000000` there, and `fill_strategy_walk` calls that
dispatch on a decision after its children. A built flag-0 tree is initialised
here. `rcx` is a buffer and `rdx` is the node. Bits `0x81` of `+0x18` jump to
`0x14013e4c8`, which calls `0x14013b4f0` on the second stack buffer and
jumps back to the `1/n` setup. The fill then overwrites those rows
unless `0x14013d6e0` keeps them. Bit 0 of that callee calls
`0x140139180`. Bit 7 reloads through `0x14013b4f0` into an `A` by
`0x14b8` stack, then copies a caller lane over a loaded lane only when
the payload byte at that hand is nonzero. The width-at-most-15 tail is
`cmpb` / `je` at `0x14013de60`: a zero byte leaves the loaded lane, and
a nonzero byte stores the caller float. The wide remainder uses that
same test (`jne` at `0x14013dcd3` loads the caller). It then calls
`0x140139180`. A node with both bits clear still returns at
`0x14013d788` and keeps the copied `1/n` floats. Bit `0x4000` skips the street test and enters the `1/n` fill at
`0x14013e050`. Otherwise `1.0` (`0x14035fd98`) is divided by the child count
(`0x14013e01b`) and by `count - 1` (`0x14013e01f`).

Street byte not 0 and not 5, count above 1, and width above 0: the loop at
`0x14013e0b8` runs `count - 1` times and stores `1/n` across `width` lanes.
The `1/(n-1)` quotient is overwritten by that broadcast at `0x14013e0a2` and
is not stored. The last action is absent, so it is the remaining `1/n`.

Street byte 5 and count above 1 jumps to `0x14013e80d` first and calls
`0x1400295e0`. Type byte 1, or a nonzero return, takes the mask fill at
`0x14013e886`. Otherwise it jumps to the `1/n` fill at `0x14013e03f`.
`0x1400295e0` (`ret` at `0x140029619`) returns 0 when the type byte is above
1. Type 0 or 1 loads `children[count - 1]` and returns 1 when the `uint16` at
`last+0x2e+2*type` is strictly below the `uint16` at `last+0x2e+2*(type^1)`.
Type 0 compares `+0x2e` with `+0x30`. Type 1 compares `+0x30` with `+0x2e`.

The mask fill memsets `0x14b8` bytes and calls `0x140014aa0`. A zero dword in
that buffer selects `1/(n-1)` (`vblendvps` at `0x14013e9ba`, scalar `vmovaps`
of the saved `1/(n-1)` at `0x14013eb06`). A nonzero dword selects `1/n`.
The row loop stores actions `0 .. count-2` (`r12d = count-1`, `cmpl %r12d`
/ `jne` at `0x14013eb83`). The last action is the residual of those fronts.
Type byte 0 keeps the source row at offset `0x14b8` (action 1). Any other
type uses row 0 (`leaq 0x14b8(%rdi)` / `cmpb $0, 0x26(%rbx)` / `cmovneq`).
`0x140014aa0` loads `0x140389708` at `0x140014af7` with no null test. A
finished `build_tree` has published that qword, so the load is the showdown
object and the blend runs. A street byte other than 5 returns after the
memset. Street 5 calls `river_slot`, loads `start` at `table + 0x2b18 +
4 * slot`, and when `start` is at most `0x52d` gathers one float per record
from `start` through `0x52d`. The int16 at the start of each record is the
combo index. `0x14001f9c0` (`ret` at `0x14001fc6f`) stores one dword per
gathered lane, strongest live record down to `start`. The bit is 1 when the
gathered float is greater than +0.0 or is a NaN (`vcomiss` / `setb` at
`0x14001fa33`), and 0 when the float is at most +0.0, including −0.0.
`+2 == 1` is the strongest record of each equal-key run, including a
singleton (`cmpw $1` / `je` `0x14001fa80`). At the start of a group the
pending card counts flush into the running totals, then each member stores
`flushed_count - card0 - card1`. A positive bit adds one to both cards and
to the pending count. Ties do not count each other. A zero stored dword
takes `1/(n-1)`. A nonzero dword, including a negative difference, takes
`1/n`. The order inside an equal-key run is the partition of `0x1400057a0`
(`river_live_order`). A unique key's place is the count of live combos
with a strictly smaller evaluator key. Test `river_partition_orders_equal_keys`.
The mask index is that partition after `0x140001857` drops a combo whose
planes both compare equal to 0. `river_published_order`. Test
`river_published_order_drops_a_zero_weight`.
The class order of
`0x140018bc0` matches `eval.rs`: 8 straight flush, 7 quads, 6 full house,
5 flush, 4 straight, 3 trips, 2 two pair, 1 pair, 0 high card. The stores
of `0x140389708` are in the river-global bullet.

Street byte 0 with count above 1 also calls `0x1400295e0` (`0x14013e533`).
`r13` there is the type byte. Type 1, or a nonzero return, takes
`0x14013e563`. A zero return with any other type enters the `1/n` loop
at `0x14013e871`. `0x14013e563` writes actions `0 .. A-2` only. Hand 0
of each of those rows is `1/(A-1)` (`xmm2` from `0x14013e01f`). Hands
`1 .. width-1` are `1/A` (`ymm3` from `0x14013e01b`). `A <= 1` or a zero
width leaves without that fill. This is a street-0 init, not a postflop
iteration store. `0x1400295e0` (`ret` `0x140029619`) does not write `rsi`.
Bit 14 is clear on this arm, so `esi` is still 0 and the hand-0 store is
lane 0. The callee returns 0 when the type byte is above 1, and 1 when
`uint16` at `last + 0x2e + 2 * type` is strictly below the `uint16` at
`last + 0x2e + 2 * (type xor 1)` (`setb` at `0x14002960f`). It stores
nothing. A hiros tree has no street-0 decision, so this fill is not
installed. [assembly]

Byte `+0x19` bit `0x20` clear, type at most 1, count above 1, and a nonzero
width: `memcpy` (`0x140308b38` at `0x14013e30b`) copies `width * 4` bytes of
each stack row into the payload at `node+0`, then calls `0x14013d6e0`. That
callee returns at `0x14013d788` when bits 0 and 7 of `+0x18` are clear, so a
normal decision keeps the copied floats. Bit `0x20` set calls `0x140131370`
instead of `memcpy`. `A <= 1` returns. Otherwise each lane of actions
`0 .. A-2` is float16 (`vcvtps2ph $0`) of `x * 65536` (`0x14035fd60`)
when `x <= 0.5` (`0x14035fd58`), and of `(x - 1.0000001192) * 65536`
when `x > 0.5`. The subtractend is `0x14035fd64`. The vector form adds
`0x14035fd5c` before the multiply. That is the same `original_pio`
float16 pack. [assembly]

`iterate_original_pio` is this blend. `go` calls it for algorithm id 1.
A zero strategy is filled with `1/n` first. The river mask fill is not
applied. The root step is `0.5` on five cards and `0.65` on four. Three
cards use the flop product in the shared step setup: `1.5` or `1.0` times
`0x14003f530`, with the lane count taken from the two starting ranges. The
denominator is `pot` plus the larger of child 0's two invested amounts,
the hiros reading of child 0's chip shorts plus the node's dead pot.
The divide uses `fold_values` of the opponent reach. Exact division
stands in for the Newton step. `Game::iterate` is unchanged.
- `calc_results` checks the tree first (`missing/incorrect tree`), then the running state.
  The reply is five `%.3f` lines and no `ok!`: `EV OOP`, `EV IP`, `OOP's MES`, `IP's MES`,
  `Exploitable for`. Exploitable is `0.5 * ((mes_oop + mes_ip) - (ev_oop + ev_ip))`. The
  floats are hiros's average EV and best response. On a check-only river, board
  `2c3d4h5s6c` (the board itself is a straight), OOP AA against IP KK, pot 100, every
  live matchup chops and the five numbers are 50, 50, 50, 50, and 0.
  The postflop printer is `0x140030320`. Player 0 calls `0x140087630`
  with the sixth dword 0, then `0x140021520` on `rsp+0x50` with
  `rsp+0x29d0` (EV OOP) and on `rsp+0x1510` with that same third buffer
  (OOP's MES). Player 1 repeats it with the sixth dword 1. `0x140021520`
  sums 1,326 products. Compares against `0x7f800000` and `0x7f7fffff`
  mask a product before the add. The weight sum is every lane of the
  second argument. An ordered weight sum of 0 returns 0 (`vcomiss` at
  `0x140021745`). Any other sum returns the masked product sum divided
  by that weight (`vdivss` at `0x14002180a`). `rdx` is not written, so
  the second call keeps the third buffer. A street byte of at most 2
  (`cmpb $2` / `ja` at `0x140030374` is the 1,326-lane arm) memsets
  `0x2a4` bytes and calls `0x14012c5e0` with the three buffers, the
  node, that block, and the player. It then calls `0x140021280` on
  the first buffer with the third, and on the second buffer with the
  third. That function writes `edx` (`vmovd` at `0x1400214b3`), and
  the caller reloads the third buffer before the second call. The
  loop stops at byte `0x2a0`. Lane 168's product is added only when
  its absolute-value bits are at most `0x7f7fffff` (`ja` at
  `0x1400214c3`). Its weight is always added. An ordered-zero weight
  sum returns 0 (`vcomiss` at `0x1400214d4`). Any other compare
  returns the product sum divided by the weight sum (`vdivss` at
  `0x140021514`). A type-4 node with flag bit `0x200000` clear and a
  non-null `+8` prints the four floats at `[node+8]+0x2c`, `+0x30`,
  `+0x34`, and `+0x38` when the dword at `[node+8]+0x28` is nonzero,
  and does not call either fill. A compute with that pointer non-null
  stores EV OOP, EV IP, OOP's MES, and IP's MES at those four slots
  and sets the dword to 1. Bit 3 of `+0x18` calls `0x14002f240`
  before the type test. The four printed floats stay hiros's average
  EV and best response. The bit-0-clear, bit-7-clear max and the
  type-3 copy are recorded with the acting walk. The bit-7-set
  arm and the bit-26 arm are not that max.
  [assembly] The fifth line is
  `0.5 * ((MES_OOP + MES_IP) - (EV_OOP + EV_IP))` (`0x140357440` is
  `0.5`, `0x14003050a`). `0x140087630` zeroes the three buffers and
  calls `0x14007fea0`. A type byte above 3 jumps to `0x140080eb0`
  (`ja` at `0x14007ff2e`) before any acting dot. A type above 4
  `puts` `impossible node_type` (`0x140359131`) and `exit(1)`
  (`0x14008760d`). A type-4 node whose child 0 is also type 4 zeroes
  `0x14b8` bytes and calls `0x14007fea0` on that child with the three
  buffers, a zero fifth buffer, the saved sixth and seventh, and an
  eighth of 0 (`0x14008199c`), then returns. A type-4 node whose
  child 0 is not type 4 calls `0x14013b4f0` and then `0x1402ca500`
  with worker `0x140087c80` (`0x140080f73`). The worker has no
  `ret`. `al == 0` from `0x1402ca8c0` jumps to `0x140088120` and then
  `jmp 0x1402c6990` with no store. Otherwise a street byte other than
  5 calls `0x14007fea0` on the three buffers and child 0
  (`0x140087d1b`). The fifth pointer is block `+0x20` plus `0x14b8`
  when the player dword is 0, and block `+0x20` itself when the
  player is 1 or more. The eighth argument is 0. Street 5 memsets
  four `0x14b8` temps, calls `0x14000c240`, fills those temps, then
  `0x14000c660` copies them back and joins the same divide. That
  gather faults while `0x140389708` is null, so a river root does
  not reach the divide. After the fill, `0x1400b8580` runs on the third buffer.
  Its fourth argument is unused (`r9` is replaced before any load).
  The plane is its third argument. The minimum starts at
  `0x7f7fffff` (`0x1403597ac`) and keeps a lane only when that lane
  is ordered and greater than 0. The scale is that minimum times
  `0.5` (`0x1403597b0`). The compare table is the 1,326 ones at
  `0x1403367c0` (`movq` at `0x140087d3d` through `0x14036fff0`).
  A lane of the third buffer is stored as 0 when it is ordered and
  below `scale` (`vcmpltps` at `0x1400b86f6`, `vmaskmovps` of zero,
  and `ja` after `vcomiss` at `0x1400b8903` and `0x1400b891f`).
  This caller takes that vector arm: the third buffer is not within
  `0x1c` bytes of the ones table (`jbe` at `0x1400b86b9`). The
  loops then store
  `first[i] / third[i]` and `second[i] / third[i]` for every lane
  (`vdivss` on the overlap arm and on floats `1324` and `1325`; one
  Newton step of `vrcpps` on the vector arm, including floats
  `1320 .. 1323` at offset `0x14a0`, `0x140088015`) and
  `third[i] *= plane[i]`, where the plane is block `+0x20` plus
  `player * 0x14b8`. The worker's `rcx` is the first buffer at
  `+0`, the second at `+8`, the third at `+0x10`, the node at
  `+0x18`, and the plane base at `+0x20`, with the player dword
  at `+0x28` and the seventh dword at `+0x2c`. Bit 3 of
  `[node+0x18]` jumps to `0x140088297` (`0x140087cca`). Those
  three instructions pass the node to `0x14002f240` and jump
  back to `0x140087cd5`, the ordinary divide. The callee's
  first store clears only bit 23 of `[node+0x18]`
  (`andq $-0x800001` at `0x14002f254`, mask `0xff7fffff`).
  Type 4 with bit 21 clear writes dword 0 at `[[node+8]+0x28]`
  when that pointer is non-null, calls itself on each child,
  and then clears bit 3 (`andq $-9` at `0x14002f2b6`). Type 4
  with bit 21 set tail-calls `0x140021070`, which on this
  type-4 node clears only bit 22 (`andq $-0x400001` at
  `0x1400210f7`) after walking its children. Type 2 with bit 2
  clear writes dword 0 at `[[node+8]]` when that pointer is
  non-null and clears bits 1 and 23 (`andq $-0x800003` at
  `0x14002f304`). Street 4 of that arm clears bit 1 on each
  direct child and does not recurse. Street 3 calls
  `0x1402ca500` and was not entered. Type 0 or 1 with a
  nonzero child count only recurses. No compare in this arm
  writes a float, and the printer is not called, so the four
  printed floats stay hiros's. `0x140021520` weights those divided buffers by
  the multiplied third. The plane base stored at record `+0x20` is
  `rsp+0x50` (`leaq` at `0x140080eea`, `movq` at `0x140080f6c`),
  the destination of the `0x14013b4f0` just called on the node.
  `0x14013b4f0` rejects flag bit `0x200000` first (`andl $0x200000`
  / `jne 0x14013bc40`). Those three instructions load `*(node)`
  and jump to `0x140131900` with the width and the child count.
  That function writes 169 lanes on each of `n` rows and is not
  the bit-clear copy recorded below. `btq $0x21`
  then tests flag bit 33, not bit 21. Bit 33 set and a type other
  than 4 jumps to `0x14013be28`. Bit 33 set with type 4, and bit 33
  clear with type 4, both join `0x14013b57a`. Width
  `uint16[node+0x2a] == 0` jumps to `0x14013bc2d`. Otherwise
  `movq (%rdx), %rdx` at `0x14013b587` replaces the node with
  `*(node)`, and the vector copy uses that pointer as the row
  source. `alloc_node_payload` is what writes the pointer at `+0`.
  `set_range` writes those two globals, and `0x14013cb70` copies
  them into `*(node)` and `*(node)+0x14b8` at build. The printer's
  quotient is `0x140021520` on this arm, recorded with the
  `calc_results` reply. The four printed floats stay hiros's average
  EV and best response. The bit-0-clear, bit-7-clear max and the
  type-3 copy are recorded with the acting walk. The bit-7-set
  arm and the bit-26 arm are not that max.
  Byte `+0x26` equal to 2 is the chance arm (`je` at `0x14007ff43`).
  It memsets all three buffers. When `u8[+0x25]` equals the seventh
  argument it jumps to `0x140081de5` and the scale below is not
  reached. Otherwise, after the children return, buffers 1 and 2 are
  multiplied by `1.0 / (48.0 - u8[+0x25])`. The f32 `48.0` is
  `0x140359188` and `1.0` is `0x14035918c` (`vdivss` at
  `0x1400811f8`, `vmulps` into both buffers at `0x140081223` and
  `0x14008123d`). Buffer 3 is not in that multiply. The two buffers
  being within `0x3e` bytes selects a scalar arm at `0x1400823fb`.
  It multiplies every float of both buffers by `xmm2` through
  offset `0x14b8` (`cmpq` at `0x14008253c`) and jumps to
  `0x1400814fd`. The equal-street target `0x140081de5` calls
  `malloc_or_die` twice, for `r9w * 0x52e * 4` bytes and for the
  u16 at `[r12+0x28] * 0x52e * 4` bytes, with the name
  `a node's buffers` (`0x140359120`), then calls `0x1402cf960`.
  That call was not entered. A type-3 node calls
  `0x14007ec70` at `0x140080f98` with the node, the walk's fifth
  argument, the first buffer, and the third buffer. The fifth dword
  is the player (`-0x53f8(%rbp)`) and the sixth is the walk's eighth
  argument, loaded into `r13d` at `0x14007fefd` and not rewritten
  before the type-3 jump. The acting recursion passes the child
  index there (`xorl %esi, %esi` at `0x1400838fa`, `movl %esi, 0x38(%rsp)`
  at `0x14008391f` before the increment). When the first
  `compare_pot_shorts` is not 2 (`je` at `0x14007ecdc` still sees
  that compare; the following `movl` does not change flags), the
  scale loop writes `first[i] = scale * third[i]` and does not store
  the third buffer. The caller then copies `width * 4` bytes from
  the first buffer onto the second (`movq %rbx, %rdx` /
  `movq %rsi, %rcx` / `callq 0x140308b38` at `0x140080fca`) and
  returns through the epilogue at `0x140080fcf`. The wide body is `vmulps` at `0x14007ee99`. The
  short body, taken when `width - 1 <= 2` or the two buffers are
  within `0x18` bytes, is `vmulss` at `0x14007f8d8`, lane 0 included.
  `rbx` is 0 on that path: `andl $0x1000, %ebx` fell through, and
  `rbx` is callee-saved across both compares. The scale is the float
  at `(node+8) + 4*player` when the second compare equals the player
  (`vmovss` at `0x14007f550` jumps to `0x14007ed0b`), and otherwise
  the f32 conversion of the negated ushort at
  `node+0x2e + 2*player`. A sixth dword of 0 calls
  `0x14000f250` with the walk's fifth argument, the third buffer,
  and `node+0x20` (`0x14007f560`) and then joins that scale. The
  third buffer is `%r13`, which that call passes as the fill's
  destination. Street 3 of the fill reloads it and zeros `0x14b8`
  bytes (`movq 0x18(%rbp)` at `0x14000f565`, `memset` at
  `0x14000f573`). The arm where the record's word `+2` equals 1
  stores `xmm13` plus the reach float at that record's position.
  The first three records store `dest[0]`, `dest[1]`, and `dest[2]`
  (`vmovss` at `0x1400109e5`, `0x1400109bf`, and `0x140010998`)
  and pass that record in `rcx`. The loop then starts at byte
  offset `0xc` (`movl $0xc, %r15d` at `0x14000f5a6`, `vmovss` at
  `0x14000f678`). `0x14001fc70` (`ret` at `0x14001fca7`) then writes
  `dest[int16] - (hist[byte+4] + hist[byte+5])` back to that lane.
  The caller passes `r8d = 1`, so the hist sum is not scaled.
  `0x14001fcb0` (`ret` at `0x14001fcde`) is what adds
  `reach[int16]` into the two hist bins. That int16 is the record
  index. On each per-card table `object+0x2970[0..51]`, the vector
  pack starts from the dwords `0,1,2,3` at `0x140356e80`, the scalar
  tail is `movw %dx, (%r9,%rdx,8)` at `0x140008cbd` for `rdx` in
  `0x520..0x52d`, and the overlap tail is `movw %cx, (%rdx,%rcx,8)`
  at `0x1400095f4` for `0..1325`. The flop table at `object+0x2b10`
  is the fill after `cmpq $0x34`. Its vector store is `vmovd` at
  `0x140009149` (`-0x84(%r15)` is record 0 on the first trip) with
  the matching `vpextrd`s; the low word is that index. The adds are
  the broadcasts `[4,4,4,4]`, `[8,8,8,8]`, `[12,12,12,12]`, and the
  stride `[16,16,16,16]` set before the card loop. The tail
  `movw %r15w, 0x2900(%rdx)` at `0x1400091ed` is index `0x520`, and
  the loop through `0x1400093a0` stores `0x522..0x52d`. The same
  overlap tail covers this table. `r15 / 4` in the street-3 pass is
  that int16, so the subtract writes the lane just stored. A
  selected lane is `total + reach[i] - (hist[byte+4] + hist[byte+5])`.
  A lane whose word `+2` is not 1 stays 0. The root call at
  `0x1400876ab` zeros `0x14b8` bytes of each of the three buffers
  and passes 0 as the eighth argument. The
  copy of the first buffer onto the second is the type-3 caller
  at `0x140080fca`, not this fill. A wider
  count's 4-wide remainder stores the same product (`vmovups` at
  `0x14007f00f`) and then at most three scalar lanes (`vmulss` at
  `0x14007f025`, `0x14007f03a`, and `0x14007f054`) before the
  epilogue at `0x14007f48f`, which restores `xmm6` and `xmm7` and
  returns. A count of 1326 leaves 6 lanes on that tail. `r9d` at
  the `cmpl $6` (`0x14007ed3c`) is `width - 1`: `movzwl 0x2a(%rsi)`
  into `r11d` and `leal -1(%r11), %r9d` at `0x14007ed1a`, while
  `rsi` is still the node (`movq %rcx, %rsi` at `0x14007ec85`).
  `width - 1 <= 6` (`jbe` at `0x14007ed40`) enters `0x14007fbff`,
  which zeros `edx` and `r12d` and jumps to the 4-wide `vmulps` of
  broadcast `xmm0` at `0x14007eff9` (index 0). After the 8-wide
  loop, `edx = 8 * (width >> 3)` (`leal (,%r10,8), %edx` at
  `0x14007efd1`). An equal `r11d` jumps to `0x14007f48c`. A
  remainder of 1, 2, or 3 (`leal -1(%rax)` / `cmpl $2` / `jbe` at
  `0x14007eff0`, with `eax = width - edx` and `r12d = edx`) enters
  `0x14007fc13` and the scalar `vmulss` at `0x14007f025`. The
  compare-equals-2 blend is the other store, at `0x14007fc23`.
  The acting arm (type byte equal to the sixth dword)
  recurses once per child. Each child is called with `rcx` and `rdx`
  stepped by `0x14b8` and with the same third buffer (`0x14008390e`).
  The child count then replaces the sixth dword (`0x14008395d`).
  `0x14013b4f0` has already filled the stack rows in `r13`. Action 0
  replaces the first buffer with `r13[h] * child0_first[h]`
  (`0x140083a65`). Later actions add that product onto the lanes
  loaded from the first buffer (`vaddps` at `0x140083f27`). The scalar
  remainder stores the sum at `0x14008429c`. `andl $1, %r9d` at
  `0x140083e20` leaves bit 0 of the flag qword from `node+0x18`
  in `r9`. `movzwl` does not write EFLAGS, so `testl $0x4000000`
  at `0x140083984` is still the condition of `jne 0x14008608b`
  at `0x1400839a9`. That edge leaves this dot. A zero width
  jumps to `0x14008526a`. `width - 1 <= 6` jumps to
  `0x14008723e`. On the other edge, a child count of at most 1
  jumps from `0x140083e2b` to the `testq` at `0x140084697`
  with that bit still in `r9`, and the action-0 dot does not
  write `r10`. A count of 2 or 3 stores 1 at `-0x5440(%rbp)`
  and jumps from `0x14008757c` to `0x140084354`, which then
  stores the same bit at `-0x5408(%rbp)`. A count above 3
  saves the bit at `-0x5448(%rbp)` (`0x140083e64`) and the
  loop epilogue stores it back at `-0x5408(%rbp)`
  (`0x14008435d`) before `0x140084689` reloads it. The
  `testq` therefore sees bit 0 on all three arrivals. Bit 0
  set jumps to `0x1400853c0` (`jne` at `0x14008469a`),
  replaces the second buffer with `r13[h] * child0_second[h]`
  (`0x140085449`), and adds later pairs (`vaddps` at
  `0x1400858f2`, store at `0x14008591e`). Bit 0 clear and bit
  7 clear (`testb $-0x80, -0x5460(%rbp)`, `je` at
  `0x1400846a7`) enter `0x14008685a`. `r15` there is the
  width ushort loaded at `0x14008398b`. Nothing from that
  load through the `je` writes `r15`, so the `memcpy` length
  is `width * 4`. The source is the child-temp base in `r10`
  and the destination is the second buffer in `rsi`. One
  child returns. Two or three children `vmaxps` that copy
  with the slot at `base + 0x14b8` (`0x140086ca9`). More than
  three children `vmaxps` it with the next two slots
  (`0x14008693c`, `0x14008694f`). Past `0x140086d3c` that
  `vmaxps` continues until `rbx == rdx` (`je` at
  `0x140086ddd`, `jne` at `0x140086fad`). `rdx` is
  `(r15 >> 3) << 5` (`0x140086c12`). After the pair loop
  (`addl $2, %r12d` at `0x140086bea`) `r12` is loaded from
  `-0x5408(%rbp)` (`0x140086c08`) and the next row is
  `r10 + r12 * 0x52e` floats. The tail at `0x140086fbf`
  `vmaxss`es the lanes from that multiple of 8 through
  `r15`. When the dword at `-0x5400(%rbp)` is at most 6
  (`jbe` at `0x140086c34`), `0x140087603` zeros the lane
  index and that tail covers every lane. `combo_lock_node`'s
  flag path, already recorded, sets this bit 0 and clears
  bit 7 when `edi` is nonzero, and clears bit 0 and sets bit
  7 when `edi` is zero. `alloc_node` stores 0 at `+0x18`
  (`movq` at `0x14005242e`) on the type-4 arm and on the
  other arm, so both bits are clear on the node it returns.
  `0x140148490` tails into `0x140148260` and does not
  write a lane. Bit 7 set uses the byte at
  `[node+8] + lane`. A zero byte stores the child second
  float on action 0 and `max(second, child)` on a later
  action. A nonzero byte stores `strategy * child` on
  action 0 and `second + strategy * child` on a later
  action. The scalar action-0 select is `cmpb $0` /
  `je` at `0x140084953` and `vmulss` at `0x140084955`.
  The later-action scalar select is `vmaxss` at
  `0x140084e86` and, when the byte is nonzero,
  `vmulss` / `vaddss` at `0x14008538e`. The narrow arm
  at `0x140087485` is the same select (`vmaxss` at
  `0x140087540`, `vmulss` at `0x14008750d`). `width - 1
  <= 14` and an overlap with `[node+8]` take that
  narrow arm (`jbe` at `0x1400846bc`, `jb` at
  `0x1400846d2`). The vector blend is the same select
  (`vblendvps` at `0x14008476d` and `0x140084e0e`).
  One child returns (`jle` at `0x140084b76`). Bit
  `0x4000000` set jumps to `0x14008608b` before that dot.
  A zero count at `-0x53f8(%rbp)` jumps to `0x140087168`.
  A zero width jumps to `0x14008758b`. Otherwise `rcx` is
  the child-first temp (`-0x5430(%rbp)`, the slab each child
  received as `rcx`) and `r8` is the child-second temp
  (`-0x5408(%rbp)`, the slab each child received as `rdx`).
  `rdi` is still the third buffer. Child 0 scales by the
  float at `(node+8)+0x530`. Each later child reads the next
  float (`leaq 0x4(%r9), %r11` at `0x14008612a`, then
  `movq %r11, %r9` at `0x14008653d` and `0x140086748`).
  Every lane stores `temp + third * scale` into both temps
  (`vmulps` / `vaddps` at `0x1400861da`, scalar `vmulss` /
  `vaddss` at `0x1400865c6`). `width - 1 <= 2`, or an overlap
  of that 4-byte scale with either temp row, takes the scalar
  (`jbe` at `0x14008612e`, `je` at `0x140086151` and
  `0x14008616c`). `width - 1 <= 6` jumps to `0x1400867dc`,
  which clears the lane index and joins the same product at
  `0x140086434`. There `r14` and `r10` are the unadvanced
  bases and the index is `child * 0x52e + lane`. The rows
  then advance by `0x14b8`. After the last child the first
  buffer, the second buffer, the strategy rows, and the node
  are restored, and `r14` is still the child-first base the
  ordinary dot multiplies. A zero dword at `[0x140370560]`,
  a type byte above 1, or a null `[node+8]` jumps to
  `0x1400839de`. A nonzero dword, a type of at most 1, and a
  nonzero word at `[node+8]+0x52e` calls `0x1403113a0`
  (`ret` at `0x1403113fe`) and then joins `0x1400839ca`.
  That call writes the f32 bits `0xf149f2ca` (`0x140359184`)
  into every lane of a child-second row whose bit is set in
  that word. A zero word joins `0x1400839ca` with no fill.
  The add is not the second-buffer max. The ordinary dot
  then runs on the adjusted temps.
  [assembly]
  The type-4 worker still
  divides both buffers by the third. The plane base is the
  `rsp+0x50` destination of `0x14013b4f0` stored at record
  `+0x20`. `set_range` writes those two globals, and `0x14013cb70`
  copies them into the root at build. The printer's quotient is
  `0x140021520`, recorded with the `calc_results` reply. The four
  printed floats stay hiros's average EV and best response. The
  bit-0-clear, bit-7-clear max, the bit-7-set blend, and the
  type-3 copy are the second buffer. Bit `0x4000000` adds
  `third * scale` into both child temps before that combine.
  [assembly]
- `show_strategy` requires a path. There is no default `r:0` and no running check. A path
  that does not start with `r:0` is `incorrect path`. A missing child or a node that is
  not a decision is `incorrect node`. Each action is one line of 1,326 `%.9g` values and
  a trailing space. A combo whose range weight is 0, or that uses a board card, prints 0.
  The per-action call is `0x1401ea140`. Byte `+5` of its fourth argument is the street.
  Street 0 copies `0x14b8` bytes from the first argument to `rsp+0x60`
  (`0x1401ea195`) and then calls `0x140121ff0`. Street 1 or 2 skips that copy
  and calls the same function. The print loop is the 1,326-float loop already
  recorded for `0x1401e93e0`, and this path returns at `0x1401ea35b`.
  The `ja` at `0x1401ea185` stays in this function. A street byte above 5
  joins the print at `0x1401ea1a6` with no copy in that arm. Street 4 or 5
  calls `0x140120f70` with `rdx = rsp+0x60`. `rcx` is not assigned between
  the probe and that call. `0x140121b70` then runs with `rcx = rsp+0x5a`,
  `rdx = rsp+0x20` holding the dword and word copied from the fourth
  argument, and `r8` the saved third argument. The loop covers combos
  `0 .. 1325`. A source float that is 0 or unordered stores 0. An ordered
  nonzero float stores 0 when `0x140026560` returns nonzero, and this loop
  does not write that lane when the return is 0. The exit compare is
  `cmpq $0x526, %rbx`. Street 3 starts at `0x1401ea68f` and joins the same
  print. It stores 3 at byte `+5` of the fourth argument. A second-argument
  float that is 0 or unordered is stored unchanged. An ordered nonzero
  float stores 0 when `0x140026560` returns nonzero, and stores the
  first-argument float at that combo when the return is 0. The exit
  compare is `cmpq $0x529, %rdi`. Street 0 does not consult that second
  argument. `0x1401ea960` is the next function.
  A built tree does not call `0x1400bfa50`. A zero dword at `rbp-0x95ed8`
  jumps to `0x1400f931f` before `0x1400bf8d0`, and a built tree's zero
  return from that function takes the same jump. `0x1400f931f` calls
  `0x14013c9a0` with `rcx` the stack at `rsp+0x50` and `rdx` the node,
  then jumps to the action loop at `0x1400f7d0f`. `0x14013c9a0` returns
  at `0x14013ca4c`. `0x14013cb70` is the next function. Street 1, 2, or
  above 5 calls `0x140308af0` with `ecx = 1`. Street 3 or 4 calls
  `0x14013b4f0` into the caller's buffer and returns. Street 5 calls
  `0x14013b4f0` into a scratch and then `0x14000e3b0` once per row.
  `0x14000e3b0` (`ret` `0x14000e5e2`) on a node street of 5 and a second
  record whose street byte is not 5 writes `dest[int16] = src[k]` for
  `k` in `0 .. 1326-start-1`. Both street bytes `<= 4` (`jbe` at
  `0x14000e3d6`) memcpy `0x14b8` bytes and return, except when `u8[r9+5]`
  is 4 and `u8[r8+5]` is 3 (`cmpb` at `0x14000e5fd` and `0x14000e604`).
  That arm writes `+0.0` at `dest[i]` when either int32 at
  `qword[0x14036ffc0] + 4*i` or `qword[0x14036ffd0] + 4*i` equals
  zero-extended `u8[r9+3]`, for `i` in `0 .. 1325`. The vector stores
  cover `0 .. 1323` and `movl $0` at `0x14000e95a` and `0x14000e77a`
  cover 1324 and 1325. Show's `r9` is the zeroed record, so this clear
  does not run on that call. The caller's `memset` of `0x14b8` runs
  first. The row loop for type 0 or 1 stops when the index reaches the
  child count; type 4 stops at 2. `r8` is the node board record and `r9`
  is the zeroed record at `rbp-0x90`. Street 0 and a type above 1 that is not 4 load
  the strategy and return without a copy. Street 0 and type 4 expand two
  rows. Street 0 and type 0 or 1 allocate `child count * 0x14b8` bytes
  for the scratch, load the strategy there, and call `0x1400b7df0` for
  each row `s` in `0 .. count-1`. The load rebuilds the omitted action,
  so the last printed line is that rebuilt row. The payload still keeps
  only rows `0 .. count-2`.
  `0x1400b7df0` returns at `0x1400b7ede` and the next function is
  `0x1400b7ee0`. It writes `dest[i] = src[class[i]]` for `i` in
  `0 .. 1325`. The class ids are the ints addressed by `0x140370020`.
  The first three combos are scalar. The loop starts at byte `0xc`,
  steps `0x24`, and stops at `0x14b8`.
  `0x1400bfa50` returns at `0x1400bfb3c` and `0x1400bfb40`. The next
  function is `0x1400bfb50`. It runs only when `0x1400bf8d0` returns a
  pointer. A count at `+0x204` of at most 0 returns with no store.
  Each row is the pointer at `+0x218` plus the index times the dword
  at `+0x208`. Street 0 calls `0x1400b7df0`. Street 5 memsets `0x14b8`
  bytes and calls `0x14000e3b0`, which was not entered. Any other street
  copies `0x14b8` bytes. The node supplies the street byte on this path.
  Neither filler is called from `build_preflop_tree` or from `go`.
  [assembly]
- `calc_ev_pp` (`0x14035cdbf`) is the `strcmp` at `0x1400f8673`.
  A nonzero compare falls through to `check_tree_health`
  (`0x14035cdca`) at `0x1400f88ab`. A non-null `0x140345fe8`
  jumps to `0x1400f8217`. A null tree is `0x1400f305a`. A
  running solver is `0x1400f27db`. A null token is the bad-arg
  exit `0x1400f2b07`. Nonzero from `0x1400c5030` is
  `0x1400f51fe`. The copied dword at `+0x200` equal to `-1` is
  `0x1400f695c`. The tree street byte `+0x25` at most 2 takes
  `jbe` at `0x1400f8781`: two `0x2a4`-byte memsets, then
  `0x14012c5e0` with `rcx = rbp-0x4fdcc`, `rdx = rbp-0x79770`,
  `r8 = rbp-0x4fb28`, `r9` the tree, fifth argument
  `rbp-0x64bf0`, and sixth the player dword from
  `-0x92878(%rbp)`. `0x14012c5e0`'s only `ret` is `0x14012c67f`
  and `0x14012c680` is the next function. It zeros `rcx`,
  `rdx`, `r8`, and `rsp+0x40`, `0x2a4` bytes each, then calls
  `0x1401258c0` with those three pointers, `r9` again as the
  fifth argument, the local buffer, the incoming fifth pointer,
  and the incoming sixth dword. The command then calls
  `0x1401ead40` and jumps to `0x1400f26f1`. A street above 2
  calls `0x1401161a0`, copies `0x2970` bytes, calls
  `0x140120f70` twice, calls `0x1401ea960`, writes a newline,
  and jumps to `0x1400f26f1`. `0x1401ead40` (`pushq %rbp`,
  only `ret` `0x1401eafb7`, next function `0x1401eb100`)
  copies `rcx` to `rsi` and `rdx` to `rbx` before any call
  and sets `r8d` to `0xa9`. It calls `0x140026610` on those
  two buffers, prints `EV: %f\n` (`0x140364a5f`) through
  `printf_stdout` with `vcvtss2sd` of that `xmm0`, builds 169
  records of 12 bytes (an index dword plus the two floats),
  and calls `0x140308858` with `edx = 0xa9`, `r8d = 0xc`, and
  `r9 = 0x140026470`. The last record's index `0xa8` is stored
  at `0x1401eaec4` from the floats at `+0x2a0`. `0x140308858`
  is `jmpq *0x14054d0c0`. The hint/name bytes at RVA `0x54df00`
  are `1c 00` then `qsort`. `0x140026470` returns `+1` when
  `(record+4)/(record+8)` of the first record is
  ordered-greater than the second's, and `-1` otherwise. It
  never returns 0. A negative return is the order in which
  `qsort` places the first argument first, so a greater ratio
  sorts later. The walk starts at `rdi+0x7e0` (record 168) and
  steps back by `0xc`. It prints a record only when
  `0x1400263e0` of the float at `+4` is nonzero. That function
  (`vmovd`, `notl`, `testl $0x7f800000`, `setne`, `ret`
  `0x1400263f1`) returns 1 when the exponent is not `0xFF` and
  0 for Inf or NaN. The format is `%-3s: %.2f / %.2f\n`
  (`0x140364a77`). The name is
  `qword[qword[0x140370050] + index*8]`. That qword is
  `0x14033d120`: slot 0 is `AA`, 1 is `AKs`, 2 is `AKo`, 3 is
  `KK`, 168 is `22`. `0x1401ea960` (`pushq %rbp`, only `ret`
  `0x1401eac35`, next function `0x1401ead40`) calls
  `0x1402f3750` with `eax = 0x3e68` before copying `rcx` to
  `rsi` and `rdx` to `rbx`, and sets `r8d` to `0x52e` after
  that helper. Whether `rcx` and `rdx` survive the helper was
  not checked. It then calls `0x140026610`, prints the same
  `EV: %f\n`, builds records until `rdx == 0x14b0`, stores
  tail indices `0x52c` and `0x52d`, and calls `0x140308858`
  with `edx = 0x52e`, `r8d = 0xc`, and `r9 = 0x140026400`.
  The walk starts at `rdi+0x3e1c` (record 1325) and steps back
  by `0xc`. The same finite gate skips a record. The format
  is `%s: %.2f; %.2f\n` (`0x140364a67`). Names come from the
  qword at `0x140370030`, which is `0x14033a600`: slot 0 is
  `2d2c`, 1325 is `AsAh`. `0x140026400` compares the `+4`
  floats. Both exponents `0xFF` returns 0. Only the first
  returns `-1`. A finite first that is ordered-greater
  returns `+1`. A second exponent of `0xFF` returns `+1`.
  Every other case returns `-1`. `0x140026610` (`testl %r8d`,
  `ret` `0x140026912` and the count-at-most-0 `ret`
  `0x14002691c`, next function `0x140026930`) returns `+0.0`
  when the count is at most 0. A count of 1, 2, or 3 jumps to
  `0x14002691d`, which zeros `xmm0`; the rest of that arm was
  not read. A count of at least 4 sums `a[i]*b[i]` into the
  numerator only when `abs(product) < 0x7f800000`, and sums
  every `b[i]` into the denominator. The 4-wide `vandps`
  keeps a lane on that same test. The or with an exponent of
  0 does not add a lane. The scalar remainder uses `ja` after
  `cmpl $0x7f7fffff` of the absolute-value bits, which is the
  same cut. The horizontal sum at `0x14002681b` leaves the
  numerator in `xmm2` and the denominator in `xmm0`. An
  ordered-equal denominator returns that zero (`vcomiss` at
  `0x1400268e5`, `je` at `0x1400268eb`). Unordered (`jp`) and
  nonzero both take `vdivss` of numerator over denominator at
  `0x1400268ed`. Both printers call this with a count above 3.
  `0x1401258c0` (`leaq 0x8(%rsp)`, `movl $0xbd30`) zeros `0x2a4`
  bytes at `rcx`, `rdx`, and `r8` through `0x1403088b8`
  (`jmpq *0x14054d000`, on-disk qword `0x54de20`, hint/name
  `memset`). The fifth argument's type byte is compared with
  3 (`0x140125976`). Equal jumps to `0x1401276ec`. That arm
  calls `0x1401250b0` with `rcx` the qword at `rbp-0xbbb8`,
  `rdx` the qword at `0x14036fff0`, `r8 = r15`, `r9 = rsi`,
  the fifth argument `rbx`, and the sixth the dword at
  `rbp-0xbbc0`. `0x140308b38` then copies `0x2a4` bytes from
  `rsi` to `rdi`, and the function returns at `0x140127769`.
  Above 3 jumps to `0x14012738d`. `cmpb $4` there sends every
  other type to `0x14012c5c6`, which calls `0x140308a50` on
  `IMPOSSIBLE CASE!` (`0x14035fc30`) and `0x140308af0` with
  `ecx = 1`. Type 4 calls `0x14013b4f0` with `rcx = rbp-0x2a30`
  and `rdx` the node at `rbp-0xbbb8`. Child 0 is
  `*(*(node+0x10))`. A child whose type byte is 4 jumps to
  `0x1401286ec`. `rsi`, `rdi`, and `rbx` are still the three
  buffers from the prologue (`movq` at `0x1401258ff`,
  `0x1401258eb`, and `0x1401258f2`). That block memsets
  `0x2a4` bytes at `rbp-0x3ef0` and at `rbp-0x53b0`, then
  calls `0x1401258c0` with `rcx = rsi`, `rdx = rdi`,
  `r8 = rbx`, `r9` the qword at `rbp-0xbbc8`, the fifth
  argument child 0, the sixth `rbp-0x53b0`, the seventh
  `rbp-0x3ef0`, and the eighth the player. It then jumps
  to `0x1401273cc`, the flag-bit-3 test. The clear path
  calls `fold_class_mean` before that same argument
  setup, so its child sees those two buffers after the
  means. This edge zeros them first and calls the child
  before the means. The `nop` at `0x140128741` is a
  different block. Flag bit 3 of
  `node+0x18` is `testb $8, 0x18(%r10)` (`r10` from
  `rbp-0xbbb8`, `jne` at `0x1401273d8`). That edge is
  `movq %r10, %rcx` / `callq 0x14002f240` /
  `jmp 0x1401273de` at `0x1401282ac`. `0x1401273de` is
  where this path and the clear path both call
  `fold_class_mean` twice. The callee's first store,
  already read on the `calc_results` worker, clears bit 23
  of `[node+0x18]`. The player dword is at
  `rbp-0xbbc0`. The first destination is `rbp-0x3ef0` and its
  source is `rbp-0x2a30 + 0x14b8` when the player is 0, and
  plus 0 otherwise. The second destination is `rbp-0x53b0`
  and its source is `rbp-0x2a30 + player * 0x14b8`. The
  recursive call passes `rcx = rsi`, `rdx = rdi`, `r8 = rbx`,
  `r9` the qword at `rbp-0xbbc8`, the fifth argument child 0,
  the sixth `rbp-0x53b0`, the seventh `rbp-0x3ef0`, and the
  eighth the player. `r13` before that call is `rsi + 0x1f`
  (`leaq` at `0x14012742b`), and the call preserves it.
  `r11 = (rsi + 0x1f) - rdi` and `seta` at `0x140127460`
  is 1 only when that unsigned distance is above `0x3e`.
  `r13` then becomes `(rsi + 0x1f) - rbx`, and `seta` at
  `0x14012746b` is the same test. `je` at `0x140127472`
  takes `0x14012ad71` unless both are above `0x3e`. The
  other entry is `jbe` at `0x140127483` when
  `(rdi + 0x1f) - rbx` is at most `0x3e`. Both entries
  still have `r12` at `rbp-0x53b0`. `0x14012ad71` divides
  all 169 floats of `rsi` and of `rdi` by the same lane of
  `rbx` with `vdivss`, then multiplies that `rbx` lane by
  the float at `rbp-0x53b0`. Lane 0 is the prologue. The
  loop at `0x14012ada8` does the next six lanes and adds
  `0x18` to the index, 28 times, and leaves when the index
  is `0x2a4`. It jumps to the epilogue at `0x140127727`.
  The `xorl` at `0x14012af04` is a different block.
  Otherwise `0x140127490` divides the 168 floats at `rsi`
  and at `rdi` by the 168 floats at `rbx` with one
  `vrcpps` step (`2*y - y*(x*y)`), and multiplies the
  `rbx` plane by the plane at `rbp-0x53b0`. Lane `0x2a0`
  uses `vdivss` for those two quotients and multiplies
  `rbx[0x2a0]` by the float at `rbp-0x5110`. `vzeroupper`
  then jumps to the epilogue at `0x140127727`. Below 3, `cmpb $2` at `0x140125985` jumps to
  `0x140126265`. That arm sets `rcx` to the node at
  `rbp-0xbbb8`, `edx` to 0, and `r8d` to the player dword at
  `rbp-0xbbc0`, saves `[node+8]` at `rbp-0xbbd0`, and calls
  `0x14002f1e0`. That callee (`ret` at `0x14002f1fd`) returns 0
  when `[node+8]` is null. Otherwise `eax` starts at 1, `shll`
  shifts it by `2 * edx` (`leal (%rdx,%rdx)` at `0x14002f1eb`),
  `shll` shifts it again by `r8d`, and `andl (%r9)` keeps the
  bits set in the dword at `[node+8]`. `shll` uses the low 5
  bits of the count. This call passes `edx = 0`, so the result
  is that dword AND bit `player`. [assembly] A nonzero return
  jumps to `0x140127fc6`.
  That edge calls `0x14002f1e0` again with `edx = 1` and the
  same node and player, so the result is that dword AND bit
  `2 + player`. A zero return from the second call
  jumps to `0x14012628d`. A nonzero return memsets `0x14b8`
  bytes at `rbp-0x2a30` and calls `0x14014c650` with `rcx`
  the qword at `0x14036fff0`, `rdx` the seventh argument
  still in `r15`, `r8` that buffer, and `r9` the third
  argument. The vector arm then copies 168 floats from
  `[node+8] + player * 0x14b8 + 4` into `rsi` and 168
  floats from that base `+ 0x2974` into `rdi`. Lane 168
  of `rsi` is the float at the base `+ 0x2a4`, and lane
  168 of `rdi` is the float at the base `+ 0x2c14`. It
  jumps to the epilogue at `0x140127727`. That arm runs
  only when `rsi` is at or above `base + 0x2994` or
  `base + 4` is at or above `rsi + 0x20`, and
  `rdi - (base + 8)` is unsigned-above `0x2988`, and
  `rdi - 4 - rsi` is unsigned-above `0x18`. The other
  edge is `0x14012c471`. `r12` there is still
  `player * 0x14b8`. It adds `[node+8]` and copies the
  same 169 floats: lane `i` of `rsi` from
  `base + 4 + 4*i`, and lane `i` of `rdi` from
  `base + 0x2974 + 4*i`. Lane 0 is the prologue. The
  loop at `0x14012c4a0` steps the byte index by `0x20`
  from 4 until it equals `0x2a4`, eight lanes a trip,
  and jumps to the same epilogue. The `movl` at
  `0x14012c59c` is a different block. `je` at `0x14012629a`
  is child count 0, and `r8` there is the node.
  `0x1401282b9` builds the record at `rbp-0x2a30`. The
  first 32 bytes start at 0. `+0x8` becomes
  `rbp-0x3ef0`, `+0x20` the dword at `node+0x20`,
  `+0x24` the word at `node+0x24`, `+0x26` the byte 3,
  `+0x27` the byte at `node+0x27`, `+0x28` stays 0,
  `+0x2a` is `0xa9`, `+0x2e` is the 16 bytes at
  `node+0x2e`, and `+0x3e` is the word at `node+0x3e`.
  The two floats at `rbp-0x3ef0` are `vcvtdq2ps` of the
  signed dwords `uint16[node+0x30]` and
  `uint16[node+0x2e]`, each plus
  `(uint16[node+0x38] << 16) | uint16[node+0x32]`
  (`vpaddd` wraps). The third float copies the second.
  A qword 0 is stored at `rbp-0x3ee4` and a dword 0 at
  `rbp-0x3edc`. The call is `0x1401250b0` with `rcx`
  the record, `rdx` the qword at `0x14036fff0`, `r8`
  the seventh argument, `r9 = rsi`, the fifth argument
  the third buffer, and the sixth the player. A zero
  width at `node+0x2a` jumps to `0x1401270e1` with no
  copy. A width of at most 3, and a forward gap
  `rdi - 4 - rsi` of at most `0x18`, jump to
  `0x14012c071`. That block copies `width` floats from
  `rsi` to `rdi` and jumps to `0x1401270e1`. Width 1
  stores one float and takes the `jle`. The `vmaxss` at
  `0x14012c1a7` is a different block. A width of at most 7 copies that many
  floats from `rsi` to `rdi` through `0x14012af04` and
  joins `0x1401270e1`. A wider width copies
  `width & ~7` floats in 32-byte groups from `rsi` to
  `rdi`, then the remainder, and joins that same
  address. That address is the store back into
  `[node+8]` already described below.
  Otherwise three `memset`s of `0x14b8` cover `rbp-0xbb70`,
  `rbp-0xa6b0`, and `rbp-0x91f0`. `r12` becomes `rbp-0xa6d0`.
  Each child is `*(node+0x10 + r13*8)`. The float at
  `[[child+8]+0x570]` is kept in `xmm6`. Three more
  `memset`s of `0x14b8` cover `rbp-0x7d30`, `rbp-0x6870`,
  and `rbp-0x53b0`. `0x14013b4f0` is called with
  `rcx = rbp-0x2a30` and `rdx` the qword at `rbp-0xbbc8`.
  `0x140001770` is called with `rcx = child+0x20`,
  `rdx = rbp-0x2a30`, `r8 = rbp-0x1578`, and `r9d = 0`.
  `0x1400b7df0` and `0x1400b4f70` follow. The bytes at
  `0x140126480` are the tail of `movl %eax, -0xbb88(%rbp)`.
  `vzeroupper` then calls `0x1402ca500`. That callee was
  not entered. After it returns, `0x1400b4880` is called
  with `rcx = child+0x20` and `rdx = rbp-0xbbb0`. A nonzero
  qword at `rbp-0xbbb0` jumps to `0x140126350`, which adds
  1 to `r13`, calls `0x140123b00`, and returns to the child
  test. A zero qword broadcasts `xmm6` and adds
  `broadcast * source` into three planes. The destinations
  start at `rbp-0xbb70`, `rbp-0xa6b0`, and `rbp-0x91f0`.
  The sources start at `rbp-0x7d30`, `rbp-0x6870`, and
  `rbp-0x53b0`. Each trip adds `0xa0` and stores at the
  pre-increment address. The compare is `r11` against
  `rbp-0xa6d0`. The distance is `0x14a0` bytes, 33 trips,
  1320 floats on each plane. The tail at `0x140126620`
  through `0x1401266cf` uses `vmovq` and `vmovlps` and was
  not counted as a 1326. `r13` then gains 1 and `jg` repeats
  while it is below the child count. After the children,
  `r14` is the qword at `0x140370020`. The loop at
  `0x140126728` reads three class-id ints, adds the indexed
  floats from the three planes into `rsi`, `rdi`, and `r12`,
  and advances the table and the three cursors by 12. `rdx`
  starts at `rbp-0xbb70` and the loop ends when `rdx` equals
  `rbp-0xa6b8`. That distance is `0x14b8` bytes, 442 trips,
  1326 ids. Two `memset`s of `0x2a4` then cover `rbp-0x3ef0`
  and `rbp-0x2a30`. `0x14014c650` is called with `rcx` the
  qword at `0x14036fff0`, `rdx` the previous `r15`, `r8`
  `rbp-0x2a30`, and `r9` `rbp-0x3ef0`. `r15d` is cleared
  before the call and is not that `rdx`. `0x140126838` zeros
  `ymm4` and copies it to `ymm3`. `rsi`, `rdi`, `r12`, and
  `r13` are still the pointers loaded at `0x1401266e4`:
  `r13` is `rbp-0xbbf8`, `rsi` is the qword at `rbp-0xbbb8`,
  `rdi` is the qword at `rbp-0xbc00`, and `r12` is the qword
  at `rbp-0xbc08`. The loop at `0x140126840` adds
  `r13[i] * rsi[i]` into `ymm4` and `r13[i] * r12[i]` into
  `ymm3` for the 168 floats at offsets `0 .. 0x29f`. `r15`
  steps by `0xe0` until it equals `0x2a0`. Lane `0x2a0` is
  not in either sum. A pointer difference of `0x3e` or less
  at `0x140126a62` jumps to `0x14012b34e`. Lane 0 there
  uses `vdivss`: the quotient is the float at `rbp-0x3ef0`
  divided by `r12[0]`. The stored `r12[0]` is that quotient
  times the old lane, and the stored `rsi[0]` and `rdi[0]`
  are the quotient times the old values. `je` after
  `vcomiss` against 0, at `0x14012b35c`, is the zero or
  unordered lane. It stores the old `r12[0]` back and scales
  `rsi[0]` and `rdi[0]` by that old value, then joins the
  same dot. Later lanes repeat that `vdivss`, and a zero or
  unordered lane again keeps the old `r12` value as the
  scale. `cmpq $0x29c, %r9` / `je` at `0x14012b46f` leaves
  to `0x140126df7` and does not pass through the lane
  `0x2a0` block. Otherwise
  `0x140126ae0` walks those 168 floats. The mask is
  `r12[i] != 0`. `newton` is one `vrcpps` step on `r12[i]`.
  `B[i]` is the float at `rbp-0x3ef0 + i`. The stored
  `r12[i]` is `newton * B[i] * r12[i]` when the mask is set
  and 0 otherwise. The stored `rsi[i]` and `rdi[i]` are
  `newton * B[i]` times the old value under that mask. The
  same loop sums `r13[i] * stored rsi[i]` and
  `r13[i] * stored r12[i]` from 0. `0x140126d76` loads
  `r12` at offset `0x2a0` into `xmm0`. `jne` at
  `0x140126d9e` is taken only when that float is ordered and
  not zero. The target `0x1401289a7` divides the float at
  `rbp-0x3c50` (`rbp-0x3ef0 + 0x2a0`) by `xmm0` with
  `vdivss`, multiplies the quotient by the old lane, and
  jumps to `0x140126da8`. The ordered-zero or unordered
  fall-through copies `xmm0` to `xmm1` and stores that back
  at `r12+0x2a0`, then multiplies `rsi` and `rdi` at that
  offset by the old lane. Both edges then add
  `r13[0x2a0] *` the stored `rsi` and the stored `r12` into
  the running dots. `jbe` at
  `0x140126dff` skips the scale when that stored-`r12` dot
  is at most the `1e-6` at `0x14035fc70`, or unordered.
  Otherwise each lane of `rsi` and of `rdi`, including lane
  `0x2a0`, gains `(dot(r13, original rsi) / dot(r13, original r12) - dot(r13, stored rsi) / dot(r13, stored r12)) * stored r12[i]`.
  The original dots include lane `0x2a0` from the values
  saved at `0x140126a42`, `0x140126a54`, and `0x140126a62`.
  The wider edge at `0x140126e7b` broadcasts lane 0 of
  `xmm10` and adds that scale times `r12` into `rsi` and
  into `rdi`. The first 32 bytes are a peel. `r11` then
  runs from `0x20` through `0x220` by `0x80`, and each
  trip covers the next `0x80` bytes. Lane `0x2a0` is the
  scalar `vaddss` at `0x1401270ad`. `r12` is not stored.
  A gap of `0x18` or less, and a clear low byte of `r11`,
  jump to `0x14012b5df` before that add. From lane 0 through
  offset `0x2a0`, that block adds `xmm10 * r12[i]` into
  `rsi[i]` and into `rdi[i]`. It does not store `r12` and
  does not divide. It jumps to `0x1401270e1`. `0x140127141` copies the 168 floats of
  `rsi` to `[rbp-0xbbd0] + player * 0x14b8 + 4` and the 168
  floats of `rdi` to that base `+ 0x2974`. Lane `0x2a0` of
  `rsi` is stored at the base `+ 0x2a4`, and lane `0x2a0` of
  `rdi` at the base `+ 0x2c14`. `5 << player` is ORed into
  the dword at `[rbp-0xbbd0]`. Overlap jumps to
  `0x14012b0e1`. That block adds the qword at `rbp-0xbbd0`
  to `r15`, then copies `rsi` at offsets `0` through `0x2a0`
  to `r15 + 4 + offset` and `rdi` to `r15 + 0x2974 + offset`.
  It jumps to `0x14012736b`, which ORs `5` shifted by the
  byte at `rbp-0xbbc0` into the dword at `[rbp-0xbbd0]` and
  jumps to `0x140127727`. The `ret` at `0x140127769` does not write
  `eax`. `calc_ev` stays uninstalled. The other fall-through
  probes `align16(child count * 0x14b8)` and calls
  `0x14013b4f0` into `rsp+0x40` from the same node. A type
  byte equal to the dword at `rbp-0xbbc0` jumps to
  `0x14012776a`. A zero child count on the unequal path jumps to
  `0x14012875c`, which reloads `rsp` from the qword stored at
  `rbp-0xbc48` (`0x140125995`) and jumps to the epilogue at
  `0x140127727`. It does not run the multiply walk. A zero
  width on that path jumps to `0x14012bfb3`. That block saves
  `rbp-0x2a30` at `rbp-0xbbf8`, `rbp-0x53b0` at `rbp-0xbc08`,
  `rbp-0x6870` at `rbp-0xbbd0`, and `rbp-0x3ef0` at
  `rbp-0xbc00`, copies the sixth argument into `r12` and the
  `0x14013b4f0` buffer into `r13`, clears `r14` and
  `rbp-0xbbf0`, and jumps to `0x140125e71`. On this entry
  that label calls `0x1401258c0` with the child at
  `(%node+0x10)[r14]`. This entry cleared `r14`, so the child
  is child 0. Argument 1 is `rbp-0x3ef0`, argument 2 is
  `rbp-0x2a30`, argument 3 is `rbp-0x6870`, argument 4 is
  `rbp-0xbbc8`, argument 6 is the sixth argument saved in
  `r12`, argument 7 is `rbp-0x53b0`, and argument 8 is the
  player at `rbp-0xbbc0`. The width is read again from
  `node+0x2a`. Zero jumps to `0x1401289c0` before any add.
  That block adds 1 to `r14` and `0x52e` to the qword at
  `rbp-0xbbf0`, then compares `r14` with the child count at
  `node+0x28`. A count still above `r14` jumps back to
  `0x140125e71` and calls the next child into the same three
  buffers. Once the index is no longer below the count it
  jumps to `0x14012875c`. A nonzero re-read continues into the
  `0x3e` overlap tests and a three-buffer add; the dump ends
  at `andl $-4, %r8d` at `0x1401260fd`, and that add is not
  the path a zero width takes. The equal-player arm is
  `0x14012776a`. `r11`
  there is still the buffer `0x14013b4f0` filled at
  `0x1401259ce`, and `r14` is still the sixth argument.
  It saves `rsp` at `rbp-0xbc58` and allocates two stack
  slabs of `align16(child_count * 0x2a4)` through the stack
  probe. A zero child count jumps to `0x14012b5ab`, which
  stores the width at `rbp-0xbc50`, loads the flag qword, and
  jumps to `0x140128a0f`. A zero width jumps to `0x14012c200`.
  That block stores the first slab at `rbp-0xbc28`, the second
  slab at `rbp-0xbc30`, `rbp-0x6870` at `rbp-0xbc20`, and
  `rbp-0x53b0` at `rbp-0xbc38`, clears the child index at
  `rbp-0xbc00`, and jumps to `0x140127c12`. The call there is
  `0x1401258c0` on child 0. Argument 1 is the first slab,
  argument 2 is the second slab, argument 3 is `rbp-0x6870`,
  argument 4 is `rbp-0xbbc8`, argument 6 is `rbp-0x53b0`,
  argument 7 is the incoming seventh argument, and argument 8
  is the player. The width is read again after the return.
  Zero joins `0x14012b284`.
  For a width above 7 the arm writes `width` floats at
  `rbp-0x53b0`: lane `i` of child `c` is the sixth argument's
  lane `i` times lane `i` of the `0x14013b4f0` row at
  `c * 0x52e`. The vector trips cover eight lanes. The
  remainder is the `vmulss` sequence at `0x140127b8d`.
  Width 1 through 7 jumps to `0x14012b50a`, which clears the
  start index and joins that same `vmulss` sequence, so those
  widths write the same product from lane 0. It then calls
  `0x1401258c0` on child `c`. The first two arguments are the
  two slabs plus `c * 0x2a4`. The third is `rbp-0x6870`. The
  fourth is the saved `rbp-0xbbc8`. The fifth is the child.
  The sixth is the product just stored. The seventh is the
  incoming seventh argument. The eighth is the player. After
  the return, a zero width jumps to `0x14012b284`. That block
  skips the add, advances the child index, and jumps to
  `0x14012c2e4` once the index reaches the count. The width
  in `eax` is 0 on that jump, and the block stores it at
  `rbp-0xbc50`. Flag bit `0x4000000` clear jumps to
  `0x14012c5b1`. The child count stored at `rbp-0xbbd0` is
  positive on this exit, so that block jumps to `0x140129804`.
  That label restores `rsp` from `rbp-0xbc58` and jumps to
  `0x14012875c`, which restores `rsp` from `rbp-0xbc48`. The
  slab pointer does not survive, and this exit does not add
  into the outer arguments. The set bit tests the same count and,
  when the count is 0, joins `0x140128a0f`. A positive count
  with bit 0 set also jumps to `0x140129804`. Bit 0 clear
  stores 0 at `rbp-0xbbf0` and joins `0x14012c27d`. That
  dword is 0, so bit 7 clear takes `0x14012c59c` and returns
  through `0x140129804`, and bit 7 set takes the same exit
  at `0x14012c291`. Neither arm reaches `0x14012a100`.
  A live width continues. Width 1 through 7
  jumps to `0x14012b530`, which clears the start index and
  joins the `vmulss` add at `0x140127ea0`. A wider width adds,
  into the third argument, `row[c][i] * (rbp-0x6870)[i]` for
  each lane below the width. A multiple of 8 leaves through
  `0x14012b2f6`, which advances the index and jumps to
  `0x1401289e9` once the index reaches the count, or else
  advances the slabs and the row and jumps to `0x140127839`.
  The other widths finish in the `vmulss` sequence at
  `0x140127ee2` and fall into `0x140127f72`. The child index
  then advances. Each step adds `0x2a4` to both slab pointers
  and `0x52e` to the row offset, and jumps to `0x14012782c`.
  Signed `jle` at `0x140127f94` leaves for `0x1401289e9` once
  the index reaches the count. That exit tests flag bit
  `0x4000000` and jumps to `0x14012981a` when it is set. A
  zero child count there joins `0x140128a0f`. A positive
  count adds, into both slab bases, lane `i` of the third
  argument times the float at `([node+8] + 0x530)[c]`. The
  bases are `rbp-0xbc08` and `rbp-0xbc10`, and each child
  advances them by `0x2a4`. The scale runs after the child
  loop, so every child reads the finished third argument.
  The width was stored at `rbp-0xbc50` by `0x140127c8a`.
  Width 3 or less, and either overlap miss, jumps to
  `0x14012af4e`, which writes that same product and joins
  the child step at `0x140129cb6`. Width 4 through 7, after
  both overlap tests pass, jumps to `0x14012b556`. That stub
  stores the width at `rbp-0xbbc8`, clears `esi` and `ecx`,
  and jumps to `0x140129bd9`. The block broadcasts the float
  at `r14` and adds four lanes of `rbx`, times that float,
  into both slabs at byte offset `r11 << 2`. `r11` is the
  child index times `0xa9`, so the offset is `c * 0x2a4`.
  Width 4 has `(width & 3) == 0` and jumps to the child step
  at `0x140129cb6`. Widths 5, 6, and 7 continue at lane 4
  with the scalar `vmulss` / `vaddss` at `0x140129c18`, one
  lane at a time, index `c * 0xa9 + lane`, and join the same
  child step. The product is the same one the wider arm
  writes. After the last child
  the block restores the row base, the first slab, and the
  flag qword and falls into `0x140129d06`. The
  clear path reloads the child count the loop stored at
  `rbp-0xbbd0`. Nonzero jumps to `0x140129d06`. Zero falls
  into `0x140128a0f`, which also receives the flag-set
  zero-count join. It zero-extends the width at `rbp-0xbc50`
  into `r10d`. `r8` is still the flag qword loaded at
  `0x1401289f0`. Bit 0 clear jumps to `0x14012c269`, which
  stores that width at `rbp-0xbbf0`, stores 0 at
  `rbp-0xbbd0`, and tests flag bit 7. Bit 7 set and a zero
  width jump to `0x140129804`. Bit 7 set and a nonzero width
  store `width-1` at `rbp-0xbc18`, load `[node+8]` into `r9`,
  and jump to `0x14012a100`, which was not closed. Bit 7
  clear jumps to `0x14012c59c`. A zero width there also
  jumps to `0x140129804`. A nonzero width jumps to
  `0x14012b741`, which copies `width*4` bytes from the
  pointer at `rbp-0xbc10` to `rdi` and then, because
  `rbp-0xbbd0` is 0 on this entry, jumps to `0x140129804`.
  The same copy is reached from other blocks, and the dword
  at `rbp-0xbbf0` is the width only on this entry. Bit 0 set
  at `0x140128a21` stores the width, `width-1`, and a zero
  child index. A zero width `vzeroupper`s at `0x140129801`
  and falls into the same epilogue. The nonzero-width join
  at `0x140128a49` was not closed. The positive child
  count on the flag-`0x4000000`-clear exit does not reach
  it. `jne` at `0x140128a09` goes to `0x140129d06` while
  `r10d` is still the width restored at `0x140127c80`,
  `r11` is still the `0x14013b4f0` buffer, `r12` is still
  the first slab base, and `rsi` is still the first
  argument. `rbp-0xbbf0` and `rbp-0xbc18` are still the
  width and `width-1` stored at `0x140127c9f` and
  `0x140127ca9`. For every child, a width above 7 adds
  `slab[c][i] * row[c][i]` into the first argument.
  `slab[c]` is the first argument that child received.
  The row stride is `0x14b8` bytes. Width 7 or less jumps
  to `0x14012af45`, which clears the lane index and joins
  the same tail at `0x140129f9f`. That tail writes the
  same sum from lane 0, with row index `c * 0x52e + i`
  and slab index `c * 0xa9 + i`, and joins the child
  advance at `0x14012a097`. After the children it reloads
  the flag qword into `rsi` and reloads `rdi` as the
  second argument. Bit 0 set jumps to `0x140128a49`.
  `width-1 <= 6` clears the lane index and joins
  `0x140128e40`. A wider width stores
  `row[0][i] * second_slab[0][i]` over the second
  argument, eight lanes at a time, and the same tail
  finishes the leftover lanes. The store is a replace.
  A child count of 1 returns through `0x140129801`.
  A count of 2 or 3 stores 1 at `rbp-0xbc00` and joins
  `0x14012947c`. A count above 3 with `width-1 > 6`
  adds later children in pairs, starting at child 1.
  Each pass adds two products into the second argument.
  The strategy pointer advances by `0x2970` and the slab
  pointer by `0x548`. The index starts at 1, steps by 2,
  and stops once it equals `((count - 4) & ~1) + 3`,
  which is the dword stored at `rbp-0xbc00`. `r11` is
  not written in that pass, so it is still the row base.
  `width-1 <= 6` at `0x140128f6b` clears the lane and joins
  `0x1401292b4`. That tail adds the same two products from
  lane 0: child `r15` and child `r15 + 1`, four lanes and
  then at most three scalar lanes. The pair loop enters
  with `r15 = 1`, the strategy lane base at `rbp-0xbbc8`
  equal to `0x52e`, and `rsi` equal to `0xa9`. The shared
  step at `0x14012944c` adds `0xa5c` to that lane base,
  adds `0x152` to `rsi`, adds 2 to `r15`, and returns to
  `0x140128f64` until `r15` equals the limit.
  `0x14012947c` then adds
  one child at a time from that index while the index is
  below the count: `second[i] += second_slab[c][i] * row[c][i]`.
  `width-1 <= 6` there clears the lane and joins the same
  scalar add at `0x1401296f6`. The index step is at
  `0x1401297e2`, and a finished count returns through
  `0x140129801`. A multiple of 8 takes the same step at
  `0x14012c2c0`. Bit 7 clear jumps
  to `0x14012b73e`. That block copies `width * 4` bytes
  from the second slab onto the second argument. A child
  count of 1 then returns through `0x140129804`. A greater
  count continues at `0x14012b76f`. That block stores
  `width-1` at `rbp-0xbbc0` and starts the child index at 1.
  A count of 2 or 3 joins `0x14012baf6`. A count above 3
  stores `((count - 4) & ~1) + 3` at `rbp-0xbbb8`.
  `width-1 <= 6` clears the lane and joins `0x14012b9fa`.
  A wider width takes the elementwise maximum of two
  second-slab rows into the second argument, starting at
  child 1. The rows are `0x2a4` bytes apart. There is no
  strategy multiply. The index starts at 1, steps by 2, and
  the slab pointer steps by `0x548`, until the index equals
  that stored limit. When the 8-wide groups cover the width,
  `0x14012bf89` advances the same pair and either returns to
  that body or, at `0x14012c44c`, copies the limit into the
  child index and joins `0x14012baf6`. The `0x14012b9fa`
  tail is that same two-row maximum, four lanes and then at
  most three scalar lanes. `0x14012baf6` then takes one
  child at a time from the stored index. `width-1 <= 6`
  clears the lane and joins `0x14012bed3`, so the narrow
  width starts at lane 0. A wider width takes the elementwise
  maximum of that one second-slab row into the second
  argument, and the same four-lane and scalar tail finishes
  a leftover width. The index step is at `0x14012bf6c`:
  add 1, advance `0xa9` lanes, and return through
  `0x140129801` once the index reaches the count. A multiple
  of 8 takes the same step at `0x14012c339` and stays in the
  wide body while children remain.
  Bit 7 set loads `[node+8]` into `r9` and falls into
  `0x14012a100`. `r13d` is the width. `width-1 <= 14`
  takes `0x14012c36c`. Lane `i` of child 0 replaces the
  second argument: a zero byte at `[node+8] + i` copies
  the second slab, and a nonzero byte stores that float
  times `row[0][i]`. A child count above 1 then walks
  children 1 through `count-1`. A zero byte stores
  `max(second[i], slab[c][i])`. A nonzero byte adds
  `slab[c][i] * row[c][i]`. The row step is `0x14b8`
  and the slab step is `0x2a4`. That walk ends at
  `0x140129804`. A width above 15 stays in `0x14012a100`.
  The two compares at `0x14012a118` and `0x14012a121` take
  the same scalar walk when `[node+8]` overlaps the second
  argument. The non-overlapping walk at `0x14012a12a`
  replaces child 0. Groups of 16 lanes run until the index
  equals `(width >> 4) << 4`. An odd group count peels lanes
  `0 .. 15` first. A zero byte at `[node+8] + i` stores the
  second-slab float. A nonzero byte stores that float times
  `row[0][i]`. The lanes after that multiple of 16 repeat
  the same one-lane store. `0x14012c1ee` returns through
  `0x140129804` when the child count is at most 1. A greater
  count jumps to `0x14012a5f3`. The same two compares as
  `0x14012a118` take `0x14012c3c0` when `[node+8]` overlaps
  the second argument. `r13` is still the width loaded at
  `0x14012a107`, and `r9` is still `[node+8]`: the child-0
  walk does not write either. The non-overlapping body
  starts the child index at 1, the strategy row at
  `r11+0x14b8`, and the slab at the second slab plus
  `0x2a4`. Groups of 16 lanes run until the mask pointer
  reaches `(width >> 4) << 4`. A zero mask byte stores
  the max of the second argument and the slab float. A
  nonzero mask byte stores the second argument plus that
  slab float times `row[child][i]`. The blend mask is the
  sign-extended nonzero test, so a set high bit selects
  the product-add. An exact multiple of 16 jumps to
  `0x14012ad1f`. Each leftover lane stores that same max
  when its mask byte is zero, including the last lane
  through `0x14012c1a7`. A nonzero leftover byte stores
  the same product-add. The stubs at `0x14012b24e`,
  `0x14012b26b`, `0x14012b2dc`, `0x14012c1b3`, and
  `0x14012c1d0` were read, and the last leftover lane
  does that add inline at `0x14012ad00`. The other
  nonzero stubs were not opened. `0x14012ad1f` adds 1 to
  the child index, `0x14b8` to the strategy pointer, and
  `0x2a4` to the slab pointer. The index equaling the
  child count returns through `0x140129804`. Otherwise
  it returns to `0x14012a7de`. A taken overlap joins
  `0x14012c3c0`, the scalar later-child entry the
  width-at-most-15 path falls into. That entry loads the
  count from `-0xbbd0(%rbp)`, advances the strategy by
  `0x14b8`, and starts the slab at the second slab plus
  `0x2a4`. The end pointer is the second slab plus
  `count * 0x2a4`. Each child walks lanes `0 .. width-1`.
  A zero byte at `[node+8] + i` stores the max of the
  second argument and the slab float. A nonzero byte
  stores the second argument plus that slab float times
  `row[child][i]`. The mask pointer does not advance
  between children. The next child adds `0x2a4` to the
  slab and `0x14b8` to the strategy. The slab pointer
  reaching the end jumps to `0x140129804`. The
  `movl` at `0x140127fc6` is the
  type-2 entry already described, not this loop's
  fall-through. `0x1400f8217` was not entered. The
  street-above-2 arm is installed; see the `calc_ev_pp`
  bullet. [assembly]
- `calc_ev` checks the tree, the running state, a case-sensitive player
  (`OOP` / `IP` / `hero` / `villain` / `0` / `1`), then a node token. A bad path is
  `incorrect path` or `incorrect node`. `strcmp` of `0x14035cdf3`
  (`calc_ev`) at `0x1400f88c2` is the command. A null tree jumps
  `0x1400f305a`. Running (`cmpl $1` of `0x14033d824`) jumps
  `0x1400f27db`. A null token jumps `0x1400f30c7`. Nonzero from
  `0x1400c5030` jumps `0x1400f51fe`. Then `testb $0x20, 0x1a(%tree)`
  at `0x1400f893d`. Byte `+0x1a` is bits 16–23 of the flag qword at
  `+0x18`, so that bit is flag `0x200000`. Set jumps to `0x1400f8af1`.
  That arm memsets two `0x14b8` buffers and calls the named body
  `0x14015d7d0` at `0x1400f8bbf`. After the return it prints 169
  `%.9f ` values (`0x14035cdfb`) from the first argument
  (`cmpq $0xa9` at `0x1400f8be3`) and 169 from the second
  (`0x1400f8c18`), each line ended by `ecx = 0xa` /
  `call 0x140308a48`. The clear arm does not call `0x14015d7d0`.
  It calls `0x1401e9270`, `0x14002f7d0`, `memcpy` of `0x210`,
  `0x1401161a0`, `memcpy` of `0x2970`, `0x140120f70` twice (destinations
  `rbp-0x8e2f0` and `rbp-0x79770`), and `0x14013b4f0` into
  `rbp-0x50070`. The player dword is the `movl` of `-0x92878(%rbp)`.
  The loop at `0x1400f8a88` walks `rbx` from 0 to `0x14b8` by 4.
  `vcomiss` compares the float at `(rbp-0x50070 + player*0x14b8 + rbx)`
  with 0. `vcomiss` sets ZF on equal or unordered, and the `jne` tests
  only ZF, so the following `vmulss` runs for +0, −0, and NaN. The
  multiplier is the dword at `0x14035f740`, which is `0x7f800000`
  (`+inf`). A nonzero ordered float is stored unchanged. Then
  `0x1401e93e0` is called twice (`0x1400f8abd`, `0x1400f8ad0`) with
  `rdx` = the qword at `0x14033d820+0x87c8`. A later non-null token
  jumps back to `0x1400f8956`. `0x1401e93e0` asks `0x1402f3750` for
  `0x14f8` bytes, calls `0x140121ff0` with the caller's float buffer,
  and prints three floats at `rsp+0x20/0x24/0x28` with format
  `0x140364a59` (`%.9g `, trailing space). The loop starts at
  `rsp+0x2c` and ends when `rbx == rsp+0x14d8`, stride `0x24`.
  Each pass prints nine floats: `(%rbx)` and, after the add, the eight
  at `-0x20` through `-0x4`. `(0x14d8-0x2c)/0x24 = 147` groups, so
  `3 + 147*9 = 1326`. `movl $0xa, %ecx` / `call 0x140308a48` then
  `ret` at `0x1401e9582`. The next function starts at `0x1401e9590`.
  The clear arm therefore prints two lines of 1,326 `%.9g ` values.
  `0x140121ff0` is the transform inside `0x1401e93e0`. Its `rdx` is
  the caller's float buffer and its `rcx` is the stack line that is
  printed. Its `r8` is the caller's second argument, the qword at
  `0x14033d820+0x87c8`. The image bytes at that address are 0.
  Every `.text` displacement `0x87c8` is a load. A fresh image
  therefore takes the ordered copy, unless some other write
  covers the address. A non-null `r8` scatters 1,326 floats:
  `out[index[i]] = src[i]`, where `index` is 1,326 signed dwords at
  `r8`. The first three are scalar. The loop starts at byte `0xc`,
  steps `0x24`, and stops when the cursor equals `0x14b8`
  (`147 * 9 + 3 = 1326`), then `ret` at `0x1401220de`. A null `r8`
  copies 1,326 floats from `rdx` to `rcx`. The wide copy steps
  `0x160` until `0x14a0`, then stores 16 bytes at `0x14a0` and two
  floats at `0x14b0` and `0x14b4` (`ret` `0x1401222db`). The close
  copy (`(rcx - rdx - 4) <= 0x18` unsigned) is nine scalar floats
  per step of `0x24` through `0x14b8` (`ret` `0x140122376`).
  `0x140120f70` writes the caller's `rdx` from its `rcx`. A null
  `r8`, or both dwords at `r8` and `r8+4` equal to 0, copies 1,326
  floats. The wide copy steps `0x160` until `0x14a0`, then stores
  16 bytes at `0x14a0` and the floats at `0x14b0` and `0x14b4`
  (`ret` `0x140121484`). The close copy (`(rdx-rcx-4) <= 0x18`
  unsigned) is nine scalar floats per step of `0x24` through
  `0x14b8` (`ret` `0x14012153e`). Otherwise the index base is
  `0x140346700`. `r9d == 4` stores
  `dest[int32[base + dword[r8]*0x14b8 + i]] = src[i]` for
  `i` in `0 .. 1325` and returns at `0x14012127f`. Any other `r9d`
  first scatters `src` onto the stack through row `dword[r8+4]`,
  then scatters that stack onto `dest` through row `dword[r8]`,
  and returns at `0x14012118b`. Those rows are the seven 1,326-int
  suit rows already listed, and row 0 is the identity. The
  `calc_ev` calls pass `r8 = rbp-0x8f5ac` and `r9 =` the dword at
  `rbp-0x8f5a4`. Those are offsets `0x204` and `0x20c` of the
  `0x210` record `0x14002f7d0` returns. That function's `rcx` is
  the record and its `r8` is the path. The stack record at
  `rsp+0x90` is memset to 0. A first byte other than `r`
  (`0x72`), or a failed match, memsets the caller's record and
  stores `-1` at offset `0x200` (`0x14002fcb0` and
  `0x140030297`). `calc_ev` jumps to `0x1400f695c` when that
  dword is `-1` (`cmpl` at `0x1400f89c7`). A path with no colon
  (`je` at `0x14002f925`) keeps the root. The success exit stores
  the street byte of the node the walk stopped on at stack
  offset `0x20c` (`movl` at `0x14002ff30`) and `memcpy`s `0x210`
  bytes onto the caller's record. Offsets `0x204` and `0x208`
  stay 0 unless the chance-card arm stores the return of
  `0x140120e90` at `0x204 + 4 * (street - 3)` (`0x140030193`).
  That arm compares two letters with `AKQJT98765432` and `shdc`
  `0x140120eb0` (`ret` `0x140120ee0`) returns the edge id unchanged
  unless that suit's profile dword is `-1`, then
  `card - suit + dword[profile + 4]`. `0x1400ba660`
  (`ret` `0x1400ba670`) is `id & 3` for an id in `0..51`.
  `0x140120e90` (`ret` `0x140120eab`) returns `max` when `min` is 0
  and `a + b + 1` otherwise. The store at `0x140030193` runs only
  when the profile dword of the suit of the street-4-remapped card,
  before that rewrite, is `-1` (`jne` `0x14002fc1d` at
  `0x140030167`). Street byte 4 and a positive dword at record
  `0x204` first replace the edge id through `0x140120ef0`
  (`jle` `0x1400300d3` skips it). `0x140030301` stores 1 at
  `0x1403950ec` and jumps to the fail memset. That dword is not
  this printer. When both selector dwords are 0, both `0x140120f70`
  calls are the ordered 1,326-float copy, and the street dword
  is not consulted. The printer's index qword at
  `0x14033d820+0x87c8` is 0 in the image, and every `.text`
  displacement `0x87c8` is a load, so a fresh image takes the
  ordered copy in `0x140121ff0` as well. The two printed lines
  are then the two buffers in combo order, after the `+inf`
  multiply on the first. `0x1401161a0` calls `0x140115e70`,
  then multiplies the second 1,326 floats by the float at
  `rsp+0x4c` unless `vcomiss` against `0x14035fa70` finds
  equality or unordered. That constant is `1.0`. The loop
  steps `0x160` from `rsp+0x1508` until `rsp+0x29a8` (15
  trips) and the tail stores the last 24 bytes through
  `rsp+0x29c0`. The first 1,326 floats, at `rsp+0x50`, are
  not in that multiply. `memcpy` of `0x2970` from `rsp+0x50`
  then returns at `0x1401163fd`. The caller's first
  `0x140120f70` reads that first half (`rbp-0x64bf0`) and
  the second reads `rbp-0x63738`, which is `0x14b8` later.
  `0x140115e70` memsets that `0x2970` output. `0x14002d740`
  returns `xmm6` in `xmm0` (`vmovaps` at `0x14002de59`,
  `ret` at `0x14002de78`). `xmm6` starts as the `1.0` at
  `0x140357444`. A type other than 0, 1, 2, or 4 jumps to
  that return with no store. Type 4 calls `0x14013b4f0`
  into `rsp+0x30` and copies 1,326 floats from that buffer
  and from `buffer + 0x14b8` into the two halves of the
  destination. A lane is stored as 0 in both halves when
  the dword at `record + 0x200` is nonzero and a table
  dword equals a board byte copied from `node + 0x20`.
  `%r10` is `qword[0x14036ffc0]` (`0x140339140`) and `%r11`
  is `qword[0x14036ffd0]` (`0x140337c80`), loaded at
  `0x14002d7e2` and `0x14002d7e9`. Lane `rax / 4` compares
  those two int32s with the first `street` board bytes.
  `edx` is byte `+0x25`. Street 1 through 4 stop before the
  next byte, and street 5 also compares byte `+0x24`. A
  match stores 0 in both planes. When
  `index + 1` is greater than or equal to that dword,
  type 4 returns without another multiply. `calc_ev`
  passes index 0. `r:0` stores count 1 at `0x14002fc4f`,
  not 0. `index + 1` is not below that count, so type 4
  returns the scale `1.0` and `0x1401161a0` skips its
  multiply. A greater count recurses and `vmulss`s the
  child `xmm0` into `xmm6` only. The per-hand product is
  the type 0 or 1 `vmulps`. Type 2 calls `0x1400b4970`. Its only
  `ret` is `0x1400b4caa`, and `0x1400b4f70` is the next
  function. When `0x1400b3d20` returns 0, `0x1400b4970`
  copies both `0x14b8` planes when the pointers differ,
  and the returned scale is the f32 at `0x1403596a8`
  (`00 00 80 3f`). A nonzero return reloads the scale from
  `0x24(%rsp)`. The two stores into that slot are the f32
  at `(%rax,%r14,4)` (`0x1400b3f70`) and the f32 at
  `0x8(%r10,%r9,4)` (`0x1400b41c0`). `0x1400b4280` calls
  this function and is not part of it. Byte `+5` of the
  first record being 0 and byte `+5` of the second being
  3 calls `0x1400b4880` instead. A null pointer from that
  call takes the same `1.0` copy. A live pointer returns
  the `xmm0` that call produced. `0x1400b4880` returns the
  same `1.0` and stores 0 when the qword at `0x1403b3c20`
  is null, when byte `+5` is not 3, or when the loaded int
  is 0. Otherwise `xmm0` is the f32 at
  `qword[0x1403b3c28] + 4*slot - 4`. The three card bytes
  are reordered before that load. Those qwords were not
  read, so this scale is not installed. The caller
  stores that `xmm0` through the sixth argument, then
  calls `0x14010f090` with the original node, the node
  `0x14002df60` returned, and the buffer at `rsp+0x4130`.
  `0x14010f090` allocates a type-4 node (`ecx = 4`), copies
  the path node's 6-byte record and its chip ushorts,
  calls `alloc_node_payload`, and `0x14013cb70` copies the
  buffer's two planes into that payload. Child 0 is the
  path node. The flag qword starts as the original node's
  `+0x18` with bit 39 cleared. Bit 5 set and a street of
  at most 4 ORs bit 40. The mask `0xfffffffc3eff5fef`
  clears bits 4, 13, 15, 24, 30, 31, 32, and 33. Unless
  the path node is type 2 with street above 2, bits 13,
  15, 24, 30, 31, and 32 are ORed back from the path
  node's flags (`0x1c100a000`). That type-2 arm calls
  `0x14003b080` and ORs its `rax` into the flags. The
  function starts with `jmp 0x14003b0a2`, which loads
  `+0x18` and continues the walk only when type byte
  `+0x26` is above 1. It stops when `+0x28` is 0, when
  `+0x10` is null, or when bit 25 (`0x2000000`) of the
  flags just loaded is set. Otherwise `rcx` becomes child
  0, `*(*(+0x10))`, and the type test repeats. The only
  `ret` is `0x14003b0b9`. `rax` is those flags ANDed with
  `0x1c100a000`, so the value ORed back is bits 13, 15,
  24, 30, 31, and 32 of the node where the walk stopped.
  Bit 25 is not in that mask. `0x14003b0c0` is the next
  function. The return is the new node. The street
  test reads that node's `+0x25`, the copied path street.
  Street 0 takes the 169-wide calls. Street 1 or 2 `puts`
  `Wrong board len!` (`0x14035f9c4`) and calls
  `0x140308af0` with `ecx = 1`. Street 3 or more calls
  `0x140087630` with `r9` equal to this new node. The
  fifth argument 0 passes `rcx = rsp+0x17c0`,
  `rdx = rsp+0x300`, and `r8 = rsp+0x2c78`. A nonzero
  fifth argument swaps the first two. Both memset
  `0x14b8` bytes at `rsp+0x4130` before the call. The
  `memcpy` of `0x2970` from `rsp+0x17c0` still copies the
  walk's first buffer and its third buffer. The second
  buffer is not in the copy. The floats stay uninstalled
  because the walk's stores on this new node were not
  re-read. The named body
  `0x14015d7d0` is only the flag-`0x200000` arm. Its first argument is
  the output and its second is another 169-float buffer. The fourth
  argument is the player-like dword. It zeroes `0x2a4` at `rsp+0x30`
  and at `rsp+0x2e0`, `calloc`s `0x2e9e` floats, calls `0x14002d0d0`
  and `0x14002df60`, then `0x14015c0d0`. `0x14002d0d0` loads the dword
  at `[r8+0x200]`. If `r9d > 0` and `r9d >=` that dword it jumps
  `0x14002d458`. Type byte `[rcx+0x26] == 0xb` jumps `0x14002d5e9`
  before the child load. Otherwise the child is
  `(*(rcx+0x10))[*(r8+4*r9)]`. Type above `0xb` then jumps
  `0x14002d46b`. Type `0xa` jumps `0x14002d60a`. The fall-through
  asks `0x1402f3750` for `uint16[rcx+0x28] * 0x14b8` rounded up to 16,
  calls `0x14013b4f0` with the stack pointer at `rsp+0x20` and the
  node in `rdx`. The destination row is the incoming `rdx` plus
  `type * 0x14b8`. The other row is that stack buffer plus
  `int32[r8 + 4*index] * 0x14b8`. Eight floats at offset 0 are
  multiplied first (`vmulps` at `0x14002d1c9`). `rax` then starts
  at `0x20` and each pass stores `0x140` bytes, ten `ymm`
  products, then adds `0x140`. `cmpq $0x2a0, %rax` at
  `0x14002d413` repeats from `0x14002d1d8` while `rax` is not
  `0x2a0`, so the two passes cover `[0x20, 0x2a0)`. Together
  with the first eight floats that is bytes `[0, 0x2a0)`, 168
  floats. Lane 168 is `vmulss` of the same two rows at `+0x2a0`
  (`0x14002d43b`), stored at
  `dest[type * 1326 + 168]`. The recursive call at
  `0x14002d450` passes the child node, the same destination
  base, the same record, and `index + 1`, then `ret` at
  `0x14002d46a`. Type `0xb` does not store: `vzeroupper` at
  `0x14002d5e9` jumps to that same `ret`. A type above `0xb`
  that is not `0xc` `puts` `Incorrect node type!`
  (`0x140357116`) and calls `0x140308af0` with `ecx = 1`.
  Type `0xc` falls into a different multiply at `0x14002d475`,
  which was not reduced. Type `0xa` jumps to `0x14002d60a`,
  which was not reduced.
  `0x14015c0d0` moves `rcx→rsi`, `rdx→rbx`, `r8→rdi`, `r9→r12`.
  The fifth dword, `[r10+0x20]` after `leaq 8(%rsp), %r10`, is `r13`.
  Type `0xb` jumps `0x14015c3cb`. Type above `0xb` jumps
  `0x14015c5e4`. Type `0xa` jumps `0x14015d3c8`. A stack `memset` of
  `0x2a4` runs before the compare with `r13`. If the type byte is not
  `r13d`, the three argument buffers are each `memset` of `0x2a4`.
  Child count 0 jumps `0x14015c5c8`. Otherwise overlap tests
  (`cmpq $0x3e`) and a recursive `call 0x14015c0d0` on
  `(*(node+0x10))[r14]`, then `vaddps` of those three scratches back
  into `rbx`, `rsi`, and `rdi`. `%r10` starts at 0 and steps by
  `0x60`. `cmpq $0x2a0, %r10` at `0x14015c35e` repeats until the
  vector span is bytes `[0, 0x2a0)`. Lane 168 is `vaddss` from
  `rbp-0x5f0`, `rbp-0x330`, and `rbp-0x70`, which are byte `0x2a0`
  of the three scratches at `rbp-0x890`, `rbp-0x5d0`, and
  `rbp-0x310`, stored to byte `0x2a0` of `rbx`, `rsi`, and `rdi`.
  A further child jumps to `0x14015c1cf`. Otherwise the epilogue
  is `0x14015c5c8` and `ret` is `0x14015c5e3`. Type `0xa` of `0x14015c0d0`
  jumps to `0x14015d3c8`, which was not entered. The wide
  path of `0x14015d7d0` takes one Newton step of `vrcpps`,
  `y * (2 - x * y)`, on each group of four values in the second
  buffer, stores `stack[i] * that` into the output, and multiplies
  the second buffer by the `calloc` float at `player * 1326 + lane`.
  The index vector at `0x140360320` is `(0, 1, 2, 3)`. Lane 168 is
  exact `vdivss`: `out[168] = stack[168] / second[168]`, then
  `second[168] *= calloc[player * 1326 + 168]`. The overlap path
  (`jbe` at `0x14015d88e`) does that exact divide and multiply for all
  169 lanes and joins the same epilogue. The epilogue tail-jumps to
  `free` on the `calloc` block. Hiros still answers only `r:0`, and
  that answer is still the root `combo {:.6}` lines. [assembly]
- `add_line`, `remove_line`, `force_line`, `clear_lines`, and `show_all_lines` use the
  recovered error strings. The stored object is a chip trie, not Pio's schematic: no `:f`,
  no `:?`, and `:c` means the stored chip is 0 rather than "both players put in the same
  amount". More than 32 tokens is `Line is too long (maybe you inserted very small or 0% raise)`.
  A chip above 65535 is the stack/pot sentence. A chip above the effective stack, when
  that stack is not 0, is the bet-above sentence. `0x140055820` returning
  2, 4, or 5 is `reply_error` and joins `0x1400f26f1`, so a script does not
  abort. Return 2 is `Too many bet sizes.` The expanded check child counts,
  and `cmpw $0xf` / `ja` at `0x140055aa5` rejects the insert once 16 children
  already exist, so the 16th bet size on an equal-pot line is that sentence.
  Return 4 is `Specified line is too long. Some actions were not included in
  the tree.` (`0x14035cad0`, `0x1400f6d5c`). Return 5 is `Incorrect bet size.`
  Chips consumed before that return stay linked.
  A board-length change after lines exist is the other-street sentence. `remove_line` with
  no schematic is `missing/incorrect tree`. Removing a parent's only child is
  `Can't remove the line (it doesn't exist or is the last child)`. `force_line`
  loads the saved schematic at `0x140340210` (`0x1400f6ed4`). Null takes the
  missing-tree exit. The call at `0x1400f6efc` passes the dword line, a start
  index of 0, and the token count. A zero return is `reply_error` of
  `Specified line doesn't exists.` (`0x14035cb98`). Nonzero is `reply_ok`
  (`0x1400f7052`). The built tree is not that pointer. `0x140056d90` calls
  `0x140053b00` with a fifth argument of 0 and, on a nonzero return, tail-calls
  it with a fifth argument of 1. The probe does not store. The edit, on a type
  0 or 1 node, releases each child whose chip ushort misses the current dword
  (`0x140053950`), slides the pointer array with `memmove`, and stores the
  decremented count at `+0x28`. The node under the last matched chip is not
  dispatched. Type 2 and type 4 follow child 0 and do not consume a chip.
  Type 3 returns 0. A type above 4 prints `INCORRECT NODE TYPE %d\n`
  (`0x1403578b4`) and `exit(1)`. The chip trie has no chance nodes, so hiros
  keeps only the named child at each chip and leaves the last chip's children
  in place. `clear_lines` is refused only while the solver is
  running. `show_all_lines` needs a solved tree and prints `r`, then each prefix in
  reverse sibling order (`r:0:b30` before `r:0:c`). Empty `add_line` with a zero stack
  and a null schematic returns `incorrect or missing argument`. That empty
  `add_line` branch and the null-tree `show_all_lines` jump were not
  disassembled separately. [assembly]
- `rebuild_tree` checks the tree, then the running state. Not enough memory prints
  `ERROR: rebuild_tree not enough memory; needed: %llu MB; available: %llu MB; margin: %llu MB`,
  does not add `ok!`, and does not abort. Success prints `rebuild_tree ok!` and stores
  the current algorithm id, so a later estimate sees no size change. The printed
  needed-MB is the estimate's extra bytes plus the same 142 MB margin. `sub_1400292d0`
  adds a node's old stride and its new stride and was not finished, so this figure is
  not that function. The layout rewrite is a no-op: hiros keeps one strategy layout. [ghidra]
- `save_extension` prints `.cfr` and no `ok!`. `repeat <n> <word>` is `puts` of that one
  word, `n` times, when `n >= 0`. A missing word, a bad token, or a negative count is
  `incorrect or missing argument`. A count of 0 prints nothing. [assembly]
- `show_effective_stack` (`0x14035ce80`, `strcmp` at `0x1400f9976`) loads
  `0x14033d828`. Null jumps to `0x1400f305a` (`missing/incorrect tree`)
  before any token and with no running check. The call at `0x1400f9992`
  is `0x1400346c0` on that root. `printf` of `%u\n` (`0x14035c762`) gets
  `eax`, then `jmp 0x1400f26f1`. There is no `ok!`. The dword at
  `*(node+8)+8` is returned immediately when it is not 0 (`0x1400346d2`).
  Zero computes that dword, stores it (`movl` at `0x140034712`), and
  returns it. `0x140031e40` is the child walk. It does not read or write
  the dword. Type 3, and type 2 with a zero child count, return the
  unsigned max of the ushorts at `+0x2e` and `+0x30`. Type 2 with children,
  and type 4, replace the node with child 0. Type 0 or 1 with a zero child
  count returns 0 (`xorl` at `0x140032800`). Type 0 or 1 with children
  returns the unsigned max over every child (`vpmaxud` / `cmovbl`). A type
  above 4 prints `eff_stack should never be here!` (`0x140357180`) and
  calls `exit(1)`. The `0x3c` block at `node+8` is the `0x1401484d0`
  return at `0x1400551a0`. Nothing in that return's continuation writes
  offset 8, and `set_eff_stack`'s ushort (`0x140340200`) is not that
  dword. Hiros has no side dword, so the walk runs. A decision is the max
  over its children. A chance follows child 0. A fold or showdown is the
  unsigned max of its two chip shorts (invested since the root). An empty
  decision is 0. An empty chance has no shorts and is 0. [assembly]
- `show_build_version` is `puts` of the pointer main stores before the licence calls.
  That store is the literal `0166ea58`. It is not the licence handle. [ghidra]
- `show_save_version <path>` refuses while the solver is running, and a missing path
  is `incorrect or missing argument`. It reads 8 bytes at offset 0 and 8 bytes at
  `0x18`. Magic `0x48134ade` prints bytes 4 and 5 with `%d.%d`. The other eight-byte
  magics in `.data` at `0x14033d700` (stride `0x1c`) print the ints at `+0x14` and
  `+0x18`: `8920818a` 1.40, `6e5a067d` 1.60, `10936044` 1.80, `fe7954d5` 1.81,
  `8a80c7af` 1.90, `3b29fe29` 1.91, `bc0d1eab` 1.110, `617d07a0` 1.250, `1a91edb1`
  2.0. Anything else is `0.0`. A zero first info byte prints `no info`. Then `puts`
  of that info. No `ok!`. [assembly]
- `stdoutredi` opens the path with mode `w` and `stdoutredi_append` uses `a`. The
  `ok!` is printed after the switch, so it lands in the file. A failed open prints
  `couldn't open` and aborts the script. `stdoutback` reopens `CON` and then prints
  `stdoutback ok!` on the restored stdout. hiros keeps a capture file instead of
  reopening the process stdout, and `stdoutback` drops that capture before the `ok!`.
  The `freopen` failure text `Redirection failed` is not produced. [assembly]
- `load_script_silent` shares the nesting counter and the running check with
  `load_script`. It zeros the end-string buffer for the file, skips a read whose
  first byte is `#` without dispatching it, and restores the buffer afterwards.
  Success prints `load_script_silent ok!` and then the restored end string. A
  `set_end_string` inside the file is undone by that restore. [assembly]
- `dump_tree` / `load_tree` use the `.cfr` envelope. The header is `0x1000` bytes.
  Magic `0x48134ade` sits at 0, major `3` at byte 4, minor `0x0a` at byte 5
  (the image bytes `DAT_14033d7fd` / `DAT_14033d7fc`). Offset 8 is the file
  position after the body. Offset `0x18` is the 8-byte build id `0166ea58`.
  The 4 bytes at offset `0x10` are djb2 of the narrow registration string
  (seed `0x1505`, each byte `h = h*33 + byte`, 32-bit). The saver
  `0x140071160` hashes its sixth argument with `0x140161470` (`strlen`
  then the call at `0x140071200`) and stores `eax` at `rsp+0xb4`
  (`0x140071211`). It then seeks to `0x10` and `fwrite`s those 4 bytes
  (`0x140071448`, `0x14007146b`). Length 0 returns `0x1505` (`movl` at
  `0x1401615d0`, `ret` at `0x1401615d5`). The caller `0x1400f04f0` zeros
  a stack buffer and formats `%ls` (`0x14035afa7`) of the wide string at
  `0x1404799a0` into it (`0x1400f0572`), then passes that buffer as the
  sixth argument at both call sites (`0x1400f05ed`, `0x1400f0631`). A
  negative formatter return forces the first byte to 0 (`cmovsl` at
  `0x1400f0583`). `0x1404799a0` is in `.bss` (VA `0x14037f000`, virtual
  size `0x1cc9e8`, file raw size 0), and the image leaves it zero. An
  empty wide string hashes to `0x1505`, which is what hiros writes.
  A file from a registered Pio hashes that email and does not match.
  The email bytes were not read. Bytes `0x14` through `0x17` are not
  this store. UPI `file_checksum` is the same hash of a whole file, not
  this field. [assembly]
  The body is a preorder of 64-byte records from offset
  `0x1000`: presence qwords, then the node's `+0x20` bytes (board, street,
  type, child count, the line builder's chip shorts at `+0x2e` and `+0x30`).
  Type `4` is a root in front of the hiros tree and is followed by `0x2970`
  bytes and `0x3c` bytes. The `0x2970` is the two `set_range` planes.
  `0x14013cb70` copies 1326 floats from `0x14033d830` and 1326 from
  `0x14033ece8`, and `0x14006d808` fwrite's those bytes from `node+0`.
  The `0x3c` is the fresh bump at `node+8`. The build stores 0 at offset 4
  (`0x1400f4b8c`). The walk's increment of that counter was not reduced,
  so the save leaves the `0x3c` zero. Chance (`2`) on or below the limit
  with `r12d == 1` is the `0x60` store named with the quantizer, not a
  zero `0x5338`. `dump_tree` passes `r12d` 1, so a decision with two or
  more actions is followed by the packed raw block named below, not by
  raw floats. The `r12d == 0` walk fwrite's `node+0` for the count
  `0x140133e40` returns (`0x14006cd74`, and `0x14006d81c` when
  `0x14002df30` returns 0). Type 4 is `0x2970` (`movl $0xa5c` / `shll $2`
  at `0x140133f38`). Type 0 or 1, bit 33 clear, `n > 1`, bit 13 clear:
  flag 0 is `4 * (n - 1) * width`; bit 15 is `4 * (2 * n - 1) * width`;
  bit 30 is `4 * width * (3 * n - 2)` (`0x140197ff0` returns that product,
  or 0 when `n < 2`, `ret` `0x140198009`); bit 31 is four times the count
  `0x140188120` returns (`ret` `0x140188166`, 0 when `n <= 1`). Bit 13
  alone (`flags & 0x3c020a000 == 0x2000`) fwrite's `2 * (n - 1) * width`
  from `node+0` and the remainder from `0x140357ac0` (`0x14006d8b9`).
  Those remainder bytes were not read. The floats inside `node+0` were
  not identified, so the raw decision copy is not installed.
  `0x140136040` with bit `0x20` of byte `+0x19` clear (`je` at
  `0x1401360de`) copies f32 lanes from `*(node+0)` (`movq (%rdx), %rsi`
  at `0x14013607a`) into the caller buffer (`vmovups` at `0x140136f38`)
  and writes `1.0 -` those lanes beside them (`vsubps` at `0x140136f66`,
  `vmovups` at `0x140136f79`). `1.0` is the broadcast at `0x14013607d`
  from `0x14035fd98`. A later `vmaxps` with the zeroed `ymm4`
  (`0x14013737e`) stores that max back through the complement pointer.
  Type at most 1 jumps to `0x14013766c`, subtracts 1 from the u16 at
  `+0x28`, and joins the copy (`jmp` at `0x14013767d`). The `ret` is
  `0x140136e3e`. This arm does not store through `node+0` and it does
  not divide. It does not name the floats the raw fwrite copies.
  `0x1402787d0`, called at `0x140169f3c` before the u16 store, calls
  `0x140277db0` (`0x140278938`) and returns at `0x140278957`.
  `0x140277db0` (`ret` `0x1402780b3`, next function `0x1402786f0`)
  has no multiply, no divide, and no `u16` store. `xmm0` is `pxor`
  zero before the `movups` at `0x140277eff`. `rax` at the `ret` is
  `r15`. This body does not multiply by `1/64800`.
  Width is the ushort
  `apply_board` stores at `+0x2a`: `1326 - 0x14000b500(board)` (`subl` at
  `0x140054c33`, `movw` at `0x140054c36`). `0x14000b500` returns 0 when the
  board count byte is not 5 (`xorl %eax, %eax` at `0x14000b506`), so a flop
  or turn row is 1326 floats and a combo that uses a board card is 0. A
  5-card board subtracts the dword in the table at `0x140389708`, which is
  null on a fresh image. The writer uses 1081, the combos that miss that
  board, in combo-index order. Each stored row is one action of the average
  strategy; the last action is omitted and the display rebuilds it as
  `max(0, 1 - sum)`. A combo with no stored hand is written 0. A chance
  record stores width 1326 (`movw` at `0x140054a0a`). A terminal stores 1081
  on five cards and 1326 otherwise. Neither record adds a strategy blob.
  Those lengths change the `r12d == 0` fwrite. They do not select
  another compressed writer. `zstd_compress_node` was not read. On a
  chance node whose street equals the writer's limit, `r12d == 0`
  enters `0x14006d610`, fwrite's a `0x40` record from `rsp+0xc0`
  (child-count u16 forced to 1, the qword at `+0x08` the immediate 1,
  flags `(node flags & 0xFFFFFE7FFFFFFFFF) | 6`), then fwrite's
  `0x5338` bytes from `node+8` and calls `0x14006cc20` on child 0
  only, with `r8d` equal to that node's street byte and `r9d` equal
  to 0 (`0x14006d947`). `rdi` there is `node+8` (`0x14006cee3`).
  The tell before the first `0x5338` is stored at `node+8+0x5330`
  (`0x14006d91a`). The tell after it is stored at `node+8+0x5328`
  (`0x14006d935`). After child 0, that `+0x5330` is saved, the new
  tell replaces it (`0x14006d95e`), and `jmp 0x14006d59a` seeks to
  the saved start, fwrite's the same `0x5338` again (`0x14006d5af`),
  and seeks to the end (`0x14006d192`, whence 2). One blob is on
  disk. Final `+0x5328` is the first byte after the blob. Final
  `+0x5330` is the first byte after the children. A fresh `node+8`
  is zeros apart from those two qwords. `r12d != 0` at the same entry calls
  `calloc(1, 0x60)`. A null pointer stores `r15` at `node+0x18` and
  returns. The non-null continuation `0x14006da52` sets bit 33 and
  joins that same `0x40` record (`jmp 0x14006d622`). `dump_tree`
  sets the limit before the name loop: no token and `full`
  (`0x14035c6a3`) store 5, `no_rivers` (`0x14035c7b2`) stores 4,
  `no_turns` (`0x14035c7bc`) stores 3 (`movl` at `0x1400f606e`,
  `0x1400f6357`, `0x1400f6333`, `0x1400f6318`). That dword is `r8d`
  of `0x14006cc20` (`r13d`). The writer's `r9d` is the saver's 7th,
  which this command sets to 1 (`movl $1, %r15d` at `0x1400f607a`,
  `movl %edi, 0x30(%rsp)` at `0x1400f05d2` and `0x1400f0608`).
  Nonzero `r9d` enters `0x14006ceb0`. A type-2 node whose street
  byte is greater than the limit `calloc`s `0x60` bytes, ORs bit
  33 into the node flags, and joins `0x14006cf8e`. `0x14006d9e8`
  sets `r10d` to 1 before that join, so `movw` at `0x14006cfe1`
  forces the child-count ushort to 1. The `0x40` record there is
  eight zero bytes, a zero qword, a 0-or-1 qword from the
  child-pointer test, the flags after that OR masked by
  `0xFFFFFFFE3EFF5FFF` and then by `0xFFFFFE7FFFFFFFFF`, and the
  raw 32 bytes at `node+0x20` with that forced count. A node that
  is not type 2 reaches the same join with `r10d` equal to the
  real child count, so that count is not forced to 1.
  The `ymm` loaded from `rsp+0x80` is overwritten before the
  `fwrite` (`0x14006d028`, `0x14006d031`). No `0x5338` follows.
  The type is 2, so `0x14006d7e8` calls `0x14006cc20` on child 0
  only, with the same limit. A node that is not type 2 still
  walks every child when its street is greater than the limit
  (`0x14006d060`). That join is `0x14006d049`. The
  street-above-limit block `0x14006cf40` is the `jg` at
  `0x14006cc7e`, and `al` is still the type byte loaded at
  `0x14006cc69`. The `r9d != 0` path reaches the same compare
  only when the type is not 2 (`jne` at `0x14006cedd`). `esi`
  is 1 only when that byte is 3 and the low half of
  `node+0x18` has bits `0x1200` (`cmpb $3` at `0x14006cf65`,
  `testl $0x1200, %r8d` at `0x14006cf69`, `movl $1, %esi` at
  `0x14006cf72`). Any other type, or a type-3 node missing
  those bits, zeroes `esi` (`0x14006cf88`). After the `0x40`
  fwrite, `testl %esi` / `jne 0x14006d410` (`0x14006d041`).
  The taken arm calls `0x140308a30` with `rcx` equal to the
  qword at `node+8`, `edx` `0x18`, `r8d` 1, and `r9` the same
  FILE register, then jumps to `0x14006d049`. The `0x18`
  bytes are not named. On that same condition the `0x40`
  record's qword at `rsp+0xc8` is 1 (`vmovq %rsi, %xmm4` at
  `0x14006cf77`, `vmovdqu` at `0x14006d028`); otherwise that
  qword is 0. The arm does not drop a child. A decision or a
  terminal above the limit therefore fwrite's that `0x40` and then
  every child. The two presence qwords are 0, so no strategy floats
  follow. That omit is installed. A type-2 node does not take this
  `jg`: with the command's `r12d == 1` and a non-null `node+8` it
  jumps to `0x14006d9e8`. A null `node+8` takes that same jump
  (`je` at `0x14006ceea`). The record is the forced-count record
  above, with no `0x5338`. `0x14006d7e8` calls `0x14006cc20` on
  child 0 only and does not loop. That omit is installed. A chance
  on or below the limit still takes the compressed payload when
  `r12d` is 1. The file bytes of that payload are the raw block under
  the `0x60` fwrite below. The uncompressed
  `r12d == 0` blob stays the zero `0x5338`. A null token reaches `0x1400f6368`
  with that limit still in `edi`. `cmpl` / `jg` at `0x1400f6375`
  prints `ERROR: can't use %s option on a %s tree\n`
  (`0x14035c858`) when the street byte is greater than the limit.
  The first `%s` is the option text at `rbp-0x64bf0`. The second
  is `qword[qword[0x1403700d0] + 8 * street]`. That table, at
  `0x140353c40`, is `preflop`, two empty strings, `flop`, `turn`,
  `river`. [assembly]
  The equal-street arm with `r12d != 0` is the
  `0x14006d622` record above, still without the `0x5338`, and it
  also calls child 0 only (`0x14006d7bb`) with `r8d` replaced by
  that node's street byte.
  `0x14002df30` returns 1 when byte `+0x1a` bit `0x20` is set and
  the type is at most 9, and otherwise when the type is at most 1
  (`setbe` at `0x14002df4a`, `ret` at `0x14002df50`). A normal node
  has that bit clear, so a decision enters `0x14006cc99` with
  `esi` set and a chance, a terminal, or a type-4 root enters it
  clear. With `esi` set, the `0x40` at `0x14006d345` holds the
  three presence qwords, the flags masked by `0xFFFFFE7E3EFF5FFF`
  and then ORed with bit 33, and the raw `node+0x20`. The live
  flags receive that OR and are restored from `r15` before the
  next write (`0x14006d3ed`). A null strategy pointer joins
  `0x14006cd80`. A live one calls `0x140169a80` (`0x14006d2d8`).
  One child returns without a store (`je` at `0x140169a9f`); the
  caller has already stored 0 in the pointer slot. More than one
  child asks `0x14013b4f0` for the node rows and calls `0x140163160`.
  The byte count is `2 * (n - 1) * width` (`leaq (%r15,%r15)` at
  `0x140169b3f`, `r15 = (n - 1) * width`). `0x1401f4750` does not
  allocate. An input `n` above `0xFF00FF00FF00FEFF`, or a sum of 0,
  returns `-0x48`. Otherwise the return is `n + (n >> 8)`, plus
  `(0x20000 - n) >> 11` when `n <= 0x1ffff` (`ret` at `0x1401f4796`).
  That is the public `ZSTD_compressBound` macro. The next instruction
  is a different function. `0x140308bc8` is called with that return
  (`0x140169b4e`) and the pointer is stored in the caller's record
  qword (`0x140169b53`). `0x140202420` receives the allocation, the
  bound, the `0x140163160` buffer, the raw count, and the dword at
  `0x140353b60` (`0x140169b75`). That dword is 11. Its `eax` is the
  `u32` length (`0x140169b7a`). A null allocation stores length 0.
  `0x140202420` returns the value left in `rax` by `0x1401ffb20`.
  That function's only `ret` is `0x1401ffd6b`. It is reached when
  `0x1401f3410` or `0x1401fcc50` returns a value in `-119..-1`
  (`cmpq $-0x78` / `ja` at `0x1401ffcab` and `0x1401ffd14`), and
  that `rax` is the return. The other arm does not return from
  this function: after storing the low 32 bits of the
  `0x1401fcc50` return at `context+0x2b0` and the incoming 7th
  argument at `context+0x2b8`, it jumps to `0x1401fe5e0`
  (`0x1401ffd4e`) with the same `rcx`, `rdx`, `r8`, `r9`, and
  stack arguments this function received. `0x1401fe5e0`'s only
  `ret` is `0x1401fe74d`, and it returns `rdi`. A zero dword at
  the context returns `-0x3c` (`0x1401fe7f0`). A fifth argument
  of 0 with any other dword writes a word `1` and a zero byte at
  the destination when the third argument is above 2, then
  returns that byte count, or `-0x46` when the third argument is
  at most 2 (`0x1401fe776`, `0x1401fe8c0`). On this save the
  fifth argument is the source length, `2 * (n - 1) * width`,
  which is not 0. That arm calls `0x1401fadb0` (`0x1401fe6f3`).
  A return in `-119..-1` is returned unchanged. `0x1401fea20`
  is the next function.
  `rcx` is the context. The 5th argument is the qword at
  `rsp+0x130` after `sub $0xc8` and eight pushes, the 6th is
  `rsp+0x138`, the 7th is `rsp+0x140`, and the 8th is the dword
  at `rsp+0x148`. `0x1401f3020` is called with the buffer at
  `rsp+0x70`, that 8th dword, the 5th argument, the 7th argument
  when the 6th is nonzero and 0 otherwise, and a zero stack
  argument (`0x1401ffb89`). `rdi` holds `context+0x1d8` across
  that call and is not a parameter. On an 8-aligned context,
  `rep stosq` then zeros `0x1b` qwords from `context+0x1d8`
  through `context+0x2b0`. The qword store of 0 at
  `context+0x2a8` is inside that span and does not survive.
  The qword store of 0 at `context+0x1d0` is before the span.
  After the zeroing, `context+0x1d4` receives the 16 bytes at
  `rsp+0x70`, `context+0x1e4` receives the qword at `rsp+0x80`,
  `context+0x1ec` receives the dword at `rsp+0x88`,
  `context+0x1f0` is 1, `context+0x1f8` is 0, and
  `context+0x1fc` is the 8th dword, or 3 when that dword was 0
  (`0x1401ffc02` through `0x1401ffc38`).
  `D` is that dword at `rsp+0x88` and `W` is the dword at
  `rsp+0x70`. When `D` is 3, 4, or 5, `context+0x270` is 2 when
  `W < 15` and 1 otherwise, and `context+0x230` and
  `context+0x25c` are both 2. Any other `D` stores 2 at
  `context+0x270`. If that `D` is at most 6, or `W` is at most
  16, the same two stores of 2 follow. If `D` is above 6 and
  `W` is above 16, `context+0x25c` is 1 and `context+0x230` is
  2 when `W < 27` and 1 otherwise (`0x1401ffd70`).
  `context+0x268` is `0x20000`. `context+0x2a8` is then 1 when
  the stored `context+0x1fc` dword is at least 10, and 2
  otherwise (`0x1401ffc90`). `0x1401fcc50` then receives
  `qword[context+0xc98]`, `context+0xca8`, `context+0x420`,
  `context+0x2c0`, `context+0xf0`, the 6th argument, the 7th
  argument, three zero dwords, and `qword[context+0xdd8]`
  (`0x1401ffd0b`). `0x1401ffdb0` is the next function. The
  caller fwrite's
  the `u32` and then that pointer (`0x14006d2fd`, `0x14006d31a`).
  A null pointer sets `0x140395160` to 1 only when the child count
  is above 1 (`0x14006d7c8`); both arms still fwrite the pair.
  `0x14006cd80` then runs when the street byte is at most the
  limit. A decision fwrite's a payload prefix: ten or fewer
  children write `payload[0..0x558)` followed by the dword at
  `payload+0x570`, `0x55c` bytes (`0x14006d9b9`); more than ten
  write `payload[0..0x574)` (`0x14006d09c`). Both then call
  `0x14006cc20` on every child with the same limit
  (`0x14006d120`). The copy is one fwrite. Ten or fewer children
  copy `0x55c` bytes: `payload[0..0x558)` and the dword at
  `payload+0x570` (`movq $0x55c` at `0x14006d9b9`, `movl $0x28` at
  `0x14006d9c2`, `movq $0x558` at `0x14006d9c7`). More than ten copy
  `0x574` bytes: `payload[0..0x530)` through `0x140308b38`, then
  `rep movsq` from `payload+0x530`, then the dword at `payload+0x570`
  (`0x14006d09c`). hiros has no `node+8` allocation of that size, so
  the prefix is not synthesized.
  A type-4 root on a limit above 4 takes `0x14006d430`. `esi` is
  clear, so the `0x40` is that same presence record, including
  the bit-33 OR (`0x14006d44d`). The record flag is
  `(original & 0xFFFFFE7E3EFF5FFF) | bit 33` (`0x14006d4d4`,
  stored at `0x14006d4e8`). Live flags 0 store `0x200000000`.
  `0x14002df30` returns 0 and
  `0x14006d808` fwrite's `payload_byte_count` bytes from `node+0`,
  which is `0x2970` for type 4. The payload arm then fwrite's
  `0x3c` bytes from `node+8` (`0x14006d83d`) and walks every
  child. A limit of 4 or 3 ORs bit 4 (`0x14006d1d6`), then with
  `r12d != 0` stores `(flags & 0xFFFFFFFE3EFF5FFF) | bit 33`
  (`0x14006d1f1`). `vmovdqu (%r14)` at `0x14006d213` copies that
  qword into `rsp+0xd8` (`0x14006d22c`). The presence stores
  overwrite the first 24 bytes of that head. `andq` at
  `0x14006d276` with `0xFFFFFE7FFFFFFFFF` keeps bit 4 and bit 33.
  Live flags 0 therefore store `0x200000010`. The `0x3c` bytes
  are the fresh bump. The build stores 0 at offset 4, and the
  walk's increment of that counter was not reduced.
  A chance node whose street is below the limit and whose `r12d`
  is nonzero does not fwrite `0x5338`. Flag bit 2 on that node
  joins the equal-street arm instead (`0x14006d5c8`). Otherwise
  it `calloc`s `0x60` bytes, sets bit 33, and joins
  `0x14006cc99`. `r12d == 0` with bit 2 clear jumps to
  `0x14006cc90` (`0x14006d5cd`). That record keeps the node's child
  count, sets the pay qword from the non-null `node+8`, and ANDs
  the flags with `0xFFFFFE7FFFFFFFFF` (`0x14006cd0d`). It does not
  OR bit 33 and it does not OR 6. `0x14006d517` then fwrite's one
  `0x5338` from `node+8`. `+0x5330` is the tell before that fwrite
  and `+0x5328` is the tell after it (`0x14006d536`, `0x14006d55a`).
  Children return to `0x14006d578` when `r12d == 0` (`0x14006d153`),
  which seeks back and fwrite's that blob again. A street above the
  limit with `r12d == 0` falls into `0x14006cf08`: child count 1,
  pay qword 0, flags AND `0xFFFFFE7FFFFFFFFF` with no bit 33, and
  no `0x5338`. `0x14005d540` returns 1 when flag bit 33 is set on
  the node (`testb $0x2, 0x1c` at `0x14005d728`) or on a descendant
  the walk reaches. A type-4 node with that bit clear walks
  (`je 0x14005d56b`). No such bit returns 0 (`xorl %eax` at
  `0x14005d87c`). `r12d == 0` and that 0 take `0x14006d850`, which
  does not OR bit 33. Limit above 4 therefore stores the masked
  live flags. Limit 4 or 3 still ORs bit 4 first (`0x14006d1d6`)
  and the record keeps it. hiros nodes do not carry bit 33, so a
  `no_compress` root is 0 on `full` and bit 4 on `no_rivers` or
  `no_turns`. A null `calloc` sets `0x140395160` to 1, restores
  `r15`, and returns (`0x14006d885`). `0x1401235d0` runs only when
  the qword at `0x140395168` has bit `0x20` set and the street
  byte is above 2 (`0x14006cdcf`). Otherwise `r9` is 0
  (`0x14006da3b`). `0x1401235d0` returns 0 when its first argument
  lacks bit `0x20`, or when its second argument is above 4 and
  bit `0x28` of the first is clear (`jae` at `0x1401235df`). The
  other arm calls `0x140122fb0` and `0x140122ea0` and was not
  reduced past those calls. `0x140162680` then receives the
  `0x60` buffer, the record pointer, the node, and that return
  (`0x14006ce0c`). Its prologue copies `payload+0x5328` as 16
  bytes, `payload+0x52e4` as 32 bytes, and `payload+0x5304` as 32
  bytes into the front of the `0x60` (`0x140162729`,
  `0x140162737`, `0x140162746`). The running minimum is seeded
  with `+inf` (`0x140360a78`) and the running maximum with `-inf`
  (`0x140360a7c`). `r9` starts at `payload+4` and the end pointer
  is `payload+0x14a4` (`0x14016271d`, `0x140162869`). Each pass adds
  `0x160` and folds every float of that span. Fifteen passes cover
  the first 1320 floats. The four at `payload+0x14a4` and the two at
  `payload+0x14b4` and `payload+0x14b8` join that pair
  (`0x140162882`). The second row starts at `payload+0x14bc` and
  stops at `payload+0x295c` (`0x140162890`, `0x140162a29`), then the
  four at `payload+0x295c` and the two at `payload+0x296c` and
  `payload+0x2970` (`0x140162a43`). Those are the two rows of 1326
  floats, with no gap and no second visit. `vmovlps` stores the f32
  minimum at buffer `+0x50` and the f32 maximum at `+0x54`
  (`0x140162ab8`). The scale is the f32 `1.0` at `0x140360a80`
  divided by `max - min` (`0x140162abd`). No zero-range test sits
  in front of that divide.
  `rdi == 0`, this command on a fresh image, quantizes those rows.
  The multiplier is the f32 `64800.0` at `0x140360a70` and the bias
  is the f32 `0.5` at `0x140360a60`. Each float `x` becomes the low
  16 bits of `trunc(0.5 + (x - min) * 64800 / (max - min))` toward
  0. The vector body clears the odd words before `vpackusdw`, so a
  value that does not fit in 16 bits wraps. The loop steps `0x50`
  until `0xa50` and the tail is the two floats at `+0x14a0`, the
  two at `+0x14a8`, and the singles at `+0x14b0` and `+0x14b4`
  (`0x140162e10`, `0x140162f87`). Each row is `0xa5c` bytes. Both
  rows are `0x14b8` bytes at `rsp+0x30`. The double `1e-5` at
  `0x140360a88` is only the `rdi != 0` arm. That arm reads the
  ushorts at `node+0x2e`, `+0x30`, `+0x32`, and `+0x38` and was not
  finished.
  `0x1401f4750(0x14b8)` returns the bound above and `0x140308bc8`
  allocates it (`0x14016303c`). A null pointer stores 0 at buffer
  `+0x58`, stores a null through the record pointer, and returns
  (`0x14016310d`). Otherwise `0x140202420` is called with the
  allocation, the bound, `rsp+0x30`, length `0x14b8`, and the same
  dword 11 (`0x140163073`). `0x1401eff30` returns 1 when its argument
  is in `-119..-1` (`cmpq $-0x78; seta` at `0x1401eff32`). That 1
  calls `0x140161600` with the string `Compression failed`
  (`0x14036098d`) and the code (`0x1401630fe`). The format at
  `0x140360930` is `%s: %s\n`. `0x140161600` then calls `exit` with
  argument 1 (`0x140161639`) and has no `ret`. Success stores the low
  16 bits of the count at `+0x58`, allocates that many bytes, copies
  them, and frees the first buffer (`0x140163087`). A failed second
  allocation forces the `u16` to 0. Bytes `+0x5a` through `+0x5f`
  are not stored. `0x1401f0810` (`pushq %r14` at the entry,
  next function `0x1401f0a20`) writes a zstd frame header.
  A destination shorter than 18 bytes returns `-0x46` (`cmpq $0x11`
  / `jbe` at `0x1401f08dc`). The dword at the third argument
  equal to 0 stores magic `0xFD2FB528` and puts the descriptor at
  offset 4 (`0x1401f0960`). A nonzero dword stores no magic and
  puts the descriptor at offset 0. The descriptor is
  `dict_code + 4 * (signed dword[params+0x24] > 0) + single + (fcs_code << 6)`.
  `dict_code` is 0, 1, 2, or 3 from the fifth argument's magnitude
  (0, `1..0xff`, `0x100..0xffff`, above). Those write 0, 1, 2, or 4
  bytes of that argument. A nonzero dword at `params+0x28` forces
  `dict_code` to 0. `single` is `0x20` when `params+0x20` is nonzero
  and `(1 << dword[params+4]) >=` the fourth argument (`0x1401f0980`).
  That bit skips the window byte. Otherwise the window byte is
  `(dword[params+4] << 3) - 0x50` (`0x1401f08f9`). `fcs_code` is 0,
  1, 2, or 3 from the fourth argument (at most `0xff`, through
  `0x100ff`, through `0xfffffffe`, above). Code 1 stores that
  argument minus `0x100` as a word. Code 2 stores four bytes. Code 3
  stores eight. Code 0 stores one byte only when `single` is set.
  The order is descriptor, window, dictionary, content size. One
  caller is `0x1401fe87e`, taken only after a block returns and the
  frame dword is 1. The block in front of this header is the raw
  block named below, not a second writer in this function.
  `0x1401fadb0` writes the 3-byte header in front of each
  chunk and returns at `0x1401fb0d8`. Its first argument is the
  context, the second is the output pointer, the third is the
  output room, the fourth is the source, the fifth is the input
  length, and bit 0 of the sixth is the end flag. A fifth
  argument of 0 returns 0 whether or not the dword at context
  `+0x114` is 0 (`0x1401fae13`, `0x1401fae2b`). A nonzero dword
  there with a nonzero fifth argument calls `0x1402ae080`
  (`0x1401fb72b`) and then continues at `0x1401fae2d`. That
  callee was not entered. A nonzero dword at context `+0x3a8`
  on the `context+0x17c == 1` arm returns `-0x6a`
  (`0x1401fb793`), which is inside `-119..-1`.
  Each chunk's header is three bytes. Bit 0 is 1 only when the
  chunk length equals the input still left and bit 0 of the sixth
  argument is set (`andl` at `0x1401fafad`). A return of 0 stores
  `length * 8 + that bit` (`0x1401faedc`), which leaves bits 1 and
  2 clear. A return of 1 stores `length * 8 + 2 + that bit`
  (`0x1401fb193`). Any other positive return stores
  `returned * 8 + 4 + that bit` (`0x1401fb184`). Those are block
  types 0, 1, and 2 in bits 1 and 2, and the size in bits 3..23.
  A return of 0 from `0x1401f98d0`,
  and the raw arms at `0x1401fb160` and `0x1401fb26e`, store
  `end + length * 8` and `memcpy` that many source bytes to
  output+3. A positive return stores `end + 4 + returned * 8`,
  or `end + 2 + length * 8` when the return is 1, and this
  function does not copy. The arm at `0x1401fb772` stores
  `end + 2 + length * 8` and the first source byte at output+3.
  A return in `-119 .. -1` is returned unchanged. Fewer than
  `length + 3` output bytes returns `-0x46`. The success return
  is the number of output bytes written. When the end flag is
  set and that count is positive, context+0 is set to 3.
  `0x1401f98d0` returns 0 on this save. The qword at
  `context+0x1c0` is 0, so the indirect sequence producer is not
  called, and a strategy buffer is longer than 6. A 0 return takes
  the raw arm: the 3-byte header is `1 | (sourceLength << 3)`
  (type 0, last block) and the next `sourceLength` bytes are a
  copy of the `0x140163160` buffer. The literals headers and the
  sequence bytes named below are that function's other return.
  They are not this save's file. `0x1401f3410` returns 0 when its
  allocation is non-null, so the type-2 block is not the file
  either. The frame in front of the raw block is 7 bytes: magic
  `28 B5 2F FD`, descriptor `0x60`, then the u16
  `sourceLength - 0x100`. The fwrite u32 at `0x14006d2fd` is
  `sourceLength + 10` while `context+0x318` stays 0. A river node
  of width 1081 and two actions has source length 2162, content
  word `0x772`, raw header `91 43 00`, and u32 `2172`.
  `0x140163160` at precision 11 writes that buffer. Mode `s` at
  `-0xe14` is 1 when `n == 2`, 2 when `n` is 3 or 4, 3 when `n`
  is 5 through 8, and 4 when `n` is above 8. `-0xe30` is `s` for
  every `n` from 2 through 15 (`cmovlel` at `0x1401632ef`). The
  pack writes `s` rows. Rows at or past `s` stay the calloc zero,
  and the compressor still sees `2 * (n - 1) * width` bytes.
  `n <= 4` enters `0x140168e6e` (`cmpl $2, -0xe30` / `jle` at
  `0x140167015`) with `r12d = 0` and shift `s - 1`. `n > 4` falls
  through at `0x140167025`, stores rows 0 and 1 (`vmovdqu` at
  `0x140167210` and `0x1401672ae`) with shifts `s - 1` and
  `s - 2`, then sets `r12d = 2` and joins `0x140167618`. Row `r`
  stores action `r` when the argmax is greater than `r`, and
  action `r + 1` otherwise. The argmax starts at 0, from action 0
  copied into the running maximum and the index dwords zeroed,
  and moves only when a later action is strictly greater
  (`vcmpltps`). `esi` at the pack is the idiv remainder of
  `0xfd20` by step 16, which is 0. The low 15 bits are `0x7ff0`
  (`-0xd6c`) when the selected quantum is greater than that
  `esi`, the quantum itself when it is not greater and not
  negative, and 0 when the quantum is negative. A positive quantum
  is therefore `0x7ff0`. Bit 15 is bit `(s - 1 - r)` of the
  argmax. The `s <= 2` vector store is the `vmovdqu` at
  `0x1401677aa`. The scalar `movw` at `0x14016782e` is the same
  rule, and the `n > 4` scalar joins (`0x140167ca7`,
  `0x140167c9f`, `0x1401684a8`, `0x1401684a0`) load the same
  action. For two actions the shift is 0, so bit 15 is the
  argmax. A hand whose rebuilt rows are 0.25 and 0.75 has argmax
  1. Its action-0 floor quantum is 16192
  (`floor(min(f, 0.5) * 64800 / 16) * 16`). The step-add does not
  fire: the equal-remainder count on the argmax lane is 1, so the
  candidate is 32 and the leftover budget is 16. The word is
  `0xFFF0`. Argmax 0 with a positive other quantum is `0x7FF0`.
  A quantum that floors to 0 stays magnitude 0 unless that
  step-add promotes it. The dump writer stores this block for a
  decision that has a strategy. The file loader of these words was
  not parent-read from a load call. The in-memory expand that
  zero-extends a full u16 and multiplies by `1/64800` is a
  different store. The hiros round-trip reads bit 15 of row `r`
  as argmax bit `(s - 1 - r)`, treats `(word & 0x7fff) / 64800`
  as the selected action's mass, and puts `max(0, 1 - sum)` on
  the argmax when that action is a front row. `0xFFF0` is
  `32752/64800` on action 0. It does not restore 0.25.
  `0x1401faeaa` calls `0x1401f98d0`
  with `rdx = output + 3`, `r8 = room - 3`, `r9` the source
  pointer, the fifth slot the length, and the sixth slot 1.
  A return in `-119 .. -1` leaves at `0x1401f9965`. The first
  call in that function is `0x1401f2690` (`pushq %r12`, next
  function `0x1401f2c10`) with the context, the source, and the
  length. A length of at most 6 returns 1 after `0x14025ff80`
  when the dword at `context+0x10c` is at most 6, and after
  `0x140260020` otherwise. Those two callees were not entered.
  A return of 1 stores nothing in the window. A nonzero dword
  at `context+0x3a8` makes this function return `-0x6a`.
  Otherwise it returns 0, and when the dword at
  `[context+0xc98]+0x15e4` equals 2 it stores 1 there first
  (`0x1401f999e`). A length above 6 stores 0 at `context+0x418`,
  copies `context+0x3e0` to `context+0x3e8`, copies
  `context+0xc98` to `context+0xd90`, copies `context+0x3d0`
  to `context+0x3d8`, and copies the dword at `context+0x138`
  to `context+0xd98`. It then copies the qword at
  `[context+0xc98]+0x15f0` and the dword at `+0x15f8` onto the
  object at `context+0xca0`. The indirect call through
  `[context+0x1c0]` was not entered. A 0 return from it, or a
  count above the qword at `context+0x1498`, becomes `-0x6a`
  when the dword at `context+0x1b4` is 0. That value is the
  public `sequenceProducer_failed` code. Each 16-byte record
  at `context+0x1490` contributes the dwords at `+4` and `+8`.
  A sum above the source length returns `-0x6b` (`0x1401f2931`),
  the public `externalSequences_invalid` code. One success arm
  copies that many bytes from the end of the source onto
  `[context+0x3e8]` (`0x140308b38` at `0x1401f2995`) and returns
  0. `0x1401f2b9f` calls `0x1401f1f50`, which was not entered,
  and that arm returns 0 as well. A return other than 1 with a
  nonzero dword at `context+0x3a8` calls `0x1401f10e0`, which
  was not entered. An error from it in `-119..-1` returns
  `-0x46` from this function. Any other return swaps the qwords
  at `context+0xc98` and `context+0xca0` and returns 0.
  The other fall-through
  reads the byte span `[context+0x3d8] - [context+0x3d0]`.
  When that span is at most `0x3f8`, one byte is stored at
  `output + 3 + returned`, and that byte is the low 8 bits of
  `span >> 3` (`0x1401f9b0d`). `returned` is the result of
  `0x1402071b0` (`pushq %r15`, epilogue `ret` at `0x1402072d4`,
  next function `0x140207740`). The third argument is the
  literal source and the fourth is the literal count. A room
  shorter than the header plus that count returns `-0x46`.
  A nonzero tenth argument stores a raw literals header, and so
  does the arm that rejects the compressed size. A count of at
  most 31 stores the byte `count << 3` and copies the source to
  output+1 (`0x140207518`). A count through 4095 stores the
  word `(count << 4) + 4` and copies to output+2
  (`0x1402072a6`). A larger count stores the dword
  `(count << 4) + 0xc` and copies to output+3, so the fourth
  stored byte is the first source byte (`0x1402074eb`). Those
  are raw literals, size formats 0, 1, and 3. When the tenth
  argument is 0, `ecx` is 3 if `9 - ninth` is signed-greater
  than 3 and otherwise stays `9 - ninth`. A count
  unsigned-below `8 << cl`, with the workspace dword `+0x808`
  not equal to 2, takes that same raw header and does not call
  the encoder. Otherwise the encoder is `0x1402b6ab0` or
  `0x1402b6b20`. Both were entered. Each is
  `subq $0x68` and a tail into `0x1402b61a0`. The first
  passes 0 and the second passes 1. `0x1402b61a0`
  (`pushq %r15`, `ret` at `0x1402b67e8`) returns `-0x42` when its ninth argument is below
  `(-eighth) & 7`, and when subtracting that pad leaves
  at most `0x1f07` (`0x1402b61f2`, `0x1402b6202`). A source length above `0x20000` returns
  `-0x48` (`srcSize_wrong`). A sixth argument above 12
  returns `-0x2c` (`tableLog_tooLarge`). A fifth argument
  above 255 returns `-0x2e` (`maxSymbolValue_tooLarge`).
  The workspace bound is `-0x42` (`workSpace_tooSmall`).
  A zero fifth argument is replaced with 255, and a zero
  sixth argument is replaced with 11. This caller passes
  255 and 11, so the table-log and max-symbol bounds are
  not the path it takes. The source-length bound still is. A zero source length or a zero room returns 0.
  When `0x1402b00c0` returns the source length, one byte
  is stored from the source and the return is 1
  (`0x1402b68b8`). An error from that callee in
  `-119 .. -1` is returned unchanged. `0x1402b00c0` (`pushq %rdi`, `ret` at `0x1402b0140`,
  `0x1402b0150`, `0x1402b0318`, `0x1402b032a`, and
  `0x1402b0375`) counts a source of at most `0x5db`
  bytes. It returns `-1` when its fifth argument is not
  4-byte aligned, and `-0x42` when its sixth argument is
  at most `0xfff`. This caller passes `0x1000` and a
  max-symbol slot of 255, so the short count runs only
  for a source at most `0x5db`. It zeros 256 counts,
  adds one per source byte, stores the highest used
  symbol, and returns the largest count. An empty source
  stores 0 and returns 0. A longer source tail-calls
  `0x1402af980`, named below. `0x1402b3cc0` and
  `0x1402b0ae0` are named below. The qwords those stores
  index are built by `0x1402b4b80`, named below. Those
  bytes are not installed. A return of 1 stores an
  RLE header. Above 7 literals it does not compare the source.
  At most 7, it compares source bytes 1 through 5 with byte 0,
  and byte 6 when the count is 7. A mismatch stores the
  compressed header instead. The RLE byte for a count of at
  most 31 is `(count << 3) + 1`, then source byte 0, and the
  return is 2 (`0x140207654`). Through 4095 the word is
  `(count << 4) + 5` and the source byte is at output+2
  (`0x1402076de`). Above that the dword is `(count << 4) + 0xd`
  and the source byte is at output+3 (`0x140207711`). The
  compressed header uses type 2 when the dword the encoder
  writes back is 0, and type 3 otherwise. Type 2 also stores 1
  at the destination workspace `+0x808`. The header is 3 bytes
  when the count is at most `0x3ff`, 4 when it is at most
  `0x3fff`, and 5 above that. Three bytes are
  `type + stream + (count << 4) + (compressed << 14)`
  (`0x14020767a`). `stream` is 0 or 4. Four bytes are
  `type + 8 + (count << 4) + (compressed << 18)`
  (`0x1402076fa`). Five bytes are
  `type + 0xc + (count << 4) + (compressed << 22)` plus the
  byte `compressed >> 10` at output+4 (`0x140207596`). The
  return is the header size plus the compressed count. The
  gain test stores the compressed header only when
  `compressed - 1` is outside `-120 .. -1` and
  `compressed < count - 2 - (count >> shift)`, where `shift`
  is `max(7, ninth argument) - 1` (`0x14020746e`).
  `0x1402b3cc0` (`pushq %r15`, eight pushes, `subq $0x48`,
  `ret` at `0x1402b3d4d`) is that encoder's writer. The
  next leaf is `0x1402b3f10` (`movq (%rcx), %rax`). The
  calls are `0x1402b67b7` and `0x1402b68a7`. `rcx` is the
  output, `r8` is `output + room`, `r9` is the source, the
  fifth argument is the source length, and the sixth is
  the dword `0x1402b6ab0` stores as 0 and `0x1402b6b20`
  stores as 1. That dword is the seventh argument of
  `0x1402b61a0`. The eighth argument is that encoder's
  twelfth. The first call's `rdx` is the output plus the
  return saved from `0x1402b3f20`. The second call's
  `rdx` equals `rcx`. A zero sixth argument calls
  `0x1402b0ae0`, or `0x1402b2380` when bit 0 of the eighth
  argument is set. The callee's `rcx` is the second
  argument, its `rdx` is the third minus the second, its
  `r8` is the fourth, its `r9` is the fifth, and its stack
  fifth is the seventh argument. A return in
  `-119 .. -1` is returned (`ja` at `0x1402b3d22`). Zero
  returns 0. Any other return adds that count to the
  second argument, drops the fifth by 1, and returns
  `cursor - first` when that difference is unsigned-below
  the reduced fifth (`0x1402b3d36`). Otherwise it returns
  0. A nonzero sixth argument returns 0 when
  `third - second` is at most `0x10` or the fifth argument
  is at most `0xb`. Otherwise it makes four calls. The
  same bit selects `0x1402b2380`. The first three pass
  `r9 = (fifth + 3) >> 2`. The first `rcx` is
  `second + 6` and its `rdx` is `(third - second) - 6`.
  A return outside `1 ..= 0xffff` returns 0. The low 16
  bits are stored at the second argument, at `+2`, and at
  `+4` (`0x1402b3daf`, `0x1402b3e06`, `0x1402b3e5d`). The
  fourth call's `r8` is the fourth argument plus three of
  those quarters, and its `r9` is the fifth minus those
  three. It stores no fourth word. Success jumps to
  `0x1402b3d1e` with `rax = cursor - second`.
  `0x1402b0ae0` (`pushq %r15`, eight pushes, `subq $0x68`,
  `ret` at `0x1402b0b0b`, next function `0x1402b2380`)
  is the clear-bit callee. A second argument of at most 8
  returns 0 (`0x1402b0af7`, `0x1402b0b4a`). The fifth
  argument is the table. Its first qword's low byte is
  the width used below. Qwords at `table + 8` are indexed
  by the source byte in the fourth argument. Symbols are
  read from index `count - 1` downward. An entry's low
  byte is the shift. `xorb` clears that byte, `shrq %cl`
  makes room, and `orq` inserts the rest. The bit
  position adds the whole entry. A qword is stored at the
  cursor and the cursor grows by that position's low byte
  shifted right 3, and is kept at or below
  `output + capacity - 8`. When the capacity is below
  `((count * width) >> 3) + 8`, or the width is above 11,
  that loop is the one at `0x1402b0b78`. A large enough
  capacity and a width of at most 11 enter `0x1402b0e4d`.
  Widths 7 through 11 jump through the dword table at
  `0x14036a2c0` (file `0x3688c0`). The index is
  `width - 7`. The targets are `0x1402b17ed`,
  `0x1402b143f`, `0x1402b1119`, `0x1402b0e6c`, and
  `0x1402b1bf1`. A width below 7 on that edge enters
  `0x1402b1ea9`. Each of those arms joins `0x1402b0def`.
  The close shifts the container right by 1, adds
  `0x8000000000000001` to the bit position, and then sets
  bit 63. It stores one more qword. A final cursor that
  is not strictly below `output + capacity - 8` returns
  0. Otherwise the return is `cursor - output`, plus 1
  when the bit position's low 3 bits are not 0
  (`0x1402b0e2e`). The unrolled groups were not reduced
  one by one. `0x1402b2380` (`pushq %r15`, eight pushes,
  `subq $0x58`, `ret` at `0x1402b23b0`, next function
  `0x1402b3cc0`) is the set-bit callee. A capacity of at
  most 8 returns 0. It reads the same table and the same
  source order. `shrxq` replaces `shrq %cl`. The close at
  `0x1402b26aa` is the same return. Widths 7 through 11
  use the dword table at `0x14036a2d4` (file `0x3688d4`),
  index `width - 7`, targets `0x1402b30eb`,
  `0x1402b2d36`, `0x1402b29f6`, `0x1402b2733`, and
  `0x1402b34ed`. Each of those ends with a jump to
  `0x1402b26aa`. A width below 7 on that edge enters
  `0x1402b37bc` and joins the same close at
  `0x1402b3c52`. `0x1402b4b80` (`pushq %r15`, eight
  pushes, `subq $0xc8`, `ret` at `0x1402b55c1`) builds
  that table. The next function is `0x1402b57c0`. A
  sixth argument below `((-fifth) & 3)`, or at most
  `0x12ff` after that pad is subtracted, returns
  `-0x42` (`workSpace_tooSmall`) through `0x1402b55ab`.
  A zero fourth argument is replaced with 11. A third
  argument above `0xff` returns `-0x2e`
  (`maxSymbolValue_tooLarge`) through the same
  epilogue. That epilogue moves `rcx` to `rax`. At
  `0x1402b5321`, `r10d` above 12 returns `-1` the same
  way. On the path from `0x1402b531e`, `r10d` is the
  table log. On the path from `0x1402b4fe3`, it is byte
  7 of the node indexed by `r12d`. The success path
  stores one qword at the first argument and returns
  that `r10d` (`0x1402b5578`). The qword's low byte is
  the width. Byte 1 is the max symbol. The other six
  bytes are 0. The loop at `0x1402b5500` reads nodes 0
  through the max symbol. Byte 6 selects the slot and
  byte 7 is stored at `argument + 8 + byte6*8`. When
  that low byte is not 0, `0x1402b5540` replaces the
  qword with `(word << (64 - low_byte)) | qword`. The
  word is loaded from `rsp + 0x80 + low_byte*2` and
  then incremented. Those words are 0 before the
  descending fill. For a width `w` of at most 12, word
  `k` from `w - 1` down to 1 is
  `(word[k + 1] + count[k + 1]) >> 1`, with word `w`
  left at 0. `count[n]` is a word at `rsp + 0x60 + n*2`:
  how many nodes from 0 through `r8d` have byte 7 equal
  to `n`. `r8d` is the highest index in `0 ..= max symbol`
  whose count dword is nonzero (`0x1402b4de0`), or the
  max symbol when that node's count is nonzero
  (`0x1402b575a`). `0x1402b0840` (`pushq %r15`, eight
  pushes, `subq $0x28`, `ret` at `0x1402b0ac9`) sorts
  those 8-byte records. The next function is
  `0x1402b0ae0`. `rcx` is the first record, `edx` the
  first index, and `r8d` the last index. A span
  `r8d - edx` of at most 7 inserts at `0x1402b0980`.
  A wider span partitions on the record at the last
  index. A record whose first dword is unsigned-above
  that pivot's first dword moves toward the first
  index. The pivot is then stored just after those
  records, and the smaller side is sorted by a call
  back to `0x1402b0840`. The caller does not read the
  return. When every first dword in a span wider than
  7 compares equal, the record at the last index moves
  to the first index and the same step repeats on what
  remains. The insertion path leaves equal dwords in
  their previous order. The caller at `0x1402b4d98`
  uses `edx = 0` and `r8d = (high - low) - 1` when the
  two u16 at `rdi` differ by more than 1. `rdi` walks
  `workspace + 0x1294` through `workspace + 0x12fc`
  by 4, and `rcx` is `workspace + 8 + low * 8`. A
  count of at most `0xa4` increments the word at
  `workspace + 0x1000 + count * 4` (`0x1402b5614`).
  A larger count increments the word at
  `workspace + 0x1000 + (0xbd - (bsr(count) xor 0x1f)) * 4`
  (`0x1402b4cdd`). `bsr` there is of a count above
  `0xa4`. The loop at `0x1402b4d00` then walks those
  dwords from `workspace + 0x12f8` down through
  `workspace + 0x1000`. The sum starts as the low u16
  at `workspace + 0x12fc`. Each step adds the low u16
  and stores that sum in both u16 of the same dword.
  Slot 191 is left unchanged. Placement writes a
  record at `workspace + 8 + cursor * 8`, where the
  cursor is the high u16 of slot `rank + 1`, and then
  increments that high u16 (`0x1402b4d4e`). The
  record's first dword is the count (`0x1402b4d5f`)
  and byte 6 is the symbol (`0x1402b4d65`). The qword
  fill before that loop leaves bytes 4, 5, and 7 at
  0, and the sort moves a whole record. This sort
  does not write byte 7. A node `i` is the 8 bytes at
  `workspace + 8 + i * 8`. Let `H` be that highest
  nonzero index. For `H >= 1`, the dword at
  `workspace + 0x808` is
  `node[H].count + node[H - 1].count`, and both of
  those nodes store u16 `0x100` at `+4`
  (`0x1402b4e17`, `0x1402b4e22`, `0x1402b4e31`).
  `H <= 1` is the `jle` at `0x1402b4e40`: `ecx` is
  `r8d + 0xff`, and that sum is at most `0x100`.
  `r8d` is `H`. The `0x808` sum and the two u16
  `0x100` stores are already done. This edge stores
  `0x80000000` at `workspace` (`0x1402b5762`) and 0
  at byte 7 of `rbx + (H + 0xff) * 8`
  (`0x1402b5768`), which is node `H + 255`. It does
  not write the `0x40000000` counts and it does not
  run the parent merge. `r8d < 0` jumps to
  `0x1402b4fd7` and skips the leaf walk. Otherwise
  it jumps to `0x1402b4f9e`, the same leaf walk as
  `H >= 2`. For `H >= 2`, the count dword of
  nodes `0x101` through `H + 254` is set to
  `0x40000000`, and the dword at `workspace` is set
  to `0x80000000`. The
  merge then starts with leaf cursor `H - 2`, parent
  cursor `0x100`, and the next parent index `0x101`.
  It stops when that index reaches `H + 0x100`, so
  the last parent is node `H + 255`. Each step sums
  two counts into that next parent and stores the
  parent index at `+4` of both children. The two
  candidates on the leaf side are `node[L]` and
  `node[L - 1]`. The two on the parent side are
  `node[P]` and `node[P + 1]`. An unsigned compare
  picks the pair. `node[L] >= node[P]` and
  `node[L] >= node[P + 1]` takes the two parents and
  adds 2 to `P` (`0x1402b55f0` then `0x1402b55c8`).
  `node[L] >= node[P]` and `node[L] < node[P + 1]`
  takes `node[L]` with `node[P]`, subtracts 1 from
  `L`, and adds 1 to `P`. `node[L] < node[P]` and
  `node[L - 1] >= node[P]` does that same mix
  (`0x1402b4ef6` then `0x1402b55c8`). `node[L] < node[P]`
  and `node[L - 1] < node[P]` takes the two leaves
  and subtracts 2 from `L` (`0x1402b4f0f`). Byte 7
  of node `H + 255` is then 0 (`0x1402b4f4c`). The
  walk at `0x1402b4f80` stores
  `byte7(node[parent]) + 1` into nodes `H + 254` down
  through `0x100`, reading the u16 at that node's
  `+4`. The walk at `0x1402b4fc0` does the same for
  leaves `0` through `H`. `ebp` is the fourth
  argument, or 11 when that argument is 0. When
  `ebp >= byte7(node[H])`, `0x1402b4fe3` jumps to
  `0x1402b5321`. A value above 12 there returns `-1`.
  Otherwise the count loop at `0x1402b5380` reads
  these byte 7 values. When `ebp` is below
  `byte7(node[H])`, the walk at `0x1402b5040` stores
  `ebp` over leaves from `H` downward while that
  leaf's old byte 7 is above `ebp`. It stops before
  a leaf whose old byte 7 is at most `ebp`.
  `0x28(%rsp)` is that stopping index. `0x38(%rsp)`
  is `byte7(node[H]) - ebp`, and the low byte of
  that difference is the `sarl` count at
  `0x1402b5072`. When `ebp` equals the stopping
  leaf's byte 7, `0x1402b50a0` starts one index
  lower and stores at `0x28(%rsp)` the first index
  whose byte 7 is not `ebp`. `rsp+0x80` through
  `rsp+0xac`, and the qword at `rsp+0xb0`, are then
  `0xf0f0f0f0`. Slot `k` is the dword at
  `rsp+0x80 + 4*k`, for `k` in `0 .. 13`. The scan
  at `0x1402b5100` walks the stopping index down
  through 0. `r10d` starts as `ebp`. While
  `byte7(node[index])` is unsigned-below `r10d`,
  the index is stored at slot `ebp - byte7` and
  `r10d` becomes that byte. An equal or larger
  byte is skipped. A shifted `eax` of 0 sets
  `r10d` to `ebp` and joins `0x1402b5321`. A
  negative `eax` of `-k` starts at slot 1
  (`rsp+0x84`). While that slot is not
  `0xf0f0f0f0`, each step adds 1 to `eax` and
  subtracts 1 from `byte7(node[slot + 1])`
  (`0x1402b5312`), then advances to that node.
  The loop stops when `eax` becomes 0, so `-k`
  decreases `k` consecutive nodes starting at
  `node[slot1 + 1]`. A sentinel slot 1 loads
  `byte7(node[base])` with `base` from
  `0x28(%rsp)`. Equal to `ebp` walks down from
  `base - 1` while byte 7 stays `ebp`
  (`0x1402b56c0`) and subtracts 1 from
  `byte7(node[last + 1])`. Unequal subtracts 1
  from `byte7(node[base + 1])` (`0x1402b57a6`).
  A positive `eax` uses `rank = bsr(eax) + 1`.
  `rank == 1` tests slots 1 through 12. The first
  value other than `0xf0f0f0f0` sets `edi` to
  that slot number and `r11d` to the node index
  in the slot, then joins `0x1402b5639`. Slot 1
  is `rsp+0x84` and each next slot is 4 bytes
  later, through slot 12 at `rsp+0xb0`. All
  twelve sentinel does `eax -= 0x1000`, reads
  slot 13 at `rsp+0xb4`, sets `edi` to 13 and
  `r9d` to 12, adds 1 to `byte7(node[slot13])`,
  and joins `0x1402b52bc`. `rank != 1` walks from
  that rank downward (`0x1402b5170`). The higher
  slot starts as slot `rank` and the lower slot
  as slot `rank - 1`. A sentinel higher slot only
  steps down. A sentinel lower slot, or
  `2 * node[lower].count` unsigned
  `>= node[higher].count`, joins `0x1402b5630`.
  Falling through to rank 1 uses the same slot
  chain. `edi` at most 12, and `edi` above 12,
  both add 1 to `byte7(node[higher])` at
  `0x1402b5648` and subtract `1 << (edi - 1)`
  from `eax`. The above-12 edge loads slot
  `edi - 1` before that add. A sentinel at slot
  `edi - 1` joins `0x1402b52bc`, which writes the
  higher node index at slot `edi - 1` and reloads
  slot `edi`. A higher node index of 0 stores
  `0xf0f0f0f0` at slot `edi` (`0x1402b52d5`).
  Otherwise `0x1402b5671` reads
  `byte7(node[index - 1])`. Unequal to
  `ebp - edi` stores `0xf0f0f0f0` at slot `edi`.
  Equal stores `index - 1` there. `eax > 0`
  repeats the `bsr` step. `0x1402b52bc` writes
  the node index at slot `r9` and reloads slot
  `edi`. Zero there stores the sentinel, and
  nonzero joins `0x1402b5671`. The edge at
  `0x1402b579a` is `ebp` at least the byte 7 of
  the leaf in `r15`, a different compare from
  `0x1402b4fe3`. It stores `H` at `0x28(%rsp)`,
  zeros `eax`, and joins the rank fill at
  `0x1402b5079`. A shifted `eax` of 0 still
  joins the count loop with `r10d = ebp`.
  The bytes after the three size words are not installed.
  `0x1402b5dd0` (`pushq %r15`, eight pushes,
  `subq $0xa8`, saves xmm6 through xmm8, `ret` at
  `0x1402b6138`, next function `0x1402b61a0`) chooses
  the log passed back into `0x1402b4b80`. Bit 1 of its
  eighth argument clear sets `r9d` to 1 and tail-jumps
  to `0x1402af420` (`ret` at `0x1402af477`, next
  function `0x1402af480`). The jump leaves the
  chooser's `ecx`, `edx`, and `r8d` in place and
  sets `r9d` to 1. `bsr` of zero is undefined and
  the leaf does not test it. A zero `ecx` becomes
  11. `cap` is `min(bsr(edx) + 1, bsr(r8d) + 2)`
  (`cmova`, unsigned). `high` is
  `(0x1f - r9d) - (bsr(edx - 1) xor 0x1f)`.
  Unsigned `cmova` replaces `eax` with `high` when
  `eax` is above `high`. Unsigned `cmovb` then
  replaces it with `cap` when it is below `cap`.
  Unsigned `cmova` caps the result at 12, and
  unsigned `cmovb` floors it at 5. The call at
  `0x1401fa24e` enters the chooser with `ecx = 11`.
  Otherwise
  it counts dwords at the seventh argument. The SIMD
  groups count dwords that are not 0. The scalar tail
  counts dwords that are unsigned `>= 1`. There are
  `maxSymbol + 1` dwords. `bsr(count) + 1` is the floor.
  A max symbol of `-1` stores floor 0 and skips `bsr`.
  A max symbol of at most 2 uses only the scalar tail.
  A requested log below the floor returns that
  requested log. Otherwise the saved log starts as the
  requested log, the best cost starts at `-2`, and the
  tried log starts at the floor. Each try calls
  `0x1402b4b80`. A return in `-119 .. -1` tries the
  next log, and a tried log above the requested log
  returns the saved log. A return unsigned-below the
  tried log returns the saved log when the floor is
  below that tried log. Otherwise it calls
  `0x1402b3f20`. The same `-119 .. -1` band retries.
  When the max symbol is negative the cost is that
  return alone. Otherwise the cost adds
  `(sum count[s] * low_byte(CTable + 8*(s + 1))) >> 3`.
  The scalar tail at `0x1402b6082` is that product.
  The four-wide loop is the same product. A cost
  unsigned-below the best replaces the best and the
  saved log and continues. A cost of the best, or one
  above it, continues without replacing. A larger cost
  returns the saved log. The return is the dword at
  `0x6c(%rsp)` (`0x1402b610b`). `0x1402b3f20`
  (`pushq %r15`, eight pushes, `subq $0x68`, `ret` at
  `0x1402b417d`) writes the bytes in front of that bit
  stream. The blocks through `0x1402b4340` jump back to
  its epilogue. `rcx` is the output, `rdx` the room,
  `r8` the CTable, and `r9` the max symbol. The fifth
  argument is the builder's return, the sixth is the
  workspace, and the seventh is that workspace's size.
  The caller above passes the builder's return, the
  workspace, and `0x1300`. A seventh argument below
  `((-sixth) & 3)`, or at most `0x2eb` after that pad,
  returns `-1`. A max symbol above `0xff` returns
  `-0x2e`. A zero room returns `-0x46`. The aligned
  workspace is the sixth argument plus that pad. Its
  byte `+0x1e0` is 0. For a builder return `w` in
  `1 .. 12`, byte `+0x1e0 + i` is `w + 1 - i` for `i` in
  `1 ..= w`. The eight bytes at `0x14036a2e8` (file
  `0x3688e8`) are `ff fe fd fc fb fa f9 f8`. Added to a
  broadcast of `w + 1`, they are the first eight of
  those countdown bytes when `w >= 8`. `rax` then runs
  from 1 while the previous value is not the max
  symbol. The low byte at `CTable + rax*8` indexes
  `+0x1e0`, and that byte is stored at `+0x1ec + rax`.
  A max symbol of 0 stores `0x7f` at the output and
  returns 1. A max symbol of 1 returns `-0x46` when the
  room is 1. Otherwise it stores `0x80` and returns 2.
  The other raw arm, `0x1402b42b0`, returns `-1` when
  the max symbol is above `0x80`, and `-0x46` when the
  room is below `((maxSymbol + 1) >> 1) + 1`. It stores
  the low 8 bits of `maxSymbol + 0x7f` and returns that
  size. Each raw arm stores 0 at
  `aligned + 0x1ed + maxSymbol`, then for `i = 0, 2, 4`
  while `i` is below the max symbol stores
  `(byte[aligned + 0x1ed + i] << 4) + byte[+0x1ee + i]`
  at `output[1 + i/2]`. `0x1402afca0` (`pushq %rbp`,
  four pushes, `subq $0x28`, returns at `0x1402afe14`,
  `0x1402afe29`, and `0x1402afe5d`) counts those weight
  bytes. `rcx` is the count buffer, `rdx` points at the
  starting index, `r8` is the source, and `r9` is the
  length. It zeros `(*rdx + 1) * 4` bytes through
  `0x1403088b8`. A zero length stores 0 through `rdx`
  and returns 0. Otherwise it counts `r9` source bytes,
  walks the index down from `*rdx` until that count is
  nonzero, and stores that index back through `rdx`.
  The walk has no lower bound. The return is the largest
  of the counts from 0 through that index. An index of
  at most 5 uses the scalar loop at `0x1402afe40`. An
  index of at least 6 uses the 4-wide unsigned max,
  biased by `0x80000000`, plus a tail of at most 3.
  This caller passes index 12, the weight bytes at
  `aligned + 0x1ed`, and a length equal to the max
  symbol. A return equal to the max symbol, or equal
  to 1, takes the raw arm. Any other return calls
  `0x1402af480` with `ecx = 6` and with `r8d` equal to
  the index stored back, then `0x1402af4d0`,
  `0x1402af3a0`, and `0x1402aef50`.
  A return in `-119 .. -1` from any of those three is
  returned. The `0x1402af3a0` call passes the
  `0x1402af480` return as its fifth argument and 0 as
  its sixth. `0x1402af900` (`subq $0x38`, `ret` at
  `0x1402af930` and `0x1402af94e`) passes `rcx`, `rdx`,
  `r8`, and `r9` through to `0x1402ae860`, and passes
  its own fifth argument as that callee's fifth. The
  sixth is 1 when `rdx` is at least
  `r9 + (r9 >> 7) + 0xc`, and 0 otherwise. The return
  is that callee's return. `0x1402ae860`
  (`pushq %r15`, eight pushes, `subq $0x28`, `ret` at
  `0x1402aebc2`) is that callee. The next function is
  `0x1402aef50`. `r9` at most 2, or `rdx` at most 8,
  returns 0 (`0x1402ae887`, `0x1402ae89b`). The close at
  `0x1402aeb85` sets the bit in `r8` and stores one
  qword. A cursor that is not strictly below
  `output + room - 8` returns 0 (`0x1402aeb98`,
  `0x1402aeba1`). Otherwise the return is
  `cursor - output`, plus 1 unless `(r8d & 7) == 7`.
  `r8d` there is the bit `btsq` sets. The cursor in
  that subtract already includes `((r8d & 7) + 1) >> 3`.
  The odd prologue (`max symbol & 1` nonzero) reads the
  bytes at `third + maxSymbol - 1`, `- 2`, and `- 3`
  (`0x1402ae8c3`, `0x1402ae91f`, `0x1402ae923`). The
  u16 at the fifth argument selects the entry base.
  A nonzero u16 uses
  `fifth + 4 + 4 * (1 << (u16 - 1))`. A zero u16 uses
  `fifth + 8`. The first byte's entry is that base
  plus the byte times 8. Its high dword `hi` is added
  to `0x8000` in 32 bits. `%cl` is that sum shifted
  right 16, and `sarq %cl` shifts the zero-extended
  value `(sum & 0xffff0000) - hi`. Adding the
  sign-extended low dword indexes a u16 at
  `fifth + 4`. A zero
  sixth argument then takes `0x1402aedd0`. That edge
  clamps the cursor to `output + room - 8` when the
  cursor is unsigned-above it, then tests bit 1 of the
  max symbol. Clear joins `0x1402aef21`. Set joins
  `0x1402aedf0`, and a cursor strictly above the third
  argument there enters `0x1402aec90`. A nonzero sixth
  argument on the odd path joins `0x1402aef29` when
  bit 1 is clear, and enters `0x1402ae9d0` while `r11`
  is strictly above the third argument when bit 1 is
  set. The even prologue is `0x1402aebc8`. Its bit-1
  test at `0x1402aec3b` joins `0x1402aee10` when the
  bit is clear, before the sixth argument is tested.
  `0x1402aef21` and `0x1402aef29` both join the
  two-byte body at `0x1402aee1d`. Each of those
  bodies indexes the dword table at `0x14036a240`
  (file `0x368840`). That table is 32 little-endian
  u32 masks `(1 << n) - 1` for `n` in `0 .. 31`.
  The next byte is the jump table at `0x14036a2c0`.
  An index above 31 is outside this table. The odd
  prologue's first symbol has no incoming state.
  Its u16, call it state A, is the transform already
  named. The second symbol does that same transform
  with no incoming state. Call that u16 state B.
  The third symbol adds state A to its high dword
  (`0x1402ae952`), shifts that sum right 16, and
  uses the shift as `nb`. The stored qword at the
  output is `state A & table[nb]` (`0x1402ae960`,
  `0x1402ae97b`). State A is then shifted right by
  `nb` and added to the sign-extended low dword,
  and the u16 there is the next state A. The byte
  advance is `nb >> 3`. The spill kept at `(%rsp)`
  is that stored qword shifted right by
  `(nb >> 3) * 8`, and the bit residue is `nb & 7`.
  The 4-byte loop at `0x1402ae9d0` runs while the
  source is unsigned-below the cursor `r11`. Each
  step subtracts 4 from `r11` after reading
  `byte[r11 - 1]`. That byte uses state B:
  `nbB = (state B + hi) >> 16` and the new state B
  is the u16 at `(state B >> nbB) + low`.
  `byte[r11 - 2]` uses state A the same way, with
  `nbA`. The container is
  `(state B & table[nbB]) << bitOff` OR
  `(state A & table[nbA]) << (bitOff + nbB)`.
  `byte[r11 - 3]` uses the new state B and ORs
  `(new state B & table[nbB2]) << (bitOff + nbB + nbA)`.
  `byte[r11 - 4]` uses the new state A and ORs
  `(new state A & table[nbA2])` shifted by the sum
  of those three counts, then ORs the spill. The
  qword is stored at the cursor (`0x1402aeae9`).
  The new spill is that qword shifted right by
  `(totalBits >> 3) * 8`, the new bit offset is
  `totalBits & 7`, and the cursor advances by
  `totalBits >> 3`. The loop at `0x1402aec90` builds
  that same container. After each store it clamps
  the saved cursor to `output + room - 8` when the
  advance is unsigned above or equal
  (`cmovbe` at `0x1402aedaf`). The store itself is
  at the cursor from before that clamp. The even
  prologue and `0x1402aef00` enter it with spill 0
  and bit offset 0. The odd jump at `0x1402aee08`
  keeps the prologue spill and the `nb & 7`
  residue. The two-byte body at `0x1402aee1d`
  encodes `byte[r11 - 1]` with state A and
  `byte[r11 - 2]` with state B. The stored qword is
  the spill OR `(state A & table[nbA]) << bitOff`
  OR `(state B & table[nbB]) << (bitOff + nbA)`.
  It then applies the same spill, residue, and
  byte advance. The even bit-1-clear edge enters
  that body with spill 0, bit offset 0, and the
  cursor at the output. The odd edge at
  `0x1402aef21` enters it with the prologue spill,
  the prologue residue, and the cursor already
  clamped. The close at `0x1402aeb08` flushes both
  remaining states with the fifth argument's u16
  as the bit count for each, not with either
  symbol's high dword. `mask` is `table[u16]`.
  The first store, at the cursor, is
  `spill | ((state B & mask) << bitOff)`. The
  cursor used for the second store is clamped to
  `output + room - 8` when the advance reaches it.
  The second store is that qword shifted down by
  the consumed bytes, OR
  `(state A & mask) << newBitOff`, and that cursor
  is clamped the same way. `btsq` then sets one
  stop bit at the final bit offset. A zero
  return from `0x1402af900` takes the raw arm. A return in `-119 .. -1` is returned.
  Otherwise `r11` is the bytes written at `output + 1`.
  `r11 >= (maxSymbol >> 1)` or `r11 <= 1` takes the raw
  arm. The other edge stores the low 8 bits of `r11` at
  the output and returns `r11 + 1`. The bytes in front
  of the bit stream are not installed. `0x1402b57c0` (`pushq %rsi`, `ret` at
  `0x1402b594d`) is the function after the builder. A
  negative third argument returns 0. Otherwise the
  return is that same sum shifted right 3. The scalar
  tail is `0x1402b58de`.
  A raw or RLE header
  is not a compressed node: the sequences after it are the
  unread call below. The window prefix uses that return only
  when it is outside `-119 .. -1`. When the span is `0x3f9`
  through `0x3f7f8`,
  two bytes are stored at that same address (`0x1401f9c45`):
  the second is that low 8, and the first is
  `((span >> 3) >> 8) - 0x80`. A span above `0x3f7f8`
  (`ja` at `0x1401f9c37`) stores three bytes at that same
  `output + 3 + returned` (`0x1401f9e58`): `0xff`, then the
  low 16 bits of `(span >> 3) - 0x7f00`. `span >> 3` is the
  sequence count. Those three prefixes are the public
  `Number_of_Sequences` field: one byte through 127, two bytes
  through `0x7eff` with the first equal to `(count >> 8) - 0x80`,
  and three bytes above that. A zero count does not join the
  mode byte (`testq` at `0x1401f9b10`). All three nonzero
  prefixes join `0x1401f9c56`, which calls `0x1401f8a00`
  (`pushq %r15`, `ret` at `0x1401f8e9d`, next function
  `0x1401f8f20`) with `rcx = rsp + 0xb0` and
  `rdx = context + 0x3d0`. It stores three mode dwords in
  that struct. `+0` is the first `0x140208250` return,
  `+4` the second, and `+8` the third (`0x1401f8e5f`,
  `0x1401f8e75`, `0x1401f8e71`). The byte the caller stores
  from those dwords is the sequences mode byte: bits 7-6,
  5-4, and 3-2. The first pass sets its count immediate to
  `0x23` and reads the i16 table at `0x1403663e0` (file
  `0x3649e0`). The second uses `0x1f` and `0x1403662e0`
  (file `0x3648e0`). The third uses `0x34` and `0x140366320`
  (file `0x364920`). Those little-endian i16 values are the
  public default distributions: 36 literals-length entries,
  29 offset-code entries, and 53 match-length entries.
  `0x1402afe60` is named below. The mode chooser and the
  table writer are named below. An FSE-compressed table is
  still not installed. An error in
  `-119..-1` from the second or third `0x1402084b0` is
  stored at struct `+0x10`. The success arm stores
  `r13 - [rsp+0x128]` there. The function returns the struct
  pointer. `0x140208250` (`pushq %r14`, returns at
  `0x1402082fc`, `0x140208450`, and `0x14020846f`) returns
  0, 1, 2, or 3. `0x1402084b0` is the next function and
  switches on that return. Mode 0 calls `0x1402aef50` and
  returns 0 unless that callee returns an error in
  `-119..-1`. Mode 1 calls `0x1402af8d0` (`ret` at `0x1402af8f1`)
  and then stores one byte. That callee returns 0. It
  stores a zero word at its first argument, the low byte
  of its second argument as a word at offset 2, a zero
  dword at offset 4, and a zero qword at `8 + byte * 8`.
  Those are not the frame byte. The frame byte is the one
  at `0x140208512`, and the return is 1. A null pointer
  returns `-0x46` before that store. Mode 3 copies the
  previous table with `0x140308b38` and returns 0. A mode
  above 3 returns `-1`. Mode 2 calls `0x1402af480`,
  `0x1402af4d0`, `0x1402af3a0`, and `0x1402aef50`.
  `0x1402af480` (`ret` at `0x1402af4c8`) takes three
  dwords. `bsr` of zero is undefined and the leaf does not
  test it. With `t = bsr(edx) + 1`, `u = bsr(r8d) + 2`,
  and `v = bsr(edx - 1) - 2`, the return is
  `max(5, min(12, max(min(v, ecx == 0 ? 11 : ecx), min(t, u))))`.
  This call passes `ecx` as 9, then 8, then 9. `r8d` is
  the highest symbol `0x1402afe60` stores over the slot that started as
  `0x23`, `0x1f`, or `0x34`. `edx` is the low 32 bits of
  `0x1401f8a00`'s third argument. `0x1402af4d0`
  (`pushq %r15`, returns through `0x1402af509`, next
  function `0x1402af8d0`) gets that return as its table
  log. A zero table log is replaced with 11. A table log
  in `1 .. 4` returns `-1`. Above 12 it returns `-0x2c`.
  Below `min(bsr(total) + 1, bsr(maxSymbol) + 2)` it
  returns `-1`. A count equal to `total` returns 0 and
  does not store. Otherwise a zero count stores 0. A
  positive count at most `total >> tableLog` stores `-1`
  when the sixth argument is at least 1, and `1` when it
  is 0. Before that call, `0x1402084b0` reads the byte at
  its eighth argument plus its ninth argument minus 1.
  When the dword at that index of its sixth argument is
  above 1, that dword and the ninth argument each drop by
  1 (`0x1402085af`). The sixth argument of `0x1402af4d0`
  is then 1 only when the resulting ninth argument is
  above `0x7ff`. Any larger count stores
  `(count * ((1 << 62) / total)) >> (62 - tableLog)`.
  When that value is at most 7, it grows by 1 if the
  leftover exceeds the dword at
  `0x14036a220 + 4 * value`, shifted left by
  `42 - tableLog`. Those eight dwords are 0, 473195,
  504333, 520860, 550000, 700000, 750000, and 830000.
  The heaviest stored weight is the greatest signed i16
  in that pass. Its index is the last one that compared
  greater (`0x1402af620`). `remaining` is
  `(1 << tableLog) -` the sum of the stored weights.
  `-remaining` is compared with `weight >> 1` (`sarw`
  at `0x1402af64c`). Signed `jge` at `0x1402af653` is
  the rewrite. Otherwise the heaviest i16 adds
  `remaining` and the return is the table log. The
  rewrite at `0x1402af680` stores a new i16 at every
  index through the max symbol. `low` is
  `total >> tableLog` and `mid` is
  `(3 * total) >> (tableLog + 1)`. A zero count stores
  0. A positive count at most `low` stores the same
  `-1` or `1` as the first pass. A count at most `mid`
  stores 1. Each of those two subtracts the count from
  a running total that starts at `total`. A larger
  count stores `-2` and does not subtract. `assigned`
  counts the symbols that stored a value other than
  `-2`. `slots` is `(1 << tableLog) - assigned`.
  `slots == 0` returns the table log. Otherwise
  `q = running / slots`. When `mid >= q` and
  `maxSymbol + 1 == assigned`, or after the pass
  below when that same compare holds, `0x1402af879`
  adds `slots` to the i16 at the lowest index whose
  count is the unsigned maximum, then returns the
  table log. When `mid >= q` and the running total is
  0, the spread below runs. When `mid >= q` and the
  running total is not 0, the `-2` rows are rewritten
  in index order. `shift` is `62 - tableLog` and
  `bias` is `(1 << (shift - 1)) - 1`. The scale is
  `(slots << shift + bias) / running`. The numerator
  starts at `bias`. Each `-2` row sets
  `num = count * scale + numerator` and
  `weight = (num >> shift) - (numerator >> shift)`,
  then sets the numerator to `num`. A zero weight
  returns `-1` (`0x1402af668`). Any other weight is
  stored. Reaching the max symbol returns the table
  log. When `mid < q`, each `-2` row whose count is
  unsigned at most `(3 * running) / (2 * slots)`
  stores 1, and that count is subtracted from the
  running total. A nonzero running total then takes
  the scale loop. A zero running total with no slots
  left returns the table log. Otherwise
  `0x1402af812` walks indexes modulo `maxSymbol + 1`.
  A positive i16 grows by 1 and `slots` drops by 1.
  A non-positive i16 stays. `slots` reaching 0
  returns the table log. These i16 values are not
  installed. `0x1402afe60` (`pushq %rdi`, three
  pushes, `subq $0x30`, `ret` at `0x1402afebe` and
  `0x1402b007e`) counts its third argument. A length of
  at most `0x5db` zeros `(symbol + 1) * 4` bytes of the
  first argument through `0x1403088b8`, adds one per
  source byte, stores the highest used symbol in the
  second argument, and returns the largest count. An
  empty source stores 0 and returns 0. A longer source
  returns `-1` when the fifth argument is not 4-byte
  aligned, and `-0x42` when the sixth argument is at
  most `0xfff`. Otherwise it tail-calls `0x1402af980`
  with a zero flag. That function sums four 256-count
  stripes into the first, stores the highest symbol, and
  returns the largest summed count. A nonzero flag
  returns `-0x30` (`maxSymbolValue_tooSmall`) when the
  slot is below that symbol (`0x1402afc22`) and does not
  store. The following import thunk `0x140308b40` was
  not followed. The zero-flag path does store.
  `0x1402af3a0` (`subq $0x38`, `ret` at `0x1402af3fa` and
  `0x1402af418`) returns `-0x2c` when its fifth argument
  is above 12 and `-1` when that argument is at most 4.
  Otherwise it calls `0x1402ae540` (`pushq %r15`, eight
  pushes, `subq $0x18`, `ret` at `0x1402ae73d`, next
  function `0x1402ae860`). The fifth argument is the table
  log and the sixth is 1 when the room meets the bound,
  else 0. The low 4 bits are `tableLog - 5` and the bit
  count starts at 4. That is the public
  `Accuracy_Log = low4bits + 5`. A zero probability is
  followed by 2-bit repeat flags. Twenty-four zeros add
  `0xFFFF << bitCount`, store the low 16 bits, and shift
  the accumulator right by 16 (`0x1402ae700`). The bit
  count stays put, so the sixteen 1-bits are eight flags
  of 3. Each further three zeros store the 2-bit value 3
  and add 2 (`0x1402ae780`). The leftover 0, 1, or 2 is
  stored in 2 bits. A word is stored when the bit count
  passes 16. A sixth argument of 0 returns `-0x46` when
  the cursor is past `end - 2`. The success store is one
  word (`0x1402ae830`). The return is
  `cursor - start + ((bitCount + 7) >> 3)`. Remaining
  below 1, or remaining other than 1 after the last
  symbol, returns `-1`. Remaining equal to 1 flushes
  early. `(1 << tableLog) + 1 <= 1` or a max symbol of
  `-1` also returns `-1`. `0x1402aef50` (`pushq %r15`,
  `ret` at `0x1402af106`) returns `-0x2c` when its sixth
  argument is below
  `((((1 << tableLog) + maxSymbol + 2) >> 1) * 4) + 8`.
  Otherwise it stores `tableLog` at offset 0 and
  `maxSymbol` at offset 2, stores 0 at its fifth
  argument, fills the rest of that buffer, and returns 0.
  Those stores are not frame bytes. The four returns are the
  public predefined,
  RLE, FSE-compressed, and repeat modes. The compares that
  pick one were not reduced to a closed formula. When the
  qword at `rsp + 0xc0` is outside
  `-119 .. -1` (`jbe` at `0x1401f9cd7`), one byte is stored
  at the cursor (`0x1401f9dc4`). That byte is the low 8 bits
  of `(byte[rsp+0xb0] << 6) + (byte[rsp+0xb4] << 4) + 4 * dword[rsp+0xb8]`.
  The call at `0x1401f9e21` is `0x1402086d0`. After eight
  pushes and `subq $0x88`, the 11th argument is the dword at
  `0x120(%rsp)` and the 12th is the dword at `0x128(%rsp)`.
  A nonzero 12th argument jumps to `0x140208f70`, restores
  that frame, and tail-jumps to `0x1402077c0`
  (`pushq %r15`, eight pushes, `subq $0x58`, `ret` at
  `0x140207d57`). The tails through `0x1402080c3` jump
  back into it. `rcx` at the jump is the `r12` copied at
  `0x140208f7d`, and `rdx` is left as it was. A room of
  at most 8 returns `-0x46`. The fourth argument, the
  sixth, and the eighth are the three byte sources. The
  third, the fifth, and the seventh are their state
  tables. The tenth argument is the length. The ninth is
  the record base, 8 bytes per index. The eleventh is
  the flag at `0xf0(%rsp)`. Each state table's u16
  selects the entry base the same way as `0x1402ae860`:
  zero uses `table + 8`, and a nonzero u16 uses
  `table + 4 + 4 * (1 << (u16 - 1))`. The last index is
  `length - 1`. Its three bytes update the three states
  with no incoming state, by the same
  `(hi + 0x8000)` shift used above. The record at
  `base + 8 * length - 8` then contributes its u16 at
  `+6`, its u16 at `+4`, and its dword at `+0`. The
  byte from the fourth argument indexes `0x1403668e0`.
  The byte from the eighth indexes `0x140366920`. The
  byte from the sixth is the bit count added for the
  dword. Each field is masked by the dword at
  `0x140366960 + 4 * bits` and shifted to the running
  bit offset. A flag of 0 does that with the whole
  sixth byte. A nonzero flag and a sixth byte above
  `0x37` splits it. A byte of `0x38` adds `0x38` and
  does not mask the dword. A larger byte first emits
  `dword & mask[byte - 0x38]`, adds `byte - 0x38`, then
  adds `0x38`. A length of at least 2 then jumps to the
  flush. A length below 2 does one more pass at index
  `length - 2` and then flushes. That pass emits the
  three states with
  `nb = (state + hi) >> 16` and `state & mask[nb]`,
  then the same record fields. The sum of the
  `0x140366920` byte, the `0x1403668e0` byte, and the
  sixth source byte, when above `0x1e`, stores the
  state container before the record fields. Above
  `0x38` it stores again before the dword. Every store
  clamps the next cursor to `output + room - 8`. The
  flush emits each remaining state with that table's
  header u16 as the bit count, then `btsq` sets one
  stop bit. The return is `cursor - output`, plus 1
  unless the final bit offset is 7. A 0 result, or a
  cursor that is not strictly below
  `output + room - 8`, returns `-0x46`. On the zero
  12th-argument path, the second argument is the length
  in `rdx`.
  `cmpq $8, %rdx` / `jbe` at `0x14020874e` sets `rax` to
  `-0x46` (`0x140208f60`) and jumps to `0x140208c9d`, which
  pops the eight registers and returns (`ret` at
  `0x140208cb0`). That value is inside `-119 .. -1`, so the
  caller takes `0x1401f9cdd`. Otherwise `rbx` is
  `output + length - 8`. `ebp` is the byte at
  `[sixth + tenth - 1]` (`movzbl` at `0x1402087e1`).
  The dword at `0x140366960 + 4 * n` is `(1 << n) - 1` for
  `n` in `0 .. 31`. Dwords `32 .. 63` are not that series.
  When the 11th argument is 0, `eax` is masked by the dword at
  `0x140366960 + 4 * ebp`, shifted left by the bit count in
  `r8d`, ORed with `r11`, and stored by `movq %rax, (%r12)`
  at `0x14020894a`. `r12` is the output pointer from `rcx`.
  The bit count then grows by `ebp`. The cursor is
  `min(output + (bit_count >> 3), rbx)`, the packed qword
  is shifted right by `(bit_count >> 3) * 8`, and the low
  3 bits of the count are kept. The 10th argument, reloaded
  from `0x10(%rsp)`, is decreased by 2. `jae` at
  `0x140208976` goes to `0x140208ba5`. The other edge
  enters `0x140208990`. Each pass reads the byte at index
  `r14` from the pointers at `rsp+0x28`, `rsp+0x20`, and
  `rsp+0x18`. The first byte indexes `0x140366920`. The third
  indexes `0x1403668e0`. The sum of those two table bytes and
  the second source byte is `ebp` at `0x140208aa6`. `ebp > 0x1e`
  stores `movq %r8, (%rdx)` at `0x140208abe`. `ebp > 0x38`
  stores `movq %r8, (%rdx)` at `0x140208b29`. Both use the
  cursor `min(rdx + (count >> 3), rbx)`. Every pass then stores
  `movq %rax, (%rdx)` at `0x140208b6a` and advances with that
  same cap from the count in `r8d`. `r14` decreases by 1.
  `rdi` is `rsp+0x10` (`0x140208b58`). `jb` at `0x140208b90`
  returns to `0x140208990` when that decremented `r14` is
  unsigned-below `rdi`. Otherwise `r13d`, `r15d`, and `r12`
  reload from `rsp+0x70`, `rsp+0x74`, and `rsp+0x78` and
  execution falls into `0x140208ba5`, including the store at
  `0x140208bd1`. The image bytes at `0x1403668e0` (file
  `0x364ee0`) are 32 zeros, then
  `01 01 01 01 02 02 03 03 04 04 05 07 08 09 0a 0b 0c 0d 0e 0f 10`,
  then zeros. That is 53 bytes. The image bytes at
  `0x140366920` (file `0x364f20`) are 16 zeros, then
  `01 01 01 01 02 02 03 03 04 06 07 08 09 0a 0b 0c 0d 0e 0f 10`,
  then zeros through the mask table at `0x140366960`. That is
  36 bytes. Those are the public zstd `ML_bits` and `LL_bits`
  arrays. `ebp` is `LL_bits[first] + second + ML_bits[third]`.
  Public `OF_bits[n]` is `n`, so the raw second byte is the
  offset-code width. This is the extra-bit stream of one
  sequence. `0x1401f0810` is the frame-header writer, named
  below. The block that follows this stream is still not
  installed. A nonzero 11th argument jumps to `0x140208cb8`.
  `ebp > 0x37` goes to `0x140208fe0`. `subl $0x38, %edx` /
  `je` at `0x140208fe5` is taken when `ebp` is `0x38`.
  `0x140209090` then sets `rdx` to `r12` and `ebp` to `0x38`
  and jumps to `0x140208cd3`, skipping `orq %rax, %r11` at
  `0x140208cd0`. `addl %ebp, %r8d` and `movq %r11, (%rdx)` at
  `0x140208cd6` run on that edge. The cursor update through
  `jae` at `0x140208d08` is the same one as the `ebp <= 0x37`
  edge: `rcx` loaded from `0x10(%rsp)` is decreased by 2, and
  the jump to `0x140208ba5` is taken when that subtract does
  not borrow. The other edge jumps to `0x140208d6e`. That
  block reloads the source pointers at `rsp+0x20`,
  `rsp+0x28`, and `rsp+0x18` and reads each at index `r14`.
  The `rsp+0x28` byte indexes `0x140366920` and the
  `rsp+0x18` byte indexes `0x1403668e0`. `ebp` at the
  compare is that pair of table bytes plus the `rsp+0x20`
  byte. `ebp > 0x1e` stores `movq %r8, (%rdx)` at
  `0x140208ea7` and advances `rdx` to
  `min(rdx + (edi >> 3), rbx)`, keeps the low 3 bits of
  `edi`, and shifts `r8` right by `(edi >> 3) * 8`.
  `ebp > 0x38` stores `movq %r8, (%rdx)` at `0x140208f16`
  with the same cap. `ebp <= 0x38` jumps to `0x140208d20`.
  There `esi`, the low dword at `([rsp+0x30], r14, 8)`, is
  masked by the dword at `0x140366960 + 4 * r12d`, shifted
  left by `r11d`, and ORed with `r8`. That value falls
  into `0x140208d35`. After the `ebp > 0x38` store,
  `r12d > 0x37` jumps to `0x140209038`. `subl $0x38, %r12d`
  / `je` at `0x14020903c` is taken when that excess is 0.
  The taken edge sets `r12d` to `0x38` and jumps to
  `0x140208d35` with no store. The other edge masks `esi`
  with the dword at `0x140366960 + 4 * excess`, shifts it
  left by the old `r11d`, ORs `rax`, and stores
  `movq %rsi, (%rdx)` at `0x140209068`. The new count is
  `excess + old r11d`. The cursor becomes
  `min(rdx + (new count >> 3), rbx)`, `r12d` is forced
  back to `0x38`, `r11d` keeps the low 3 bits, and `rax`
  is that stored qword shifted right by
  `(new count >> 3) * 8`. It then jumps to `0x140208d35`.
  `0x140209090` sits between those two edges and is not
  reached from either. Otherwise the same low dword is masked by that
  table, shifted by the low 3 bits left in `r11d`, ORed
  into `rax`, and execution jumps to `0x140208d35`,
  skipping the mask at `0x140208d20`. `0x140208d35` sets
  the bit count to `r11d + r12d`, stores `movq %rax, (%rdx)`,
  and advances `rdx` to `min(rdx + (count >> 3), rbx)`.
  It keeps the low 3 bits of the count, shifts `rax` right
  by `(count >> 3) * 8`, and subtracts 1 from `r14`.
  `r14` still at least the qword at `rsp+0x10` jumps to
  `0x140208b96`. That site reloads `r13d`, `r15d`, and
  `r12` from `rsp+0x70`, `rsp+0x74`, and `rsp+0x78` and
  falls into `0x140208ba5`. Otherwise execution
  falls into `0x140208d6e`. The three shift passes before
  the first store were not reduced to a field width. Any other value masks `eax` with the dword at
  `0x140366960 + 4 * (ebp - 0x38)`, shifts it left by
  `r8d`, ORs it into `r11`, and stores `movq %r11, (%r12)`
  at `0x14020900e`. The cursor is the same `min` of
  `output + (new_count >> 3)` and `rbx`, and the low 3
  bits of the new count stay in `ecx`. The dump ends at
  that `andl`. `ebp <= 0x37` stores `movq %r11, (%rdx)` at
  `0x140208cd6` with `rdx` equal to the output base, after
  `eax` is masked by `0x140366960 + 4 * ebp`, shifted by
  `r8d`, and ORed into `r11`. The same cursor update
  follows, and `jae` at `0x140208d08` goes to
  `0x140208ba5`. That edge stores three more qwords, at
  `0x140208bd1`, `0x140208c11`, and `0x140208c4b`, then one
  more at `0x140208c6f` after `btsq %r13, %r8`. The cursor
  after that store has to be strictly below
  `output + length - 8`. Otherwise, and when the adjusted
  count is 0, `rax` becomes `-0x46` (`0x140208f60`). The
  other return is `cursor - output`, plus 1 unless the low
  3 bits of the bit count are 7 (`cmpl $1` / `sbbq $-1` at
  `0x140208c8d`). The byte loop is the paragraph above. The
  extra-bit width of one sequence is `LL_bits`, the raw offset
  code, and `ML_bits`, as named above. The frame header writer
  is `0x1401f0810`, named with the chance quantizer. The block
  that carries this stream is still not installed. A return in
  `-119 .. -1` jumps to `0x1401f9cdd`.
  One side path there, when `0x1401f0c90` returns nonzero,
  copies source byte 0 to `output + 3` (`movb` at
  `0x1401f9d32`) and leaves through `0x1401f9995`. A prefix
  byte of 0 does not take that call. It copies `0x1bb` qwords
  from `[context+0xc98] + 0x818` to `[context+0xca0] + 0x818`
  after aligning the destination down to 8 (`rep movsq` at
  `0x1401f9b5c`). The bytes after the cursor byte were not
  read, so the record stays uninstalled. The writer
  then stores the file position at buffer `+8`, fwrite's the
  `0x60`, fwrite's the pointer left at `rsp+0xc0` for the `u16`
  at buffer `+0x58`, stores the new position at buffer `+0`, and
  frees the pointer (`0x14006ce20`). A null pointer stores 1 at
  `0x140395160` and still reaches that fwrite (`0x14006da43`).
  Every child is then written (`0x14006d120`). After the
  children, a type-2 node seeks back to the saved `+8`, rewrites
  the `0x60` with `+0` still the position after the payload and
  `+8` now the position after the children, and seeks to the end
  (`0x14006d159`, whence 2 at `0x14006d192`). Those two position
  stores replace the first 16 bytes the prologue copied.
  The equal-street arm with `r12d != 0` uses that same `0x60`
  sequence (`0x14006d722`, `0x14006d73a`, `0x14006d770`) and then
  one child, with the limit replaced by the node's street byte
  (`0x14006d7bb`). It does not fwrite `0x5338`. The `r12d == 0`
  arm still fwrite's `0x5338` (`0x14006d915`). `dump_tree` passes
  `r12d` 1, so it does not take that arm.
  The on-disk `0x60` is the buffer after the rewrite, not the first
  fwrite. `+0` is the `0x14015e530` cursor after the counted blob
  (`movq` at `0x14006ce71` and `0x14006d7a0`). `+8` is the cursor
  after the children (`movq` at `0x14006d170`). The saver seeks to
  `0x1000` with whence 0 before `0x14006cc20` (`0x14007135a`), so
  both cursors are absolute file offsets and the body starts at
  `0x1000`. The first fwrite's `edx` is `0x60` and `r8d` is 1
  (`0x14006ce36`, `0x14006d764`). The second fwrite's `edx` is
  `movzwl 0x58(buffer)` and `rcx` is the pointer the quantizer
  stored at `rsp+0xc0` (`0x14006ce47`, `0x14006d775`). That pointer
  is the second allocation at `0x140163094`, `rax` bytes copied from
  the `0x140202420` output, and the `u16` is the low half of that
  return (`0x140163087`). `0x140202420` is the same call as a
  decision node, with source length `0x14b8` and level 11. On this
  save `0x1401f98d0` returns 0 for a source longer than 6, so the
  bytes are the 7-byte frame and the raw block, with no leading
  `u32`. A fresh `node+8` is the zero bump. The running minimum
  and maximum fold `+inf` and `-inf` against those zeros, so both
  stored floats are 0 (`vmovlps` at `0x140162ab8`). `vdivss` at
  `0x140162abd` divides `1.0` by that difference. Each lane is
  `(x - min) * (scale * 64800) + 0.5`, then `vcvttps2dq`,
  `vpblendw $0xaa` against the `vpxor` zero at `0x140162a51`,
  then `vpackusdw`. A zero input and a zero range are non-finite,
  and the low 16 bits kept by that blend are 0, so the `0x14b8`
  buffer stays the opening `memset`. The return is `0x14b8 + 10`
  (`0x14c2`). The frame content word is `0x13b8` and the raw
  header is `c1 a5 00`. Bytes `+0x10` and `+0x30` are the zero
  copies of `payload+0x52e4` and `payload+0x5304`. Bytes
  `+0x5a` through `+0x5f` stay the `calloc` zero. An equal-street
  record forces the child-count ushort to 1, the pay qword to 1,
  and `(flags & 0xFFFFFE7FFFFFFFFF) | 6` after bit 33
  (`0x14006d66b`, `0x14006d6be`), then writes child 0 only.
  A lower street keeps the node's child count, stores bit 33
  with no `| 6`, and writes every child.

  `0x1402090c0` is a separate function. It starts at `pushq %r15`
  and its only `ret` is `0x1402093d8`. Eight pushes plus
  `subq $0x98` put the 11th argument at `rsp+0x130` (`rdi`) and
  the 12th at `rsp+0x138` (`rsi`). `r13` is `rdi+3` and `r15` is
  `rdi` plus the 12th. `rsi` then loses 3. `r12` is the first
  argument, `rbx` the second, `r14` the third, and `rbp` the
  fourth. The dword at `rsp+0x148` (entry `rsp+0x70`) is tested
  at `0x14020910a` and a zero takes `0x1402092e0`. The epilogue
  does not write `rax`. `xorl %eax, %eax` at `0x1402093c3`
  returns 0. No instruction in the body writes `xmm0`.
  `0x1402096d0` is the next function (`pushq %r15`,
  `subq $0x2e8`). Its first call is `0x1401f9fb0`. `jbe` at
  `0x140209771` enters `0x1402097a0` unless `rax` is in
  `-0x77..-1`, which takes the `ret` at `0x14020979f`. On
  that taken path `rbx` is first the qword at `[rcx+0x3d8]`,
  then `([rcx+0x3d8] - [rcx+0x3d0]) >> 3` (`sarq` at
  `0x14020980d`). A nonzero value jumps to `0x140209bd0`.
  There `rax` is `[r15+0x128]` and is stored at `rsp+0xa0`,
  `r13` is `[r15+0xde0]`, and `rbp` is `[r15+0xdd8]`. The
  dword at `rsp+0x160` is set to `0xff`. `esi == 0` jumps to
  `0x14020a237`, `esi == 1` jumps to `0x14020a7f7`, and
  `esi` of 2 or 3 jumps to `0x14020a812`. `0x14020a237`
  stores the address of `rsp+0x160` at `rsp+0xf8`, copies
  `rdi` into `r12`, and jumps to `0x140209c28`, the first
  `0x1402afe60` setup. `0x14020a7f7` stores the address of
  `rsp+0x160` at `rsp+0xf8`, sets `r12d` to 1, and jumps to
  `0x140209c28`. `0x14020a812` calls `0x1402b00c0` with
  `rcx = rbp`, `r8 = [rsp+0xe0]`, and `r9 = rdi`. `ja` at
  `0x14020a843` goes to `0x14020a247` when `rax` is in
  `-0x77..-1`. That target copies `rdi` to `r12` and jumps
  to `0x140209c28`. It does not store `rsp+0xf8`. The other edge
  calls `0x1402b57c0` with `rcx = [rsp+0x100]`, `rdx = rbp`,
  and `r8d` the dword at `rsp+0x160`. `0x1402b00c0` is named above. `0x1402b57c0` is named above.
  A negative third argument returns 0, and any other third argument returns that sum shifted right 3. `cmpl $2, %esi` uses `esi` as it stands after
  that call. `esi == 2` adds `[rsp+0x1f8]` to `rax`. Both
  edges set `r12` to `rax + 3` and jump to `0x140209c28`.
  `0x14020a900` is the next function. When `esi` is none of
  0, 1, 2, or 3, the fall-through calls `0x1402afe60` three
  times with `rcx = rbp` and `r9 = rbx`. The first stores
  `0x1f` at `rsp+0x160` and passes `r8 = [rsp+0xc0]`. `esi`
  is loaded from `rsp+0x204` before the call. A nonzero
  `esi` after the call jumps to `0x14020a250`. A dword at
  `rsp+0x160` that is at most `0x1c` jumps to `0x14020a66f`.
  The second stores `0x23`, passes `r8 = [rsp+0xd0]`, and
  loads `esi` from `rsp+0x200`. Nonzero `esi` jumps to
  `0x14020a53d`. A dword at most `0x23` jumps to
  `0x14020a64b`. Between those calls `r14` becomes `10*rbx`.
  The third stores `0x34`, passes `r8 = [rsp+0xd8]`, and
  loads `esi` from `rsp+0x208`. It also stores `10*rbx` at
  `rsp+0x98` before the call. Nonzero `esi` jumps to
  `0x14020a4a6`. A dword at most `0x34` jumps to
  `0x14020a62a`. The fall-through sets `rbp` to
  `[rsp+0x298] + r12 + 6 + r14 + [rsp+0x98] + 10*rbx`.
  If `rdi` is 0, `r14` stays `0x100`. Otherwise `r14` is
  `(r12 << 8) / rdi`. `jb` at `0x140209da9` goes to
  `0x14020a230` when `[rsp+0x350]` is below `rbp`.
  `0x14020a230` clears `eax` and jumps to `0x140209773`.
  Otherwise `rcx` is the greater of `[rsp+0xa0]` and
  `0x53c`. The quotient `(rcx/2 + rbp) / rcx` replaces
  `rcx` unless it is 0, in which case `rcx` is 1. `rsi`
  becomes `rcx-1` and is stored at `rsp+0x130`. `jbe` at
  `0x140209ded` goes to `0x14020a8bd` when that quotient
  is at most 1. That edge copies `r10` to `r12`, stores 1
  at `rsp+0x118`, stores `[rsp+0x338]` at `rsp+0x98`, stores
  `[rsp+0x348]` at `rsp+0x128`, stores the address of
  `rsp+0x15c` at `rsp+0x120`, and jumps to `0x1402098c4`.
  The other edge stores 1 at `rsp+0x118`,
  stores 0 at `rsp+0xa8`, sets `r13` to
  `((old rbp - r12) << 8) / rbx` and `rbp` to
  `(old rbp << 8) / rcx`, and copies `[rsp+0x348]` to
  `rsp+0x128`. That edge falls into `0x140209e70`. Each
  8-byte record adds `uint16[+4] * r14 + r13` to `r8` and
  `uint16[+4] + uint16[+6] + 3` to `r9`. The first record
  also adds `0x7800` to `r8` when `[rsp+0xa8]` is below 1.
  The walk leaves for `0x140209f2f` when `rbp` is below
  `r8`, when the pointer at `[rsp+0xb0]` is at most 8, or
  when `rbp` is below `r8` and `r8` is below `r9 << 8`.
  A second pass adds `uint16[+4]`, or that halfword plus
  `0x10000` when `((record - [r15+0x3d0]) >> 3)` equals
  the dword at `[r15+0x41c]` and the dword at
  `[r15+0x418]` is 1. A third pass adds `uint16[+6] + 3`,
  or `uint16[+6] + 0x10003` on the same index test when
  that dword is 2. `rbx` is those two pass totals. The
  call at `0x14020a115` is the `0x1402090c0` check already
  named. `[rsp+0xa8]` then gains 1, and `jb` at
  `0x14020a1ed` repeats the record walk while the count is
  below `[rsp+0x130]`. The finished edge sets `rdi` to
  `[rsp+0x140] - [rsp+0xe0]`. The qword stored at
  `[rsp+0x340]` is `[rsp+0x108] - [rsp+0x98]`. On the
  path that added the return into `[rsp+0x98]`, that
  difference is recomputed after the add. `r10` is then
  reloaded from `[rsp+0x148]`, and the jump is
  `0x1402098c4`. `je` at `0x140209f37` takes
  `0x14020a7a5` when the pointer at `[rsp+0xb0]` equals
  `rdi`. That edge writes the same two differences,
  reloads `r10` from `[rsp+0x148]`, and jumps to
  `0x1402098c4` without the two later passes.
  `0x14020a8bd` is the quotient-at-most-1 edge already
  listed. A nonzero `esi` after the first `0x1402afe60`
  reaches `0x14020a250`. `esi` of 2 or 3 calls unread
  `0x1402080d0` with `rcx` equal to `[rsp+0x100] + 0x810`.
  A return in `-119 .. -1` jumps to `0x140209c89`. Any
  other `esi` clears `ecx` and sums bytes with that zero
  base. The sum is the zero-extended bytes at `[rsp+0xc0]`
  for `rbx` bytes, added to that base, then shifted right
  by 3 into `r14`, and jumps to `0x140209c91`.
  `0x140209c89` instead sets `r14` to `10 * rbx` before
  the second call. The second nonzero-`esi` edge
  `0x14020a53d` uses the same 2-or-3 test. Those values
  call `0x1402080d0` with `rcx = [rsp+0x100] + 0x10c0`.
  A return in `-119 .. -1` jumps to `0x140209cf2`, which
  stores `10 * rbx` at `[rsp+0x98]`. Any other `esi` sums
  with a zero base. Each byte at `[rsp+0xd0]` adds the
  zero-extended byte at `0x140366b40 + source`. The total
  shifts right by 3 into `[rsp+0x98]` and jumps to
  `0x140209d01`. The third edge `0x14020a4a6` calls
  `0x1402080d0` with `rcx = [rsp+0x100] + 0xb14` when
  `esi` is 2 or 3. A return in `-119 .. -1` jumps to
  `0x140209d62`. Any other `esi` uses a zero base. Each
  byte at `[rsp+0xd8]` adds the zero-extended byte at
  `0x140366aa0 + source`. The total shifts right by 3
  and jumps to `0x140209d69`, where `rbp` adds that
  quotient in place of `10 * rbx`. A dword at most
  `0x1c` calls unread `0x1402081a0` with `rcx` at
  `0x1403669e0` and `edx` 5, then joins the first
  `-119` test. A dword at most `0x23` calls it with
  `rcx` at `0x140366ae0` and `edx` 6, then joins the
  second test. A dword at most `0x34` calls it with
  `rcx` at `0x140366a20` and `edx` 6, then joins the
  third test. `0x1402afe60` is named above. `0x1402080d0` and
  `0x1402081a0` were not entered. `je` at `0x1402098d7`
  reaches `0x14020a79d`, which copies `rdi` to `rbx`
  and jumps to `0x140209954`, skipping the add of
  `[rcx+0x3e8]`. A zero value stores entry `rdx` at
  `rsp+0x98` (`0x14020988c`). That `rdx` was saved at
  `0x1402096ff` before the register was overwritten. The sum
  of entry `rdx` and entry `r8` goes to `rsp+0x108`, not to
  `rsp+0x98`. If the qword at `+0x3d8` equals the qword at
  `+0x3d0`, `je` at `0x1402098d7` goes to `0x14020a79d`,
  which was not read. Otherwise `ebx` is the dword at
  `[rcx+0x41c]`. The scan that follows starts at the
  `+0x3d0` pointer. The trip count is the shifted difference,
  which is 0 here, so it handles one record and leaves. The
  record's uint16 at `+6` plus 3 is added when that dword
  is not 0 or the dword at `[rcx+0x418]` is not 2. Both
  matches add the uint16 plus `0x10003`. `rbx` then becomes
  that sum plus the qword at `[rcx+0x3e8]` (`0x140209950`).
  The call at `0x140209a23` is `0x1402090c0`. `ja` at
  `0x140209a2c` reaches the epilogue when that return is in
  `-0x77..-1`. The epilogue does not write `rax`. The only
  `ret` from `0x1402096d0` through `0x140209a40` is
  `0x14020979f`. The call at `0x14020a115` uses that same
  range. When the return is above 0 and below `rbx`, the
  qword at `rsp+0x98` gains `rax` and the qword at
  `rsp+0x128` gains `rbx`. A zero or a return at least
  `rbx` leaves both. `dump_tree` is not shown calling
  `0x1402090c0`. The bytes below stay uninstalled.

  When the entry dword is nonzero and the reloaded sixth
  argument is above `0x337`, a zero dword at `rbx` calls
  `0x140207080`. A return in `-119 .. -1` is returned unchanged.
  A return of 0 returns 0. Otherwise `r13` becomes
  `rdi+3+returned`, and `rdx = r15-r13` is the 12th argument
  minus 3 minus that return. `jle` at `0x1402091b3` returns
  `-0x46` when that difference is at most 3. The pointer at
  `rsp+0x160` is stored 0 before that compare. `rbp <= 0x7f`
  stores that byte at `r13` and sets `rsi` to `r13+1`. `rbp == 0`
  joins the length header at `0x1402092be`. `rbp > 0x7eff` stores
  `0xff` and the low 16 bits of `rbp-0x7f00`, then `rsi = r13+3`.
  Between those, the low byte of `rbp` goes to `r13+1` and
  `(rbp >> 8) - 0x80` goes to `r13`, with `rsi = r13+2`.
  A zero dword at `rsp+0x150` stores `0xfc` at `rsi` and calls
  `0x1402086d0`. A return in `-119 .. -1` leaves. Otherwise the
  cursor is the saved `rcx` plus that return. `cursor-rsi <= 3`
  returns 0. The pointer at `rsp+0x160` is then stored 1.
  `cursor-r13` in `-119 .. -1` is returned. Zero returns 0.
  The other edge stores the low 24 bits of
  `8*(cursor-rdi) + dword[rsp+0x168] - 0x14` as a word at `rdi`
  and a byte at `rdi+2`, and returns `cursor-rdi`
  (`subq %rdi, %rax` at `0x1402092c8`).

  A nonzero dword at `rsp+0x150` takes `0x140209550`. `rcx`
  is still `rsi+1` from `0x1402091f3`. That edge stores the
  low 8 bits of
  `(byte[rbx+0x90] << 6) + (byte[rbx+0x94] << 4) + 4*dword[rbx+0x98]`
  at `rsi`, copies `qword[rbx+0x128]` bytes from `rbx+0x9c`
  to `rsi+1`, and calls `0x1402086d0` with `rcx` at the first
  byte after that copy. A return in `-119 .. -1`
  leaves. A zero `qword[rbx+0x130]`, or that qword plus the
  return above 3, joins `0x140209287`. A sum in `1 .. 3`
  returns 0. `dword[rbx] == 1` calls `0x140207120` and uses the
  same `-119 .. -1` test. `dword[rbx] == 2` with bit 0 of the
  entry dword set `memcpy`s from `rbx+4` for `qword[rbx+0x88]`
  bytes and joins `0x14020934b`. `r10d == 3` calls `0x1402b5b00`.
  Any other `r10d` there calls `0x1402b5b30`. `cmpq $-0x79` /
  `jbe` at `0x1402093c1` returns to `0x140209430` when `rax-1`
  is unsigned-below-or-equal `-121`. Otherwise the function
  returns 0. `r10d == 4` stores a dword at `rdi+3`. `r10d == 5`
  stores a byte at `rdi+7` and a dword at `rdi+3`. Any other
  `r10d` stores a word at `rdi+3` and a byte at `rdi+5`. Each
  of those three then stores 1 through the pointer at
  `rsp+0x158` and jumps to the `-119 .. -1` test at
  `0x140209173`. `0x140207080`, `0x140207120`, `0x1402b5b30`,
  and `0x1402b5b00` were not entered.
  A decision above the limit omits its strategy floats and still
  writes every child. A chance above the limit writes child count
  1 and child 0 only, with no `0x60`. A chance on the limit writes
  child 0 and the `0x60` raw block. A chance below the limit writes
  every child and that same block. The root `0x2970` is the two
  range planes and the `0x3c` stays zero. `no_compress` and
  `drop_locks` do not change this limit. `no_compress` clears
  `r15d` (`xorl %r15d, %r15d` at `0x1400f62ff`), which is `r12d`
  of the walk. `drop_locks` sets `r14d` to 1 (`0x1400f6122`).
  `ecx = r14d xor 1` is stored at `0x14033d6e0` (`0x1400f63df`,
  `0x140071150`) and restored to 1 afterwards (`0x1400f63fe`).
  A limit above 4 jumps over the load of that dword
  (`cmpl $4` / `jg` at `0x140071610`). `full` with and without
  `drop_locks` is the same file. `load_tree`
  rebuilds from the session pot, stack, ranges, and bet sizes plus the file's
  board, and refuses the file when that shape differs. It then writes the
  saved average into `strat_sum`: the stored `n - 1` rows and
  `max(0, 1 - sum)` on the last. That is the flag-0 layout. It does not
  restore a DCFR sum or a v4 anchor.
  A save older than 2.1 with `fast` is code `0xf`. An unknown magic is `0xe`.
  A newer-than-3.10 header is `0xd`. `deactivate` was not opened.
  `clear_cache` refuses a running solver and a missing tree, then replies ok.
  The incomplete-tree sentence is the walk that returns 0; hiros trees are
  built whole. The cache walk only clears flag bits this tree does not keep.
  `load_all_nodes` has the same two refusals. Its body calls the partial-save
  loader only when a chance node's byte `+0x1b` bit 2 is set. That loader did
  not decompile cleanly, and hiros never sets the bit. [assembly]
- `show_evals` takes one board token. Length 6, 8, or 10 with ranks
  `AKQJT98765432` and suits `shdc`, no repeated card, prints nothing (the end
  string only). Anything else, including a missing token, is
  `incorrect or missing argument` and aborts the script. There is no eval
  printer on that path. [ghidra]
- `show_bet_sizes` needs a tree and does not look at the solver state. It
  prints `%d` of the largest number of bet or raise children on one heads-up
  decision. A child counts when the player who is behind puts in more than the
  other; equal investments count either direction. A call, a check, and a fold
  do not. A chance node follows its first runout. The multiway count
  (`sub_1400598b0`) is a different walk. [assembly]
- `estimate_tree` needs the built tree (`je` to the missing-tree label). It
  does not look at the solver state and ignores further tokens. A street byte
  above 2 takes `sub_1400279c0`: the type-4 root (`0x2a40` with its one child
  and the fixed `0x2970` blob) plus each later node's `sub_14013d4a0` size.
  The flag is the tree's algorithm bits (`0x80000000` for auto and v4_small).
  `small_strats on` sets bit `0x2000` and the sum is shifted right by 1;
  `auto` clears that bit when the street byte is not 0. The print is
  `(bytes + 0x9600000) >> 20` as `estimated tree size: %llu MB`. Street 0..2
  calls `sub_140028c60`, which is not used for these postflop trees. [assembly]
- `rangelen` needs a tree (`je` to the missing-tree label) and one path token.
  A missing token is `incorrect or missing argument`. The path parser's `-1`
  (`sub_14002f7d0`, more than 127 colons, a token longer than 15 bytes, or a
  token that matches no child label) is `incorrect path`. The walk
  (`sub_14002df60`) returning null is the same missing-tree error. The first
  character must be `r` and the next token must be the type-4 child's label
  `0`; the rest of the first token is not compared. The print is `range_len: %d`
  of the ushort at `+0x2a`, then the end string only. Chance nodes are 1326.
  A 5-card decision or terminal is 1081 and any shorter board is 1326. Street
  0 would force 169, which these trees do not build. The solver state and
  further tokens are ignored. [assembly]
- `show_active_players` uses the same tree, token, and path checks as
  `rangelen`, including a null node reporting `missing/incorrect tree`. It
  prints `%d` of each bit of the ushort at `+0x2c`, once per the byte at
  `+0x27`, then a newline and no `ok!`. `sub_1400523c0` sets that byte to 2
  and the ushort to 0, and the node builders that were read store the same,
  so the line is `00`. [assembly]
- `show_icm_mult` needs a tree and then prints `OOP ICM mult is %.6f` and
  `IP ICM mult is %.6f`, then `ok!`. Both walks return 1 unless the reached
  terminal has byte `+0x19` bit `0x10` set and the two chip shorts match, in
  which case the multiplier is `(payload[0 or 1] - payload[2 or 3]) /
  (packed + oop + ip)`. hiros terminals leave that flag clear, so both lines
  are `1.000000`. [assembly]
- `set_rake` reads two finite floats. The first is the multiplier (`xmm1`) and
  the second is the cap (`xmm2`), loaded at `0x1400fe5b0` before `set_rake_walk`.
  A missing tree is `missing/incorrect tree`. The incomplete and compressed
  checks run only when `sub_1400c1b50` returns 0; a built hiros tree takes that
  arm and is neither, so those errors do not fire. A running solver is refused.
  A bad float is `incorrect or missing argument`. Further tokens are ignored.
  On a type-3 terminal the write is
  `min((2 * min(uint16 +0x2e, uint16 +0x30) + packed) * multiplier, cap)`, with
  `packed` the int `(uint16 at +0x38 << 16) | uint16 at +0x32`. The three
  payload floats are `ip + packed - rake`, `oop + packed - rake`, and that
  second value again. A preflop terminal (`street == 0`) whose two chip shorts
  differ is left alone. Either float being zero clears flag `0x200` and still
  runs the min. The flop-chance arm (`type == 2`, street byte 3) is the same
  walk over a thread's slice of children (`0x140032ab0` calls `set_rake_walk`).
  `sub_1400be900` zeros the rake globals before the dispatcher stores the new
  pair. `sub_140043c80` and `sub_14002f240` clear cache flags hiros does not
  keep. hiros subtracts that rake from the winner's showdown and fold payoff
  (a tie loses half). `set_rake 0.25 10` on KK vs QQ, pot 100, check-check,
  moves OOP from 100 to 90. [assembly]
- `lock_node` sets node-flag bit 1 and clears bit `0x80` (`andb $0x7f` then
  `orq $1` at `0x1400fcfa7`). `unlock_node` clears bits 1 and `0x80`
  (`andq $-0x82` at `0x1400fd1c5`). Both need a tree, refuse a running solver,
  and take one path. A missing path is `incorrect or missing argument`. The
  path parser's `-1` is `incorrect path`. A null node or a type byte above 1
  is `incorrect node`. A built hiros tree is not the loaded-save identity, so
  the edit-record arm does not run, and the isomorphic-hands log does not
  fire (`sub_1400505d0` returns 0 unless the tree is type 4). `sub_14013ed30`
  returns when flag bits 0 and 7 are both clear, or when `*(node)` is
  null (`testb $-0x7f` at `0x14013ed34`). Bit `0x40000000` then jumps to
  `0x140196810`, and bit `0x80000000` jumps to `0x140185e90`. A set bit
  0 passes a null second argument, which takes `0x140196a98`. The walk
  `0x14032b550` does not call it. DCFR still plays the
  regret-match of the frozen regrets and does not write `regrets` or
  `strat_sum` on a locked decision. [assembly]
- `lock_line` and `unlock_line` use the same gates. `sub_140041d30` returning
  0 is `the line doesn't exist on every runout`. Otherwise `sub_140041bd0`
  walks the child-index list: a chance node fans out to every runout and
  skips the card slot (a `?` or a card name), and the node where the list
  ends gets bit 1 set or bits 1 and `0x80` cleared. The end has to be a
  decision. `unlock_line` does not call `sub_14013ed30`. [ghidra]
- `lock_up_to` takes `preflop` (0), `flop` (3), `turn` (4), or `river` (5).
  Anything else is `incorrect or missing argument`. `sub_1400319c0` locks
  each decision whose street byte is at most that value and does not descend
  past a higher street. A postflop root has street 3, so `preflop` locks
  nothing. [ghidra]
- `unlock_all` clears bit 1 and bit `0x80` on every node (`sub_1400311f0`
  twice) and replies ok. No path. A running solver is refused. [ghidra]
- `set_incentives_node` copies one finite float per action onto the node and
  sets flag `0x4000000` (byte `+0x1b` bit `0x4`). Fewer floats than actions,
  or a non-finite float inside that count, is `incorrect or missing argument`.
  A 17th value is `too many values: a node has at most 16 actions`. Values
  past the action count and before 17 are consumed and not stored.
  `set_incentives_line` checks the line first, then writes that same list on
  every runout (`sub_14003f600` stores them at payload `+0x530`).
  `show_incentives` prints `"%f "` per action and a newline, or
  `Incentives are not used in this node!` when the bit is clear. It does not
  check the solver. `clear_incentives` clears the bit on every node. The
  solver read of those floats was not in the dispatcher, so the stored
  numbers do not change DCFR. [ghidra]
- `mark_node` ORs `0x20000` into the flags at node `+0x18` (arm at `0x1400f73a2`) after the
  path resolves. No tree is `missing/incorrect tree`. A missing token is
  `incorrect or missing argument`. The parser's `-1` is `incorrect path`.
  A lookup that returns null is `missing/incorrect tree` again, not
  `incorrect path`. A running solver is refused only after that lookup.
  The bit is stored on whatever node comes back, including a terminal.
  No named function tests that bit, so DCFR does not read it. [assembly]
- `undo_edit` has no running check. A null lookup or a node whose type
  fails `sub_14002df30` (heads-up type byte `>= 2`: chance and terminals)
  is `incorrect node`. A decision then calls `sub_1400bf8d0`, which returns
  0 unless this tree is the loaded save in `DAT_140479890`. A built tree
  prints `the node has no edit` and aborts. The restore at `sub_1401e7130`
  is not reached. [assembly]
- `check_twins` refuses a missing tree, then a running solver, then a
  multiway tree (`walks heads-up trees only (this is a multiway tree)`).
  hiros is never multiway. No token, or the token `list`, calls
  `check_twins`. Any other token is `incorrect or missing argument` before
  that call. The function returns 1 immediately when the root type byte is
  not 4, and the dispatcher turns that into `missing/incorrect tree`.
  The twin report is not printed. [assembly]
- `add_all_flops` prints `ERROR: no flop subset available` and takes the
  script-abort epilogue when the subset count is 0. The command name is
  not in that string. A non-empty subset refuses a running solver even
  with no tree, then jumps to `missing/incorrect tree` when the tree is
  missing or its street byte is not 0. The flop-add calls
  (`sub_140058f90`, `sub_14000a050`, `sub_140058d70`) run only on a preflop
  tree. A hiros board is 3 to 5 cards, so that arm does not run. [ghidra]
- `show_folded_ranges` requires the token `tree`. Anything else, including
  a missing token, is `incorrect or missing argument`. No tree is
  `missing/incorrect tree`. There is no running check. It prints `%d\n` of
  the popcount of `DAT_1403a6a18` and, for each set bit in `0..8`, a range
  line. That mask lives in `.bss` and the writers are on the save path, so
  a built tree prints `0` and the range loops print nothing. [assembly]
- `show_all_freqs` takes `global` or `local`, then an optional `pp`.
  No tree jumps to `0x1400f305a` (`missing/incorrect tree`) before the
  token is read (`0x1401001eb`). A missing mode, a second token other than
  `pp`, or a mode other than those two jumps to `0x1400f30c7`
  (`incorrect or missing argument`). Further tokens are not read. The
  running check at `0x14010029c` fires only when the street byte is 0, so
  a flop, turn, or river still prints while `solver_state` is 1. The
  partial-load bit `0x10000000` is clear on a built tree. The walk is the
  line dictionary: every decision and every terminal, children from the
  last index down to 0, and a chance is not a line. Crossing one follows
  only its first child and the path gains `:?` (`DAT_14035710a`). A step
  whose child shorts move like a bet is `:b%d` of the larger of `+0x2e`
  and `+0x30` (invested since the root, so a turn bet keeps the flop
  chips). Equal shorts are `:c`. An unequal type-3 child is `:f`. The
  root path is empty. Both modes divide a zero weight by a zero weight.
  The formats are ` - %.9g\n` and ` - %.3f%%\n`, and that quotient is the
  quiet NaN the CRT prints as `nan`. There is no `ok!`. `calc_line_freq`
  and `calc_global_freq` are not that quotient. [assembly]
- `show_categories`, `show_cats`, and `show_cats_pp` share one board scan.
  A missing token, a length other than 6, 8, or 10, a character outside
  `AKQJT98765432` + `shdc`, or a repeated card is `incorrect or missing
  argument` (`0x1400ff991` / `0x1400ff99e`, and the same gate on the other
  two commands, all jump to `0x1400f30c7`). No tree check and no running
  check. Only the first token is read. There is no `ok!`.
  The rank-mask tables in `sub_140019b30` pack at most five ranks,
  highest rank in the highest nibble. Straights are
  `0x4000000 | top << 16`, first writer wins, wheel `0x4030000` only into
  a still-empty slot. Category is `eval >> 24 & 0xf` (`sub_1401edb70`).
  A 5-card one pair keeps three kickers (`pack << 4`). A 6-card one pair
  at `0x1400193c1` is `pack & ~0xf` with no shift. A 6-card trips arm
  shifts the kicker pack by 4 and clears the low byte (`0x1400193fb`).
  A 6-card 3+3 full house is `pack << 12 | 0x6000000` (`0x14001941a`):
  the higher trip is at nibble 16, not clear. The 7-card one pair at
  `0x140018e00` is an arithmetic `>> 4` then `& ~0xf`. The 7-card
  three-pair arm at `0x1400190c0` does `bts` of the lowest pair into the
  singleton and shifts the result by 8, so nibble 16 is the highest pair.
  A flop of three distinct ranks is `pack << 8` (`sub_140019910`), so
  nibble 16 is the top rank. Hand length 3/4/5 calls the 5/6/7-card eval.
  A blocked combo stores eval 0 and classifier −1 (`0x1400bd...` store
  `0xffffffff`). `show_categories` prints classifier/100 (`%d `, so −1
  prints 0) then the draw id. A river draw line is the memset zeros,
  blocked combos included. `show_cats` always prints `%u ` evals first
  (`0x1400ff7bd`). Flop and turn then print the raw classifier, including
  −1, and draw-info bytes 0, 3, 2, 1. The /100 values on that arm are
  computed and not printed. A river prints classifier/100 as the second
  line. The pair index is
  `2 * (board ranks strictly above the selected rank) + 1` when that rank
  is on the board. The higher hole card is selected when its rank is on
  the board; otherwise the other card. Index 0/1/2/3/4-or-5/else stores
  900/700/600/500/400/300. That switch is case 1 only when the board
  category is not 1, and case 2 when the board is paired or the two pair
  outranks the board. Pocket queens on KQ7 are a set (1200), because
  case 3 runs before the pair index. `Qs2c` on that board is 500.
  `top_pair_tp` (800) is never stored. A winning kicker nibble of 12 is
  `ace_high`, 11 is `king_high`, anything else is `nothing`. Draw ids:
  river zeros; eval 0 stores −1; else straight outs and flush-or-better
  outs select 0, 5, 6, or `outs/3+2`. A backdoor with no other out is 2
  when the hole cards share a suit and 1 otherwise. One-card flop
  extensions are 6-card evals against threshold 0. A turn extension is a
  7-card eval that must beat the river board. `show_cats_pp` calls
  `sub_1401ebe00` with edx cleared (`0x1400ff668`) and r8 loaded from
  `DAT_140345fe8`, whose file qword is 0, so `sub_1401e9270` returns
  immediately. The header is raw card names with a trailing space on
  every street. Each combo is `%s - %-9s - %-2d` then
  ` %-2d %-2d %-2d\n` (hand, category name at id/100, draw bytes 0, 3, 2, 1).
  [assembly]
- `reset_buckets` (`0x1400f3af4`) checks the running flag, calls the lazy
  allocator `0x140150ae0` (calloc of `0x35B2E4` bytes named `buckets` into
  `0x1404d67b0` when that pointer is still 0), then `0x140150c30` which
  memsets those bytes to 0, then `reply_ok`. No token is read. Nothing
  ported reads the buffer, so hiros keeps the running check and the `ok!`
  and does not allocate it. [assembly]
- `set_buckets` (`0x1400f4170`) checks the running flag before the token.
  One board token goes through `0x14003c2f0`. A null token, a length other
  than 6, 8, or 10, a pair that is not a card, or a repeated card byte is
  `incorrect or missing argument`. A parsed flop or turn (count byte not 5)
  is the same argument error. A 5-card board calls `0x140007d10`, which
  returns 0 while the bucket-file qword `0x140389708` is null, and the
  reply is `missing/incorrect tree`. Further tokens are not read. The
  1326 shorts and `0x140150b20` are not reached. The lazy `buckets`
  allocation is the same buffer `reset_buckets` already does not keep.
  [assembly]
- `set_display_iso` (`0x1400f2e52`) accepts one to four of `sh sd sc hd hc dc`
  as ints 1..6 and would `reply_ok`. A null tree jumps to `0x1400f305a`.
  A null token jumps to `0x1400f30c7`. `rbx == 4` jumps to `0x1400f2b6f`.
  The validator builds the `0x29b0` object at `0x140345fe8`. `rdi` is
  `*(tree+8)` (`movq` at `0x1400f2e79`) with no null test. The copy is
  `movl %edx, 0x14(%rdi,%r8,4)` at `0x1400f3100` and the count is
  `movl %esi, 0x24(%rdi)` at `0x1400f310e`. A new node leaves that
  pointer null (`0x1400523c0` zeros the first 16 bytes and this command
  does not allocate it), so the store faults before `reply_ok`. The
  rejects and that fault are installed. A token is matched on its first
  two bytes (`%2s`), a fifth token is too many only after four matches,
  and a repeat of a valid name still returns 0 from `0x1400c3760` and
  faults the same way. There is no running check and no `ok!`.
  Tests: `session::tests::set_display_iso_rejects_before_the_null_store`,
  `session::tests::set_display_iso_faults_on_the_null_tree_object`,
  `session::tests::set_display_iso_duplicate_suits_fault_the_same_way`. [assembly]
- `clear_added_blocks` (`0x1401006c5`) rejects one extra token with
  `This command doesn't accept as many arguments` and otherwise calls
  `0x1401a2870`, which frees each `0x50`-byte record (name at +0, child
  pointers at +8, count at +0x48) and stores 0 into `0x1404d9444`. A count
  that is already `<= 0` still stores 0. No tree check and no running check.
  `show_added_blocks` (`0x14010077d`) uses the same extra-token reject, then
  `0x1401a27d0`. A count `<= 0` returns without printing and without `ok!`.
  Otherwise each record is `printf("%s")` (`0x14036146b`), then
  `printf(" %s")` (`0x1403619c5`) per child, then `putchar('\n')`. The list
  starts empty. [assembly]
- `add_block` (`0x14010079b`) has no tree check and no running check. A
  missing name is `incorrect or missing argument`. A tenth child token is
  `This command doesn't accept as many arguments`. The name must start
  with `r:` or the error is `the pattern is a node id (r:0:...) followed
  by the action(s)`. Length above 1023 is `the pattern is too long`. The
  text after the first colon must not be empty, exactly `?`, or a
  two-letter card, or the error is `the pattern ends with the action to
  block: ...`. The child count must be at most `min(exact ? segments, 8)`
  or the error is `one card list per ? in the pattern (%d given, the
  pattern has %d)`. Nine children reach that check. Each child is `*` or
  an even run of `AKQJT98765432` + `shdc` cards; a repeat is kept. A
  failure there is `not a card list (cards like 5d5s7h, or *): %s`.
  Success appends the original name and the original child tokens and
  replies `add_block ok!`. The card masks built beside that check are
  stack locals and are not part of the record. [assembly]
- `free_schematic_tree` (`0x14035ca51`) and `clear_lines` (`0x14035ca65`)
  share `0x1400f6a39`: running check, free the saved postflop tree
  `0x140340210` when it is nonzero (`0x140054780`), store 0, then the same
  added-block free as `clear_added_blocks`, then `reply_ok` with the command
  name that matched. Extra tokens are not read. `clear_preflop_lines` is the
  next body and frees `0x140340218` instead. It does not free the added-block
  list. [assembly]
- `build_tree` (`0x1400f47e0`, string `0x14035c2d0`) loads `0x140340210`.
  Null, or a board count byte of 0, is `missing/incorrect tree`. A running
  solver is the usual running error. A street that differs from the board
  count is the other-street sentence above. `+0x2e`, `+0x30`, and `+0x32`
  must match the three `set_pot` ushorts, or the reply is `the lines were
  added for another set_pot: clear_lines and add them again` (`0x14035c338`).
  An empty range is `OOP's range is empty` (`0x14035baaa`) or `IP's range is
  empty` (`0x14035babf`). `0x1400be5d0` skips a combo when either dword at
  `0x140337c80` or `0x140339140` is a board card; those two tables are the
  combo's cards in show order, and the first pair is `2c`,`2d`. Test
  `build_tree_empty_on_board_uses_pios_sentence`. `ranges_match_class` (`0x14003c760`) is called at
  `0x1400f4a14` with the OOP row in `rcx` and the IP row in `rdx`. Return 0
  zeros the qword at `0x140346058` and the dword at `0x140346060`
  (`movq` at `0x1400f4a23`) and falls through, so the isomorphism ints the
  build then reads are 0. Return 1 leaves those dwords. Before that call, the
  optional token at `0x1400f4936` is `mem_pessimistic` (`0x14035c381`) or
  `mem_ignore` (`0x14035c398`). Anything else is `0x1400f30c7`, which clears
  `ebx` and jumps to `0x1400f2b07` (`incorrect or missing argument`). A null
  token (`0x1400f5025`) copies the live board into `rbp-0x64bf0` and leaves
  `ebx` at 0. `mem_pessimistic` (`0x1400f5058`) sets `ebx` to 1 and calls
  `parse_board` with `rcx = rbp-0x64bf0` and `rdx` at `Ks7h2d`
  (`0x14035c391`). The return is ignored. `mem_ignore` sets `ebx` to 2 and
  leaves that stack record at the zeros stored at `0x1400f4801`. All three
  jump to `0x1400f4980`. There `id - 1` unsigned `<= 1` (`original_pio` or
  `pio_cfr`) skips to `added_block_count`. Any other id calls `0x14003c280`
  on a copy of `0x140346070` at `rbp-0x50070`, with `edx` the `small_strats`
  dword and `rcx` the live board at `rbp-0x928b0`. Byte `+5` of that record
  is the board count, which this path already rejected when it is 0, so
  `edx` 0 and `edx` 2 clear bit `0x2000` on the copy and `edx` 1 sets it.
  `testb $0x20` of byte 1 of the copy (`0x1400f49d4`) jumps to `0x1400f5044`
  when the bit is set: `reply_error` of `small_strats is not supported with v4 algorithms; use small_strats off or set_algorithm pio_cfr/original_pio`
  (`0x14035c3a8`) and `jmp 0x1400f26d8`. The copy is not written back.
  The listing from `0x1400f4a4d` selects the clone.
  `0x14003c280` runs again, with `r8` the address of `0x140346070`, so this
  call writes the live flag. The board count is still nonzero, so
  `small_strats` 0 and 2 clear bit `0x2000` and 1 sets it. Only ids 1 and 2
  reach that call with `small_strats` 1. `ignore_mem_check` (`0x14035c038`, match at
`0x1400f3a71`) stores that dword: `on` writes 1 (`0x1400f5342`) and
`off` writes 0 (`0x1400f450b`). A zero dword at `0x140346064` together
  with `ebx != 2` (`jne` at `0x1400f4a72`) enters `0x1400f4bc9`. `ebx` is 2
  only for `mem_ignore`. A missing token and `mem_pessimistic` take that arm.
  The other arm loads the algorithm id at `0x1403460a0`, sets `esi`
  to `0x80000000`, and, when `id - 1` is unsigned at most 2,
  replaces `esi` with the qword at `0x14035ee80 + 8 * (id - 1)`.
  Those three qwords are `0x1000000`, `0x8000`, and `0x40000000`.
  Both arms call `available_physical_memory`, save it at
  `rbp-0x95ed8`, call `0x1402c6d00` (not entered), save that `eax`
  in `r15d`, and call `added_block_count`. The function also leaves
  the count at `0x1404d9444`. The `eax` stored at `rbp-0x95ee0` is
  what the select tests. Signed `> 0` at `0x1400f4ab7` joins
  `0x1400f4bf5`. Signed `<= 0` stays at `0x1400f4abd`. The second
  entry repeats the three calls, clears `r10d`, and `jle` at
  `0x1400f4bed` goes to `0x1400f4cfe` when the count is `<= 0`.
  A positive count there clears `esi` and falls into `0x1400f4bf5`.
  `0x1400f4abd` calls `alloc_node` with type 4, the `set_pot`
  ushorts at `0x1403401d8`, and the live board at `0x1403401a0`.
  It stores the node at `[rdi+8]` and the ushort at `rdi+0x29e0`
  into `0x140479940`, then `alloc_node_payload`, `0x14013cb70`
  with OOP `0x14033d830` and IP `0x14033ece8`, `0x140002030` on
  `node+0x20` with `r8d = 1`, `clone_schematic_node` with
  `rdx = [rdi+0x29f0]`, `apply_board`, `sort_tree_actions`, and
  `0x140054e50`. That call's `edx` is the dword at
  `0x140346058 + 4 * (byte[rdi+0x2985] - 3)` and its `r8` is
  `rsi | qword[0x140346070]`. It stores 0 through `0x140370340`
  before the call and again after. It then loads `current_tree`,
  ORs `0x40` into `[node+0x18]`, and stores 0 at `[[node+8]+4]`.
  `esi & 0x8000` calls `0x14003ecd0`. Otherwise `esi & 0x40000000`
  calls `0x140198010`. Otherwise `rsi == 0x1000000` skips
  `0x140188170`, and any other `rsi` calls it. All three join
  `reply_ok` and `jmp 0x1400f26f1`. `alloc_node` copies that live
  board, and `set_board` leaves 3, 4, or 5 cards, so this root is
  not street 0. `0x1400f4bf5` reads `r14d` from
  `0x140346058 + 4 * (byte[0x1403401a5] - 3)`, calls `alloc_node`
  the same way, and stores the node at `current_tree` and the
  ushort at `0x140340200` into `0x140479940`. The same payload,
  range, and `0x140002030` calls follow. `clone_schematic_node`
  takes `rdx = 0x140340210`. `apply_board` and `sort_tree_actions`
  follow. `add_block` (`0x1401a28f0`) is called with that node,
  `edx = r14d`, `r8 = qword[0x140345fe8]`, `r9d = 0`, the stack
  buffer at `rbp-0x50070`, and length `0x960`. Nonzero `eax`
  jumps to `0x1400f4ee7`: `free_node` on `current_tree`, then 0
  at `0x140479940`, at `current_tree`, and through `0x140370560`,
  then `reply_error` with `rdx` equal to that stack buffer, and
  `jmp 0x1400f26d8`. Zero `eax` calls `0x1401a2c10` with
  `r8 = 0x80000000 | qword[0x140346070]` and `edx = r14d`, and
  saves `rax` in `r10`. A nonzero `rsi` jumps to `0x1400f4e07`.
  A zero `rsi` falls into `0x1400f4cfe`. The first site's `jg`
  does not clear `esi`. Each flag it can hold there is nonzero,
  so a positive count on that site reaches `0x1400f4e07` and does
  not take the memory compare. `0x1400f4cfe` sets
  `rsi = (sign_extend(r15d) + 0x46) << 21` and clears `r14d`.
  `testl $0xfffffffb` of the algorithm id jumps to `0x1400f4f95`
  when the id is 0 or 4. Id 3 jumps to `0x1400f4f1e`, id 1 to
  `0x1400f4e6e`, and id 2 to `0x1400f4d8c`. Any other id reaches
  `0x1400f4d3f`. A count `> 0` there calls `free_node` on
  `current_tree` and stores 0 at `current_tree`, at `0x140479940`,
  and through `0x140370560`. `rdi` was cleared before that call,
  so the stored qword is 0. It then calls `0x1401e8fe0` with
  `rcx = r12`, `rdx = 0`, `r8` the saved available-memory qword,
  and `r9` the shifted `rsi`, and jumps to `0x1400f26d8`.
  `0x1401e8fe0` prints
  `ERROR: %s not enough memory; needed: %llu MB; available: %llu MB; tree: %llu MB; margin: %llu MB`
  (`0x1403649c8`) through `printf_stdout` and returns. The
  `%s` is the incoming `rcx`. `needed` is the unsigned
  `(rdx + r9) >> 20`, `available` is `r8 >> 20`, `tree` is
  `rdx >> 20`, and `margin` is `r9 >> 20`. This caller passes
  `rcx = r12`, `r8` as the saved available-memory qword, and
  `r9` as the shifted `rsi`. On ids 1, 2, and 3 a failing
  compare leaves `rdx` equal to the `0x140028d70` return. On
  ids 0 and 4 it leaves `rdx` at 0, or at `estimate - r10`
  when `r10` was unsigned-below the estimate. Any other id
  leaves `rdx` at 0. The caller then jumps to `0x1400f26d8`.
  Ids 1, 2, and 3 each call
  `iso_adjust_gate` and `0x140028d70` with `rcx = [rdi+0x29f0]`,
  the two range rows, the stack board at `rbp-0x928b0` filled from
  `rbp-0x64bf0` and `rbp-0x64bec`, the gate's `eax` as the sixth
  argument, and the flag qword at `0x140346070` ORed with
  `0x1000000`, `0x8000`, or `0x40000000`. The sum compared with
  available memory is that return plus the shifted `rsi`. Unsigned
  below jumps to the next id compare. The id is unchanged, so the
  later compares miss and the path is the `0x1401e8fe0` call.
  A passing compare sets `esi` to that same flag and joins
  `0x1400f4dfa`: count `<= 0` goes to `0x1400f4abd`, and count
  `> 0` falls into `0x1400f4e07`. Ids 0 and 4 call the same two
  functions with the flag OR `0x80000000`. `r14` becomes
  `estimate - r10` when `r10` is unsigned-below the estimate, and
  stays 0 otherwise. The sum compared with available memory is
  `r14 + rsi`. The below edge joins the id-3 compare and then the
  same call. A passing compare sets `esi` to `0x80000000` and
  joins `0x1400f4dfa`. `r10` on this edge is the `0x1401a2c10`
  return when the second entry had a positive count, and 0 when
  that entry's count was `<= 0`. `0x1400f4e07` calls `0x140054e50`
  on `current_tree` with `edx` from
  `0x140346058 + 4 * (board_count - 3)`,
  `r8 = rsi | qword[0x140346070]`, and a 1 stored through
  `0x140370340`. It then stores 0 there and calls `0x1401a3080`.
  A zero return joins `0x1400f4b80`. A nonzero return ORs `0x8`
  into `[current_tree+0x18]` and joins the same address. That
  join ORs `0x40` and takes the `esi` tests above, then
  `reply_ok`. `0x1401a2c10` takes `current_tree` in `rcx`,
  `edx = r14d`, and `r8 = 0x80000000 | qword[0x140346070]`.
  A type byte of 3, a null child pointer, or a zero child
  count returns 0. Any other node sums `0x14019b2c0`
  (`ret` `0x14019b35c` and `0x14019b539`; next function
  `0x14019b730`) over the non-null children, passing that same
  `edx` and `r8`. That callee repeats this walk and calls
  itself. Its own instructions do not store `+0x32` or `+0x38`. A type-2 node with flag bit `0x4` and byte `+0x25`
  equal to 4 does not take that sum. With incoming `edx` of
  0 it counts how many of card ids 0 through 51 make
  `board_contains_card` return 0 on the 6-byte record at
  `node+0x20`. Card 0 uses `sete` after `testl`. Cards 1
  through 51 use `adcl` after `cmpl $1`, which adds one
  when the return is unsigned-below 1. The loop at
  `0x1401a2d40` walks those ids in groups of seven and
  leaves when `r13d` becomes `0x34`. Both that count and
  the nonzero-`edx` count exit at `0x1401a2e59`: `rcx` is
  child 0, `rdx` is the incoming `r8`, and the return is
  `edi` times the return of `0x14019ab80`. Nonzero `edx` is the `jne` at
  `0x1401a2cd1`. It zeros `edi` and calls `0x140120bf0`
  with `rcx = rsp+0x40` and `rdx = rsp+0x20`, the same
  6-byte record copied at `0x1401a2cbc`. That callee writes
  the four 16-byte suit records already described, starting
  at `rcx`. The compared dword is the low dword of record
  `suit`, at `rsp+0x40 + 16*suit`. `0x1400ba660` is
  `card_suit`. For an id in `0..51` the suit is `id & 3`.
  A card is counted only when `board_contains_card` returns
  0 and that dword is not `-1`, the same predicate
  `collect_missing_cards` uses on its own block. It then
  tests card ids 0 through 51. A
  nonzero `board_contains_card` return skips the id. A
  zero return calls `card_suit` with `ecx` equal to
  that id, and `edi` increases by one when the dword at
  `rsp+0x40 + (eax << 4)` is not `-1`. Ids 0 and 1 are
  the two calls before `movl $2, %r13d`. The loop at
  `0x1401a2f20` tests five ids per pass. `cmpl $0x30, %esi`
  at `0x1401a306c` leaves after the pass whose second id
  is 48, which tests ids 47 through 51. `0x14019ab80`
  returns `r15`. A type byte above 1 that is 3, a null
  child pointer, or a zero child count returns immediately,
  so `r15` is 0 unless the type-at-most-1 arm already
  stored a value. A type at most 1 copies 0x40 bytes of
  the node, ORs this call's second argument into offset
  `0xd8` of the copy, calls `0x14013d2d0`, keeps
  that return in `r15`, and joins the type-3 test. A child
  whose type is at most 1 does the same copy and the same
  OR of this frame's saved second argument, and keeps the
  return in `r14`. The sibling step at `0x14019b176` adds
  `r14` into `r15`. One deeper level calls `0x14019ab80`
  again with `rdx` equal to the running `r15`, then adds
  `rax` into `rbx` at `0x14019ae67`. That nested second
  argument is the running sum, not the original `r8`.
  `0x14013d2d0` reads only its pointer. A child count of
  at most 1 returns 0. Flag bit 33 returns the u16 at
  `+0x3e`. Type 4 returns `0xa5c` times 2 when bit 13 is
  set and times 4 when it is clear, so `0x14b8` or
  `0x2970`. Type `0x0c` uses `u8[+0x27] * 0xa9` in place of
  `0xa5c` and the same 2 or 4. Type 2, type 3, and every
  other type above 4 except `0x0c` return 0. Type 0 or 1
  with bits 15, 30, and 31 clear returns `4 * (n - 1) * w`
  when bit 13 is clear. Bit 13 set returns twice the
  16-byte round-up of that 32-bit product, and 32 when the
  product is 0. Bit 15 set and bit 13 clear returns
  `4 * (2 * n - 1) * w` from the low 32 bits of `n * w`.
  Bit 15 set and bit 13 set returns twice the adjusted sum
  at `0x14013d3ea`; that closed form was not reduced.
  Bit 30 calls `0x140197ff0` with the width in `rcx` and
  the count in `rdx`, then multiplies the sign-extended
  `eax` by 2 or 4 from bit 13 reloaded at `+0x18`. That
  callee returns the low 32 bits of `width * (3 * n - 2)`
  when signed `n >= 2`, and 0 otherwise. The `ret` is
  `0x140198009`. Bit 31 does the same multiply through
  `0x140188120`, whose `ret` is `0x140188166`. Signed
  `n <= 1` returns 0. Otherwise the return is the
  `v4_small_count` already stated for flag `0x80000000`.
  Neither callee stores. The recorded body of `0x14019ab80`
  writes a copy of the node and the return. It was not re-read
  this stretch for a live store of `+0x32` or `+0x38`. The
  caller's `edi` still multiplies this return. The `jmp` at `0x1401a3075` is that
  shared multiply. The return is the `r10` the id 0 and 4
  compare already uses. `0x1401a3080` takes `current_tree`
  in `rcx`. The dword at the pointer stored at `0x140370560`
  selects the return: 0 returns 0, and the caller then does
  not set flag bit `0x8`. A nonzero dword walks the node.
  Type 3 and type 2 with flag bit `0x4` return 0. A null
  child pointer on the other types returns 0. A zero child
  count returns the accumulator, which is 0 unless the type
  0 or 1 arm has set it to 1. The other types add the
  32-bit return of `0x14019c7c0` (`ret` `0x14019cc2a`; next
  function `0x14019d060`) over each non-null child. That callee
  repeats the walk for a fixed depth and calls itself at the
  deepest child. Its own instructions do not store `+0x32` or
  `+0x38`. Type 0 or 1 with a non-null `[node+8]` whose uint16
  at `+0x52e` is nonzero calls `0x140186200` with `ecx = 0`
  and `rdx` the node, then joins that walk with the accumulator
  already 1. `0x14019c7c0` does the same call on that kind of
  node. `0x140186200` is `v4_small_equal`. Its stores are the
  payload writes already recorded, and the tail is `0x1401707b0`. A nonzero return ORs `0x8` into
  `[current_tree+0x18]`. Neither call is ported. [assembly]
- `remove_line` (`0x14035cb29`) requires `0x140340210`. Null is
  `missing/incorrect tree`. No chip token is the bad-arg exit. A 33rd token
  uses the same too-long sentence as `add_line`. It calls `0x1400568e0`.
  Return 0 is `Can't remove the line (it doesn't exist or is the last child)`
  (`0x14035cb38`). A nonzero return is `reply_ok`. The callee was not opened.
  [assembly]
- `force_line` (`0x14035cb8a`) requires the same pointer. Null is
  `missing/incorrect tree`. It calls `0x140056d90` even when no chip token
  was present. Return 0 is `Specified line doesn't exists.` (`0x14035cb98`).
  A nonzero return is `reply_ok`. The callee was not opened. [assembly]
- `estimate_schematic_tree` (`0x14035cf85`, fallthrough at `0x1400f9be1`)
  is installed for the rejects and for an empty chip list, and stays out
  of help. A null `0x140340210` is `missing/incorrect tree`. A zero byte at
  `0x1403401a5` is the same sentence. A schematic street other than that
  count aborts at `0x1400f5095`. The expansion limit is the eff-stack
  ushort `0x140340200`, loaded at `0x1400f6bef` and passed as the 6th
  argument of `0x140055820`. `0x14005582c` zero-extends it. A nonzero word
  is the limit; a zero word would load the last chip, which an empty line
  never does. The first `add_line` snapshots that ushort and the three pot
  shorts (`0x1400f7364`). A later `set_pot` or `set_eff_stack` does not
  rewrite them. A stack that is not an exact integer in `0..=65535` leaves
  the limit unset and the estimate stays on `0x140028d70`.
  `0x1400552e0` compares the limit with `max(+0x2e, +0x30)`. Equal means
  the betting child is type 3 on the same street: type 4, type 0 of count
  1, type 3 of count 0. Sizes `0x2a40`, `0x70`, `0x80`. Factors are 1.
  `v` is `0x2b30` and the return is `0x802b67` on every street, including
  a two-tone flop. Pot 100 and stack 100 is this tree. Both `%llu MB`
  lines are `(bytes + 0x9600000) >> 20`, which is 158.
  Limit not equal to that max is the deep tree. Equal pots take no fold
  (`jb` at `0x14005543d`). A turn is seven nodes, type 4/0/1/2 on street 4
  and type 0/1 plus a type-3 end on street 5. `0x140027f7e` stores factor
  1 on the type-2 node. The child argument is `max(0x30, 48)`. Street-5
  nodes keep factor `0x30`. The turn arm of `0x140020750` keeps the
  quotient equal to `node_byte_size`. `v` is `0xc250` and the return is
  `0x80c348`, which prints 158. A river is four nodes on street 5. `v` is
  `0x2ba0` and the return is `0x802bd7`, also 158. Pot 0 and stack 100 is
  this tree. A flop of three ranks and three suits is ten nodes. The
  street-4 factor is 49 and the street-5 factor is 2352 on both iso rows
  (`1, 49, 2352` at `0x140357378`). `v` is `0x1d9b70` and the return is
  `0x9dc155`, so both lines are 159. Dead money does not change these.
  IP above OOP is allowed. The first `add_line` rejects IP below OOP
  (`0x1400f7323`, `set_pot: OOP has put in more than IP (OOP acts first
  postflop)`). The fold sibling at `0x140055710` is a type-3 node of
  count 0. Limit equal to the max adds that sibling and makes the betting
  child type 3: a flop or a turn returns `0x8040d2` (the count-2 node is
  `0x1540` at width `0x52e`). A river returns `0x802be7` when every range
  weight is 0, because the street-5 count-2 node takes width 0 (`0x70`).
  A dealt range on that river uses the `0x140020750` quotient. One combo
  that misses the five cards is width 1, the count-2 size grows from
  `0x70` to `0x90`, and the return is `0x802c08`. A dealt range on
  the closed turn leaves that return alone: the count-2 node is street 4. Limit above the
  max on a turn, IP above OOP, is the deep fold. The street-5 chain is
  the equal-turn chain and the count-2 node stays `0x1540`. `v` is
  `0xd730` and the return is `0x80d843`, which still prints 158. The
  same flop, three ranks and three suits, returns `0x9dd650` and prints
  159. Stack 100 and pots 50/100 is the closed fold, not this one.
  `iso_adjust_gate` (`0x1400bee40`) is 0 when the board count is at most 2
  or `ranges_match_class` returns 0. A match becomes 1 when the dword at
  `0x140346058 + 4 * (count - 3)` is nonzero. The image dwords are 1, 0, 0.
  `set_isomorphism` stores the first two, and `build_tree` zeros both when
  a range is not uniform inside its 169 classes. A zero gate on a flop
  uses `1, 49, 2352` for every texture (`movabsq` at `0x140027ec0`). A
  set gate calls `iso_runout_count` (`0x140027a50`) with the node street.
  The rows, index `street - 3`, are monotone `1, 23, 675`
  (`0x1403573b8`), two suits `1, 36, 1429` (`0x1403573a8`), three suits
  and one rank `1, 25, 744` (`0x140357398`), two ranks `1, 37, 1476`
  (`0x140357388`), and three ranks `1, 49, 2352` (`0x140357378`). Street
  3 is 1 on every row. The only texture term in the empty deep flop is
  the street-4 type-2 factor times `0x5350`. Two-tone returns `0x9980db`,
  paired `0x99d496`, trips `0x95e7d6`, monotone `0x954061`. The same
  flops with the fold sibling return `0x9995d6`, `0x99e990`, `0x95fcd1`,
  and `0x95555b`. All of them print 159. A turn or a river does not read
  the row.
  Id 2 (`0x1400fae1f`) adds
  `estimated tree size (cfr+ algorithm): %llu MB` at the same count.
  Id 1 (`0x1400fad44`) adds the pio line. `0x14003c280` sees
  `small_strats` at `0x140346078`: edx 1 sets bit `0x2000`, and the pio
  line then uses `bytes >> 1`, which is 154 for these returns.
  edx 0 on a street above 0 and edx 2 leave the bit clear.
  `0x140055820` searches the child whose pot ushort at `+0x2e + 2 * type`
  equals the chip (`0x1400558de`). A hit descends and consumes that chip.
  On pot 0 the expanded check child's ushort is 0, so `add_line 0` adds
  nothing and the return stays the empty-line value. No hit, and a count
  above 15, returns 2. Otherwise `insert_sized_child` (`0x140052ed0`)
  requires the chip to be strictly above `max(+0x2e, +0x30)`. A type-0
  parent stores a type-1 child with the chip at `+0x2e`. A type-1 parent
  stores a type-0 child with the chip at `+0x30`. The caller increments
  the count and expands that child at the same street. `add_line 100` on
  pot 0 and stack 100 adds that bet beside the check-down. The type-0
  node grows from `0x70` to `0x1540`, and the new node is `0x1540` plus
  two type-3 nodes of `0x80`. `v` is `0x1dc680` and the return is
  `0x9dec9c`, which prints 159.   The same chip on a turn, limit above the
  pot, returns `0x80ee8f`. On a river with zero ranges the street-5 count-2
  nodes take width 0, and the return is `0x802d49`. One live combo that
  misses the board makes both count-2 nodes width 1 (`0x90`); `v` grows
  by `0x40` and the return is `0x802d8a`. Five such combos are width 5
  (`0xa0`) and the return is `0x802daa`. A combo on a board card stays
  `0x802d49`. `add_line 100 200` at
  stack 200 inserts the raise under the 100 node. That node is a type 1
  with a type-2 child, a fold, and a type-0 child whose both children are
  type 3. `v` is `0x3b6150` and the return is `0xbbad51`, which prints 161.   A chip that is not
  above the max and does not match returns 5. The caller prints
  `Incorrect bet size.` and does not store that chip, so the estimate is
  the lines already linked. A later `set_eff_stack` does not rewrite a
  node that already has children. The next `add_line` expands only the
  new bet, at the live ushort. An empty line at stack 200 on pot 0, then
  `add_line 50` at stack 100, keeps the deep check and returns `0xbb821a`.
  An empty line at stack 100 on pot 100 closes the check as type 3
  (`0x802b67`). `add_line 150` after `set_eff_stack 200` leaves that type
  3 in place and returns `0x9dec2c`. Ushort 0 reloads the last chip of that call
  (`movl (%r13), %r8d` at `0x14005586b`). `add_line 100` on pot 0 then
  returns `0x9dec9c`, and `add_line 0` returns the short tree `0x802b67`.
  A chip that is not above the pot is still code 5. A nonempty block
  list scans OOP then IP (`0x1400f9c5a`). A combo on a board card is
  skipped. A weight above 0 or a NaN is live. No such OOP combo aborts
  with `OOP's range is empty`. The same for IP. A built tree is not type
  4, so the command copies `0x14035cfa0` and aborts. No tree calls
  `0x1400523c0`.
  `set_eff_stack` parses `%lld` (`0x1400f5543`). One conversion of `100.5`
  stores 100. A value outside `0..=65535` is `0x14035e288`, stores nothing,
  and aborts (`ja` at `0x1400f5566`). A failed conversion is
  `incorrect or missing argument`.
  Tests: `session::tests::estimate_schematic_tree_rejects_a_missing_schematic`,
  `session::tests::estimate_schematic_tree_prints_the_empty_flop`,
  `session::tests::estimate_schematic_tree_empty_line_returns`,
  `session::tests::estimate_schematic_tree_river_live_hist`,
  `session::tests::estimate_schematic_tree_blocks_need_a_freed_tree`,
  `session::tests::estimate_schematic_tree_blocks_call_alloc_node`,
  `session::tests::add_line_zero_stack_uses_the_last_chip`,
  `session::tests::add_line_changed_stack_keeps_each_expansion`.
  The `add_line` codes and `set_eff_stack` are
  `session::tests::lines_results_and_rebuild`.
  [assembly]
  The same command uses the null, zero-count, and other-street checks on `0x140340210`.
  `added_block_count` (`0x1401a27c0`) is the dword at `0x1404d9444`. A count
  of 0 prints two lines and no `ok!`: `estimated tree size (v4_large): %llu MB`
  (`0x14035d028`) and `estimated tree size (v4_small): %llu MB`
  (`0x14035d058`). The byte count is the return of `0x140028d70`
  (`ret` at `0x140028fab`). With
  `v = factor_b * (r15 - rbx) + factor_a * rax + r13`, the return is
  `v + floor(v / 200) + 0x800000`. The division is the `mulq` by
  `0x28f5c28f5c28f5c3` at `0x140028f99`. On a street of at most 4, `r15`
  is `node_byte_size` of that node at width `0x52e`. `r13` is the sum of
  `0x140027b10` over the children, or 0 when a type-2 node has flag bit
  `0x2000000` set. That callee returns at `0x140027d00`. The epilogue at
  `0x140027cce` is
  `factor * (size - ptr) + max_u(factor, arg6) * adjusted + child_sum`.
  It does not add `floor(v / 200)` or `0x800000`. `size` is
  `node_byte_size` at width `0x52e` when the street is at most 4
  (`call` at `0x140027d53`). A street above 4 is the unsigned
  `floor((dot + div - 1) / div)` of `int32 [S+0]`, and `div == 0` faults.
  Each term of `dot` is `int32 [S+0x14c4+4*i]` times `node_byte_size` at
  the width in `int32 [S+8+4*i]`. `ptr` and `adjusted` are the aligned
  child-pointer size. Type 3 adds `0x30` to both (`0x140027d60`). Type 2
  leaves `ptr` and sets `adjusted` to `0x50` plus the 16-byte alignment of
  `8 * (0x34 - street) + 0x10`, or `0x50` when that product is 0. Descriptor
  byte 5 equal to 3 and a zero arg5 stores `factor` `1`, `49`, or `2352`
  for streets 3, 4, and 5. A nonzero arg5 takes `iso_runout_count` of the
  street (`call` at `0x140027da0`). Byte 5 equal to 4 stores `0x30`, then
  `1` when the street is 4. Any other byte stores 1. A type-2 node with
  bit `0x2000000` usually clears `child_sum` (`xor` at `0x140027f08`).
  The edge byte 5 == 4, street == 4, type 2, and that bit set leaves
  `child_sum` equal to `0x2000000` (`andl` at `0x140027f5f`, `jne` to
  `0x140027d39`). The zero-child fallthrough at `0x140027d39` adds the
  `r14` the call arrived with. One type-2 child is visited. Its arg6 is
  `max_u(base, (0x34 - street) * arg6)` when flag bit 2 is set or the
  child count is 1, and `base` otherwise. `base` is 1, or `0x30` when
  byte 5 is 4 and the street is not 3, or `iso_runout_count` of
  `street + 1` when byte 5 is 3 and arg5 is nonzero (`call` at
  `0x140027f3d`). A type other than 2 stores the aligned
  child-pointer size `(8 * n + 0x6f) & ~0xf` in both `rax` and `rbx`
  (`0x50` when `n` is 0), and type 3 adds `0x30` to both, so those terms
  cancel when the two factors are equal and `v` is `factor * r15 + r13`.
  Type 2 replaces `rax` with the 16-byte alignment of `8 * (52 - street)`
  plus `0x60` and leaves `rbx` as the child-pointer size. Both factors
  are 1 when the board count is neither 3 nor 4. Count 4 with a street
  other than 4 stores `0x30` in both. Count 3 with a zero sixth argument
  stores `1`, `49`, or `2352` for streets 3, 4, and 5 (`movabsq` at
  `0x140029184` and the dword `0x930`). The sixth argument is the
  return of `iso_adjust_gate` (`0x1400bee40`, `ret` at `0x1400bee90`; `call` at `0x1400fac3f`, `movl` to `0x28(%rsp)`
  at `0x1400fac78`). That function returns 0 when the board count at
  `0x1403401a5` is at most 2. A larger count calls `ranges_match_class` (`0x14003c760`) with
  the OOP range at `0x14033d830` and the IP range at `0x14033ece8`.
  A zero return stays 0. A nonzero return becomes 1 when the dword at
  `0x140346058 + 4 * (count - 3)` is nonzero. The image dwords are 1,
  0, 0 for counts 3, 4, and 5. `movq` stores at `0x1400f39e5` and
  `0x1400f4a23` write the first two, and `movl $1` at `0x1400f5342`
  writes the third, so the image is only the initial value. A nonzero
  sixth argument calls `iso_runout_count` (`0x140027a50`, `ret` at
  `0x140027b0d`). It reads the first three board bytes and `edx`. The
  name table reached through `0x1403700c0` is `As Ah Ad Ac …`, rank
  character then suit character. All three suits equal selects
  `1, 23, 675` (`0x1403573b8`). Exactly two suits equal selects
  `1, 36, 1429` (`0x1403573a8`). Three different suits with one rank
  select `1, 25, 744` (`0x140357398`), with exactly two ranks equal
  `1, 37, 1476` (`0x140357388`), and with three ranks
  `1, 49, 2352` (`0x140357378`). The index is `edx - 3`, with no
  limit. The fourth dword of each row is 0. The call at `0x140029044`
  passes the node street, so both factor slots get the street-3 entry.
  The call at `0x14002923e` still holds `street + 1` in `edx`, so the
  index is `street - 2`, and that dword is written only to `edx`.
  A street above 4 replaces
  `r15` with the quotient of the table `runout_live_hist` writes
  (`0x140020750`, `ret` at `0x140020eb7`, `call` at `0x140028dbc`).
  `rdx` and `r8` are the two `float32[1326]` rows this parent received.
  A combo counts when either float is greater than 0 or is NaN.
  Byte 5 of the board copy selects the runouts: 5 is that one board,
  4 is each free card beside the first four bytes, and 3 is each
  unordered pair beside the first three. Any other byte leaves `[r9]`
  at 0 (`movl` at `0x14002094a`) and calls `exit(1)` (`0x140021065`).
  `[r9]` is the kept-runout count and the later `divq` divisor
  (`0x140028ed6`). `[r9+4]` is how many histogram slots in `0..1326`
  are nonzero. `[r9+8+4*i]` is that slot's index and
  `[r9+0x14c4+4*i]` is its count. The index is the signed count of
  selected combos that miss the five cards, with no clamp. The
  printed integer is `(bytes + 0x9600000) >> 20`. The v4_large call ORs
  `0x40000000` into the flags at `0x140346070`. The v4_small call ORs
  `0x80000000`. Algorithm id `0x1403460a0` equal to 2 also prints
  `estimated tree size (cfr+ algorithm): %llu MB` (`0x14035d088`) with flag
  `0x8000`. Id 1 prints `estimated tree size (pio algorithm): %llu MB`
  (`0x14035d0b8`) with flag `0x1000000`, and that line uses `bytes >> 1`
  when flag bit `0x2000` is set (`testb $0x20` of `0x140346071`). Any other
  id prints no third line. Those calls are not ported.
  A nonzero block count uses the same empty-range sentences as `build_tree`.
  A combo that uses a board card is skipped. One positive weight on a live
  combo is enough; otherwise `reply_error` aborts with `OOP's range is empty`
  or `IP's range is empty`. A positive IP weight then reads `current_tree`.
  Null continues into the temporary build. A type other than 4, a type-4
  street of at most 2, flag bit `0x200000`, or a mismatch of the first three
  board bytes against `0x1403401a0`, copies
  `add_block: the estimate with queued blocks needs the tree in memory freed first (free_tree), or one on this flop with these ranges`
  (`0x14035cfa0`) and takes that abort. A type-4 tree that passes still
  aborts unless each of 1326 floats written by `0x14013b4f0` is zero exactly
  when the OOP range float is zero, and the same for the second row against
  the IP range (`je` to that string at `0x1400fc625` and `0x1400fc652`).
  The temporary build allocates a type-4 node from the live board and the
  `set_pot` ushorts, then calls `alloc_node_payload` and `0x14013cb70`.
  A null `current_tree` also calls unread `0x140002030`. A board count above
  2 calls `ranges_match_class` before the clone. The clone is
  `clone_schematic_node` of `0x140340210` into the temporary (`0x1400fc6d4`),
  then `apply_board` and `sort_tree_actions`. `0x1401a28f0` returning
  nonzero frees the temporary through `0x140053950` and aborts at
  `reply_error`. Returning zero sets bit `0x1f` on the flag qword, calls
  unread `0x1401a2c10`, frees the temporary, and joins the print sequence
  at `0x1400fac3f`. That join does not execute the OOP-range store at
  `0x1400fac38`. No instruction in this command stores the temporary as
  `current_tree`. Board count 1 or 2 takes the same clone and still frees
  the node, so this is not a street-0 root. The empty-range replies and
  the non-type-4 copy of `0x14035cfa0` are installed. The null-tree arm
  stops at `alloc_node` (`0x1400523c0`) and does not print a size.
  [assembly]
- `block_line` (`0x14035df59`) and `unblock_line` (`0x14035df64`) share the
  gate at `0x14010067a`. No tree is `missing/incorrect tree`. A running
  solver is the usual running error. The root type byte must be 4, bit
  `0x200000` of `+0x18` must be clear, and the street byte must be greater
  than 2. Anything else prints
  `not available for this tree (heads-up postflop trees)` (`0x14035df78`)
  and aborts. Path tokens are tokenized only on that success arm. A hiros
  root is the first decision, so both commands take the heads-up error
  and do not read a path. [assembly]
- `show_nuts` (`0x140101825`) needs a tree whose type byte is 4 and whose
  street byte is greater than 2. Otherwise it is `missing/incorrect tree`
  (`0x1400f305a`), before the board token and with no running check. A
  hiros root fails the type byte, so every call takes that exit. The
  later board compare and the nut printer are not reached. [assembly]
- `test16` (`0x140101cee`) ignores tokens, the tree, and the running flag.
  `0x14014a4f0` prints 65536 lines of `%.13f\n` (`0x14035ff10`). Each value
  is a float32 assembled from three BSS tables (`0x1404d4620` dwords,
  `0x1404d6620` dwords, `0x1404d6720` words). They start at 0 and no ported
  command writes them, so every line is `0.0000000000000`. There is no `ok!`.
  [assembly]
- `recover_subset` (`0x140101375`) reads no token. A null tree, or a street
  byte other than 0, is `missing/incorrect tree`. A hiros board is never
  preflop, so the copy into `0x140340220` is not reached. [assembly]
- `add_preflop_line` (`strcmp` of `0x14035cb18` at `0x1400f6b1f`) is the
  store of `0x140340218`. A 33rd chip, when the count is already `0x20`,
  is `Line is too long (maybe you inserted very small or 0% raise)`
  (`0x14035e4f0`) and script-aborts (`0x1400f6b85`). A chip that fails
  `0x1400bede0`, or a chip above `0xffff` (`jg` at `0x1400f6b79`), is
  `incorrect or missing argument`. `65535` passes that compare. No chips
  and a zero `set_eff_stack` word (`0x140340200`) is the same bad-arg
  exit (`0x1400f6c4b`). `0x1400c1f20` returning nonzero joins the
  bet-above-stack format already used by `add_line` (`0x1400f7340`).
  A null schematic zeros a 6-byte record, calls `alloc_node` with type 4
  and the `set_pot` ushorts at `0x1403401d8` (`0x1400f6ca5`), stores the
  pointer (`movq` at `0x1400f6cad`), and calls `alloc_node_payload`.
  A live pointer skips that create (`jne` at `0x1400f6c7f`). Either way
  `0x140055bb0` runs with the street argument forced to 0, the chip
  count, and the eff-stack word as the fifth argument. Return 0 is
  `reply_ok` (`0x1400f71de`). Return 4 is
  `Specified line is too long. Some actions were not included in the tree.`
  (`0x14035cad0`, `0x1400f71ca`) and joins `0x1400f26f1`, not the
  script-abort. Any other code goes through `0x14015e140`. The created
  root is street 0 because the 6-byte record is zero. This is not the
  `add_line` create, which stores `0x140340210`. [assembly]
- `build_preflop_tree` (`0x1400f58e2`) loads `0x140340218` before the
  running flag. Null is `missing/incorrect tree` (`je` at `0x1400f58ec`)
  even while the solver is running. No token is read. A live schematic
  then rejects a running solver (`cmpl $1, 0x14033d824`). The three pot
  ushorts at `+0x2e`, `+0x30`, and `+0x32` must match `0x1403401d8`.
  A mismatch is `the preflop lines were added for another set_pot:
  clear_preflop_lines and add them again` (`0x14035c640`) and
  script-aborts. Empty ranges call `0x1400be5d0` on `0x14033d830` and
  then `0x14033ece8`, each with a zeroed 6-byte board. With the count
  byte 0, `vcomiss` of 0 against each float takes `jb` at `0x1400be61e`
  when the weight is ordered-greater than 0 or unordered, and that arm
  returns 0 (`xorl` at `0x1400be77b`). A scan that finishes returns 1
  (`movl $1` at `0x1400be767`). The caller treats nonzero as empty:
  `OOP's range is empty` or `IP's range is empty`, then script-abort.
  Both returning 0 calls `0x1400c51c0` and then `ranges_match_class`
  (`0x14003c760`) with OOP at `0x14033ece8-0x14b8` and IP at
  `0x14033ece8`. Return 0 is the `Assymetric ranges!` sentence
  (`0x14035e5a0`) and script-abort. Return nonzero is the success arm
  at `0x1400f5ce5` already listed above: it replaces `current_tree`
  with a type-4 street-0 root and ends in `reply_ok`. It does not call
  the 52-card deal walks. `0x14003c760` memsets two `0x2a4`-byte tables
  and scatters weights through the int table addressed by the qword at
  `0x140370020`. The image initializes that qword to `0x140335300`.
  The scatter writes each weight into slot `class[i]` in order
  `i = 0 .. 1325` (`vmovss` at `0x14003c7ca` and the loop at
  `0x14003c800`, stride `0x24`, end when `r9 == 0x14b8`). The slot
  that survives is the weight of the highest combo index in that
  class. The compare then checks every combo against that slot
  (`vcomiss` at `0x14003c951` and the loop at `0x14003c9d0`). `jne`
  is taken only for an ordered inequality, so a NaN does not fail
  and `+0` matches `-0`. Each range is compared to its own
  169-float table (`rsp+0x20` and `rsp+0x2d0`), not to the other
  range. Pass is `eax = 1` (`0x14003cb71`, `ret` `0x14003cb78`).
  Fail is `eax = 0` (`xorl` at `0x14003cb87`, `ret` `0x14003cb8b`).
  The class id is the int table at `0x140335300`, which is not
  hiros's combo order. The 1,326 ids are each in `0 .. 168`, and
  they match the 169 counts at `0x140335040`: 13 sixes, 78 fours,
  and 78 twelves. Pio combo `i` pairs the ints at `0x140339140`
  and `0x140337c80`. The lower card `L` runs from 50 down to 0,
  and inside that group the higher card `H` runs from 51 down to
  `L + 1`, with `i = (50 - L) * (51 - L) / 2 + (51 - H)`. Combo 0
  is the two deuces and combo 1325 is the two aces. A card's
  ace-index is `card >> 2` (0 is an ace, 12 is a deuce) and its
  suit is `card & 3`. The pair of ace-index `i` is class
  `i * (i + 2)`. A non-pair with better ace-index `b` and worse
  ace-index `w` occupies `w * w + 2 * b` and the next class.
  Which of those two is suited is not `(w + b)` parity. A 1 in
  the list below selects class `w * w + 2 * b` as suited, and a 0
  selects the next class. Reading a 1 as the even class id
  mismatches 576 combos. The list is indexed by `b` from 0 through
  `w - 1`, with `w` from 1 through 12: `[1]`, `[1, 0]`, `[1, 0, 0]`,
  `[0, 1, 1, 1]`, `[0, 1, 1, 1, 1]`, `[1, 1, 1, 1, 0, 0]`,
  `[0, 1, 1, 1, 0, 1, 0]`, `[0, 1, 1, 1, 0, 0, 0, 0]`,
  `[0, 1, 1, 1, 0, 1, 0, 1, 0]`, `[0, 1, 1, 1, 0, 1, 0, 1, 0, 0]`,
  `[1, 1, 0, 0, 0, 0, 1, 0, 0, 1, 0]`,
  `[1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0]`. All 1,326 ints at
  `0x140335300` match that formula, including which of the two
  classes is suited. The counts are 13 sixes, 78 fours, and 78
  twelves, classes `0 .. 168`. Hiros's 13×13 grid
  (AA, AKs, …, 22) is a different order, so the compare still
  cannot use `grid_index`. `0x1400c51c0` runs first and does not fill
  that table. No instruction in it stores `0x14033d830` or
  `0x14033ece8`. It frees the pointers at `0x140479908`,
  `0x140479918`, `0x140479910`, and `0x140479920`, zeroes the two
  ymm slots at `0x1404798e0` and `0x140479900`, and increments
  `0x1404798dc`. A nonzero return from `0x1401e6750` formats
  `edits dropped %d\n` (`0x140359d34`) and continues. A live
  `current_tree` (`0x14033d828`) is passed to `0x140053950` and
  the pointer is cleared. The dword through `0x140370560` is set
  to 0. Neither `ret` writes `eax` (`0x1400c52cb`, `0x1400c5323`).
  The call at `0x1400c524f` is `0x140050030`. It calls
  `0x1402c6a20` with `rcx` equal to `0x14054b9c8` and tails to
  `0x1402c6aa0` (`jmp` at `0x1400501c9`). Both targets are in the
  CRT range and were not entered. A zero qword at `0x140395108`
  passes the qword at `0x140395110` to `free` (`0x140308bc0`) and
  stores 0 at `0x140395110`, `0x140395100`, `0x140395108`, and the
  dword at `0x1403950f8`. A nonzero count `free`s the pointer at
  the start of each `0x30`-byte record from that base plus `0x18`,
  then the same four stores. Those four addresses are `.bss`. A
  fresh map takes the zero count. It does not store the range
  planes. `0x1400501f0` is the next function and was not folded.
  The compare still follows, so the abort is not installed from
  `range_class_symmetric`. `go` on the street-0 root takes
  `step_done`. [assembly]
- `remove_preflop_line` parses chips with `%lld` before that same null
  check. A bad chip is `incorrect or missing argument`. A chip above
  65536 is the same error. 65536 is legal. The 33rd chip is
  `Line is too long (maybe you inserted very small or 0% raise)`.
  A finished parse finds the null schematic and is `missing/incorrect tree`.
  There is no running check. A live schematic calls `0x140056420` with
  the chip buffer, a zero third argument, and the chip count. That
  function decrements the count once (`subl` at `0x14005642a`).
  Equality with the chip index is the last chip. The match ushort is
  `child + 0x2e + 2 * type`. A missing chip, a type-3 node, a child
  count of 0, or a match whose count word is 1 returns 0 and stores
  nothing (`xorl` at `0x1400565f8`). A non-last match descends into
  that child and continues. The last chip, on type 0 or 1, with a
  count other than 1, calls `0x140053950` on the matched child,
  slides the later child pointers down with `memmove` when the index
  is below `count - 1` (`0x14005688a`), and stores `count - 1` at
  `+0x28` (`movw` at `0x1400568a0`). The pointer qword at `+0x10` is
  not rewritten. Return 1 is `reply_ok` (`0x1400f6ec7` calls
  `0x1401e9020`). Type 2 returns 1 with no store. Type 4 replaces the
  node with child 0 and keeps the same chip index. A type of 5 or
  above prints `INCORRECT NODE TYPE %d` (`0x1403578b4`) and `exit(1)`.
  [assembly]
- `iso_profile` (`0x140101aaa`) reads no token and does not test the tree
  or the running flag. The board is the six bytes at `0x1403401a0`, which
  `set_board` fills through `0x14003c2f0` in typed order (ace-first,
  suit `shdc`). Count 0 prints `---` and the empty suit profile
  `1 2 3 0` / `-1 0 0 0` / `-1 0 0 0` / `-1 0 0 0`, each `%d ` keeping
  its trailing space, then a blank line. A non-empty board prints each
  card with a trailing space. The four groups come from `0x140120bf0`.
  `suits_match` (`0x140120a10`) is 1 when the five rank dwords match.
  Rank is `card_rank` (`0x1400ba640`) plus 2, which is `14 - (byte >> 2)`
  for a card in `0..51`. The flop is ordered by `-(byte >> 2)` first
  (`order_board_ranks`, `0x1400ba840`, with the count forced to 3). A count above 3 inserts
  a 1 into both lists before the turn. There is no `ok!`. [assembly]
- `clear_blocks` (`0x1401008d9`) is `missing/incorrect tree`, then the
  running error, then `This command doesn't accept as many arguments`.
  `0x1401a1d00` returns 0 when the root type byte is not 4, so the
  `orq $8` is skipped and the reply is `clear_blocks ok!`. A hiros root
  is the first decision. [assembly]
- `kill_branch` (`0x1400f76e7`) checks the tree, then one path token.
  A path whose count is `-1`, or a null walk, is `incorrect path` before
  the running check. Success ORs `0x10000` (`DEAD_BRANCH`) into that
  node's flags and replies `kill_branch ok!`. The child-name match
  `0x14002bc30` compares `c` (`0x63`), `f` (`0x66`), `b%d` of the larger
  invested short (`0x1403570d3`), a chance card name, or `?` as child 0.
  A type-4 parent matches `0`. Further tokens are not read. DCFR does
  not read the bit. The chance arm is `cmpb $2` at `0x14002bc51`.
  A token whose first byte is `0x3f` and whose second byte is 0
  (`0x14002bed0`, `je` at `0x14002bff6`) returns index 0: `movzbl` of
  that zero byte leaves `edi` 0, and `0x14002bd42` copies it to `eax`.
  A longer token that starts with `?` is compared as a card name.
  Parent street byte `+0x25` above 2 (`ja` at `0x14002bf31`) requires
  a two-byte token equal to the name of the child board byte at
  `+0x20 + (street - 1)` (`0x14002c2a4`). Street at most 2 requires
  the token length `2 *` the child street byte and each pair equal to
  board bytes `0 .. street-1`. A hiros chance parent has street 3 or 4,
  so the shipped lookup is that two-byte name, and `?` is child 0.
  The preflop concatenation is not a postflop path. [assembly]
- `list_nodes_with_flag_on` (`0x1401004be`) needs a tree, a flag name
  from the 34-name table at `0x140353dc0`, and a `%lld` count that fits
  in a signed int. An unknown name is `Requested flag doesn't exist`.
  There is no running check and a third token is not read. The walk
  prints the first `n` matching paths (`n <= 0` prints none) and then
  `\nTotal: %d\n` of the full count. A hiros root is the decision Pio
  reaches as child `0` of the type-4 root, so its path is `r:0`.
  The bits this tree stores are `LOCKED` (`ActionNode.locked`),
  `MARKED` (`marked`), `DEAD_BRANCH` (`dead_branch`, set by `kill_branch`),
  and `INCENTIVES` (the incentive vector is present). The other names
  match nothing. [assembly]
- `eliminate_path`'s only private callee is `0x1400894f0`. It zeros one
  1,326-float buffer and calls `0x140088440`. The third argument is 1 when
  the caller's `edx` is 0, and 0 otherwise. The fifth argument is the
  caller's `r8`, and the sixth is 0. `0x140088440` returns at `0x1400885c9`.
  Type 3 returns without a print. A type above 4 `puts` `impossible node_type`
  and `exit(1)`. The decision edit calls unread `0x14007fea0` and
  `copy_strategy_rows`. A type-4 node calls `0x1402ca500`. That wrapper has
  no `ret`. It calls `0x1402ca300` with the entry `r8d` and 0, then
  `0x1402d2e20`, then `0x1402d2ff0` with the function pointer, the entry
  `rdx`, that `eax`, the entry `r9d`, the new pointer, and a zero qword.
  It then calls the function pointer with only the entry `rdx`, and calls
  `0x1402f3820` on the qword at `0x140370180`. A null qword at
  `[result+0x50]` selects `0x140370440`; otherwise the pointer is that qword
  plus `0xa0`. A dword of `-1` at offset `0x10` tail-jumps to `0x1402d4230`,
  and any other dword tail-jumps to `0x1402ca290`. Those callees and both
  tails are unread. `0x1402ca8c0` reads no
  argument. It calls unread `0x1402f3820` on the qword at `0x140370180`.
  A null pointer at `[result+0x10]` returns 1. Otherwise it increments
  the dword at `[result+0x48]` and `lock cmpxchg`s that new value into
  `[pointer+0x70]`. `sete` writes only `al`, so a stored exchange returns
  `(old & 0xffffff00) | 1` and a failed exchange returns the observed
  dword with its low byte cleared. The UPI rejects are installed.
  `0x1400894f0` (`ret` `0x14008954e`) zeros `0x14b8` and calls
  `0x140088440` on the tree (`0x1400f7071`). The sixth argument is 0,
  so `r11` stays clear. The dword at `[0x140370560]` is 0, and a
  type-0 root calls `0x14013b4f0` before any child. A child count of
  at most 1 returns from that fill; the multiply then recurses on
  child 0 (`0x140088a86`) and that walk returns. `0x1400894f0`
  returns. The `orq $8` at `0x1400f7080` is not kept. `reply_ok` is
  `eliminate_path ok!`. The root does not call `0x1402cf960`. Child
  count above 1 with bit 31 set tail-jumps from `0x14013b4f0` to
  `0x1401881a0` and loads null `*(node)` at `0x14018833f`. A 5-card
  root with a bet takes that load. The gather at `0x1400896db` is in
  `0x140089600`, reached from the type-4 arm at `0x140088b2a`, which
  a hiros root does not take. Tests:
  `eliminate_path_rejects_before_the_strategy_move`,
  `eliminate_path_river_faults_on_the_null_combo_table`,
  `eliminate_path_flop_calls_the_team_slot`,
  `eliminate_path_flop_bet_loads_null_payload`. [assembly]
- `show_blocks` (`0x140100993`) checks the tree before the token. There is
  no running check. No token calls `0x1401efd60` with arg5 set. That calls
  `0x140044400`, which reads the dword at `0x1403950b0`. Nothing in `.text`
  stores that dword, so it stays 0 and `0x14006b8c0` runs. The qword at
  `0x140395180` is also 0 (its only non-zero store is `0x14006b8e0`, called
  from the loader at `0x1400753d8`), so the call returns 0 and the printer
  is skipped. A path count of `-1` is `incorrect path` before a further
  token is read. A further token is then
  `This command doesn't accept as many arguments`. A null child pointer on
  a parsed index is `incorrect node`. Bare `r` has count 0. The printer
  `0x1401efac0` writes a line only for a set bit of the u16 at payload
  `+0x52e`. That word stays 0, so a found node prints nothing. No `ok!`.
  [assembly]
- `show_regrets` (`0x1400f7f7c`) checks the tree, then one path token. A
  missing token is `incorrect or missing argument`. A path count of `-1`
  is `incorrect path`. A null walk, a type byte above 1, an action count
  of at most 1, or `(flags & (0x40001 << 15)) != 0x8000` is `incorrect
  node` (`0x1400f7c16`). Bare `r` is count 0 and addresses the type-4
  root, so it is `incorrect node`. Further tokens are not read. There is
  no running check. The success arm allocates `actions * width * 4`
  (`0x140148850`, label `a node's buffers`), opens `output.txt` in mode
  `a`, prints `\n%s\n` of the path, writes `regrets:\n`, and prints
  `*node` as `actions` rows of `width` floats (`%.9g ` and a newline).
  `width` is the ushort at `+0x2a`. It then writes `avg_strats:\n` and
  calls `0x140134630(buffer, node)`. When byte `+0x19` bit `0x20` is
  clear, that tail-jumps to `0x140132e50` with the buffer, source
  `*node`, the action count, and the width (`0x140134640`). The source
  cursor starts at `source + actions * width * 4`. The first row is
  copied and `1 - row` is kept (`0x14035fd98` is f32 `1.0`, bytes
  `00 00 80 3f`). Later rows are copied and subtracted from that sum.
  `0x30(%rsp)` is `actions - 1` (`leal -1(%rbx)` at `0x1401332b6`), and
  the row cursor starts at 1, so the copy consumes `actions - 1` rows.
  The last output row is `max(0, scratch)` (`vmaxss` at `0x140133838`).
  Bit `0x20` of byte `+0x19` jumps to `0x140134080` (`jmp` at `0x140134636`). `rcx` is the output buffer and `rdx` is the node. The body memsets `0x14b8` bytes at `rsp+0x40`. A count of at most 1 skips the row loop (`jle` at `0x1401340d0`). Otherwise each row `i` in `0 .. count-2` expands `width` halfwords when the width is nonzero. Row 0 starts at `*(node) + 2 * align16(2 * count * width)` bytes (`leaq (%r15,%r11,2)` at `0x1401341b2`, with `r11 = align16(2 * count * width) + lane`), and row `i` starts `width` halfwords later (`addl %r14d, %r13d` at `0x1401342da`). `align16(M)` equals `M` when `M` is a multiple of 16 and the next multiple of 16 otherwise (`leal` at `0x140134165`). `0x14014a640` zero-extends the halfword and multiplies by the f32 at `0x140360018` (bits `0x37800801`). That product is stored at `output[i * width + lane]` and added into the same lane of the zeroed block. The last row starts at output index `(count - 1) * width` (`imull` at `0x1401342fb`). A zero count leaves `count - 1` negative, so that index is negative. Each of its lanes is `max(0, 1 - acc[lane])`: an f32 subtract from `1.0` (`0x14035fd98`), a convert to f64, `vmaxpd` or `vmaxsd` against 0, and a convert back (`vsubps` at `0x140134361`, `vsubss` at `0x140134556`). `width - 1 <= 6` uses the scalar for every lane (`0x1401345ff`). A zero width returns at `0x1401345ce` with no last row. `0x1402f3750` was not entered. The clear-bit tail at `0x140134640` still jumps to `0x140132e50` with `rdx = *(node)`, `r8` the count, and `r9` the width.
  The FILE pointer is not tested. A non-null pointer is closed at
  `0x1400f26e4`, then `0x1400f26f1` prints the end string and no `ok!`.
  A tree built as something other than `pio_cfr` does not carry `0x8000`,
  so the file stays closed. [assembly]
- `show_diff_mult` (`0x140101c88`) reads no token and does not check the
  running flag. A null tree is `missing/incorrect tree`. Otherwise it
  prints `%f\n` of `0x14003f530` and no `ok!`. `0x14003f530` calls
  `0x140133df0` (a type of 0 or 1 returns the child-count word at
  `+0x28`), `0x1402f3750`, then `0x14013b4f0` with the stack buffer and
  the root. Count above 1, width nonzero, bit `0x200000` clear, bit 33
  clear, type not 4, bits `0x8000` and `0x40000000` clear, and bit 31
  set tail-jump from `0x14013b56a` to `0x1401881a0`. A null payload is
  loaded at `0x140188237` and the byte load at `0x14018833f` faults.
  A default `build_tree` sets bit 31. The command is installed: a null
  tree is `missing/incorrect tree` and that built tree panics naming
  the null load. The `%f` is not printed, because `0x1400b75c0` and
  `0x14003ee90` run only after `0x14013b4f0` returns. Bit 31 clear
  tail-jumps to `0x140136040` at `0x14013bf4c`; a default build does
  not take that arm. Tests: `show_diff_mult_rejects_before_the_float`,
  `show_diff_mult_calls_the_float`. [assembly]
- `print_all_strats` (`0x1400f57e4`) reads no token. The running flag is
  checked first, then the tree, then `0x14003af00`. Return 0 is
  `can't do that on incomplete tree`. A nonzero return calls `0x1401ef650`,
  which is `0x1401ee8c0` and one newline, with no `ok!`. A built hiros
  tree returns 1 from `0x14003af00`: `node+8` is null so no child is
  skipped, live chance flags are not `0x2000004`, and a type-3 child
  returns 1.   The command is installed as the running check, then
  `missing/incorrect tree`. `0x1401ef650` calls `0x1401ee8c0` and the
  newline is the `jmp` at `0x1401ef662`, after that walk returns. `puts`
  of `r` (`0x140364c83`, call
  `0x1401ee8f4`) runs before `0x14002df30`. A type of 0 or 1 jumps to
  `0x1401ef419`: `memset` of `0x10000`, then `0x14013b4f0` (`rdx` is the
  tree). Bit 31, a child count above 1, and a nonzero width load null
  `*(node)` at `0x14018833f`. One child returns ones in the first
  `width` lanes (`0x14035fd98`). Flop, turn, and river widths are all
  above 169, so `vcomiss` at `0x1401ef47c` prints every class.
  `0x1402f7460` uses `%s:%.3g, ` (`0x140364c85`) and the names at
  `0x14033d120` (`AA` through `22`). `%.3g` of 1.0 is `1`.
  `0x1401ee520` prints the path at indent `2 * depth`, then that
  line for an action node, and walks every child. A chance is not a
  payload. `putchar('\n')` at `0x1401ef662` is a blank line. A later
  action with more than one child still loads null `*(node)`. Tests:
  `print_all_strats_rejects_before_the_walk`,
  `print_all_strats_calls_the_strategy_walk`,
  `print_all_strats_flop_calls_the_format`. The printer `puts` `r`.
  `tree_is_complete` (`0x14003af00`) returns 0 when a required child
  returns 0. Type 3 returns 1. A child whose bit is set in the u16 at
  `[node+8]+0x52e` is skipped. Type 2 returns 0 when flags `& 0x2000004`
  are nonzero. Type 4 returns 0 when flags `& 0x2000010` are nonzero and
  otherwise follows child 0. A type above 4 `puts` `impossible node_type`
  and `exit(1)`. `is_payload_node` (`0x14002df30`) returns 1 when byte
  `+0x1a` has bit `0x20` and the type is at most 9, otherwise when the
  type is at most 1. That arm is the
  169-class line `%s:%.3g, ` (`0x140364c85`), skipping a float that compares
  equal to 0. The floats are loaded after `0x14013b4f0`. A built `auto` node
  takes that function's unread v4 body, so the lines are not ported. [assembly]
- `set_strategy` on a built `auto` tree does not take the flag-0 float
  copy. Build rewrites a stored 0 to `0x80000000`, and `0x140139193`
  jumps to `0x14017f350`. The scalar tail there stores 0 when `p <= 0`
  and the compare is ordered (`vcomiss` at `0x14017fba3`, `jae` at
  `0x14017fbaf`). An unordered compare does not take that branch. It stores
  `65535` when `p >= 1/2` and that compare is ordered (`vcomiss` at
  `0x14017fbb1`, `jae` at `0x14017fbbe`). Otherwise `vaddss` at
  `0x14017fbc0`, `vsqrtss` at `0x14017fbc4`, `vmulss` at `0x14017fbc9`,
  `vaddss` at `0x14017fbd1`, and `vcvttss2si` at `0x14017fbd9` store
  `trunc(sqrt(2p) * 65535 + 1/2)` (`0x140360ce0` is 0.5, `0x140360d50` is
  65535) with `movw` at `0x14017fbde`. A child count of 0 or 1, or a
  zero width, returns at `0x140181011` with no store (`jle` at
  `0x14017f3d6`, `je` at `0x14017f3e4`, both to the restore at
  `0x140180fa7`). For two actions, `vcomiss` at `0x140181302` takes
  `ja` only when action 1 is strictly above action 0. That arm stores
  byte 1 (`movb` at `0x140181439`) and packs the float at `rsp+0xc0`
  (`0x140180719`), action 0. A tie, a lower action 1, or an unordered
  compare stores byte 0 (`0x14018131c`) and packs the float at
  `rsp+0xc4` (`0x14017fb9a`), action 1. The omitted action is that
  byte. Eight or more actions do not take the `jbe` at `0x14017f50d`
  (`0xbc(%rsp)` is `n - 1`). The byte at `0x14017f8ae` is
  `movb %r10b, (%rdi,%r11)`. `%rdi` is `[rsp+0x60]`, stored at
  `0x14017f4cb` as `payload + 4 * (((n - 1) * width + 1) >> 1)`
  (`leal` at `0x14017f43c`, `sarl` at `0x14017f452`, `leaq` at
  `0x14017f487`). `%r11` is the hand. It is 0 at `0x14017f475`.
  The loop adds 1 at `0x140180f7b`, adds 4 to the float base at
  `0x140180f7f`, and repeats while the hand is below the width
  (`cmpl` / `jg` at `0x140180f9b`). The index is a running strict
  maximum of that hand's action floats at `rsp+0xc0`. Action 0
  starts (`xorl %ecx` at `0x14017f6c8`). Action 1 replaces it only
  on a strict increase (`vcomiss` / `jbe` at `0x14017f6dc` /
  `0x14017f6ea`, `movl $1` at `0x14017f6f0`). A tie or an unordered
  compare keeps the earlier index. A strict win takes `ja` and
  does not store on that instruction. The fall-through writes the
  previous index into `r10d`. Action 3 at `rsp+0xcc` not strictly
  above `xmm8`, and `edx == 4`, stores byte 2 (`0x140180956`) and
  jumps to `0x140180703` with `ebx` 0 and `r10d` 2. `edx == 3` at
  `0x140180925` joins `0x14018157e`, which stores byte 2 and packs
  the same way. Action 4 at `rsp+0xd0` not strictly above action 3,
  and `edx == 5`, stores byte 3 (`0x14018099e`, `r10d` 3). A strict
  win of action 3 with `edx == 4` stores byte 3 at `0x1401815b3`.
  Action 5 not strictly above action 4, and `edx == 6`, stores
  byte 4 (`0x1401809df`, `r10d` 4). A strict win of action 4 with
  `edx == 5` stores byte 4 at `0x140181615`. Action 6 not strictly
  above action 5, and `edx == 7`, stores byte 5 (`0x140180a1d`)
  and jumps to `0x14018059f` with `r12d` 5, `esi` 0, and `ebx` 0.
  A strict win of action 5 with `edx == 6` stores byte 5 at
  `0x14018166d` and jumps to `0x1401805b4` with `r10d` 5. A strict
  win of action 6 with `edx == 7` stores byte 6 at `0x14018174f`
  and jumps to `0x1401805b4` with `r10d` 6. Action 7 at `rsp+0xdc`
  not strictly above action 6, and `edx == 8`, stores byte 6 at
  `0x140180a60` and joins that same `r12d`/`esi`/`ebx` clear of
  `0x14018059f` through `0x140180a22`. A strict win of action 7
  with `edx == 8` stores byte 7 at `0x140180a88` and jumps to
  `0x1401805b4` with `r10d` 7. `edx` other than that last-action
  test continues at `0x14017f74c`. There `movl $8, %r10d` at
  `0x14017f806` is the not-strict case, not a `ja` target. The
  `je` sites past action 8 are the ladder below. A zero index packs from stack action 1 (`leaq` at
  `0x14017f8ca` with `ebx` equal to 1). `vaddps` at `0x14017f8f3`
  is `2p`. `vrsqrtps` at `0x14017f8ff` and `vmulps` at `0x14017f92d`
  are one Newton step `(-0.5 * x * y) * (x * y * y - 3)`, with
  `-0.5` at `0x140360d40` and `-3` at `0x140360d30`. That product
  is `sqrt(2p)`. It is multiplied by `65535` (`0x140360d50`), added
  to `0.5` (`0x140360ce0`), and truncated by `vcvttps2dq`. The
  first `vpextrw` stores the word at
  `payload + 2 * (hand + width * (r10 + k))`
  (`0x14017f9c6` is `k = 0`). `rax` is `2 * width` from the
  `leaq` at `0x14017f459` and is not rewritten before these
  stores. The eight words use the same three thresholds as the
  join below: `vpandn` at `0x14017f9c1` stores 0 when `p <= 0`,
  and `vpor` at `0x14017f9bc` stores 65535 when `0.5 <= p`.
  The omit-0 fall-through sets `ebx` to 1, so those floats are
  actions 1 through 8. A nonzero index jumps to `0x1401816cf` and is
  clamped to `n - 1` (`cmovgl` at `0x1401816da`). An index above 7
  joins the 8-wide pack at `0x14018043b`. An index of 5, 6, or 7
  falls into the 2-float pack at `0x1401805b4`. An index of at
  most 4 joins `0x140180703` with `ebx` 0. That scalar store uses
  the same three thresholds as the tail above. The word is written
  at `r8 + 2 * (r14 + r15 * slot)`, and the next stack slot is
  written only while `slot + 1 < r10`. The exit `0x14018088a` was
  not read. Three through seven actions enter `0x140181340`. It
  loads action 0 from `[rbp+0x18] + 4 * hand` into `rsp+0xc0` and
  joins `0x14017f61f`. The next planes are `0x14b8` apart. `n <= 2`
  leaves at `0x1401812f0`. Action 2 is stored at `rsp+0xc8`. When
  it is not strictly above the action-0/1 maximum and `n == 3`,
  that maximum's index is stored at `[rsp+0x60] + hand`
  (`movb %cl` at `0x140181624`). Index 1 packs `rsp+0xc0` through
  `0x140180703` with `r10d` 1. Index 0 joins `0x140181322`, which
  zeros `r10`, `r12`, and `ebx` and jumps to `0x14017fa1a`. That
  join subtracts `r12d` from `esi`. `esi - 1 <= 3` takes the scalar
  tail at `0x14017fb86`, the same three thresholds as
  `0x14017fba3`. Otherwise two floats are loaded from `rsp+0xc0`
  and `rsp+0xc8` at index `r12 + (r10 + 1)`. `vaddps` at
  `0x14017fa61` is `2p` of the first pair, then `vrsqrtps`.
  `vcmpleps` at `0x14017faff` and `0x14017fb05` is `0.5` against
  those pairs, and `vcmpleps` at `0x14017fb0a` and `0x14017fb1a`
  is each pair against 0. Those four floats are consecutive
  stack slots starting at index `r12 + r10 + 1`. Each word is 0 when
  `p <= 0`, `65535` when `0.5 <= p`, and otherwise
  `trunc(65535 * sqrt(2p) + 0.5)`. A NaN lane stores 0: both
  `vcmpleps` tests fail and `vcvttps2dq` of a NaN is `0x80000000`,
  whose low 16 bits the `vpblendw $0xa` clears. `y = rsqrt(2p)` is
  forced to 0 when `2p == 0`, then one Newton step
  `(-0.5 * x * y) * (x * y * y - 3)` is `sqrt(2p)`. The four
  `vpextrw` at `0x14017fb61` store those words at `ptr`, `ptr + rax`,
  `ptr + 2 * rax`, and `ptr + 3 * rax`, where
  `ptr = r8 + 2 * (r11 + r15 * r10 + [rsp+0xb0] * r12)` using the
  registers on entry. When `esi` is a multiple of 4 the block jumps
  to `0x14017fd0d`. Otherwise it falls into the scalar tail. The scalar body at
  `0x140180703` writes at most four words, from slot `ebx`, and
  stops when the next slot index is at least `r10d`
  (`jge` at `0x14018076c`, `0x1401807d6`, and `0x140180838`).
  Each word uses those three thresholds. `0x14018088a` jumps to
  `0x14017fd0d` when `n - 1 <= r10d`. Otherwise it sets `ebx` to
  `r10d`, clears `r12d`, and joins `0x14017fa1a`. For `n == 4`
  and stored byte 2, that join's `esi - 1` is 0, so the scalar
  tail writes `rsp+0xcc` and `n - 1 <= 3` leaves. `0x14017fd0d`
  then compares `edx` with 2 and action 2 at `rsp+0xc8` against
  `xmm3`. `0x14017fd16` continues that compare. A strict win of
  action 2 jumps to `0x140181018`. Byte 2 is stored at
  `[rsp+0x68] + r11` when `edx <= 3` (`0x14018156f`) or when
  action 3 does not beat it and `edx == 4` (`0x14018104b`).
  The same shape stores byte `k` there for a strict win of
  action `k` that survives action `k + 1`, with `edx == k + 2`:
  byte 3 at `0x14018108b`, byte 4 at `0x1401810c7`, byte 5 at
  `0x140181104`, byte 6 at `0x140181143`, byte 7 at
  `0x14018117b`, byte 8 at `0x1401811cb`, byte 9 at
  `0x1401818bb`, byte 10 at `0x1401813ad`, byte 11 at
  `0x140181410`, byte 12 at `0x14018145b`, and byte 13 at
  `0x14018149f`. A strict win of action `k` in `8 .. 13` with
  `edx == k + 1` sets that byte in both `edi` and `ecx` and
  jumps to `0x14017feac` (`0x1401817e0`, `0x1401817ef`,
  `0x140181820`, `0x14018182f`, `0x140181860`, `0x14018186f`).
  That block clamps `ecx` down to the dword at `rsp+0xbc`
  when `ecx` is greater (`cmovlel` at `0x14017feba`), then
  stores `dil` at the same second pointer. The fall-through
  at `0x14017fea2` stores byte 14.
  `0x140181503`, `0x14018175f`, `0x14018188f`, and
  `0x140180add` store the incoming `cl`. The pack at
  `0x14017feac` stores eight halfwords at the second
  `v4_small_equal` address, `payload + 4*(Q+H) + 2*(k*W + hand)`,
  for `k` in `0 .. 7`. `payload` is `*(node)`, `W` is the ushort
  at `+0x2a`, `n` is the ushort at `+0x28`, `Q = (W+3)>>2`,
  `H = (((n-1)*W)+1)>>1`, and `hand` is `r11`. The four bases are
  the qwords at `rsp+0x88`, `rsp+0x78`, `rsp+0x80`, and
  `rsp+0x70` (`payload + 2*W*{0,1,4,5}`), already advanced by
  `2*hand`. The scale-4 indexes are `Q+H` at `rsp+0x18` and
  `Q+H+W`. The floats are the eight at `rsp+0xc0`, and the word
  is the same three-threshold quantizer as `0x14018054f`.
  `ecx == 8` jumps to `0x140180327`. The scalar at
  `0x140180186` uses exact `vsqrtss` and those thresholds. It
  writes at most four second-copy words, starting at the index
  in `r10` (8 on this entry), and stops when the next index is
  at least `ecx`. The address is `payload + 4*(Q+H) + 2*(hand + W*index)`:
  `rsp+0x98` is `4*(Q+H)`, `r14` is the hand, and `r15` is `W`.
  A NaN stores 0, because `vcvttss2si` of a NaN is `0x80000000`
  and `movw` keeps the low 16 bits. `0x140180327` takes the hand
  advance when `n - 1 <= ecx`. When `n - 1 > ecx` it goes to
  `0x1401812b8`. If `edx > ecx + 1` and `(edx - ecx - 2)` is
  above 6 unsigned, that block jumps to `0x140180b00`. Those
  eight halfwords are the second-copy slots of actions
  `ecx .. ecx+7`, and the floats start at
  `rsp+0xc0 + 4*(ecx+1)`. The step is `rax`, which is `2*W`
  from `0x14017f459` and is not rewritten in this function.
  Low 3 bits of `ebx` clear jumps to the hand advance.
  `r11` is written three times in this function: `movzwl` of the
  width at `0x14017f3f0`, `xorl %r11d, %r11d` at `0x14017f475`,
  and `addq $1, %r11` at `0x140180f7b`. From the `xor` until that
  add, `r11` is the hand and is 0 on the first pass. `[rsp+0xb0]`
  is that width. `[rsp+0x90]` is `2*(Q+H)`. `[rsp+0x98]` is
  `4*(Q+H)`. `rax` is `2*W` from `leaq (%r11,%r11), %rax` at
  `0x14017f459`, while `r11` is still the width, and `rax` is not
  written again. `r8` is `*(node)` from `0x14017f3ea` and is not
  written again. After the eight second-copy stores,
  `ecx == 8` jumps to `0x140180327` and does not reach the test
  below. Otherwise `ebx = 8`, `r10d = 8`, `esi = ecx-8`, and
  `r13d = ecx-9`. `jbe 0x140180186` at `0x140180030` is taken when
  unsigned `ecx-9 <= 3`, so `ecx` in `9 .. 12` takes the scalar.
  Any other `ecx`, including `ecx < 8` and `ecx >= 13`, falls
  into the 4-wide at `0x140180036` with `ebx == 8`. Three other
  jumps enter that same address with `ebx == 0`: `0x140181659`
  (`esi = 5`, `ecx = 5`, `r10d = 0`), `0x14018171a` (`esi = 6`,
  `ecx = 6`), and `0x140181791` (`esi = 7`, `ecx = 7`). Floats
  start at `rsp+0xc0 + 4*ebx`. `edi = esi & ~3`. `andl $3, %esi`
  at `0x14018007e` is the last flag write before `je 0x140180327`
  at `0x14018017d`, so the scalar is skipped when `(esi & 3) == 0`.
  `addl %edi, %r10d` at `0x140180183` makes the scalar index
  `r10 + (esi & ~3)` (`8 + ((ecx-8) & ~3)` on the fall-through).
  One entry of the 4-wide loads exactly four floats, two `vmovq`
  pairs, and does not loop. `edi = esi & ~3` can be greater than 4.
  On the `esi = 5, 6, 7` entries `edi` is 4, so the scalar covers
  the leftover. On the fall-through, `ecx >= 16` makes `edi >= 8`
  after only those four stores. That remainder is `0x140180b00`,
  reduced below. The 4-wide doubles each loaded pair,
  takes `vrsqrtps`, and stores four halfwords. Lane 0 is `(%r8,%rbx,2)` before `rbx` is
  replaced: `rbx` was `ebx*W`, then `rbx += r11 + [rsp+0x90]`, so
  the address is `payload + 2*(ebx*W + hand + 2*(Q+H))`, the
  second-copy slot of action `ebx` at this hand. `rax` is still
  `2*W`, so lanes 1..3 are actions `ebx+1` .. `ebx+3` at that
  hand (`(%r12,%rax)`, `(%r12,%rax,2)`, `(%rbx,%rax)` after
  `rbx = r12 + 2*rax`). The four floats are the `vmovq`s at
  `0x14018004b` and `0x14018004f`. `vaddps` at `0x140180056` and
  `0x1401800b0` is `2p`. `vrsqrtps` is `0x14018006e` and
  `0x1401800b5`. `vcmpneqps` immediate 4 and `vandps` force `y`
  to 0 when `2p == 0`. One Newton step
  `(-0.5 * x * y) * (x * y * y - 3)` uses `xmm14` and
  `[rsp+0xa0]`, and that product is `sqrt(2p)`. It is multiplied
  by the `vmovq` of `0x140360d50` and added to the `vmovq` of
  `0x140360ce0`. Each of those addresses holds four equal
  floats, `65535.0` then `0.5`, so both low lanes match.
  `vcvttps2dq` truncates. `vcmpleps` at `0x1401800f9` is
  `0.5 <= p` on the first pair and `0x1401800fe` is `p <= 0`.
  `vcmpleps` at `0x14018010d` is `0.5 <= p` on the second pair:
  the add at `0x140180103` writes `xmm1` and leaves the `0.5`
  load in `xmm6`. `0x140180113` is `p <= 0` on that pair.
  `vpblendw $0xa` keeps the low 16 bits. `vpor` at
  `0x14018014a` stores 65535 when `0.5 <= p`. `vpandn` at
  `0x140180159` stores 0 when `p <= 0`. A NaN fails both
  ordered compares, and `vcvttps2dq` of a NaN is `0x80000000`,
  so the stored half is 0. These four words are the same
  quantizer as the 8-wide. The `ecx >= 16` block at
  `0x140180b00` loads eight floats from `rsp+0xc0 + 4*r12`.
  `xmm0` and `xmm4` are the broadcasts of `0.5` and `65535`
  at `0x14017f4fb` and `0x14017f504`, and neither register is
  written from that head through the eight stores.
  `xmm14` is still the `-0.5` broadcast: it is not written
  from the hand-loop head through those stores. `vaddps` at
  `0x140180b28` and `0x140180b55` is `2p`. `vrsqrtps` follows,
  and `vcmpneqps` immediate 4 with `vandps` forces `y` to 0
  when `2p == 0`. The Newton step uses `xmm14` and the
  memory `-3` at `0x140360d30`, then multiplies by `xmm4`
  and adds `xmm0`. `vcmpleps` at `0x140180ba0` is `0.5 <= p`
  on the first four and `0x140180ba6` is `p <= 0` (`xmm12`
  is 0). `0x140180bc8` is `0.5 <= p` on the second four,
  before that compare writes `xmm0`, and `0x140180bce` is
  `p <= 0`. `vpblendw $0x55` keeps the low 16 bits of each
  trunc dword. `vpblendw $0xaa` keeps the low 16 bits of
  each compare mask. `vpackusdw` then `vpor` at
  `0x140180bfa` stores 65535 when `0.5 <= p`, and `vpandn`
  at `0x140180c03` stores 0 when `p <= 0`. A NaN fails both
  ordered compares, and `vpackusdw` of the `0x80000000`
  trunc saturates to 0. The eight `vpextrw` at
  `0x140180c07` through `0x140180c41` are that quantizer.
  `testb $7, %bl` / `je` at `0x140180c4b` skips the rest
  when the low 3 bits are clear. Otherwise `ebx` becomes
  those low 3 bits. `cmpl $3` / `jbe` at `0x140180c60`
  skips a 4-wide when that count is at most 4. The 4-wide
  loads its own `0.5`, `-0.5`, `-3`, and `65535` from
  `0x140360ce0`, `0x140360d40`, `0x140360d30`, and the
  multiply at `0x140180d11`. `vcmpleps` at `0x140180d33`
  is `0.5 <= p` on the first pair and `0x140180d39` is
  `p <= 0`. `0x140180d4e` is `0.5 <= p` on the second pair
  and `0x140180d54` is `p <= 0`. The four `vpextrw` at
  `0x140180d9d` through `0x140180db6` are the same word.
  `andl $3, %ebx` at `0x140180cbc` is the flag before
  `je` at `0x140180dbd`, so a multiple of 4 skips the
  scalar. Each scalar loads one float, stores 0 when
  `vcomiss` against 0 finds `p <= 0`, stores 65535 when
  `vcomiss` against `0x140360ce0` finds `p >= 0.5`, and
  otherwise stores `trunc(65535 * sqrt(2p) + 0.5)`. A NaN
  misses both `jae` branches, and `vcvttss2si` of a NaN is
  `0x80000000`, so the stored half is 0. The four stores
  are `0x140180e29`, `0x140180e9a`, `0x140180f08`, and
  `0x140180f72`, and each stops at `0x140180f75` once the
  index reaches the dword at `rsp+0xbc`. The omitted
  action is the strict-maximum byte already recorded above,
  and the halfwords are stored through `r8`, which is
  `*(node)` (`movq` at `0x14017f3ea`). `strcmp` of `rdi` with
  `set_strategy` (`0x14035d99e`) is the `call 0x1403088c8` at
  `0x1400fe00c`. A nonzero result compares `set_equal_strats`
  (`0x14035d9b9`) at `0x1400fe1d8`. A zero result memsets four
  `0x14b80`-byte buffers. A null `0x14033d828` jumps to
  `0x1400f305a`. `0x1400c1b50` returning 0 enters `0x1400fe2b4`,
  which calls `0x14003af00` and, on zero, `0x1400f306e`. A
  nonzero `0x14003ad80` there jumps to `0x1400f361c`. Zero
  rejoins the running test. `cmpl $1, 0x14033d824` jumps to
  `0x1400f27db`. A null token jumps to `0x1400f30c7`. The match
  then calls `0x1401e9270` and `0x14002f7d0`, copies `0x210`
  bytes, and jumps to `0x1400f695c` when the dword at offset
  `0x200` of that copy is `-1`. `0x14002df60` returns the path
  node. A null node, or a type byte above 1, jumps to
  `0x1400f7c16`. Each action parses `0x52e` tokens through
  `0x1400c0990`. A zero return jumps to `0x1400fe36f`. After
  those actions, `r8` is the qword at `0x140345fe8` plus
  `0x14b8`, or that qword itself when it is null
  (`cmoveq` at `0x1400fe274`). `0x140121ff0` then runs once per
  uint16 at `node+0x28`. `0x140120f40` follows, then a loop of
  `0x140120f70` and `0x14000b550` bounded by that same count.
  The exhausted join is `0x1400fe496`. A zero saved `edi` and a
  type byte at most 1 calls `0x1400c21a0` on `node+8`. That
  function (`xorl %eax, %eax`, `ret` `0x1400c21ae`) returns 0
  when `rcx` is null and otherwise the uint16 at `rcx+0x52e`.
  `movzwl` at `0x1400fe4b7` puts it in `esi`. Nonzero `edi`
  calls `0x1400bf8d0` (`rcx` the node, `rdx = rbp-0x8f7b0`)
  and then `0x1400c21b0` (`rcx` the node, `rdx` that return).
  `0x1400bf8d0` (`pushq %rsi`, returns `0x1400bf92e` and
  `0x1400bf938`, next function `0x1400bf940`) returns 0 when
  `0x1401e6740` returns 0. That function is `movl` of
  `0x14053a7fc` and `ret` at `0x1401e6746`. It also returns 0
  when `0x14033d828` is not `0x140479890`, when `0x1401e6900`
  on the record (`edx` = the dword at `record+0x200`) returns
  null, or when the object's `+0x204` is not the uint16 at
  `node+0x28`. A width mismatch at `+0x208` against the uint16
  at `node+0x2a` also returns 0. Otherwise it returns the
  object. `0x1400c21b0` (next function
  `0x1400c2250`) returns the uint16 at `rdx+0x7a0` when `rdx`
  is non-null and the dword at `rdx+0x79c` is nonzero.
  Otherwise, when `0x14033d828` is null or is not
  `0x140479890`, a type byte above 1 or a null `node+8`
  returns 0, and a live `node+8` returns the uint16 at
  `+0x52e`. When the tree pointer equals `0x140479890` it
  calls `0x1401e6790` and returns 0 if the dword at `rax+0xc`
  is nonzero, the type byte is above 1, or `node+8` is null.
  A passing call returns that same uint16. `movl` at
  `0x1400fe509` stores the full `eax` in `esi`. The loop at
  `0x1400fe4cb` leaves when `edx <= r11d` (`jle` to
  `0x1400fe653`). Otherwise `btl %r11d, %esi` at `0x1400fe4d4`
  and `jb 0x1400fe632` at `0x1400fe4d8` when that bit is set.
  A clear bit adds 1 to `r11d`, adds `0x14b8` to `rcx`, and
  repeats. `rcx` there is `rbp-0x50070`. The `jb` target
  compares each of `0x52e` floats at `(%rcx,%r8,4)` with 0
  (`vcomiss` at `0x1400fe635`, `xmm3` is 0). `jne` at
  `0x1400fe63b` is taken for an ordered difference or a NaN
  and is the only branch into `0x1400fe725`. All `0x52e`
  ordered-equal jumps to `0x1400fe4de` and continues the
  child walk. `0x1400fe725` zeros 32 bytes at `rbp-0x92130`,
  calls `0x14002b470` with `rcx` that buffer, `rdx` the node
  `rbx`, and `r8` the child `(%rax,%r9,8)` where `rax` is
  `node+0x10` and `r9d` is that `r11d`, then calls
  `0x1402f7410` with `edx = 0x60` and the format
  `%s is blocked` (`0x14035d9ab`). `0x14002b470`
  (`subq $0x48`) tail-jumps to `0x14002b210` when bit 21 of
  `rdx+0x18` is set (`andl $0x200000`, `jne` at
  `0x14002b483`). That `jne` lands on a jump to `0x14002b210`.
  Type byte 4
  stores the word `0x30` at `(%rcx)` and returns
  (`0x14002b4ac`). A type above 4 returns with no store.
  Type 3 loads `END_NODE can't be a parent` (`0x1403570b8`),
  calls `0x140308a50`, then `0x140308af0` with `ecx = 1`.
  On a type of at most 1, let `A` and `B` be the ushorts at
  the node `+0x2e` and `+0x30`, and `C` and `D` the ushorts
  at the child `+0x2e` and `+0x30`. `B < A` and `C < D`, or
  `B >= A` and `C != D` with the child flag bit `0x200000`
  clear, or `B >= A` and `D < C`, reach `0x14002b520`. That
  arm calls `0x1402f7460` with the output buffer, the format
  `b%d` (`0x1403570d3`), and `r8d` equal to the larger of `C`
  and `D` (`cmovbl` at `0x14002b530` selects `D` only when
  `C < D`). A child type of 3 then stores the word `0x66`
  over that buffer. Any other child type leaves it. Equal
  `C` and `D` with that flag clear store the word `0x63` at
  `0x14002b606` and return. The caller zeroed 32 bytes, so
  that word is the string `c`. `0x1402f7460` (`pushq %rbp`,
  `ret` `0x1402f74c1`, next function `0x1402f74d0`) passes
  `ecx = 0x4000`, the buffer, `r8d = 0`, the format, and a
  pointer to the saved `r8` to `0x1402f66c3`, then stores 0
  at `buffer[eax]`. That callee's first call is
  `0x140308aa8`, a jump through `0x14054ce40`, whose on-disk
  qword is `0x54db96` and whose hint/name is `_errno`. A byte
  other than `0x25` calls `0x1402f4730` with that byte
  (`0x1402f7356`). `0x25` followed by `0x64` or `0x69` is the
  arm at `0x1402f6c7e`. The length dword at `-0x8(%rbp)` is 0
  for this format (`movl` at `0x1402f674e`), so the arm
  sign-extends the dword at the saved `r8`. That dword is
  `max(C, D)` (`movzwl` at `0x14002b4d9` and `0x14002b4de`,
  `cmovbl` at `0x14002b530`), in `0..65535`. The arm ORs
  `0x80` into the flag low byte and calls `0x1402f4b9b`
  (`ret` `0x1402f4f1d`, next function `0x1402f4f1e`). A
  nonnegative value clears that bit. Digits are
  `remainder + 0x30`, remainder `value - 10 * quotient`,
  quotient `(value * 0xcccccccccccccccd) >> 3`, least
  significant first, then emitted in reverse by
  `0x1402f4730`. Precision and width are both `0xffffffff`,
  flag `0x1000` is clear, and the value is nonnegative, so
  there is no pad, comma, sign, or space. A zero value stores
  one `0x30`. `0x1402f4730` (`ret` `0x1402f47b3`) stores the
  byte at `buffer[count]` because flag `0x4000` is set, then
  adds 1 to the count. The bytes are `0x62` plus those digits,
  and `0x1402f7460` writes the NUL. `0x1402f4b0b` returns a
  size and does not store through its third argument.
  `0x1402f3750` probes the stack by the size in `rax` and
  restores `rax`. A set child flag bit `0x200000` calls
  `0x1400211c0` (`0x14002b625`) or `0x140021220`
  (`0x14002b62a`). Neither returns. Each calls
  `__acrt_iob_func` (IAT `0x14054cea8`) with `ecx = 2`, logs
  `[LOG]:%d\n` (`0x140357020`) through `0x1402f46c0` with
  `0x2dc` or `0x2f2`, calls `0x1403089e8`, prints
  `ERROR: %s NOT IMPLEMENTED YET!\n` (`0x140357058`) with
  `Is_call for multiway pots` (`0x140357078`), and calls
  `0x140308af0` with `ecx = 1`. The fall-through from
  `0x1400211c0` into `0x140021220` is not reached. Type 2
  compares the parent byte at `+0x25` with 2 (`ja` at
  `0x14002b569`). Above 2, `eax` is the child byte at `+0x25`
  minus 1, and the byte at `child+0x20+eax` indexes the qword
  table at `0x1403700c0`. The tail at `0x14002b5f4` jumps to
  `0x1403088d0` with `rcx` the buffer and `rdx` that string.
  At most 2, a child street of 0 returns with no store (`je`
  at `0x14002b56d`). Otherwise `rbx` is 0 and the loop calls
  `0x1403088d0` once per street, index `child+0x20+rbx`, then
  sets `rcx` to `rax+2`, while the street is greater than
  `rbx`. `0x1403088d0` is `jmpq *0x14054d018`. The on-disk
  qword is `0x54de3e` and the hint/name is `strcpy`. The first
  six strings at the table `0x14033cf80` are `As`, `Ah`,
  `Ad`, `Ac`, `Ks`, and `Kh`, each two bytes and a NUL.
  `0x14002b210`
  (`subq $0x78`) is the bit-21 target. Type `0x0b` calls
  `0x140308a50` with `END_NODE can't be a parent` and then
  `0x140308af0` with `ecx = 1`. Type `0x0c` stores the word
  `0x30` at `(%rcx)` and returns. A type above `0x0c` returns
  with no store. Type `0x0a` logs `[LOG]:%d\n` with `0x342`
  and prints `Postflop play in multiway solver`
  (`0x1403570d8`) through the same not-implemented format,
  then exits. A type below `0x0a` calls `0x1400598b0`. That
  function returns 0 when `edx <= 0` (`0x140059bb8`).
  Otherwise it returns the maximum of the first `edx`
  uint16s at `rcx` (`vpmovzxwd` / `vpmaxsd`, and `cmovll` on
  the remainder). The `b%d` call at `0x14002b422` passes that
  path's child ushort in `r8d` and then joins `0x14002b302`,
  which can store the word `0x66`. A type below `0x0a` calls
  `0x1400598b0` on the ushorts at `parent+0x2e`, count the
  byte at `child+0x27`. Let `T` be the parent type byte and
  `U` the ushort at `child+0x2e+2*T`. Signed-below `U` with
  `U` nonzero writes `b` plus the decimal digits of `U`
  (`0x14002b418`, `r8d` is that ushort) and joins
  `0x14002b302`. Otherwise two calls use `parent+0x2e` and the
  byte at `parent+0x27`. Let `P` be the ushort at
  `parent+0x2e+2*T` and `M` that max. `P == U` and `M` signed
  above `U`, or `M` signed below `U`, join `0x14002b302` with
  no new letter. The other result stores the word `0x63`.
  `0x14002b302` repeats that max. `P == U` and the max signed
  above `U` stores the word `0x66`. Any other result returns
  with the bytes already stored. The three parent-count calls
  pass the same pointer and the same count. `0x14002b630`
  (`pushq %rbp`) is
  the next function after `0x14002b470`. The `edi`
  tested at `0x1400fe653` is the return of `0x1400c1b50`.
  Nonzero calls `0x1400c6130`. That callee's only returns are
  `0x1400c6179` and `0x1400c61c3`. `*(node)` null and the uint16
  at `node+0x28` above 1 calls `0x1401e8fc0` with
  `the node has no strategies in this tree` (`0x140359d50`) and
  returns null. Every other entry calls `0x1401e6b30`: `rcx` is
  the incoming `r8`, `edx` is the dword at that pointer plus
  `0x200`, `r8d` is the uint16 at `node+0x28`, `r9d` is the
  uint16 at `node+0x2a`, and the fifth argument is a pointer to
  the dword at `rsp+0x4c`. A null return from that call prints
  `not enough memory for the edit` (`0x140359d78`) through the
  same printer and returns null. A live pointer is returned
  unchanged when that dword is 0. A nonzero dword calls
  `0x1400c6000` with the pointer and the node, then returns the
  same pointer. The caller treats a null return as the jump to
  `0x1400f26d8`. `0x1401e6900` (`subq $0x68`, `ret` `0x1401e6b01`,
  next function `0x1401e6b30`) returns null when the dword at
  `0x14053a7e8` is 0 or when `edx` exceeds `0x80`. Otherwise it
  hashes `edx` dwords at `rcx` with FNV-1a (seed `0x811c9dc5`,
  multiplier `0x1000193`; a zero `edx` keeps the seed), xors the
  length, and probes the dword table at `0x14053a7f0` with mask
  `(capacity - 1)`. A zero slot returns null. A nonzero slot is a
  1-based index into `0x14053a800`. The object is kept when its
  dword at `+0x200` equals the length and the call at
  `0x1401e6ac9` returns 0 (`rcx` the object, `rdx` the incoming
  pointer, `r8 = 4 * edx`). Any other slot steps to the next
  index. There is no trip limit when every slot is nonzero.
  `0x1401e6b30` (`subq $0x68`, success `ret` `0x1401e7083`, next
  function `0x1401e7130`) zeros the fifth-argument dword first.
  It returns null, and leaves that dword 0, when the unsigned
  `r8d - 1` exceeds 15, when `edx` exceeds `0x80`, or when the
  unsigned `r9d - 1` exceeds `0x52d`. `0x80` and `1326` pass.
  It then calls `0x1401e6900` with that length and the incoming
  pointer. A non-null object is returned, with the fifth dword
  left 0, only when `+0x204` equals the child count and `+0x208`
  equals the width. Either mismatch returns null and allocates
  nothing. A null lookup allocates a `0x7a8`-byte block
  (`ecx = 1`, `edx = 0x7a8`) and `child_count * width` floats
  (`edx = 4`) stored at `+0x218` and not written here. `memcpy`
  copies `4 * edx` bytes from the incoming pointer onto the
  base of the block. `+0x208` is the width. The qword at
  `+0x200` is that length in the low dword and the child count
  in the high dword. `+0x750` receives `0x14053a7e0`, and that
  global is incremented. The block is stored at
  `0x14053a800[old count]` and `0x14053a7fc` becomes
  `old count + 1`. The same FNV probe then stores that new
  count into the first zero slot of `0x14053a7f0`. When
  `0x14053a7fc` equals `0x14053a7f8` and both are 0, the
  pointer table is grown to `0x40` slots (`0x200` bytes).
  When they are equal and nonzero, the slot count doubles.
  When `2 * (old count + 1)` exceeds `0x14053a7e8`, a new
  dword table is built, every block in `0x14053a800` is
  re-probed, the old table is freed, and `0x14053a7f0` /
  `0x14053a7e8` take the new base and size. A null allocation
  there frees `+0x218` and the block, writes the old count
  back to `0x14053a7fc`, and returns null. It does not clear
  the pointer-table slot or undo `0x14053a7e0`. A null float
  buffer frees the block and returns null. The success return
  stores 1 in the fifth dword (`movl` at `0x1401e706e`) and
  returns the new block. This function has no error string.
  `0x1400c6000` (`pushq %rbp`, returns `0x1400c60db`,
  `0x1400c610d`, and `0x1400c612d`) runs only on that new
  block. It calls `0x14013b4f0` with `rcx = rsp+0x20` and
  `rdx` the node, then copies `width * 4` bytes from
  `rsp+0x20 + i*0x14b8` onto `+0x218 + i*width*4` for each
  `i` below the dword at `+0x204`. A count at most 0 skips
  the copy. It then stores 0 at `+0x20c`, `+0x758`, and
  `+0x79c`. When `0x14033d828` equals `0x140479890` it calls
  `0x1401e6790`. A nonnegative dword at `rax+4` that is at
  least the street byte at `node+0x25` stores 1 at `+0x210`.
  A negative dword, or one below that street, stores 0 at
  `+0x210` when the dword at `rax` is nonzero, and otherwise
  uses the flag tests. Those tests store 1 when bit 0 of
  `node+0x18` is set. Bit 7 set with a non-null `node+8`
  stores 2 and copies `0x52e` bytes from `node+8` to
  `+0x220`. Every other flag result stores 0. The caller
  does not use this function's `rax`. `0x1401e6790` is
  `leaq 0x140353c00, %rax` and `ret` at `0x1401e6797`. The
  image dwords at that address are 0, `0xffffffff`, 0, and 0.
  `movl $1, 8(%rax)` at `0x1400fcd49` writes `+8` when
  `0x1400c63a0` returns nonzero. `movl $1, 0xc(%rax)` at
  `0x140100975` writes `+0xc` when `0x1401a1020` returns
  nonzero. Neither of those calls was entered. No store to
  `+0` or `+4` sits in the 64 bytes after any of the 72
  direct calls. The image dword at `+4` is negative, so the
  `js` above is taken, and the zero dword at `+0` selects
  the flag tests.
  `0x1400c61f0` is the next function. A live pointer copies each
  child, `4 * dword` at `result+0x208` bytes, from the
  `-0x50070(%rbp)` series onto the pointer at `result+0x218`.
  Child count 1 then loads the f32 `1.0` at `0x14035f2a0` and
  stores it through that pointer while `edx` is greater than
  the index, and `edx` there is the low half of the source
  pointer the copy loop left in `rdx`. That edge and the other
  count both call `0x1400bffa0`, store 1 at `result+0x20c`, call
  `0x1401e9020`, and jump to `0x1400f26f1`. `0x1400bffa0`'s only
  `ret` is `0x1400c01ad`, and `0x1400c0320` is the next function.
  It stores nothing when `r9d` is 0, the uint16 at `r8+0x28` is
  at most 1, or `edx` is at most 0. Otherwise `rcx` is the float
  base, `edx` is the lane count, `r8` is the node, and `r9d` is
  the action bit set. The stride between actions is
  `4 * lane count`. Each lane sums the floats whose action bit
  is clear. A set bit does not add. It sets a flag when that
  float compares unequal to 0, and `vcomiss` does that for a
  NaN as well. A lane whose flag stays clear is not written.
  A set flag and a positive ordered sum stores 0 on each set
  bit and `float * (1.0 / sum)` on each clear bit. The `1.0` is
  `0x14035f2a0` and the divide is `vdivss` at `0x1400c02b4`.
  A set flag and a non-positive ordered sum calls `0x14017c170`
  (`rcx` the node, `edx` the bit set, fifth argument `rsp+0x30`)
  and then writes that buffer, one float per action, onto each
  clear bit, and 0 onto each set bit. `ecx` is cleared once, at
  `0x1400bfff5`, so the first lane that reaches `testb $1, %cl`
  does not take it. After that call, `movl %esi, %ecx` leaves
  `ecx` equal to 1. A later lane that still has that bit set,
  and whose sum is non-positive, copies `rsp+0x30` again and
  does not call `0x14017c170`. An unordered sum takes that same
  copy and does not call. This function never stores
  `rsp+0x30`. `0x14017c170` (`pushq %rbp`, only `ret`
  `0x14017c63a`, next function `0x14017caa0`) keeps `rdx`
  unchanged and calls `0x14016f300` with `ecx` the uint16 at
  `node+0x28`, that `edx`, `r8` the 32 zeroed bytes at
  `rsp+0x30`, and `r9` the byte at `rsp+0x2f`. The zero-mask
  return of `0x14016f300` is `movb $0, (%r9)` at `0x14016f5b0`.
  `n` is that child count and `b` is the byte read back.
  `T(w) = (float(w) * C) * (float(w) * C) * 0.5`. `C` is the
  f32 at `0x140360d20` (`80 00 80 37`, `65537/2^32`), `0.5` is
  `0x140360ce0`, and `1.0` is `0x140360d00`. `n <= 1` stores
  that `1.0` at `out[0]` only: both `0x14017ca58` and
  `0x14017ca4b` load it into `xmm1` and jump to the store at
  `0x14017c614`, past the blend. Otherwise the `n - 1` values
  `T(W[i])` for `i` in `0 .. n-2` are written in order. `b == 0`
  or `n <= b` puts them at `out[1]` onward and the residual at
  `out[0]`. `0 < b < n` puts them in every slot except `b`, and
  the residual at `out[b]`. `W[n-1]` is not read. The residual
  is `0` when the sum is ordered-above `1.0` and `1.0 - sum`
  otherwise, including unordered (`vcmpnltss` immediate 5 at
  `0x14017c609`, `vblendvps` at `0x14017c60e`). The 8-wide loops
  at `0x14017c276` and `0x14017c6bc` apply that same product.
  Their bases are `out[r10+1]` (`leaq` at `0x14017c244`) and
  `out[0]` (`movq %rbx, %rax` at `0x14017c673`). The call at
  `0x1400fe7ae` passes `rcx` from the pointer at `result+0x218`,
  `edx` from the dword at `result+0x208` (`movslq` at
  `0x1400fe68e`; the `jle` does not write `rdx`), `r8` the node,
  and `r9d` the `esi` that `btl` tests at `0x1400fe4d4`. On this
  edge that `esi` is `eax` from `0x1400c21b0` (`movl` at
  `0x1400fe509`). Those label bytes are read. `set_strategy`
  stays uninstalled: the halfword pack into the node is a
  different store. The zero-`edi` edge calls
  `0x140139180`. `0x1400c1b50` returning 0 already left at
  `0x1400fe083`, so that edge is not this fall-through.
  `0x140139180` jumps to `0x14017f350` when flag bit 31 is set
  and bits 15 and 30 are clear (`jmp` at `0x14013919a`). A nonzero
  `set_equal_strats` compare continues at `0x1400fe379`, a
  different `strcmp` chain. The `set_equal_strats` match uses
  the same running and null-tree exits, calls `0x14003ad80`,
  and a nonzero result jumps to `0x1400f361c`. Zero calls
  `0x140029d90`, stores a qword 0 through the pointer at
  `node+8`, ORs `0x40` into `+0x18`, calls `0x14002f240` and
  `0x1401e9020`, and jumps to `0x1400f26f1`. That command stays
  uninstalled. The `leaq` of `set_strategy %s` (`0x14035e764`)
  at `0x140104633` is a `0x1402f7460` printer, not this check.
  The hand advance at
  `0x140180f75` adds 2 to `rsp+0x78`, `rsp+0x88`, `rsp+0x80`, and
  `rsp+0x70`, adds 4 to `r9`, and jumps back to `0x14017f4f0`
  while `r11 < W`. The omitted action is the strict
  running maximum of the temps at `rsp+0xc0`. The index
  starts at 0 (`xorl %ecx` at `0x14017f6c8`). `jbe` at
  `0x14017f6ea` keeps 0 unless temp 1 is strictly greater.
  `ja` at `0x14017f707` replaces it only when temp 2 is
  strictly greater. Equal and unordered do not replace it.
  On the three `n == 3` edges the byte at
  `[rsp+0x60] + r11` is 0 (`0x14018131c`), `%cl`
  (`0x140181624`), or 2 (`0x14018158b`). Winner 0 clears
  `r10` and `ebx` and jumps to `0x14017fa1a`, so the prefix
  does not run. A nonzero winner stores that index in `r10`,
  clears `ebx`, and enters `0x140180703`. The `movw` there
  stops when the next index is greater than or equal to
  `r10` (`jge` at `0x14018076c`). The suffix at
  `0x140180898` starts at `r10 + 1`. The same store of the
  winning index, with `r10` equal to it, is at
  `0x140180956` for index 2 when `n == 4`. The same strict
  test continues. Temp index 3 is the float at `rsp+0xcc`.
  `ja` at `0x14018093e` replaces the running max only when
  that temp is strictly greater than `xmm8`. Otherwise the
  omitted index stays 2. Temp index 4 is `rsp+0xd0`. When it
  is not strictly greater, `n == 5` stores byte 3 at
  `[rsp+0x60] + r11`, clears `ebx`, and jumps to
  `0x140180703` (`0x14018099e`). Temp index 5 is `rsp+0xd4`.
  When it is not strictly greater, `n == 6` stores byte 4
  the same way (`0x1401809df`). Temp index 6 is `rsp+0xd8`.
  When it is not strictly greater, `n == 7` stores byte 5
  (`0x140180a1d`), copies that index to `r12d`, clears `esi`
  and `ebx`, and jumps to `0x14018059f`. Temp index 7 is
  `rsp+0xdc`. When it is not strictly greater, `n == 8`
  stores byte 6 and joins that same jump. When it is
  strictly greater, `n == 8` stores byte 7, clears `esi`
  and `ebx`, sets `r13d` to 7, and jumps to `0x1401805b4`
  (`0x140180a88`). Equal and unordered still do not replace
  the running max. `je` at `0x140180972`, when `n == 4`
  after temp 3 is strictly greater, goes to
  `0x1401815ac`. That block stores byte 3, sets `r10d`
  to 3, clears `ebx`, and jumps to `0x140180703`. `je`
  at `0x1401809b3` (`n == 5`) goes to `0x140181608`,
  which stores byte 4 and sets `r10d` to 4 the same way.
  `je` at `0x1401809f3` (`n == 6`) goes to
  `0x14018165e`, which stores byte 5, sets `r10d` and
  `r13d` to 5, clears `esi` and `ebx`, and jumps to
  `0x1401805b4`. `je` at `0x140180a33` (`n == 7`) goes
  to `0x140181740`, which stores byte 6, sets both
  registers to 6, and jumps to that pack. A mismatch
  falls through to the next temp. `0x14017f74c` loads
  `rsp+0xd0`, `0x14017f76e` loads `rsp+0xd4`,
  `0x14017f790` loads `rsp+0xd8`, `0x14017f7b2` loads
  `rsp+0xdc`, and `0x14017f7d3` loads `rsp+0xe0`. The
  compare at `0x14017f7e0` is `jbe`, so temp 8 replaces
  the running max only when it is ordered and strictly
  above the survivor. `0x14018059f` subtracts `esi`
  from `r12d` and copies that difference to `r13d`. The
  difference minus 1, unsigned at most 3, jumps to
  `0x140180703`. Otherwise `0x1401805b4` packs the four
  floats at `rsp+0xc0 + 4*rsi`. `r13d` at the `leaq`
  is the count the caller left. The four halfwords use
  the same `vrsqrtps` thresholds as the eight-wide pack
  (`vpandn` at `0x1401806d6`). `andl $3` of that count
  is the flag for `je` at `0x1401806fa`. A zero low
  pair of bits joins `0x14018088a`. There a signed
  `[rsp+0xbc] <= r10d` jumps to `0x14017fd0d`. The
  other edge is the suffix at `0x140180898`. The scalar word at `0x140180762`
  is 0 when `p <= 0` and ordered, 65535 when `p >= 0.5` and
  ordered (`0x140360ce0` is 0.5 and `0x140360d50` is
  65535), and otherwise `trunc(65535 * sqrt(2p) + 0.5)`.
  `set_strategy` stays uninstalled. The 8-wide
  join at `0x14018043b` does `vaddps` of the eight floats at
  `rsp+0xc0` with themselves, then `vrsqrtps`. It stores eight
  halfwords with `vpextrw` at `0x14018054f`. `vcmpleps` at
  `0x1401804ec` is `xmm0` against those eight floats, and the
  compares at `0x1401804fa`, `0x1401804ff`, and `0x140180533`
  are the clamps below. `xmm0` is the broadcast of `0.5` from
  `0x14017f4fb` and `xmm4` is the broadcast of `65535` from
  `0x14017f504`. Neither is written again before this pack.
  `xmm14` is the broadcast of `-0.5` from `0x14017f433`.
  `[rsp+0xa0]` is the broadcast of `-3` saved at `0x14017f4a2`
  before `xmm4` was overwritten with `65535`. Both constants are
  four equal floats, so a `vmovq` of either address is two equal
  lanes. For each group of four, `x = 2p` and `y = rsqrt(x)`,
  with `y` forced to 0 when `x == 0`. One Newton step
  `(-0.5 * x * y) * (x * y * y - 3)` is `sqrt(2p)`. The word is
  `trunc(65535 * sqrt(2p) + 0.5)` from `vcvttps2dq`. `vpandn` at
  `0x14018054a` stores 0 when `p <= 0` (`vcmpleps` at
  `0x1401804ff` and `0x140180533`). Otherwise `vpor` at
  `0x140180525` stores 65535 when `0.5 <= p` (`vcmpleps` at
  `0x1401804ec` and `0x1401804fa`). Otherwise the word is the low
  16 bits of that trunc. A NaN fails both `vcmpleps` tests, and
  `vcvttps2dq` of a NaN lane is `0x80000000`, so the stored word
  is 0. The eight `vpextrw` at `0x14018054f` use the qwords at
  `0x88`, `0x78`, `0x80`, and `0x70(%rsp)`. The prologue sets
  those to `payload + 2 * width * {0, 1, 4, 5}`, and the second
  store of each pair adds `4 * width`. The store itself does
  not add the hand. After the hand, `0x140180f75` adds 2 to each
  of those four qwords, adds 1 to the hand, adds 4 to the float
  cursor, and repeats while the hand is below the width
  (`jg` at `0x140180f9e` back to `0x14017f4f0`). Low 3 bits of
  that `r12` clear jumps to `0x140181523`. There `n - 1 > r10`
  goes to `0x140180898`. That block jumps to `0x14017fa1a` with
  `ebx = r10` and `r12d = 0` when `(edx - r10 - 2)` is at most 6
  unsigned. Otherwise, when `edx > r10 + 1`, it jumps to
  `0x14017f8ca` with `ebx = r10 + 1`, which is the same eight-float
  pack starting one action later. Otherwise `r10d` becomes 2, `vmaxss` folds
  `xmm8` into `xmm3`, and the jump is `0x14017fd3b`. The
  `cmoval` is after that `vmaxss`. `vmaxss` sets ZF and clears
  CF, so the move is not taken and `ecx` stays as it was. A
  remainder of 5, 6, or 7 falls into `0x1401805b4`, which
  reloads two lanes of `65535` and of `0.5` (`vmovq` at
  `0x14018060c` and `0x140180618`) and uses the same three
  thresholds (`vpandn` at `0x1401806d6`). Its floats start at
  `rsp+0xc0 + 4 * (r12 & ~7)`.
  `[rsp+0x68]` is stored at `0x14017f4d0`. `%rbx` there is
  `payload + 4 * (((width + 3) >> 2) + 2 * (((n - 1) * width + 1) >> 1))`.
  The `sarl` of `width + 3` is at `0x14017f41c` and the `sarl` of
  `(n - 1) * width + 1` is at `0x14017f452`. The pack exit
  `0x14017fd0d` writes a byte through this second pointer. The scalar
  pack from `0x140180703` and from `0x14017fb86` through `0x14017fd09`
  writes halfwords and does not write `ecx` or `xmm3`. Two actions
  store 0 (`xorl` at `0x14018131a`, `movb` at `0x14018131c`) or 1
  (`movl` at `0x14018142c`, `movb` at `0x140181439`) at
  `[rsp+0x60] + hand` and leave that value in `ecx`. `edx == 2`
  then stores that `ecx` at `[rsp+0x68] + hand` (`0x1401812a5`).
  Three actions store the same 0 or 1 at the first pointer before
  the pack. When action 2 does not strictly beat `xmm3`, `edx <= 3`
  stores that `ecx` at the second pointer (`0x140181555`). When
  action 2 does strictly beat it, the first pointer was stored as
  2 (`0x14018158b`) and `edx <= 3` stores 2 at the second pointer
  (`0x14018156f`), then `movl $2, %ecx`. The two pointers hold the
  same omit index on these edges. The command is not ported. [assembly]
- `show_freq_locks` (`0x1401013f5`) checks the tree, then rejects an extra
  token. The chunk pointer at `0x1403b3970` stays null, so a built tree
  prints nothing and no `ok!`. There is no running check. [assembly]
- `calc_global_freq` and `calc_line_freq` divide by the card-removal
  matchup of the two root range rows: `M[i] = sum(V) + V[i] - card[c1]
  - card[c2]`, then `sum H[i] * M[i]`. A street-5 global pack is
  `0x14000c240`. Its `int16`s are a permutation of combo indexes ordered
  by `0x140018bc0`, with board-blocked and masked combos sorted first.
  Equal ranks are not tied to combo order. `0x140018bc0` ORs the four
  u16 fields of `rcx`, indexes the set-bit count at `0x1403950a0`, and
  returns 0 when that count is above 7 (`ja` at `0x140018bff`). A count
  of at most 7 dispatches through `0x140356fa0`. Those arms return a
  class dword with high byte `0x01` through `0x07`, or a dword loaded
  from `0x1403950a8` or `0x140395090` with no `orl`
  (`movl %edi, %eax` at `0x140018fc0`, and the load at `0x140018ebf`).
  `0x140019b30` publishes the four `0x1fc1`-dword tables at
  `0x1403950a8`, `0x1403950a0`, `0x140395098`, and `0x140395090`. For
  index `1 .. 0x1fc0` it stores that set-bit count and the nibble pack
  of at most five ranks. An empty slot of `0x1403950a8` then takes
  `(dword at 0x140395098[mask] << 16) + 0x4000000`, or the immediate
  `0x4030000` on a still-empty wheel key. Two further allocations of
  the same size stay in `r14` and `r12` and are not stored to a global.
  A null sixth allocation returns 0 and does not set `0x140395088`.
  `calc_global_freq` does not build that table. The sort key is this
  class dword. A flag-clear iteration does not call `0x140018bc0`, and
  the pack is not a fixed permutation of the 1081 live hands. On a fresh image `0x140389708` is null and the
  pack does not test it, so a river global frequency is not a number.
  A flag-0 river decision's own strategy fill is `0x140136040` (1081
  lanes, last action `max(0, 1-sum)`). `0x1401881a0` is the v4_small
  decoder `0.5 * (raw / 65535)^2` with the same last-action rebuild. It
  is not the divisor and a hiros node does not take it.
  `calc_line_freq` on a postflop tree (`0x1400f982c`) zeros `0x2970`
  bytes and calls `0x14008dcf0`. A type byte other than 4 calls
  `0x14008de20` at once. A hiros root is not type 4, so it does not
  take the type-4 task `0x14008ee20`. In the walker, type 3 `puts`
  `Incorrect line` (`0x140359146`) and `exit(1)`. A type other than
  0, 1, 2, 3, or 4 `puts` `impossible node_type` (`0x140359131`) and
  `exit(1)`. Those exits are not ported.
  `0x14008dcf0` compares the type byte with 4. Any other type stores
  0 as the seventh argument and calls `0x14008de20`. The UPI fifth
  argument is 0, so the `esi > 0` early-out at `0x14008dee8` is not
  taken. Type 0 or 1 is `0x14008e290`. `0x14002d6b0` returns 0
  (`0x1403950c0` is 0 and `node+8` is null), so the action bit is
  clear and the `+0.0` return at `0x14008e81f` is not taken. The
  dword at `0x1403950d0` is 0 (pointer at `0x1403705d0`), so
  `0x14008e830` calls `0x14013b4f0` on the tree. Count above 1 with
  bit 31 set loads null `*(node)` at `0x14018833f`. A returning fill
  continues at the multiply `0x14008e375`. The quotient is not
  printed.
  `0x140021820` only returns the incomplete-tree 0 or 1, and its chance
  bit `0x2000000` calls unread `0x140073ee0`. Both commands are
  installed. `calc_global_freq` (`0x1400f916d`) calls `0x14002d740`
  on the tree. `0x1403950d0` is 0, so a type-0 root calls `0x14013c9a0`.
  Street 3, 4, and 5 of that fill call `0x14013b4f0` before the copy.
  A child count above 1 with bit 31 set loads null `*(node)` at
  `0x14018833f`. A one-child street-5 fill then calls `0x14000e3b0`
  (`ret` `0x14000e5e2`), which reads the object `build_tree` published
  at `0x140389708` and returns. The UPI street-5 arm gathers with
  `0x14000c240` and calls   `0x1400128d0`. A one-child street-3 root
  returns from `0x14013c9a0` (`0x14013ca56`). Street 3 of
  `0x1400128d0` loads the flop table at `object+0x2b10` and
  `0x140003920` (`ret` `0x140003e9d`) returns the sum. The UPI
  then calls `0x14003be60`. `(tree+8)+0xc` is 0 in the
  `VirtualAlloc` slab, so street 3 falls through. Count 1 makes
  `0x14013b4f0` return, street 3 of `0x1400128d0` returns, and
  `0x14003be60` stores that sum and returns (`ret` `0x14003beea`).
  The UPI divides and prints `%.9g` at `0x14035ce3a`. The reach
  buffer at `rbp-0x64bf0` is memset before `0x14002d740`. That
  function's type 0/1 arm multiplies the buffer by the strategy row
  and does not copy ranges into it, so the product stays +0.0.
  `r:0` stores 1 at record `+0x200` (`0x14002fc4f`), and
  `index + 1 < 1` is false, so it does not recurse. Street 3 or 4
  of `0x1400128d0` then calls `0x140003920`, whose return is the
  dot of plane1[0..51] with a histogram of plane2, not the raw sum.
  A zero plane2 leaves every bin at 0, so the dot is +0.0. Count 1
  makes `0x14003be60` return +0.0 as well (`ret` `0x14003beea`):
  the one-child fill writes `width` ones and does not touch the
  next plane. `vdivss` of those zeros is NaN, and `%.9g` prints
  `nan` with no `ok!`. That print is a one-child flop or turn
  (`r:0`, street byte 3 or 4). A one-child river is the same
  quotient. Tree street is not 0, so `jne` at `0x1400f92a1` reaches
  `0x1400f95cb`, and street 5 takes `0x1400f97a5`. `0x14000c240`
  copies each memset reach plane through the combo int16s. A zero
  source stays zero. Street 5 of `0x1400128d0` stores
  `plane2[i] + sum - (bin[c0] + bin[c1])` (`vsubss` at
  `0x140013639`) and dots it with plane1. Both planes are +0.0, so
  the return is +0.0 (`ret` `0x140013b2e`). `0x14003be60` loads
  `(tree+8)+0xc`, and +0.0 falls through `jne` at `0x14003bea1`.
  Street above 4 is `0x14003bef0`. The one-child fill writes
  `width` ones and does not touch the next plane. The gather of
  that plane is +0.0, and `0x1400128d0` returns +0.0 (`vmovss` at
  `0x14003bf92`, `ret` `0x14003bf9f`). `vdivss` at `0x1400f95fd`
  of those zeros is NaN.   A longer path multiplies those same zeros: `vmulps` at
  `0x14002db81` writes the product back into the reach, and
  `jl` at `0x14002de4d` recurses at `0x14002df0f`. The type-4
  recurse at `0x14002dea3` is not a hiros node. A chance
  (`je` `0x14002deae`) calls `0x1400b4970`, which stores
  nothing while the deal qwords are 0, then continues on the
  child. A type byte above 2 and not 4 returns at
  `0x14002de59` with no store. Every decision on a check-only
  tree has one child, so `0x14013c9a0` returns. Street `<= 2`
  of `0x1400128d0` is `vxorps` at `0x140013ac0` (`ret`
  `0x140013b2e`). Street 4 calls `0x140003920` at
  `0x140012c6e` and jumps to `0x140013ac4`, the same dot.
  A zero plane is +0.0. `0x14003be60` is called on the tree,
  so a one-child root still returns +0.0. `vdivss` is NaN
  for every such path, including a terminal. A later
  decision with more than one child takes `0x14013c9a0` and
  loads null `*(node)` at `0x14018833f`. A wider root, or a
  zero width, stays at the river table. Street 4 reads
  `qword[object + 0x2970 + 8 * board[3]]`. Build fills each
  per-card table in that array, so the load is not a null qword.
  A lower street of the tree
  makes `0x14003be60` load the same float and
  take `0x14003bfa0`. Tests:
  `calc_global_freq_rejects_before_the_float`,
  `calc_global_freq_river_check_only_prints_nan`,
  `calc_global_freq_river_expands_through_the_null_table`,
  `calc_global_freq_flop_loads_the_null_combo_table`,
  `calc_global_freq_turn_check_only_prints_nan`,
  `calc_global_freq_turn_loads_the_null_combo_table`,
  `calc_global_freq_turn_bet_after_check_loads_null`,
  `calc_global_freq_terminal_divides_by_the_null_tree_object`.
  `calc_line_freq` (`0x1400f9606`) on a betting root loads null
  `*(node)` at `0x14018833f`. A one-child flop or turn `r:0` multiplies the
  memset reach, recurses once onto the other player's flop node,
  and that depth-1 terminal returns +0.0 from `0x1400128d0`. A
  one-child river takes the same postflop arm (`jne` `0x1400f982c`):
  the reach is memset, `0x14008dcf0` stores 0 as the seventh
  argument, and the depth-1 node calls `0x1400128d0`. Street 5 of
  that reducer returns +0.0, `vmulss` by the 1.0 sixth argument
  stays +0.0, and `0x14003be60` returns +0.0. The
  UPI divides by `0x14003be60` (`+0.0`) and `%.9g` prints `nan`.
  A longer path stores one more at `0x14002fc4f` per token after `r`.
  `esi` starts at 0 (`xorl %r11d` at `0x1400f9831`; matchups does
  the same with `%r10d` at `0x1400f913f`). While `record+0x200 > esi`
  the node is type-dispatched. One child makes `0x14013b4f0` return,
  and the multiply writes the zero reach back. The dword at
  `*(0x1403700b0)` is `.bss` `0x14037f16c`. `.text` only loads that
  slot, so `r8` is 0 and every level reads `record[0]`, which is 0
  on a one-child line. The call with `esi == count` is the next
  child and takes `0x1400128d0` (`je` `0x14008e868`). A zero reach
  returns +0.0 on every street, `vmulss` by the `1.0` sixth argument
  stays +0.0, and the same quotient is NaN. A fold or showdown on
  the path is type 3 (`0x14008ebb7`): `puts` `Incorrect line`
  (`0x140359146`) and `exit(1)`. A chance on the path is not this
  install. A later action with more than one child, reached through
  one-child actions, loads null `*(node)` at `0x14018833f`.
  Tests: `calc_line_freq_rejects_before_the_walk`,
  `calc_line_freq_calls_the_line_walk`,
  `calc_line_freq_flop_prints_nan`,
  `calc_line_freq_ip_flop_root_stays_nan`,
  `calc_line_freq_ip_flop_bet_loads_null`,
  `calc_line_freq_turn_check_only_prints_nan`,
  `calc_line_freq_river_check_only_prints_nan`,
  `calc_line_freq_river_showdown_exits`. `calc_matchups_line`
  (`0x1400f8f00`) takes the same rejects. Its postflop arm
  (`0x1400f913a`) calls `0x14008dcf0` on the tree with the same
  fifth and sixth arguments, then prints that sum at `0x1400f9053`
  with `%.9g`. It does not call `0x14003be60`. The same one-child
  flop, turn, or river walk returns +0.0, so the line is `0`.
  The river arm is the same `jne` `0x1400f913a` and the same
  `0x14008dcf0` return; this command does not divide. A betting root loads
  null `*(node)` at `0x14018833f`. Tests:
  `calc_matchups_line_rejects_before_the_walk`,
  `calc_matchups_line_calls_the_line_walk`,
  `calc_matchups_line_flop_prints_zero`,
  `calc_matchups_line_river_showdown_exits`,
  `calc_line_freq_river_check_only_prints_nan`,
  `calc_line_freq_turn_check_only_prints_nan`. [assembly]
- `show_strategy_pp` (`0x1400f81f6`) reads one path. `0x140345fe8` is
  null, so the display-iso sentence is not taken. There is no running
  check. A null tree is `missing/incorrect tree`, a missing token is
  `incorrect or missing argument`, a path count of `-1` is `incorrect
  path`, and a type byte above 1 is `incorrect node`. A decision calls
  `0x14013b4f0` on the root (`rdx = 0x14033d828` at `0x1400f8321`).
  Bit 31, a child count above 1, and a nonzero width tail-jump to
  `0x1401881a0`, which loads null `*(node)` and faults at
  `0x14018833f`. One child returns from `0x14013b4f0`. Root street
  above 2 calls `0x1401eb480`. Street byte 3 makes `0x140121b70`
  copy six bytes and return (`ret` `0x140121d79`); its table arm is
  byte `+5` above 3. `load_show_rows` then returns. `r:0` leaves
  record `+0x204` and `+0x208` at 0 (`memset` of `0x210`, and the
  success exit stores the street only at `+0x20c`), so `0x140120f70`
  takes the copy at `0x140121280` and returns (`ret` `0x140121484`).
  The printer then calls `0x14011efa0` with the six-byte record as
  the fifth argument. Byte `0x1404cd6b1` is 0, so street 3 jumps to
  `0x14011ec50`. `0x140016720` (count 3) returns the non-board pairs.
  The cold dword at `0x1404cd6b4` allocates `0x3e28` bytes per slot
  through `0x140148850`. `river_slot` (`0x14001ff40`) returns
  `1326 + min * (min - 101) / 2 - max`, which stays in `0..=1325`
  for two distinct cards in `0..=51`, so the fill stays inside that
  buffer. `0x140015040` has no call and returns at `0x140015624`.
  `0x140015640` is called with `edx = 0x52e` and `r9d = 5`. The
  first record's cards are the words 50 and 51 at `0x140339140` and
  `0x140337c80`. `1326 & 3` is 2, the dword is 1, and `r9b == 5`, so
  `jne` `0x140016110` calls `0x140018bc0` at `0x140016179`.
  `build_tree` calls `0x140002030` at `0x1400f4b16`, which calls
  `0x140001770`, whose first call is `0x140019b30`. That publishes
  `0x1403950a0` and returns 1, so the evaluator returns a class
  dword. `0x140007040` then sorts the `0x52e` records in place and
  returns at `0x14000761e`. The pair loop is `C(49,2)` and
  `0x14011ec50` returns. `0x14011dc00` allocates the `0x2970` slots,
  copies the sorted words, and returns at `0x14011e133`. Street
  byte 3 calls `0x140016700`, which tails into `river_slot` and
  returns, then `0x14001a4f0`, which returns at `0x14001aa5b`.
  The pair loop is `C(49,2)`. Each call adds
  `1 + 1081 - (hist[a] + hist[b])` into the second `0x14b8`
  buffer for the 1,081 combos in slots `245..=1325`. A card is in
  at most 51 combos, so each of those lanes is at least 980. The
  in-place `vaddps` doubles both buffers, then `0x14011f0b4`
  multiplies the second by `0x1403367c0`. All 1,326 floats there
  are `1.0`, and `0x14011efa0` returns at `0x14011f3db`. The
  printer builds `0x52e` twelve-byte records and calls `qsort`
  (`0x140308858`, `edx = 0x52e`, `r8d = 0xc`, comparator
  `0x140026470`), which returns. One child takes `jbe`
  `0x1401ebde8`: `0x140120f70` has copied the ones fill, the add
  at `0x1401ebb66` leaves `1.0`, and record `+8` is not `+0`, so
  `ja` at `0x1401ebc11` calls `0x1402f7390` (`%s:   ` at
  `0x140364a95`). The `%f` is not printed. A zero child count
  skips that call and reaches the newline. Street byte 4 makes
  `0x140121b70` load `0x140346140` at `(%r8) * 0x34 + board[3]`.
  `r:0` leaves `(%r8)` at 0, so the index is the turn card
  (`0..=51`) and the dword stays inside `.data`. `cmpb $0x4` /
  `je` `0x140121d50` then `xorl %ecx, %ecx` and `ret`
  `0x140121d79`. `0x14011efa0` takes `je` `0x14011f4a0`: eight
  steps of six calls, 48 calls of `0x14001a4f0`, then `jmp`
  `0x14011f0b4`. Those lanes stay nonzero, so one child calls
  `0x1402f7390` the same way. The `%f` is not printed. Street 5
  still uses the second table index in `0x140121b70`.
  Tests:
  `show_strategy_pp_rejects_before_the_fill`,
  `show_strategy_pp_calls_load_strategy`,
  `show_strategy_pp_flop_calls_the_copy`,
  `show_strategy_pp_turn_calls_the_record`. [assembly]
- `show_win_evs` (`0x1400f8375`) reads a player, then one path. A null tree
  is `missing/incorrect tree` before the running check. A running solver
  is refused before the token. A missing token is `incorrect or missing
  argument`. `0x1400c5030` accepts only `OOP`, `hero`, `0`, `IP`,
  `villain`, and `1`. A path count of `-1` is `incorrect path`. A type
  byte other than 3 is `incorrect node`. The multiway bit is clear.
  The set and clear arms of bit `0x10` at `+0x19`, including the equal
  pot-short arm at `0x1400f8825`, all load `*(node+8)`. That pointer is
  null, so no EV line is printed. Tests:
  `show_win_evs_rejects_before_the_payload`,
  `show_win_evs_loads_the_null_payload`. [assembly]
- `solve_partial` (`0x1400fb147`) on a built `auto` or `v4_small` tree
  runs the one-thread arm of `0x14018c8b0`: `t` is the pass index plus
  one, restarting at 1, and it stops when the f32 `oop_mes` gap is at
  or below `pot_d * recalc[street-3]` or the grandchild-street cap is
  hit (river 100/2500). `pot_d` is `2 * min(+0x2e, +0x30) + +0x32` with
  `+0x38` still 0, so one-argument `set_pot` makes the threshold 0.
  The image thread dword is 1, so `0x1402ca500` is not called.
  `explo_partial` (`0x1400fb33f`) prints that same gap with `%f` and
  no `ok!`. Tests: `solve_partial_river_root_stops_at_2500`,
  `solve_partial_stops_when_the_gap_is_under_the_threshold`,
  `explo_partial_prints_the_mes_gap`. [assembly]
- `solve_all_splits` (`0x1400fb642`) memsets `0x2970` zeros and calls
  `0x14011d210`. `turns` loads the float at `0x140346030`, passes a null
  settings pointer, and `r9d = 3`. `rivers` loads `0x140346034`, passes
  `0x140346028`, and `r9d = 4`. The walk calls `0x14013b4f0` on a
  decision before any chance. Child count above 1 with bit 31 set, the
  other selector bits clear, and a null payload loads `*(node)` at
  `0x14018833f`. Any other flag arm of that fill is not that tail. A
  count of at most 1 returns. A chance below the target recurses.
  `turns` leaves a chance of street at least 3 to `0x140117410`. The
  zero reach makes that gap 0, so bit 39 stays clear and `0x140050460`
  does not write. `rivers` on street 4 calls `0x140118eb0`: settings
  `+0x14` is 1, `0x140479bc0` is 0, and the copy zeros the qword at
  `+0x1c` (the rare float at `+0x20`). `0x140117b10` returns 3: the
  reach sums stay 0, the ratio slots stay the initial `-1`, and
  `vcomiss` of settings `+0x18` against the `1.0` at `0x14035fa70`
  takes `jbe` with `edx = 3`. `0x1401194cb` returns that status.
  `0x14002d0a0` returns the pot word. `0x140117410` with arg5 1 builds
  the type-4 wrapper (`0x14010f090`): child 0 is the chance, the
  payload is the zero pair, and bit 31 is set again by the
  `0x14003b080` mask. `0x1401077d0` returns 0 because `+8` is null.
  `0x140030320` calls `0x140087630`, which calls `0x14007fea0`. The
  wrapper is type 4 and child 0 is not, so `0x140080f27` calls
  `0x14013b4f0`. Bit `0x200000` and bit 33 are clear, the width is
  `0x52e`, and `*(node)` is the live `0x2970` payload, so both planes
  are copied and the fill returns (`0x14013bc39`). `0x140080f8a`
  calls `0x1402ca500` with worker `0x140087c80`. That dispatch calls
  `0x1402ca300` before the worker. The first `0x1402f3820` returns the
  payload (`malloc(0x88)` plus 8) after the once-init at `0x1402f3870`
  returns. `0x1402ca300` returns 1. `0x1402d2e20` overwrites TLS index 0
  with that payload. `0x1402d2ff0` calls `0x1402f3820` again. The
  capacity qword is 0 and `+0x10` is 1, so `0x1402f39a4` calls realloc
  (`0x140308bd0`, IAT `0x14054cd40`) on the payload, which is not the
  malloc base. The worker is not reached. A check-only river has no chance. The counter delta is 0, so
  `INFO: rare lines resolved` is not printed, then `reply_ok`. Tests:
  `solve_all_splits_river_board_does_not_resolve`,
  `solve_all_splits_river_bet_loads_null_payload`,
  `solve_all_splits_turns_river_bet_loads_null_payload`,
  `solve_all_splits_rivers_calls_the_classifier`,
  `solve_all_splits_pio_cfr_calls_the_strategy_fill`. [assembly]
- `solve_partial` reaches `reply_ok` only when `0x14011d570` returns 0.
  The arguments are the tree, the path, `pot_d * recalc[street-3]`, and a
  settings pointer. That return is `0x140116b80` (`ret` at `0x140116dfc`;
  the tail `jmp` is at `0x14011d6dd`). It returns only `0`, `0xa`, `0xb`,
  or `0x13`, and it does not call `postflop_iteration`, `step_done`, the
  multiway walk, or the solver thread. `0xa` is `0x14003af00` returning 0
  (`je` at `0x140116c73`). `0xb` is a zero street on the first node together
  with a reached street of at most 2, a zero child-count word, or a
  grandchild street outside 3, 4, and 5. `0x13` is `0x140057b90` returning 0
  (`je` at `0x140117216`). `0` is the join when `0x14010ab70`'s float is not
  above the scaled threshold (`ja` at `0x140116d3a` not taken), and also
  when flag bit `0x2` of the child is clear and the saved `r9d` is 0.
  The threshold path clears the low two flag bits (`andq $-3` at
  `0x140116d7d`) before returning 0. The early zero does not.   The loops
  taken when the compare succeeds call `0x140108160` (`ret` at `0x14010837a`) and
  `0x140030320`, whose float is the gap `mes_gap_at` returns. The fifth
  argument of `0x14011d570` is the dword 0 stored at `0x1400fb2c4`, so
  `vcomiss` at `0x140117229` takes the loop at `0x140117346`. `0x140108160`
  sets flag bit 39 (`btsq $0x27` at `0x1401081b9`). When bits 15, 30, and
  31 are exactly bit 31, it calls `0x14018c8b0` once and skips the loop.
  Otherwise it runs `r8d` passes, the counter moving from `edx + 1`
  through `edx + r8d`. Bit 15 calls `0x1400af0f0`: player 0's float is
  the counter, and player 1's float is `xmm3` divided by the second
  float at the fifth argument (`0x14003e8b0`, `1.0` while flag `0x1000`
  is clear). `vcvttss2si` is that player's `t`. Bit `0x2000` tail-jumps
  to `0x1400976e0`; the clear bit tail-jumps to `0x14009f0c0`. Bit 30
  calls `0x140198530` with `t` the counter, then `0x14002f200`, which
  stores nothing on a type other than 2 or 4. The other arm divides
  `xmm3` by the two floats and calls `0x14008f4e0` (`0x1400a70d0` when
  bit `0x2000` is set). Both divisors are `1.0`, so both players use the
  open step for all `r8d` calls. `eax` on every arm is `edx + r8d`. The open
  step is `1.0` / `0.75` / `0.65` for streets 3 / 4 / 5, and the zero
  loop replaces it with `max(5 / (5/step + 1), 0.2)` when
  `prev * 0x3f7ae148 < gap`. Tests:
  `solve_partial_v4_large_river_runs_to_the_cap`,
  `solve_partial_pio_cfr_river_runs_to_the_cap`,
  `solve_partial_original_pio_river_runs_to_the_cap`.
  `0x1400af0f0` is the dispatcher in the algorithm table above (`ret` at
  `0x1400af1bf` and `0x1400af1da`). `0x14009f0c0` (`ret` at
  `0x14009f4dc`, last jump at `0x1400a5c20`) switches on the type byte.
  Type 3 calls `0x14007ec70` (`ret` at `0x14007f4a9`). Bit 35 of
  `node+0x18` is tested first (`btq $0x23`). Bit 12 is tested only when
  that bit is clear, and that arm tail-jumps to `0x14007dfd0`
  (`0x14007f094`). When the first `0x1400038c0` is not 2, each lane of
  the first buffer becomes the second buffer times a scale. The scale is
  the float at `[node+8] + 4*(fifth dword)` when the second getter equals
  that dword (`vmovss` at `0x14007f550`), and otherwise the negation of
  the ushort at `node+0x2e + 2*(fifth dword)`. The count is the ushort at
  `+0x2a`. The bit-35 arm (`jb` at `0x14007ecb5`) multiplies each lane
  of the fourth argument by the plane at `(node+8) + player * 0x14b8`
  (`imulq $0x14b8` at `0x14007f0b7`, `vmulps` at `0x14007f174`). A zero
  sixth dword calls `0x14000f250` at `0x14007f580` and then still
  multiplies. That plane is not filled in this function. Flag `0x1000`
  (`andl` at `0x14007ecbb`) tail-jumps to `0x14007dfd0` at `0x14007f094`.
  Player 0 loads the floats at offsets `+0`, `+8`, and `+0x10` of
  `node+8`. A nonzero player loads `+4`, `+0xc`, and `+0x14`. Fold
  stores the input times the middle float, or the first float when the
  second `0x1400038c0` equals the player. The showdown store at
  `0x14007e4da` is `s1 * first + s2 * third + (in - s1 - s2) * middle`.
  `0x140010a00` is the flag-`0x1000` scratch fill, called from
  `0x14007dfd0` when the getter returns 2. Street byte 5 orders board
  bytes `+3` and `+4`, calls `river_slot`, and loads `0x140389708`
  with no null test before `0x14001eb00`. A fresh image faults.
  Street 4 multiplies both scratches by `1/44` (`0x140356f80`).
  Street 3 multiplies them by `1/990` (`0x140356f88`). `0x14007dfd0`
  then stores `first * s1 + third * s2 + middle * (reach - s1 - s2)`.
  A getter other than 2 stores `reach * middle`, or `reach * first`
  when the second getter equals the player. `0x14001eb00` (`ret` at
  `0x14001f2a5`) is that river fill. A count above `0x52d` returns.
  Each group's word `+2` adds its reach into the card bins at
  `rsp+0x100`. Scratch A is `xmm5 - (side[c0] + side[c1])` and scratch
  B is `(group sum + reach) - (bin[c0] + bin[c1])`. `xmm5` then takes
  the group sum and the bins are added into the side table at
  `rsp+0x20`. A zero sixth dword writes the fifth argument as
  `reach[i] + xmm5 - (side[c0] + side[c1])`. It does not test record
  `+6` and it does not multiply by `0.5`. The caller faults on a null
  `0x140389708` before this runs. `0x14001f2e0` (`ret` at
  `0x14001f975`) adds into the same two scratches. A count above
  `0x52d` returns. A group whose word `+2` is `<= 0` skips the group
  and still folds its bins into the side table. Scratch A becomes
  `old + xmm3 - (side[c0] + side[c1])` (`vaddss` at `0x14001f597`,
  `vsubss` at `0x14001f5b0`, store at `0x14001f5bd`). Scratch B becomes
  `old + reach + group_sum - (bin[c0] + bin[c1])` (store at
  `0x14001f5d7`). `xmm3` then takes the group sum (`vaddss` at
  `0x14001f6ba`). A zero sixth dword adds
  `reach + xmm3 - (side[c0] + side[c1])` into the fifth argument
  (`vmovss` at `0x14001f82b`, store at `0x14001f83e`). A nonzero sixth
  dword skips that write (`jne` at `0x14001f7be`). It does not test
  record `+6` and it does not multiply by `0.5`.
  `showdown_values` is unchanged. The getter-returned-2
  arm of `0x14007ec70` itself is the equal-investment showdown in the
  following bullet. `0x14000f250` branches on `byte[r8+5]` as written
  with the kind-6 call. A type
  above 4 reaches `exit(1)` at
  `0x1400a20f6`. It does not write the qwords at `node+0` or `node+8`.
  The type 0/1 arm loads `node+0` at `0x1400a2d2b` and stores floats
  through that pointer (`vmovups` at `0x1400a300a`). Flag bit
  `0x4000000` with a nonzero width loads `(node+8)+0x530` and only
  reads it. The stored lanes are not a reduced formula. The unread
  bodies are `0x1400976e0`, `0x1400a70d0`, `0x14008f4e0`,
  and `0x14018c8b0`. A return of 0 is
  not one iteration. [assembly]
- `0x14001bdc0` (`ret` at `0x14001c355`) is the river showdown walk. The
  count at `[rbp+0x30]` must be `<= 0x52d` (`jg` at `0x14001be2f`
  returns). It zeros `0x100` bytes at `rsp+0x20` and at `rsp+0x120`.
  `xmm4` is `0.5` from `0x140357000` (file bytes `00 00 00 3f`). A group
  length at `record+2` that is `<= 0` skips that group. A reach that
  compares equal to 0, or is unordered, stores `-(side[c0] + side[c1])`
  from the still-zero side table. An ordered nonzero reach enters
  `0x14001c360` (`jne` at `0x14001beb0`). `cmpw $0, record+6` /
  `jne` at `0x14001c36b` leaves to `0x14001c856` when that word is
  nonzero. That arm stores `xmm1 - (side[c0] + side[c1])` (`vsubss` at
  `0x14001c888`) and does not multiply by `0.5`. After the group,
  `vaddss` at `0x14001cbea` adds the summed reach into `xmm1`, and each
  combo's reach is added into both side slots (`0x14001cbff`,
  `0x14001cc0d`). The zero arm adds the reach into the bins at
  `rsp+0x120`, indexed by the bytes at `record+4` and `record+5`, and
  sums those reaches into `xmm7`. Each combo then stores
  `((xmm7 + reach) - (bin[c0] + bin[c1])) * 0.5 + xmm1 - (side[c0] + side[c1])`
  (`vmulss` of `xmm4` at `0x14001c501`, `vmovss` at `0x14001c514`).
  After the group, `xmm7` is added into `xmm1` and the bins are added
  into the side table (`vaddps` at `0x14001c76d`), then the walk
  continues at `0x14001c030` (`leaq (%rdx,%rsi,8)` advances by the
  word at `+2`). That is the strength-ordered card-removal showdown
  with tie weight `0.5`. `showdown_values` has that shape for equal
  investment. The word at `record+6` is written by the river-slot task
  `0x140005d10`. `0x1400083e0` packs arg1, arg2, arg3, and a stack
  pointer into `ymm3`, stores that block at `0x100(%rsp)`, and calls
  `0x1402ca500`. The wrapper calls the task with `rcx` equal to that
  block (`movq %rsi, %rcx` / `callq *%rbx` at `0x1402ca546`). The task
  reads the object from `0x10(%rcx)`. After `movq (%rcx), %rcx` the
  entry reads the u16 at that new `(%rcx)` and the byte at `+2`, then
  calls `0x1402ca750` and `0x1402ca780`. The prefix indexes the qwords
  at `0x14036ffc0` and `0x14036ffd0`. That prefix does not name the
  permutation later stored at `0x140389708`. The call at `0x140009f78` passes
  that object in `r8`, and `0x140009fbe` stores it to `0x140389708`.
  Records are `qword[object + 8*slot] + index*8`. The start dword
  showdown reads is stored at `object+0x2b18+4*slot` (`movl` at
  `0x1400063d3`). Word `+2` on the low index of an equal-strength run
  is the run length (`movw %cx, 0x2(%rax)` at `0x1400066d1`). The
  predicate `0x140003ea0` (`ret` at `0x14000414c` and `0x140004159`)
  gets the 12-byte table, the high index, and the low index. The count
  is `high - low + 1`. Count 0 returns 0. Count 1 returns 1 with no
  card test (`jle` at `0x140003ecb`). A wider run returns 1 when the
  words at table `+4` and `+6` of every hand in `[low, high]` share a
  bit, or when the count is 3 and `popcnt` of those six bits
  (`0x1400ba630`, `popcntq %rcx`) is 3. A nonzero return stores the
  immediate 1 at that low record's `+6` (`movw` at `0x140006713`). A
  length-1 close takes `je` at `0x1400066d9` and still reaches the same
  call through `0x140006770`, so the first records of a one-hand run
  get `+6 = 1`. A shared-card run and a one-hand run both have an empty
  card-removal chop, so `xmm1 - (side[c0] + side[c1])` matches the half
  tie. The second call at `0x140006a39` runs only when the saved return
  at `0x34(%rsp)` is already nonzero. It rewrites `+2` upward from 1
  across that wider window when the wider window also returns 1. Hands
  that share a card cannot be dealt together, so that rewrite does not
  change the card-removal value. `showdown_values` is unchanged.
  `0x1400057a0` (`ret` at `0x140005c6e`) orders that 12-byte table before
  the run walk. The key is the unsigned dword at offset 0
  (`movl (%rbp,%rsi,4)` at `0x140005805`, stride `index * 12`). The
  partition compares with `jb` and `jae` (`0x140005826`, `0x14000582c`).
  A run of equal keys is what the length at `+2` counts.
  The start dword stored before that sort is the count of zero keys.
  `0x140005d10` reads task+8 (`movq 0x8(%rcx)` at `0x140005d29`, saved at
  `0x48(%rsp)`) and compares those dwords with zero (`vpxor` at
  `0x140006072`, `vpcmpeqd` at `0x14000609c`). `vpandn` at `0x1400060a4`
  forces a key to 0 when that dword is 0. A card id above 51
  (`cmpw $0x33` / `ja` at `0x140005fb8`) stores 0 (`xorl` at
  `0x140005fc8`). Both ids at most 51 go to `0x140006790`, which stores
  0 on a board hit (`je` at `0x140006794`) and stores 1 on a miss
  (`xorl $1` at `0x1400067ee`). The count is the horizontal sum of those
  zeros (`vmovd` at `0x1400063be`) plus `adcl $0` when the keys at
  `0x3e80(%rsp)` and `0x3e8c(%rsp)` are below 1. It is stored at
  `object+0x2b18+4*slot` (`0x1400063d3`) before `0x1400053e0`. That call
  leaves a zero key unchanged (`je` at `0x1400054d4` to `0x14000553e`)
  and writes the evaluator's return only for a nonzero key
  (`movl %eax, (%rsi)` at `0x14000553c`). `0x140018bc0` returns 0 when
  the set-bit count at `0x1403950a0` is above 7 (`ja` at `0x140018bff`,
  `xorl %eax` at `0x140018ec8`), so the evaluator can add zeros the
  start count did not include. `0x140001770` fills the mask with the
  integer 1 at `0x140356d98` when both range pointers are null, and
  otherwise keeps a combo when either plane is not 0.0 (`vorps` /
  `vandps` at `0x140001889`). `1326 - start` is that zero count.
  `deal` is unchanged.
  `0x1401f15ea` writes a different object's `+6` and is not this word.
  When the sixth dword is 0, the epilogue writes the
  fourth argument: `reach[i] + xmm1 - (side[c0] + side[c1])`
  (`vmovups` at `0x14001c175`, `vmovss` at `0x14001c1d9`). `xmm1` and
  the side table are the accumulators the value walk already updated,
  so that store is the card-removal matchup of the reach. A nonzero
  sixth dword skips it (`jne` at `0x14001c061` to the `ret` at
  `0x14001c355`). The getter-returned-2 arm calls `0x1400177a0` at
  `0x14007f5ab` with the reach, the value buffer, the walk's second
  argument, and the board. Street byte 5 calls `0x14001bdc0` at
  `0x140017afc` with that reach, that value buffer, that second
  argument, and the walk's sixth dword. Street byte 3 builds every
  unordered pair of the 49 off-board cards (the list ends at
  `0x990(%rsp)`, `C(49,2)` pairs) and adds each through `0x14001e210`,
  then multiplies the 1,326-float value buffer by the float at
  `0x140356f88` (`vbroadcastss` at `0x140017cd6`). Those bytes are
  `5e 65 84 3a`, f32(`1/990`). Street byte 4 does the same over the
  48 off-board cards and multiplies by `0x140356f80` (`8c 2e ba 3c`,
  f32(`1/44`), `vbroadcastss` at `0x1400182c8`). A zero sixth dword on
  either of those arms calls `0x14000f250` into the second argument
  and then forces the sixth dword to 1 (`0x1400184cd`, `0x1400184e6`).
  `1/45 * 1/44 = 1/990`, which is the expanded flop-then-turn chance
  weight, and `1/44` is the turn chance weight. After `0x1400177a0`
  returns, a nonzero width replaces each lane with
  `W * F + (W - M) * C` (`vsubps` / `vmulps` / `vmulps` / `vaddps` at
  `0x14007f666`). `W` is the lane `0x1400177a0` left in the value
  buffer, `M` is the walk's second argument, `F` is the float at
  `(node+8)+8`, and `C` is `float(uint16[node+0x2e])` with no player
  index (`movzwl` at `0x14007f5bf`, `vmovss` at `0x14007f5cb`). The
  same three operations are the scalar tail at `0x14007f859`. `F` is
  the float already stored as `float(uint16(+0x2e) + packed)`. With
  equal chip shorts that is `pot + invested` and `C` is the invested
  short, so `W * (F + C) - M * C` is the equal-investment showdown
  when `W` is `win + 0.5 * tie` and `M` is the matchup. A river
  reached with a nonzero sixth dword does not refill `M` here. The
  fold arm, on a zero sixth dword, does call `0x14000f250` into that
  same second argument before the multiply (`je` at `0x14007ece4`).
  `showdown_values` is unchanged.
  [assembly]
- `go` calls `0x1401a1e80` with the tree, `0x140345fe8`, the path buffer, and `0x400`. A nonzero return formats `blocked node %s: storage the solver can't step (rebuild_tree with the v4_small algorithm first)` and jumps to the script abort. That arm stores no strategy. The finder returns 0 when the dword at `0x140370560` is 0 and `0x14006b8c0` returns 0, when the node is null or not type 4, when bit `0x20` of `+0x1a` is set, when the street byte is at most 2, when `0x14019bdf0` returns 0, or when the walk finds no storage hit. `0x14019bdf0` and `0x14019b730` return 1 for a type 0 or 1 node whose `+8` is non-null and whose u16 at `+0x52e` is nonzero, and for a type 2 node with bit `0x2` of `+0x1b` when `0x14006b8c0` returns nonzero. Type 3 returns 0. A zero return from `0x14019bdf0` also stores 0 at `[0x140370560]`. The storage hit is `0x1401866a0` returning 0 on that same type 0 or 1 node. The return is 0 unless `(flags & 0x280000000) == 0x80000000`. That match with a null payload returns 0 only when the action count is above 1. A hit writes the path in `0x1401ef700`: the format at `0x140364c83` is `r`, and each saved child index is appended with `:%s` (`0x140364c8f`) after `0x14002b470`. The unrolled hits pass a count of 1, 2, 3, or 4. The recursive hit passes the nonnegative depth from `0x14019a110`, which starts at 5 and returns -1 when it finds nothing. `0x14006b8c0` is 0 while the qword at `0x140395180` is 0, and the mask word stays 0, so the error does not fire on a hiros tree. Frequency-lock errors do not fire either.
  `explo_partial` prints `%f` from `0x140116790` and no `ok!`. That float
  is not `Game::exploitability`. It is installed: see the `solve_partial`
  bullet.   `solve_all_splits` is installed for a check-only river and for
  `turns` on a chance of street at least 3: the reach memset is zeros,
  so `0x140117410` does not iterate and `0x140050460` does not copy
  back. A decision with more than one child calls `0x14013b4f0` first.
  `rivers` on a street-4 chance returns from `0x140117b10`.
  `0x1402d2ff0` then calls realloc (`0x140308bd0`) at `0x1402f39a4`
  on the payload.
  `solve_zero_reach` (`0x1400fb4ab`) and `zero_reach_check`
  (`0x1400fb4ba`) share the body at `0x1400fb4da`. The UPI rejects and
  the option words are installed. A null tree is `missing/incorrect
  tree` before the running check. `0x140044400` returns 0 while
  `0x1403950b0` and `0x140395180` are 0, so the blocked-lines sentence
  is not taken. A missing token is `incorrect or missing argument`. A
  path count of `-1` is `incorrect path`. `solve_zero_reach` accepts
  `acc` (finite and strictly above 0) and `gainb`. `zero_reach_check`
  accepts `altbest`, `altexit`, and `altslack` in their place. Both
  then accept `nonear`, `near` (finite, at least 0), `nojoint`,
  `noconvert`, `nearverify`, `nearwarm`, `noaltexit`, `altexit`,
  `noaltslack`, `altslack`, `noaltbest`, `altbest`, `nojrelease`,
  `jrelease`, and a `%f` token strictly above 0. `0x140117b10`
  returns 2 when no chance on the path has a street byte above 2
  (`movl $-1` at `0x140117bd9`, `js` at `0x140117dac` to `movl $2`).
  The string table at `0x14035f1a0` makes that `status: no_split\n`
  (`printf` at `0x1400fb817`). `zero_reach_check` returns that 2 from
  `0x14011d330` (`test` at `0x14011d38b`). `solve_zero_reach` calls
  `0x140118eb0` after `0x1402c6d00` reads the thread-count dword.
  The rare float copied from `0x140346048` (settings `+0x20`, image
  `0.05`) is above 0, the dword at record `+0x22c` is 0, and
  `cmpb $4, 0x25(%rbx)` at `0x140119005` loads the null pointer
  `0x140117b10` left at record `+8`. A rare float of 0 takes `jbe`
  at `0x140118ff6` and returns 2 without that load. A chance with
  street above 2 is classified in `0x140117b10`. `0x140106980`
  truncates the path count to that 1-based step and `0x14002df60`
  walks it. Each later action divides the acting reach by the parent
  reach on the child board. The chance reach over that parent is the
  ratio at record `+0x240` (OOP) and `+0x244` (IP). A fraction below
  settings `+0x18` (`0.001`) fills the small-action slot and the
  single flag. `seta` of the OOP ratio against the IP ratio stores
  the player flag (1 is IP). Equal ratios stay OOP. The smaller
  ratio against the threshold returns 3 (`not_zero_reach`) or 4
  (`both_zero`). Either return with a positive step prints
  `player:`, `depths:`, and `relative_mass:` (`%.6g`) and no `ok!`.
  Street 3 in `0x140118eb0` takes `0x140119660` back to the rare
  check, then returns that status. `0x1401194cb` is `movl %r14d, %eax`
  and `ret`. Street 4 with a nonnegative `+0x22c` and a rare float
  above 0 enters `0x1401197b0`. Status 3 copies the 0x260 record at
  `0x14011a96a` and returns when that rare float is at most the
  chosen ratio. A greater rare float, and status 4, enter
  `0x140119898`. `0x1402c6d00` reads the thread-count slot. Its key
  at `0x140353fc0` has a null `+0x10`, so `0x1402f3820` assigns an
  index and `memset`s `key[0]` bytes (`0x80`). The qword at `+0x50`
  stays 0 and the fallback dword at `0x140354180` is 1, so the count
  is 1 and `jg` to `0x14011b6d5` is not taken. The flag key at
  `0x140346120` is the same getter with a 4-byte zero fill, so
  `jne` to `0x14011b703` is not taken. `0x140308bb8` is `calloc` and
  `0x140308bc8` is `malloc`. A nonnegative other-player index that is
  still short of the chance step walks `0x14011b800` (`0x14002df60`
  only) and jumps to `0x140119c52`. Otherwise
  the chance calls are `0x140042770` (no store: bit 2 of `+0x1b` is
  clear and there is no type 4), `0x14010c4f0` (returns on a null
  `+8`), and `0x14002d0a0` (the pot word
  `(u16(+0x38) << 16 | u16(+0x32)) + 2 * min(u16(+0x30), u16(+0x2e))`,
  saved and not consumed on this edge). `0x140109bc0` calls
  `0x14002f1e0(node, 0, player)`, which returns 0 when `+8` is null,
  so `0x140109bc0` returns 0 and `0x14011bb87` calls `0x14002f200`.
  That leaf clears bits 0 and 1 of a type-2 node's `+0x18` and returns
  when `+8` is null. `0x14010d320` then walks the node reached by
  `deviation` steps. A null payload makes `0x14002f1e0` return 0, bit
  2 of `+0x1b` stays clear so `0x140073ee0` is not called, and a type
  3 child returns at once, so the walk stores nothing. The next call
  is `0x140115710`. `0x140119935` has stored the deviation-walk node
  at record `+0x10`. `0x140133df0` (`ret` `0x140133e0c`) returns that
  node's child count when the type byte is at most 1, 2 when the type
  is 4, and 0 otherwise. `0x140112df0` then builds the type-4 wrapper
  `0x14010f090` already records and, for a street above 2, calls
  `0x140087630`. That zeroes three `0x14b8` buffers and calls
  `0x14007fea0`. The wrapper's child 0 is not type 4, so `0x140080f27`
  calls `0x14013b4f0` and `0x140080f8a` calls `0x1402ca500`. That
  dispatcher `call *%rbx`s the worker `0x140087c80` on this thread.
  `0x1402ca8c0` returns 1: the fresh thread block from `0x1402f3820`
  has a null `+0x10` (`je` `0x1402ca8f8`). Bit 3 of the wrapper flags
  stays clear and the street byte is not 5, so the worker calls
  `0x14007fea0` on child 0. A one-child decision tail-calls the same
  function at `0x1400819e7`. The chance arm calls `0x14002f1e0` (0
  when `+8` is null) and, because the saved seventh dword is 0 and
  the street byte is not, takes the serial child walk at `0x1400810b6`
  (`0x14000d7d0`, then `0x14007fea0`). `0x140112df0` copies `0x2970`
  bytes and returns at `0x140112f67`. `0x140115710` (`ret`
  `0x140115e5f`) skips a child whose index equals the path dword at
  `+0x18 + 4*deviation`. These fixtures have one child and that dword
  is 0, so the per-child call does not run. The max plane stays the
  `0x14035fa04` fill (`-FLT_MAX`), the scalar pass skips every combo,
  and the function stores 0 at output `+0x2a0` and `+0x2a4`. A path
  count other than `-1` does `orl $0x20` at `0x1400fb5dc`. `0x140118eb0`
  keeps that bit (`andl $-9` clears bit 3 only), so `jne` `0x140119cdc`
  calls `0x140110420` and then joins `0x140119ce2`.
  `0x140110420` (`ret` via `jmp 0x140308bc0` at `0x14011088a`) allocates
  `0x14d20` bytes (`0x140148850`) and walks `0x14002df60` with the count
  at `rsp+0x270` equal to a cursor that starts at `deviation + 1`. The
  walked node has a null `+8`, so the `0x5338` copy is skipped and `edi`
  stays 0. It calls `0x14010f430` and frees the block. `0x14010f430`
  copies `deviation + 1` path dwords (`0x140106980`) and calls
  `0x140109bc0`, which returns 0. Bit 1 of `tree+0x1c` is clear, so it
  calls `0x14010f1d0`. That matches `0x140112df0` through `0x140087630`
  when the wrapper street is above 2 and the tree street is not 0.
  `0x140052940` then releases the wrapper (type 4 calls `0x14013d2b0`
  and `0x140147f80`) and the `0x2970` copy returns at `0x14010f347`.
  The `0x2970` result is not installed. The sixth argument is 0, so
  `0x14010f802` jumps to the epilogue at `0x14010ff17` and
  `0x14010f430` returns at `0x14010ff54`. The `0x14000f250` arm is
  not this edge. `0x140112b60` (`ret` `0x140112bd7`) loads record `+8`.
  Flag bit 2 is clear and the street byte is not 3. A nonzero child
  count calls `0x14002f1e0`, which returns 0, so the function calls
  `0x14010f1d0` again, copies `0x14b8` bytes, and returns. Record `+0`
  is 0, so `0x140119c08` stores record `+0x24c` at `0x90(%rsp)`. That
  index is 2, and `jns` `0x140119d03` enters `0x14011ba57`: `0x14010d320`,
  the same one-child `0x140115710`, and `0x140112b60` on the copied
  record. The image dword at `0x140346044` is `0x38f`. The command ORs
  `0x20` and `andl $-9` clears bit 3, so bit `0x40` stays clear and
  `0x14011bab4` joins `0x140119d13`. Chance flag bit 2, `tree+0x1c` bit
  1, and options bit 3 are clear. `0x14003af00` returns 1, and
  `0x140119de0` calls `0x140112520`. Its first call is `0x140106f90`
  (`ret` `0x140107050`), which walks child 0 of a chance and every
  child of a decision down to a type-3 pot update. Those two floats,
  stored at output `+0x278`, are not installed. `ebx` is 1 unless a
  type-2 node is visited at a count in `[deviation + 1, step)`. The
  turn fixture's only such count is the IP decision, so `ebx` stays 1
  and `0x14011277e` calls `0x140110930`, which loads null `*(chance+8)`
  at `0x140110a27`. The river fixture visits the flop chance, so `ebx`
  and the later `r13` are 0, both `0x140112520` calls return at
  `0x14011277d`, and the float at options `+0x24` is 0. `ja`
  `0x14011bd14` is not taken. `0x14011bd5a` calls `0x140029d90`.
  On this chance `0x14013b4f0` returns. `0x1402ca7a0` returns 0, so
  `0x140029f00` runs worker `0x1400298f0` through `0x1402ca500` and
  `0x140029d90` returns at `0x140029e35`. The check-only children
  take `0x140141b90` (no store when the child count is at most 1)
  and `0x1400297b0`, which returns on the type-3 showdown. `0x1402d4b80`
  returns at `0x1402d4bcb`. No node store. `0x1401091a0` (`ret`
  `0x140109b9a`) writes stack buffers only. The memcpy from
  `0x5c20(%rsp)`, `0x14002f200`, and `0x14015e6b0` return. `0x14011bedc`
  calls `0x14010e9d0` with argument 10 equal to 0, so `je` `0x14010ed71`
  is taken, and argument 8 equal to 0, so `ja` `0x14010f068` is not
  taken. `0x14010e330` returns a type-4 wrapper whose `+8` stays null.
  The pointer at `*(wrapper+0x10)` is the type-1 node from the first
  `0x1400523c0`: record `+0` is 0, so `setne` selects type 1 and
  `movw $2` stores the count at that node's `+0x28`. Its flags are
  the chance child's `+0x18` masked by `0x1c100a000`. `0x140050460`
  returns 0 because bit 39 of the wrapper flags is clear. `0x14010a0a0`
  stores `+0` and returns 0, so the third `0x140030320` at `0x14010a3d8`
  does not run. `0x14013b4f0` at `0x14010ed8e` gets that type-1 node.
  Bits 30 and 31 are outside the mask, and bit 15 is clear because
  `algorithm_id` is 0, so the tail is `0x140136040`. Bit `0x2000` is
  clear, so `je` `0x140136e40` is taken. A zero width returns at
  `0x140136dd1`; count 2 takes `jbe` `0x140137c22` into the max tail
  and returns at the same `ret`. The three `0x140052940` free the
  type-3 node from `0x14010e060`, the type-1 node, and the wrapper,
  and each returns. `0x14010e9d0` returns. `0x14011bef3` calls
  `0x14010d6f0` with `edx` equal to record `+0`, which is 0, so
  the match byte is 0. A check-only decision has count 1, so
  `jbe` at `0x14010de49` skips `0x14013d2d0`. A type-3 child is
  skipped. The walk returns at `0x14010da44`. `0x90(%rsp)` is the
  0 stored at `0x14011bd6b`, so the second `0x140029d90` runs and
  returns at `0x140029e35`. The second `0x14010e9d0`, at
  `0x14011a632`, passes that same 0 in `edx`. `setne` selects
  type 0 and the count word is still 2, so `0x140136040` returns
  on the same `jbe` `0x14013766c` arm. `0x2a98(%rsp)` stays the 0
  from `vpxor` at `0x140119c34`. `0x14010a540` ORs `0x80000000000`
  into each non-terminal flag and returns at `0x14010a7de`: the
  check-only depth never reaches the recursive call. `0x70(%rsp)`
  is the `0x20` bit, so `jne` `0x14011bffb` calls `0x140110420`.
  Both of its arms call `0x14010f430`. Argument 6 of that call is
  the qword at `0x30(%rsp)`: `vmovss` of `+0` at `0x14011a5f9`
  leaves the high half of the earlier pointer, so `je`
  `0x14010ff17` is not taken. The two `0x140106980` calls, the
  memsets, and both `0x14002d740` (`ret` `0x14002de78`) return.
  The next call is `0x14000f250`. `0x140106980` writes record
  `+0x22c` over the copied path count (`movl` at `0x140106bf4`).
  That dword is the deviation, 1, the same index the short path
  prints. `0x14002df60` therefore walks one child. The flop root
  and that child both have street byte 3, so `cmpb $3` at
  `0x14000f2f3` falls through. Build stored the flop table at
  `0x140389708+0x2b10` before publishing the object, so
  `0x14000f30f` is not a null qword. The street-3 fill returns.
  `0x140026560` (`ret` `0x1400265eb`) then tests each combo against
  the chance board and returns. `0x140106c50` (`ret` `0x140106f7d`)
  reduces the two planes and returns. `0x14010f430` returns at
  `0x14010ff54`, `0x140110420` frees the block, and `0x14011a884`
  calls `0x14010f1d0` with the third argument 0 and then 1. The
  wrapper street is above 2 and the tree street is not 0, so both
  return at `0x14010f347`. `0x1401194cb` returns the status code.
  The print is the same `not_zero_reach` block. Test:
  `solve_zero_reach_river_chance_calls_the_resolve`.
  The multi-child reduction (mask `0x14035fa50` is `0x7f800000`,
  threshold `0x14035fae8` is `0x358637bd`) is not this edge.
  A mixed pair (the smaller ratio below settings `+0x18`, the larger
  one not) does not return 3 or 4. `0x14011838c` is `movq 0x10(%rbp), %rcx`
  and `call 0x14002df60`, which returns. The walk then looks for a type-2
  node after the deviation and before the chance step. Flag bit 0 of
  `0x140346044` (`0x38f`) is set, so a type-2 hit calls `0x14002d740` at
  `0x140118b95`. No type-2 node does `xorl %edx` at `0x1401184aa` and
  returns 0. That return does not print a status. `zero_reach_check`
  (`0x14011d330`) takes the postflop street, bit 2 of the chance `+0x1b`
  is clear, and `0x140109bc0` returns 0, so `je` `0x14011d4a8` calls
  `0x14002f200` and jumps to `0x14011d3dd`. `0x14010d320` (`ret`
  `0x14010d502`) walks child pointers. Type 3 returns immediately. Type
  2 with bit 2 of `+0x18` clear calls `0x14002f1e0` (`edx` 0); a 0
  return and a clear bit 2 of `+0x1b` join the child walk and do not
  call `0x140073ee0`. It does not load `*(node)`. `0x140113050` then
  runs chkstk, `0x140133df0`, `0x140106980`, and four `memset`s, and
  calls `0x140112df0` at `0x1401131fe` with the tree in `rdx` and start
  index material in the path copy. `0x140112df0` memsets two `0x2970`
  buffers and calls `0x14002d740` at `0x140112e64` on that tree with
  `r9d` 0. `0x1403950d0` is 0, so the type-0 arm calls `0x14013c9a0`.
  A decision with more than one child and bit 31 set loads null
  `*(node)` at `0x14018833f`. `solve_zero_reach` enters `0x140118eb0`.
  Bit 1 of the same flags is set, a chance street of 3 or 4 falls
  through `ja` at `0x140119555`, and `0x1401195b9` calls `0x14002d740`
  on the root. A decision on that path with more than one child loads
  the same null word. Return 5 is the `je` at `0x140118b6d`, which
  this flag bit skips. Tests:
  `solve_zero_reach_rejects_before_the_resolve`,
  `solve_zero_reach_calls_the_resolve`,
  `zero_reach_check_prints_no_split`,
  `solve_zero_reach_rare_zero_prints_no_split`,
  `printf_g6_keeps_six_significant_digits`,
  `solve_zero_reach_mixed_check_calls_the_reach_walk`,
  `zero_reach_check_mixed_check_loads_null_strategy`,
  `solve_zero_reach_split_prints_not_zero_reach`,
  `zero_reach_check_split_prints_not_zero_reach`,
  `solve_zero_reach_turn_prints_not_zero_reach`,
  `zero_reach_check_turn_prints_not_zero_reach`,
  `solve_zero_reach_turn_rare_zero_prints_not_zero_reach`,
  `solve_zero_reach_turn_rare_above_ratio_calls_the_resolve`,
  `solve_zero_reach_river_chance_calls_the_resolve`. [assembly]
- An uncompressed root record is the 64-byte header, then `0x2970` bytes
  (the two `set_range` planes, OOP then IP), then `0x3c` bytes. The
  `0x3c` stays the fresh zero bump: the walk increment of `(node+8)+4`
  was not reduced. A full save (limit above 4) stores flag
  `0x200000000` when the live flags are 0. A `no_rivers` or `no_turns`
  save stores `0x200000010`. An uncompressed chance record is the
  64-byte header plus `0x5338` bytes: a `u32` forced to `0xf`, four
  1326-float rows, sixteen ints each in `-1..=3`, and two file-position
  qwords the loader does not test. The hiros writer still stores zeros
  in that chance blob. A compressed node goes through `0x1402787d0`. That body
returns `-0x40` when `0x140308bc8` of `0x176f0` bytes
fails, and otherwise returns the `rax` of `0x140277db0`
after `0x140275d90`. Those two callees were not finished,
and the `0x1402c68b0` call before them was not entered.
When the dword at `(%rsi)` equals `0xfd2fb526`,
`0x140278630` calls unread `0x14029bd80` and jumps to
unread `0x140278139`. The positive-return bytes are still unread.
  `set_icm` stores six floats on a terminal payload and sets flag
  `0x1000`. Those are the floats the flag-`0x1000` arm loads from
  `node+8`. `show_icm_mult` divides pairs of those floats by a chip
  denominator, or prints `1.0` when the flag is clear. No iteration
  function that was opened multiplies by a separate ICM table. The
  flag-`0x1000` terminal does multiply by those six floats, but street
  5 of that arm loads null `0x140389708` and faults, and bit 35
  multiplies by a plane `0x14007ec70` does not fill. Hiros does not
  set the flag, and that arm is not wired.
  The UPI (`0x1400fec5c`) is installed. A null tree is
  `missing/incorrect tree` before the running check. `0x1400c1b50`
  returns 0 on a built tree, `0x14003af00` returns 1, and
  `0x14003ad80` is bit 1 of `+0x1c` (clear). A missing token is
  `incorrect or missing argument`. Either ICM pointer null is
  `ICM points not defined.` (`0x14015e140` slot `0x9`) and aborts.
  `off` calls `0x140032850` with both floats zero. A terminal stores
  through null `*(node+8)`. Two counts in `0..=65535` call
  `0x1400346c0`. `*(tree+8)` is the bump and `(tree+8)+8` is 0, so
  the walk runs. `0x140031e40` returns the largest terminal short
  (`ret` `0x14003236f`) and that dword is stored at `(tree+8)+8`.
  A smaller count is `incorrect or missing argument`
  (`jb` `0x1400f30c7`).   A count that covers the short calls `0x140032f80`
  (`ret` `0x1400335b7`), which writes those two shorts into the
  caller buffer. The UPI then compares each short with its count
  (`jg` at `0x1400fed90` and `0x1400feda0`). Both fail when each
  short is at most its count. The packed word is 0 on a two-number
  pot, so each cross sum is at most 131070 and `jg` against
  `0x2ffff` is not taken. `0x140308bc8` of `0xc0000` is the success
  path. `0x14003cff0` (`ret` `0x14003e1ec`, leaf) reads the reset
  buffers at `0x140346080` and `0x140346088` (filled with
  `0xbf800000`) and returns. `0x140033610` walks to a terminal and
  calls `0x14001ff80`. `vmovss %xmm1, (%rcx)` at `0x14001ffec`
  stores through null `*(node+8)`. Tests:
  `set_icm_rejects_before_the_points`,
  `set_icm_off_stores_through_the_null_payload`,
  `set_icm_two_counts_load_the_null_tree_object`,
  `set_icm_covering_counts_store_through_the_null_payload`. [assembly]
- `load_edits` (`0x1400fe90b`) and `export_job` (`0x1400fe8f4`) each take
  one path. A null tree is `missing/incorrect tree` before a missing
  token. A second token is `This command doesn't accept as many
  arguments`, before the running check. `_strdup` (`0x140308888`) then
  calls `0x1400eb130` or `0x1400e55a0`. The file is not opened. Tests:
  `load_edits_and_export_job_reject_before_the_file`,
  `load_edits_calls_the_reader`, `export_job_calls_the_writer`.
  `bench` (`0x1400f3cc6`) reads no tree. A token other than `pio_cfr`,
  `original_pio`, `v4_large`, `v4_small`, or a nonnegative `%lld` is
  `incorrect or missing argument`, before the running check. The build
  calls `0x1400523c0` with `ecx = 4` (`movl` at `0x1400f3d9c`).
  `0x140148490` tails into `0x140148260` and returns the node. The
  type-4 arm sets the child count to 1 and the width to `0x52e`, then
  joins the zero-payload stores and returns at `0x14005244a`.
  `0x14013d110` takes `je` `0x14013d1b0`, calls `0x140148440` with
  count `0xa5c`, element size 4, and slot 1. That tails into
  `0x140148260` with byte count `0x2970` (below `0x400000`) and
  returns. The pointer is stored at `*(node)` and `0x14013d110`
  returns at `0x14013d1cd`. `0x14013cb70` then copies 1,326 floats
  from `qword[0x14036fff0]` (`0x1403367c0`) into both planes. The
  source span stays inside `.data`. Both the vector arm (`ret`
  `0x14013cf8b`) and the overlap arm (`ret` `0x14013d105`) return.
  `0x140053300` stores street 3, and type 4 allocates one type-1
  child through `0x140148490`. Its only other calls are itself,
  `0x1400529b0`, and `puts`/`exit` on a type above 4, which this
  node is not. `0x1400529b0` with count 4 takes the scalar arm
  (`n - 1` is 3, below the SIMD floor of 5) and returns. The
  recursion stops at type 3. `0x140053300` returns at `0x1400536ad`.
  `0x1400080d0` loads the dword at `0x14038abdc` (`.bss`, zero) and
  returns 0 at `0x140008165`. `0x140002030` probes `0x2998` bytes
  (`0x1402f3750` returns) and calls `0x14013b4f0` with the type-4
  node. Flags at `+0x18` are 0 and the width is `0x52e`, so the
  type-4 copy runs. The payload is the fresh `0x2970` bytes. The
  copy returns at `0x14013be20`. `0x140019b30` loads the dword at
  `0x140395088` (`.bss`, zero) and `calloc`s six buffers of `0x1fc1`
  dwords (`0x140308bb8`, success). The fill indexes stay below
  `0x1fc1` (the largest or-mask on the `0x1f00` base is `0x1f0f`).
  It stores 1 at that dword and returns 1 at `0x14001a029`.
  `0x140001770` therefore does not take `je` `0x14000201d`. The two
  stack buffers are non-null, so `jne` `0x140001848` runs. `r10`
  starts at `0x10` and adds `0x60` until `0x14b0` (55 steps). The
  last `vmovdqa` is at offset `0x14a0`. The tail `vcomiss` reads
  floats at `0x14b0` and `0x14b4`. Then `call 0x1400098a0` with
  `rcx` = `node+0x20`, `rdx` = the stack mask, and `r8d` = 1.
  Board byte 0 is 0 (`As`) and matches `.bss` `0x14038abd8`, so
  the first `jne` is not taken. Byte 1 is 21 (`9h`) and `.bss`
  `0x14038abd9` is 0, so `jne` `0x14000a00a` is taken. That loads
  `ebx` from `.bss` `0x14038abdc` (0) and jumps to `0x1400098f6`.
  `jle` `0x140009fec` is taken, and `jmp` `0x140009a1d` sees
  `ebx != 1`, so the free of `0x14038abe8` is skipped.
  `0x140148890` is `calloc` (`0x140308bb8`). A null pointer calls
  `0x140148160`, which is not this path. The calls are
  `calloc(1, 0x5488)` and then `calloc(0x52e, 8)` three times,
  147 times 9, 52 times, and once more. The last pointer store is
  at offset `0x2b10`, inside the `0x5488` block. `call 0x1400083e0`
  gets the board, the mask, and that block. Byte 0 is 0, so the
  first compare takes `je` `0x140008630` with `r8d = 1`. The scan
  stores one word for each pair of ids outside `{0, 21, 42}`
  (1,176 words). `r11` starts at `rsp+0x130` and the last word
  ends at offset `0xa5e`, inside the `0xa60` frame. `r8` becomes
  `0x33` and the fall-through calls `0x1402ca500` with
  `rcx = 0x140005d10`, `rdx` = the stack block, `r8d = 0`, and
  `r9d = 0`. That calls `0x1402ca300` with `ecx = 0` and `edx = 0`.
  `0x1402ca300` calls `0x1402f3820` on `qword[0x140370180]`
  (`0x140353fc0`, `.data`). `*(key+0x10)` is 0, so `je`
  `0x1402f3870` calls `0x14030b53c` with `rcx = 0x14054af10`
  (`.bss`, 0) and `rdx = 0x1402f37e0`. That callback calls
  `0x14030b66c`. The counts at `0x14054b944` and `0x14054b948` are 0,
  so `realloc` of the null table is `malloc(8)` and the call returns 0.
  `jne` `0x140334870` is not taken. The once-init stores 1 and returns
  0 at `0x14030b66b`. The reloaded `+0x10` is still 0, so `0x1402f3a40`
  stores 1. The slot lookup returns null, `calloc(0x22, 8)` returns,
  and `malloc(0x88)` returns. `0x1402ca300` loads 0 at `+0x50` and uses
  the record `0x140354180` (`qword[0x140370440]`). Byte `+0x15` is 1
  and dword `+0x10` is -1, so `ecx` was 0 and the call returns 1 at
  `0x1402ca375`. `0x1402ca500` then calls `0x1402d2e20` with `ecx = 1`.
  That calls `0x1402f3820` again. The cached block's `+0x10` and `+0x68`
  are 0, so `0x1402eb940` is `malloc(0x48)` and returns. `0x14030ba3d`
  with the `.bss` index 0 returns 0. `malloc(0x540)` returns, and
  `0x1402d4f30` returns after `calloc(1, 0x20)` and `CreateSemaphoreA`.
  `0x1402d46c0` is called with `edx = 0`, so it stores -1 and returns.
  `0x1402d2e20` returns the `0x540` block. `0x1402d2ff0` calls
  `0x1402f3820` again. The TLS slot now holds the interior of the
  `0x88` block, its first qword is 0, and the id at `+0x10` is 1, so
  `jb` `0x1402f3980` reaches `realloc` (`0x140308bd0`) at `0x1402f39a4`
  on that interior pointer. That pointer is not the malloc base.
  No timing line is printed. Tests:
  `bench_rejects_before_the_build`, `bench_calls_the_build`. [assembly]
- `calc_card_probs` (`0x14035cedb`, `je` `0x1400f9ec4`) is installed and
  stays out of help. A null first token jumps to `0x1400f30c7` before
  the tree and the running flag. The next tokens are options. `runouts`
  (`0x14035ceeb`) is taken only when the hand count is 0, the flag at
  `rbp-0x95ed8` is 1, and `r14` was `-1` (`je` `0x1400fa772`). That arm
  stores flag 2 and returns to the loop. `OOP` (`0x140359d23`) or `IP`
  (`0x140359e50`) is that same open slot and closes it. A hand count of
  2, a closed slot, or a token whose length is not 4 jumps to
  `0x1400f2b6f`. Two bytes are `0x14002aed0`. An id above 51 or two
  equal ids jump to `0x1400f30c7`. Every other pair is one combo of
  `qword[0x14036ffc0]` and `qword[0x14036ffd0]`. Ending on one hand
  jumps to `0x1400f30c7` (`cmpl $1, %edi` at `0x1400fa490`). A null
  tree, or bit `0x20` of `tree+0x1a`, jumps to `0x1400f305a`. A hiros
  tree leaves that bit clear. A running solver jumps to `0x1400f27db`
  before the path. `0x1401e9270` returns at once (`0x140345fe8` is 0).
  `0x14002f7d0` stores `-1` when the first byte is not `r` or the match
  fails, and `0x1400f695c` is `incorrect path`. No colon keeps the
  root. `0x14002df60` returning null is the same path error. Street
  byte `+0x25` other than 3 or 4, or bit `0x200000` of `node+0x18`,
  jumps to `0x1400f7c16`. A hiros node leaves that bit clear.   Street 3 or 4 calls `0x140120f70` with `r8` at the path record
  `+0x204`. `r:0` leaves those two dwords at 0, so the copy of
  `0x14b8` zeros returns (`ret` `0x140121484`). Street 4 then calls
  `0x140120ef0` with the selector dword 0 and a card in `0..52`;
  row 0 of `0x140346140` is in range and that call returns. No hands
  (`edi` stays 0) call `0x14002d740` on the root. A betting root
  loads null `*(node)` at `0x14018833f`.   One child returns from that
  fill. `malloc` (`0x140308bc8`) of 52 pointers is the success path.
  `r14` stays `-1` with no player, so the next call is `0x140044b10`.
  Its seventh argument is the null qword at `rbp-0x95ed8`. `cmpq $0`
  at `0x140044c34` skips the `memset` of that pointer.
  On a path with no action of more than one child, no player, street
  3 or 4, `0x140044b10` stores +0 in every slot and returns 1. Street 4
  forces the flag to 1, so `runouts` there is the same line. `je`
  `0x140046120` stores 0 and joins `0x140044c73`. Flag 1 takes `je`
  `0x140045894`. `0x1400b3d20` returns 0 (`0x1403b3a70` and
  `0x1403b3c50` are 0). The zero planes make the sum 0, so `jbe`
  `0x140045b8e` stores +0 and leaves `xmm6` at 0. Null arg7 takes `je`
  `0x1400455a3`, then `jae` `0x1400461ff`, and `ret` `0x140045893` with
  eax 1. A chance calls `0x1400b4970`, which stores nothing, and the
  action after a dealt card is the same zero reply of that node's
  board. Flag 2 calls `0x1400b4280`. Byte 5 of its record is not
  required: both the `jne` at `0x1400b4284` and the zero global at
  `0x1400b466b` return 0, and the same `jbe` stores +0. The reply is
  the pair line of those zeros (`%s%s`, then `%.9g`). A later action
  with more than one child still loads null `*(node)` at `0x14018833f`
  inside `0x14002d740`. A player (`r14` was not `-1`) does not take
  `je` `0x1400fab13`. `movq %rax, 0x60(%rsp)` is 0 for both
  `0x1400b3d20` and `0x1400b4280`, so `je` `0x140045fc2` stores +0
  into the player buffer, `free`s the calloc at `0x14004559e`, and
  `jae` `0x1400461ff` returns 1. Each nonnegative index-table slot
  calls `0x140120f70` with both selector dwords still 0, which copies
  those 1,326 zeros, then `0x1401e93e0`. `0x140345fe8` is 0, so
  `0x140121ff0` copies in order and the printer writes 1,326 `%.9g `
  tokens (`0x140364a59`) and `putchar` `\n`. Street 4 still forces
  flag 1, so `runouts` there keeps the single-card names. Flag 2
  keeps the pair names and one zero line per pair. Two hands with a
  player stay on the call: those planes are the hand fills. The two
  `0x14b8` planes are still 0: `memset` zeros the output,
  `0x14002d740`'s type 0/1 arm (`jbe` `0x14002dab9`) does not read
  the street, multiplies that output by the stack fill from
  `0x14013c9a0`, and the `r:0` count of 1 returns before a recursive
  multiply. Street 4 calls `0x140120ef0` with `r8d = 4` and the
  selector dword 0, so the load is `0x140346140[card]`. Those 52
  dwords are `0..51`, and the name set is still the clear board
  bits. `puts` prints the names of the cards whose board bit is
  clear, then `printf` prints `%.9g` of each +0. A hiros node stores
  hiros card bytes; the mask and `0x14033cf80` use edge ids, so the
  bits are the edge ids of those cards. `jmp 0x1400f26f1` is the same
  epilogue as the other printers. The two lines are the reply, with
  no `ok!`. A player on this zero reach prints the name line and
  then one line of 1,326 zeros per token. A betting root, and a
  later wider action, load null `*(node)` first. Street 3 `runouts`
  with no player is the pair line of zeros.
  Two hands take `je` `0x1400fa82c` and call `0x140121b70` before
  the strategy copy. `r:0` leaves both selector dwords at 0. Street 3
  takes `jbe` `0x140121d50`. Street 4 loads the turn card through
  `0x140346140` and takes `je` `0x140121d50`. Both return at
  `0x140121d79`. The mask loop ORs the first street bytes of that
  copy. A hand bit shared with the other hand or that mask takes
  `jne` `0x1400f30c7` (`incorrect or missing argument`). No player
  leaves `r14` at `-1`, so the next call is `0x140044b10`. The
  plane at `-0x64bf0` is `float(i)` for `i` in `0..1326`
  (`vcvtsi2ss` at `0x1400fa594`). `r:0` makes `0x140120f70` copy it.
  `vcvttss2si` of lane `i` is `i`, and `movl %eax` at `0x1400fa5df`
  stores `table[i] = i`. The match at `0x1400faab2` reads that table
  only after the overlap test has left `%rdi` at 0, so the loads are
  aligned. Every combo in `0..1326` matches one lane and stores the
  f32 `1.0` at `0x14035f2a0` into that hand's plane. The two hands
  occupy different lanes. Street 4 forces the count to 1. Street 3
  stores the flag, which stays 1 without `runouts`. No player leaves
  the seventh argument null. `0x1403b3a70` and `0x1403b3c50` are 0,
  so `0x1400b3d20` returns 0 (`je` `0x1400b3ff0`) and does not store
  the weight, which stays the `1.0` written at `puVar30+0x74`. A
  candidate card in either hand gates that hand to 0, so the stored
  double is +0. A candidate in neither hand leaves each total at 1
  on distinct cards, so the card-cross term is 0 and the product of
  the totals is 1.   `%.9g` (`0x14035bb10`, then ` %.9g` at
  `0x14035bb15`) prints `0` or `1`. Board cards stay out of both
  lines. This arm does not call `0x14002d740`, so a betting root
  prints the same lines. Street 4's `0x140120ef0` with selector 0
  reads row 0 of `0x140346140`, which is `0..51`, so the turn uses
  the same order.   `runouts` on street 3 stores the flag 2, so the count is 2
  (`0xa90` slots). `0x1400b4280` sees `0x1403b3a70` at 0, then
  `0x1403b3c50` at 0, and returns 0 (`je` `0x1400b4659`) without
  storing the weight. A pair whose cards are off the board and
  distinct is visited. Either card in a hand gates that hand off and
  the slot stays +0. Any other pair stores 1. The sum of those ones
  divides the f64 `1.0` at `0x140357408` (`vdivsd` at `0x1400455c4`),
  and that quotient scales every slot (`vmulpd` at `0x140045633`).
  The name line is `%s%s` of the two edge names (`0x140359d04`, then
  ` %s%s` at `0x14035bb0a`). Street 4 still forces the count to 1, so
  `runouts` there keeps the single-card line. `0x14002bc30`
  matches a dealt card. The child it steps to has flag bit 1
  clear, so `andl $2` / `je` `0x14002fc6b` skips the store at
  `0x140030193`. Record `+0x204` and `+0x208` stay 0.
  `0x140121b70` returns the reached node's board bytes, and the
  same two lines are the reply for an action or a chance on
  street 3 or 4, including the node after that card. A hand card
  on that board is `incorrect or missing argument`. Tests:
  `calc_card_probs_rejects_before_the_copy`,
  `calc_card_probs_turn_calls_the_copy`,
  `calc_card_probs_flop_calls_the_builder`,
  `calc_card_probs_flop_two_hands_call_the_builder`,
  `calc_card_probs_check_path_prints_the_hands`,
  `calc_card_probs_dealt_card_prints_the_turn_hands`,
  `calc_card_probs_turn_check_only_prints_zeros`,
  `calc_card_probs_check_path_prints_zeros`,
  `calc_card_probs_turn_bet_after_check_loads_null`,
  `calc_card_probs_flop_runouts_prints_zeros`,
  `calc_card_probs_check_path_player_prints_zero_ranges`. [assembly]
- `convert_saves` (`0x14035c734`, body `0x1400f5c17`) is installed and
  stays out of help. `cmpl $1, 0x14033d824` jumps to `0x1400f27db`
  before a token. There is no tree check. `r14` counts tokens. The
  ninth (`cmpq $8, %r14` at `0x1400f5c3e`) jumps to `0x1400f2b6f`.
  The null `strtok` calls `0x140078660` with that count, including 0.
  `0x14015e6b0` runs first. A count of 0 or 1 puts
  `ERROR: convert_saves needs a source folder and a destination folder`
  (`0x1403580a8`) and returns 1. Nonzero jumps to `0x1400f26da` with no
  `ok!`. From the third token, `overwrite` (`0x140078828`), `recompress`
  (`movl $1, %edi` at `0x1400796d8`), and `dry_run` (`0x1400796e8`) only
  set flags and resume the scan. `time_limit` with no following token
  puts `ERROR: convert_saves: time_limit needs a number of seconds`
  (`0x140358118`). A following token calls `0x1402f3b10`. Any other
  token is printed by `0x1402f7390` with
  `ERROR: convert_saves: unknown option %s (the options are overwrite, recompress, dry_run, time_limit SECONDS)`
  (`0x140358158`). Two paths, or a scan that only set flags, call
  `0x140160180`. Tests:
  `convert_saves_rejects_before_the_batch`,
  `convert_saves_calls_the_batch`,
  `convert_saves_calls_the_copy`. [assembly]
- `convert_save_file` (`0x14035c742`, body `0x1400f5ebd`) is installed
  and stays out of help. A running solver jumps to `0x1400f27db`.
  A non-null `0x14033d828` takes that same exit (`jne` at
  `0x1400f5ed2`) before a token. `rdi` counts tokens. The fifth
  (`cmpq $4, %rdi` at `0x1400f5ef1`) jumps to `0x1400f2b6f`. The null
  `strtok` calls `0x14007cc20`. `0x140160b40` is `ret`. A count other
  than 2 or 3, a second token other than `check`, and a second token
  that does not begin `to`, puts
  `ERROR: convert_save_file: incorrect arguments` (`0x140358c88`) and
  returns 1. Nonzero jumps to `0x1400f26da`. Count 2 with `check`, and
  count 3 with exactly `to`, call `0x140160180`. A longer `to` token
  calls `0x14007d5c5`. Tests:
  `convert_save_file_rejects_before_the_file`,
  `convert_save_file_calls_the_converter`,
  `convert_save_file_calls_the_reader`. [assembly]
- `round_up_to` (`0x14035dc0b`, body `0x1400ff12f`) is installed and
  stays out of help. A null tree jumps to `0x1400f305a` before the
  running check. `0x14003af00` returns 1 and `0x14003ad80` is clear.
  A null token jumps to `0x1400f30c7`. Nonzero from `0x1400c5030`
  jumps to `0x1400f51fe`. `0x1400bede0` returning 0, or `(value - 1)`
  above `0x270f` unsigned, jumps to `0x1400f30c7`. The third token is
  `flop` (`0x14035d90d`), `turn` (`0x14035d912`), or `river`
  (`0x14035d917`). Anything else is `0x1400f30c7`. Root street byte
  `+0x25` above 2 skips `0x1400ff3a0`. A hiros board is 3, 4, or 5
  cards, so that arm is the one taken. `flop`, `turn`, and `river`
  pass 3, 4, and 5 as arg6 and call `0x140034ce0` on the root. A
  type-0 or type-1 node with a null `+8` calls `0x14013b4f0`. Bit 31
  set, child count above 1, and bits 15, 30, and 33 clear tail-jump
  to `0x1401881a0`, which loads null `*(node)` and faults at
  `0x14018833f`. A child count of one takes `jbe` `0x14013bc58`,
  fills `width` ones, and returns. The zero child-bit word then
  recurses. On a river the root's one child is an action with one
  child, and that grandchild is a showdown. Type 3 calls
  `0x14007ec70` with sixth dword 0 (`0x14003540e`). Bit 35 and bit
  `0x1000` are clear. Equal invested shorts make `0x1400038c0`
  return 2, so `je` `0x14007f598` calls `0x1400177a0`. Street byte
  0 returns at `0x140017b11`. Width 1081 skips `je` `0x14007f48f`,
  and `vmovss 0x8(%r12)` at `0x14007f5cb` loads null `(node+8)+8`.
  A check-only flop or turn reaches a chance with street byte 4.
  `cmpl %r15d` at `0x140034e5f` misses because arg8 is 0. The child
  count is not 0. Street 4 calls `0x14000c240` at `0x140034ebf`
  before the recursive walk. `0x14001ff40` returns at `0x14001ff5c`.
  `0x140389708` is `.bss`, and `movslq 0x2b18(%r8,%rax,4)` at
  `0x14000c26f` loads that null. The `orq $8, 0x18(%tree)` and
  `reply_ok` at `0x1400ff2bf` are not reached. A later token is not
  read. Tests:
  `round_up_to_rejects_before_the_round`,
  `round_up_to_calls_the_round`,
  `round_up_to_check_river_loads_the_showdown_pay`,
  `round_up_to_check_turn_loads_the_null_deal`. [assembly]
- `dump_partial_tree` (`0x14035c95a`, body `0x1400f6567`) is installed
  and stays out of help. There is no running check. A null
  `0x14033d828` jumps to `0x1400f305a`. `0x1400b7350` (`ret`
  `0x1400b737d`) returns 0: `0x1403b3990`, `0x1403b3c20`, and
  `0x1403a6a1c` are `.bss`. A null path jumps to `0x1400f30c7`.
  `0x14002f7d0` stores `-1` at record `+0x200` for a bad path
  (`0x1400f695c`). A path with no colon leaves that dword 0, so
  `0x14002df60` returns null and the jump is `0x1400f305a`.
  `r:0` stores 1. `0x14003af00` returns 1. Type byte 4 is not a
  hiros node. `+0x34`, `+0x36`, and `+0x38` are the pot high
  halves, stored 0. `0x1403950b0` and `0x140395180` are `.bss`, so
  `0x140044400` returns 0. A null file name jumps to `0x1400f30c7`.
  `strlen` above `0x3ff` prints `ERROR: %s the file name is longer
  than %d characters` (`0x14035e568`, `%d` is `0x3ff`) and jumps to
  `0x1400f26d8`. A third token jumps to `0x1400f2b6f`.
  `0x1402f7410` formats `%ls` (`0x14035afa7`) of the wide string at
  `0x1404799a0` into a 256-byte buffer. That address is `.bss`, so
  the first wchar is 0 and the formatted byte is 0. `0x140161050`
  (`ret` `0x140161076` and `0x140161080`) rewrites each `/` to `\`
  and returns. `out.cfr` has no slash. `0x14015e590` then calls
  `MakeSureDirectoryPathExists` (IAT `0x14054d0e8`). A name with no
  `\` returns nonzero, `sete` stores 0, and `jne 0x1400f691a` is
  not taken. The next call is `fopen` (`0x140308a08`) with mode
  `wb` (`0x14035c92c`). No file is opened. Tests:
  `dump_partial_tree_rejects_before_the_save`,
  `dump_partial_tree_calls_the_save`. [assembly]
- `zstd_node` (`0x14035e013`, body `0x140101052`) is installed and
  stays out of help. There is no running check. A null tree jumps
  to `0x1400f305a`. A null token jumps to `0x1400f2b07`. Record
  `+0x200` equal to `-1` jumps to `0x1400f695c`. A zero count makes
  `0x14002df60` return null, and `0x14002df30` returns 0 for a type
  above 1. Both jump to `0x1400f7c16` through `0x1401011ee`. A
  decision with one child stores a null `node+0` and takes that
  same exit. `cmpq $0, (%rbx)` at `0x14010112b` takes it again
  when `*(node)` is null. A built `auto` root leaves that qword
  null, so two children do not reach `0x14013d2d0`. That function
  returns 0 when the child count is at most 1 (`jbe` at
  `0x14013d2da`). A non-null payload with two or more children
  calls it. A later token loops to `0x14010107e` only after
  `0x140162550`. Tests: `zstd_node_rejects_before_the_size`,
  `zstd_node_null_payload_is_incorrect_node`. [assembly]
- `compress_node` (`0x14035e01d`, body `0x140101235`) is installed
  and stays out of help. A null tree jumps to `0x1400f305a` before
  `cmpl $1, 0x14033d824` (`0x1400f27db`). A null token jumps to
  `0x1400f2b07`. Record `+0x200` equal to `-1` jumps to
  `0x1400f695c`. A null `0x14002df60` jumps to `0x1400f7c16`.
  The call is `0x1401622a0` with the tree pointer. Type 0 or 1
  calls `0x140161d10` before walking children. A hiros root is
  that decision. Child count 2 skips `je 0x140162283`. Both stack
  probes (`0x1402f3750`) return and restore `rcx` (`popq` at
  `0x1402f3780`). The call at `0x140161db1` is `0x14013b4f0` with
  the first alloca in `rcx` and the node in `rdx`. Bit `0x200000`,
  bit 33, type 4, a one-child count, bit 15, and bit 30 are clear.
  Bit 31 is set, so `je 0x14013bf40` is not taken. The frame is
  restored and `jmp 0x1401881a0` at `0x14013b56a` leaves `rcx` and
  `rdx` unchanged. `A` is 2, so `jle 0x140188c00` is not taken.
  Width 1081 skips `je 0x140188c78`. `movq (%rax), %rdi` at
  `0x140188237` loads `*(node)`. The built decision has no payload
  pointer. The next read is `movzbl (%r8,%r14), %ecx` at
  `0x14018833f`. `r14` is 0 and `r8` is that pointer plus
  `4 * (Q + 2 * H)`. There is no null test. The quantizer and
  `0x140202420` are not reached. A later token loops to
  `0x14010126e` only after the call returns, and a null token
  jumps to `0x1400f26f1` with no `ok!`. Tests:
  `compress_node_rejects_before_the_write`,
  `compress_node_calls_the_write`. [assembly]
- `show_metadata` takes one path. A missing token is `incorrect or missing
  argument`. `fopen` failure prints `ERROR: %s couldn't open %s: %s`
  (command, path, `strerror`). A bad header prints `ERROR: %s couldn't open %s. %s`
  with one of: `The save file comes from the future version.`,
  `The file is not a Pio save.`, `The save is damaged (cut off, or its data
  doesn't decompress).`, `not enough memory`. Both failures abort the
  script. Success prints `r`, `ROOT`, the board or `---`, three pot ints,
  `%d children`, `flags:` and the set bit names, a cached stack `%u`,
  then IP and OOP as 1326 `%.9g` values, then an optional tree-info `%s`,
  then `show_metadata ok!`. `0x140072de0` returns through `0x140072ec8`.
  A new file starts with u32 `0x48134ade` (`cmpl` at `0x140072e3f`).
  One arm calls `0x14006da60` at `0x140073513` and stores that pointer.
  It is reached when an old-magic selector dword is 2 and the following
  `eax` test is 0, and when the new-magic major byte is 2 and the minor
  byte is 0 (`je` at `0x140073885`). After the store, `0x140161750` must
  return 0, the node must be non-null, and type byte `+0x26` must be 4
  (`0x140073534`) to reach `0x140073638`. A nonzero `0x14039515c` there
  masks `+0x18` with `0xfffffffc3eff5fff` and sets bit 33. `eax` is 0
  only when `r14` is 0. That tail does not store the board, the pot
  ints, the child count, the stack, or either float row. `0x140121ff0`
  copies `0x14b8` bytes when `r8` is null and otherwise writes
  `dest[int32[r8+4*i]] = src[i]` until the index reaches `0x14b8`
  (`ret` at `0x1401220de` and `0x140122376`). It does not read the file
  and does not compute a float. `0x14006da60` (`ret` at `0x14006dc57`)
  returns the node pointer. It allocates `0x40` bytes and `fread`s that
  many (`0x14006daa2`). A short read zeros the record and stores type
  byte 3. When `0x140395174` and `0x14039517c` are 0, the flag qword at
  `+0x18` loses bits 25, 39, and 40 (`andq` at `0x14006dada`, mask
  `0xfffffe7ffdffffff`) and `+0x34` through `+0x3d` are stored 0. `r8d`
  of 0 skips the child walk (`je` at `0x14006dd19`). The board bytes,
  the child-count word, and the low pot words are the `fread` bytes at
  `+0x20`, `+0x28`, and `+0x2e` / `+0x30` / `+0x32`. A nonzero qword at
  `+0` on the raw arm calls `alloc_node_payload`, then `fread`s the
  length returned by `0x140133e40`. Type byte 4 with a nonzero qword at
  `+8` allocates `0x3c` and calls `0x14006c190`. On new magic
  `0x48134ade`, major byte 3, and a minor other than `0x0a`, that
  function tail-calls `fread` of `0x3c` into the payload (`jmp` at
  `0x14006c57d`), so the `u32` at payload `+8` is the file dword at
  the cursor plus 8. Minor `0x0a` with a zero child-count word takes
  the same `fread`. A nonzero child count calls `peek_matching_header`
  (`0x14005be80`). It seeks ahead by the passed count, `fread`s `0x40`
  bytes onto the stack, and seeks back. The return is 1 only when the
  record type is at most 3, the street matches and is at most 5,
  `memcmp` of that many bytes at `+0x20` matches, and `+0x27`, the dword
  at `+0x2e`, and the word at `+0x32` match. A miss returns 0.
  Back in `0x14006c190`, an 8-byte read stores the file dword at the cursor plus 4
  (`movl` at `0x14006c527`). Bit 1 of `+0x1c`,
  when `0x14002df30` returns 1, goes through unread `0x140169ef0`. The
  open failure and the `0x11` arm are installed. A file that reaches
  `0x140072de0`, including a header `0x140074740` does not mark with
  struct+0 of 1 and struct+8 of 2, does not print a guessed sentence.
  [assembly]
- `show_metadata` (`0x14035c754`, `je` `0x1400f612d`) reads one path and does not check the tree or the running flag. A null token is `incorrect or missing argument`. `fopen` failure prints `ERROR: %s couldn't open %s: %s` and aborts. `0x14015e140` indexes `0x14034f860`. Slot `0x11` is the damaged-save sentence. `0x140075660` returns that code when an old magic, or a `0x48134ade` file whose minor is outside `0x0d..=0x1a` while the major byte is 3, makes `0x140074740` store 1 at struct+0 and 2 at struct+8. A zero offset stores 2 only for the `0x48134ade` arm. The printf is `ERROR: %s couldn't open %s. %s` and it aborts. The name stays out of help. Test: `session::tests::show_metadata_reports_the_open_and_the_damaged_header`. [assembly]
- The `original_pio` acting arm adds incentives only when flag `0x4000000`
  is set, the child-count dword at `-0x5400(%rbp)` is nonzero, and the width
  at `+0x2a` is nonzero (`testb $0x4, 0x1b(%rbx)` at `0x1400927e1`, then the
  two `je`s to `0x140092b7d`). The float base is `(node+8)+0x530`. The
  destination is the first of the three `child_count * 1326` scratches from
  `0x14009267c`: each child is called with that row as arg1, and the add
  writes it back (`%rax` / `%r9`). The source is the walk's arg2, saved at
  `0x140092716` and restored at `0x1400927da`. It does not advance per
  action. Each lane below the width becomes `dest += incentive * src`
  (`vbroadcastss` / `vmulps` / `vaddps` at `0x1400928c8`, scalar `vmulss` /
  `vaddss` at `0x140092ae7`). The next action adds `0x14b8` to the
  destination, 4 to the incentive pointer, and `0x52e` to the scalar index.
  This runs before the `p / (p + 0.07)` loop. Child 0 is called with the
  7th argument 0 when the incoming 7th is 0 (`setne` at `0x14009274b`).
  On a facing decision that child is the fold. Its terminal call has a
  zero 6th, so `0x14007f560` writes `matchup(arg4)` into this arg2 and the
  later children, whose 7th is 1, do not refill it (`jne` at `0x14001c061`
  and the sixth test at `0x14007ece4`). The add is therefore
  `value[a][lane] += incentive[a] * matchup(arg4)` on that facing node.
  `iterate_original_pio` does that add, in f32, on a check node as well.
  The non-acting arm calls child 0 in place on this arg2 when the 7th is
  0, and adds later lines back into it. The played weights sum to 1, so
  the buffer is still `matchup(arg4)`. `0x14012ffa5` is inside
  `step_done_1`, not a postflop walk. It loads
  `0x530(%r10,%rax,4)` into `xmm12`. `cmpl $6, %r14d` / `jbe` at
  `0x14012ffb3` skips the vector body. The taken body broadcasts that
  float and `vmulps` / `vaddps` it into the scratch at `-0x278c(%rbp)`
  (`0x14013001d`, `0x140130033`). That scratch is the 169-stride
  preflop smoother, so the arm is not wired into `go`.
  DCFR does not read the floats. [assembly]
- `combo_lock_node` (`0x14035d97b`) is the `strcmp` at `0x1400fd8d8`.
  A nonzero compare is `show_locked_combos` (`0x14035d98b`) at
  `0x1400fdcc9`. A null `0x14033d828` jumps to `0x1400f305a`
  (`missing/incorrect tree`). `0x1400c1b50` returning 0 calls
  `0x14003af00`; zero there is `0x1400f306e`
  (`can't do that on incomplete tree`, `0x14035e3b8`). A nonzero
  `0x14003ad80` jumps to `0x1400f361c`
  (`can't do that on compressed tree`, `0x14035e3e0`). Zero rejoins
  `cmpl $1, 0x14033d824`, which jumps to `0x1400f27db`
  (`Can't do that when solver is running`). A null token jumps to
  `0x1400f30c7` (`incorrect or missing argument`). The copied dword
  at offset `0x200` equal to `-1` jumps to `0x1400f695c`
  (`incorrect path`). A null node, or a type byte above 1, jumps to
  `0x1400f7c16` (`incorrect node`). The arm reads `0x52e` tokens
  through `0x1400bed90`. A zero return jumps to `0x1400f30c7`. Each
  low byte is stored at `-0x92660(%rbp)`. `r15d == 0` is the flag
  path. Nonzero `edi` clears bit 7 and sets bit 0 of `+0x18`
  (`andb $0x7f` / `orq $1` / `movq` at `0x1400fde53`). Zero `edi`
  with a null `+0x8` stores the `0x1401484d0` return (`ecx = 1`,
  `edx = 0x574`) at `+0x8`. A live `+0x8` calls `0x14000ba50`, then
  clears bit 0 and sets bit 7 (`andq $-2` at `0x1400fdedb`,
  `orb $0x80` at `0x1400fdedf`) and joins that store. Both call
  `0x14013ed30`. It returns at `0x14013ed56` when bits 0 and 7 of
  `+0x18` are both clear, when `*(node)` is null, or when bits 30
  and 31 are both clear. Bit 30 set tail-jumps to `0x140196810`.
  Bit 31 set tail-jumps to `0x140185e90`. `0x14013ed70` is the next
  function. The flag store does not itself set bit 30 or bit 31.
  `r15d != 0` calls `0x1400c6130`. A null return jumps to
  `0x1400f26da`. A live pointer stores `2 - edi` at `+0x210` and
  copies `0x52e` bytes from `-0x8f7b0(%rbp)` to `+0x220`. That
  `edi` is the `0x1400bed90` return, then cleared for a lane whose
  float at `-0x64bf0(%rbp)` is above 0 or NaN while the byte at
  `-0x8f7b0(%rbp)` is 0 (`vcomiss` / `setne` / `andl` at
  `0x1400fdc08`). `0x14000ba50` (`ret` at `0x14000bda5`,
  `0x14000bda6`, `0x14000bda7`, `0x14000bd0d`, and `0x14000be36`)
  reads byte `r8+5` before it reuses `r8`. `rcx` is the source and
  `rdx` is the destination. Kind 0 stores `dest[class[i]] = src[i]`
  for `i` in `0 .. 1325`. `class` is the int32 table at
  `*(0x140370020)`. A shared class keeps the highest `i`. Kind 1 or 2
  returns at `0x14000bda6` with no store. Kind 3 or 4 copies `0x52e`
  bytes. The scalar copy at `0x14000bda8` runs when `(dest - src - 1)`
  as a uint64 is at most `0x1e` (`jbe` at `0x14000bb4a`); every other
  distance takes the vector copy and returns at `0x14000bd0d`. Both
  write `dest[i] = src[i]` for `i` in `0 .. 0x52d`. A kind above 4
  that is not 5 returns at `0x14000bda7` with no store. Kind 5 is
  `0x14000bd10`. The `pushq %rbp` at `0x14000bd18` is that arm.
  It orders bytes `r8+3` and `r8+4` so `ecx` is the smaller and `edx`
  the larger, calls `river_slot`, and loads `0x140389708` with no null
  test. A finished `build_tree` has published that qword. `start` is the
  int32 at `global + 0x2b18 + 4 * slot`. A `start` above 1325 returns
  with no store. A negative `start` is not rejected. Otherwise `k` runs
  while `eax < 0x52e - start` (`cmpl` at `0x14000bd9e`), so the last
  stored index is `1326 - start - 1`. `dest[k]` is the source byte at the
  sign-extended int16 that begins record `start + k`. Records are 8
  bytes and begin at `qword[global + 8 * slot]`. That int16 is the combo
  index, so `dest[k]` is the user's byte for the live combo at strength
  `k`, and the bytes past that count stay 0. The order inside an
  equal-key run is the partition of `0x1400057a0` (`river_live_order`,
  test `river_partition_orders_equal_keys`).
  The call at `0x1400fded2` is the zero-`edi` arm. `rdx` is the pointer
  at `node+8`, allocated just above when that pointer was null. `rcx`
  is `rbp-0x90c70`. `r8` is `rbp-0x928b0`. The dword at `node+0x20`
  is stored at that record and the word at `node+0x24` is stored at
  `+4`, so byte `+5` is `node+0x25`. The bytes at `rbp-0x90c70` are
  not filled in the window that reaches the call. `+0x210 == 2` at
  `0x1400fdee8` calls `0x14000be40` with `rcx = object+0x220`,
  `rdx = rbp-0x8e2f0`, and that same board record copied from the
  node in `r14`. It then calls `0x140121540` and, after that return,
  zero-extends each of `0x52e` bytes at `rbp-0x79770` into the dwords
  at `rbp-0x64bf0`, calls `0x1401e9590`, and jumps to the newline at
  `0x1400fde31`. `+0x210 == 1` jumps to `0x1400fdf79`. That arm
  `memset`s `0x2970` bytes at `rbp-0x50070` to 0, calls `0x140139790`
  with that buffer, `current_tree`, `r8d = 1`, and `node+0x20`, then
  stores 1 at `rbp-0x64bf0` for each lane of the row
  `buffer + type * 0x14b8` whose float is above 0 or NaN (`setb`
  after `vcomiss` of 0) and 0 otherwise, and joins the same
  `0x1401e9590` call. Any other `+0x210` prints `0 ` (`%d ` at
  `0x14035bedd`, `edx` held at 0) `0x52e` times through
  `printf_stdout`, then byte `0xa` through `0x140308a48`.
  `0x140120f40` (`ret` at `0x140120f53`, `0x140120f5f`, and
  `0x140120f6e`; next function `0x140120f70`) writes two dwords.
  A null `rdx` stores 0 and 1 and returns 1. A nonzero dword at
  `rdx+4` stores that dword at `(%rcx)` and the dword at `(%rdx)`
  at `+4`. A zero dword at `rdx+4` stores `(%rdx)` at `(%rcx)` and
  0 at `+4`. The call at `0x1400fdb39` passes
  `rdx = rbp-0x9266c` and `rcx = rbp-0x92878`. The `0x210`-byte
  copy at `0x1400fda39` lands at `rbp-0x92870`, so that source is
  the dwords at copy offsets `0x204` and `0x208`. `rbp-0x92664`
  is copy offset `0x20c` and is not written here.
  `0x140121540` (`ret` at `0x1401217c1`, `0x1401218fb`, and
  `0x140121acf`; next function `0x140121b70`) takes source bytes
  in `rcx`, dest bytes in `rdx`, a pair in `r8`, and a mode in
  `r9d`. A null `r8`, or both pair dwords equal to 0, copies
  `0x52e` bytes. The scalar copy at `0x140121ad0` runs when
  `(dest - src - 1)` as a uint64 is at most `0x1e`. The vector
  copy writes offsets `0 .. 0x51f`, then the qword at `0x520`
  and the bytes at `0x528 .. 0x52d`. Otherwise the int32 table
  is `0x140346700`, `0x52e` entries per row, stride `0x14b8`.
  Mode 4 stores `dest[table[dword0 * 0x52e + i]] = src[i]` for
  `i` in `0 .. 1325` and does not read the second dword. Any
  other mode writes `scratch[table[dword1 * 0x52e + i]] = src[i]`
  and then `dest[table[dword0 * 0x52e + i]] = scratch[i]`. The
  scratch is `0x52e` bytes at `rsp+0x10`. The table bytes were
  not copied out. The call at `0x1400fdbad` passes
  `rcx = rbp-0x92130`, `rdx = rbp-0x90c70`,
  `r8 = rbp-0x92878`, and `r9d` from copy offset `0x20c`.
  The show call at `0x1400fdf3e` passes `rcx = rbp-0x8e2f0`,
  `rdx = rbp-0x79770`, `r8 = rbp-0x8f5ac`, and `r9d` from
  `rbp-0x8f5a4` (the dword at `r8+8`). Those two slots were
  not traced. `0x1401e9590` (`ret` at `0x1401e9696`; next
  function `0x1401e96a0`) calls `0x1401226b0` with
  `rcx = rsp+0x20`, `rdx` the incoming `rcx`, and `r8` the
  incoming `rdx`, then prints `0x52e` dwords from that scratch
  as `%d ` (`0x140364a4c`) and byte `0xa`. `0x1401226b0`
  (`ret` at `0x140122775`, `0x14012296b`, and `0x1401229f5`;
  next function `0x140122a00`) copies `0x14b8` bytes when `r8`
  is null. A live `r8` stores
  `dest[int32(r8 + 4*i)] = src[i]` for `i` in `0 .. 1325`.
  The show call at `0x1400fdf6f` passes `rcx = rbp-0x64bf0`
  and `rdx = qword[0x140345fe8]`. That file qword is 0, so a
  null pointer prints the `0x52e` zero-extended bytes in order.
  `0x140120f70`, called at `0x1400fdb5a` with
  `rcx = rbp-0x8e2f0`, `rdx = rbp-0x79770`,
  `r8 = rbp-0x92878`, and `r9d` from copy offset `0x20c`,
  was not finished. The int table was not extracted, so the
  command stays uninstalled. `0x140139790` (`ret` at `0x14013987b`) takes
  the buffer in `rcx`, the node in `rdx`, a dword in `r8`, and a
  6-byte record in `r9`. The width is the uint16 at `+0x2a` and the
  type is byte `+0x26`. A type other than 0, 1, or 4 returns with
  no store when `r8` is 0 or the width is 0. Otherwise that arm
  calls `0x140026560` once per lane and then takes the `jne` at
  `0x140139840`, because the loop does not write byte `+0x26`.
  Type 0 or 1 enters `0x140139afe`. Type 4 jumps to `0x140139b15`
  with `eax = 2`, skipping the load of the uint16 at `+0x28`.
  The shared body copies `width` floats from row `s` of `*(node)`
  to row `s` of the buffer. The row stride is `0x14b8`. Type 0 or 1
  reloads the uint16 at `+0x28` each row and stops when that value
  is at most `s`. Type 4 runs `s` in `0 .. 1`. A zero width copies
  nothing and still advances. The vector and scalar tails are that
  copy. The walk then joins `0x1401397e8`. A zero `r8` or a zero
  width returns. Otherwise each lane calls `0x140026560` with the
  record copied from `r9` and the lane in `edx`. A zero return
  leaves the lane. A nonzero return on type 4 stores 0 at the lane
  and at `+0x14b8` (`0x140139846`). A nonzero return on type 0 or 1
  enters `0x14013987c`. A child count of 0 stores nothing.
  Otherwise the dword at `buffer + s*0x14b8 + 4*lane` is set to 0
  for every row `s` in `0 .. count-1`. `count` is the uint16 at
  `node+0x28`, and `rsi` is `buffer + 4*lane`. The 8-wide arm
  runs while `count > s` with `s` a multiple of 8. The bytes at
  `0x14035fd80` are `00 01` repeated, and the dwords at
  `0x14035fd70` are `0, 1, 2, 3`, so both compares see `count`
  in every lane. The mask is clear only when `count > s+8`.
  The scalar arm stores that same dword for the remaining rows
  and jumps to `0x140139800`.
  `0x140139fd0` is the next function. `0x140026560` (`ret` at
  `0x1400265eb`, `0x1400265f5`, and `0x140026602`) is the lane test
  that other walks already use. `rcx` is a 6-byte record and `edx`
  is the combo. A zero byte at `+5` returns 0. Otherwise the two
  int32 tables at `0x14036ffc0` and `0x14036ffd0` supply the combo's
  cards. It returns 1 when either card equals one of board bytes
  `0 .. min(count, 5) - 1`. A count above 4 still stops at byte 4.
  `0x140026610` is the next function and was not entered.
  `0x140196810` (`ret` at `0x140196a97`) is the bit-30 tail.
  `rcx` is the node and `rdx` is a byte mask. The count is the
  uint16 at `+0x28` and the width is the uint16 at `+0x2a`. A count
  of at most 1, or a zero width, returns with no store. Otherwise
  `base` is `*(node)`. For each row `s` in `0 .. count - 2` and each
  lane `i` in `0 .. width - 1`, a null mask copies every lane and a
  live mask copies only where `mask[i]` is nonzero. The store is
  `base[s * width + i] = base[((2 * count - 1) + s) * width + i]`.
  The mask is `width` bytes and is reread for every row. The vector
  and scalar tails are that copy. `0x140196fa0` is the next function.
  The tail-jump's `rdx` was not re-read, and this store is not installed.
  `0x140139fd0` (`ret` at `0x14013a06b`) takes the node in `rcx` and
  a float source in `rdx`. No caller was in the window around it.
  `0x1402f3750` is the probe and was not entered. After it, `edx` is
  still byte `+0x26` and `dil` is byte `+0x25`. Street 1 or 2, and
  any street above 5, calls `0x140308af0` with `ecx = 1`. Street 3
  or 4 calls `0x140139180` with the node and the incoming source.
  Street 0 calls `fold_class_mean` on each row, then
  `0x140139180` with the node and the scratch. The row limit is the
  uint16 at `+0x28` when the type is at most 1, and 2 when the type
  is 4. Each call passes the scratch row in `rcx` and the source row
  in `rdx`, and both rows then advance by `0x14b8`. Street 5 and a
  type other than 4 calls `0x140139180` on the scratch without a
  gather. Street 5 and type 4 calls `gather_river_row` once, source
  in `rcx` and scratch in `rdx`, with the record copied from
  `node+0x20` and `node+0x24`, then `0x140139180`. Street 5 and a
  type of at most 1 does that gather for each row `s` in
  `0 .. count - 2`, and a count of at most 1 skips it. `0x14013a180`
  is the next function. None of this is installed.
  `0x14000be40` (`ret` at `0x14000bf2e`, `0x14000c0fd`, `0x14000c1a8`,
  `0x14000c1a9`, `0x14000c1aa`, and `0x14000c23e`) is the same kind
  test on byte `r8+5`. Kind 0 stores `dest[i] = src[class[i]]` for
  `i` in `0 .. 1325` through the same table. Kind 1 or 2 returns with
  no store. Kind 3 or 4 copies the same `0x52e` bytes, scalar when
  `(dest - src - 1)` is at most `0x1e`. Kind 5 is `0x14000c100`,
  inside this function. `show_locked_combos` mode 2 reaches it. The
  store is `dest[int16] = src[k]` for that same `k`, not a gather into
  lane `k`. The `pushq %rbp` at `0x14000c108` is that arm. A kind other
  than 0 through 5 returns with no store. `0x14000c240` is
  `gather_river_row`, the next function. The qword at `0x140389708`
  starts null on this arm too.
  `show_locked_combos` was not reduced.
  `combo_lock_node`'s `0x140185e90` skips a combo whose payload byte is
  0 and copies when the byte is nonzero (`cmpb $0` / `jne` at
  `0x140185f12`). The call runs only when a lock bit and bit
  `0x80000000` are both set. Street 5 goes through `0x14000bd10`.
  Mode 0 is not ported on its own. Neither command is ported. [assembly]
- `0x140121b70` (`ret` at `0x140121d46` and `0x140121d79`; next
  function `0x140121da0`) takes a dest in `rcx`, a 6-byte record
  in `rdx`, and a pointer in `r8`. A null `r8`, or a zero byte at
  `rdx+5`, copies those 6 bytes and returns. Otherwise it copies
  the first `min(byte+5, 3)` bytes into a zeroed 6-byte slot.
  A byte above 3 replaces byte 3 with the low byte of the int32
  at `0x140346140 + 4 * (int32(r8) * 0x34 + source[3])`. A byte
  above 4 then sets output byte 4 from the low byte of
  `table[int32(r8) * 0x34 + table[int32(r8+4) * 0x34 + source[4]]]`.
  A byte of at most 4 leaves output byte 4 at 0. Output byte 5
  is the original `rdx+5`. No caller was in this window. The
  table bytes were not copied out. Not installed. [assembly]
- `set_equal_strats` on a node with no algorithm bits calls `0x14013df40`.
  The fill, the river mask, and the copy into the payload are the
  `original_pio` strategy init section. The unlocked flop and turn copy is installed, including a lock, a combo mask, and bit `0x2000`. The river mask and street 0 are not. [assembly]
- `reset_icm_tables` fills two `0xc0000`-byte buffers with `0xbf800000` (-1) and
  replies ok. `set_icm_point` allocates that pair when it is missing, then stores
  one finite float `>= 0` for `OOP`/`hero`/`0` or `IP`/`villain`/`1` at an index
  below `0x30000`. A bad argument leaves the -1 fill in place. The malloc-failure
  label is shared with `set_icm_point` and was not given its own message. Nothing
  in the solver reads the tables yet. [ghidra]
- `show_memory`'s private callee is `total_physical_memory`: `GlobalMemoryStatusEx` and
  `ullTotalPhys`. It does not format the reply. `available_physical_memory` is
  `ullAvailPhys`, which includes standby cache. Windows calls that API. Linux reads
  `MemAvailable`, falling back to `MemFree` when the key is absent. On macOS the
  free-page list is the wrong stand-in: it stays near the free-page target, under the
  142 MB margin, while `kern.memorystatus_level` is the percent `memory_pressure`
  calls system-wide free. hiros uses that percent of physical RAM. [assembly]
- `show_tree_memory` prints `tree memory: %llu MB (nodes and stores %llu MB, strategies %llu MB)`,
  then `tree estimate: %llu MB` when the board byte is greater than 2, then
  `process memory: resident %llu MB, peak %llu MB, swapped %llu MB` when the process
  query succeeds. The first line's numbers are 4 MB slab counters. hiros prints the
  stride sum instead: chance and terminal headers as nodes, decision nodes as
  strategies. On Windows the process line is `K32GetProcessMemoryInfo`: working set,
  peak working set, and `max(0, private usage - working set)`. Linux uses `VmRSS`,
  `VmHWM`, and `VmSwap`. macOS uses resident size, the lifetime peak footprint, and
  `max(0, footprint - resident)`. [assembly]
- `deactivate`'s private callee is `turboactivate_error`: a table of TurboActivate messages
  (`TA_E_*`), not the rest of the command.

`compare_pot_shorts` (`0x1400038c0`) compares the ushorts at `+0x2e` and
`+0x30`. The larger first ushort returns 0, the smaller one returns 1, and
equal returns 2. `free_node_shallow` (`0x140052940`) frees one node's
buffers and does not walk children. Type 2 calls `0x14004ff60` first.
Type 3 frees the child array and the node. A type above 4 frees nothing.
`free_node` (`0x140053950`) is the recursive release used when a line edit
drops a sibling. `or_type4_flags` (`0x140057ab0`) is the only one of these
that stores: on a type-4 node it clears the metadata mask
`0xfffffffc3eff5fff` and ORs in its second argument. [assembly]

`free_payload` (`0x14013d2b0`) frees the qword at `node+0` through `release_block`
(`0x140147f80`) and stores 0. `release_block` returns on a null pointer. A live pointer loads the qword at
`pointer-8` and decrements the dword at the start of that block. It returns
while that count stays nonzero. `block_alloc` (`0x1401481b0`) returns at `0x140148220` with the 4 MB block in `rax`. `0x140148260` is the next function (`ret` `0x1401483ba`; a count above `0x400000` calls `exit` at `0x1401483cf`; a null `calloc` calls `0x140148160` at `0x1401483e0`). It calls `0x1401481b0` when the slot's first qword is null, then bumps. `rcx` is the byte count and `rdx` is one 48-byte slot of the table at `0x1404d3a20`. The parallel qword is `0x1404d3620 + 16 * index`, where `index` is `(slot - 0x1404d3a20) / 48`, and a new slab adds 1 there. The count is rounded up to a multiple of 16 before the bump (`0x574` becomes `0x580`). The user pointer is 16-byte aligned, and the qword at `pointer-8` is the block. The returned bytes are not written. `block+4` is 0 after `0x14015e700` and 1 after `0x140308bb8`. `block+8` is the slot. A fresh slab sets the cursor to `slab+16` and the qword at `slot+0x10` to `0x10`. The first `0x574` bump from that cursor returns `slab+32`. `0x14015e700` moves `rcx` to `rdx`, clears `ecx`, sets `r8d` to `0x3000` and `r9d` to 4, and tail-jumps through `0x14054cc20`. A null result calls `0x140308bb8` with `ecx` 1 and `edx` `0x400000`. If that is also null, the string `tree pages` is passed to `0x140148160`. `0x1401484d0` multiplies sign-extended `ecx` by `rdx` and tail-jumps to `0x140148260`. Its slot is `0x1404d3a20 + 48 *` the signed dword at the pointer `0x1402f3820` returns for `0x14034f840`. `0x1402f3820` (`ret` `0x1402f386c` and `0x1402f397b`; next function `0x1402f3a80`) reads the qword at `arg+0x10`. The image value there is 0. A zero loads `0x14054af18` (`.bss`, image 0), adds 1, and stores the sum at both. A new object copies 4 bytes from `0x14035ff0c`, which are 0, and that dword is the slot index. A null allocation jumps to `0x140334876`. `0x140148490` passes `rcx` through as the byte count and uses that same slot. `0x140148440` multiplies `ecx` by `rdx` and tail-jumps to `0x140148260` with slot `0x1404d3a20 + 48 * index + 24 * r8d`. `0x140148510` (`ret` `0x1401486c8`; next function `0x1401487f0`) follows `0x1401484d0` and is not that tail. `rcx` is the byte count, `rdx` is a slot, and `r8d` is the alignment. A count above `0x400000` prints the same corrupted-tree line and `exit(1)`. `r8d <= 0` rounds the count up to a multiple of 8 and returns `cursor+8`. `r8d > 0` rounds the count up to a multiple of `max(r8d, 8)` and returns a pointer aligned to `r8d`. The qword before that pointer is the slab. `0x1401487f0` multiplies `ecx` by `edx`, keeps `r8d`, and tail-jumps to `0x140148510`. Its slot adds `24 * r9d` to the `48 * index` base. `clear_type2_bits01_or_type4_dword` (`0x14002f200`) returns the type
byte. Type 2 clears flag bit 1 only (`andq $-3` at `0x14002f228`, mask `~2`)
and, when `node+8` is non-null, stores dword 0 at that pointer. The hand name
says bits 0 and 1. The mask leaves bit 0 set. Type 4 stores dword 0 at
`[node+8]+0x28` when that pointer is non-null. Any other type stores nothing.
None of these stores is a float lane.
`algorithm_flag_or_v4_small` (`0x140161720`) returns the qword `algorithm_flag`
(`0x1404d9410`), or `0x80000000` when that qword is 0. `side_table_nonzero`
(`0x14006b8c0`) returns 0 when the qword at `0x140395180` is 0, and otherwise
returns 1 only when the dword at `0x140395194` is nonzero. `v4_large_count`
(`0x140197ff0`) is 0 when `edx < 2` and otherwise `ecx * (1 + 3 * (edx - 1))`.
`v4_small_count` (`0x140188120`) is 0 when `edx <= 1`. For a positive width it
is the integer already checked against width 1081 and two actions (2706).
`v4_small_step` (`0x140188ef0`) returns at `0x14018900b`. It passes each
of six buffers to `memset` (`0x1403088b8`) with value 0 and count `0x14b8`.
The first walk call, at `0x140188f78`, has `rcx = rsp+0x40`,
`rdx = rsp+0x1500`, `r8` the incoming node, and `r9 = rsp+0x29c0`.
The fifth dword is 0, the sixth is 0, and the seventh is the incoming
float. The second call, at `0x140188fed`, has `rcx = rsp+0x3e80`,
`rdx = rsp+0x5340`, the same node, and `r9 = rsp+0x6800`, with the
fifth dword 1. It then calls `clear_type2_bits01_or_type4_dword`. The prologue at `0x140189010`
is a different function and returns at `0x1401890db`. Its walk call at
`0x1401890c3` has `rcx = *(arg) + 0x14b8 * sign_extend(dword[arg+0x20])`,
`rdx = rsp+0x1540`, `r8 = *([node+0x10] + 8 * sign_extend(dword[arg+0x20]))`,
and `r9` equal to the return of `0x14000d7d0`. `node` is
`qword[arg+0x10]`. The fifth dword is `dword[arg+0x18]`, the sixth is
0, and the seventh is `float[arg+0x1c]`. At that call the first
argument is `rsp+0x80` and the second is `qword[arg+0x8]`. `rsi` is
set from `rcx` once (`0x14000d7d5`) and `rbx` is set from `rdx` once
(`0x14000d7dc`). `retq` at `0x14000da14` returns the first argument.
`retq` at `0x14000ddeb` returns the second. `exit` at `0x14000da3d`
is not a return. `byte[r8+5]` is `byte[node+0x25]` and `byte[r9+5]`
is `byte[child+0x25]`, because the call copies `uint16 [node+0x24]`
to descriptor byte 4 and `uint16 [child+0x24]` the same way. When the
child street equals the parent street plus one, both streets are at
most 4, and `0x1400b3d20` returns non-null, the separated path writes
1326 floats `dest[i] = s * src[i] * row[i]` into the first argument
and returns it. `s` is the float `0x1400b3d20` stores at `[rsp+0x3c]`, `src`
is the second argument, and `row` is the return. The vector body is
`0x14000dad0` through the two scalar stores at `0x14000ddb8` and
`0x14000ddd1`. It runs when both `(dest - 4 - row)` and
`(dest - 4 - src)` compare unsigned-above `0x18`. The other arm, `0x14000e27c`, is that same product one lane at a time.
`xmm0` is still the float from `[rsp+0x3c]`, `rbx` is still the second
argument, and `r11` is still the returned row. It stores
`dest[i] = s * src[i] * row[i]` for `i` in `0 .. 1325` and returns the
first argument. A null return from `0x1400b3d20` on that both-at-most-4
path, and the arm where the streets are not one apart and both are at
most 4, return the second argument with no store into the first. Which
arm this walk takes depends on those two street bytes. [assembly]

When the child street byte is 5, the function orders `byte[child+3]`
and `byte[child+4]` and calls `river_slot` with the smaller in `ecx`
and the larger in `edx`. `start` is the int32 at
`qword[0x140389708] + 0x2b18 + 4 * slot`, and the records begin at
`qword[qword[0x140389708] + 8 * slot] + start * 8`. A `start` above
1325 returns the first argument and stores nothing. A negative `start`
is not rejected. For each `k` in `0 .. 1326 - start - 1`, `int16` is
the signed word at that record. The one-apart path reaches this arm
only after `0x1400b3d20`, and only a non-null return stores
`dest[k] = s * src[int16] * row[int16]`. `s` is that same stored float at
`[rsp+0x3c]`, `src` is the second argument, and `row` is that return.
A null return on that path, and every not-one-apart entry to this arm,
stores `dest[k] = src[int16]` with no scale and no row. Lanes at and
above `1326 - start` are left as they were. The 8-wide body is that
same store. [assembly]

When the parent street byte is 5 and the child street byte is not 5,
the same `start` and record base come from `byte[parent+3]` and
`byte[parent+4]`. The store runs the other way:
`dest[int16] = src[k]` for the same `k`. A `start` above 1325 stores
nothing. Any other pair of street bytes calls `puts` (`0x140308a50`)
with `Incorrect arguments for convert_range` at `0x140356e08` and then
`exit` (`0x140308af0`) with status 1. [assembly]

`0x140189010` is `walk_one_child`. Nothing in the image calls or
jumps to it. The body through `ret` at `0x1401890db` is the deal and
one call of this walk. It stores no strategy after that call. The
street-equal arm of the walk, entered by `je` at
`0x1403233f4`, loads its address with `leaq` and passes it as `rcx`
to `0x1402cef10` (not entered). `rdx` is `rbp-0x29d0`, `r8d` is 0,
`r9d` is `0x28`, the fifth dword is 8, and the sixth is 1. That arm
first calls `malloc_or_die` (`0x140148850`) with `rcx = A * 0x14b8`
and `rdx` the string `a node's buffers` at `0x140360c50`, and stores
the return at `qword[arg+0]`. A nonzero size is passed to `malloc`
(`0x140308bc8`). A zero size asks `malloc` for 1 byte. A null result
calls `out_of_memory` (`0x140148160`) with that string and the
requested byte count and does not return here. A nonzero count is
printed by `printf_stdout` as `ERROR: out of memory (%s, %llu bytes)`.
A zero count uses `ERROR: out of memory (%s)`. Both paths then call
`__acrt_iob_func(1)`, `fflush` (`0x1403089e8`), and `_exit(1)`
(`0x140308ab0`). `A == 0` then leaves at `0x14032415f` to
`0x140325300`, which calls `0x1402cf9e0` and jumps to `0x14032445b`.
That frees the pointer and jumps to `0x140323611`. It builds no child
task. Otherwise `r14d` is cleared and one task is built per
child index `0 .. A-1`. `qword[arg+0x10]` is the walk's node.
`dword[arg+0x18]` is the walk's fifth dword. `float[arg+0x1c]` is the
walk's `xmm6`, still the seventh argument loaded at `0x1403233b3`.
`dword[arg+0x20]` is the child index. `qword[arg+0x8]` is `rdi` after
`0x1402cf960`, which was not entered, so that qword is not named here.
The group ends with `0x1402cf9e0` at `0x140324338`. The cleanup then
calls `0x14000c8a0` once per child. `rcx` is the walk's first buffer,
`rdx` is the `malloc` pointer plus `0x14b8 * index`, `r8` is the node,
and `r9` is the child. It then `free`s that pointer (`0x140308bc0` at
`0x14032445e`) and jumps to `0x140323611`. [assembly]

The walk's join
`0x1402cf9e0` is `GOMP_taskgroup_end`. Its stores are taskgroup bookkeeping.
It does not write a strategy or a regret. [assembly]

The type-2 path at `0x1403233d3` zeros that first buffer before any child
runs. `rcx` is `rsi`, `edx` is 0, and `r8d` is `0x14b8` (`memset` at
`0x1403233de`). This window does not store a float through `rsi`. When the
street byte equals the dword at `0x1404d9424` it jumps to `0x140324128`.
When `uint16 [node+0x28]` is 0 it jumps to the scale below. Otherwise each
child is `0x14000d7d0`, then the walk, then `0x14000c8a0` with `rcx` still
that buffer (`0x1403234aa`). One arm of `0x14000c8a0` adds the second
argument into the first: `rbx` is `rcx` (`0x14000c8c3`) and `rsi` is `rdx`
(`0x14000c8c0`). That arm runs when the child street byte is 4 and is not
the parent street plus one (`cmpb` at `0x14000c911`). `vaddps` at
`0x14000c94c` is `dest + source`, stored by `vmovups` at `0x14000c95f`.
The arm where the child street equals the parent street plus one
starts at `0x14000cd92`. It calls `0x1400b3d20` with the parent's and
the child's six board bytes. `rax` is kept in `r15`. The child street
is re-read from `[child+0x25]`. Street 5 leaves at `0x14000d529`. Any
street other than 4 leaves at `0x14000d7b0`. A null `rax` jumps to
`0x14000c91a`, the plain add of the original slab. When the street is 4
and `rax` is not null, `vmulps` at `0x14000cdf3` writes
`stack[i] = row[i] * src[i]` at `rsp+0x40` (`row` is `r15`, `src` is the
slab). The tail does the same for the last six floats (`0x14000d028`,
`0x14000d02c`). `rsi` then becomes `rsp+0x40`. If the destination is not
within 24 bytes after that stack buffer, `ja` at `0x14000d052` joins the
vector add. Otherwise `vaddss` at `0x14000d062` stores
`dst[i] += stack[i]` back through `rbx`. The pointer multiplied as the
row is the return of `0x1400b3d20`. That function copies its third
argument into `rsi` (`movq %r8, %rsi` at `0x1400b3d3a`). Its only float
stores are the two `vmovss` through that pointer. On the path through
`0x1400b41a8`, `movl` at `0x1400b41a8` copies `r14d` into `r9d`. `vmovss`
at `0x1400b41c0` stores the float at `r10+8+4*r14`, and the `retq` at
`0x1400b3faa` returns `qword[r10+0xd8] + r14*0x14b8` (`imulq` at
`0x1400b41b2`, `addq` at `0x1400b41b9`; the epilogue does not write
`rax`). The qword at `r10+0xd8` sits `0xd0` bytes after `r10+8`, which is
52 floats. This path is the one where the first argument's street byte
equals the street byte at `r10+5`. There is no compare of `r14` against
52. When the qword at `0x1403b3a70` is not 0, `r10` starts as
`0x1403b3998`. The other success store, `vmovss` at `0x1400b3f70`, runs
only when that cached street byte is 3 and `edx` is not -1. `rax` is
`qword[r10 + 8*(edx+0x1c)]` (`leal` at `0x1400b3f44`, `movq` at
`0x1400b3f48`). The stored float is the one at `rax+4*r14`, and the
return is `rax + 0xd0 + r14*0x14b8`. A null qword while `r10` is still
`0x1403b3998` jumps to `0x1400b3fd0` and returns 0 with no store and no
call. `callq 0x1400b2dd0` at `0x1400b3f60` runs only when `r10` is some
other pointer. A null return from that call returns 0 with no store. A
non-null return is the `rax` base of that same float and row. That call
was not entered. The fail epilogue at `0x1400b3fd0` falls into `xorl
%eax` at `0x1400b3fee`. `r14` is a board byte of the second argument and
`edx` is a board byte of the first, each left by the bit tests, not one
fixed offset and not a lane. `0x1400b4270` copies `r15d` into `r14d` and
jumps to `0x1400b3ed4`. `0x1400b4278` clears `r8d` and jumps to
`0x1400b3e87`. The next function is `0x1400b4280`. This caller passes
`&[rsp+0x3c]` and does not read that float back; its product stays
`row[i] * src[i]`. This product is not a regret discount. [assembly]

When `qword[0x1403b3a70]` is 0, the only entry is `je` at `0x1400b3d40`,
before `rcx` is written. The street is `byte[rcx+5]`. The three cards are
`byte[rcx]`, `byte[rcx+1]`, and `byte[rcx+2]`. A null qword at
`0x1403b3c50`, or a street byte of 2 or less, returns 0. Otherwise those
bytes are ordered low to high as `lo`, `mid`, and `hi`, and the slot is
`qword[qword[0x1403b3c50] + 8*index]` with
`index = hi*(hi-1)*(hi-2)/6 + mid*(mid-1)/2 + lo`. The products divide
exactly. The same count matches the instructions for every triple of
bytes. Bytes 3 and 4 are not part of this index. A non-null slot becomes
`r10` and joins `0x1400b3d46`. A null slot loads
`qword[qword[0x1403b3c40] + 8*index]`. A null there returns 0. A non-null
pointer is left in `rax` and `0x1400b2ce0` is called with `rcx` still
that index, `rdx` the second argument, `r8` the qword at `0x1403b3c40`,
and `r9` the first argument. That callee was not entered. Its return
becomes `r10` for the same join. [assembly]

Street 5 of the same arm starts at `0x14000d529`. The bytes at
`[child+0x24]` and `[child+0x23]` are ordered so `ecx` is the smaller
and `edx` the larger, then `callq 0x14001ff40`. A null `r15` jumps to
`0x14000d1aa` before any product. `eax > 1325` jumps to `0x14000d7a6`,
which sets `rsi` to `rsp+0x40` and jumps to `0x14000d394` with no
product stored. Otherwise `ecx` becomes `1326 - eax`. The table is
`qword[qword[0x140389708] + 8*eax] + 8*int32` at offset `0x2b18` of that
record. The first product, `vmulss` at `0x14000d59e`, is
`stack[0] = row[sext16(word 0 of that table)] * src[0]`, stored at
`rsp+0x40` (`vmovss` at `0x14000d5a2`). `row` is the live-in `r15` and
`src` is the live-in `rsi`. Later lanes in the window repeat that
multiply into the stack. `0x14000d794` then sets `rsi` to `rsp+0x40`
and jumps to `0x14000d1b5`. `0x14001ff40` returns
`1326 + min * (min - 101) / 2 - max` and stores nothing. A null
`0x140389708` faults on the load at `0x14000d54e` before that product.
The qword is null on a fresh image. Hiros does not invent the 1,081-lane
permutation, and a river gather that would load the qword is not a stored
write. This product is not a regret discount. [assembly]

`0x14000d1b5` adds that source into the destination by a signed int16
index. `rbx` and `rsi` are live-in. The first store, `vmovss` at
`0x14000d1cc`, is `dst[sext16(word at r14)] += src[0]`. `jg` at
`0x14000d1af` skips every store when `eax > 1325`. The same add repeats
for the later lanes. The int16 is the combo index stored at record word
0, so once the object exists each live combo is added once. `0x14000d394`
is the list walk: a zero dword at `(%r13)` leaves to `0x14000cd81`. A
nonzero dword is the second argument of `0x140120e90` and the first
argument is the suit saved in `edi`. That function returns `max` when
`min` is 0 and `a + b + 1` otherwise (`cmovel` at `0x140120ea7`, `ret`
at `0x140120eab`). The first store at `0x14000d402` is
`dst[int32[base + (selector * 1326 + combo)]] += src[0]`. `base` is the
qword at `0x140370080`. Its file bytes are `00 67 34 40 01 00 00 00`,
which is `0x140346700`. `imulq $0x52e` at `0x14000d3dd` is that 1326-int
stride, not a float scale. These adds are not a regret discount. [assembly]

After `0x14000f250` returns, the type-2 join at `0x140323611` scales the
walk's first buffer in place. `movq %rsi, %rdi` at `0x140323629` makes `rdi`
that buffer. The street is the byte at `[node+0x25]`. `vdivss` at
`0x14032364c` sets the scale to `1.0 / (48.0 - float(street))`. `1.0` is
`0x140360d00` and `48.0` is `0x140361110`. The loop at `0x140323660` adds
`0x160` to `rdi` and stops when `rdi` reaches `buffer+0x14a0`, which is
fifteen trips. Each 32-byte chunk is `vmulps` by that broadcast and stored
back. The first store is `vmovups` at `0x140323681`. The tail multiplies
four floats at `+0x14a0` (`vmulps` at `0x140323804`, `vmovups` at
`0x140323810`) and two floats at `+0x14b0` (`vmulps` at `0x14032380c`,
`vmovlps` at `0x140323818`). That covers all 1,326 lanes. `0x14002f200` is
then called with the node in `rcx`. This product is not a regret discount,
and `Game::iterate` stays the hiros DCFR kernel. [assembly]

`0x14031b5a0` is the acting-player body the walk calls. `A <= 1` jumps to
the epilogue at `0x14031b8ec` (`jle` at `0x14031b63e`) and stores no front.
Bit `0x4000000` saves `node+8 + 0x530` at `rsp+0x358` (`0x14031b693`).
Bit 7 of the flag qword saves `node+8` at `rsp+0x300` (`andl $0x80` at
`0x14031b750`, `movq` at `0x14031b78d`). `orq` of those two slots at
`0x14031caaf` / `je` at `0x14031cac8` is the clear path: `A == 2` calls
`0x1403151b0` (`0x14032235f`), `A == 3` calls `0x140316540`
(`0x14032243f`), `A == 4` calls `0x140318620` (`0x140322955`), `A` in
5..=16 calls `0x1401728e0` (`0x14031b8e7`), and `A > 16` takes the same
epilogue (`jg` at `0x14031b841`) with no store. Those four callees are
the `v4_small` update. The u16 loop at `0x140321182` is the other side
of that `je`. Its only entry from `0x14031cace` is `A <= 3`
(`cmpl $2` / `jbe` at `0x14031e116` on `A - 1`). A normal node, with
bit 7 clear and no incentive pointer, does not enter it. [assembly]

When bit 7 is set, `movq 0x8(%r9)` at `0x14031b781` stores that pointer
at both `rsp+0x318` and `rsp+0x300`. `orq` of `rsp+0x300` and the
incentive slot `rsp+0x358` at `0x14031b808`, then `jne` at
`0x14031b810`, enters `0x1403221b0`. Width 0 jumps to the same
epilogue. Any other width jumps to `0x14031cace` (`jmp` at
`0x1403221d1`). There `vmovss %xmm6, (%r10,%rsi,4)` at `0x14031d693`
runs before the byte test. `r10` is `0x10(%rbp)`. `xmm6` is the
horizontal sum formed above that store. A null incentive pointer then
skips the hand when the f32 at `0x20(%rbp)+4*rsi` is ordered at most 0
(`jae` at `0x14031d6ae`). A greater weight loads `rsp+0x318` and
compares the byte at that pointer plus `rsi` (`cmpb` at `0x14031d6b8`).
A nonzero byte falls through to the hand increment at `0x14031d6c2`.
A zero byte jumps to `0x14031d949`, which calls `0x140308b38` with
`rcx = rsp+0x370`, `rdx = rsp+0x4f0`, and `r8 = [rsp+0x1b8]`, then
compares `r13d` with the byte at `[rsp+0x290]+rsi`. The stores after
that call are not a named strategy write. A nonzero byte skips that hand in the v4 walks and stores no front.
The zero-byte path after `0x14031d949` is still not a named strategy
write, so a free hand on `v4_small` keeps the callee. A river partial
lock is still refused
while `0x140389708` is null. [assembly]

On the `v4_large` acting prologue the same two flag bits are different
slots. `0x14032f7c1` restores the parent value. `movl` at `0x14032f818`
stores `flags & 1` at `-0x92b0`. `movq $0` at `0x14032f7ff` clears
`-0x92d0`, and bit 7 set (`testb $0x80` at `0x14032f81f`) stores
`node+8` there (`0x14032f827`). The earlier `movq %r8, -0x92b0` at
`0x14032cbb3` is the scratch allocation, overwritten by that `movl`.
Incentive bit `0x4000000` clear jumps to `0x140331e60` with `rax` still
0 from the `andl`. Ordered `t < 6` (`jbe` at `0x140331e72` not taken)
sends a nonzero `-0x92d0` or a set `-0x92b0` to `0x14032f87e` with
`-0x9298` zero (`0x140331e98`). Both clear call the callees at
`0x140331ea8`. Ordered `t >= 6` reaches `0x140331da2`, and `r9` at
`0x140331dca` is 1 only when `-0x92d0` is null and bit 0 of `-0x92b0`
is clear. A clear `r9` also enters `0x14032f87e`. After the value store,
`-0x9298 == 0` reaches `0x14032fbc9`. Bit 0 set jumps to the next hand
at `0x14032fc07`. A positive weight and a null `-0x92d0` jump to
`0x1403323ba`. A non-null pointer compares `(%r10,%rax)` (`cmpb` at
`0x14032fbfc`): byte 0 takes `0x1403323ba`, a nonzero byte takes the
next hand. `0x1403323ba` is not a named strategy write. It begins
`cmpl $6, %edx` / `ja 0x1403321a6`. The fall-through loads one float
from `(%r11,%r12,4)` into `-0x3f10(%rbp)` and jumps to `0x1403322c8`.
`edx` there is `A - 1` from `0x14032fb6c`, so `cmpl $6` picks the
eight-lane gather when `A > 7`. File bytes at `0x14033009a` are
`48 83 bd 68 6d ff ff 00` then `c4 41 7a 11 24 84` then
`0f 84 1b fb ff ff`, which stores the value dot and jumps to
`0x14032fbc9` when `-0x9298` is null. A nonzero mask byte then takes
the next hand and leaves the front. Byte 0, and a null pointer, enter
the gather and the strategy store. `iterate_v4_large` and
`iterate_v4_small` skip that combo. A non-null mask also forces the
inline body at `0x140331e80` for every action count. On
`iterate_v4_large` that free hand uses the same body. An unlocked node
with `A <= 16` still calls the existing callee. `iterate_v4_small` is
unchanged. [assembly]

On that edge the stored halfword at payload u16 `base + 2*(a*W + h)` is the
top 16 bits of `p`, rounded by `(bits + ((bits >> 16) & 1) + 0x7fff) >> 16`,
or 0 when `p <= 0`. Unordered keeps the rounded bits. `p` is not the
`vrsqrtss` result. That Newton step runs after the store and writes scratch
at `rsp+0x430`. With `bf` the old u16 shifted left 16 and read back as f32,
`s` the f32 at `rsp+0x3b0+4*a`, `k298` the f32 at `rsp+0x298`, and `k310`
the f32 at `rsp+0x310`:

`p = (bf * k298 + 0.2 * s * s) * k310`

`rsp+0x2b4` is filled from the f32 at `0x140353bc0`. The file image of
that dword is bits `0x3c23d70a` (0.01). The store is `vmovss` at
`0x140323ef4`. Street byte 5 takes `je` at `0x140323ee4` to
`0x1403240c5`, loads `0x140361050` (bits `0x358637bd`, about `1e-6`)
into `xmm2`, and jumps to `0x140323ef2`, so the store writes that
value. Any other street falls through, loads `0x1403610e8` (bits
`0x3c23d70a`, 0.01), and stores that. Street 5 does not skip the store.
`vmovss` at `0x14031cbc8` copies the loaded dword into `rsp+0x2b4`. A
later block, reached when `jbe` at `0x14031c49d` is taken, writes the
integer 0 to that slot (`movl` at `0x14032140c`). That `jbe` still sees
`vcomiss` of `xmm5` against a zeroed register. `vaddss` at `0x14031ecfe`
adds the slot into the `vrsqrtss` input only. The halfword `p` is the
multiply by `k310` on the instruction before that add, so the slot is
not part of `p`. The same split is at `0x14032127b`. `0.2` is `0x140361030`. `k298` is
`0.8 * xmm5` (`0.8` at `0x140360da0`). `k310` is the matching reciprocal:
`1/g` on the ordinary `g > 0` arms (`g` is the f32 at payload `G`), about
`1e30` (`0x140361098`) when the neighborhood count is 0 or the average is
below about `1e-27`, and `999.9999389648438 / avg` (`0x1403610dc`) otherwise.
On the neighborhood arm `xmm5` is the value just stored to `G`, about
`1e-30` (`0x14036109c`) or `0.001 * avg` (`0.001` at `0x1403610ac`). On the
other arms `xmm5` is still `g`. The large-average arm is `0x140322493`.
`xmm11` there is still the `0.001` loaded at `0x14031c47e`. It stores
`xmm13 = 0.001 * avg` and reciprocal `0x1403610dc / avg` at `[rsp+0x310]`,
then jumps to the halfword rescale at `0x14031c9ef`. The `g` store is
`vmovss` at `0x14031caa7`. Scale `0.12` is stored at `0x14031cabf`, and
both extra pointers null takes `je` to the ordinary dispatch at
`0x14031b816`. `|t - 80| < 0.5` and `|t - 130| < 0.5` take `ja` at
`0x1403232c0` and `0x1403232db` back to the same sum. Outside those three
neighborhoods the `t >= 30.5` arm stores `1/g` and scale `0.12` and does
not rescale. `iterate_v4_small` refreshes on iterations 31, 80, and 130
and then runs the same packed update. [assembly] The `rsp+0x350` factor (`0.24` or `0.12`)
scales `s` only after the halfword store. `s` is `(rsp+0x4b0+4*a) - dot`.
When the extra pointer at `[rsp+0x358]` is null and `A-1 <= 6`, lane 0 of
`rsp+0x4b0` is the f32 at the acting player's `rdx` plus `4*h`, lane 1 is
that address plus `0x14b8`, and lane 2 is written only when `A > 2`, at
plus `0x2970`. The walk's one call passes that `rdx` as the stack scratch
allocated for the equal arm. On the non-null extra path with `A <= 3`,
the subtract is in this function. After the `rsp+0x4b0` stores,
`jbe` at `0x14031defe` is taken because `A-1 <= 2`. `0x140322f6d` zeros
`xmm6` and jumps to `0x14031df6d`. `jbe` at `0x14031df7a` skips the
4-wide product. The scalar steps at `0x14031dfcb`, `0x14031dfeb`, and
`0x14031e007` add `rsp+0x4b0[a] * rsp+0x370[a]` into that zeroed `xmm6`
for each `a < A`. `jbe` at `0x14031e01e` goes to `0x14032297b`, which
zeros the indexes and jumps to `0x14031e078`. `jbe` at `0x14031e085`
reaches `vsubss` at `0x14031e0c3`, which stores `rsp+0x4b0[0] - xmm6` at
`rsp+0x3b0`. Action 1 is stored the same way when `A > 1`, and action 2
when `A > 2`. The third `vsubss` also writes that difference back into
`xmm6`. `s[a]` is `lane[a] - dot`, and `dot` is the sum of
`lane * weight` over the actions. When `edi == A` after the wider sum,
`je` at `0x14031df64` reaches `0x140322b8a`, which stores the first eight
`rsp+0x4b0` lanes minus the broadcast of `xmm6` at `rsp+0x3b0`. That edge
is `A >= 8`. The two groups added before the horizontal sum are the eight
floats at `rsp+0x4b0` times `rsp+0x370`, plus, when `A >> 3` is not 1, the
eight floats at `rsp+0x4d0` times `rsp+0x390`. This is not a load of an
old regret. `Game::iterate` stays the hiros DCFR kernel. [assembly]

When that extra pointer is not null and `A <= 3`, the same lanes are a
sum. `r10` is `[rsp+0x358]` (`0x14031de86`) and `r8` is `[rbp+0x18] + a*0x14b8`.
`vmulss` at `0x14031dea0` is `xmm10 * extra[a]`. `vaddss` at `0x14031deaa`
adds the scratch float at `4*h` on that plane. `vmovss` at `0x14031deae`
stores it at `rsp+0x4b0+4*a`. Action 1 is the same with stride `0x14b8`
(`0x14031debc`, `0x14031dec7`, `0x14031decf`) and runs only when `A > 1`.
Action 2 uses stride `0x2970` (`0x14031dedd`, `0x14031dee4`, `0x14031deec`)
and runs only when `A > 2`. `xmm10` is the matchup loaded at
`0x14031d699` from `[rbp+0x20] + 4*h`, and nothing writes it before
action 2. The lane is `matchup[h] * incentive[a] + child[a][h]`. The
4-wide body at `0x14031de18` and the 8-wide body at `0x14031ddd9` are
that same product. This writes the lane. It does not subtract the dot,
and it is not a regret update. [assembly]

The same hand overwrites the returned value. The clear-path store at
`0x14031d693` is replaced at `0x14031d92e` by `strat · child` plus
`sum_a(weight[a] * matchup[h] * incentive[a])`. Adding the incentive
into the child planes before that dot is the same number. Suit iso has
already run. `jae` at `0x14031d934` (matchup `<= 0`) skips the strategy
update after that store. [assembly]

The strategy record on this side is the clear-path record. After the
`q` adjust, `0x14031f078` divides by the sum of the adjusted `q` and
writes `rsp+0x430`. `rsp+0x470` is `mix * p + (1 - mix) * anchor`.
The byte at `[rsp+0x340] + h` is the lowest-index argmax of `rsp+0x430`
(`ja` is strict). The halfwords at `payload + 2*(a*W + h)` are
`pack_prob` of the other actions, in order. `A == 2` stores one word:
action 1 when the byte is 0 (`0x140322f64` then `0x14031fbb5`), action 0
when the byte is 1 (`0x140322f8d` then `0x14031f831`). The anchor byte
at `[rsp+0x290] + h` and the anchor halfwords do the same on
`rsp+0x470` (`0x140322f3b` / `0x140322f98`). For `A == 2` the bit-log
multiplies by `float(A)`, which is `0.5 / q`. A `q` at or below the
f32 at `0x1403610f0` (about `1e-12`) stores that constant and skips the
bit-log (`0x1403212fd`). The clear-path update does not have that floor.
`pack_prob` of a value that small is 0 when another action is ordinary.
`[rsp+0x338]` is the hand index (`movl %esi` at `0x14031ce08`). A
nonzero combo-lock byte still skips that hand's weight copy. Hiros
keeps the whole-node lock. `r14` at `vcvtsi2ss` `0x14031cad9` is still the
prologue `uint16` at `node+0x28` (`movzwl` at `0x14031b623`). Every
bit-0-clear path into `0x14031cace` leaves that register alone. `movl
%r14d, %r13d` at `0x14031cd9d` is that same `A`. The `A <= 7` blend stub
`0x140323349` zeros the index and jumps to `0x14031f122`, which stores
`q / sum` at `rsp+0x430` and `mix * p + (1 - mix) * anchor` at
`rsp+0x470`. The `A <= 7` lane stub `0x140322985` zeros the index and
jumps to the scalar product at `0x14031de09`. The 4-wide lane multiply is
`vmulps` at `0x14031de3a`. For `A == 3` and winner 1, `0x1403224d5` stores
byte 1 and packs action 0 at `0x14031f831`, then `jbe` at `0x14031fa2a`
lands in `0x140323304`, which jumps to `0x14031fbb5` with the slot equal
to the winner. `0x14031fd32` stores `pack_prob` of action 2 into that slot
and stops because the next index equals `A - 1`. That is the wide record.
[assembly]

The 8-wide hand sum at `0x14031d468` stores one f32 before those planes.
`vsubss` at `0x14031d468` is `xmm15 - xmm8`. `vcmpnltss` at `0x14031d479`
is true when `xmm15 < xmm8` is false, including when the compare is
unordered. `vblendvps` at `0x14031d487` keeps the difference in that case
and 0 when the compare is false. `vmovss` at `0x14031d48d` writes that
lane through the pointer loaded from `[rsp+0x2e0]`. The `jbe` to
`0x140321127` is after the store. It is taken when the unsigned dword at
`[rsp+0x330]` is at most 6. That target clears `r11`, `r10`, `xmm11`, and
`xmm6`, then jumps to `0x14031d5a9`. It has no store.

An earlier stub at `0x14031c270` stores the address `rsp+0x4f0` into
`[rsp+0x320]` (`movq` at `0x14031c27e`) and jumps to `0x14031bd04`. It does
not write the eight floats. When the `jbe` is not taken, `vmulps` at
`0x14031d4fc` multiplies eight
floats at the live-in `r12` by the eight floats at `rsp+0x4f0`. The
strides are `0` through `7` times `0x14b8`. If `(r13d >> 3) != 1`,
`vmulps` at `0x14031d56f` adds eight more, from `rsp+0x510`, at `8`
through `15` times `0x14b8`. The adds from `0x14031d57c` to `0x14031d599`
fold those products into `xmm6`. When `r13d` equals that count rounded
down to a multiple of 8, `je` at `0x14031d5a0` enters `0x140321100`, and
`vmovss` at `0x140321111` stores `xmm6` at `([rbp+0x10]) + 4*rsi`. The
`cmpq` of `[rsp+0x358]` does not skip that store. The `je` is after it.
None of these stores loads an old regret, multiplies it by a discount,
and writes it back. `Game::iterate` stays the hiros DCFR kernel. [assembly]

A second halfword, at payload `P + 2*(a*W + h)`, is written by the scalar
tail at `0x14031f89e` (and the same three tests at `0x14031f916`,
`0x14031f98c`, and `0x14031f9f9`). `P` is `[rsp+0x368]`, `W` is
`[rsp+0x360]`, and `h` is `[rsp+0x338]`. `s` is the f32 at
`rsp+0x430 + 4*a`, which is the scratch the Newton step writes, not `p`.
The fall-through into `0x14031f853` zeros `xmm7` at `0x14031f839`. The first
lane's `vcomiss` at `0x14031f86c` stores u16 0 when `s <= 0` and the compare
is ordered (`jae` at `0x14031f870`). An unordered compare does not take that
branch. `vcomiss` at `0x14031f872` stores u16 `0xffff` when `s >= 0.5` and
that compare is ordered (`jae` at `0x14031f87f`). Otherwise `vaddss` at
`0x14031f881`, `vsqrtss` at `0x14031f885`, `vmulss` at `0x14031f889`,
`vaddss` at `0x14031f891`, and `vcvttss2si` at `0x14031f899` store
`trunc(sqrt(2*s) * 65535 + 0.5)`. `65535` is the f32 at `0x140360d50`
(`00 ff 7f 47`) and `0.5` is `0x140360ce0`. This is still a packed halfword.
[assembly]

When bit 0 of the flag at `[node+0x18]` is set, `0x14031b960` runs for
`W != 0`. `W` is `uint16 [node+0x2a]`, copied from `r15` into `rbx` at
`0x14031b66c`. `xmm1` is the broadcast of the f32 at `0x140360d20`, and
`[rsp+0x320]` is the broadcast of `0.5` from `0x140360ce0` (`0x14031b6af`,
`0x14031b6bd`, `0x14031b6c6`). This arm copies those into `xmm8` and `xmm9`
(`vmovaps` at `0x14031b96c` and `0x14031b99e`). `vmovq` at `0x14031b9ca`
puts the same constant in lanes 0 and 1 of `xmm6`; the next dword,
`0x140360d24`, has the same bits `0x37800080`, and lanes 2 and 3 stay 0.
`vmovq` at `0x14031b9e0` puts `0.5` in lanes 0 and 1 of `xmm5`
(`0x140360ce4` is also `0.5`). `rdx` is `W`, `[rsp+0x310]` is `2*W`,
`[rsp+0x300]` is `8*W`, and `[rsp+0x330]` is `*(node)`. There is no
multiply in this arm. The next window's stores of those scales are the
`rsp+0x4f0` weights below. [assembly]

Those two broadcasts are stored before the bit-0 test. `vmovaps` at
`0x14031b6c6` writes the `0.5` broadcast to `[rsp+0x320]`, and `vmovaps`
at `0x14031b6cf` writes the `0x140360d20` broadcast to `[rsp+0x2f0]`.
Both arms of `jne` at `0x14031b6dc` already have those slots. In that
same window `[rsp+0x354]` is `A-1`, `[rsp+0x368]` is `(node)`,
`[rsp+0x338]` is the arithmetic shift by 1 of `((A-1)*W + 1)`, and
`[rsp+0x340]` is that payload plus `4` times the shift. `W` is
`uint16 [node+0x2a]`. `[rsp+0x358]` is 0, or `[node+8] + 0x530` when bit
26 of `[node+0x18]` is set. `jle` at `0x14031b63e` leaves when signed
`A <= 1`. The `vmovss` of `[rbp+0x30]` into `xmm0` is not stored in this
window. [assembly]

The prologue window `0x14031b5a1` through `0x14031b628` has no branch.
`vmovaps` spills `xmm6` through `xmm15` at `rsp+0x530` through
`rsp+0x5c0`. `movq` at `0x14031b61b` stores `rcx` at `[rbp+0x10]`, and
`movq` at `0x14031b61f` stores `rdx` at `[rbp+0x18]`. `r8` and `r9` are
not stored. `movzwl` at `0x14031b623` loads `uint16 [r9+0x28]` into
`r14d` and does not store it. [assembly]

When that flag bit is clear, one edge writes the three scale slots used
later by the combines. `t` is the f32 loaded from `[rbp+0x30]`. At the
walk's call `0x140326ba3`, that slot is the caller's `[rsp+0x20]`, and
`vmovss` at `0x140326b8e` stores `xmm6` there. This window does not write
`xmm6`. `xmm6` is callee-saved, and the calls just above do not change it,
so `t` is whatever `xmm6` the walk still holds. It is not shown to be the
constant 30. `[rsp+0x28]` is the integer 0 (`0x140326b80`), and
`[rsp+0x30]` is `uint16 [node+0x2a]` (`movzwl` at `0x140326b7b`).
The `vinsertps` at `0x1403266d8` does not fall into that call. The arm
begins at `0x1403268b3`, reached by `je` at `0x140324a73` when the type
byte equals the fifth dword, and only from `jne` at `0x14032386e` when
`uint16 [node+0x28]` is not 1. That `jne` is the type 0 or 1 side of the
walk prologue. `vmovss` at `0x1403233b3` has already loaded `xmm6` from
`[r10+0x30]`, and `r10` is the entry `rsp+8`, so the slot is the
caller's `[rsp+0x30]`. Nothing from that load through the `je` writes
`xmm6`. `v4_small_step` (`0x140188ef0`) copies its incoming `xmm1` into
`xmm6` at `0x140188f1a` and stores that float at `[rsp+0x30]` before
both walk calls (`0x140188f5d`, `0x140188fcf`). `je` at `0x140326af0`
reaches the acting-player setup when the dword at `0x1404d9420` is 0
and skips `0x140120bf0`, `0x140122ea0`, and the `0x140123630` loop.
That address is in `.bss`. On that skip, `t` is still `xmm1` of
`v4_small_step`. That `xmm1` is an integer converted with `vcvtsi2ss`,
not the constant 30. In `0x14018c8b0`, `ebx` enters as `edx` and `vpxor`
at `0x14018c8eb` zeros `xmm6`. The converts at `0x14018c921`,
`0x14018c96f`, `0x14018c9ae`, `0x14018c9e1`, `0x14018ca15`,
`0x14018ca43`, and `0x14018cc22` write `float(ebx)` or `float(edx)` into
`xmm1` and then call `0x140188ef0`. `addl $1, %ebx` at `0x14018c914`
runs before the convert at `0x14018c921`, so that first `xmm1` is
`float(incoming edx + 1)`. A pass count `r8d <= 0` stores nothing and
returns 0 (`xorl` at `0x14018cc49`). The `retq` at `0x14018ca7a` returns
`r15d`. The fourth argument, kept in `rdi`, is an optional callback.
A null callback is not called. Before a step whose trip counter is not
1, a non-null callback is `callq *%rdi` with `rcx` the fifth argument
and `edx` the integer about to be converted. A zero `eax` goes to
`0x14018cc40`, subtracts 1 from `r15d`, and returns without that step.
Byte `[node+0x26] == 4` chases the first child while that child's byte
`+0x26` is 4. The one-thread steps still use the original node. The arm
at `0x14018caae` continues only when `0x1402c6d00` returned above 1,
`0x1402ca7a0` returns 0, the chased node is still type 4, and its street
byte is 4 or 5. Otherwise it rejoins the one-thread loop. On that
continuation calls `0x1402f3820` (not entered) and then
`0x140179930` when `dword[object+0x30]` is not 0. A zero return from
that lookup, or a return whose updated index is not `dword[object+8]`,
stores 0 at `[object+0x30]` and runs `sum_tree_aw` on the first child.
A return of 1 whose index equals `dword[object+8]` loads
`double[object+0x10]` instead and skips both. Either double, when
ordered below `100000.0`, rejoins the one-thread loop. The
`0x1402ca500` call on the other edge was not entered.
`0x140179930` looks up `rdx` in the 24-byte slots at `*(rcx)`, starting
at the int `*(r8)`. An index already at least `dword[rcx+8]` returns 0.
Otherwise it stores `index + 1` through `r8` and requires
`qword[slot]` to be the node. The pack it compares with `qword[slot+8]`
is `byte[node+0x26]`, `uint16[node+0x2a]` shifted left 8, and
`uint16[node+0x28]` shifted left 32. A type byte at most 1 with a
non-null `[node+8]` also puts `uint16` at `[node+8]+0x52e` in bits
48..63. A mismatch returns 0. A match with `dword[slot+0x10] == 0` or
`A == 0` returns 1. Any other match returns 1 only when every child
matches the same way. A zero child return fails the parent. There is
no float store. The other call, at `0x14018b7e2`, converts
`edx` after `addl %esi, %edx`. There `edx` was reloaded from
`dword [rbx+0x28]`, `esi` is `dword [rbx+0x20]`, and the store after the
call writes that reloaded dword plus 1 back to `[rbx+0x28]`. The other
ways into `0x140326b7b` do run `0x140120bf0`, `0x140122ea0`, and
`0x140123630`. Those three listings contain no `xmm6` write.
`0x140120bf0` calls `0x140120a10` and `0x140120440` without saving
`xmm6`. `0x140120440`'s own listing has no `xmm6` write. Its calls are
`0x1402f3750`, `0x140308bc8`, `0x1403088b8`, `0x140308a50`, and
`0x140308af0`, and those were not entered. `0x140122ea0` calls
`0x1402c6a20` and `0x140120440` without saving `xmm6`. `0x1402c6a20`
has no `xmm6` write and tail-jumps to `0x140309224`, which also has no
`xmm6` write and calls `0x14030902d`. That body has no `xmm6` write
either. It calls `0x140308fe5`. That body has no `xmm6` read or write.
`0x140308ee6` returns 1 when its pointer is in `[-3, 0]` and 0 otherwise.
It has no `xmm` and no call. `je` at `0x14030900a` skips `0x140308f1a`
when that return is 0, which is every pointer outside `[-3, 0]`.
`0x140308f1a` itself has no `xmm`. It calls `malloc` (`0x140308bc8`)
with `ecx = 0x18` and, if the later `cmpxchgq` fails, `free`
(`0x140308bc0`). Those two thunks were not entered. On an ordinary
pointer the non-skip frames checked here do not write `xmm6`.
`0x140120a10` spills `xmm6` at `0x140120a38` and zeros it.
`jne` at `0x140120b6a` skips the `sete` and lands at `0x140120ba7`,
and both of that block's exits jump to `0x140120b7c`. The only `retq`
is `0x140120ba6`, after the reload at `0x140120b99`. That call
preserves `xmm6`. `30.0` is
`0x1403610a0` and `1.0` is `0x140360d00`. `jb` at `0x14031b7b9` leaves when
`t > 30` or the compare is unordered. That jump lands at `0x14031c460`,
and `xmm15` is still the `1.0` loaded at `0x14031b795`. `vcomiss` there
compares `t` with `30.5` (`0x1403610a4`). `jb` at `0x14031c468` leaves to
`0x14031d770` when `t < 30.5` or the compare is unordered. On the other
side, ordered `t >= 30.5`, `vmovss` at `0x14031c494` stores
`min(max(6.0 / t, 0.001), 1.0)` at `[rsp+0x2b0]`. `6.0` is `0x1403610a8`
and `0.001` is `0x1403610ac`. The flags for the following `jbe` still come
from the compare of `g` with `0` at `0x14031c47a`, so that store happens
before the `g <= 0` leave. The `t < 30.5` block at `0x14031d770` requires
ordered `g > 0` (`jbe` at `0x14031d778` leaves otherwise). It stores `1.0`
at `[rsp+0x2b0]`, `0.12` (`0x140361094`) at `[rsp+0x350]`, and `1.0 / g`
at `[rsp+0x310]`, then jumps to `0x14031b800`. The next `vcomiss` of `t` against
`30` is followed by `vxorps` (it does not change flags) and `jne` at
`0x14031b7c8`, so the fall-through is ordered `t == 30`. `g` is the f32
loaded from `rdx` at `0x14031b7a9`. On the fall-through of `jne` at
`0x14031b6dc` (bit 0 of `[node+0x18]` clear), `rdx = (node) + 4*r8` with

`r8 = floor((A*W+1)/2) + 2*floor(((A-1)*W+1)/2) + 2*floor((W+3)/4)`

for the non-negative 32-bit values those shifts see. `A` is
`uint16 [node+0x28]`, `W` is `uint16 [node+0x2a]`, and `(node)` is the
qword reloaded from `[rsp+0x368]`. The `imull` and both `sarl`s are
32-bit. `addq` at `0x14031b72e` is the last change to `r8` before the
load. Bit 7 of the same flag qword does not change `r8`. The taken
`jne` does not reach this load. `jbe` at `0x14031b7d3` leaves when
`g <= 0` or that compare is unordered. On the fall-through, `vdivss` at
`0x14031b7d9` sets `xmm4 = 1.0 / g`. The stores are `[rsp+0x2b0] = 1.0`,
`[rsp+0x350] = 0.24` (`0x140361090`), and `[rsp+0x310] = 1.0 / g`.
`jne` at `0x14031b7c8` is ordered `t < 30` (the `t > 30` case already
left). It lands at `0x14031d739` with `xmm11` still 0 and `xmm15` still
`1.0`. Ordered `g > 0` stores `[rsp+0x2b0] = 0`, `[rsp+0x350] = 0.24`,
and `[rsp+0x310] = 1.0 / g`, then jumps to `0x14031b800`. The `jbe`
there leaves to `0x1403226ff` when `g <= 0` or the compare is unordered.
That block stores `[rsp+0x2b0] = 0` and `[rsp+0x350] = 0.24`, and does
not store `1/g`, then jumps to `0x14032138b`.
On the `30 < t < 30.5` arm, `jbe` at `0x14031d778` lands at
`0x14032252b` and stores `[rsp+0x2b0] = 1.0` and `[rsp+0x350] = 0.12`
(`0x140361094`). It does not store `1/g`. The jump from there to
`0x14032138b` is a separate edge. The other edges that reach the
combines write those slots elsewhere. This is not a regret update, and
`Game::iterate` stays. [assembly]

On the straight fall-through from `0x14031b7d9` to the action-count
tests, `xmm5` is still `g` and `[rsp+0x310]` is still `1.0 / g`.
`0x14031b800` through `0x14031b847` does not write `xmm5` or those
slots. Both combines and the 5-to-16 body do `pushq %rbp; movq %rsp, %rbp`,
so `[rbp+0x70]` is the caller’s `[rsp+0x60]` at the `call` and
`[rbp+0x78]` is `[rsp+0x68]`. The `A == 3` call at `0x14032243f`
stores `g` at `[rsp+0x60]` (`0x140322405`) and `1.0 / g` at
`[rsp+0x68]` (`0x1403223bd`, `0x1403223f1`). The `A == 4` call at
`0x140322955` does the same (`0x1403228fa`, `0x1403228f1`,
`0x14032291b`). For those two calls the checked halfword
`v = (bf * float[rbp+0x70] * 0.8 + 0.2 * d * d) * float[rbp+0x78]`
is `0.8 * bf + (0.2 / g) * d * d`. The `A` in 5..16 call at
`0x14031b8e7` stores `g` at `[rsp+0x68]` and `1.0 / g` at `[rsp+0x70]`,
so the callee sees `g` at `float[rbp+0x78]` and `1.0 / g` at
`float[rbp+0x80]`. Its scalar product is multiplied by that `1.0 / g`.
When `0x140175541` runs, `[rsp+0x510] = 0.8 * float[rbp+0x78]`
(`vmulss` at `0x14017551e`, `0.8` at `0x140360da0`), so on this
fall-through the `bf` coefficient is `0.8 * g` and the halfword is the
same `0.8 * bf + (0.2 / g) * d * d`. `je` at `0x1401754b7` skips that
store when the byte at `[rsp+0xcb]` is 0. Other jumps into
`0x14031b800` and `0x14031b816` are separate edges. `Game::iterate`
stays. [assembly]

One of those edges is `0x1403232ac`, reached by `jbe` at `0x14031c4bf`
when `0.5 <= abs(t - 31)`. `t` is `xmm0`. The `jb` at `0x14031b7b9` has
already required `t > 30` or an unordered compare, `vcomiss` at
`0x14031c460` against `0x1403610a4` (30.5) has fallen through for ordered
`t >= 30.5`, and `jbe` at `0x14031c49d` has fallen through for ordered
`xmm5 > 0`. `xmm2` is `0.5` from `0x140360ce0`. `31.0` is `0x1403610b0`
and the abs mask is `0x1403610c0`. On that edge both sides of the `jbe`
are ordered, so the condition is `abs(t - 31) >= 0.5`. `ja` at
`0x1403232c0` leaves to `0x14031c4c5` with no store when
`abs(t - 80) < 0.5` (`80.0` at `0x1403610d0`). `ja` at `0x1403232db`
leaves the same way when `abs(t - 130) < 0.5` (`130.0` at `0x1403610d4`).
The fall-through stores `[rsp+0x350]` from `0x140361094` (0.12) and
`[rsp+0x310] = xmm15 / xmm5`. `xmm15` is the `1.0` loaded from
`0x140360d00` at `0x14031b795` and is not rewritten on this edge, so the
second slot is `1.0 / xmm5`. `jmp` at `0x1403232ff` goes to `0x14031b800`.
Neither store loads the previous slot. `Game::iterate` stays. [assembly]

One hand store in the acting player is a weighted sum of child planes, not
a discounted old regret. `h` is the hand index in `rsi`. When
`[rsp+0x358]` is null, `0x14031d693` writes `xmm6` to the first buffer at
`[rbp+0x10] + 4*h`. The scalar tail of that sum is `rsp+0x4f0[a]` times the
f32 at `[rbp+0x18] + a*0x14b8 + 4*h` (`vmulss` at `0x14031d63a`, `vaddss`
at `0x14031d644`, and the same pair at `+0x14b8` and `+0x2970`). The
8-wide that feeds that store (`vmulps` at `0x14031d4fc` and
`0x14031d56f`) is the same weight times the child plane. The first
group is actions `0 .. 7`. The second group is actions `8 .. 15` and
runs only when `A >> 3` is not 1. `cmpq` of `[rsp+0x358]` is at
`0x14031d68a`, before that `vmovss`, and the move does not clobber
flags, so a null pointer keeps the sum. When
`[rsp+0x358]` is not null, `0x14031d92e` overwrites that lane with `xmm0`.
`xmm10` at `0x14031d699` is the f32 at `[rbp+0x20] + 4*h`, and the scalar
tail is `xmm10 * rsp+0x4f0[a] * extra[a]` added into `xmm0` (`0x14031d8d4`,
`0x14031d8de`, `0x14031d8e4`). The 8-wide at `0x14031d804` is that same
product: `vmulps` of `[rsp+0x358]` with `rsp+0x4f0`, then `vmulps` by the
broadcast matchup, then a horizontal sum. A second group at `rsp+0x510`
is added when `A >> 3` is not 1. Those two addresses are the scalar tail.
After that store, `jae` at `0x14031d934` still sees `vcomiss` of
`xmm10` against a zeroed `xmm5`. When that `jae` is not taken and the
qword at `[rsp+0x318]` is 0, `0x14031d964` calls `memcpy`
(`0x140308b38`) with destination `rsp+0x370`, source `rsp+0x4f0`, and
the byte count at `[rsp+0x1b8]`. `movw` at `0x14031b631` stored
`uint16 [node+0x28]` at `rsp+0x2e0`. `movzwl` at `0x14031cade` reloads
that word, and `movq` at `0x14031cb6a` stores `4 * A` as the count. No
other instruction writes that word before the count. The copy is four
bytes times the action count. A taken `jae`, or a nonzero `[rsp+0x318]`,
skips it. The Rust port keeps an ordinary copy of those weight floats.
It is not a reason to replace `Game::iterate`. [assembly]

On the flag bit 0 set path, `0x14031b960` copies the broadcast of
`0x140360d20` into `xmm8` and the broadcast of `0.5` from `[rsp+0x320]`
into `xmm9`. When `jle` at `0x14031ba0b` is not taken, `vmovaps` at
`0x14031bb0f` and `0x14031bb19` store `(float(u16) * xmm8)^2 * xmm9` at
`rsp+0x4f0`. The u16s are the ones zero-extended in that loop from the
payload pointer. The scalar tail reloads `0x140360d20` and `0.5` at
`0x14031bc47` and `0x14031bc52`. `vmulss` at `0x14031bc7b` leaves
`0.5 * (C * float(u16))^2` in `xmm0`, and `vmovss` at `0x14031bc80`
stores it at `rsp+0x4f0+4*r9`. `C` is the f32 at `0x140360d20`. Those
weights are not an old regret. [assembly]

The loop at `0x14032145a` writes another `rsp+0x4b0` block from packed
u16s. `vcvtdq2ps` at `0x1403215ad` and `0x1403215b1` converts the
zero-extended words. `vmulps` at `0x1403215b5` and `0x1403215b9` scale
those floats by the xmm reloaded from `rsp+0x2f0`. The next two `vmulps`
square that product, and `vmulps` at `0x1403215c6` and `0x1403215ca`
scale the squares by the xmm reloaded from `rsp+0x320`. `vmovaps` at
`0x1403215ce` and `0x1403215d8` store the eight lanes into the buffer
based at `rsp+0x4b0`. The loop does not read `[rsp+0x2b4]`. The adds at
`0x1403215ef` through `0x140321605` leave a horizontal sum in `xmm1`.
That sum is not stored before `0x14032161e`. `je` at `0x14032160c` leaves
to `0x1403217ba` when the count in `r10d` equals `r15d << 3`. [assembly]

The fall-through at `0x14032161e` still does not store that sum. When
unsigned `(n - 1) > 2`, four zero-extended u16s are converted and
multiplied by live-in `xmm3`, squared, multiplied by live-in `xmm12`, and
written by `vmovlps` at `0x1403216ce` and `0x1403216d7` through the pointer
built at `0x140321658` from `[rsp+0x348]`. The scalar tail reloads
`0x140360d20` and `0.5` (`0x140360ce0`) and stores
`0.5 * (C * float(u16))^2` at `rsp+0x4b0`, `+4`, and `+8` (`vmovss` at
`0x140321749`, `0x14032177b`, `0x1403217ad`). Each of those stores is
followed by `vaddss` into `xmm1`. `xmm1` is not stored in this window.
[assembly]

After the `jg` at `0x14031d979`, `0x140320d8f` zero-extends a u16 and
`vmovss` at `0x140320db6` stores `0.5 * (C * float(u16))^2` at
`rsp+0x3f0` plus the index. `C` is `0x140360d20` and `0.5` is
`0x140360ce0`. The same product is added into `xmm1`, not into the slot.
`addl` at `0x140320d52` adds an integer into `[rsp+0x300]`. At
`0x140320e58` the eight gathered lanes from `r12` are added to
`ymm6 *` the eight floats at `[r11+0x20]` and stored at `rsp+0x4d0`
(`vaddps` at `0x140320ed2`, `vmovaps` at `0x140320ed6`). `ymm6` is live-in.
At `0x140320ef0` the eight gathered lanes from `r12` are stored at
`rsp+0x4b0` with no multiply (`vmovaps` at `0x140320f64`). None of these
loads the previous float at the destination. `Game::iterate` stays.
[assembly]

`0x140321182` contains the halfword already reduced at `0x140321272` and
`0x14032127b`: `p` is in `xmm6` before `vaddss` adds `[rsp+0x2b4]` into
`xmm0` for the `vrsqrtss`. `movw` at `0x1403212ba` stores the rounded high
half of that `xmm6`, or the `cmovael` replacement. The same loop writes
scratch at `rsp+0x430`. `ja` at `0x1403212f7` is taken when ordered
`xmm0 >` the f32 at `0x1403610f0`. That arm divides `xmm15` by
`xmm0 * [rsp+0x214]`, rebuilds a float from those bits with `0x140361060`,
`0x140360dc0`, and `0x140361080`, multiplies by the original `xmm0`, and
`vmaxss` against `0x1403610f0`. `vmovss` at `0x140321224` stores that max.
The arm that does not take the `ja` stores the `0x1403610f0` constant
itself (`vmovss` at `0x1403212fd`). The slot is not loaded first. On the
path through `0x14032137a`, `vmovss` at `0x140321382` writes `0.12`
(`0x140361094`) to `[rsp+0x350]`, `movl` at `0x14032140c` writes integer 0
to `[rsp+0x2b4]`, and `movq` at `0x1403213e2` writes `rbx * 8` over
`[rsp+0x298]` before `jmp` to `0x14032145a`. [assembly]

Two entries in `0x140322386` write `[rsp+0x310]` from the f32 at
`0x1403610dc` (about `999.99994`). `vdivss` at `0x140322480` stores
that constant divided by live-in `xmm9`. `vdivss` at `0x1403224a0`
stores it divided by live-in `xmm2`. Each stub also multiplies the
divisor by another register (`0x1403610ac` into `xmm5`, or `xmm11` into
`xmm13`) and does not store that product. The slot is not loaded in
either stub. A separate entry at `0x1403226e0` stores live-in `xmm15`
at `[rsp+0x2b0]` and `0.24` (`0x140361090`) at `[rsp+0x350]`. The entry
at `0x1403226ff` stores integer 0 at `[rsp+0x2b0]` and the same `0.24`
at `[rsp+0x350]`. Both jump to `0x14032138b`. [assembly]

`0x140321ad1` stores one f32 through the pointer in `[rsp+0x2d0]`.
`vsubss` at `0x140321ad1` writes `xmm15 - xmm0` into `xmm2`. `vcmpnltss`
at `0x140321ae1` (immediate 5, NLT_UQ) compares `xmm15` with that same
`xmm0`. `vblendvps` at `0x140321aee` keeps `xmm15 - xmm0` when the
compare is true and keeps `+0` when it is false. `vmovss` at
`0x140321af4` writes that lane. The destination is not loaded first.
The fall-through of `je` at `0x140321afb` and of `jbe` at
`0x140321b09` gathers eight lanes from `rdi` at strides of `0x14b8`
(actions 0..7) are added to `ymm11 *` the eight floats at `(%r15)` and
stored at `rsp+0x4f0` (`vmulps` `0x140321b73`, `vaddps` `0x140321b78`,
`vmovaps` `0x140321b7c`). `r15` is `[rsp+0x358]`. `ymm11` is live-in.
`rsp+0x4f0` is not loaded first. The `jne` at `0x140321b88` reaches
`0x140321fae`, which does the same sum for actions 8..15: planes from
`rdi` at `(8+i)*0x14b8`, times the eight floats at `r15+0x20`, added,
and `vmovaps` at `0x140322020` writes them to `rsp+0x510`. That slot is
not loaded first. The four-wide store at `0x140321bfc` and the scalar
`vmovss` at `0x140321c45`, `0x140321c67`, and `0x140321c85` write the
same kind of sum into `rsp+0x4f0` at the running index: a live xmm times
one float from `[rsp+0x358]`, added to one plane lane addressed from
`[rbp+0x18]`. Those destinations are not loaded first. `addl` at
`0x140321efd` adds the integer `r14d` into `[rsp+0x2b4]`. [assembly]

`0x140322b78` clears `r15`, `rsi`, `xmm0`, and `xmm1`, then `jmp`s to
`0x14032161e`. It has no memory store. [assembly]

`0x14031ff0d` through `0x140320092` compares f32s already at `rsp+0x470`
and the next slots through `rsp+0x4a0`. Every `vmovss` in that window is
a load (`0x14031ff0d`, `0x14031ff16`, `0x14031ff33`, `0x14031ff53`,
`0x14031ff74`, `0x14031ff96`, `0x14031ffb3`, `0x14031ffd0`, `0x14031fff1`,
`0x14032000f`, `0x140320036`, `0x140320058`, `0x140320075`). There is no
memory store. [assembly]

`0x140320105` loads four floats from `rsp+0x470` and `0x140320129` loads
four from `rsp+0x480`. Each group is doubled and passed to `vrsqrtps`
(`0x14032013a`, `0x1403201a5`). The products use the broadcasts already
at `rsp+0x2e0`, `rsp+0x2a0`, and `rsp+0x1f0`, then add the broadcast at
`rsp+0x320` and truncate with `vcvttps2dq` (`0x1403201ba`,
`0x14032020a`). `vcmpleps` at `0x1403201de` and `0x1403201e4` compare a
lane with that `rsp+0x320` broadcast and with `+0`, and the same pair
at `0x1403201f8` and `0x1403201fe` does it for the second group. Those
masks are blended into the words before eight `vpextrw` stores at
`0x140320238` through `0x140320271`. The pointers are `[rsp+0x2b8]`,
`[rsp+0x110]`, `[rsp+0xe0]`, `[rsp+0xe8]`, `[rsp+0x100]`, `[rsp+0xf0]`,
`[rsp+0x108]`, and `[rsp+0xf8]`, each plus `rsi*2`. None of those
destinations is loaded first. `movb` at `0x1403200fe` writes `r9b`
through `[rsp+0x290] + rsi`. On the entry at `0x1403200df`, `r9d` is 15.
[assembly]

`0x1403227d8` is the entry for `A` in 4..7. It copies stack slots
(`vmovaps` at `0x140322809` through `0x14032285a`) and `jmp`s to
`0x14031e8a9`. That block has no multiply. Later in the same window,
`movb $7` at `0x140322889` and `0x1403228b6` store an action byte, and
`callq` at `0x140322955` enters `0x140318620`. [assembly]

On the scalar tail of `0x140318620`, the f32 at the first argument is
replaced by a new dot. `r14` is still the incoming `rdx`
(`movq` at `0x14031862b`, and nothing later writes `r14`). `rax` is the
running index. The four lanes are `(%r14,%rax,4)`,
`0x14b8(%r14,%rax,4)`, `0x2970(%r14,%rax,4)`, and
`0x3e28(%r14,%rax,4)`, multiplied by the four floats at `rsp+0x580` and
summed (`0x140319a16` through `0x140319a39`). `vmovss` at `0x140319a3d`
writes that sum through `[rbp+0x10] + rax*4`. `[rbp+0x10]` is the
incoming `rcx` (`0x14031869e`). The destination is not loaded on this
tail. The vector store at `0x140318d9f` / `0x140318da3` writes eight
floats of the same kind of dot. `je` at `0x140318d66` skips the reload
when the dword at `[rsp+0x2a0]` is 0, so those lanes are not the old
floats. When that dword is nonzero, `vmovups` at `0x140318d71` loads the
old eight floats and `vblendvps` at `0x140318d7c` (immediate `0x50`, mask
`ymm5` from `[rsp+0x160]`) keeps the dot where the mask is set and the
loaded float where it is clear. The old float is not multiplied.

The halfword that is loaded and stored back is a different slot. `r13`
is the pointer at `[rbp+0x48]` (`0x140318719`). `r9 = r13 + rax*2`
(`0x140319887`). `movzwl` at `0x140319a4d` loads `(%r9)`. `shll $16` and
`vmovd` make an f32 whose high half is that halfword. `xmm12` is
`0.8 * float[rbp+0x70]` (`0x14031988c`, `0.8` at `0x140360da0`). The
difference at `0x140319a49` is the first plane minus the dot. `vmulss`
at `0x140319a84` squares it, and `vmulss` at `0x140319a8d` multiplies by
`0.2` (`0x140361030`). `vfmadd132ss` at `0x140319a9e` is
`x = bf * xmm12 + 0.2 * d * d`. `vmulss` at `0x140319aa3` multiplies `x`
by the f32 at `[rbp+0x78]` (`xmm14`, loaded at `0x140319882`). The
stored word is `(bits(v) + ((bits(v) >> 16) & 1) + 0x7fff) >> 16`, or 0
when `v <= 0` and the compare is ordered (`vcomiss` at `0x140319ac7`
against the zero from `0x140319823`, `cmovael` at `0x140319acf`). An
unordered `v` does not take `cmovael`. `movw` at `0x140319ad7` writes
that word to the same `(%r9)`. `vaddss` at `0x140319aa7` adds the f32
from `[rsp+0x54]` onto `x` for the `vrsqrtss` input only. That sum is
not the stored word. The same load, shift, `vfmadd132ss`, scale by
`[rbp+0x78]`, and `movw` repeat at `(%r9,%rdx,2)` (`0x140319b7b`) and
`(%r9,%rdx,4)` (`0x140319c40`), with `edx` the dword at `[rbp+0x50]`.
The fourth store, `movw` at `0x140319d0a`, writes the same kind of word
to the address loaded at `0x140319cc2`, `[rbp+0x48] + 2*(dword[rsp+0x418] + eax)`.
This is the packed halfword update. It is not a load of an old f32
regret, and `Game::iterate` stays. [assembly]

After `retq` at `0x14031a09a`, `0x14031a0a0` through `0x14031a251` is
other entries. Four `vmovss` spill live `xmm11`, `xmm8`, `xmm9`, and
`xmm6` to `[rsp+0x5c0]`, `[rsp+0x5c4]`, `[rsp+0x580]`, and
`[rsp+0x584]`. None of those slots is loaded first. `movb $3` at
`0x14031a125` writes `(%r15,%rax)`. `movb` at `0x14031a19a` writes the
live `r10b` to that same address when `ja` at `0x14031a194` is not
taken. That `ja` goes to `0x14031a120` when ordered `xmm5 > xmm1`.
`movw` at `0x14031a15c` stores the low 16 bits of
`trunc_toward_0(sqrt(2*xmm8)*65535 + xmm2)` at `(%rcx)`. `xmm2` is
live-in. `65535` is `0x140360d50`. That store runs when `jae` at
`0x14031a12a` is not taken (`xmm0 < xmm8`, or unordered) and `jae` at
`0x14031a138` is not taken (`xmm8 < 0.5`, or unordered). `movw` at
`0x14031a1d6` is the same truncation of `sqrt(2*xmm6)*65535 + xmm2`,
when ordered `xmm8 >= xmm6`, `jae` at `0x14031a1a8` is not taken, and
`jae` at `0x14031a1b6` is not taken (`xmm6 < 0.5`, or unordered). The
block at `0x14031a1e0` puts the same truncation of `xmm7` in `r12d` and
jumps to `0x140319ec0` without storing it. The block at `0x14031a210`
sets `xmm5 = 0.25/xmm6` (`0.25` at `0x140360e64`) and leaves the later
product in `xmm11`. `jmp` at `0x14031a24c` goes to `0x140319d68`. No
store here loads an old f32, multiplies it, and writes that slot back.
`Game::iterate` stays. [assembly]

The vector halfword in the same function is the same `x`, on the tail
where `dword[rbp+0x50]` is not a multiple of 8, that dword is `<=`
`dword[rbp+0x88]`, and `dword[rbp+0x68]` is 0 (`jle` at `0x14031874c`,
`je` at `0x140318754`, `jne` at `0x1403188c0`). `A` is
`dword[rbp+0x50]`. The eight floats start at byte offset `4*(A-8)`.
The planes are `(%r14,%rax)`, `0x14b8(%r14,%rax)`, `0x2970(%r14,%rax)`,
and `0x3e28(%r14,%rax)`. `r14` is still the incoming `rdx`. The dot in
`ymm0` is those four planes times the values already in `ymm6`,
`[rsp+0x320]`, `[rsp+0x340]`, and `[rsp+0x360]` (`0x140318d38` through
`0x140318d51`). The halfword difference uses that `ymm0`, not the
blended float stored at `0x140318d9f`.

`[rsp+0x4e0]` is the broadcast of `float[rbp+0x70]` (`0x1403186fc`).
`[rsp+0x480]` is `0.8` (`0x140360da0`, stored at `0x1403188ec`).
`[rsp+0x460]` is `0.2` (`0x140361030`, stored at `0x1403188f5`).
`[rsp+0x4c0]` is the broadcast of `float[rbp+0x78]` (`0x140318740`).
`[rsp+0x520]` is the broadcast of `0x140353bc0` (`0x140318710`). For
each plane, `d` is that plane minus the dot. `vpslld $16` rebuilds
`bf` from the loaded halfword. `vfmadd132ps` at `0x140318dd0` is
`x = bf * float[rbp+0x70] * 0.8 + 0.2 * d * d`. `vmulps` at
`0x140318de0` multiplies `x` by `float[rbp+0x78]`. The shifts through
`0x140318e41` are the same rounding as the scalar tail,
`(bits(v) + ((bits(v) >> 16) & 1) + 0x7fff) >> 16`, then `vpackusdw`.
There is no `v <= 0` test on this product. `vpblendvb` at
`0x140318e58` (immediate `0x80`) keeps that new word where the mask
byte is set and the loaded halfword where it is clear. `vmovdqu` at
`0x140318e7a` writes the eight bytes to `[rbp+0x48] + 2*(A-8)`.
`r13` is `[rbp+0x48]` (`0x140318719`).

The mask is not the sign of `v`. Lane `i` in `0..7` is eligible when
`i > ((~A) & 7)` (`vpcmpgtd` at `0x1403187f9` against the dwords
`0,1,2,3,4,5,6,7` at `0x140360d80`) and the float at
`[rbp+0x20] + 4*(A-8) + 4*i` is `> 0` and the compare is ordered
(`vcmpgt_oqps` at `0x14031899c`). `[rbp+0x20]` is the incoming `r8`.
Those two masks are ANDed, packed, and stored at `[rsp+0x90]`
(`0x1403189eb`). `vpcmpgtb` at `0x140318e1e` then turns a packed
`0xFFFF` into the blend’s set bytes. An unordered float does not take
the greater-than. `vaddps` at `0x140318e01` adds the `0.01` broadcast
onto `x` after `v` is already in `ymm10`, and that sum is the
`vrsqrtps` input.

The next three `vmovdqu` stores use the same broadcasts, the same
rounding, and the same blend mask. `d` is the `0x14b8` plane minus the
dot at `(%r13,%rcx)` (`0x140318f62`), the `0x2970` plane at
`(%r13,%rdx)` (`0x14031906b`), and the `0x3e28` plane at
`(%r13,%rax,2)` (`0x14031914a`). Those addresses are the first group
plus `2*A`, `4*A`, and `6*A` bytes. The `0.01` add stays on the
`vrsqrtps` input. The arm where `dword[rbp+0x68]` is nonzero stores
the same five broadcasts (`0x14031a53e` through `0x14031a562`). Its
first group does the same `x` at `0x14031aa3d`: `bf` is the loaded
halfword shifted left by 16, `d` is `ymm4` minus the dot in `ymm13`,
and `v` is `x * [rsp+0x4c0]`. The rounding matches. The blend mask is
built the same way, from those eight floats `> 0` ANDed with
`[rsp+0x160]`, packed, and saved at `[rsp+0x2e0]` (`0x14031a5ed`
through `0x14031a64d`). `vpblendvb` at `0x14031aa90` uses that mask,
and `vmovdqu` at `0x14031aa96` writes `(%r13,%r8)`.

The block `0x14031a7d9`–`0x14031aa90` builds that dot and that
halfword. `ymm4` is the eight floats at `(%r14,%rax)` (`0x14031a912`,
insert at `0x14031a946`). The other three planes are `r14+0x14b8`
(`%ymm2`, loaded at `0x14031a8d8` while `r15` is still `r14+0x14b8`
from `0x14031a5fa`), `r14+0x2970` (`%ymm15`, after `r15` is reloaded
from `[rsp+0x3e0]`, and that slot was set to `r14+0x2970` at
`0x14031a5c6`), and `r14+0x3e28` (`%ymm10`, after `r15` is reloaded
from `[rsp+0x360]`, set to `r14+0x3e28` at `0x14031a5d5`). `vxorps` at
`0x14031a957` zeros `ymm13`. The four `vfmadd231ps` through
`0x14031a99e` are

`ymm13 = ymm7 * plane0 + plane1 * [rsp+0x3c0] + plane2 * [rsp+0x3a0] + plane3 * [rsp+0x380]`.

`ymm7` is still the `vandps` result from `0x14031a737`. The three
stack coefficients are the blends stored at `0x14031a7d9`,
`0x14031a7f8`, and `0x14031a801`. Each blend keeps `ymm0` where its
mask is set. The compares that build those masks square converted
halfwords and are not fully reduced here. `rax` then gains `[rbp+0x10]`
(`0x14031a9b4`).

`movl` at `0x14031a612` reads `dword[rbp+0x68]` and `movl` at
`0x14031a627` saves it to `[rsp+0x300]`. The straight line from there
to `testl` at `0x14031a9b8` does not write either slot. `je` at
`0x14031a9bb` skips the blend when that dword is 0. On the other side,
`vblendvps` at `0x14031a9d1` (immediate `0x80`, mask `ymm8` from
`[rsp+0x160]`) keeps the dot where the mask is set and the float loaded
from `(%rax)` where it is clear. `vmovups` at `0x14031a9e8` and
`vextractf128` at `0x14031a9f1` store that `ymm3`. The loaded float is
selected or replaced. It is not multiplied. When the `je` is taken,
`ymm3` is still the copy of the dot from `0x14031a9b0`, and that dot is
what is stored.

`vsubps` at `0x14031a9d7` is `ymm12 = plane0 - dot`, using the
unblended `ymm13`. That is the only difference squared in this block
(`0x14031aa10`). `ymm11 = square * [rsp+0x460]` and `[rsp+0x460]` is
`0.2`. `vpslld $16` rebuilds `bf` from the halfword loaded at
`(%r13,%r8)`. `vfmadd132ps` at `0x14031aa3d` is
`x = bf * [rsp+0x4e0] * 0.8 + 0.2 * d * d`, with `[rsp+0x4e0]` the
broadcast of `float[rbp+0x70]` and `[rsp+0x480]` the `0.8`. `vmulps`
at `0x14031aa47` is `v = x * [rsp+0x4c0]`, and `[rsp+0x4c0]` is
`float[rbp+0x78]`. The shifts through `0x14031aa8b` are the same
rounding as the scalar tail. `vpblendvb` at `0x14031aa90` (immediate
`0x80`) keeps the new word where `vpcmpgtb` at `0x14031aa50` is true
(`0 > byte[rsp+0x2e0]`, and that byte mask is the one stored at
`0x14031a64d`) and the loaded halfword where it is false. There is no
`v <= 0` test on `v`. `vaddps` of the `0.01` at `[rsp+0x520]`
(`0x14031aa64`) runs after those bits are taken from `v`, so `0.01`
does not enter the packed word. The other three differences, not
squared here, are `ymm2 = plane1 - dot` (`0x14031aa0b`),
`ymm5 = plane2 - dot` (`0x14031a9ec`), and `ymm6 = plane3 - dot`
(`0x14031aa01`). None of these stores loads an old f32, multiplies it
by a discount, and writes it back. `Game::iterate` stays. [assembly]

The next three stores in that arm are the same `x`. `d` is live-in:
`ymm2` at `(%r13,%rcx)` (`0x14031abae`), `ymm5` at `(%r13,%rdx)`
(`0x14031acbb`), and `ymm6` at `(%r13,%rax,2)` (`0x14031ad96`). This
block has no `vsubps`. `rcx` and `rdx` are live-in. `rax` is
`sign_extend(dword[rsp+0x41c] + dword[rsp+0x418])`. The one store of
`[rsp+0x418]` is `3*A` at `0x14031882d`. Each halfword is loaded first.
`vpslld $16` rebuilds `bf`. `vfmadd132ps` at `0x14031ab58`,
`0x14031ac5c`, and `0x14031ad3f` is
`x = bf * float[rbp+0x70] * 0.8 + 0.2 * d * d`. `vmulps` by
`[rsp+0x4c0]` is `v = x * float[rbp+0x78]`. The shifts are the same
rounding, using the `0x7fff` and the 1 left in `ymm13` and `ymm3` by
the first group. There is no `v <= 0` test on `v`. `vpblendvb`
(immediate `0x80`) keeps the new word where the first group's mask
`xmm8` is set and the loaded halfword where it is clear. `vaddps` of
the `0.01` at `[rsp+0x520]` updates `x` for `vrsqrtps` and does not
enter the packed word. None of these stores loads an old f32,
multiplies it by a discount, and writes it back. `Game::iterate`
stays. [assembly]

`0x140316540` is the three-plane body. Nothing in it writes `rdx`, so
the planes stay at the incoming second argument. The scalar tail builds
the same `x` as `0x140318620`. `xmm15` is `0.8 * float[rbp+0x70]`
(`0x140317306`, `0.8` at `0x140360da0`). The f32 dot of
`(%rdx,%r13,4)`, `0x14b8(%rdx,%r13,4)`, and `0x2970(%rdx,%r13,4)`,
times the floats at `rsp+0x440`, `rsp+0x444`, and `rsp+0x448`, is stored
at `[rbp+0x10] + 4*r13` (`0x14031746c`). `[rbp+0x10]` is the incoming
`rcx`. That slot is not loaded first. `jae` at `0x140317472` skips the
halfword write when the f32 at `[r8 + 4*r13]` is `<= 0` and the compare
is ordered. `r8` is the pointer saved from the incoming `r8` at
`[rbp+0x20]`. An unordered compare does not take that `jae`.

On the fall-through, `r14` is the pointer loaded from `[rbp+0x48]`
(`0x1403165e8`). `movzwl` at `0x14031747c` loads `(%r14,%r13,2)`. The
difference is that first plane minus the dot. `vfmadd132ss` at
`0x1403174a3` is `x = bf * xmm15 + 0.2 * d * d` (`0.2` at
`0x140361030`). `vmulss` at `0x1403174a8` multiplies `x` by
`float[rbp+0x78]`. The stored word is
`(bits(v) + ((bits(v) >> 16) & 1) + 0x7fff) >> 16`, or 0 when `v <= 0`
and the compare is ordered (`vcomiss` at `0x1403174cd` against the zero
from `0x140317439`, `cmovael` at `0x1403174d7`). `movw` at
`0x1403174e0` writes it back to the same address. `vaddss` at
`0x1403174ad` adds the f32 from `[rsp+0x4c]` onto `x` for `vrsqrtss`
only. The second action repeats the load, shift, `vfmadd132ss`, scale,
and `movw` at `(%r8,%r13,2)` (`0x1403175bd`). That `r8` is
`r14 + 2*dword[rbp+0x50]`, saved at `[rsp+0x3e0]`. The third action
does the same at `(%r9)` (`0x140317691`), and `r9` is
`r14 + 2*(r13 + dword[rsp+0x37c])`.

The vector group at `0x140316a79` zeros `ymm1`, then adds three
products into `ymm3` (`0x140316a8e`, `0x140316ae1`, `0x140316aeb`).
`vmovups` at `0x140316b26` writes eight floats of that dot through
`[rbp+0x10] + rax`. `je` at `0x140316b00` skips the reload when `r15d`
is 0, so those lanes are the new dot. When `r15d` is nonzero,
`vblendvps` at `0x140316b16` (immediate `0x70`) keeps the dot where
`ymm7` from `[rsp+0x140]` is set and the loaded float where it is clear.
The old float is not multiplied. The halfword group loads eight u16
from `(%r14,%r9)` (`0x140316b1c`). `[rsp+0x400]` is the broadcast of
`float[rbp+0x70]`, `[rsp+0x340]` is `0.8`, `[rsp+0x320]` is `0.2`, and
`[rsp+0x3a0]` is the broadcast of `float[rbp+0x78]`. `vfmadd132ps` at
`0x140316b64` is `x = bf * f70 * 0.8 + 0.2 * d * d`, with `d` the first
plane minus the dot (`0x140316b22`). `vmulps` at `0x140316b74`
multiplies by `[rbp+0x78]`. The shifts through `0x140316b96` are the
same rounding, then `vpackusdw`. There is no `v <= 0` test on this
product. `vpblendvb` at `0x140316baf` mixes that word with the loaded
u16, and `vmovdqu` at `0x140316bbe` stores it. `vaddps` at
`0x140316bb5` adds the broadcast of `0x140353bc0` (0.01) after that
word is already in `xmm12`, and that sum is the `vrsqrtps` input.
`Game::iterate` stays. [assembly]

`0x140316bc4` through `0x140316f14` continues that group. The
`vrsqrtps` and `vrcpps` chain is not an input of the stored halfword.
`(%r14,%rcx)` is loaded at `0x140316c52` and stored at `0x140316cd8`.
Its `d` is the `(%r12,%rax)` difference still in `ymm5` from
`0x140316b3f`. The next store is `(%r14,%r12,2)` at `0x140316dc6`,
with `r12 = sign_extend(r8d + dword[rsp+0x37c])` after the `addl` at
`0x140316d31`. Its `d` is the `(%r13,%rax)` difference still in `ymm6`
from `0x140316b31`. Both use the same
`x = bf * [rsp+0x400] * 0.8 + 0.2 * d * d` and `v = x * [rsp+0x3a0]`.
The add of `0x7fff` is the `ymm8` left by `vpsrld $17` at
`0x140316b7d`, and `(bits(v) >> 16) & 1` is the `ymm3` left by
`vpsrld $31` at `0x140316b6e`. There is no `v <= 0` test on `v`.
`vpblendvb` (immediate `0x90`) reuses the `xmm9` mask from
`0x140316baa`. `vaddps` of `[rsp+0x3e0]` (`0.01`) is applied to `x`
after those bits are packed. `vmovq` at `0x140316f14` writes eight
bytes through the pointer loaded from `[rsp+0x360]`. Each byte is 2
where a later compare is true, else 0 or 1 from the `i32` 1s at
`0x140360e20`, and where `0` is not greater than the byte at
`[rsp+0x220]` the old byte from `[rsp+0x80]` is kept. That is not an
f32 load, multiply, add, and store. `Game::iterate` stays. [assembly]

The next group, `0x140317e05` through `0x14031803e`, is the fall-through
of `jne` at `0x140317b98`. That branch is taken when
`r15d | dword[rsp+0x374]` is nonzero and enters `0x14031726a`. On this
side, `r12 = rdx+0x14b8` and `r13 = rdx+0x2970` (`0x140317ba8`,
`0x140317bb4`), and `r15d` is reloaded from `dword[rbp+0x68]`
(`0x140317be9`). The dot in `ymm5` is three products (`0x140317e25`,
`0x140317e52`, `0x140317e60`): live-in `ymm4` times the eight floats
loaded from `(%rdx,%rax)` at `0x140317df7`, plus the `(%r12,%rax)` plane
times `[rsp+0x2a0]`, plus the `(%r13,%rax)` plane times `[rsp+0x280]`.
`vmovups` at `0x140317e97` and `vextractf128` at `0x140317e9b` store
that dot at `[rbp+0x10] + rax`. `je` at `0x140317e71` skips the reload
when `dword[rbp+0x68]` is 0, so those lanes are the new dot. When that
dword is nonzero, `vblendvps` at `0x140317e87` (immediate `0x30`) keeps
the dot where `[rsp+0x140]` is set and the loaded float where it is
clear. The old float is not multiplied. Three earlier `vmovaps` spill
`ymm9`, `ymm3`, and `ymm2` to `[rsp+0xe0]`, `[rsp+0xc0]`, and
`[rsp+0xa0]`. They are not reloaded as a discount.

`(%r14,%r9)` is loaded at `0x140317e8d` and stored at `0x140317f32`.
Its `d` is the `(%rdx,%rax)` plane minus the unblended dot.
`(%r14,%rcx)` is loaded at `0x140317fb5` and stored at `0x14031803e`.
Its `d` is the `(%r12,%rax)` plane minus that same dot. Both use
`x = bf * [rsp+0x400] * [rsp+0x340] + [rsp+0x320] * d * d` and
`v = x * [rsp+0x3a0]`. Those slots are the broadcasts at `0x140316661`
(`float[rbp+0x70]`), `0x140316797` (`0.8`), `0x1403167c1` (`0.2`), and
`0x14031666a` (`float[rbp+0x78]`). This fall-through does not execute
the scalar `movl` at `0x1403172af`. The shifts add `0x7fff` and
`(bits(v) >> 16) & 1`, both taken from the all-ones register built at
`0x140317ea6`, then `vpackusdw`. There is no `v <= 0` test on `v`.
`vpblendvb` keeps the new word where `0` is greater than the live
`xmm12` byte and keeps the loaded u16 otherwise. `vaddps` of
`[rsp+0x3e0]` hits `x` only after that word is packed. On this
fall-through the slot is still the `0.01` broadcast from
`0x14031663f`; the pointer `movq` at `0x140317328` is on the other
side of the `jne`. The sum is the `vrsqrtps` input. `ymm5` is still
the `(%r13,%rax)` plane minus the dot when the window ends, and it is
not stored here. `Game::iterate` stays. [assembly]

The same three-plane function stores another eight halfwords at
`0x140318132`. The address is `r14 + 2 * sign_extend(r8d + dword[rsp+0x37c])`.
`r14` is not written in this block. The halfword is loaded first
(`0x1403180b4`). `vpslld $16` rebuilds `bf`. `ymm5` is live in, and
`ymm15` becomes `ymm5 * ymm5`. The only stores of the broadcasts are
`0x140316661` (`float[rbp+0x70]` at `[rsp+0x400]`), `0x140316797`
(`0.8` at `[rsp+0x340]`), `0x1403167c1` (`0.2` at `[rsp+0x320]`), and
`0x14031666a` (`float[rbp+0x78]` at `[rsp+0x3a0]`). Nothing later
writes those four slots. `vfmadd132ps` at `0x1403180db` is
`x = bf * float[rbp+0x70] * 0.8 + 0.2 * ymm5 * ymm5`. `vmulps` at
`0x1403180e5` is `v = x * float[rbp+0x78]`. The shifts add live-in
`ymm14` to the bits of `v`, add `(bits(v) >> 16)` masked by live-in
`ymm2`, then shift right 16 and `vpackusdw`. This block has no
`v <= 0` test on `v`. `vpblendvb` at `0x14031811a` (immediate `0x80`)
keeps the new word where live-in `xmm8` is set and the loaded halfword
where it is clear. `vmovdqu` writes that blend. `vaddps` at
`0x140318120` adds the 0.01 at `[rsp+0x3e0]` onto `x` after the word
is already in `xmm8`. `Game::iterate` stays. [assembly]

`0x14031fa39` through `0x14031fd29` writes new halfwords with
`vpextrw`. None of those addresses is loaded first. `je` at
`0x14031fbab` leaves to `0x140322d0f` when the low 3 bits of `r11` are
0. `jbe` at `0x14031fbbf` leaves to `0x14031fd32` when the remaining
count is 1..4. The fall-through handles a remaining count of 5..7.

The first eight stores, `0x14031fb65` through `0x14031fba0`, are the
eight words of `xmm13`. The base is `[rsp+0x368] + 2*([rsp+0x360]*r9 + rsi)`,
with `r9` and `rsi` live at entry. `[rsp+0x348]` is the byte step
between the eight addresses. The source is eight floats at
`[rsp+0x430 + 4*r10]`, also live at entry. Each group of four is
doubled, then `vrsqrtps`. `vcmpneqps` against zero and `vandps` make
that reciprocal square root 0 when the doubled lane is 0. The truncated
value is `vcvttps2dq` of `[rsp+0x320] + [rsp+0x1f0] * (lane product)`.
The lane product uses `[rsp+0x2a0]` and `[rsp+0x2e0]`. `vcmpleps` at
`0x14031fb12` and `0x14031fb2b` is `lane <= 0`, ordered. `vpandn` at
`0x14031fb61` stores 0 in that case. An unordered lane does not take
that compare. `vcmpleps` at `0x14031fb0c` and `0x14031fb26` is
`[rsp+0x320] <= lane`, ordered, and `vpor` at `0x14031fb5c` forces
`0xFFFF` in that case. Otherwise the stored word is the truncated
value after `vpackusdw`.

The next four stores, `0x14031fd0d` through `0x14031fd22`, use the same
shape on the fall-through. The scale and the addend are loaded in this
window: both dwords at `0x140360d50` are 65535, and both dwords at
`0x140360ce0` are 0.5. The trunc input is
`65535 * (product) + 0.5`. The product still multiplies by the f32s at
`[rsp+0x2a0]` and adds `[rsp+0x2e0]`. The clear-to-0 compare is
`lane <= 0`, and the force-to-`0xFFFF` compare is `0.5 <= lane`.
`je` at `0x14031fd29` leaves to `0x14031ff0d`. These stores do not load
an old f32, multiply it by a discount, and write it back.
`Game::iterate` stays. [assembly]

`0x14031fd32` through `0x14031ff0d` stores a new halfword from the f32
already at `rsp+0x430`. The first source is
`[rsp+0x430 + 4*(r10+1)]`. `vcomiss` at `0x14031fd69` against a zeroed
register takes `jae` when that value is `<= 0` and the compare is
ordered, and `movw` at `0x14031fd9f` stores 0. The next `vcomiss`
against `0x140360ce0` (`0.5`) takes `jae` when the value is `>= 0.5`
and ordered, and the same `movw` stores `0xFFFF`. Otherwise `vaddss` at
`0x14031fd83` doubles it, `vsqrtss` at `0x14031fd87`, `vmulss` at
`0x14031fd8b` by `65535` (`0x140360d50`), `vaddss` at `0x14031fd93` by
`0.5`, and `vcvttss2si` at `0x14031fd9b` truncate toward 0. The address
is `[rsp+0x368] + 2*([rsp+0x338] + [rsp+0x360]*r10)`. It is not loaded
first. `jle` at `0x14031fdab` leaves to `0x14031ff0d` when
`[rsp+0x354] <= r10+1`. [assembly]

`0x140323365` through `0x1403233d3` is the walk frame after
`leaq 0x8(%rsp), %r10`. It spills `xmm6` at `[rbp-0x50]` and calls
`0x1402f3750` with `eax = 0x92a0`. `rcx`, `rdx`, `r8`, and `r9` are
copied to `rsi`, `r13`, `rbx`, and `rdi`. The type byte is
`[r8+0x26]`. `je` at `0x1403233bd` leaves to `0x14032388a` when that
byte is 3. `ja` at `0x1403233c3` leaves to `0x1403238b0` when it is
greater than 3. `jne` at `0x1403233cd` leaves to `0x140323848` when it
is not 2. Byte 2 falls through at `0x1403233d3`. No row is stored.
[assembly]

`0x1401728e0` is the 5-to-16-action body. `memcpy` at `0x1401739a6`
(`0x140308b38`) copies the qword at `[rsp+0x4e0]` from `rsp+0x9a0` to
`rsp+0xfa0`. That qword was stored at `0x140172bbf` as `r13d << 5`, and
the fmadd chain compares that same `r13d` with 5 through 16. A second
`memcpy` at `0x140175436` copies the same count from `rsp+0x7a0` to
`rsp+0xfa0`. After the first copy, `vxorps` at `0x1401739af` zeros
`ymm10`, and `vfmadd231ps` from `0x1401739e6` adds products of stack rows
into that zero. `addq` at `0x140173b6e` adds `[rbp+0x18]` to `rsi`.
`[rbp+0x18]` is the incoming `rdx`, saved at `0x1401729be`. When the
dword at `[rsp+0x518]` is 0, `vsubps` at `0x1401746b0` sets
`ymm8 = ymm8 - ymm10`, `vmovaps` at `0x1401746b5` copies `ymm10` into
`ymm6`, and `jmp` at `0x1401746b9` goes to `0x140173b99`. That
difference is not stored on this path. The separate entry at
`0x1401746c0` prefetches plane strides and writes an integer to
`[rsp+0x600]`: `esi + dword[rsp+0xd0]` at `0x14017488b`, then that
dword plus `r10d` at `0x1401748b9` and again at `0x1401748e7`. Those
are not an f32 load, multiply, and store.
Otherwise `vmovups` at `0x140173b88` and `vinsertf128` at `0x140173b8c`
load the eight floats already at `(%rsi)`, and `vblendvps` at
`0x140173b93` keeps `ymm10` where the mask from `rsp+0x2c0` is set and
keeps the loaded float where it is clear. That mask was stored at
`0x140172baa` from `vpcmpgtd` at `0x140172b36`. Both paths store `ymm6`
at the same address (`vmovups` at `0x140173b9e`, `vextractf128` at
`0x140173ba2`). The old floats are kept or replaced per lane. They are
not multiplied by a discount. The Rust port keeps both copies.
`Game::iterate` stays the hiros DCFR kernel. [assembly]

The scalar loop at `0x140178627`–`0x14017875f` is the same halfword
for one lane. `d` is the float loaded from `[rsp+0x6a0 + 4*rax]`.
`x = bf * float[rsp+0x510] + 0.2 * d * d`, where `bf` is the halfword
at `(%rdx)` shifted left 16 into a float (`0x14017868d`) and `0.2` is
`0x140361030`. `v = x * float[rbp+0x80]` (`0x1401786a0`). The word
stored at `0x1401786e8` is the same rounding as the vector groups,
`(bits(v) + ((bits(v) >> 16) & 1) + 0x7fff) >> 16`, taken from `v`
before `vaddss` of `[rsp+0x24c]` and before `vrsqrtss`. `cmovael` at
`0x1401786e4` replaces that word with 0 when `v <= 0` and the compare
is ordered. `r9d` is the 0 written at `0x140178613`, and this block
does not change it. An unordered compare keeps the rounded word.
`(%rdx)` is `[rbp+0x50] + 2*([rsp+0x50] + r15)`. After the store,
`rdx` advances by `r14`. The next instruction, `jg` at `0x140178765`,
returns to `0x140178677` while signed `edi > eax`.

The other store, `vmovss` at `0x140178755`, writes a new float to
`[rsp+0x6e0 + 4*rax]`. That slot is not loaded in this block. After
the halfword bits are taken, `x + float[rsp+0x24c]` goes through one
Newton step of `vrsqrtss` (`y * -0.5 * (x*y*y - 3)`, with `-0.5` and
`-3` at `0x140360d40` and `0x140360d30`). Call that result `y`. The
product is `q = (1 + y * d * float[rbp+0x60]) * 0.99 * float[rsp+0x620 + 4*rax] + 0.01 * float[rcx + 4*rax]`.
`0.99` is `0x140361040` and `0.01` is `0x1403610e8`. When `q` is `+0`
or unordered, and `d > 0` ordered, `q` becomes the f32 at
`0x140361050` (about `1e-6`). `q` is then multiplied by
`1 + (ln(2)/200) * ((float)bits(1 / (q * float[rsp+0x25c])) * 2^-23 - 127)`.
`2^-23` is `0x140361060`, `-127` is `0x140361070`, and the f32 at
`0x140361080` (bits `0x3b632166`) is about `ln(2)/200`. The reciprocal
and that product are not inputs of the halfword. Neither store loads
an old f32, multiplies it by a discount, and writes it back.
`Game::iterate` stays. [assembly]

The walk calls that body once, at `0x140326ba3`, on the arm where the type
byte equals the fifth dword. `rcx` is the walk's first argument, `rdx` is
the stack scratch, `r8` is `r13` (the prologue copy of the walk's second
argument), and `r9` is the node. `uint16 [node+0x2a]` is the seventh stack
dword. When both side pointers are null and `A == 2`, `0x14031b5a0` calls
`0x1403151b0` with that same `rcx`, `rdx`, and `r8`. The callee zeros
`ymm15` (`vpxor` at `0x140315338`, which clears the whole register) and
stores an 8-wide f32 to the first argument: two `vfmadd231ps` into that
zero, then `vmovups` at `0x14031565c` and `vextractf128` at `0x140315664`,
unless `edi != 0`, in which case a blend with the reloaded lane runs first.
The two weights in that product are not re-derived here. [assembly]

On a type 0 or 1 node the walk loads `uint16 [node+0x28]` into `r14`. If
that word is 1 it follows `*(node+0x10)` and returns to the type switch.
Otherwise `0x140324a70` runs. Word 2 (`A == 2`) goes to `0x1403257a3`.
That arm calls `0x140312600`, then, when byte `[node+0x25]` is not the
dword at `0x1404d9424`, calls the walk twice. The first child's `rcx` slab
is `rbp-0x6810` and its `rdx` slab is `rbp-0x5350`. The second child's are
`rbp-0x3e90` and `rbp-0x29d0`. When `W = uint16 [node+0x2a]` is not 0, lanes
`0 .. W-1` of the first buffer (`rsi`) are the sum of the two `rcx` slabs:
`vaddps` at `0x1403258e0` stored by `vmovups` at `0x1403258f2`, and the
scalar `vaddss` at `0x140325b3b` stored by `vmovss` at `0x140325b45`. When
the sixth dword (`r15d`, the stack argument at entry `+0x30`) is also 0,
the same lanes of the second buffer (`r13`) are the sum of the two `rdx`
slabs: `vaddps` at `0x140325c07` stored by `vmovups` at `0x140325c1a`, and
the scalar `vaddps` at `0x140325e49` stored by `vmovups` at `0x140325e56`.
`W == 0`, and a nonzero sixth dword, skip those stores. The street-equal
arm reaches that same add at `0x14032585f` only after `0x1402cf960`, two
`0x1402cef10` launches, and `0x1402cf9e0`. `0x140326c30` calls this walk
on child 0 with `rcx = rbp-0x6810`, `rdx = rbp-0x5350`, and fourth
`rbp-0x9190`. `0x140326be0` calls it on child 1 with `rcx = rbp-0x3e90`,
`rdx = rbp-0x29d0`, and fourth `rbp-0x7cd0`. Both pass the node, fifth
`r12d`, sixth 0, and the saved `xmm6`, then return. The add is a backup
of the two children into the walk buffers.
It is not a regret discount, and `Game::iterate` stays. [assembly]

The `A == 2` call at `0x1403257c5` is reached only by `je` at
`0x140324ad5`, and that `je` is `uint16 [node+0x28] == 2`. `rbx` is the
node. `rcx` is `*(node)`. `rdx` is `*(node) + 4 * floor((W + 1) / 2)`,
with `W = uint16 [node+0x2a]`. That is the first address after the `W`
halfwords, rounded up to 4 bytes. `r8` is `rdi`, and `rdi` is still the
walk's fourth argument: nothing from `0x140323848` through this call
writes it. `r9d` is `W`. The fifth argument is `rbp-0x9190` and the
sixth is `rbp-0x7cd0`. Those are the two product planes from
`0x140312600`. When byte `[node+0x25]` differs from the dword at
`0x1404d9424`, the next two walk calls pass `rbp-0x9190` and
`rbp-0x7cd0` as their fourth arguments (`0x1403257f1`, `0x140325821`).
The first child's node is `*([node+0x10])` and the second's is
`[node+0x10]+8` dereferenced. `v4_small_step` passes a 0x14b8 zero fill
as that fourth argument, so this product is zero at the root call.
The child sums above are the walk's first and second buffers, not these
two planes. [assembly]

When that word is not 2, `0x140324adb` runs. It is reached only when
the type byte is not the fifth dword. `je` at `0x140324a73` sends the
equal case to `0x1403268b3`. `A` here is not 1: `jne` at `0x14032386e`
is what enters `0x140324a70`, and the type byte is still the `r9d`
loaded at `0x1403233a3`. Four 32-byte-aligned stack buffers are probed
with `__chkstk` (`0x1402f3750`), each of `(A * 0x14b8 + 0x1f) & ~0xf`
bytes. That probe was not entered. `rcx` and `rdx` were set before the
probes and are not claimed at the next call. After the fourth probe,
`0x1403136f0` gets `r8d = W`, `r9d = A`, fifth the fourth buffer, sixth
0, and seventh `W`. `W` is `uint16 [node+0x2a]`. That callee reads its
sixth and seventh slots and does not store them, so the next call still
sees sixth 0 and seventh `W`. `0x140311ac0` gets `rcx` equal to the
fourth buffer, `rdx = rdi`, `r8d = W`, `r9d = A`, and fifth the first
buffer. This fallthrough does not write `rdi`, so `rdx` is still the
walk's fourth argument. `rsp` is restored from the value saved before
the fourth probe.

If byte `[node+0x25]` equals the dword at `0x1404d9424`, `0x14032604b`
calls `0x1402cf960` and, when `A != 0`, queues one `0x1402cef10` task
per child with `rcx = 0x140326c80`. That worker calls this walk with
the first argument equal to the second buffer plus `0x14b8 * index`,
the second equal to the third buffer plus that stride, the fourth equal
to the first buffer plus that stride, the fifth the outer fifth dword,
the sixth 0, and the seventh the saved `xmm6`, then returns. It stores
no strategy of its own. The tasks then join the fold at `0x140324ea1`. If the street differs and
`A != 0`, each child `*([node+0x10] + 8 * index)` is a direct walk.
The child's first argument is the second buffer plus `0x14b8 * index`,
its second is the third buffer plus `0x14b8 * index`, its fourth is
the first buffer plus `0x14b8 * index`, its fifth is the outer fifth
dword, its sixth is 0, and its seventh is the outer `xmm6`. `A == 0`
walks no child.

`W == 0` restores `rsp` and jumps to the epilogue with no float store.
`A == 0` copies lanes `0 .. W-1` from the second buffer into the walk's
first argument (`vmovss` at `0x140324ef2`). A zero sixth dword also
copies those lanes from the third buffer into the second argument
(`vmovss` at `0x140325103`). `A > 2` stores, for each of those lanes,
the sum of planes `0 .. A-1` of the second buffer into the first
argument (`0x14032530a`). A zero sixth dword stores the same sum of
the third buffer into the second argument (`0x14032641a`). The planes
are `0x14b8` bytes apart. A nonzero sixth dword skips the second
store. On the street-differ path the planes are the child walks'
first and second arguments. This is a backup of those planes, not a
regret discount, and `Game::iterate` stays. [assembly]

On that `0x1403136f0` call, `A > 1` walks `k` from 0 through `A - 2`.
A byte from the post-probe `rdx` becomes a dword that is the byte when
the byte is below `A` and 0 otherwise. For each lane,
`s = 0.5 * (C * float(u16))^2`, with `C` at `0x140360d20` and `0.5` at
`0x140360ce0`. The u16 is at the post-probe `rcx`, index `k * W + lane`.
Plane `k` of the fifth argument keeps its old float when that dword is
not greater than `k`, and becomes `s` when the dword is greater. Plane
`k + 1` does the opposite. Both planes are `0x14b8` bytes apart, and
the fifth argument on this call is the fourth aligned buffer. The same
`s` is added into one stack plane that this `k` step does not advance.
`A <= 1` does not enter this loop. On the walk call the sixth argument
is 0 and the seventh is `W`, and the stack floats those lanes read are
`memset` to 0 before `k` adds `s` (`0x1403088b8`, value 0). The sum is
therefore the sum of `s` over `k`, not a sum plus an old float.
`A == 0` returns at `0x140314e18` and does not store a float into the
fifth argument. `A == 1` skips `k` and joins the same next loop at
`0x14031452c`, so that stack float stays 0.

That next loop runs `m` from 0 through `A - 1` (`addl` at
`0x140314bc0`, compare with `A` at `0x140314bed`). Each trip rewrites
plane `m` of the fifth argument, `0x14b8` bytes after the previous
plane, starting at float index `sixth`. The lanes are `sixth` through
`seventh - 1`. Where the clamped byte equals `m`, the lane becomes
`max(0, 1 - stack)` when both values are ordered. `1.0` is
`0x140360d00`. Any other byte leaves the lane as the `k` loop stored
it. The vector trip uses `vmaxps` against `+0`. The scalar remainder
uses `vcmpnltss` and `vblendvps` (`0x140314fb0` and the same shape at
`0x140314b33`). For an ordered `stack` those are the same value: `0`
when `stack > 1`, and `1 - stack` otherwise. The byte and the stack
float do not advance with `m`. On this walk call that is planes `0`
through `A - 1` of the fourth aligned buffer, lanes `0` through
`W - 1`. `A == 1` has no `k` store, so a lane whose byte is 0 becomes
1 and any other lane stays the old float.

After `m` reaches `A`, if `W <= min(1325, seventh)`, each of those `A`
planes is zero from lane `W` through lane 1325. The fill is `memset`
(`0x1403088b8`) with value 0, destination the fifth argument plus
`4 * W`, count `4 * (1326 - W)`, and the next plane `0x14b8` bytes
later. `1326` is the immediate `0x52e`. A larger `W` skips the fill.
The post-probe `rcx` and `rdx` are not claimed back to the pointers set
before `__chkstk`. [assembly]

`0x140311ac0` then runs on that same walk. `A == 0` is the `je` at
`0x140311ac3` and returns at `0x1403125f1` with no store. Otherwise
each plane `p` from 0 through `A - 1` writes lanes `0 .. W-1` of the
fifth argument. The lane is plane `p` of `rcx` times the same lane of
`rdx`. `rdx` does not advance with `p`. The planes are `0x14b8` bytes
apart. `W` is `r8d` and `A` is `r9d`. On this walk `rcx` is the fourth
aligned buffer, `rdx` is the walk's fourth argument, and the fifth
argument is the walk's first buffer. `v4_small_step` zeroed `0x14b8`
bytes at that fourth argument, so a lane below 1326 is stored as 0.
This product is not a regret discount, and `Game::iterate` stays.
[assembly]

The other call of `0x140312600` is at `0x14018a524`, inside
`0x1401890e0`. That function switches on `dword [record+0x28]`. The
table at `0x140360cb0` sends 2 to `0x140189446` and sends 0 and 1 to
`0x140189410`. `record` is the first argument. `*(record)` is a node:
`A` is `uint16 [node+0x28]` and `W` is `uint16 [node+0x2a]`. This call
runs only when that `A` is 2 (`je` at `0x14018949f`). Any other `A`
calls `0x1403136f0` and then `0x140311ac0` and does not reach
`0x140312600`. `__chkstk` (`0x1402f3750`) sits between the address
math and `0x1403136f0` and was not entered, so `rcx`, `rdx`, and
`r8` at that call are not claimed here. After `0x1403136f0` returns,
`0x140311ac0` gets `rcx = aligned_stack + 4 * dword[record+0x34]`,
`rdx = base + 4 * (qword[record+0x8] + dword[record+0x34])`,
`r8d = dword[record+0x38] - dword[record+0x34]`, `r9d = A`, and fifth
argument `base + 4 * (qword[record+0x20] + dword[record+0x34])`. The
aligned stack pointer is `0x5f(%rsp)` after the probe, masked to 32
bytes. `A == 0` hits `retq` at `0x1403125f1` and does not store.
On the `A == 2` edge the halfword pointer is
`*(node) + 2 * dword[record+0x34]`. The byte pointer is
`*(node) + 4 * floor((W + 1) / 2) + dword[record+0x34]`. The source
is `base + 4 * (qword[record+0x8] + dword[record+0x34])`, where `base`
is the second argument of `0x1401890e0`. The count is the 32-bit
difference `dword[record+0x38] - dword[record+0x34]`. The fifth
argument is `base + 4 * (qword[record+0x20] + dword[record+0x34])`
and the sixth is that pointer plus `0x14b8`. The only caller found is
`0x14018b516`. There the record is `qword[rcx+0x28] + 0x58 * r8`, and
the fall-through into that call sets `r8` from a nonnegative `edx`.
`base` is that function's second argument. Nothing in this call loads
an old f32, multiplies it by a discount, and writes it back.
`Game::iterate` stays. [assembly]

`0x14017aad0` writes that record. One store block is `0x14017bd96`,
reached when byte `[node+0x26]` is above 1 and is not 2 or 3, `A` is
not 1, `W <= 64`, and the seventh argument is negative. The caller at
`0x14018bb52` passes that seventh argument as `-1`, the third argument
as 0, and the sixth as 0. It sets `qword[S+0x80]` to `0xf8a` (3978,
which is `3 * 1326`) before the call. `S` is `rcx`. On this path the
block runs once. The record is `[S+0x28] + 0x58 * dword[S+0x30]`.
`*(record)` is the node. `qword[record+0x8]` is 0.
`qword[record+0x20]` is that `0xf8a`. The same caller stores 0 at
`[S+0x30]` (`0x14018bae9`) and does not write it again before the
call, so this record is `[S+0x28]`. `dword[record+0x28]` is 2, from
the low dword at `0x140360d88`. `dword[record+0x2c]` is 0.
`dword[record+0x34]` is 0 and `dword[record+0x38]` is `W`. For an
`A == 2` node this is the record the product call consumes, so the
halfwords start at `*(node)`, the bytes start at
`*(node) + 4 * floor((W + 1) / 2)`, the source is `base`, the count
is `W`, and the two outputs are `base + 4 * 3978` and that pointer
plus `0x14b8`. The same function bumps `qword[S+0x80]` by
`A * 0xf8a` after copying the old value into the record. Other street
bytes take other blocks. Byte `[node+0x26]` at most 1 joins
this same block when `[node+8]` is null or the uint16 at
`[node+8]+0x52e` is 0 (`0x14017b168`). The other arm is
`0x14017be70`. That arm writes one record and leaves
`dword[record+0x28]` at 0, because the zeroing `vmovdqu` covers
`+0x20` and the block never stores that dword. `vmovdqu` of `xmm6`
at `0x14017bebb` puts the third argument at `qword[record+0x8]` and
the fourth at `qword[record+0x10]`. `qword[record+0x18]` is the
fifth argument and `dword[record+0x2c]` is the sixth. It then jumps
to `0x14017bd2c`, so `dword[record+0x38]` is `W` and the rest of the
tail matches the byte-3 record. For the `0x14018bb52` arguments this
is the same walk as switch value 1, with kind 0 instead of 1.
`A == 1` does not write a record. `0x14017bee0` loads
`*([node+0x10])` into the node register and jumps to `0x14017ab10`,
which reads that child's byte `+0x26` again. [assembly]

Byte `[node+0x26] == 2` takes `0x14017b21d` (`je` at `0x14017ab59`).
`r15d` there is `A`. `A == 0` jumps to `0x14017c10a`, which was not
read. Otherwise the block writes `A` records at
`[S+0x28] + 0x58 * dword[S+0x30]`, and each store adds 1 to that
dword. On the `0x14018bb52` call the first record is `[S+0x28]`.
The records are zeroed from `+0x10` through `+0x57`, then
`*(record)` is the node, `qword[record+0x8]` is the third argument
(0 at that caller), `dword[record+0x28]` is 5, `dword[record+0x34]`
stays 0, `qword[record+0x20]` stays 0, and `dword[record+0x38]` is
`W`. `dword[record+0x30]` is the child index `0 .. A-1`.
`qword[record+0x10]` is the `[S+0x80]` value from before this block's
bump, plus `0x52e * index`. That caller left `0xf8a` there, so the
pointer is `0xf8a + 1326 * index`. Before the stores, `[S+0x80]`
becomes the old value plus `A * 0x52e`. `0x14016f230` is called with `rcx` = `S`, `rdx` the child
`*([node+0x10] + 8 * index)`, and `r8d` = 0. The caller stored 0 at
`[S+8]` (`0x14018bada`), so the first append uses index 0. One 24-byte
slot is written at `[S+0] + 24 * dword[S+8]`, and that dword then
increases by 1. `qword[slot+0]` is the child and `dword[slot+0x10]`
is 0. `qword[slot+8]` packs the child's type byte in bits 0..7, the
width in bits 8..23, and the child count in bits 32..47. Bits 48..63
are 0 unless the type is at most 1 and `[child+8]` is non-null, in
which case they are the uint16 at `[child+8]+0x52e`. A full array
grows by `realloc` to `(2 * n + 0x40) * 24` bytes. A null result
calls `0x14016e540`, which prints `out of memory (river pass)` and
calls `exit` with status 1. The following `0x14016e560` gets `edx`
from the seventh argument. For the `0x14018bb52` call that dword is
`-1`, so `0x14016e560` returns at `0x14016e5b0` with no store. A full
record table calls `realloc`
(`0x140308bd0`) and a null result goes to `0x14017c16b`, not read.
[assembly]

Switch value 5 of `0x1401890e0` is `0x140189ac2`. `rdi` is still the
node and `rsi` is still `base`. The child is
`*([node+0x10] + 8 * sign_extend(dword[record+0x30]))`.
`0x14000d7d0` gets `rcx = rbp-0x29d0`,
`rdx = base + 4 * qword[record+0x8]`, and street descriptors built
from `[node+0x20]` / `[node+0x24]` and `[child+0x20]` / `[child+0x24]`.
The walk at `0x140189b57` gets
`rcx = base + 4 * qword[record+0x10]`, `rdx = rbp-0x1510`, `r8` the
child, and `r9` that return. The fifth dword is the third argument
of `0x1401890e0`. The sixth is 0. The seventh is the incoming
`xmm3`. The caller at `0x14018b516` copies that `xmm3` from `xmm7`,
and `0x14018b360` set `xmm7` from its own incoming `xmm3`. Its third
argument is copied into the walk's fifth dword. For a byte-2 record
from `0x14018bb52`, the product source is `base` and the walk's first
buffer is `base + 4 * (3978 + 1326 * index)`. [assembly]

Byte `[node+0x26] == 3` takes `0x14017bcc8`. It writes one record.
`xmm6` is still the prologue pair `vpinsrq` of the third and fourth
arguments, and `xmm6` is callee-saved across the call at
`0x14017ab30`. `vmovdqu` at `0x14017bd1e` stores the third argument
at `qword[record+0x8]` and the fourth at `qword[record+0x10]`.
`vmovq` at `0x14017bd23` stores the low dword of `0x140360e20`,
integer 1, at `dword[record+0x28]`, and the sixth argument at
`dword[record+0x2c]`. `qword[record+0x18]` is the fifth argument.
`dword[record+0x38]` is `W`. `qword[record+0x20]` and
`dword[record+0x34]` stay 0. `*(record)` is the node. The caller at
`0x14018bb52` passes third argument 0, fourth `0x52e`, fifth `0xa5c`,
and sixth 0, and `[S+0x30]` is 0, so the record is `[S+0x28]`,
`qword[record+0x8]` is 0, `qword[record+0x10]` is 1326,
`qword[record+0x18]` is 2652, and `dword[record+0x2c]` is 0.
`[S+0x30]` then becomes 1. When it already equals `[S+0x34]`,
`realloc` is called with the old array and
`(2 * dword[S+0x30] + 0x40) * 0x58` bytes, the new pointer is stored
at `[S+0x28]`, and the store runs again. A null result goes to
`0x14017c16b`, not read. The sixth argument is 0 on this caller, so
the following call is `0x1401727c0`. That function always calls
`0x14016e560` with `rcx` the same object, `edx` equal to
`dword[buf+0]`, and `r8d` the record index. `buf` is its second
argument. For the `0x14018bb52` call, `buf` is the pointer stored
at `[rsp+0x38]` and that first dword is `-1`, and `dword[buf+0x44]`
is 0, so the element loop is skipped. The `ret` then stores the
record index at `[buf+0]` and dword 0 at `[buf+0x44]`. When the
count is greater than 0, a negative element is skipped and any
other element is appended: the element dword goes to
`[S+0x48][n]`, the record index goes to `[S+0x50][n]`, `n` at
`[S+0x58]` increases by 1, and `dword[record+0x3c]` increases by 1.
A full pair of arrays grows through `realloc` to `2 * n + 0x80`
dwords. A null result calls `0x14016e540`, which prints
`out of memory (river pass)` and calls `exit` with status 1.
`0x14016e560` returns immediately when `edx` is negative. A
nonnegative `edx` is appended the same way: `[S+0x48][n] = edx`,
`[S+0x50][n]` is the record index, `[S+0x58]` increases by 1, and
`dword[record+0x3c]` increases by 1. A full pair of arrays grows to
`2 * n + 0x80` dwords. For this caller `dword[buf+0]` is `-1`, so
that call stores nothing. The direct call in the byte-3 tail passes
the seventh argument, also `-1` here, and also stores nothing. A
nonzero sixth argument calls `0x140179fe0` instead of `0x1401727c0`.
This caller passes 0. When `dword[buf+0x44]` is not 16,
`0x140179fe0` appends the record index at `buf+4` and adds 1 to that
count. When the count is 16 it adds one record of kind 7, copies the
node from the record selected by its third argument, stores the width
at `dword[record+0x38]`, and leaves the other new fields 0. Each
nonnegative buffered dword is then appended against that new record.
The buffer count becomes 2, the first slot becomes the new index, and
the second slot becomes the third argument. Kind 7 is above 6, so the
switch in `0x1401890e0` takes the `ja` at `0x14018911b` and stores
nothing. [assembly]

Switch values 0 and 1 both enter `0x140189410` and call the walk
once. `rcx = base + 4 * qword[record+0x10]`,
`rdx = base + 4 * qword[record+0x18]`, `r8` is the node,
`r9 = base + 4 * qword[record+0x8]`, the fifth dword is the third
argument of `0x1401890e0`, the sixth is `dword[record+0x2c]`, and
the seventh is the same incoming `xmm3`. For the byte-3 record above
that is one walk of the node, first buffer
`base + 4 * 1326`, second buffer `base + 4 * 2652`, fourth argument
`base`, and sixth dword 0. Nothing in this call loads an old f32,
multiplies it by a discount, and writes it back. `Game::iterate`
stays. [assembly]

The jump table at `0x140360cb0` sends kinds 0 and 1 to `0x140189410`,
kind 2 to `0x140189446`, kind 3 to `0x14018951b`, kind 4 to
`0x140189996`, kind 5 to `0x140189ac2`, and kind 6 to `0x14018913e`.
A kind above 6 returns with no store. Kind 6 zeroes `0x14b8` bytes at
`base + 4 * qword[record+0x10]`. When `A` is not 0 it calls
`0x14000c8a0` once per child, with `rcx` that plane,
`rdx = base + 4 * (qword[record+0x20] + 1326 * index)`, `r8` the
node, and `r9` the child. It then calls `0x14000f250` with
`rcx = base + 4 * qword[record+0x8]`,
`rdx = base + 4 * qword[record+0x18]`, and `r8 = node+0x20`. That function keeps `rcx` in `rsi` and `rdx`
in `r13`, and reads `byte[r8+5]`. Street 4 goes to `0x1400100aa`. A
street above 4 goes to `0x14000f810`, and a byte other than 5 there
returns through the epilogue. Street 5 zeroes four 56-float blocks,
orders `byte[r8+3]` and `byte[r8+4]` so `ecx` is the smaller and
`edx` the larger, and calls `river_slot`. Street 0 goes to
`0x1400105a6`. Street 3 falls through. Street 1 or 2 reaches
`0x140010048` with no store on that edge. The one `retq` is
`0x1400100a9`. Street byte 0 writes every lane of the second argument.
`qword[0x14036ffc0]` and `qword[0x14036ffd0]` are the two int32 index
arrays. The `0x1a` qwords at `rsp+0x30` were zeroed on entry. For each
lane `i` in `0 .. 1325` the running total adds `first[i]`, then
`stack[a]` and `stack[b]` add `first[i]` in that order. `a` and `b` are
those int32s. Equal indexes add `first[i]` twice. The total is the sum
of all 1326 first lanes. The store is
`second[i] = total + first[i] - (stack[a] + stack[b])`. The loop steps
six lanes and stops at byte offset `0x14b8`. [assembly]

Street bytes 3 and 4 keep that shape for each 8-byte record whose
uint16 at `+2` is 1, across records `0 .. 1325`. Street 3's table is
`qword[qword[0x140389708] + 0x2b10]`. Street 4's table is
`qword[qword[0x140389708] + 0x2970 + 8 * byte[r8+3]]`. `0x2b10` is
`0x2970 + 8 * 52`, so street 3 reads element 52 of that pointer array.
`0x14001fcb0` adds `first[int16 at record+0]` into `stack[byte+4]` and
then into `stack[byte+5]`. It does not write the first argument. Equal
bytes add that float twice. The total adds `first[i]` only when the
word at `+2` is 1. The second argument is then `memset` to 0 for
`0x14b8` bytes (`0x1403088b8`, value 0). For each selected record `i`,
`second[i]` is stored as `total + first[i]`, and `0x14001fc70` then
writes `second[int16 at record+0] = second[that] - (stack[byte+4] +
stack[byte+5]) * float(1)`. `float(1)` is `vcvtsi2ss` of the integer 1.
A lane that was not selected stays 0. The int16 at record `i` is `i`
on the per-card tables and on the flop table, so that subtract cannot
land on another lane.
[assembly]

Street byte 5 calls `river_slot` as already written. `start` is the
int32 at `qword[0x140389708] + 0x2b18 + 4 * slot`, and the records begin
at `qword[qword[0x140389708] + 8 * slot]`. A `start` above 1325 stores
nothing. A negative `start` is not rejected. For `start` in
`0 .. 1325`, each lane `k` in `0 .. 1326 - start - 1` uses record
`start + k`. The four 56-float blocks at `rsp+0x100`, `rsp+0x1e0`,
`rsp+0x2c0`, and `rsp+0x3a0` start at 0. The lane adds `first[k]` to
the total, and adds `first[k]` through the bytes at record `+4` and
`+5`. Equal bytes add it twice. Those four blocks are then summed slot
by slot into the block at `rsp+0x100`, all 56 floats. The store is
`second[k] = total + first[k] - (block[byte+4] + block[byte+5])`. Lanes
at and above `1326 - start` are left as they were. This street does not
`memset` the second argument. The 8-wide trip and the scalar tail are
that same store. None of these streets is a regret discount. The scale
after it is
`1.0 / (48.0 - float(street))`. `1.0` is `0x140360d00`, `48.0` is
`0x140361110`, and the street is `byte[node+0x25]`. The multiply is
stored back over that same plane, the `+0x14a0` four-float tail and
the `+0x14b0` two-float tail included, which is 1326 lanes. It then
calls `clear_type2_bits01_or_type4_dword` with the node.
`0x14017aad0` does not store kind 6. This scale is not a regret
discount. [assembly]

Kind 3 is `0x14018951b`. `A` is `uint16 [node+0x28]`. When `A` is 2 the
arm is `0x14018a54c`. `dword[record+0x38] <= dword[record+0x34]` leaves
with no store, and any other `A` leaves the same way on that empty
range. Otherwise, for each index in
`[dword[record+0x34], dword[record+0x38])`, `A == 2` stores the sum of
two floats into `base + 4 * qword[record+0x10]`. The two floats are
`0x14b8` bytes apart, and the first sits at
`base + 4 * qword[record+0x20] + 2 * 0x14b8`. The vector body, the
four-wide remainder, and the scalar body are that add. `2 * 0x14b8` is
`4 * 0xa5c`, and `0xa5c` is `2 * 1326`, so those are planes 2 and 3
past `qword[record+0x20]`. A zero `dword[record+0x2c]` then stores the
same kind of sum into `base + 4 * qword[record+0x18]`, reading the
planes `4 * 0x14b8` and `5 * 0x14b8` past that same base. A nonzero
dword skips that second sum. When `A` is 0 or 1, the same indexes are
copied from `base + 4 * qword[record+0x20] + A * 0x14b8` to
`base + 4 * qword[record+0x10]`. When `A` is greater than 2, `0x140189b61` is that same sum for `A`
planes: indexes `A` through `2 * A - 1` inclusive, which is `A` floats
`0x14b8` bytes apart, stored one float per index at
`base + 4 * qword[record+0x10]`. `A == 1` is the one-plane case of that
sum, so the copy above matches it. `A == 0` copies plane 0. After that copy or
sum, a zero `dword[record+0x2c]` writes the second output at
`base + 4 * qword[record+0x18]`. For `A >= 1` that float is the sum of
planes `2 * A` through `3 * A - 1` past `qword[record+0x20]`. `A == 1`
is the one plane at `2 * 0x14b8`, and the `A == 2` pair above is planes
4 and 5. `0x14018a003` is that sum for `A > 2`. `A == 0` copies plane
0 into that second output as well. A nonzero `dword[record+0x2c]`
skips it. This is a plane copy or a sum of planes. It is not a regret
discount. [assembly]

Kind 4 is `0x140189996`. `W` is `uint16 [node+0x2a]`. The fifth
argument of `0x1401890e0` is `r13d`. When `dword[record+0x34]` is
nonzero and that fifth argument is 0, kind 4 returns with no store.
When the dword is nonzero and the fifth argument is nonzero,
`0x14031b5a0` is called with `rcx = base + 4 * qword[record+0x10]`,
`rdx = base + 4 * qword[record+0x20]`,
`r8 = base + 4 * qword[record+0x18]`, `r9` the node, the fifth the
incoming `xmm3`, the sixth `dword[record+0x34]`, and the seventh
`dword[record+0x38]`. When `dword[record+0x34]` is 0, the fifth
argument is nonzero, and `dword[record+0x38] < W`, the same call uses
sixth 0 and seventh `dword[record+0x38]`. When `dword[record+0x34]`
is 0 and the fifth argument is 0, or when `dword[record+0x38] >= W`,
the sixth is 0 and the seventh is `W`. On those two edges, a nonzero
dword at `0x1404d9420` and a street byte of 3 or 4 first calls
`0x140120bf0` and `0x140122ea0`. A null return goes to `0x14018b355`,
which reloads `W` and joins `0x140189a9a`. The remap is skipped, and
`0x14031b5a0` still runs with sixth 0 and seventh `W`. A non-null return is passed to `0x140123630`
once per child, with `rcx = base + 4 * qword[record+0x20] + 0x14b8 * index`,
and then once with `rcx = base + 4 * qword[record+0x18]`.
`0x140123630` rewrites that plane in place. `rcx` is the plane and
`rdx` is the pointer `0x140122ea0` returned. For `i` in `0 .. 1325`,
`m` is the uint16 at `[rdx + 2 * i]`. The stack slot `scratch[m]` is
set to `plane[i]` when `m == i`, and otherwise `plane[i]` is added to
`scratch[m]`. This function does not zero `scratch` before that add.
It then stores `plane[i] = scratch[uint16[rdx + 2 * i]] * float[rdx + 0xa5c + 4 * i]`.
`0xa5c` is `1326 * 2`, so the floats sit just after the 1326 uint16s.
The two loops are that formula. The second loop uses a scalar copy
when the plane and the table are within `0x18` bytes, and the same
products otherwise. This is not a regret discount. [assembly]

The walk calls `0x14018b8e0` at `0x1403240bb` and at `0x14032471b`.
Both store `xmm6` as the sixth argument. When the dword at
`[0x1402f3820 returned + 0x2c]` is at most 1, `0x14018bfe0` calls
`0x140323360` with the saved `rcx`, `rdx`, node, and fourth argument,
fifth `[rbp+0x30]`, sixth 0, and seventh the float at `[rbp+0x38]`,
then returns. That float is the sixth argument. The street-not-4 arm
at `0x1403240da` passes `0x140326ce0` to `0x1402ca500`. That worker
zeros a lane of the plane at `task+0x18` when `0x140026560` returns
nonzero, then calls `0x140323360` on child 0 and returns through
`0x1402c6990`. `0x1402ca500` is not entered. `0x14018b8e0` does not write
`[rbp+0x38]`, and `0x14018c34e` loads that slot into `xmm3` for
`0x14018b360`, which is the `xmm3` the inner walk receives as its
seventh argument. The outer walk loaded `xmm6` from its own seventh
argument at `0x1403233b3`. The type-4 arm (`ja` at `0x1403233c3`, then `cmpb $4` at
`0x1403238b0`) does not write `xmm6` or `r12` before `0x1403240bb`.
`0x14032471b` is not the street-equal arm. `0x140323ec7` is the type-4
arm (`cmpb $4` at `0x1403238b0`; width 0 jumps straight there at
`0x1403238da`). It stores the street byte at `0x1404d9424` and bit 5 of
`byte[node+0x18]` at `0x1404d9420`. A postflop decision does not. If that street is already 5, `xmm2` is the f32 `1e-6`
at `0x140361050`. Otherwise `xmm2` is the f32 `0.01` at `0x1403610e8`.
Either value is stored at `0x140353bc0` with `ecx = 0`, and
`0x140018530` is called. That function does not read `0x140353bc0`.
A non-null `rcx` copies `0xcc` bytes from `rcx` to `0x14037f1a0` and
returns. The walk passes 0, so that copy does not run. If the dword
at the pointer `0x140370090` is 1, the call returns with no store.
Otherwise `n` is `(dword[0x14033d680] + 0x71) mod 1326`, stored back
into that dword, and the record is `qword[0x140389708][n]`. For
`k` in `245 .. 1325`, the scalar pass stores
`int16[record + 8 * k] = (int16[record + 8 * k] + table[k mod 51]) mod 1326`.
`table` is the 51 dwords built on the stack from `0x140356f40` and
`0x140356f60`. Both remainders use the toward-zero division by 1326.
A second pass then rewrites `k` in `245 .. 1325` from those int16s.
The added dword is `dword[0x14037f1a0 + 4 * (k % 51)]`. Element 1325's
slot is `0x14037f268`, which is index 50. The vector trip and that
scalar store both use the same toward-zero remainder by 1326. A
nonzero `rcx` copies `0xcc` bytes, 51 dwords, onto that table before
returning. The `ecx = 0` path does not fill it, and the walk passes 0,
so this call reads whatever is already there.
Elements `0 .. 244` are not stored. This is not a halfword regret. The street byte
is then read again. `je` at `0x140323f0a` reaches `0x140324679` only
when the new byte is 5, and that block does not write `r12` or `xmm6`
before `0x14032471b`. The fifth dword there is the `r12d` loaded at
`0x1403233a8`, and the sixth is that `xmm6`. The `r12` writes at
`0x140324347`, `0x140324372`, and `0x14032438a` are the street-equal
cleanup. It jumps to `0x140323611` and does not reach `0x14032471b`.
Calls preserve `xmm6`. On both calls the inner seventh argument is the
outer seventh argument, and both fifth dwords are the outer fifth
dword. [assembly]

The fifth argument of the `0x14018b360` call at `0x14018c34e` is the
dword `edi` stored at `0x20(%rsp)` before `xorl %edi` at `0x14018c343`.
It is 0 unless every one of these holds. `qword[S+0x20]` is non-null.
`A`, the uint16 at `[node+0x28]`, is in `2 .. 16`. The flags at
`[node+0x18]` have none of the bits `0x4000081` set. When the dword
at `0x1404d9420` is nonzero and the street byte is 3 or 4,
`0x140122ea0` returns null after `0x140120bf0`. The payload float at
index `((1 + A*W) >> 1) + 2*((W + 3) >> 2) + ((W*(A - 1) + 1) & ~1)`
is not ordered `<= 0`. `W` is the uint16 at `[node+0x2a]` and the
payload is `*(node)`. `t` is the float at `[rbp+0x38]`. `abs(t - 31)`,
`abs(t - 80)`, and `abs(t - 130)` are all ordered and at least `0.5`.
`31.0` is `0x1403610b0`, `80.0` is `0x1403610d0`, `130.0` is
`0x1403610d4`, `0.5` is `0x140360ce0`, and the absolute-value mask is
the low dword `0x7fffffff` at `0x1403610c0`. Any failed test stores 0.
The same dword is written at `[r12+0x28]` when `r12` is non-null. A
null `r12` skips the call. Before the call, one plane of `0x14b8`
bytes is copied from the fourth argument into the buffer at
`[rsi+0x120]`. If `[rsi+0x128]` is below `qword[S+0x80]`, the old
buffer is freed and a new one of `4 * qword[S+0x80]` bytes is
allocated. A null allocation goes to `0x14018c887`, prints
`out of memory (river pass)`, and calls `exit` with status 1. It does
not copy. A null `realloc` on the later grow calls `exit_oom_river_pass`
and does not return. After `0x14018b360`, `dword[r12+0x78]` is polled
with `pause` until it is at least `dword[r12+0x30] - 1`. `rsi` here is
the pointer `0x1402f3820` returned for `0x140353b80`, and the buffer is
`[rsi+0x120]`. Each miss adds 1 to a count that started at 0. Once that
count passes `0x100`, the poll calls `SwitchToThread` through the thunk
`0x14015e640` and resumes. The count is not cleared, and that call is
not an exit. The wait ends at `0x14018c530`. There `dword[r12+0x30]`
becomes `dword[r12+8]`. `memcpy` then copies `0x14b8` bytes from
`buffer + 0x14b8` into the first argument and `0x14b8` bytes from
`buffer + 0x2970` into the second argument. `dword[S+0x88]` increases
by 1, where `S` is `rsi + fifth * 0x90` and the fifth argument is the
slot index. When the new count is at most 4, or divisible by 8,
`0x14016e100` is called with `rcx` equal to `S`. `0x1402d54b0` then
runs. When `dword[rsi+0x15c]` is 0 and the old `dword[rsi+0x148]` is
at least 2, that dword increases by 1 and
`double[rsi+0x150] = old - xmm9 + xmm0`. `xmm0` is this call's return.
`xmm9` is the return saved at `0x14018ba55` from the earlier
`0x1402d54b0`. A new `dword[rsi+0x148]` of 7 or less leaves the doubles
there. Above 7, `xmm7` is `(1/6) * double[rsi+0x150]` and `xmm3` is
`0.95 * double[rsi+0x160]`. `1/6` is `0x140361138` and `0.95` is
`0x140361140`. When `xmm3` is ordered above `xmm7`,
`double[rsi+0x160]` becomes that `(1/6)` product and
`dword[rsi+0x158]` becomes `dword[rsi+0x144]`. When
`dword[rsi+0x144]` is greater than 3, that ordered-above edge, and the
edge where `dword[rsi+0x158]` already equals `dword[rsi+0x144]`, both
set `double[rsi+0x150]` to 0, shift `dword[rsi+0x144]` right by 1, and
set `dword[rsi+0x148]` to 0. Otherwise `dword[rsi+0x15c]` becomes 1.
A nonzero `dword[rsi+0x15c]` at the start skips the double update.
Those doubles are not a regret row. A null
`r12` skips `0x14018b360`, calls `0x1402ca500` (not entered), and joins
the same two copies. The two copied planes are not a discount of an old
f32, and `Game::iterate` stays. [assembly]

`refresh_record_maxes` (`0x14016e100`) is that call. `N` is
`dword[S+0x30]`. `N <= 0` returns with no store. Otherwise each record
in `[S+0x28]`, from the last down to the first, stores
`double[record+0x50] = double[record+0x48] + vmaxsd`, where the
`vmaxsd` starts at `+0` and reads `double[+0x50]` of the records
selected by the int slice `[S+0x38][dword[record+0x40] .. + dword[record+0x44]]`.
A nonpositive `dword[record+0x44]` uses `+0` and still stores. When
`N > 1` the int array at `[S+0x60]` is insertion-sorted so those
`double[+0x50]` values are descending. `N == 1` skips the sort. There
is no f32 regret store. [assembly]

Before that wait, `dword` at `[r12+0x2c] <= 1`, or the double returned
by `0x140179320` ordered below `100000.0` (`0x140361120`), calls the
walk and returns. The walk gets the first, second, and fourth arguments
unchanged, `r8` the node, fifth the same fifth dword, sixth 0, and
seventh the float at `[rbp+0x38]`. `sum_tree_aw` (`0x140179320`) is called with
`rcx = qword[node+0x10]`, `edx` the type byte, `r8d` the child count,
and `r9d` the width. It returns that double in `xmm0`. A type byte of 3
returns `2 * (double)W` and does not read the child pointers. A child
count of 0 returns 0. Otherwise the return is `(double)A * (double)W`
plus the same value for each of the `A` nodes at `[rcx, rcx+8*A)`. A
descendant whose type byte is 3 adds `2 * (double)` of its own width and
stops. A descendant whose child count is 0 adds 0. Deeper nodes are the
same function: `rcx` is `qword[child+0x10]`, `edx` is `byte[child+0x26]`,
`r8d` is `uint16 [child+0x28]`, `r9d` is `uint16 [child+0x2a]`, and the
returned double is added. There is no f32 store. [assembly]

When that early walk is not taken, and the node is not the pointer
already stored at `[rsi+0x130]`, `0x14018b9e5` initialises the doubles
the later fold reads. `rsi` is the pointer `0x1402f3820` returned for
`0x140353b80`. The dword in `r15d` is `[r12+0x2c]`, and `r12` is the
pointer returned for `0x140353ba0`. A null `r12` uses the integer
`0x1402c6d00` returns after `0x1402ca7a0` returns 0. Those two getters
were not entered. The block stores the node at `[rsi+0x130]`, the tree
double at `[rsi+0x138]`, that dword at both `[rsi+0x140]` and
`[rsi+0x144]`, and the same dword at `[rsi+0x158]`. It stores the
double `1e30` (`0x140361128`, bits `0x46293e5939a08cea`) at
`[rsi+0x160]`, `+0` at `[rsi+0x150]`, and 0 at `[rsi+0x15c]` and
`[rsi+0x148]`. If the node matches `[rsi+0x130]`, the same block runs
when the new tree double and `[rsi+0x138]` compare ordered and unequal,
or when that dword differs from `[rsi+0x140]`. An equal node, an equal
or unordered tree double, and an equal dword leave the slots alone.
These doubles are not a regret row. [assembly]

`A == 0` reaches the stores at `0x140324ef2` and copies lanes
`0 .. W-1` from the buffer at `[rbp-0x9228]` into the walk's first
argument. `A > 2` takes `0x14032530a`. Plane 0 of that sum is the
`xmm6` loaded from `rdx - 0x14b8` at `0x140324ecd`, and `rdx` there is
the same buffer plus `0x14b8`. The gather at `0x1403253ea` reads
`(%rdx)` and the floats `0x14b8`, `0x2970`, `0x3e28`, `0x52e0`,
`0x6798`, `0x7c50`, and `0x9108` bytes later. Those are planes 1..8.
`ymm1` starts at 0, the groups cover `((A - 1) >> 3)` blocks of eight
planes, and `vaddss` at `0x140325674` adds plane 0. The scalar tail at
`0x140325697` adds each later plane whose index is still below `A`.
The next lane reloads `xmm6` from `-0x14b8(%rdx)` at `0x140325767`
after `rdx` advances by 4. The stores are `vmovss` at `0x14032574c`
and `0x140325774`, both to `(%rsi,%rax,4)`, for `W` lanes. `W` is
`uint16 [node+0x2a]`. When the sixth dword is 0, `0x14032641a` writes
the same sum of the buffer at `[rbp-0x9230]` through `r13`. A nonzero
sixth skips that store. `A <= 8` uses the scalar adds at `0x14032578a`
instead of the groups, and the stored lane is still planes `0 .. A-1`.
That is a float backup into the walk buffers. It is not a regret
discount, and `Game::iterate` stays the hiros DCFR kernel. [assembly]

On the `A == 2` call into `0x1403151b0`, that stored vector is a mix of the
two planes. `P1` is `rdx` and `P2` is the pointer saved from `r8` at
`0x20(%rbp)`. For the `F == 0` body (`dword` at `0x68(%rbp)` is 0), `s` is
`0.5 * (float(u) * C)^2` with `C` the f32 at `0x140360d20` and `0.5` at
`0x140360ce0`. The byte compare keeps the byte only when it is `< 2`, then
`vpcmpeqd` against 0. `vblendvps` at `0x14031558c` takes `s` when that kept
byte is not 0 (the byte is 1) and `1 - s` otherwise. `w` is `max(0, that)`.
`ymm15` is 0. The two `vfmadd231ps` at `0x14031561b` and `0x140315635` store

`acc = w * P1 + max(0, 1 - w) * P2`

through `vmovups` at `0x14031565c`. The u16 that feeds `s`, and the later
halfword stores in this callee, are not re-read in this pass. This mix is
the float written into the walk's first buffer for two actions. It is not
the hiros DCFR regret update, and `Game::iterate` stays. [assembly]

One later halfword in the same callee is the `movw` at `0x140315b81`.
`r10 = r9 + 2*(dword[rbp+0x50] + eax)` and the old halfword at `(%r10)`
is shifted left 16 into `bf`. With `xmm13`, `xmm15`, `xmm2`, and `xmm3`
live at `0x140315b13`,

`v = (bf * xmm13 + xmm15 * xmm2 * xmm2) * xmm3`

and the stored word is `(bits(v) + ((bits(v) >> 16) & 1) + 0x7fff) >> 16`,
or 0 when ordered `v <= 0` (`cmovael` at `0x140315b79`). `vmovd` of `v`
is at `0x140315b54`, before `vrsqrtss`. Those four xmm values are not
set between `0x140315b13` and the store. The path that reaches the store
has already set them. `0x140315a54` loads `[rbp+0x78]` into `xmm3`.
`0x140315a88` loads `[rbp+0x70]` into `xmm15`, `0x140315ac7` multiplies
it by `0.8` (`0x140360da0`) into `xmm13`, and `0x140315ae3` reloads
`xmm15` with `0.2` (`0x140361030`). `jmp` at `0x140315af3` enters the
hand loop at `0x140315cb8`. `r14` there is `[rbp+0x28]`, the incoming
`r9` saved at `0x14031523c`. `r9` itself was replaced at `0x1403152c8`
with `[rbp+0x48]`, the pointer the caller stored at `[rsp+0x38]`. For
each hand, `s` is `0.5 * (C * float(u16 at (%r14,%rax,2)))^2`, with `C`
at `0x140360d20` and `0.5` at `0x140360ce0`. Byte `(%r11,%rax) == 1`
stores `s` at `[rsp+0x380]` and `1 - s` at `[rsp+0x384]`. Any other byte
swaps those two stores (`0x140315d11`, `0x140315d1d`). `acc` is
`[rsp+0x380] * P1 + [rsp+0x384] * P2` (`0x140315d5a`, `0x140315d62`).
`P1` is `(%rdx,%rax,4)` and `P2` is `0x14b8(%rdx,%rax,4)`. `jae` at
`0x140315d72` skips the halfword when the float at the saved `r8` plus
`4*rax` is `<= 0` or unordered. Otherwise `d1 = P1 - acc` and
`d2 = P2 - acc`. On this call `[rbp+0x70]` is `g` and `[rbp+0x78]` is
`1/g`. The `movw` at `0x140315de2` stores the rounded word of
`0.8 * bf + (0.2 / g) * d1 * d1` at `(%r9,%rax,2)`, where `bf` is the
old u16 at that address. `je` at `0x140315e18` and `jmp` at
`0x140315e54` both reach `0x140315b13`, and neither path writes
`xmm13`, `xmm15`, `xmm3`, or `xmm2`. `xmm2` is still `d2`, so the
`movw` at `0x140315b81` is the same formula with `d2`, at
`r9 + 2*([rbp+0x50] + eax)`. The two `movw`s at `0x140315c64` and
`0x140315ca1` are a different pack. No store in this block loads an old
f32, multiplies it by a discount, and writes it back. `Game::iterate`
stays. [assembly]

The vector trip in the same callee does use that simplified halfword.
The acting player reaches the `A == 2` call at `0x14032235f` through
`je` at `0x14031b823` after the join at `0x14031b816`. That `je` is
`A == 2`. It is not only the `t == 30` fall-through. Ordered `t > 30`
or an unordered `t` takes `jb` at `0x14031b7b9` (`30 ? t`, `30.0` at
`0x1403610a0`). Ordered `t < 30` takes `jne` at `0x14031b7c8`. Ordered
`t == 30` falls through. [assembly]

Ordered `t < 30` and ordered `g > 0` is `0x14031d739`. It stores mix
`0` at `[rsp+0x2b0]`, scale `0.24` (`0x140361090`, bits `0x3e75c28f`)
at `[rsp+0x350]`, and `1/g` at `[rsp+0x310]`, then `jmp 0x14031b800`.
Ordered `t == 30` and ordered `g > 0` stores mix `1.0` and the same
`0.24`. Ordered `30 < t < 30.5` (`30.5` at `0x1403610a4`) and ordered
`g > 0` is `0x14031d770`: mix `1.0` and scale `0.12` (`0x140361094`,
bits `0x3df5c28f`). Ordered `t >= 30.5` stores mix
`min(max(6/t, 0.001), 1)` (`6` at `0x1403610a8`, `0.001` at
`0x1403610ac`, bits `0x3a83126f`) and scale `0.12`. A `g <= 0` compare
on those arms jumps to `0x14032138b` with the same mix and scale
already stored. The writer at `0x140321f38` then joins `0x14031b816`.
`|t - 31| < 0.5`, and the same shape near `80` and `130`, is a different
arm and is not this call. [assembly]

`setae` at `0x14031b7ad` (`1.0 ? t`) stores 1 at `[rsp+0x2a0]` only for
ordered `t <= 1`. That byte is reloaded as `r13d` at `0x14031b816` and
becomes `[rbp+0x68]` of `0x1403151b0`. Nonzero takes `jne` at
`0x140315425` to `0x140315f07`. Ordered `t > 1` leaves the byte 0, so
`0x140315f07` does not run. On the `t > 1` fall-through the callee
stores `0.8` (`0x140360da0`, bits `0x3f4ccccd`) at `[rsp+0x2c0]` and
`0.2` (`0x140361030`, bits `0x3e4ccccc`) at `[rsp+0x1a0]`
(`0x14031545e`, `0x140315467`). `0x140315f07` stores that same `0.8`
at `[rsp+0x1a0]` and that same `0.2` at `[rsp+0x180]` (`0x140315f28`,
`0x140315f31`). The `t <= 1` product at `0x140316165` multiplies by
`[rsp+0x320]` (`g`), the `vfmadd132ps` at `0x140316177` uses
`[rsp+0x1a0]` and adds the `[rsp+0x180]` term, and `0x140316187`
multiplies by `[rsp+0x300]`. Both edges are

`v = (bf * g * 0.8 + 0.2 * d * d) * (1/g) = 0.8 * bf + (0.2 / g) * d * d`

when `orl` at `0x1403154b8` or `0x140315f80` is zero. The nonzero `orl`
arms (`0x140315a39`, `0x140316506`) are the tail from
`max(start, width & ~7)` to `width`. `0x140316506` loads its own stack
slots and jumps to `0x140315a59`, so both arms share the scalar hand
loop. That loop takes one `vrsqrtss` Newton step (`-3` at
`0x140360d30`, bits `0xc0400000`; `-0.5` at `0x140360d40`, bits
`0xbf000000`). Exact `1/sqrt` is that step's fixed point. Ordered `xmm8 != 0` takes `jne` at `0x140315bbb`
to `0x140315e60`, which divides `0.5` (`0x140360ce0`) by `xmm8`, applies
the bit-log (`2^-23`, `-127`, `ln2/200`), multiplies back by `xmm8`, and
jumps to the normalize at `0x140315bd3`. The twin at `0x140315e1e` is
that product for the other action. Ordered `xmm8 == 0` and `xmm2 > 0`
loads `0x140360d70` (bits `0x358f0343`) into `xmm2` at `0x140315bcb`.
The other action loads the same constant at `0x140315b0b`. Both skip
the divide. The shipped update
keeps the vector floor `0x140361050` and the exact `1/sqrt`. On a `g <= 0`
visit the reciprocal in `[rsp+0x310]` is the value just chosen below,
not a second divide by the stored `g`. [assembly]

At `0x140321f38` a zero counter (`je` at `0x140321f4c`) or an ordered
average below `0x1403610d8` (bits `0x129e74d1`) stores reciprocal
`0x140361098` (bits `0x7149f2ca`) and `g` from `0x14036109c` (bits
`0x0da24260`). `vcomiss` at `0x140321f68` is threshold ? average.
`jbe` at `0x140321f6d` is the other arm: average greater or equal, or
unordered. That arm stores `g = avg * 0x1403610ac` and reciprocal
`0x1403610dc / avg` (`0x1403610dc` is bits `0x4479ffff`). The store of
`g` is `vmovss` at `0x140321f94`. A later visit with ordered `g > 0`
passes `1/g` and does not take this writer. [assembly]

On the ordered `t > 1` path the call's `g` is `[rbp+0x70]` and its
reciprocal is `[rbp+0x78]`. The fall-through broadcasts those to
`[rsp+0x320]` and `[rsp+0x300]`. When `orl` is zero, `d1 = P1 - acc`
and `d2 = P2 - acc`, with `acc` the mix already reduced. For each action

`v = (bf * g * 0.8 + 0.2 * d * d) * (1/g) = 0.8 * bf + (0.2 / g) * d * d`

`bf` is the old u16 shifted left 16. Action 0 multiplies at
`0x140315693`, adds at `0x14031569c`, multiplies by `1/g` at
`0x1403156b5`, and `vmovdqu` at `0x1403156ff` writes `(%r9,%r8)`.
Action 1 does the same at `0x140315793`, `0x14031579c`, `0x1403157a6`,
and `0x14031580a`. The word is
`(bits(v) + 0x7fff + ((bits(v) >> 16) & 1)) >> 16`. `vpblendvb` at
`0x1403156f0` and `0x1403157e0` keeps the old packed word when the lane
mask byte is clear. `xmm15` is 0, and that mask is the `vpackssdw` at
`0x140315526`. This is still not a load of an old f32 regret.
`Game::iterate` stays. [assembly]

On that same `t > 1` vector path the value before `* (1/g)` is what
`vaddps` at `0x1403156f6` adds to the f32 at `[rsp+0x360]`. That slot
is the broadcast of `0x140353bc0` (the street store above: about
`1e-6` on street 5, `0.01` otherwise). `vrsqrtps` at `0x14031570e`
has no Newton step before it is used. `q` for action 0 is

`0.99 * w_front * (1 + scale * d * rsqrt(x + c)) + 0.01 * w_anchor`

with `0.99` at `[rsp+0x180]` (`0x140361040`) and `0.01` at
`[rsp+0x160]` (`0x1403610e8`). `w_front` is the decoded front u16
(`(%r13)`, payload). `w_anchor` is the decoded second copy
(`[rbp+0x38]`). Action 1 is the same with the complementary weights
(`0x140315814` through `0x140315822`). A lane whose `q` is ordered
equal to 0 and whose `d` is ordered `> 0` blends in `0x140361050`
(about `1e-6`) at `0x14031573e`. The following `vrcpps` / `vcvtdq2ps`
product is `q` times `1 + ((bits of 0.5/q, read as i32) * 2^-23 - 127) * (ln2/200)`.
`2^-23` is `[rsp+0x120]` (`0x140361060`), `127` is `[rsp+0x100]`, and
`ln2/200` is `[rsp+0x220]` (`0x140361080`). The two adjusted values
are normalised by `vrcpps` of their sum (`0x140315886`). The vector
product is `0.5 * vrcpps(q)`, not an exact `0.5 / q`. On the ordered
`t > 1` path `ymm14` is the copy of `0x140360ce0` made at `0x140315430`,
and that register is still the multiplier at `0x140315756` and
`0x14031584f`. On the `t <= 1` path the same `0.5` is stored at
`[rsp+0x2e0]` (`0x140315f1f`, from `ymm6` loaded at `0x140315410`) and
multiplied at `0x140316227` and `0x14031630f`. That path inverts the
sum at `0x140316356`. The scalar tail still divides `0.5` with `vdivss`
and divides `1.0` by the sum once at `0x140315be3`. Three actions
multiply `vrcpps` by `0x140360e00` at `0x140317f96`, `0x140318086`, and
`0x140318180`, and invert the sum at `0x1403181d1`. Four actions reload
`[rsp+0x200]` (the broadcast of `0x140360e64` from `0x140318824`) into
`ymm11` at `0x140318e8a` and multiply at `0x140318eba`. The four-action
sum is inverted at `0x140319202`. `vrsqrtps` at each of those sites is
used with no Newton step. The `v4_large` two-action body multiplies
`vrcpps` by `0x140361400` (also bits `0x3f000000`) at `0x14032a5be` and
inverts the sum at `0x14032a667`. [assembly]

The mix at `[rsp+0x280]` (`slot` from `[rsp+0x2b0]`) is applied after
that normalisation: `p' = (1 - slot) * w_anchor + slot * p_new`
(`0x14031589d`, `0x1403158a2`). The front u16 stored at `0x140315926`
is `trunc(min(65535, max(0, sqrt(2 * min(p_new)) * 65535 + 0.5)))`,
not `min(p')`. The byte at `0x1403158f5` comes from `p1_new > p0_new`.
The second copy stored at `0x140315983` encodes `min(p')`, and its
byte at `0x140315957` comes from `p1' > p0'`. `slot == 0` therefore
leaves the anchor where it was and still rewrites the front row, which
is the row the next `acc` decodes (`vmovdqu (%r13)` at `0x140315553`).
The `t <= 1` block uses the front weight for both the `0.99` and the
`0.01` term (`0x1403161e5` through `0x1403161f2`). On the first
iteration those two weights are still the equal row, so the products
match. `Game::iterate` stays DCFR. `go` calls `iterate_v4_small` only
for algorithm id 4, and that method uses hiros fold and showdown
values as the child planes. [assembly]

`je` at `0x14031b829` is `A == 3`. It reaches `callq 0x140316540` at
`0x14032243f` with the same mix (`[rsp+0x2b0]`), scale (`[rsp+0x350]`),
`g` (`xmm5`), reciprocal (`[rsp+0x310]`), and `t <= 1` byte (`r13d`
from `[rsp+0x2a0]`) that the `A == 2` call passes. The walk calls
`0x14031b5a0` with start `0` and cap `node+0x2a` (`0x140326b80`,
`0x140326b94`). The `g` counter adds `A` per included hand
(`addl %r14d` at `0x140321efd`). [assembly]

`0x140316540` reads three planes at `(%rdx)`, `+0x14b8`, and `+0x2970`.
A lane updates when its gate float is ordered `> 0`. Two u16s and a
byte decode as `s = 0.5 * (C * float(u16))^2` and
`comp = max(1 - s0 - s1, 0)`. Byte `0` is `(comp, s0, s1)`, byte `1` is
`(s0, comp, s1)`, byte `2` is `(s0, s1, comp)`, and any other byte is
byte `0`. With `x = 0.8 * bf * g + 0.2 * d * d` taken before the
reciprocal multiply,

`q = 0.99 * w_front * (1 + scale * d * rsqrt(x + c)) + 0.01 * slot`

`slot` is the front weight when the `t <= 1` byte is set, and the
anchor weight otherwise. `c` is the street float at `0x140353bc0`. On
the vector path a lane with `q == 0` and `d > 0` blends in
`0x140361050` (`0x140316730`, stored at `[rsp+0x2c0]`) before
`vrcpps`. That product is `q` times
`1 + ((bits of (1/3) / q) * 2^-23 - 127) * (ln2/200)`, and `1/3` is
`0x140360e00` (`vmulps` at `0x140317f96`). The front byte is the
lowest-index argmax of the normalised values. The two front u16s are
the sqrt-pack of the other two probabilities, in action order. The
anchor is that pack of `(1 - mix) * w_anchor + mix * p_new`. `vrsqrtps`
at `0x140317f38` has no Newton step. The scalar tail's `vrsqrtss` does,
and its zero floor is `0x140360de0` (bits `0x358eb78d`). `iterate_v4_small` follows the
vector formula, with exact `1/sqrt` and an exact divide standing in
for `vrsqrtps` and `vrcpps`. [assembly]

`cmpl $4, %r14d` / `je` at `0x14031b837` reaches `callq 0x140318620`
at `0x140322955`, then jumps to the epilogue at `0x14031b8ec`. The
call passes the same slots as the two- and three-action calls: the
walk accumulator, the child planes, the gate, the front u16s, the
front bytes, the anchor u16s, the anchor bytes, the `bf` halfwords,
the width, the scale, the mix, the `t <= 1` byte, `g`, the reciprocal,
the start, and the cap. `A > 16` jumps to that epilogue. `A` in 5..=16
calls `0x1401728e0` and is not this pack. [assembly]

`0x140318620` is four planes and three stored u16s. The byte is the
lowest-index argmax, and the three words are the other probabilities
in action order. `0x140360e64` is `0x3e800000` (0.25). It is broadcast
at `0x140318824` into `[rsp+0x200]` and multiplied by the `vrcpps`
result at `0x140318eba`. The street float is loaded from `0x140353bc0`
at `0x1403186d5` and stored at `[rsp+0x520]`. Its file image is
`0x3c23d70a`. `vaddps` of that slot at `0x140318e01` feeds `vrsqrtps`
at `0x140318e2d`, which has no Newton step before it is used at
`0x140318e4f`. `x` is `0.8 * bf * g + 0.2 * d * d`: `g` is `[rbp+0x70]`
broadcast to `[rsp+0x4e0]`, `0.8` is `0x140360da0` at `[rsp+0x480]`,
and `0.2` is `0x140361030` at `[rsp+0x460]`. A lane with `q == 0` and
`d > 0` blends in `0x140361050` (`[rsp+0x220]`, broadcast at
`0x1403187af`) at `0x140318ea6`, before `vrcpps` at `0x140318eb5`.
The bit-log product uses `0.25 / q`, `2^-23` (`0x140361060` at
`[rsp+0x1e0]`), `127` (`0x140360dc0` at `[rsp+0x1c0]`), and `ln2/200`
(`0x140361080` at `[rsp+0x1a0]`). `iterate_v4_small` uses the same
`t <= 1` front weight, otherwise the anchor, that the three-action
update uses. The four-action vector lanes keep raw `vrsqrtps`. The
four-action scalar tail takes the Newton step in the next paragraph.
Five through sixteen actions are the same `q` in the next paragraph.
Seventeen or more stay the even row. [assembly]

On a type-2 node the walk reaches `0x140323611` from the child loop
(`0x14032360b`), from the street-equal arm (`jmp` at `0x140324463`), and
from the zero-child jumps at `0x1403233fd` and `0x1403234bf`. It loads
the street byte at `+0x25`, then multiplies the `0x14b8`-byte buffer by
`1.0 / (48.0 - float(street))`. `48.0` is `0x140361110` (`0x42400000`)
and `1.0` is `0x140360d00`. The flop chance arm is type 2 with street
byte 3, so that quotient is `1/45`. hiros stores
`1 / (52 - board_len - 4)`, which is the same number when the street
byte is the count of cards already dealt. The multiply is the whole
buffer, including the tail at `+0x14a0` and `+0x14b0`. When the
iso row is null, `0x14000c8a0` adds each child buffer into that
accumulator before the scale (the dense `vaddps` above). After that
add, a zero dword at `(%r13)` skips the suit image (`je` at
`0x14000cc28`). A nonzero dword takes the same `0x140120e90` selector
and adds `src[i]` into `dst[int32[0x140346700 + selector * 1326 + i]]`
for every `i` in `0 .. 1325` (`vmovss` at `0x14000cc69`, loop until
`r10 == 0x14b8`). The next dword repeats until a zero (`0x14000cd71`).
The street-5 arm is the scatter in the previous paragraph, then that
same image. [assembly]

`A` in 5..=16 calls `0x1401728e0` at `0x14031b8e7` with `ecx` equal to
the action count (`movl %r14d, %ecx` at `0x14031b887`). The entry
computes `1 / float(A)` (`vcvtsi2ss` at `0x14017291f`, `vdivss` of
`0x140360d00` at `0x140172968`) and broadcasts it to `[rsp+0x580]`.
`g` is `[rbp+0x78]`, the reciprocal is `[rbp+0x80]`, the mix is
`[rbp+0x68]` (`1 - mix` is the `vsubss` at `0x140172a3c`), and the
scale is `[rbp+0x60]`. The same constant pool is loaded: street
`0x140353bc0`, `65535`, `ln2/200`, `2^-23`, `0x140361050`, `0.01`,
`0.99`, `0.2`, `1.0`, `0.5`, and `C`. `A - 1` is computed at
`0x140172abd` and stored at `[rsp+0x51c]`. `cmpl $6` / `jbe` at
`0x1401763d2` sends `A <= 7` to `0x140178be5`, which joins the
per-action loop at `0x140178a38`. `d[a]` is the child value minus the
strategy-weighted dot. The dot is stored into the accumulator. A hand
whose gate float is `<= 0` skips the update (`jae` at `0x1401781b1`).
With `bf` the old u16 shifted left 16 and read as f32,
`x = bf * 0.8 * g + 0.2 * d * d`. `0.8 * g` is the `vmulss` of
`0x140360da0` at `0x14017551e`, stored at `[rsp+0x510]`. The halfword
written back over `bf` is the top 16 bits of `x * recip`, rounded by
`(bits + ((bits >> 16) & 1) + 0x7fff) >> 16`, or 0 when that product
is `<= 0` and the compare is ordered (`cmovael` at `0x140178aa1`).
`vrsqrtss` of `x + c` then takes one Newton step,
`y * (x * y * y - 3) * (-0.5)`. `-3` is `0x140360d30` and `-0.5` is
`0x140360d40`. `c` is the street float copied to `[rsp+0x24c]` from
`0x140353bc0`. `q = 0.99 * w_front * (1 + scale * d * y1) + 0.01 * w_slot`.
`w_slot` is the front weight when bit 0 of `[rbp+0x70]` is set
(`cmovneq` at `0x1401754f4`) and the anchor weight otherwise. When
`d > 0` and `q` compares equal to 0, `q` becomes `0x140361050`
(`vblendvps` at `0x140178ad0`). The bit-log uses the bits of
`1 / (q * float(A))`. `[rsp+0x25c]` is `float(A)` and the divide is
`vdivss` at `0x140178aea`. Those bits times `2^-23`, plus `-127`
(`0x140361070`), times `ln2/200`, plus 1, times `q`, are summed, and
`vdivss` at `0x140178b43` divides by that sum. The class byte at
`[rbp+0x38] + hand` is the lowest-index argmax, clamped to `A - 1`
(`cmovlel` at `0x140176c84`). The `A - 1` front u16s at `[rbp+0x30]`
are the sqrt-pack of the other probabilities, in action order: 0 when
`p <= 0`, 65535 when `p >= 0.5`, otherwise
`trunc(sqrt(2p) * 65535 + 0.5)` (`vsqrtss` at `0x140176f89`). The
anchor byte and u16s are that pack of
`(1 - mix) * anchor + mix * p_new`, through `[rbp+0x48]` and
`[rbp+0x40]` (`vmovss` of `[rsp+0x760]` at `0x1401779fc`).
`iterate_v4_small` follows this where `h >= (width & !7)`.
The reciprocal square root on that tail is the Newton step. `A <= 7` reaches
`0x14017899e`, which loads `-3` (`0x140360d30`, file `00 00 40 c0`)
into `xmm10` and `-0.5` (`0x140360d40`, file `00 00 00 bf`) into
`xmm9`, then `vrsqrtss` at `0x140178a6c`, `vfmadd132ss` at
`0x140178a97`, and `vmulss` of `0x140360d40` at `0x140178a9c`. The
four-action scalar tail is the same step: `vrsqrtss` at `0x140319acb`,
`vfmadd213ss` of `0x140360d30` at `0x140319adb`, and `vmulss` of
`0x140360d40` at `0x140319ae4`. `A == 16` falls through `jne` at
`0x140176448` (`[rsp+0x518]` is `A >> 3`) and uses `vrsqrtps` at
`0x14017677c` with `ymm2` / `ymm6` still the broadcasts of those two
constants from `0x1401763ac` and `0x1401763b5`. `A == 8` enters
`0x140178306` and uses the same pair at `0x14017840a`. The scalar
bit-log stays the exact `vdivss` at `0x140178aea`. The sixteen-wide
bit-log is not that divide: `vrcpps` at `0x1401769ba`, `vfmsub132ps`
and `vfnmadd132ps` at `0x1401769bf` and `0x1401769c4` (one Newton step,
subtrahend `ymm10` still `1.0` from `[rsp+0x380]`), then `vcvtdq2ps`.
The sum of those lanes is one `vdivss` at `0x140176a3f`. The
multiplier is the file float at `0x140361020`, bytes `00 00 80 41`
(16.0). `vbroadcastss` at `0x14017698c` loads it, and `vmulps` at
`0x1401769b2` and `0x1401769b6` scale both groups before `vrcpps`.
`vmulps` at `0x140176944` is the `0.01 * w_slot` term inside `q`:
`[rsp+0x480]` is the broadcast of `0x1403610e8` stored at
`0x140172c6b`, bytes `0a d7 23 3c`. The loop back to `0x140172c08`
rewrites `[rsp+0x4a0]` with `0x140361040` (0.99) before this tail.
`iterate_v4_small` uses this Newton step for `A == 16` and
`h >= (width & !7)`. The `A` in 8..=15 remainder
does install its eight-action bit-log. `vbroadcastss` of `[rsp+0x25c]`
(`float(A)`, stored once at `0x1401729fa`) multiplies each group of
four at `0x140178578` and `0x140178594`. `vrcpps` then
`vfmsub132ps` / `vfnmadd132ps` at `0x14017859d` and `0x1401785a2`
are one fused Newton step, `diff = x * r - 1` and `r = r - r * diff`.
The subtrahend `xmm9` is `[rsp+0x380]` loaded at `0x14017840f`. That
slot is `1.0` on this path (`vmovaps` of `ymm7` at `0x1401754a2`,
and `ymm7` was just the broadcast of `0x140360d00` at `0x140172c74`).
`[rsp+0x580]` at the following `vfmadd132ps` is `-127`: `ymm14` is
the broadcast of `0x140361070` (file `00 00 fe c2`) stored at
`0x1401763be`, and the next store to that slot is `0x14017861a`,
after the bit-log. Actions past the first eight use `vdivss` of
`1 / (q * float(A))` at `0x14017873a` and the same fused bit product.
The sum is `vdivss` of `1.0` at `0x14017877c`. `iterate_v4_small`
uses this only for `h >= (width & !7)`. The four-action scalar `q == 0` arm
loads `0x140360e60` (file `2d 8c 8e 35`) at `0x140319b1b` and skips
`vdivss`. The same load is at `0x140319bd3`, `0x140319c98`, and
`0x140319d60`. `xmm11` at the first compare is `d`: `vsubss` at
`0x140319a49` subtracts the dot from the first plane, and nothing
writes `xmm11` before `vcomiss` at `0x140319b11`. Actions 1, 2, and 3
compare `xmm9`, `xmm8`, and `xmm7`, the other three planes minus that
dot (`0x140319a69`, `0x140319a80`, `0x140319a89`). The normal path
(`0x14031a428`, `0x14031a3e0`, `0x14031a258`, `0x14031a210`) bit-logs
`0.25 / q` and jumps back into the sum. `0.25` is `0x140360e64`.
`q_adjust_div` of `0x140361050` by that `0.25` is the same dword as
`0x140360e60`, so the installed substitution stores this load. The
vector lanes of the same function still blend `0x140361050` into `q`
before `vrcpps` (`0x140318ea6`). `A >> 3` is stored at `[rsp+0x518]`
(`shrl $3` at `0x14017571c`). `A == 16` falls through at
`0x14017657a` into the 16-wide body. `A` in 8..=15 jumps to
`0x140178210` and enters the 8-wide body at `0x140178306`. On both
entries `ymm2` and `ymm6` are still the broadcasts of `-0.5` and
`-3` from `0x1401763ac` and `0x1401763b5`: nothing writes them before
the `vfmadd132ps` at `0x14017678e` and `0x14017840a`. `[rsp+0x5c0]`
is the scale, `[rsp+0x380]` is `1.0` (`vmovaps` of `ymm7` at
`0x1401754a2`, and `ymm7` is `0x140360d00`), and
`q = 0.99 * w_front * (1 + scale * d * y1) + 0.01 * w_slot`
(`vfmadd231ps` at `0x140176949`). The zero blend is ordered `q == 0`
and `d > 0` (`vcmpeqps` at `0x14017696e`, `vcmpltps` at
`0x140176843`, `vblendvps` of `0x140361050`). The anchor mix is
`mix * p_new + (1 - mix) * anchor` (`vfmadd132ps` of `[rsp+0x540]`,
which is `[rbp+0x68]`, at `0x140176a7d`). `[rsp+0x160]` is replaced
by `A & ~7` at `0x14017574f`, so the scalar tail starts at that
index and reloads `-3` and `-0.5`. `A > 16` never enters this
function (`jg` at `0x14031b841`). [assembly]

The common call does not use that tail for the aligned hands. The
walk passes start `0` (`0x140326b80`). `[rbp+0x88]` is that start and
`[rbp+0x58]` is the width. `andl $-8` at `0x140172a53` is the aligned
count, stored at `[rsp+0x3a8]`. `cmpl` / `jg` at `0x140172ca8` jumps
to `0x140174630` while that count is greater than the start. `leal
0x8(%r11)` at `0x140174656` is stored at `[rsp+0x500]` and becomes the
next start at `0x140175232`, so each of those trips is eight hands.
When more than 32 hands remain, `jg` at `0x140174638` only prefetches.
Every action-count branch returns to `0x14017463e`, which jumps to
`0x140172d37`. `[rsp+0x518]` is `0` on that first entry (`movl $0` at
`0x140172ad8`), so `testl` / `jne` at `0x14017468a` is not taken.
`vrsqrtps` at `0x140173e53` has no Newton step. `q` is
`0.99 * w_front * (1 + scale * d * y) + 0.01 * w_slot`
(`vfmadd132ps` at `0x140173e69` adds `ymm11`, and `vfmadd132ps` at
`0x140173e78`). `ymm11` there is `1.0`: `vmovaps` of `0x140360d00`
into `ymm11` at `0x1401739cc`, after `memcpy` at `0x1401739a6`, and
the next write of `ymm11` is the bit-log source at `0x140173eb2`.
The bit-log is `vrcpps` of `q` at `0x140173e98`, times the `1/A`
broadcast still at `[rsp+0x580]` (`vmulps` at `0x140173e9c`; the only
store to that slot is `0x140172a08`). `1/A` is `vdivss` of
`0x140360d00` by `float(A)` at `0x140172968`. `vcvtdq2ps` then
`vfmsub213ps` of `0x140360dc0`. Those file bytes are `00 00 fe 42`
(127.0). The other factor is `ymm4` reloaded from `[rsp+0x600]`,
which was `ymm14` loaded from `[rsp+0x440]` at `0x140173d6e`.
`[rsp+0x440]` is the broadcast of `0x140361060` (`2^-23`) at
`0x140172c1a`. `vfmadd132ps` at `0x140173eb2` multiplies by
`[rsp+0x420]` (`0x140361080`, `ln2/200`) and adds the live `ymm11`.
The sum of the action groups is `vrcpps` at `0x140173fd5`. Each
played group is that reciprocal times the adjusted group (`vmulps`
at `0x140173fe2`). The anchor is `mix * p + (1 - mix) * anchor`
(`vfmadd231ps` of `[rsp+0x540]` at `0x140173ff8`). `1 - mix` is the
`vsubss` at `0x140172a3c`, saved in `ymm0` at `0x140173988`. On this
path `[rsp+0x380]` is the `vpmovzxbd` store at `0x140173318`, not the
`1.0` written at `0x1401754a2`, and the bit-log does not load it.
After the aligned trips, `[rsp+0x518]` is still `0`, so control falls
into `0x140172cc2`, sets `[rsp+0x518]` to `1`, and runs the same body
once at index `width - 8`. The next trip then takes `jne` at
`0x140172cbc` into the remainder above, which keeps `max(start,
aligned)` and exits when the width is a multiple of 8. The final
store for `h >= (width & !7)` is that remainder. A width of at most 7
sets `[rsp+0x240]` at entry (`start >= width - 7`) and takes the
remainder immediately. `iterate_v4_small` uses the chunk formula for
`h < (width & !7)`. [assembly]

`0x140312600` is the two-action child call. At the fall-through into
`0x1403126b4`, `rbx` is the first argument and `r11` is the second.
`r9` is the qword at `[rbp+0x30]` and `r10` is the qword at `[rbp+0x38]`.
`ecx` is the fourth argument with the low 3 bits cleared. `jle` at
`0x1403126ae` leaves to `0x1403136c0` when that count is `<= 0`.
`ymm5` is `1.0`, `ymm6` is `0.5`, and `ymm0` is the f32 at
`0x140360d20` (bits `0x37800080`, which is `2^-16 + 2^-32`). `r8` is
the third argument and is not written before the first load. The 8-wide
trip does not load the old float at the destination. A lane's `s` is
`0.5 * (C * float(u16 from (%rbx)))^2`. The byte from `(%r11)` selects
`1 - s` when it is 0 and `s` otherwise (`vpcmpeqd` at `0x1403126d4`,
`vblendvps` at `0x140312704`). `w = max(0, that)` and the other factor
is `max(0, 1 - w)`. `src` is the eight floats at `(%r8)`. `vmovups` at
`0x14031271d` writes `src * w` through `r9`, and `vmovups` at
`0x140312733` writes `src * max(0, 1 - w)` through `r10`. The same pair
is stored at `+0x20`, then by the loop at `0x1403127d8` at
`(%r9,%rax,4)` and `(%r10,%rax,4)`, until `eax` reaches the count with
its low 3 bits cleared. When that count equals the original count,
`jle` at `0x1403128e1` goes to `0x140313325`. The odd tail at
`0x1403128e7` is the same two products with a different byte test and
no `vmaxps`. The only `vmaxps` in this function are the eight before
`0x1403128da`. For a real u16, `s = 0.5 * (C * float(u16))^2` is below
`1/2`, so that clamp would not change `s` or `1 - s` on the aligned
path either. `C`, `0.5`, and `1.0` are the same three constants.

`edi` is `dword[rbp+0x28] - ecx`. The two `je`s at `0x14031298f` and
`0x1403129b6` leave to the scalar fallback `0x1403133e0` when the range
checks fail. `jbe` at `0x1403129c8` leaves to `0x1403136c8` when
`edi <= 31`. That stub zeros `eax` and jumps to `0x140312cb0`.
`0x1403136cf` zeros `r12d` and jumps to `0x140312e91`. `0x1403136c0`
zeros `r15d` and jumps to `0x1403128dd`.

The 32-wide loop at `0x140312a10` steps `rdi` by `0x20` and stops when
`rdi` equals the count rounded down to a multiple of 32. `ymm12` is
`vpsrld $31` of an all-ones register, so each lane is the integer 1.
`vpcmpeqd` against 0 and `vpcmpgtd` against that 1, then `vpor`, is
`byte != 1`. `s` is `0.5 * (C * float(u16))^2`. The stores through
`r9` and `r10` are

`dest1 = src * ((byte != 1) ? (1 - s) : s)`

`dest2 = src * ((byte != 1) ? s : (1 - s))`

Checked on all four groups of eight. The blends are `0x140312b2b` /
`0x140312b35`, `0x140312b65` / `0x140312b6b`, `0x140312b88` /
`0x140312b8e`, and `0x140312bc9` / `0x140312bd5`. The stores are
`0x140312bf0`, `0x140312bfd`, `0x140312c18`, `0x140312c26` on the `r9`
side and `0x140312c4f`, `0x140312c64`, `0x140312c72`, `0x140312c78` on
the `r10` side, plus the `vextractf128` partners. `je` at
`0x140312ca7` goes to `0x140313325` when the count is a multiple of 32.
The loop does not load the old destination float.

The 16-wide block at `0x140312cb0` is one trip of 16 lanes, not a loop,
with the same `s` and the same `byte != 1` test (`vpcmpgtd` against
`vpsrld $31` of all-ones). The four `vmovups` to the `r9` side are
`0x140312e44`, `0x140312e52`, `0x140312e60`, and `0x140312e65`. The four
to the `r10` side are `0x140312e6a`, `0x140312e70`, `0x140312e77`, and
`0x140312e7e`. `je` at `0x140312e88` goes to `0x140313325` when the
leftover is a multiple of 16.

The eight-lane block at `0x140312ea0` runs when that leftover is at
least 8. It runs once. `vmovq` of `0x140360e20` loads two dwords. That
pool is four dwords of the integer 1, so the compare xmm is
`[1, 1, 0, 0]`. Each `vpcmpgtd` therefore tests `byte > 1` on its low
two lanes. `vmovq` of `0x140360d20`, `0x140360ce0`, and `0x140360d00`
loads two copies of `C`, `0.5`, and `1.0`. Each product is stored with
`vmovlps`, which writes those low two lanes. All four pairs use the
same `s = 0.5 * (C * float(u16))^2` and the same `byte != 1` test
(`vpcmpeqd` against 0, `vpcmpgtd` against 1, then `vpor`). Pair 0
(bytes 0 and 1) blends at `0x140312fea` / `0x140312ff0` and stores at
`0x140313044` / `0x14031306a`. Pair 1 (bytes 2 and 3) blends at
`0x14031300b` / `0x140313016` and stores at `0x14031304f` /
`0x140313070`. Pair 2 (bytes 4 and 5) blends at `0x140312fff` /
`0x140313005` and stores at `0x14031305e` / `0x140313077`. Pair 3
(bytes 6 and 7) blends at `0x140313026` / `0x14031302c` and stores at
`0x140313064` / `0x14031307e`. Each pair is

`dest1 = src * ((byte != 1) ? (1 - s) : s)`

`dest2 = src * ((byte != 1) ? s : (1 - s))`

`je` at `0x140313085` goes to `0x140313325` when the leftover is a
multiple of 8.

The scalar steps at `0x14031308e`, and the fallback at `0x1403133e0`,
use `cmpb $1`. `je` at `0x1403130ce` swaps `s` with `1 - s` at
`0x140313398` and jumps back to the two `vmovss` at `0x1403130e8` and
`0x1403130ee`. The same swap is `0x1403133b0` for the next lane and
`0x14031342b` for the fallback's first lane. A byte other than 1 stores
`src * (1 - s)` through `r9` and `src * s` through `r10`. A byte equal
to 1 stores the swapped pair. On bytes 0 and 1 this is the aligned
mix. A byte greater than 1 takes the byte-0 pair here, and the aligned
loop's nonzero pair. None of these stores load an old f32 regret.
`Game::iterate` stays. [assembly]

`copy_strategy_rows` (`0x140139180`) takes the node in `rcx` and a source
buffer in `rdx`. There is no `call`. Flag bit `0x8000` tail-jumps to
`0x140131f70`, bit `0x40000000` to `0x1401960c0`, bit `0x80000000` to
`0x14017f350`, and bit `0x2000` to `0x140131370`. The
`0x40000000` tail is `copy_v4_large_rows`. The v4_small tail's scalar pack
is the `trunc(sqrt(2p) * 65535 + 1/2)` store checked above. The 8-wide
body at `0x14017f8a9` stores the byte `r10` at `[rsp+0x60]+r11` (`movb`
at `0x14017f8ae`). `jne` at `0x14017f8b5` leaves to `0x1401816cf` when
that byte is not 0, and this window stores no halfword on that path.
The fall-through sets `ebx` to 1 and loads four floats from
`rsp+0xc0+4*ebx`. `vaddps` at `0x14017f8f3` doubles them. `vrsqrtps` at
`0x14017f8ff` is the reciprocal square root of that sum, cleared when
the sum compares equal to 0 (`vandps` of `vcmpneqps` at `0x14017f90c`).
`xmm14` is the broadcast of `-0.5` from `0x140360d40` at `0x14017f433`
and is not rewritten before `vmulps` at `0x14017f920`. `xmm7` is
reloaded from `rsp+0xa0`, stored at `0x14017f4a2` from the broadcast of
`-3.0` (`0x140360d30` at `0x14017f40b`). `xmm4` is the broadcast of
`65535` (`0x140360d50` at `0x14017f504`) and `xmm0` is the broadcast of
`0.5` (`0x140360ce0` at `0x14017f4fb`). The chain `0x14017f916` through
`0x14017f92d` is one Newton step on that reciprocal square root,
multiplied back by the doubled input. `vmulps` at `0x14017f93b` scales
by `65535`, `vaddps` at `0x14017f947` adds `0.5`, and `vcvttps2dq` at
`0x14017f950` truncates toward 0. A second group of four starts at
`vaddps` `0x14017f929` and `vrsqrtps` `0x14017f932`. Later `vcmpleps`
blends can replace lanes. Eight `vpextrw` stores follow, the first at
`0x14017f9c6`. This is the packed halfword, not a `vsqrtss`, and not a
regret update. One later tail stores the action byte `16` at
`[rsp+0x60]+r11` (`movb` at `0x1401814f3`) when `edx > 16` and `jae` at
`0x1401814e2` is not taken. That `jae` follows `vcomiss` of `xmm15` with
the float at `rsp+0x100`. No halfword is stored in those instructions.
The `0x8000` jump at `0x1401391a8` leaves `rcx` as the node and `rdx` as the source. `0x140131f70` retests bit `0x2000`. On the set arm, a count at most 1 or a zero width returns at `0x140132502` with no store. Otherwise each lane `k` walks the `count` source rows at stride `0x14b8`. The running max starts at 0. The winning index stays 0 for the first row and updates only when a later row is strictly greater (`cmova` after `vcomiss`). The float at `*(node) + 4 * (width * winner + k)` is the numerator, replaced by the 1.0 at `0x14035fd98` when that float is at most 0 (`vcmpless`). The divide is skipped when the max compares equal to 0 or is unordered, and the multiply then uses that max as the scale. Otherwise the scale is the numerator divided by `source[winner][k]`. Each of the `count` source rows is multiplied by that scale and stored at `*(node) + 4 * (row * width + k)`. Rows `0 .. count-2` then call `0x14014a630` on the unscaled source float and store the low 16 bits at `*(node) + 2 * (row * width + k + align16(2 * count * width))`. `align16(M)` is `(M + 15) - ((M - 1) & 15)`, here `M = 2 * count * width`, from the `leal` at `0x14013201e` and the `subl` at `0x140132031`. That `edi` is not the incoming argument: the prologue saves `rdi` and then overwrites it. `cmpw $1, %r9w` at `0x1401323ff` still sees the entry count, which is already at least 2, so the jump to `0x140132b18` is not this path. `0x1402f3750` was not entered. The clear arm at `0x140132508` uses that same scale. A count of 1 returns at `0x140132502` after restoring `rsi` only. A zero width or a zero count restores `rsi` and `rdi` and returns there, with no store. Otherwise each lane stores the `count` scaled rows at `*(node) + 4 * (row * width + k)`. It then copies the unscaled source, rows `0 .. count - 2`, to `*(node) + 4 * (count * width + row * width + k)`. The row index stops at `count - 1` (`cmpl` at `0x14013292c`). There is no call to `0x14014a630` on this arm. The epilogue is the jump at `0x140132ad0`. None of this is installed. The `0x2000` jump is only reached when those three algorithm bits are clear. At `0x1401391f8` it zero-extends the child count into `edx`, the width into `r8d`, replaces `rcx` with `*(node)`, moves the source into `r9`, and jumps to `0x140131370`.

`0x140131370` returns at `0x1401318fb` with no store when that count word is at most 1, before the prologue. A zero width returns at `0x1401318a9` with no store. Otherwise each lane `k` of each row `i` in `0 .. count-2` loads the float at `source + i * 0x14b8 + 4 * k`. An ordered value greater than `0.5` (`0x14035fd58`) becomes `(x - 1.0000001192092896) * 65536`. The vector body adds `0x14035fd5c` (`0xbf800001`) and the scalar body subtracts `0x14035fd64` (`0x3f800001`). An ordered value at most `0.5` multiplies `x` by `65536` (`0x14035fd60`). An unordered compare takes that plain multiply on `vcmpltps` (`0x140131492`) and takes the subtract on the scalar `jae` sites `0x14013165b`, `0x140131698`, and `0x1401316ca`. `width - 1 <= 6` runs the whole row through the scalar tail (`0x1401318ef`). The products are stack floats at `rsp+0x20`, packed with no row gap. `vcvtps2ph $0` writes them as halfwords at the destination, eight lanes at a time, in that same order. When `(count - 1) * width` is not a multiple of 8, the convert also reads the following stack lanes up to the next multiple of 8. This function does not store those extra lanes. Row `count - 1` is not packed. The same four registers are the call at `0x14013e292`, taken when byte `+0x19` bit `0x20` is set (`testb` at `0x14013e27d`, clear path `0x14013e2e6`): `rcx = *(node)`, `edx` the word at `-0x1540(%rbp)`, `r9 = r14`, and `r8` the width. `0x1402f3750` was not entered.
With those bits clear, a type other than 0, 1, or 4 returns at `0x1401391f2`
with no store, as does a type 0 or 1 node whose child count is at most 1,
and any node whose width is 0. Otherwise each copied row is `width` floats.
The source row starts at `rdx + row * 0x14b8`. The destination row starts at
`*(node) + row * width * 4`. Type 4 copies row 0 only. Type 0 or 1 copies
rows `0 .. child_count - 2`. `has_side_state` (`0x140025d20`) reads only the
node. It returns 1 immediately when type is 0 or 1, `node+8` is non-null,
and the ushort at `[node+8]+0x52e` is nonzero. Type 3 returns 0 and does not
walk children. Type 2 with bit 1 of byte `+0x1b` set tail-jumps to
`side_table_nonzero`. Any other node walks children, and a null child array
or a zero count returns 0. [assembly]

`copy_v4_large_rows` (`0x1401960c0`) is that tail. It reads the node in
`rcx` and the source in `rdx`, and it does not read the flags. Child count
`n` at most 1, or a width of 0, returns at `0x14019660d` with no store.
Otherwise, for each `i` in `0 .. n-2` and each lane `k` in `0 .. width-1`,
source float `i * 1326 + k` is stored at `*(node) + (i * width + k)` and
again at `*(node) + ((2 * n - 1 + i) * width + k)`. Source rows advance by
`0x52e` floats. Both destination bands advance by `width` floats. Rows
`n-1 .. 2*n-2` are not written. The last store is the last float of a
buffer of `v4_large_count` floats, `width * (3 * n - 2)`. There is no
`call` and no float arithmetic. The vector and scalar tails write that
same pair; a `cmpq $0x18` only selects the scalar tail. [assembly]

`river_slot` (`0x14001ff40`) takes two ushorts. `min` is `ecx` and `max` is
`edx`. It returns `1326 + min * (min - 101) / 2 - max` and stores nothing.
The product is even, so the division is exact. `gather_river_row`
(`0x14000c240`) takes a source float row in `rcx`, a destination row in
`rdx`, and a pointer in `r8`. Bytes `r8+3` and `r8+4` are ordered into that
`min` and `max`. The slot indexes the global at `0x140389708`. When the
int32 at `global+0x2b18+4*slot` is greater than 1325, nothing is stored.
Otherwise, for `k` in `0 .. 1326-start-1`, destination lane `k` is the source
float at the sign-extended int16 that begins record `start+k`. Records are
8 bytes and begin at `qword [global+8*slot]`. A negative start is not
rejected. There is no float arithmetic. [assembly]

The suit-isomorphism table is separate from that gather. `0x140346140` holds
seven rows of 52 edge-card ids (`shdc`, ace at 0). Row 0 is the identity.
Rows 1 through 6 are the suit transpositions whose index `0x140120e90`
returns: `(0,1)→1`, `(0,2)→2`, `(0,3)→3`, `(1,2)→4`, `(1,3)→5`, `(2,3)→6`,
and the same index selects the 1326-int combo row at `0x140346700 + index *
0x14b8`. `0x140120ef0` returns the card unchanged unless its third argument
is 4 or 5. Street 4 loads `table[int32(rdx) * 52 + card]`. Street 5 loads
`table[int32(rdx) * 52 + table[int32(rdx+4) * 52 + card]]`. The two keys are
the caller's dwords. `0x140122ea0` reads the four 16-byte profile records.
A record whose first dword is `-1` contributes the next dword, and the
others contribute `0, 1, 2, 3`. All four equal to that default returns null.
Otherwise `0x140120440` unions combo `i` with its image under each pair of
edge suits whose class ids match, linking the higher index to the lower.
The stored `u16` is that lowest index. The float at byte `0xa5c + 4*i` is
one Newton step on `vrcpps` of the class size. Hiros stores the f32
reciprocal. `0x140123630` writes the plane in f32. `canon[i] == i` assigns
`acc[canon] = row[i]` (`vmovss` at `0x140123944`). Any other lane does
`vaddss` into `acc[canon]` (`0x140123694`). The following loop stores
`row[i] = acc[canon[i]] * scale[i]` (`vmulss` from `0xa5c(%rdx)` at
`0x140123982`). The three walks named above call it on every child-value
row and on the matchup, after the incentive add and before the strategy
store. A null table leaves the rows. `0x140054f1f` does `orq $0x20` on the
type-4 root when the second argument is nonzero (`testl %edi` at
`0x140054f1b`). `build_tree` passes `isomorphism[street - 3]` as that
argument. `0x1400af158` copies bit 5 of the type-4 `+0x18` into
`0x1403951c0`. A river street does not take the `jbe`. v4_small gates the
same average on `0x1404d9420` (`movl` at `0x1401899d3`) and street 3 or 4
(`0x1401899ea`). The type-4 arm stores that bit at `0x140323edb`
(`shrb $5` / `andl $1` of `byte[node+0x18]`). v4_large stores it at
`0x1404d9430` (`0x14032c171`) and, when `A > 1`, averages at `0x140331f18`
before the incentive test at `0x14032f83e`. A postflop decision does not
rewrite the dword. A hiros root is that first decision, so the build-time
flag stands in for the type-4 store. [assembly]

`0x14013b4f0` loads a strategy into the destination in `rcx` from the node
in `rdx`. It is not closed, and it is not named. Flag bit 21 (`0x200000`)
tail-jumps to `0x140131900` with `rdx` replaced by `*(node)`, `r8d`
the child count, and `r9d` the width. `0x140131900` returns at
`0x140131f5f`. It memsets 169 floats at `rsp+0x40`. A child count of
0 does not write the destination. Otherwise the load starts at
`*(node) + 4 * (width * n)`, and each of the `n` records is 169
floats. Lane `i` in `0 .. 168` accumulates `max(value, 0)` across
those records: `vmaxps` against a zero register plus `vaddps` into
`rsp+0x40` for lanes `0 .. 167`, and `vmaxss` plus `vaddss` into
`rsp+0x2e0` for lane 168. `n <= 2` skips the paired pass and uses
the same per-record add. The store then writes `n` rows. Row `c`
starts at `dest + c * 0x14b8`. Lane `i` is
`record[c * 169 + i] / acc[i]` when `acc[i] > +0` (`vcomiss` /
`ja` at `0x140131f27`) and `1.0 / n` otherwise. `1.0` is the
constant at `0x14035fd98`, divided at `0x140131ed4`. Lanes
`169 .. 1325` of each row are not written. The peel blocks from
`0x140131c29` to `0x140131e2b` were not each checked. This is the
bit-`0x200000` arm, so it does not replace the bit-clear copy, and
the four printed floats stay hiros's. With that bit clear, bit 33 set and
a type other than 4 calls `0x14013a180` and then returns with no
further store when the type is greater than 1, when `node+8` is null, when
the ushort at `[node+8]+0x52e` is 0, or when the width is 0. The loop after
those exits was not reduced. `0x14013a180` returns at
`0x14013a8a2` with no store when the uint16 at `node+0x2a`
is 0. When the uint16 at `node+0x28` is at most 1 and that
width is nonzero, it fills `width` floats of the first
argument with the 1.0 at `0x14035fd98` and returns there.
Both the type-at-most-1 fall-through and the type-above-1
`jbe` at `0x14013a1d6` share that fill at `0x14013a8b6`.
A child count above 1 with a type above 1 zero-extends
halfwords from `*(node)` (`vpmovzxwd`, `movzwl`), converts
each to f32, and multiplies by the f32 at `0x14035fd90`.
Lane `k` stores that product at `destination[k]` and
`1 - product` at
`destination + (type == 4 ? 1 : -1) * 0x14b8`. `1.0` is
`0x14035fd98`. `width - 1 <= 2` uses the scalar at
`0x14013aadb`. `width - 1 <= 6` uses the 4-wide tail at
`0x14013a474`. A multiple of 8 skips the remainder (`je`
`0x14013ad7f`). Type above 1 then replaces each of those
complement lanes with `max(0, lane)` and returns at
`0x14013a8a2`. The primary lane is not clamped. A multiple
of 8 reaches that clamp at `0x14013a596` (`ja` at
`0x14013ad82`). The `width - 1 <= 2` end jumps to
`0x14013a818`. Type at most 1 with a child count above 1
joins this same halfword loop at `0x14013a1f7` (`jmp` at
`0x14013aa8b`), and the complement is
`destination + (count - 1) * 0x14b8`. A count above 2 then
falls into the block below. A count of 2 takes the same
`max(0, lane)` clamp when `width - 1 > 2`. The
`width - 1 <= 2` exit with type at most 1 is the `jbe`
at `0x14013ad6d`. `0x14013b4d3` copies `esi` into
`0x58(%rsp)`. On this entry `esi` is still the child count
(`movzwl` at `0x14013aa81`); the scalar loop does not write
`esi`. `bx > 2` jumps to `0x14013add5`, so that block's
load of `0x58(%rsp)` is the count. `bx <= 2` jumps to
`0x14013ad73`, the `max(0, lane)` clamp. `cmpw $2, %bx` at
`0x14013adcb` falls into `0x14013add5` when `bx` is above 2.
That block stores `bx - 1` at `rsp+0x6c` and the width `r10d`
at `rsp+0x78`. No instruction from the prologue's
`movzwl 0x2a(%rdx), %r10d` through this block writes `r10d`.
`edi` starts at 1. `0x14013b132` continues while `edi` is
below `bx - 1`, and each trip adds `0x14b8` to `rsi` and to
`r8` and `0x52e` to `r15`. The vector body zero-extends halfwords from a 16-byte load
(`vmovdqu` / `vpmovzxwd` at `0x14013aefc`) and multiplies by `xmm2`. This block does not
load `xmm2`. It stores the products at `+0x14b8` and
`+0x14c8` and subtracts each product from the float already
at the destination. The scalar tail multiplies a
zero-extended halfword by the `1/64800` reloaded from
`0x14035fd90` at `0x14013ade9`. Both entries, the `ja` at
`0x14013ad8c` and the fall-through of `0x14013adcb`,
require that type byte to be at most 1 and `bx` above 2.
`bx` is still the child count loaded by `movzwl 0x28(%rdx), %ebx`.
The `movl %eax, %ebx` at `0x14013a596` is the type-above-1
exit and is not on these entries. A child count above 1
reaches `vbroadcastss` of `0x14035fd90` into `xmm2` at
`0x14013a202`. No instruction on either entry writes
`xmm2` or `ymm2` again before `vmulps %xmm2` at
`0x14013af1a`. The `vxorps` at `0x14013a840` is the other
exit. The width store at `rsp+0x78` is the prologue
`r10d`. `movl %ecx, %r10d` at `0x14013ae8a` replaces it
after that store. Type 4, with bit 21 clear, stores nothing when
the width is 0 and returns at `0x14013bc39`. A nonzero width copies `width`
floats from `*(node)` to the destination and `width` floats from
`*(node)+0x14b8` to `destination+0x14b8`. With bit 33 clear, a type other
than 4, and a child count of at most 1, a zero width stores nothing.
Otherwise that path fills `width` lanes with the 1.0 at `0x14035fd98` and
returns at `0x14013be20` or `0x14013bc39`. A child count above 1 tail-jumps
to `0x140134660` (bit `0x8000`), `0x140198040` (bit `0x40000000`),
`0x140136040` (neither of those and bit `0x80000000` clear), or
`0x1401881a0` (bit `0x80000000` set). The clear-bit edge is `je` at
`0x14013b558` to `0x14013bf40`, which restores the frame and `jmp`s to
`0x140136040`. `0x14012d731` makes that call before the acting arm.
The two local returns do not write `eax` or `xmm0`. [assembly]

`0x140134660` is the bit-`0x8000` body. `rcx` is the destination and
`rdx` is the node. Type 4 with a zero width returns with no store. A
nonzero width copies `width` floats from `*(node)` and `width` floats
from `*(node)+0x14b8` into the destination at the same two offsets.
A source within `0x18` bytes of the destination takes `0x140135673`,
which was not closed. Any other type with a count of at most 1 fills
one row of `width` lanes with the 1.0 at `0x14035fd98` when the width
is nonzero, and stores nothing when the width is 0. A count above 1
and a zero width stores nothing. A positive width copies packed row 0
(`stride` width floats) into `rsp+0x60` and adds each later packed row.
A count of 2 or 3 starts that add at row 1. A count above 3 adds later
rows in pairs from row 1 until the index equals
`((count - 4) & ~1) + 3`, then one row at a time. The width-at-most-7
edges of those adds, `0x140135644` and `0x14013566a`, were not closed.
It then writes `count` destination rows of `width` floats, stride
`0x14b8`. A sum lane that is ordered and not 0 stores
`source[row * width + lane] / sum[lane]`. A sum lane of 0, −0, or NaN
stores `1 / count`. Lanes past the width are not written. [assembly]

`0x140198040` is the bit-`0x40000000` body. `rcx` is the destination
and `rdx` is the node. It does not read the type byte. A count of at
most 1 returns at `0x140198315` with no store. A count above 1 and a
zero width memsets `count` rows of 1326 floats to 0 through
`0x1403088b8` (`edx` is 0 and the length is `0x14b8`). A positive
width, for each lane, copies source rows `2 * count - 1` through
`3 * count - 3` into destination rows `0` through `count - 2`. The
source stride is `width` floats and the destination stride is
`0x14b8`. Destination row `count - 1` stores `1 - sum` unless that
sum is ordered and greater than the 1.0 at `0x1403611c0`, in which
case it stores 0. `width <= 1325` then zeroes lanes `width` through
1325 of each of the `count` rows, again through `0x1403088b8`. A
wider width does not zero those tails. [assembly]

`0x140136040` flag bit `0x2000` clear is the `je` at `0x1401360de`.
`rcx` is the destination and `rdx` is the node. `ebx` and `r13d` are
the width at `+0x2a`. The source is `*(node)`. `ymm1` is the 1.0 at
`0x14035fd98`. A width of 0 returns at `0x140136dd1` with no store.
A type above 1 uses a second pointer at `destination + 0x14b8` when
the type is 4 and at `destination - 0x14b8` otherwise (`leal -1(%rdx,%rdx)`
at `0x140136e64`). A type of at most 1 uses
`destination + (count - 1) * 0x14b8`, with `count` the uint16 at
`+0x28` (`0x140137674`). Every positive width then copies each source
lane into destination row 0 and writes `1 - source` at that lane of
the second pointer. Width above 7 with the two pointers more than
`0x18` bytes apart uses the 8-float loop through `(width >> 3) << 3`
(`0x140136ec8`). A multiple of 8 jumps to `0x140137c10`. Any other
width, and the overlap or width-at-most-3 join `0x14013798a`, finishes
the same two stores one lane or four lanes at a time and reaches
`0x1401372fc`. Width 4 through 7 enters that remainder at `0x140137260`
with the lane index 0 (`0x140138366`). After the copy, a type above 1
replaces each second-pointer lane with `max(0, lane)` (`0x140137306`
and, for a multiple of 8, `0x140137314`) and returns at `0x140136dd1`.
A type of at most 1 does the same max when `count` is at most 2
(`jbe` at `0x140137c22`, `jmp` at `0x140138396`). A type of at most 1
and a count above 2 enters `0x140137c28`. `r8` there is the
sign-extended `count - 1`: `0x140137674` loads the uint16 at
`+0x28`, `0x140137679` subtracts 1, and `movslq` at `0x140136e69`
is the jump target. The copy does not write `r8` before
`0x140137c38`. `rcx` is `destination + (count - 1) * 0x14b8`.
`r15d` starts at 1 and the footer at `0x140138030` repeats while
it is below `count - 1`, so the rows are `1 .. count - 2`. Each
lane copies source row `k` into destination row `k` and subtracts
that value from the same lane of `rcx`. The source cursor starts
at `*(node) + 4 * width` and gains `4 * width` per row. Source
row `count - 1` is not read. After the last row, `0x140138071`
jumps to the `max(0, lane)` tail at `0x140137306` with that same
`rcx`. `width - 1 <= 2` takes the scalar at `0x1401380d1`.
`width - 1 <= 6` takes the four-float remainder at `0x140137f96`
(`0x140138332`). A wider width uses the 32-byte loop and then
that remainder. The complement lane is then
`max(0, 1 - sum of source rows 0 .. count - 2)`.
Flag bit `0x2000` set falls through at `0x1401360e4`. `memset`
(`0x1403088b8`) zeroes `0x14b8` bytes at `rsp+0xa0`. `edx` is
`(count - 1) * width`, `count` the uint16 at `+0x28` and `width`
the uint16 at `+0x2a`. A product of at most 0 jumps to `0x14013768f`.
`testl %r15d` there is `count - 1`. At most 0 goes to
`0x140137bf9`: a width of 0 returns at `0x140136dd1`, and any
other width jumps to the type test at `0x140136ae4` without
reloading `r8` or `rdi`. `r8` is still the count from
`0x14013611b` and `rdi` is still the node. A positive
`count - 1` with a width of 0 returns at `0x140136dd1`
(`0x14013769a`). The remaining product, both factors positive
and the signed product at most 0, jumps to `0x140136287` and
does not run `vcvtph2ps`. The floats at `rsp+0x1560` have no
store on that edge. Otherwise `vcvtph2ps`
converts that many halfwords from `*(node)` into floats at
`rsp+0x1560`. The stored end is
`rsp+0x1580 + (((product - 1) >> 3) << 5)`. The `jle` at
`0x140136281` joins the type test below. The product is that
same `count - 1` times the zero-extended width, so the edge is
not taken when the product test passed. A count word of at most 3 jumps to `0x14013834d`. The
`jle` at `0x140136281` already required `count - 1 > 0`, so
this edge is count 2 or 3 and the convert has run. It stores 0
at `rsp+0x80` and the zero-extended width at `rsp+0x60` (`r13`
is still that width; the broadcast wrote `ymm13`) and jumps to
`0x14013675d`. That skips the restores at `0x140136746` through
`0x140136759`. `r14` is still the destination, `rdi` is still
the node, `r15` is still `count - 1`, and `r8` is still the
count. `ymm1` is still the exact 1.0 from `0x14013610e`. `ymm13`
is `2^-16` and `ymm14` is `0x3f800001` from `0x140136290` and
`0x140136287`. `0x14013676c` reads that 0 as the row start, and
`0x140136773` overwrites `rsp+0x80` with `width - 1`, so the
later `cmpl $0x6` is the width test. `0x14013678b` stores the
count at `rsp+0x70` and `0x140136791` replaces `r8` with
`count - 1`. Row 0 through `count - 2` is every packed row, and
the type test reloads the count from `rsp+0x70`.

A count above 3 decodes pairs of rows while the pair index is
below `((count - 4) & ~1) + 2`. `width - 1 <= 6` on that loop jumps to `0x14013760a`.
That zeroes `r9` and `eax` and jumps to `0x140136511`, skipping
the `shll $0x3` at `0x140136501`. The remainder is the same
4-float then scalar body with the lane index 0. A wider width
handles the 8-float groups, then a 4-float remainder, then one
lane at a time. Each lane is the converted float times
`0x14035fd68`. Those bytes are `00 00 80 37`, f32 `2^-16`, the
same bits as `0x14035929c`. An ordered negative product adds
`0x14035fd64` (`01 00 80 3f`, f32 `0x3f800001`). `vcmpltps`
against the zero from `vpxor` at `0x14013610a` feeds
`vblendvps`: the mask-set lane is the sum and the clear lane is
the product. The scalar twin is `vcomiss` / `jbe` at
`0x1401365c3`. The add is skipped when the float is positive,
zero, or unordered. The two rows land at the destination and at
`destination + 0x14b8`, and the second pointer then advances by
`0x2970`. Both lanes add into `rsp+0xa0`. The source index
advances by `2 * width`. `0x140136746` reloads that 1.0
broadcast (`ymm15`, copied from `0x14035fd98` at `0x1401362f7`;
the pair loop does not write `ymm15`) and decodes the remaining
rows, from that pair limit through `count - 2`, one row at a
time. `width - 1 <= 6` on this pass jumps to `0x140137b7b`. That
zeroes `r12` and `eax` and jumps to `0x140136992`, skipping
`leal (,%r9,8), %r12d` at `0x1401367c6`. The remainder is the
same 4-float then scalar body with the lane index 0. The wider
body uses the same scale. The destination is
`destination + row * 0x14b8` and the source index steps by
`width`. A multiple of 8 jumps to `0x140137966`, adds 1 to the
row, and either joins the type test at `0x140136ada` or adds the
width at `rsp+0x60` to the source and `0x52e` to the destination
index and returns to `0x1401367ce`. One scalar `ja` at
`0x140136aa5` leaves for `0x140137682` when that lane is ordered
and negative. It adds `0x14035fd64` to `xmm7` and jumps to
`0x140136aab`, the store at `0x8(%rcx)` and the add into
`rsp+0xa0`. The non-negative fall-through is that same store.

The type byte at `+0x26` is read at `0x140136ae4`. A type of at
most 1 jumps to `0x1401376a8`. On the fall-through, `r8` is the
count reloaded from `rsp+0x70` at `0x140136ada`. `width - 1 <= 6`
jumps to `0x14013837b`, which zeroes `esi` and `edi`,
zero-extends that count into `r15`, and jumps to `0x140137874`,
the remainder at lane 0. A wider width zero-extends the count
into `r15`, copies `ymm1` to `ymm13` and `ymm4` (the zero from
`0x14013610a`) to `ymm3`, and points at
`destination + (count - 1) * 0x14b8`. It stores `max(0, 1 - acc)`
there with the same `vsubps`, `vcvtps2pd`, `vmaxpd`, and
`vcvtpd2ps` as the type-above-1 complement. A multiple of 8
returns at `0x140136dd1` (`0x14013786c`). The 4-float remainder
at `0x140137884` subtracts from `xmm1`, takes the f64 max
against the zero in `ymm4`, and stores at
`destination + (count - 1) * 0x14b8 + 4 * lane` (`imulq $0x52e`
at `0x140137891`, plus the lane). `andl $0x3` then `je` returns
when that remainder is a multiple of 4. The scalar tail reloads
`0x14035fd98`, does `vsubss`, `vcvtss2sd`, `vmaxsd` against 0,
and `vcvtsd2ss`, stores the one to three lanes, and returns at
`0x140136dd1`. That pointer is row `count - 1`. It does not
overlap decoded rows `0 .. count - 2`. A type above 1 uses the
clear arm's second pointer: `destination + 0x14b8` when the type
is 4, otherwise `destination - 0x14b8` (`sete` at `0x140136afb`,
`leaq -1(%rax,%rax)` at `0x140136b03`). `width - 1 <= 6` jumps
to `0x140138370`, which zeroes `r11` and `r15` and jumps to
`0x140136cff`, the same f64-max remainder with the lane index 0.
The scalar reloads exact 1.0 at `0x140136d58`. A wider width
stores `max(0, 1 - acc)` there.
`ymm1` is still the `0x14035fd98` broadcast (exact 1.0, bytes
`00 00 80 3f`); the scalar tail reloads it at `0x140136d58`.
The max converts to f64, takes `vmaxpd` or `vmaxsd` against the
zeroed register, and converts back. A multiple of 8 returns at
`0x140136dd1`. The leftover lanes do the same f64 max and return
there. On a type-4 node that second pointer is `destination +
0x14b8`, which the row walk has already filled with a decoded
lane. [assembly]

`0x1401881a0` is that body. `rcx` is the destination and `rdx` is the
node. `A` is `uint16 [node+0x28]` and `W` is `uint16 [node+0x2a]`.
`A <= 1` restores `xmm6` through `xmm13` and returns at `0x140188c58`
with no store. The payload is `*(node)`. `Q` is `floor((W + 3) / 4)`
and `H` is `floor(((A - 1) * W + 1) / 2)`, the 32-bit shifts at
`0x14018825b` and `0x1401882ab`. The selector byte for lane `L` is at
`payload + 4 * H + L`. A byte greater than or equal to `A` is treated
as 0, and the complement is then stack slot 0. Otherwise the complement
slot is that byte. `s = 0.5 * (C * float(u16))^2`, with `C` at
`0x140360d20` and `0.5` at `0x140360ce0`. The 8-wide trip and the
one-lane tail load that u16 from
`payload + 4 * (Q + H) + 2 * (k * W + L)` and store `s` at stack slot
`k`. That covers `k` in `0 .. byte - 1` on the 8-wide path (`rdx` is
still `W`). The ordered complement is `max(0, 1 - sum)`: `vsubss` from
`1.0` (`0x140360d00`) at `0x140188996`, `vcmpnltss`, and `vblendvps`
against 0, stored at `rsp + 0xa0 + 4 * byte` (`leaq` at `0x140188351`).
The out-of-range byte stores that complement at stack slot 0. The
one-lane tail of the actions after the selector uses the same u16
address for its `k`. The 4-wide remainder, and the 8-wide trip of the
actions after the selector, use a different base:
`payload + 4 * (Q + 2 * H) + 2 * (k0 * W + L)`. The equal fill writes
its halfwords at `payload + 4 * (Q + H)`, the 8-wide base, and writes
bytes at `payload + 4 * (Q + 2 * H)`, this other base. A selector byte
of 0, which that fill stores, leaves the before-selector range empty.
For the 4-wide, `k0` is
the first action of that remainder and the four lanes are `k0` through
`k0 + 3`, stored at those stack slots. For the later 8-wide, `k0` is
the selector byte (0 when the byte was out of range) while the first
stack slot written is `byte + 1`. `A <= 7` skips the unrolled plane
copy (`jbe` at `0x1401889bd`). The scalar chain then stores stack slot
`m` at `dest + m * 0x14b8 + 4 * L` for `m` in `0 .. A - 1`. `A > 7`
stores slots `0 .. 7` at planes `0 .. 7`. When `A >> 3` is not 1 it
also stores slots `8 .. 15` at planes `8 .. 15`. If `A` is not a
multiple of 8 the scalar chain continues from `m = A & ~7`. This block
does not store planes `16 .. (A & ~7) - 1`. After the lanes, `W <= 1325`
has `memset` (`0x1403088b8`, value 0) zero lanes `W .. 1325` on `A`
planes, each `0x14b8` bytes after the previous, starting at
`dest + 4 * W`, count `4 * (1326 - W)`. `W == 0` with `A > 1` takes
that memset and does not expand halfwords. `W > 1325` skips it. The
bytes through `0x140188eb5` are still this function. `0x140188ec0` is
the next frame and was not entered. This rebuilds f32 planes from the
packed halfwords. It is not a regret update, and `Game::iterate` stays.
[assembly]

## Named pseudocode
`snake re/tools/apply_names.sn` writes `re/build/named/` (git-ignored, with the rest of the
extracted binary). `functions/` is one file per procedure. Calls use the name from
`re/names.tsv` when there is one, otherwise a name taken from a string only that function
contains, or a thunk_ name for a short library wrapper, or the caller's name when that
caller is already named and has at most sixteen private helpers. Anything else keeps an
address name. Labels in a file are local, and call-site return-address stores are left
out. upi/ holds one excerpt of upi_dispatch per command, not a separate function.
`index.tsv` is the whole map. This is renamed Ghidra pseudocode, not Pio's source. The
Rust port reads it and writes new code; it does not include this text. Global names (`algorithm_id`, `solver_state`, `current_tree`,
`end_string`, and the rest) are the `glob` lines in `re/names.tsv`. `stop_request` and
`solver_state` are the two halves of the qword at `0x14033d820`.

## Performance techniques visible so far (to replicate in hiros)
1. Per-microarchitecture builds → hot loops vectorised by the compiler. [artifacts]
2. Suit isomorphism of runouts (`set_isomorphism`, `show_board_no_iso`, "interchangeable
   runouts"). [strings]
3. Quantised/compressed strategy storage and compressed saves (compression level/precision). [strings]
4. Partial saves that drop turns/rivers and rebuild them on load. [strings]
5. "Twins" (identical splits) evened out and averaged (`check_twins`, `set_twins_average`). [strings]
6. Zero-reach subtrees re-solved only on demand (`set_zero_reach_resolve rare|time`). [strings]
7. A memory estimate before building, with a safety margin (`mem_pessimistic`, `mem_ignore`). [strings]

## `pf_tables_6plus.dat` [data]
456,976 bytes = 57,122 little-endian f64 = two 169×169 tables in the 13×13 hand-class grid.
Only 81×81 cells are non-zero (short deck: ranks 6–A, 81 classes). All values are integers.
Table A is asymmetric, table B symmetric → read as win counts (A[i][j] = runouts where i beats
j) and tie counts. **[unverified]** exact counting rule (combos × boards, card removal); check by
regenerating with a short-deck evaluator.

## What the strings settle

- `show_hand_order` is 1,326 combos, `2d2c 2h2c 2h2d 2s2c … AsAh`. Counted as one run in the string table, immediately after `hand evaluator tables`. Same order hiros uses (`rank * 4 + suit`, suit `cdhs`). [strings] The handler (`0x14035bcd8`, `strcmp` at `0x1400f2da4`, `je` `0x1400f370f`) loads `*(0x140370030)` (`0x14033a600`) and prints every name with `%s ` (`0x14035bce8`): three names, then 147 groups of nine (`addq $0x48`, `cmpq` / `jne` at `0x1400f37f0`). Slot 0 is `2d2c` and slot 1325 is `AsAh`, 0 mismatches. A newline (`0x1400f3700`) jumps to `0x1400f26f1`. No tree check and no `ok!`. `0x1400f37fe` is the next function. [assembly]
- Node ids start with `r:0`. Actions in those ids are `f`, `c`, `b30` (a chip count). Example pattern: `r:0:c:b30:c:?:bets`. [strings]
- `set_pot` is three integers in the job file (`pot %d %d %d`). OOP's chips cannot exceed IP's (`set_pot: OOP has put in more than IP`). `set_eff_stack` is each player's chips in the hand, and those `set_pot` chips are included, not added on top. Pot and each stack must stay below 65,535. [strings]
- Accuracy text is `standard`, `high`, `N pot-percent`, or `N bb100` (`bb100` is heads-up preflop only; pot-percent is postflop). The chip values of `standard` and `high` are not in the strings. [strings]
- Save/job text format is version 1: first line `pio-tree-job 1`, records for `game`, `players`, `street`, `pot`, `stacks`, `range` (1,326 weights), `isomorphism` (two 0/1 flags), `rake`, `icm`, then `end-job`. Saves use `.cfr` and zstd (`compression_level` 1–21, `compression_precision` 6–16). [strings]
- Category names, in string-table order: draws `no_draw`, `bdfd_1card`, `bdfd_2card`, `4out_straight_draw`, `8out_straight_draw`, `flush_draw`, `combo_draw`; made hands `nothing`, `king_high`, `ace_high`, `low_pair`, `3rd-pair`, `2nd-pair`, `underpair`, `top_pair`, `top_pair_tp`, `overpair`, `two_pair`, `trips`, `straight`, `flush`, `fullhouse`, `top_fullhouse`, `quads`, `straight_flush`. [strings]
- `list_algorithms` rows are the four `puts` lines in the algorithm section above. What the four compute is not in the strings. [strings]

## Side-by-side

`snake re/harness/compare.py re/harness/scripts/<name>.upi` is the comparison. It needs `set_end_string END` and either `HIROS_PIO_CMD` or a fixture `re/harness/fixtures/<name>.pio.txt`. No fixture is recorded yet.

Wine 9.0 on this Mac runs `wine64 cmd`, but `PioSOLVER3-edge.exe` does not start: `TurboActivate.dll` is not next to the exe (`import_dll … not found`, status `c0000135`, process exit 53). [runtime] A comparison run needs that DLL and a licence, or a fixture recorded on a machine where Pio already runs.

## Open questions for the harness
- `bN` in a node id is `b%d` (`0x1403570d3`) of the larger of the child shorts `+0x2e` and `+0x30` (`cmovbl` at `0x14002be41`). Those shorts are the chips invested since the root, so a later street keeps the earlier bets. Equal shorts are `c` (`0x14002c008`). An unequal type-3 child is `f` (`0x14002be90`), including after a bet-shaped compare. `show_children` and path lookup use that figure. `Action::Bet` still stores the street total.
- The EXE `set_bet_sizes` is the deprecated integer command, not the comma grammar. `strcmp` of `0x14035c0a3` at `0x1400f42a3` accepts at most 10 tokens (`cmpl $0xa` at `0x1400f42ca`). Each token is `%lld` (`0x14035986e`) through `0x1400bede0`, kept only when it fits a signed i32, and stored at `0x1403401a8` with the count at `0x1403401d0`. A non-integer is the bad-argument jump `0x1400f30c7`. The success path `0x1400f2bde` does not round and does not write a size table. `show_tree_params` prints those ints. The current UPI builds trees with `add_line`. Hiros's `oop,flop,bet,50` parser is the viewer form and is unchanged. It does not write `0x1403401d0`, so the printed bet-size list stays empty. [assembly]
- `calc_results` on a tree with bets. The acting dot and the bit-0 max are reduced above. A Pio root is type 4. The worker `0x140087c80` divides both buffers by the third and multiplies that third by the plane at block `+0x20`. That base is the `rsp+0x50` destination of `0x14013b4f0`. `0x14013b4f0` on type 4 copies `width` floats from `*(node)` and from `*(node)+0x14b8`. `alloc_node_payload` is what writes that pointer. `set_range` writes those two globals, and `0x14013cb70` copies them into the root at build. The printer's quotient is `0x140021520` when the street byte is above 2 and `0x140021280` when it is not, both recorded with the `calc_results` reply. The four printed floats stay hiros's average EV and best response. The bit-0-clear, bit-7-clear max and the type-3 copy are recorded with the acting walk. The bit-7-set blend is the second buffer on that flag path. The bit-26 arm adds `third * scale` into both child temps before the combine, as recorded with the acting walk. `calc_ev` on a tree whose flag `0x200000` is clear prints two lines of 1,326 `%.9g ` values. `0x140121ff0` copies those floats in order on a fresh image: the qword at `0x14033d820+0x87c8` is 0 there, and every `.text` displacement `0x87c8` is a load. `0x140120f70` also copies when the selector dwords are 0. `0x14002f7d0` leaves offsets `0x204` and `0x208` at 0 on a path that does not take the chance-card arm, and stores the stopped node's street at offset `0x20c`. The street is not consulted when those two dwords are 0. On `r:0` the scale from `0x14002d740` is the `1.0` at `0x140357444`, so `0x1401161a0` skips its multiply. The walk then runs on the type-4 node `0x14010f090` builds. The numbers stay uninstalled because that walk's stores were not re-read. The flag-set arm still prints 169 `%.9f ` values from `0x14015d7d0`. Hiros still answers only `r:0`.
- Numeric meaning of accuracy `standard` and `high`.
- `v4_small_step` (`0x140188ef0`) is what the `0x14018c8b0` loop calls.
  The one-thread counter starts at `edx + 1` and the return is the trip
  count in `r15d`, unless the optional callback returns 0 and cuts the
  loop short. The multi-thread edge calls `0x1402ca500`, which was not
  entered. The walk `0x140323360` is reduced through
  the child planes, the record-kind switch, and the `A == 2` and
  `A == 3` packed halfwords on every ordinary `t`, not only `t == 30`.
  `go` calls `iterate_v4_small` for algorithm id 4 and leaves
  `Game::iterate` as DCFR. That method updates two through sixteen
  actions. Seventeen or more stay the even row. The unequal fold
  scalar and the equal-investment river showdown match hiros. Bit 35
  multiplies by a plane this function does not fill. Flag `0x1000`
  uses the three floats on the terminal, `0x14007dfd0` combines those scratches as
  `first * s1 + third * s2 + middle * (reach - s1 - s2)` when the
  getter returns 2, and otherwise multiplies the reach by the middle
  or the first float. Street 5 of `0x140010a00` faults while
  `0x140389708` is null. Streets 3 and 4 scale the scratches by
  `1/990` and `1/44`. A river record whose word at `+6` is nonzero stores
  `xmm1 - (side[c0] + side[c1])` and then adds reach into those side
  slots. The writer is `0x140005d10`, recorded above. The v4 large step
  is `0x14032b550`, called twice from `0x140198530` after six cleared
  1,326-float buffers. That wrapper then calls
  `clear_type2_bits01_or_type4_dword`. Type byte 2 is the chance walk
  above. Type byte 3 calls `0x14007ec70` and returns. A type below 2
  with a child count other than 1 enters `0x14032cb24`. A child count of
  1 replaces the node with child 0 (`movq (%rdx), %rbx` at `0x14032bb04`)
  and re-enters `0x14032b5e4`, unless that child's type byte is 3, which
  calls `0x14007ec70` at `0x14032bb14` with the same reaches, value
  buffer, fifth and sixth dwords, and `t`. A type byte above 4 reaches
  `0x14033255e`, which calls `0x140308a50` with `impossible node_type`
  at `0x140361188` and then `0x140308af0` with `ecx = 1`. The acting
  walk (type byte equal to the fifth argument) does not run the inline
  body on a normal node. At `0x14032cb24` the type byte, still in
  `ecx` from `0x14032b5d1`, is compared with the fifth argument. Equal
  is the acting arm at `0x14032f570`. Its first child is called with
  the incoming sixth dword and with the walk's own second and fourth
  arguments (`0x14032f61b`). The slot is then set to 1
  (`0x14032f627`). Later children in the steady loop pass 1
  (`movl $1` at `0x14032f731`). The peel copies that slot to `0x28(%rsp)`
  (`movl` at `0x14032f64f`) before `movq %rax, -0x9298(%rbp)` at
  `0x14032f660`. The `movq` spills the child-value pointer and is
  restored after the call (`0x14032f66c`). No child receives a pointer.
  The first child gets the incoming sixth, which `0x140198530` sets to
  0 (`movl $0` at `0x140198595` and `0x140198607`). Later children get
  the integer 1. The terminal's sixth-dword test is a zero test.
  On the other arm `r14w` is
  that same child count (`movzwl 0x28(%rbx), %r14d` at `0x14032baf0`). The
  width in `r15d` comes from `+0x2a`. `cmpw $2, %r14w` at `0x14032cb54` is
  `A == 2`. Each child is called with reach already multiplied by the
  strategy, the last action `max(1 - sum, 0) * reach`, and a sixth dword
  of 0. Child 0 at `0x14032d2bf` passes value `-0x6890`, arg2 `-0x53d0`,
  and arg4 `-0x9210` (`r9` is still the pointer from `0x14032ce67`).
  Child 1 at `0x14032d2f5` passes value `-0x3f10`, arg2 `-0x2a50`, and
  arg4 `-0x7d50` (`r14` from `0x14032ce60`). Both store 0 at `0x28(%rsp)`.
  For `A > 2` the call at `0x14032da22` passes value `-0x92b0`, arg2
  `-0x92d8`, arg4 `-0x92e0`, and the same 0. Each later child adds
  `0x14b8` to those three pointers. The parent value is the sum of the child-value planes (`A == 2` at
  `0x14032d389` and `0x14032f142`; `A > 1` at `0x14032e32e`, store
  `0x14032e787`). A zero sixth dword replaces the parent arg2 with the
  sum of the child arg2 planes (`0x14032ded8`, and `0x14032f187` for
  `A == 2`). `r14w` at `0x14032df02` is the child count saved at
  `-0x92f0` (`movw` at `0x14032d5de`, reloaded at `0x14032d9a9`), so
  `A > 2` takes `ja` into `0x14032e7d9` and stores that sum at
  `0x14032ec10`. `A == 2` stores `-0x53d0 + -0x2a50` (`vmovups` at
  `0x14032f443`). `r10` and `rax` there are still the two child arg2
  pointers from `0x14032d2fa`. A nonzero sixth jumps to the epilogue
  at `0x14032d5a7` and leaves the caller buffer unchanged. The acting
  arm passes that same second argument to every child (`movq %r12, %rdx`
  at `0x14032f5fe`) and only the first child receives a zero sixth, so
  the strategy gate is the plane that first child stored. A terminal
  or a chance node stores the card-removal matchup of the reach it was
  given. An opponent decision stores the sum of its children. When the node street byte equals the
  saved `0x1404d9434` (`je` at `0x14032d9cc`), `0x1403326d0` writes each
  child into those same slices: value at `-0x92b0`, second argument at
  `-0x92d8`, reach at `-0x92e0`, sixth dword 0. `jmp 0x14032dccf` joins
  the sum above. `A == 2` takes the same street test at `0x14032d27a`.
  `0x140332680` walks child 0 and `0x140332630` walks child 1, both
  with a sixth dword of 0, and `jmp 0x14032d308` joins the two-plane
  sum. A hiros root leaves the dword 0. `v4l_walk` already
  returns the value sum.
  After the acting children, `0x14032f80e` loads `*(node)` into `r13`, and
  both strategy callees receive that pointer as the fourth argument.
  `0x140190340` takes the action count as its fifth argument and the width
  as its sixth. The scalar tail reads `*(node)[width * action + hand]`
  (`imull` at `0x140192785`) and rebuilds the last weight as
  `max(1 - sum, 0)` (`0x140192808`). The product of those weights and the
  child-value lanes is stored into the parent value at `0x140192a2c`.
  `0x14018ccc0` gathers those weights from its fourth argument, which the
  walk set to `*(node)`, one hand at a time (`vmovss (%r9,%r8,4)` at
  `0x14018e90e`). The sum of the planes is subtracted from `1.0`, and the
  ordered non-negative remainder is the last weight (`0x14018eb20`
  through `0x14018eb46`). That clamp is the scalar tail. The vector
  body stores `1 - sum` with no `max` (`vsubps` at `0x14018d493`,
  `0x140190a48`, `0x14032a50c`, `0x14032ab72`, `0x140327bf8`,
  `0x140327238`, and `0x1403297c7`). `ymm2` at `0x1403296ab` and `ymm7`
  at `0x1403270b7` are `1.0` from `0x1403611c0`, and the subtract is the
  weight on the last child. A width of 1081 or 1326 takes that vector
  body, so the acting mixture keeps a negative remainder. The same
  subtract is the last anchor addend (`1 - anchor` at `0x14032aca1`,
  then `0.01` times it). The non-acting reach split still stores 0
  when the sum exceeds 1. `vmulps` at `0x14018ebbe` and `vfmadd231ps` at
  `0x14018ec25` multiply the weights by the child-value lanes at stride
  `0x14b8`. The scalar tail does the same through `vfmadd231ss` at
  `0x14018ed1b`. That sum is stored into the parent value at
  `0x14018ed37` before the arg2 test. The equal-count tail stores at
  `0x14018fd32`. Both skip the strategy update when arg2 is
  ordered and not greater than 0 (`jae` at `0x140192a32` and
  `0x14018ed3d`; `jb` at `0x14018fd38` enters it). The walk then jumps to
  `0x1403315f5`. `0x140198530` memsets the value, arg2, and arg4 of each
  walk. `0x14013cb70` copies 1,326 floats from its second argument into
  `*(node)` and 1,326 from its third into `*(node)+0x14b8`. The vector
  arm starts `r10` at 0 (`0x14013cbb4`) and copies `0x160` bytes of each
  plane per pass, back to `0x14013cbc0` until `r10 == 0x14a0`
  (`0x14013cf18`). The tail then copies floats `1320 .. 1323` at
  `0x14a0` and floats `1324` and `1325` at `0x14b0` and `0x14b4`,
  with the second plane at `+0x14b8` (`0x2958`, `0x2968`, `0x296c`),
  and returns. The two overlap tests at `0x14013cb84` and
  `0x14013cba7` jump to `0x14013cf8c`, which copies the same two
  planes one float at a time, peeling offsets `0`, `4`, and `8`
  before a loop at offset `0xc`. `r11` then advances by `0x24`
  until it equals `0x14b8` (`0x14013d0f8`), which is float `1325`,
  and that arm returns. Both arms copy all 1,326 floats.
  The build call
  at `0x1400f5d7c` passes the OOP range and the IP range. A type-4 node
  whose street is not 5 copies those planes onto the stack and hands the
  first child to `0x140332730`. The task writes 0 where `0x140026560`
  returns nonzero, at float offset `0x52e` when the player byte is 0 and
  at offset 0 otherwise, then calls the child with that plane as arg4.
  The select is bit 0 of the `sete` byte (`shlq $0x3f`, `sarq $0x3f`,
  `andl $0x14b8`). Arg2 stays the wrapper's zero buffer and the sixth
  dword is 0. Street 5 calls `0x14000c240`, which gathers through
  `0x140389708` with no null test. `iterate_v4_large` still passes the
  opponent weights. The acting update gates on the plane the first child
  stored in arg2. A terminal or chance child stores `fold_values` of the
  reach it was given. An opponent decision stores the sum of its
  children's planes. The index is the acting player's hand when the two
  ranges differ in length.
  Street 5 of `0x14000f250` stores that matchup at `0x14000fe80` and
  `0x14000fede`: `reach[k] + total - (hist[c0] + hist[c1])`, with `hist`
  the sum of the four card blocks. Streets 3 and 4 write `total + reach[i]`
  and `0x14001fc70` subtracts `hist[byte+4] + hist[byte+5]`. `fold_values`
  is that matchup times the payoff. It is unchanged.
  A sixth dword of 0 in `0x14007ec70` calls `0x14000f250` at
  `0x14007f560` before that multiply. The source is the reach (`0x40(%rsp)`,
  the walk's fourth argument) and the destination is the walk's second
  argument. The acting gate later tests that buffer. `fold_values` is
  the same product, so the side buffer is not a second formula.
  Incentive bit `0x4000000` is clear on a normal
  build, and bit 0 of `+0x18` is clear, so two through sixteen actions
  call out. `andl $0x4000000, %eax` at `0x14032f83e` leaves `rax` 0 on
  that path, so the algorithm bits in `node+0x18` do not reach `orq` /
  `sete` at `0x140331dad`. The callee gate is a null pointer at
  `-0x92d0` and bit 0 clear. Ordered `t < 6` (`jbe` at `0x140331e72`
  not taken) uses the same `0x14018ccc0`, `0x14032a390`, `0x140327a50`,
  and `0x140327020` calls as `6 <= t < 30`. `edx` at the inline compares is `A - 1`, loaded from
  `-0x92e8` at `0x14032fb6c` before the hand loop writes that slot.
  Nothing writes `edx` between that load and `cmpl $0x2, %edx` /
  `jbe` at `0x1403308e4`, so the scalar q loop at `0x1403319f6` runs
  only when `A - 1` is at most 2. `A > 16` cannot take it. The store
  at `0x1403325b8` runs only when the saved action count is 2.
  `A == 3` is the other count that reaches that compare, and it goes
  to `0x140331601`. A normal tree
  leaves the incentive bit clear, so two and three actions use the
  callees and this loop does not run.
  The inline body runs when the incentive bit is set and `t < 6`, and
  when `A > 16`. It stores `0.8 * old + 0.2 * d * d`, adds `0.01`, and
  takes one `vrsqrtps` Newton step (`-3` at `0x1403612c0`, `-0.5` at
  `0x1403612e0`). `xmm13` stays the scale `0.24` loaded at `0x14032f872`;
  the next write of `xmm13` is the callee dispatch at `0x140331ddc`.
  `inner` is `1 + scale * d * newton`. The vector site broadcasts `1.0`
  (`0x1403611c0`) at `0x140330a33` and adds it at `0x140330a4c`. The
  scalar site adds `xmm1`, copied from `1.0` at `0x14032f89f`, at
  `0x140331215`. `q = 0.99 * max(w * inner, ~1e-6) + 0.01 * selected`
  (`0x140330a68` through `0x140330a81`, and `0x140331223` through
  `0x140331233`). `cmovbeq` at `0x14032f8e3` selects the strategy scratch
  `-0x7d50` when `t <= 1`, and the anchor scratch `-0x2a50` otherwise.
  Both scratches store the last slot as `max(1 - sum, 0)` (strategy at
  `0x14032fe6a`, anchor at `0x1403308c4`).
  The bit-log input is `1/(q * float(A))`. `xmm14` is `vcvtsi2ss` of `A`
  at `0x14032f8ad`. The vector lanes take `vrcpps` of `q * float(A)` plus
  one Newton step (`0x140330a85`) and add `-127` (`0x140361340`). The
  scalar lanes take the exact `vdivss` (`0x140331016`) and subtract `127`
  (`0x140361280`). Both then `vmax` with `~1e-12`, and skip the bit-log
  when `q` is not ordered above that constant. When `-0x9298` holds the
  incentive base, the value stored at `0x140330230` overwrites the plain
  dot from `0x1403300a2`. It is `dot(strategy, child + gate * incentive)`.
  The add is `gate[h] * incentive[a]` (`0x1403302f4`, `0x14033037b`,
  `0x1403303d6`) and it runs before the gate test at `0x140330243`, so a
  negative gate still shifts the value. The lock word tested at
  `0x140330236` skips only the strategy store. A locked node with the bit
  set and `t < 6` returns the shifted dot and writes no front. `t >= 6`
  does not enter this body.
  A sum that is not ordered-positive skips the strategy store
  (`jbe` at `0x140331296`) after that scratch is written. The vector
  store writes three groups of four fronts from `-0x53d0`, `-0x53c0`,
  and `-0x53b0`. `(A-1) >> 2` equal to 1 skips the later groups, and
  equal to 2 skips the third. `4 * ((A-1) >> 2) == (A-1)` at
  `0x1403314a6` skips the remainder, so seventeen actions store fronts
  `0..11` and leave `12..15`. `add_line` returns `Too many bet sizes.`
  once a node has 16 children, and a 17th incentive is
  `too many values: a node has at most 16 actions`, so a UPI tree does
  not reach that store. `A > 16` in `0x14031b5a0` also stores nothing
  (`jg` at `0x14031b841`). The v4 updates leave that width on the even
  row. Any other remainder is a tail after that
  hole. `jae` at `0x1403312bc` compares `-0x9310` with
  `4 * ((-0x92f8) - %rdi + %rbx)`. `-0x9310` is `8 * width`
  (`leaq (,%rdi,8)` at `0x14032f8ff`, stored at `0x14032f928`).
  `-0x92f8` is `A * width` (`imulq` at `0x14032f8cb`, stored at
  `0x14032f912`). `%rdi` is still that width (`movzwl` at
  `0x14032f7e6`). `%rbx` is still `(A - 1) * width` (`leal` at
  `0x14032f897`, `imulq` at `0x14032f8b9`). Nothing writes either
  register before the compare, so the distance is `8 * (A - 1) * width`
  and `jae` fires only when `A <= 2`. `A <= 3` leaves at `0x14032fc2e`
  and does not reach `0x1403312bc`. `A == 2` stores front 0 at
  `0x1403325ce` after `cmpw $2` at `0x1403325b8`. `vdivss` at
  `0x1403325c0` is `xmm1 / sum`. `xmm1` is the `1.0` added into the
  scalar inner at `0x140331af6`, and the store multiplies the adjusted
  weight at `-0x53d0`. It is not `adj / sum`. `A == 3` fails the
  same compare at `0x140331612` and stores fronts 0 and 1 from the
  remainder at `0x1403314d5`. `A == 4` and `A == 5` do reach
  `0x1403312bc` after the q loop, and `jae` is not taken. The scalar
  chain at `0x140331662` is not that store.
  It still ends by `cmpl $0xe` at `0x140331967`, then one more store
  and `jmp` at `0x1403319a0`. A non-null mask takes this inline body
  for every action count (`jne` at `0x140331e80`).
  Action `A - 1`
  is rebuilt next visit as `max(1 - sum, 0)`. The mix in `xmm2` starts as
  `6/t` (`0x140361428` divided by `t` at `0x14032f836`). On the
  incentive-clear path `vmovss 0x1403611c0` loads 1.0 into `xmm13` and
  `vmovaps %xmm13, %xmm10` at `0x140331e6d` runs before `jbe` at
  `0x140331e72`. `vmovaps %xmm10, %xmm2` at `0x140331dea` therefore
  sets the mix to 1.0. That copy is ordered `t == 30` (scale `0.24`,
  `0x140361420`). `30.0` is `0x14036142c` (bits `0x41f00000`), compared
  with `t` at `0x140331dcd` (`jb` when ordered `t > 30`). `30.5` is
  `0x140361430` (bits `0x41f40000`), compared at `0x140332100`. `jb` at
  `0x140332110` reaches the mix-1 store for `30 < t < 30.5`
  with scale `0.12` (`0x140361424`). `t >= 30.5` leaves `xmm2` as `6/t`
  and uses scale `0.12`. `t < 30` keeps scale `0.24` and the frozen
  callees, and an `A > 16` node on that side takes `0x14032f872`, which
  reloads scale `0.24` and zeroes `xmm2`. A normal node (side pointer
  null, flag bit 0 clear) passes the mix in `xmm2` to the blend callees.
  For five through sixteen actions the call at `0x140331e55` stores
  `xmm13` at `0x30(%rsp)` and `xmm2` at `0x38(%rsp)`. `0x140190340`
  reads those as `0x40(%rbp)` and `0x48(%rbp)` (`vbroadcastss` at
  `0x1401903f3` and `0x140190402`, `vsubss 0x48(%rbp)` at `0x1401904e3`).
  The two-, three-, and four-action blend calls pass the same `xmm2`
  one slot earlier, and those callees broadcast `0x40(%rbp)` as the mix.
  Mix 1 replaces each stored anchor with `p`. The incentive bit, when
  set, copies 1.0 into `xmm10` at `0x14032f855`. For `t >= 6` that path
  joins the same callee dispatch at `0x140331dad`. The pointer it
  leaves in `-0x9298` (`*(node) + 0x530`) is not an argument of those
  calls. `t < 6` with the bit set falls into the inline body at
  `0x14032f872`. `vcomiss` at `0x14032f860` compares `6/t` (`xmm1`)
  with `1.0`, and `jbe` at `0x14032f86c` is not taken when that
  quotient is ordered above 1. The scalar Newton of this body is
  `vrsqrtss` at `0x140330fb0` (the next two actions are `0x1403310cf`
  and `0x1403311e6`): separate `vmulss` / `vaddss` of `-0.5`
  (`0x1403612e0`) and `-3` (`0x1403612c0`), then `d * (scale * y) + 1`,
  then the exact `vdivss` of `1/(q * float(A))`. It is not an exact
  square root. A normal build leaves the bit clear. `0x1401977f0` writes `1/A` into
  front and anchor actions `0..A-2` and zeroes the running-`x` planes.
  `0x14032a390` is the two-action callee for `t < 30` (scale `0.24`).
  It adds the constant `0.005` (`0x1403613e0`), stores only front action
  0, and leaves the anchor at one half. The fma at `0x14032a5ac` is
  `1 + scale * d * rsqrt(x + 0.01)`. `ymm7` is the copy of the `1.0`
  broadcast at `0x14032a51a`, and `ymm14` is `vbroadcastss 0x38(%rbp)`
  (`0x14032a438`), the scale stored at `0x28(%rsp)` by `0x140332050`. `0x14032a950` runs at `t == 30`
  (mix 1, scale `0.24`) and for `t > 30` (mix 1 while `t < 30.5`, else
  `6/t`, scale `0.12`). It
  adds `0.01 * anchor` and stores `mix * p + (1 - mix) * anchor`. A hand
  whose reach is not ordered-greater than 0 is left unchanged. The
  eighth argument is 0 at the call, so `0x14032adb0` is not taken. The
  vector bodies use raw `vrsqrtps` and `vrcpps` (`0x140361280` is 127)
  and have no `~1e-6` floor. They also have no `q > 0` test before
  `vrcpps`, so a negative `q` is bit-logged, and the sum is inverted
  with `vrcpps` with no ordered-positive skip (`0x14032a5ba` through
  `0x14032a676`, and the three-action copies at `0x140327cf1`,
  `0x140327d74`, `0x140327dfd`, `0x140327e29`). `iterate_v4_large`
  follows that vector shape with an exact reciprocal square root and an
  exact divide. `go` does not call it.
  `0x140327a50` (three actions, `t < 30`, scale `0.24`) stores front
  actions 0 and 1. Its vector body adds `0.01/3` (`0x1403613a0`) and takes
  the bit-log of `(1/3)/q` (`0x1403613c0`). The anchor stays `1/3`.
  `0x140329550` (three actions, `t >= 30`) adds `0.01 * anchor`, stores
  `mix * p + (1 - mix) * anchor` for both stored actions, and uses the
  same `(1/3)/q` bit-log. Its vector body has no Newton step and no
  `~1e-6` floor. The eighth argument is 0, so `0x140329f6b` is not taken.
  `0x140327020` (four actions, `t < 30`) adds `0.0025` (`0x140361360`) and
  takes the bit-log of `(1/4)/q` (`0x140361380`). It stores three front
  actions and leaves the anchor at `1/4`. `0x140328270` (four actions,
  `t >= 30`) adds `0.01 * anchor` and stores the mix blend on the three
  anchor planes. Its vector body is the same raw `vrsqrtps` / `vrcpps`
  shape. Five through sixteen actions split the eight-wide lanes from
  the remainder. `0x14018ccc0` (`0x140331f07`, `t < 30`, scale `0.24`)
  reads the action count with `movzwl 0x30(%rbp)` at `0x14018ccf1` and
  converts it at `0x14018cd2f`. `vdivss` at `0x14018ce61` is `1/A`
  (`xmm2` is `0x1403611c0`). That quotient is broadcast into `ymm5` at
  `0x14018cf66`, after `float(A)` was saved at `0x1a0(%rsp)`
  (`0x14018cf31`). The same `1/A` is stored at `0xbe0` through `0xdc0`
  (`0x14018d4ba` through `0x14018d747`). `ymm4` is `0.01`
  (`vbroadcastss` of `0x140361220`, bits `0x3c23d70a`; the 32-byte slot
  is eight copies). The eight-wide loop at `0x14018db48` adds that
  `0.01` to `x` (`0x14018db7f`), takes raw `vrsqrtps` (`0x14018db92`)
  with no Newton step and no `~1e-6` floor, and forms the addend
  `0.01 * (1/A)` (`0x14018db9b`). `ymm3` at the fma `0x14018dba0` is the
  `1.0` broadcast saved at `0x320(%rsp)` (`0x14018cdb8`) and reloaded at
  `0x14018d481`. `ymm15` is the scale. The call at `0x140331edb` stores
  `0x3e75c28f` at `0x30(%rsp)`, and `vbroadcastss 0x40(%rbp)` at
  `0x14018cd76` reads that slot after `push %rbp`. `movzwl 0x30(%rbp)` is
  the action count stored at `0x20(%rsp)`, and `movzwl 0x38(%rbp)` is the
  width stored at `0x28(%rsp)`. `inner` is
  `1 + scale * d * rsqrt(x + 0.01)`. `q` is
  `0.99 * (w * inner) + addend` (`0x14018dbaa`; `ymm9` is still
  `0x140361240`). `vrcpps` then `vmulps` by `ymm5` (`0x14018dbaf`,
  `0x14018dbb4`) is `(1/A) * rcp(q)`, then `vcvtdq2ps`, with no Newton
  step. The same pair is at `0x14018dc32` and in the peel at
  `0x14018e20a` through `0x14018e238`. The front stores in that ladder
  write `(%r9)` (`0x14018dc9b`). The anchor planes are not that
  destination, so a frozen fill stays `1/A` and the addend stays
  `0.01/A`. The remainder is a different body. `0x14018f1e3` reloads
  `float(A)`. `vmulps` at `0x14018f2e7` and `vrcpps` at `0x14018f2eb`
  are `rcp(q * float(A))` plus one Newton step. The four-lane copy adds
  `0.01` to `x` (`0x14018f59c`), multiplies `0.01` by the anchor
  (`0x14018f5ba`), takes `vrsqrtps` plus one Newton step (`0x14018f5c3`,
  `-0.5` at `0x1403612e0`, `-3` at `0x1403612c0`), and bit-logs
  `rcp(q * float(A))` (`0x14018f60c`). The scalar tail at `0x14018f681`
  stores `x = 0.8 * old + 0.2 * d * d` (`0x14018f6d6`, `0x14018f6e8`),
  takes one `vrsqrtss` Newton step, floors `w * inner` with
  `0x140361300` (`0x14018f735`), and bit-logs the exact `vdivss` of
  `1/(q * float(A))` (`0x14018f749`, `0x14018f76b`) only when `q` is
  ordered above `0x140361320` (`jbe` at `0x14018f747`). The result is
  then `vmaxss` with that constant (`0x14018f79f`). `0x140361320` is
  one dword `0x2b8cbccc` and seven zeros, not eight copies.
  `0x140190340` (`0x140331e55`, `t >= 30`) is the same split.
  `movzwl 0x30(%rbp)` at `0x14019036a` becomes `float(A)`
  (`0x1401903b1`), saved at `0x240(%rsp)` (`0x14019052a`) before `ymm6`
  becomes `1/A` (`0x1401904df`, `0x1401905ef`). `1 - mix` is the
  subtract at `0x1401904e3`. The eight-wide loop adds `0.01`
  (`vmovaps 0x140361220` at `0x1401910b3`, eight copies) and takes raw
  `vrsqrtps` (`0x1401915b4`). `ymm15` at the fma `0x1401915c2` is the
  `1.0` broadcast from `0x140190681`, spilled at `0x140191014` and
  reloaded at `0x14019109a`. `ymm12` is the scale broadcast of `0x40(%rbp)`
  (`0x1401903f3`), spilled at `0x140191002` and reloaded at `0x1401910dc`.
  That fma is `1 + scale * d * rsqrt(x + 0.01)`. The addend at
  `0x1401915bc` is `0.01`
  times the block `memcpy` at `0x140191039` copied from `0xdc0` to
  `0xbc0`, `A * 32` bytes (`0x140190660`). That block is the anchor
  rows. `%rdi` is `*(node) + 4 * width * (2A - 1)` (`0x140190543`).
  The first row is the load at `0x140190a5a`, each next row is `0x20`
  bytes later, and the last is `1 - sum` at `0xdc0 + (A - 1) * 32`
  (`0x140190d50`, `0x140190d6c`). `vrcpps` then `vmulps` by `ymm6`
  (`0x1401915d7`, `0x140191651`, peel `0x140191534`) is `(1/A) * rcp(q)`
  with no Newton step and no `~1e-6` floor. The front store is
  `0x1401916c3`. The anchor store in that same chunk is
  `mix * p + (1 - mix) * anchor` (`0x1401916d8`). `ymm13` is the mix
  broadcast of `0x48(%rbp)` (`0x140190402`), spilled at `0x140190ff9`
  and restored at `0x14019167a`. `ymm14` is `1 - mix`, restored at
  `0x1401910ee`. `r12d` is `A - 1` (`0x1401903bf`) and is not rewritten.
  `cmpl $6` / `jbe 0x140194330` at `0x140192e7a` skips the eight-lane
  remainder when `A <= 7`. For `A >= 8` that remainder (`0x140192e84`)
  reloads `-0.5` and `-3` (`0x1401920d2`, `0x1401920e3`) and bit-logs
  `rcp(q * float(A))` (`0x140193018`) plus one Newton step, with the
  floors `0x140361300` and `0x140361320`. It is not the eight-wide
  loop. `A <= 7` joins the four-wide remainder at `0x140193254` and the
  scalar tail at `0x1401933c7`, whose divide is the exact `vdivss` at
  `0x1401934a9`. The ninth argument is 0 (`movl $0` at `0x140331e1f`),
  so the anchor scratch selected at `0x1401920bf` stays `0x580(%rsp)`.
  `v4l_update_wide` follows the eight-wide order on hands below
  `width & !7`: raw `vrsqrtps` and `(1/A) * vrcpps(q)`, with no floor.
  The hands at and above that index are the remainder. `0x14018f137`
  broadcasts `0x140361340`, `0x140361320`, and `0x140361300`, then
  `cmpl $6, %edx` / `jbe 0x140190321` when `A <= 7` (`edx` is `A - 1`).
  `A >= 8` runs the eight-lane group; `A >> 3 == 1` skips the second
  group (`je` at `0x14018f327`). `r15d == A` (`A` a multiple of 8) skips
  the rest (`je` at `0x14018f4e0`). `(A & 7) - 1 <= 2` skips the four-lane
  group (`jbe` at `0x14018f504`). The scalar tail at `0x14018f681` is
  the same `q`, with `vdivss` of `1 / (q * float(A))` (`0x4d0(%rsp)` is
  `float(A)`, stored at `0x14018cf28`). `t >= 30` repeats that split:
  `jbe` at `0x140192e7e` and `vdivss` at `0x1401934a9`. The wide update
  uses this remainder on those tail hands. The eight-wide loops still
  do not floor. A locked node (flag bit 0) or a
  set bit 7 does not take these callees. On the incentive-clear path,
  `r9` at `0x140331dca` is 1 only when both bits are clear. A clear
  `r9` enters `0x14032f87e` for `t >= 30.5` (`0x140332119`), for
  `t == 30`, and for `30 < t < 30.5` (`0x140331df1`). `6 <= t < 30`
  enters `0x14032f87a`, which forces the mix to 0 and keeps scale
  `0.24` (`0x1403320eb`). `t < 6` takes the same inline body from
  `0x140331e8c`, again with mix 0 and scale `0.24`. At `t == 30` the
  inline entry leaves the mix at 1 and the scale at `0.24`. For
  `30 < t < 30.5` the scale at that entry is `0.12` and the mix is 1.
  `iterate_v4_large` still skips the update on a locked node. The
  prologue copies the parent value from `rcx` into `%rsi`
  (`0x14032b57e`). The acting child loop saves that pointer at
  `0x14032f6d8` and restores it at `0x14032f7c1`. Nothing from
  `0x14032f87e` to `0x14032fbc0` writes `%rsi`, and `movq %rsi,
  -0x9320(%rbp)` there is the destination of the later `vmovss`.
  `%r14` is the child slab allocated at `0x14032f59f` and copied at
  `0x14032f5b8`. A locked node, or a set bit 7, enters that body with
  `-0x9298` zero (`0x140331da2`, `0x140331e98`). `jmp` at
  `0x14032fbc7` runs hand 0 before the bit-0 test. Each hand reloads
  the fronts from `*(node)`, rebuilds the last action as
  `max(1 - sum, 0)` (`0x14032fe6a` through `0x14032fe86`; `xmm1` is
  `1.0` copied from `xmm10` at `0x14032f89f`), dots those weights with
  the child slab, and stores the lane at `0x1403300a2`. `edx` at that
  loop is `A - 1` (`0x14032fb6c`), so `A <= 7` takes the scalar dot at
  `0x140332128` and still reaches the same store. `-0x9298 == 0`
  takes `je` at `0x1403300a8` and reaches `0x14032fbc9`. Bit 0 set
  (`-0x92b0`) increments `%rax` at `0x14032fc07` and stores no front.
  Bit 0 clear and a null `-0x92d0`, or mask byte 0, jump to
  `0x1403323ba`. A nonzero mask byte takes the same next-hand
  increment. `0x1403323ba` is not a named strategy write, so
  `v4l_walk` still updates every unlocked hand and does not read the
  mask. A full lock still skips the store. The clamp is idle on a row
  this update writes: each stored front is non-negative and the fronts
  sum to at most 1. Seventeen or more take the inline body. Re-read of
  `0x1403308ea` through `0x1403315db`: `edx` stays `A - 1` from
  `0x14032fb6c`, and `xmm14` is `float(A)`. `x` is `0.8 * old + 0.2 * d * d`
  (`0x14033097b`; file bytes `0x1403611e0` = `cd cc 4c 3f`, `0x140361200` =
  `cc cc 4c 3e`). The square root is one Newton step on `vrsqrtps` of
  `x + 0.01` with a separate multiply and add (`0x1403309dc` through
  `0x140330a3c`; file bytes `0x1403612e0` = `00 00 00 bf`, `0x1403612c0` =
  `00 00 40 c0`). `q` is `0.99 * max(w * inner, ~1e-6) + 0.01 * selected`
  (`0x140330a50` through `0x140330a85`; `0x140361300` = `bd 37 86 35`).
  `selected` is the front when `t <= 1` (`cmovbeq` at `0x14032f8e3`) and
  the anchor otherwise. An ymm or xmm group bit-logs `2*r - (q*A)*r*r`
  (`0x140330a8a` through `0x140330aa1`) with separate `vmulps` / `vaddps`:
  the integer bits times `2^-23` (`0x140361260` = `00 00 00 34`) plus
  `-127` (`0x140361340` = `00 00 fe c2`), times `ln2/200` (`0x1403612a0` =
  `66 21 63 3b`), plus `1` (`0x1403611c0` = `00 00 80 3f`), times `q`.
  The scalar tail (`0x140330f4b`) uses exact `vdivss` of `1/(q*A)` and
  subtracts `+127` (`0x140361280` = `00 00 fe 42`). `vcomiss` at
  `0x140331292` skips the front store unless the sum is above 0. The
  reciprocal is exact `vdivss` at `0x1403312a3`. `(A-1) >> 2` above 2
  stores fronts `0..11` from `-0x53d0`, `-0x53c0`, and the low half of
  `-0x53b0` (`0x1403312e7`, `0x14033136f`, `0x1403313ff`). The remainder
  starts at `4 * ((A-1) >> 2)` (`0x1403314a6`). It writes one front when
  `A - base == 2`, otherwise two, plus one more when `A - base - 1` is
  odd (`0x1403314c0`, `0x140331525`, `0x14033159b`). Seventeen stores
  `0..11` and leaves `12..15`. Actions past 15 are computed only from
  `A & !7` (`0x140330d6b`). A multiple of eight at or above 24 has no
  adj for that remainder index, and those fronts stay at the fill. The
  anchor blend uses plane `2*A - 1`: `-0x9358` is `r15` (`movw` at
  `0x14032f7cd`) and `-0x93d0` adds that count to `A - 1`.
  `iterate_v4_large` follows this store. [assembly]
  A type byte of 4 is what writes `0x1404d9434` (the street) and
  `0x1404d9430` (bit 5 of `byte[node+0x18]`, as 0 or 1) at
  `0x14032c165` and `0x14032c171`, then calls `0x140018530` with
  `ecx = 0`. A child that is also type 4 does not take that store.
  `je` at `0x14032bb55` goes to `0x14032cab1`, which zeroes `0x14b8`
  bytes at `-0x2a50` and calls `0x14032b550` with the parent value, the
  parent arg2, that zero as arg4, the child as the node, and sixth dword
  0 (`0x14032cae7`). A hiros root is not type 4, so `v4l_walk` does not
  take it.
  When the dword is nonzero and the street byte minus 3 is at most 1,
  `0x140331f18` calls `0x140120bf0` and `0x140122ea0`, then
  `0x140123630` once per child plane and once on the other plane. A
  null table returns to `0x14032f7ff` and the update still runs. A
  hiros root is the first postflop decision, so the dword stays 0 and
  that remap does not run. The same type-4 arm, when the street is not
  5, builds the task `0x140332730`. That task calls `0x140026560`,
  which returns 1 when either card of combo `edx` equals one of the
  first `byte[board+5]` board bytes, and stores 0 into the context
  plane at that combo plus either 0 or `0x52e`. A hiros iteration does
  not enter it. The v4_small walk calls the same test on its
  street-byte-4 arm (`cmpb $4` at `0x140323f10`) and stores 0 at
  `0x140323f68`. That arm is after the type-4 store at `0x140323ec7`.
  `go` does not call `iterate_v4_large`.
  `0x14000c8a0` adds one child into the chance buffer before the
  `1/(48 - street)` scale. Before that scale, `0x14000f250` is called
  with the fourth argument as the source and the second argument as the
  destination (`0x14032b834`). That writes the second argument. It does
  not add a term into the value buffer. The scale multiplies the sum
  `0x14000c8a0` already stored. `.bss` holds `0x1403b3a70` and `0x1403b3c50`
  at zero, so `0x1400b3d20` returns 0. A next-street child with street
  byte 4 is then a plain add of 1,326 floats. The dword that gates the
  suit image is the first int of the 16-byte record at
  `*(parent+8) + 0x52e4 + 16 * suit`, with `suit` from `0x1400ba660` of
  the new board byte (`0x14000c8d5`). A zero there is the return at
  `0x14000d79e`. `collect_missing_cards` writes that record only when
  its `edx` is nonzero (`jne` at `0x140050beb` to `0x140120bf0`). The
  caller at `0x140057dfd` passes bit `0x20` of `[rbp+0x18]`. A clear
  bit does not write the profile. The `0x5338` block is the pool
  allocation `0x1401484d0`, and a fresh slab is `VirtualAlloc` at
  `0x14015e700` (`MEM_COMMIT|MEM_RESERVE`, `PAGE_READWRITE`), so those
  ints start at 0. A next-street child with street byte 5 orders
  `child+0x23` and `child+0x24`, calls `river_slot`, and loads
  `0x140389708` (`0x14000d54e`). A null object faults before the add.
  With the object present and `0x1400b3d20` returning 0 (`je` at
  `0x14000d575`), `k` in `0 .. 1326-start` does
  `dst[int16 at record[start+k]] += src[k]`. That int16 is the combo
  index at record word 0, so each live combo is added once, and the
  same zero-dword test then applies the suit image or skips it.
  `v4l_walk` already sums one value per live combo and then multiplies
  by `1/(48-street)`. The image add is how a build that omitted the
  `-1` suits still counts those runouts. A full set of runouts, which
  is what a clear `0x20` bit builds, does not take it. The six action callees (`0x14032a390`,
  `0x14032a950`, `0x140327a50`, `0x140329550`, `0x140327020`,
  `0x140328270`) enter the scalar Newton body for the whole node only
  when the width word at `[rbp+0x30]` is below 8. Each starts from 7,
  replaces it with `width & ~7` when that is at least 7, and `setle`s
  the width against that bound (`0x14032a471`, `0x14032aad7`,
  `0x140327b39`, `0x1403296be`, `0x14032711f`, `0x1403283d7`). A width
  below 8 is the scalar loop (`0x14032a710`, `0x14032b078`,
  `0x140327e99`, `0x140329b1c`, `0x140327565`, `0x1403289e7`): one
  `vrsqrtss` step with `-3` (`0x1403612c0`) and `-0.5` (`0x1403612e0`),
  then the floors `0x140361300` and `0x140361320`. A multiple of 8
  finishes in the vector body, and the scalar compare sees the index
  already at the width (`jle` at `0x14032a712`, `0x14032b086`,
  `0x140327ea5`, `0x140329b2f`, `0x14032756d`, `0x1403289f6`) and stores
  nothing. Any other width does one more vector pass at offset
  `width - 8` (`0x14032a4c4`, `0x14032ab26`, `0x140327b9c`,
  `0x14032976f`, `0x140327164`, `0x1403284cf`), still raw `vrsqrtps`
  and `vrcpps`, and that same `jle` stores nothing. The pass is masked
  by `vpcmpgtd` of the dwords `0,1,2,3,4,5,6,7` at `0x1403611a0` against
  `(~width) & 7` (`0x14032a45e` and the same compare in the other five
  callees). Lane `k` of that window is written only when
  `k >= 8 - (width & 7)`, which is the part the main loop did not cover.
  A river width of 1081 is that masked pass. `v4l_update` stays one
  store per hand.
  When the chance street byte equals `0x1404d9434` (`je` at
  `0x14032b617`), `0x140198650` walks each child into a private
  `0x14b8` slice (`imulq $0x14b8` at `0x14032c28e`), `0x14000c8a0`
  adds those slices, and `jmp 0x14032b830` applies the same
  `0x14000f250` plus `1/(48 - street)`. The worker's own sixth dword
  is 0. A hiros root leaves `0x1404d9434` at 0, so the street byte is
  not equal and the serial add stands. On that serial arm, a child
  street one above the parent (`je` at `0x14000d7f9`) calls
  `0x1400b3d20`. Both streets at most 4 and a null return take
  `je` at `0x14000da87` and return the parent reach from
  `0x14000dde1` with no store. `.bss` makes that return 0, so a flop
  or turn child is walked with the parent reach and `deal` still
  drops the dealt card. The street-3/4 record fill in `0x1400083e0`
  stores word 0 at `+2` when either card equals one of the four board
  bytes compared at `0x140008cc2` (`jne` at `0x140008d0c`, `je` at
  `0x140008d11`). Otherwise `+2` is 1 only when the dword at
  `(%rsi,%rdx,4)` is nonzero (`setne` at `0x140008d1c`). `0x14000f250`
  keeps a record only when that word equals 1 (`cmpw $1` at
  `0x14000f316`). A board-blocked combo therefore adds nothing on the
  fresh-image flop or turn, which is the same contribution as zeroing
  that lane after the child. Street 5 of `0x14000d7d0` still indexes
  `0x140389708` before its null test, so a fresh image faults before
  a river reach is built. On a one-apart child whose street byte is 5
  it orders child board bytes `+3` and `+4`, calls `river_slot`
  (`0x14000de1b`), and the null object faults on `movslq` at
  `0x14000de2e`. With the object and `0x1400b3d20` returning 0 (`je` at
  `0x14000de44`), `k` in `0 .. 1326-start` stores
  `out[k] = parent_reach[int16 at record[start+k]]` (`vmovss` at
  `0x14000e0f4` and `0x14000e0f9`) and the function returns the out
  pointer (`movq %rsi, %rax` at `0x14000da0a`). A nonzero pointer stores
  `out[k] = parent_reach[combo] * row[combo] * scalar` (`vmulss` at
  `0x14000de72`, scalar at `0x3c(%rsp)`). `start > 1325` (`cmpl $0x52d`
  / `jg` at `0x14000e0e0`) returns the out buffer with no stores. A
  parent street of 5 that is not one-apart stores
  `out[combo] = reach[k]` (`vmovss` at `0x14000d882`) and returns the
  same out pointer. The value add, once that object exists, is
  the one-combo scatter above. `deal` is unchanged.
  The chance worker's `KUBA ALG SHOULD GO DIFFERENT ROUTE` exit is the
  street-byte-≤-2 path, and postflop v4 does not call it. The acting-player smoother
  is the street-byte-≤-2 decision arm; its 169-float scratch and the postflop width
  still disagree, so that smoother stays out of `go`. [assembly]
- `show_locked_combos` (`0x14035d98b`) is the `strcmp` at `0x1400fdcc9`.
  A null `0x14033d828` jumps to `0x1400f305a`. One token is read. A null
  token jumps to `0x1400f2b07` (`incorrect or missing argument`,
  `0x14035e266`). Further tokens are not read. The copied dword at
  offset `0x200` equal to `-1` jumps to `0x1400f695c`. A null node, or
  a type byte above 1, jumps to `0x1400f7c16`. There is no running
  test in this prefix. `0x1400bf8d0` (`ret` `0x1400bf92e` and
  `0x1400bf938`) returns 0 when `0x1401e6740` returns 0. That load is
  the dword at `0x14053a7fc`, which is `.bss` and zero in the image.
  It also returns 0 when `0x14033d828` is not `0x140479890`. A built
  tree takes the zero return. The null arm at `0x1400fdff5` calls
  `0x1400c1bc0` and jumps to `cmpl $1, %eax` at `0x1400fde05`.
  `0x1400c1bc0` (`ret` `0x1400c1beb`, `0x1400c1bf5`, `0x1400c1c02`,
  `0x1400c1c59`, and `0x1400c1c62`; next function `0x1400c1c70`)
  returns 1 when bit 0 of `+0x18` is set. Bit 7 clear returns 0.
  Bit 7 set returns 2 when `+8` is non-null and 0 otherwise. The arm
  that calls `0x1401e6790` runs only when `current_tree` equals
  `0x140479890`, which a built node does not. Mode 0 prints `%d `
  (`0x14035bedd`) of 0, `0x52e` times, then one newline, and jumps to
  `0x1400f26f1` with no `ok!`. Mode 1 (`0x1400fdf79`) calls
  `0x140139790` with the root, `r8d = 1`, and the path node's `+0x20`,
  then stores 1 where `buffer[type * 0x14b8 + lane]` is above 0 or
  NaN. `0x1401e9590` prints those 1326 dwords in order when
  `0x140345fe8` is 0, then a newline, and `0x1400fde31` prints a
  second newline. `lock_node` sets bit 0, so a locked decision is
  mode 1. The root width is 1081 on five cards and 1326 otherwise,
  and only that prefix of the build-time range is copied. Mode 2
  stays unread at the pair slots. The command is installed for mode 0
  and mode 1. It is not in help: that line was not read. [assembly]
- `0x14007fea0` non-acting arm (`0x14007ffce`, type byte not equal to
  the sixth dword). A street byte equal to the seventh argument jumps
  to `0x140081abd` and calls `0x1402cef10`; that call was not entered.
  A child count of 0 (`0x140081a1f`) restores `rsp` and jumps to the
  epilogue at `0x140080fcf` (`ret` `0x140081011`) with no store.
  Otherwise `0x14013b4f0` has filled the buffer at `rsp+0x50` (`r13`).
  `r15` is the fifth argument. For action `s` (`esi`, from 0) each
  lane of the temp at `rbp-0x1570` is `fifth[lane] * strategy[s][lane]`
  (`vmulps` at `0x1400801c9`, `vmulss` at `0x140080394`). The child
  call at `0x140080437` passes that temp as the fifth argument, the
  sixth and seventh dwords unchanged, and 0 as the eighth. Action 0
  (`je` `0x140081a38`) copies `width` floats from the child temps at
  `rbp-0x53b0`, `rbp-0x3ef0`, and `rbp-0x2a30` onto the three incoming
  buffers (`memcpy` at `0x140081a5e`, `0x140081a79`, `0x140081a90`).
  A child count of at most 1 then takes the same empty epilogue. A
  later action adds the child-first temp onto the first buffer
  (`vaddps` at `0x1400804db`). The rest of that add, and the second
  and third buffers, were not read. Not installed. [assembly]
- `0x14007fea0` later non-acting action, continued from `0x1400804db`.
  The second buffer at `-0x5408(%rbp)` is added from the child temp at
  `-0x3ef0(%rbp)` (`vaddps` at `0x140080855`). The third buffer (`r12`)
  is added from the child temp at `-0x2a30(%rbp)` (`vaddps` at
  `0x140080bb5`, store `vmovups %xmm8, (%r12)` at `0x140080bc4`, scalar
  `vaddss` at `0x140080e40`, `0x140080e5b`, and `0x140080e7b`). Then
  `movzwl 0x28(%rdi), %r9d`, `addq $1, %rsi`, `addq $0x52e, %rbx`,
  `cmpl %esi, %r9d`, and `jg 0x14008000f` at `0x140080e9e`. The fall
  through is `jmp 0x140081a1f` at `0x140080ea7`. Action 0 saves the
  width with `movl %r9d, -0x5410(%rbp)` at `0x140081a50` before the
  three copies, reloads it with `movl -0x5410(%rbp), %r9d` at
  `0x140081a9a`, and on a child count above 1 does `jmp 0x140080020`
  at `0x140081ab8`. The chance arm zeros the buffers, and a street
  byte equal to the seventh argument jumps to `0x140081de5` (not
  entered). Otherwise each child calls `0x14000d7d0` at `0x14008111f`,
  `0x14007fea0` at `0x14008115f` with eighth dword 0, then
  `0x14000c8a0` at `0x14008117a` and `0x140081199`. The loop is
  `jg 0x1400810cc` at `0x1400811a7`. `0x14000f250` at `0x1400811c7`
  refills the third buffer from the incoming fifth argument. The
  scale is `vdivss` at `0x1400811f8`: `1.0` (`0x14035918c`) divided by
  `48.0` (`0x140359188`) minus the street byte. `calc_results` prints
  the five `%.3f` lines from this walk. A locked decision mixes the
  second buffer by the average strategy; an unlocked one takes the
  max. `calc_ev` prints two lines of 1326 `%.9g` tokens from the first
  and third buffers. A zero or NaN reach lane of the first line is
  multiplied by +inf. A combo with no built row prints `nan` and `0`.
  The four floats at `[node+8]+0x2c` are not stored. [assembly]
- Equal-street forks of `0x14007fea0` run the same child walk as the serial path. `0x140081094` loads `r9` from the child count at `[r12+0x28]`, then the street byte at `+0x25` is compared with the saved seventh at `-0x5400(%rbp)`. Equal jumps to `0x140081de5`. A saved seventh of 0 is replaced with that street byte at `0x140080f3a` before the compare. Both chance allocations are `child_count * 0x52e * 4`. The arm calls `0x1402cf960` with no arguments, then one `0x1402cef10` per child (`rcx` `0x140087ba0`, `rdx` `rbp-0x1570`, `r9` `0x30`, align 8 at `[rsp+0x20]`, if_clause 1 at `[rsp+0x28]`, the other four stack slots 0). The task is 16 bytes at `+0`, the two allocations at `+0x10`, a dword at `+0x20`, a dword at `+0x24`, and the child index at `+0x28`. Then `0x1402cdb50` and `GOMP_taskgroup_end` (`0x1402cf9e0`). A child count of 0 skips the tasks and the add. The join calls `0x14000c8a0` once per buffer per child, frees both planes, and jumps to `0x1400811ba` (the same refill and the same `vdivss`). Worker `0x140087ba0` (`ret` `0x140087c71`) calls `0x14000d7d0` and `0x14007fea0` with eighth dword 0. The action arm `0x140081abd` memsets three parent buffers of `width * 4` bytes when the width is nonzero and the buffers do not overlap. Overlap jumps to `0x140087248` (not entered). Width 0 skips the memset. All three allocations are `child_count * 0x52e * 4`. One `0x1402cef10` per child (`rcx` `0x1400876c0`, `r9` `0x40`, the same align and if_clause). The task is 16 bytes at `+0`, three allocations at `+0x10`, `+0x18`, and `+0x20`, the strategy pointer at `+0x28`, dwords at `+0x30` and `+0x34`, and the child index at `+0x38`. Worker `0x1400876c0` (`ret` `0x140087b3e`) multiplies `(task+8)` by the row at `task+0x28 + index * 0x14b8` (`vmulps` at `0x1400877cd`), the same product as `0x1400801c9`, then calls `0x14007fea0` with eighth 0. Width 0 skips that product. The join adds when the width is nonzero (`vaddps` at `0x140082557`, first store `0x14008265c`). The rest of that peel was not line-traced. Three frees, then `jmp 0x140081a1f`. The values already installed match this walk. `0x1402cf960`, `0x1402cef10`, and `0x1402cdb50` are not named. [assembly]
- `set_strategy` (`0x1400fe00c`) is installed and stays out of help. A null tree jumps to `0x1400f305a`. `0x1400c1b50` returns 0 unless the tree pointer equals `0x140479890` (`cmpq` at `0x1400c1b5c`); a built tree takes that 0 (`je` `0x1400fe2b4`) and rejoins at `0x1400fe089` with `edi` still 0. `testl %edi` at `0x1400fe653` then jumps to `0x1400fe7ca`, which calls `0x140139180` with the rows at `rbp-0x50070`. On `auto` that is `0x14017f350`. The nonzero-`edi` arm is not stored. A null token jumps to `0x1400f30c7`. A null node or a type byte above 1 jumps to `0x1400f7c16` (`incorrect node`, `0x14035e2f0`). The parse loop is `child_count * 0x52e` calls of `0x1400c0990`. A zero return jumps to `0x1400fe36f` and then `0x1400f2b07`. Tokens past that count are not read. `0x14000b550` at `0x1400fe368` takes `rcx` = `rbp-0x64bf0+rsi`, `rdx` = `rbp-0x50070+rsi`, and `r8` = `rbp-0x928b0` holding the dword at `node+0x20` and the word at `node+0x24`. Street byte `r8+5` of 3 or 4 copies `0x14b8` bytes in order (`ret` `0x14000b776`; overlap `ret` `0x14000ba4d` is that same copy). Streets 1 and 2 return at `0x14000b995` with no store. A street above 5 returns at `0x14000b994` with no store. Street 5 calls `river_slot` (`0x14001ff40`, `ret` `0x14001ff5c`), loads `0x140389708`, and stores `dest[k] = src[int16]` for `k` in `0 .. 1326-start-1` (`ret` `0x14000b992`). `start` above 1325 stores nothing. Street 0 jumps to `0x1400b77a0` (`ret` `0x1400b7ae9`): zero `0x2a4` bytes, add one `0x14b8` source row into `dest[class[i]]` through `*(0x140370020)`, then divide the 169 floats by the int32 counts at `*(0x140370010)`. `0x1400b7af0` (`ret` `0x1400b7c76`) is not that jump. The buffer at `rbp-0x50070` is what `0x140139180` stores. Show of a street-5 node scatters it back through `0x14000e3b0`. The stored probabilities are the halfword round-trip: the omitted action is the strict running maximum, another action is 0 when `p <= 0` or unordered, 65535 when `p >= 0.5`, otherwise `trunc(sqrt(2p) * 65535 + 0.5)`, and the expand is `0.5 * (C * word)^2` with `C` at `0x140360d20`. The omitted slot is `max(0, 1 - sum)`. hiros writes that into `strat_sum` for every compact hand. Street 5's gather and the show scatter are inverses, so a live combo whose index is at least 1081 is that same round-trip. A blocked combo is not a hand. Fewer than two actions does not store. A zero ushort from `0x1400c21a0` (`je` `0x1400fe81e`) skips `0x14017caa0`. That body calls `0x14016f300` on a nonzero mask and was not line-reduced. The `orq $0x8` at `0x1400fe803` is not stored. [assembly]
- `set_equal_strats` (`0x1400fe1d8`) is installed for a built `auto` or `v4_small` tree and stays out of help. `strcmp` of `0x14035d9b9` is zero, then `cmpl $1, 0x14033d824` jumps to `0x1400f27db` before the tree is loaded. A null `0x14033d828` jumps to `0x1400f305a`. Nonzero `0x14003ad80` jumps to `0x1400f361c`. No token is read. `0x140029d90` is called with both arguments the tree. A type-4 root does not call `0x140141b90` on itself. The dword at `*(0x1403700b0)` is `0x54c0a0` in this image, so a chance street byte never matches and `0x140029620` walks every child in serial. A type of 0 or 1 calls `0x140141b90`. Bit 15 of `+0x18` jumps to `0x140141050`, bit 30 to `0x1401977f0`, bit 31 to `0x140186200`, and none of those to `0x14013df40`. Bit 30 is installed from `0x1401977f0`. `pio_cfr` `0x140141050` and `original_pio` `0x14013df40` store `1/n` on an unlocked flop or turn, and on a river whose `0x1400295e0` return is 0. A nonzero return stores the river mask blend. Street 0 is not stored. A `pio_cfr` lock leaves the row. A `pio_cfr` combo mask writes the regret rewrite and `1/n` where the byte is 0. An `original_pio` lock leaves the row. An `original_pio` combo mask writes `1/n` where the byte is 0. `v4_small` writes the halfword where the byte is 0. `original_pio` bit `0x2000` packs those fronts through `0x140131370`. A `pio_cfr` bit `0x2000` packs those same `1/n` fronts through `0x14014a630` on the set arm of `0x140131f70`. `0x140186200` returns with no strategy store when the child count is at most 1 (`jle` `0x1401864d3`). Bit 0 set returns at `0x1401864b0` after a tail `memset` that starts at dword index `((n + 1) & ~1) + 2 * ((width + 3) >> 2)`, past the halfwords. Bit 7 clear and a zero ushort at `(node+8)+0x52e`, or a null `node+8`, join `0x1401862b6`. That arm stores selector byte 0 and the u16 of `1/actions`: `0xffff` when `1/actions >= 0.5` (`jae` `0x1401862d7`, constant `0.5` at `0x140360ce0`), otherwise `trunc(sqrt(2/actions) * 65535 + 0.5)` (`0x140360d50`, addend `0x140360ce0`). A null mask (`xorl %edi` at `0x1401862a2`) writes every lane `0 .. width - 1` (`cmpl %r10d, %ebx` / `jg` at `0x140186610`). On a river that lane is the strength position, so a live combo whose index is past 1080 is still written. The loop index is that lane, not the combo index. A set bit 7 with the ushort at `(node+8)+0x52e` equal to 0 takes the per-byte loop. `cmpb $0` / `je` at `0x14018633f` writes when the byte is 0 and skips a nonzero byte. The fresh `0x574` block from `0x1401484d0` is zero (`0x14015e700`, then `movl $0, (%rax)`), and kind 3 or 4 of `0x14000ba50` copies bytes `0..0x52d` and does not write that ushort, so the ushort stays 0. `0x1401707b0` is not this path. hiros writes the decoded row into `strat_sum` and, when the packed row exists, into both `v4` copies. `bf` is not cleared. After the walk, `movq %rsi, (%r10)` stores 0 at `*(tree+8)`, `orq $0x40` sets bit 6 of `tree+0x18`, and `0x14002f240` clears bit 23 and then bit 3. Those flag stores are not kept. `reply_ok` is `0x1401e9020`. [assembly]
- `0x1401977f0` is the `v4_large` fill, installed, and it stays out of help. Child count at `+0x28` `<= 1` jumps to the epilogue at `0x140197aa2` with no store (`jle` at `0x140197810`). Otherwise `memset` (`0x1403088b8`, value 0) starts at payload `+ (n - 1) * width * 4` for `n * width * 4` bytes, which is rows `n - 1 .. 2n - 2`. Bit 0 then returns, so a lock keeps the front and the anchor. Width 0 returns after that clear. Bit 7 clear, or a null `node+8`, writes f32 `1/n` into every lane below the width. `1.0` is `0x1403611c0` (`00 00 80 3f`) and `n` is the child count (`vdivss` at `0x140197ac5`). The outer count is `n - 1` (`leal -1(%r15)` stored at `0x38(%rsp)`, compare at `0x140197fc6`). Each lane is stored at payload index `lane + k * width` and at that index plus `n * width`, which is row `2n - 1 + k`. A set bit 7 with a non-null `node+8` does those two stores only when the mask byte is 0 (`cmpb $0` / `jne` at `0x1401978ea`). The cold tail at `0x140197ab3` is this function: the bit-7-clear `je` at `0x140197867` targets it, and `ret` is at `0x140197ab2`. hiros writes that `1/n` into the front, the anchor, and every `strat_sum` action of every live lane, and it zeros `x` even on a lock and on a nonzero mask byte. On a river the lane is the strength position, so a live combo whose index is past 1080 is still a lane. A blocked combo is not a lane. The cold tail (`je` at `0x140197867`, inner bound the width, outer `cmpl` at `0x140197fc6` against `n - 1`, `ret` via `0x140197e5e`) has no combo-index test. A missing row for two through sixteen actions is allocated with the same fresh fill. Seventeen or more actions have no planes. [assembly]
- `0x140141050` is the `pio_cfr` fill. It is installed for an unlocked flop or turn, including bit `0x2000`, and it stays out of help. Child count `== 1` jumps to `0x140141596` and stores nothing. The source rows are `1/n` (`vdivss` into `xmm1`). Bit 14 (`flags & 0x4000`) skips the street test. Bit 14 clear and street byte 5 jump to `0x140141878`. Street byte 0 jumps to `0x140141598`. Both call `0x1400295e0`. The zero return is the uniform `1/n` store. The mask return is installed: a zero counter stores `1/(n-1)` on rows `0 .. n-2` and `+0` on the last source row, and a nonzero counter stores `1/n` on every source row. `0x140131f70` scales that source. The winner stays 0. A zero counter writes the numerator into regret rows `0 .. n-2` and `0` into the last. A nonzero counter writes the numerator into every regret row. The unscaled fronts are the strategy. A zero mask byte takes this pack. A nonzero mask byte keeps the stored row. The mask index is the strength position of the kind-5 array. Kind 5 stores that position and replies ok. Streets 1 through 4 fall through at `0x140141332`. Width 0 jumps to `0x14014185b` and does not store. `0x14013ed70` and `0x14013f8a0` return immediately when bits 0 and 7 are both clear (`testb $-0x7f`), so an unlocked node without a combo mask does not take those bodies. `0x140133fa0` returns `*(node) + n * width * 4` (`imull` of the child count and the width, `leaq (%rcx,%rax,4)`). The acting update loads that pointer as the strategy (`movq %rax, %r9` at `0x1400a1c38`, restored at `0x1400a1d4d`) and stores the first regret at `*(node)` (`movq (%rbx), %r14` at `0x1400a2d2b`, `vmovups %xmm5, (%r14)` at `0x1400a2ea2`). The clear arm of `0x140131f70` therefore writes the old first-row lane, or `1` when that lane is not `> 0`, into regret rows `0 .. n - 1`, and writes `1/n` into strategy rows `n .. 2n - 2`. `0x1401410fa` calls `0x14013ed70` before the `1/n` fill. `testb $-0x7f` / `je` returns when bits 0 and 7 are both clear. Otherwise it copies `count` packed regret rows at stride `width * 4`, then, when bit `0x2000` is clear, `count - 1` strategy rows. Bit `0x2000` jumps to `0x14013f893` and is not this store. `0x14014153a` then calls `0x140131f70`, and `0x140141545` calls `0x14013f8a0`. Bit 0 is tested first (`testb $1` / `je 0x1401402e8`). The taken arm copies that snapshot back over the node, so a lock, including a lock plus a mask, leaves regrets and strategy. Bit 0 clear and bit 7 set enter `0x1401402e8`. The wide blend at `0x1401404a0` is `vblendvps %xmm7, %xmm11, %xmm4, %xmm7` with `xmm7` from `vpcmpeqb` of a zeroed register, `xmm4` the node lane already written by `0x140131f70`, and `xmm11` the snapshot. A zero byte keeps the node. A nonzero byte restores the snapshot. The scalar tail `cmpb $0` / `jne` at `0x140140b40` is the same polarity, and the strategy-row loop at `0x1401408c0` is the same. `testb $0x20, -0xef(%rbp)` at `0x140140850` is bit `0x2000` and jumps to `0x140140bfb`. That arm calls `0x140134080` into the buffer at `rsp+0x20`, copies a snapshot float over a lane whose mask byte is nonzero, and packs rows `0 .. count-2` through `0x14014a630`. An unlocked node with bits 0 and 7 clear does not take it. The `1/n` source is the `rbx` fill at `0x140141370`: `count` rows, `width` lanes, from the `vdivss` at `0x140141140` (`ymm2`). `0x14014153a` calls `0x140131f70` with that buffer. The set arm (`andl $0x2000` at `0x140131f97`) sees equal source rows, so the winner stays 0 and every regret row becomes action 0's old lane, or `1` when that lane is not `> 0`. Rows `0 .. count-2` of the unscaled `1/n` are packed by `0x14014a630` at `*(node) + 2 * (align16(2 * count * width) + row * width + lane)`. `0x140134080` reads that address. hiros stores the expansion in `strat_sum` and the last action as `max(0, 1 - sum)`. A lock still restores the snapshot. Street 0 stores nothing. The river mask fill calls `0x140014aa0` after `build_tree` has published `0x140389708`. A zero counter stores `1/(n-1)` on source rows `0 .. n-2` and `+0` on the last. A nonzero counter stores `1/n` on every source row, including the last. `0x140131f70` then scales that source. The winner stays 0 because the first `n-1` rows are equal and at least the last row. A zero counter writes the numerator into regret rows `0 .. n-2` and `0` into the last regret. A nonzero counter writes the numerator into every regret row. The numerator is action 0's old lane, or `1` when that lane is not `> 0`. Rows `0 .. n-2` of the unscaled source are the strategy fronts. A zero mask byte takes this pack. A nonzero mask byte keeps the stored row. The mask byte is read at the strength position, not at the combo index. A hand whose combo index is past 1080 is still written on this arm. Kind 5 stores the user's byte at that strength position and replies ok. [assembly]
- `0x14013df40` is the flag-0 fill. It is installed for an unlocked flop or turn, including bit `0x2000`, and it stays out of help. `1.0` at `0x14035fd98` is `00 00 80 3f`. The quotient is that constant divided by the child count (`vdivss` at `0x14013e09e`). Bit 14 set enters the fill at `0x14013e050`. A built tree does not set that bit. Bit 14 clear and street byte 5 with a count above 1 jump to `0x14013e80d`. The zero return of `0x1400295e0` is the same `1/n` store. The mask return is the flag-0 blend: a zero counter stores `1/(n-1)` on actions `0 .. n-2`, a nonzero counter stores `1/n`, and the last action is the residual. Regrets stay. The mask byte is read at the strength position. A hand whose combo index is past 1080 is still written. Street byte 0 jumps to `0x14013e4dd` and is not installed. Streets 1 through 4 write `1/n` into `count - 1` rows of `width` lanes. The loop test is `cmpl %r12d, %r8d` / `jl` at `0x14013e26c`, and `r12d` is `count - 1`. `r9d` is the width (`movzwl 0x2a(%rbx)` at `0x14013e05b`). The row stride is `0x52e` (`imulq` at `0x14013e224`, `addq` at `0x14013e25b`). The store index is `row * 1326 + lane` for `lane` below that width, so a combo index at or past the width is not a lane on this arm. Bit `0x20` of byte `+0x19` (`testb` at `0x14013e27d`) calls `0x140131370` with `rcx = *(node)`, `edx` the child count stored at `-0x1540(%rbp)`, `r9` the `1/n` stack, and `r8` the width. A uniform front is at most `0.5`, so the pack is `x * 65536` then `vcvtps2ph $0`. Row `count - 1` is not packed. hiros stores the expanded front and rebuilds the last action as `max(0, 1 - sum)`. The `pio_cfr` bit `0x2000` arm is not this call. Type 0 or 1, count above 1, and a nonzero width copy each row into `*(node)` at stride `width` (`0x140308b38` at `0x14013e34c`, while the index is below `count - 1`). `andl $0x81` / `jne` at `0x14013dfda` calls `0x14013b4f0` into the buffer at `-0x1538(%rbp)` before the `1/n` fill, so that buffer is the old row. The memcpy at `0x14013e34c` then writes the new `1/n` into `*(node)`. `0x14013d6e0` returns at `0x14013d788` when `testb $0x81, %al` is zero, and the payload stays `1/n`. Bit 0 calls `0x140139180`, which copies that saved row back, so a lock leaves the node unchanged. Bit 7, only when bit 0 is clear, reloads the payload and keeps a lane whose mask byte is 0. A nonzero byte copies the saved float. hiros writes `1/n` into the first `n - 1` actions of `strat_sum` where the combo byte is 0, stores the last action as `1 - sum` on those hands, and leaves a locked row and a nonzero mask byte unchanged. Bit `0x2000` then replaces each stored front with the float16 expansion and rebuilds the last action as `max(0, 1 - sum)`. Street 0 stays as it was. The river mask blend is installed. [assembly]
- `combo_lock_node` (`0x14035d97b`) is installed, including a dealt card under suit isomorphism, and stays out of help. `strcmp` at `0x1400fd8d8` is zero. A null `0x14033d828` jumps to `0x1400f305a` before `0x1400c1b50`. That callee returns 0 on a built tree (`je` `0x1400fdc92`). Zero from `0x14003af00` is the incomplete tree at `0x1400f306e`. Nonzero from `0x14003ad80` is the compressed tree at `0x1400f361c`. Zero rejoins `cmpl $1, 0x14033d824` (`je` `0x1400f27db`) before any token. A null token jumps to `0x1400f30c7`. The dword at copy offset `0x200` equal to `-1` jumps to `0x1400f695c`. A null node or a type byte above 1 jumps to `0x1400f7c16`. The loop reads `0x52e` tokens through `0x1400bed90` (`%lld` at `0x14035986e`, max `0xff`). A zero return jumps to `0x1400f30c7`. The low byte is stored. Tokens past `0x52e` are not read. `r15d` stays 0, so the flag split is `0x1400fde40`. `edi` starts as that last success (1) and is cleared when a lane below the width has a float above 0, or a NaN, and a zero mask byte (`vcomiss` / `setne` / `andl` at `0x1400fdc08`). A covered node clears bit 7 and sets bit 0 (`andb $0x7f` / `orq $1` at `0x1400fde53`). An uncovered node allocates `0x574` bytes at `+0x8` when that pointer is null, calls `0x14000ba50`, clears bit 0, and sets bit 7 (`andq $-2` / `orb $0x80`). Both join `reply_ok`. Offsets `0x204` and `0x208` stay 0 when the path deals no card, so `0x140120f40`, `0x140120f70`, and `0x140121540` are the ordered copies, and kind 3 or 4 of `0x14000ba50` writes those low bytes. hiros stores that on a flop or turn decision and leaves `strat_sum` alone. Kind 5 stores `dest[k] = src[combo at live strength k]` for `k` below `1326 - start` and replies ok. A covered river still sets bit 0 and clears the mask. A dealt card stores `0x140120e90` at `0x204 + 4 * (street - 3)`. The rows that selector names were read, and the flop and turn store is installed. See the suit-row bullet. `0x14013ed30` zeros its second argument, passes a null mask when bit 0 is set and `node+8` otherwise, and tail-jumps to `0x140185e90` when bit 31 is set. That body copies halfwords inside `*(node)` for a nonzero mask byte and skips a zero byte. The packed offsets are not the separate `v4` vectors, so the copy is not installed. `0x1400505d0` returns 0 unless the root is type 4. The `orq $8` on the tree flags is not kept. `show_locked_combos` mode 2 (`0x1400c1bc0` returns 2 when bit 0 is clear, bit 7 is set, and `+8` is non-null) prints those bytes as `%d ` and two newlines. Bit 0 still returns 1 and prints the range. [assembly]
- Suit rows `0x140346140` and `0x140346700` are in `.data` (RVA `0x335000`, raw `0x333e00`, file delta `0x1200`). The `.rdata` delta `0x1a00` reads the wrong bytes. `0x140346140` is file `0x344f40`: seven rows of 52 int32s. Row 0 is the identity. Rows 1 through 6 swap one edge-suit pair, `(0,1)`, `(0,2)`, `(0,3)`, `(1,2)`, `(1,3)`, `(2,3)`, and all 52 entries match that swap. The next 52 ints are not a row (48 distinct values, minimum 0, maximum 47). `0x140346700` is file `0x345500`: seven rows of 1326 int32s at stride `0x14b8`. Row `r` is the combo image of card row `r` on both edge ids, and all 1326 entries match. Each of those seven rows is an involution. The next 1326 ints are not a permutation. `0x140339140` and `0x140337c80` are the lower and higher edge ids in show order, with 0 mismatches. Combo 0 is edge `(50, 51)`. `0x140122380` returns at `0x14012244e`, `0x140122619`, and `0x1401226ae`. A null `r8` copies `0x52e` bytes from `rdx` to `rcx`: the scalar loop at `0x14012261a` runs when `(rcx - 1) - rdx` is at most `0x1e`, and every other distance copies `0x520` bytes with `vmovdqu` plus the tail through `0x52d`. A non-null `r8` writes `dest[int32(r8[i])] = src[i]` and is not installed. `0x1401226b0` is the next function. The call at `0x1400fdb01` takes `rsi = qword[0x140345fe8] + 0x14b8`, and `cmoveq` at `0x1400fdaf3` forces `rsi` to 0 when that qword is 0. The file qword is 0, so the user's 1326 bytes are the source `0x140121540` scatters. The card arm at `0x14002fff2` runs when tree flag bit `0x20` is set and the chance street byte is nonzero. A `?` whose next byte is 0 stores nothing (`je` `0x14002fc1d`). Otherwise the two bytes are `strchr` (`0x140308b48`) against `AKQJT98765432` at `rsp+0x82` and `shdc` at `rsp+0x7d`. A miss memsets the `0x210` record and stores `-1` at offset `0x200` (`incorrect path`). Street byte 4 and a positive dword at record `0x204` replace the edge id through `0x140120ef0` with `r8d = 4` and the card row at `0x140346140` (`jle` `0x1400300d3` skips that call). `0x140120eb0` rewrites the suit when the profile dword for that suit is `-1`. The rewritten rank and suit are stored over the token before the child match. The `-1` test at `0x14003015f` uses the suit after the street-4 remap and before the rewrite. On that arm `0x140120e90` is stored at `0x294(%rsp) + 4 * (street_byte - 3)`, which is record `0x204` for street 3 and `0x208` for street 4. `0x140120f40` swaps those two dwords when the second is nonzero, and the store's `0x140121540` then sees the swapped pair. A flop or turn path leaves the second dword 0, so street byte 4 scatters by the first dword only: `dest[row[i]] = src[i]`. Show mode 2 passes the raw pair to `0x140121540` (`r8` at record `0x204`, `r9d` the street byte at `0x20c`) and prints the resulting bytes. One row applied twice is the user's bytes. Kind 5 stores the strength-order bytes. The order inside an equal-key run is the partition of `0x1400057a0` (`river_live_order`, test `river_partition_orders_equal_keys`). The null write at token byte 2 (`0x14003013e`) is not installed. `0x140185e90` stays unmapped onto `v4`. The command stays out of help. The class ids at `0x140335300` match the corrected sentence in the `build_preflop_tree` paragraph: a 1 selects `w * w + 2 * b`. [assembly]
- `0x140345fe8` is the display-isomorphism object. The allocator name at `0x140359ccc` is `display isomorphism`. The only calls of `0x1400c3760` are `0x1400f30e9` and `0x1400f0445`. `set_display_iso` matches `0x14035bf01` at `0x1400f2e52`. A null tree jumps to `0x1400f305a`. Zero tokens jump to `0x1400f30c7`. A fifth token (`rbx == 4`) jumps to `0x1400f2b6f`. `sh sd sc hd hc dc` (`0x14035bf15` through `0x14035bf24`) store 1, 2, 3, 4, 5, and 6 at `rbp-0x64bf0`. Any other token jumps to `0x1400f30c7`. A non-empty list calls `0x1400c3760` with that buffer and that count. A zero return copies the ints to `*(tree+8)+0x14` and the count to `*(tree+8)+0x24`, then calls `0x1400c19f0` with `ecx = 1`. That callee (`ret` `0x1400c1a23` and `0x1400c1a3a`) ORs bit `0x8000000` into `tree+0x18` when `ecx` is nonzero and `0x14033d824 != 1`. `ecx == 0` clears the bit. The `== 1` arm stores `ecx`, or `-1` when `ecx` is 0, at `0x140479928` and does not touch the flag. `reset_display_iso` matches `0x14035beef` at `0x1400f2e3e` and calls `0x1400c2250` (`ret` `0x1400c2291`, `0x1400c22b5`, `0x1400c22c0`, `0x1400c22d6`, `0x1400c22ea`). A non-null object is freed, the qword is stored 0, and bit `0x8000000` is cleared when `0x14033d824 != 1`. The `== 1` arm stores `-1` at `0x140479928` and leaves the bit. `0x1400c22f0` is the next function. `0x1400c3760` returns 0 at `0x1400c3a2c` on the path that allocates. A count above 8, or an int above 6, or int 0, returns `0xc` at `0x1400c3c9a` and does not allocate. The 16 bytes at `0x14035f250` are `0, 1, 2, 3`. Each int 1 through 6 swaps one edge-suit pair in that vector, starting from that constant: 1 swaps 0 with 1, 2 swaps 0 with 2, 3 swaps 0 with 3, 4 swaps 1 with 2, 5 swaps 1 with 3, 6 swaps 2 with 3. The vector is stored at `+0x2970`. `+0x2980[vector[k]] = k`. `0x140121da0` (`ret` `0x140121fee`) is called with the allocation, the int buffer, and the count. It calls the stack probe first; that probe was not entered. It writes int32 `0` through `1325` from the seed `0, 1, 2, 3` at `0x14035fc00`, with `0x52c` and `0x52d` stored at offset `0x14b0`. A positive count then replaces the table once per int by `row[int][old[i]]` from `0x140346700` at stride `0x52e`. A zero count leaves `0..1325`. The loop at `0x1400c3903` then stores `table2[table1[i]] = i` through `i = 0x52d`. A live tree with `0x14033d824 != 1` clears bit `0x8000000` before the allocation. `build_tree` and `combo_lock_node` do not call this, so a session that only builds and locks still identity-copies. The non-null arm of `0x140122380` stays uninstalled. `0x140121ff0` is the next function. The other call, `0x1400f0445`, is inside `0x1400f0290` (`ret` `0x1400f02d2`). It rebuilds from the saved ints when its `edx` is 0, the street byte is at most 2, flag bit `0x10` is set, and bit `0x8000000` is set. The rebuild clears that bit and does not call `0x1400c19f0`. Callers of `0x1400f0290` are `0x14007cd55` and `0x1400f5b20`. `0x14007cd55` passes `edx = 0` (`xorl` at `0x14007cd50`). A nonzero return loads `0x140358d48`, `ERROR: convert_save_file: can't be read: %s\n`. `0x1400f5b20` passes `edx = 2` (`movl $2, %esi` at `0x1400f5aed`, then `movl %esi, %edx` at `0x1400f5b1b`) and does not rebuild. The surrounding functions were not reduced. `0x1401e9270` (`ret` `0x1401e92d2`, `0x1401e9313`, and `0x1401e9339`) returns at once when its second argument is null. Otherwise a suit letter is replaced from the bytes `shdc` through the dword vector at `+0x2970`, or through the inverse at `+0x2980` when the third argument is 0. `0x1401e9340` is the next function. That rewrite is not installed. [assembly]
- The rip-relative stores of `0x140389708` are `movq $0` at `0x1400080b6` (`ret` `0x1400080cd`), `movq $0` at `0x14000814e` (`ret` `0x140008165`), `movq %rax` at `0x1400083d2` (`ret` `0x1400083dd`), `movq %r8` at `0x1400099c4` (`ret` `0x1400099e1`), `movq $0` at `0x140009beb`, `movq %r14` at `0x140009fbe`, and `movq $0` at `0x14000a25a`. The store at `0x1400083d2` publishes the qword loaded from `.bss` `0x14037f270`. The store at `0x14000814e` runs only when the dword at `0x14038abdc` is above 1: it first copies `0x140389708` into `0x14037f270`, then clears `0x140389708`. `%r8` at `0x1400099c4` is `0x8(%rax)` after `call 0x140308850`. `%r14` at `0x140009fbe` is the showdown object already described. None of these stores is inside `build_tree`'s own body. `build_tree` calls `0x140002030` at `0x1400f4b16`, which calls `0x140001770`, which calls `0x1400098a0`. The build path stores `movq %r14, 0x140389708` at `0x140009fbe`. A finished build does not leave that qword null. `0x140014d30` is the next function. [assembly]
- Street 5 of `0x14013df40` reaches `0x14013e80d` when the child count is above 1. The call is `0x1400295e0` (`ret` `0x140029619`). Type byte 1 (`cmpl $1, %r13d` / `je` at `0x14013e854`) or a nonzero return (`jne` at `0x14013e858`) enters the mask fill at `0x14013e886`, which calls `0x140014aa0`. The other return reloads the street byte and the child count and jumps to `0x14013e03f`, the same `1/n` loop as streets 1 through 4. `0x1400295e0` returns 0 when the type byte is above 1. Type 0 or 1 loads `children[count - 1]` from `node+0x10` and returns 1 when the ushort at `+0x2e + 2*type` is strictly below the ushort at `+0x2e + 2*(type^1)` (`setb` at `0x14002960f`). Street 5 of `0x140141050` reaches `0x140141878`. A nonzero return (`jne` at `0x1401418ab`) or type byte 1 (`je` at `0x1401418b1`) enters the mask fill at `0x14014190c` and calls `0x140014aa0`. The other return with a nonzero street byte jumps through `0x14014184f` to `0x140141332`, the same `1/n` copy as streets 1 through 4, and then calls `0x140131f70` at `0x14014153a`. Both mask fills are installed. The uniform river arm stays the `0x1400295e0` zero return. A zero counter stores `1/(n-1)` on the stored fronts. A nonzero counter stores `1/n`. `v4_small` `0x140186200` and `v4_large` `0x1401977f0` do not call `0x140014aa0`. [assembly]
- The pointer directory at `0x14036ffc0` is one pointer every 16 bytes. `0x140370050` is the 169 class names at `0x14033d120`. Slot 0 is `AA`, slot 3 is `KK`, slot 168 is `22`, and every slot matches the suited-flag formula in the `build_preflop_tree` paragraph, 0 mismatches. `0x140370030` is the 1,326 combo names at `0x14033a600`. Each name is the lower edge id and then the higher, 0 mismatches. Slot 0 is `2d2c` and slot 1325 is `AsAh`. `0x1403700c0` is the 52 card names at `0x14033cf80`, edge order `As` through `2c`. The load at `0x14002bea0` indexes that table by the byte at `r12 + 0x20 + (eax - 1)`. `0x140370040` is the 19 made-hand names at `0x140353cc0`: `nothing`, `king_high`, `ace_high`, `low_pair`, `3rd-pair`, `2nd-pair`, `underpair`, `top_pair`, `top_pair_tp`, `overpair`, `two_pair`, `trips`, `set`, `straight`, `flush`, `fullhouse`, `top_fullhouse`, `quads`, `straight_flush`. `show_cats_pp` divides the stored int by 100 (`movl $0x64, %ebx` at `0x1400ff64a`, `idivl` at `0x1400ff6bc`) and prints that slot with `%s - %-9s - %-2d` (`0x14035da05`). The printer at `0x1400ffa4d` prints slots 0 through 18 with `%s `, then slots 0 through 6 of `0x14036ffe0`. That base, `0x140353c80`, is `no_draw`, `bdfd_1card`, `bdfd_2card`, `4out_straight_draw`, `8out_straight_draw`, `flush_draw`, `combo_draw`. The same array then has a zero qword and the 19 made-hand names, then another zero qword and `nothing`, `1-pair`, `2-pair`, `3ofakind`, `straight`, `flush`, `fullhouse`, `quads`, `str8flush`. No instruction loads that nine-name address. `0x140353dc0` is the flag names, bit 0 through bit 33: `LOCKED`, `UNSOLVED`, `SCHEMATIC_SPLIT`, `NOT_NORMALIZED`, `INCOMPLETE_TREE`, `ISOMORPHISM_ON`, `NEW_TREE`, `COMBO_LOCKED`, `SCHEMATIC_PF_SPLIT`, `RAKE_ON`, `VALID_RESULT`, `PREFLOP_NODE`, `ICM_PAYOFFS`, `SMALL_STRATS`, `ALLOW_NUT_FOLDS`, `PIO_CFR`, `DEAD_BRANCH`, `MARKED`, `PRUNING`, `CAREFUL`, `BUCKETTING`, `MULTIWAY`, `CACHE_UP_TO_DATE`, `ALREADY_RECALCED`, `PIO_ALG`, `LOAD_FROM_FILE`, `INCENTIVES`, `DISPLAY_ISO`, `FAST_LOAD`, `WARN_INCENTIVES`, `V4_LARGE_ALG`, `V4_SMALL_ALG`, `V4_EXPERIMENTAL_ALG`, `COMPRESSED`. `0x1401e9040` (`ret` `0x1401e919d`) stores `1 << index` through its first argument when `0x1403088c8` matches the name, and returns `0x10` with no store otherwise. Its only call is `0x140100500`. The node print at `0x1401ec2d0` prints `table[bit]` for a set bit of `node+0x18`, starting at bit 2. Bits 0 and 1 branch to `0x1401ec3e9` and `0x1401ec3d3`, which were not read. `0x1401e91a0` returns `table[k]` when its argument is `1 << k`, and `unknown` (`0x140364a32`) otherwise. It has no direct call. The 96 int32s at `0x140359500` are the 24 permutations of `{0, 1, 2, 3}` in lexicographic order. The row at `0x1403367c0`, through `0x14036fff0`, is 1,326 floats of `1.0` and then `0`. `0x140365860` is four records of stride `0x284`. The index adds 1 when the size is at most `0x40000`, again at most `0x20000`, and again at most `0x4000`, so it is 0 through 3. That is an allocator size class, not a hand table. No other dense int run in `.data` is a solver lookup. [assembly]
- Reply text of every command. hiros copies a format once a fixture shows it.
- `set_pot` (`0x14035c0b1`, sole `lea` at `0x1400f43be`) parses each token with `0x1400bed90` and `edx = 0xffff`. A null token at `0x1400f45f1` does `movl %r14d, %r15d; subl $1, %r14d; jle 0x1400f30c7`, so zero or one token is `incorrect or missing argument`. The base of the stored ushorts is `0x1403401d8` (`leaq` at `0x1400f45fe`). `0x1400f47bd` sees `rax == 2`, sets `eax = 3`, and jumps back to `0x1400f4605`, which is the two-token case zeroing from word 3. `build_tree` compares `+0x2e`, `+0x30`, and `+0x32` with `0x1403401d8`, `0x1403401da`, and `0x1403401dc` (`0x1400f4847` through `0x1400f4878`). hiros still accepts one argument and leaves those ushorts unchanged on that path. A three-argument call stores the three ushorts and zeros the tail only when each value is an integer in `0..=65535`. [assembly]
- `show_node` (`0x1400f70a0`, printer `0x1401ec460`) prints the path, the type name, the board, three `%d ` pot shorts, the child count, and `flags:` with no `ok!`. A missing token is `incorrect or missing argument`, a path count of `-1` is `incorrect path`, and a null node is `missing/incorrect tree`. On a decision root the three shorts are the `set_pot` ushorts copied at `build_tree`, and the flag line is the stored bits through bit 33. Card 4 and card 5 go through `0x140120ef0`. The two selector dwords at `rbp-0x4fe6c` are never stored in `.text`, both callees only read them, and row 0 of `0x140346140` is the identity, so a turn or river card prints as its raw edge name. A non-root node still uses the old line. Test: `session::tests::show_node_prints_the_flop_root`. [assembly]
- `calc_results_bench` (`0x1400f98d7`) is the `calc_results` call of `0x140030320` and the `%s` at `0x140359aea`, then `Time taken: %f\n` (`0x14035bf99`) of the seconds around that call. A null tree is `missing/incorrect tree`. A running solver is the usual running error. No token is read. Test: `session::tests::calc_results_bench_prints_the_results_and_the_seconds`. [assembly]
- `show_strategy_original` (`strcmp` of `0x14035cc64` at `0x1400f78db`) enters `show_strategy`'s body at `0x1400f78f3`. The slot at `-0x95ed8(%rbp)` is 0, so `0x1400f7cd7` jumps to `0x1400f931f` (`0x14013c9a0`, then the print loop at `0x1400f7d0f`). `0x1400bf8d0` returns 0 while `0x14053a7fc` is 0, which a fresh image is, so `show_strategy` takes that same call. The name stays out of help. Test: `session::tests::show_strategy_original_matches_show_strategy`. [assembly]
- `calc_ev_pp` (`0x1400f8673`) checks the display-iso qword, then the tree, then the running flag, then one player and one path. A null `0x140345fe8` skips the iso error at `0x1400f8217`. A null tree is `missing/incorrect tree`. A running solver is the usual error. A null token is `incorrect or missing argument`. Nonzero from `0x1400c5030` is `incorrect player`. A path count of `-1` is `incorrect path`. The root street byte `+0x25` above 2 calls `0x1401161a0` with a fifth argument of 0, copies `0x2970` bytes, and calls `0x140120f70` twice. Those copies are not the printer's inputs. `0x1401ea960` reads the two halves of that copy: `rbp-0x50070` and `rbp-0x4ebb8`, which is `0x14b8` later. `0x140115e70` fills them through `0x140087630`. The first half is the per-combo EV and the second is the matchup weight, the same pair `calc_ev` prints. `0x140026610` at count `0x52e` is `sum(a*b)/sum(b)`, skipping a non-finite product, and an ordered zero denominator returns `+0`. The header is `EV: %f\n` (`0x140364a5f`). `0x140026400` sorts a greater finite EV later and never returns 0 for two finites, so equal EVs have no qsort order. The walk starts at record 1325 and skips an Inf or NaN EV (`0x1400263e0`). Each kept record prints `%s: %.2f; %.2f\n` (`0x140364a67`) from the names at `0x140370030`. A newline follows (`0x1400f8816`). There is no `ok!`. A later token is not read. The name stays out of help. A hiros postflop root is street 3, 4, or 5. The street-at-most-2 class printer `0x1401ead40` is not this install, and a street-0 tree still reports `missing/incorrect tree`. Test: `session::tests::calc_ev_pp_prints_the_named_river_ev`. [assembly]
- `calc_mes` (`0x1400f8c33`) checks the tree, then the running flag, then one player and one or more paths. A null tree is `missing/incorrect tree`. A running solver is the usual error. A null token is `incorrect or missing argument`. Nonzero from `0x1400c5030` is `incorrect player`. A path count of `-1` is `incorrect path`. Flag bit `0x20` of byte `+0x1a` is the multiway abort and is not set on a hiros tree. `0x140116400` returns 0 when `0x1401077d0` does. A type-3 node returns 0. A type-0 or type-1 node returns 0 when every child does. A built tree has no unloaded split, so the sentence at `0x14035e408` is not printed. `0x1401161a0` is called with a fifth argument of 1. That arm swaps the first two buffers of `0x140087630`, and the following `0x2970` copy is buffer 2 then buffer 3: the per-combo MES and the matchup weight. `0x140116600` frees the gate list, which stays empty. `0x140120f70` with both selector dwords 0 copies the two planes in order. `0x14013b4f0` of the root then feeds the inf multiply: `vcomiss` against 0 multiplies the MES by `0x7f800000` when the lane is 0 or NaN. A child count of at most 1 fills the first `width` lanes of plane 0 with the `1.0` at `0x14035fd98` and does not store the tail or another plane (`ret` `0x14013be20`). `auto` and `v4_small` with two or more actions take `0x1401881a0`. It writes action `m` at `dest + m * 0x14b8` for the packed live combos and memsets lanes `width .. 1325` to 0 on each action plane. The queried player selects that plane. A combo outside the acting hand list is `1/n`, the average of a zero sum. hiros has no v4 halfword for that combo. Other algorithm flags do not take this tail zero. Each path prints two `%.9g` lines and a later token is another path. There is no `ok!`. The name stays out of help. Test: `session::tests::calc_mes_prints_the_river_best_response`. [assembly]
- `gen_pf_tables` (`0x1401013b5`) reads one path and ignores a later token. A null token is `incorrect or missing argument`. `fopen` mode `wb` (`0x14035c92c`) failure prints `ERROR: Couldn't open %s: %s\n` (`0x14035dfdd`) and jumps to `0x1400f26da`. Success calls `0x14014c010`. That walk stores `C(52,5)` boards (`0xedf120 / 6` at `0x14014bab7`) and prints `%d boards done!\n` (`0x14036003f`) when `ror(index * 0x26e978d5, 3) <= 0x418937`, which is every multiple of 1000 including 0. It then `fwrite`s two `0x6f91` little-endian f64 planes and `fclose`s. `reply_ok` is `gen_pf_tables ok!`. There is no tree check and no running check. The name stays out of help. Test: `session::tests::gen_pf_tables_writes_the_holdem_file`. [assembly]
- `calc_eq_node` (`0x1400fa0a2`) reads a player, then one path per later token. A null token is `incorrect or missing argument` before the running check. A running solver is the usual error before the player parse. Nonzero from `0x1400c5030` is `incorrect player`. A missing path is `incorrect or missing argument` before the tree check. A null tree is `missing/incorrect tree`. A path count of `-1` or a null node is `incorrect path`. `r:0` stores count 1, so `0x14002d740` copies the two range planes and does not multiply. A later action multiplies the acting plane, the same walk as `show_range`. `0x1400b3d00` is 0, so `0x14011fe00` tail-calls `0x14011efa0`. Street 0 calls `0x14014eac0` on the all-ones vector and expands with `0x1400b7c80` (`src[class] / count[class]`). A board of 3, 4, or 5 cards uses the installed `equity_vs`. `0x1400b8580` zeroes a denominator below half the smallest positive villain weight. The mask is `0x14013b4f0` of the root ranges: a zero or NaN weight stores `0x7fc00000`. Otherwise the quotient is clamped to `[0, 1]` when the denominator is `> 0`. Line 2 is `(den * hero) * scale` with scale `1`. The third line is `0x140026930` over 1326 after `(scale * hero)` multiplies both buffers. A missing `pf_tables.dat` on street 0 returns `pf_tables.dat is not loaded` instead of the null-pointer fault. The name stays out of help. Test: `session::tests::calc_eq_node_prints_the_root_equity`. [assembly]
- `calc_eq_preflop_icm` (`0x14035e02b`, `je` `0x1401014d3`) reads one player and does not check the tree or the running flag. A null token is `incorrect or missing argument`. Nonzero from `0x1400c5030` is `incorrect player`. A range that is not uniform inside its class takes `0x1400f5cb3`. Player 0 scales the OOP range against IP; any other accepted id swaps the pointers at `0x140101974`. The two `0x1400b77a0` buffers are not passed to `0x14014d280`. `0x1403b3c18` is null, so the dots use the two planes at `0x1404d67a0` after both are scaled by `c` (`0x3ea398982817714c`), the gather is `villain[class id]`, and the print is 169 `%.9g ` of `S`, of `T`, and of the source. A missing or short file returns `pf_tables.dat is not loaded` instead of the null-pointer fault. The name stays out of help. Test: `session::tests::calc_eq_preflop_icm_prints_combo_lanes`. [assembly]
- `calc_eq_preflop` (`0x1400f9d7e`) reads one player and does not check the tree. A null token is `incorrect or missing argument`. Nonzero from `0x1400c5030` is `incorrect player`. A range that is not uniform inside its class takes `0x14035e5a0` and `0x1400f26d8`. Player 0 folds the OOP range against IP; any other accepted id swaps the pointers at `0x1400fc7a2`. `0x1403b3c18` is null, so the first dot uses the derived plane at `0x1404d67a8` and the second call takes street 0 of `0x14000f250`, summed by class. The print is 169 `%.9g ` of `first/second`, 169 of `second`, then `%.9g` of the f32 quotient from `0x140026930`. A missing file returns `pf_tables.dat is not loaded` instead of the null-pointer fault. The name stays out of help. Test: `session::tests::calc_eq_preflop_prints_kk_against_qq`. [assembly]
- `show_range` (`0x14035cc39`, `strcmp` at `0x1400f76c3`, `je` `0x1400f77e0`) reads one player through `0x1400c5030`. A null token jumps to `0x1400f2b07`. A nonzero return jumps to `0x1400f51fe` (`incorrect player`). No second token and a clear multiway bit prints the float global: player id 0 is `0x14033d830`, any other accepted id is `0x14033ece8` (`cmpl` at `0x1400f7bd5`). `0x1401e93e0` (`ret` `0x1401e9582`) calls `0x140121ff0` and prints `0x52e` floats with `%.9g ` (`0x140364a59`), then a newline. A null `r8` takes the copy through `ret` `0x1401222db`: `0x14a0` bytes at stride `0x160`, then the xmm at `0x14a0` and the floats at `0x14b0` and `0x14b4`. The file qword at `0x140345fe8` is 0, so that copy is in order. The overlap arm at `0x1401222dc` (`ret` `0x140122376`) runs when `(dest - 4) - src` is at most `0x18` unsigned (`jbe` at `0x1401220ea`). It copies the same 1,326 floats forward: three scalar stores, then nine floats per trip from byte `0xc` until `rax == 0x14b8`. The `show_range` buffers are outside that window, so this call takes the vector copy. Either arm leaves the floats in order. A set multiway bit (`testb $0x20` at `0x1400f7a7e`) prints `1.0` (`0x3ff0000000000000`) `0x52e` times with the same format and is not a heads-up tree. A second token calls `0x1401e9d00`. A null tree returns 7 (`0x1401ea128`) and the caller jumps to `0x1400f305a`. A `-1` record or a null node returns 8 and the caller jumps to `0x1400f695c` (`incorrect path`, `0x14035e4b4`). A second token calls `0x1401e9d00` (`ret` `0x1401e9f6d` with eax 0, eax 8 at `0x1401e9fdb`, eax 7 at `0x1401ea128`). A null tree returns 7 before the parse. `0x14002f7d0` stores one child index per matched token, including the leading `0`. The count at record `+0x200` starts at 0. `0x14002bc30` returns the index. `-1` jumps to `0x140030277`. The store is `movl %eax, 0x90(%rsp,%rbx,4)` at `0x14002fc44` and `movl %r14d, 0x290(%rsp)` at `0x14002fc4f` (`%r14d` is count + 1). `r:0` stores count 1 and child index 0. It does not leave count 0. `0x14002d740` (`ret` `0x14002de78`) starts `xmm6` at the `1.0` at `0x140357444`. Type 4 copies both planes from `0x14013b4f0`. A nonzero count stores 0 in both planes when a combo card equals a board byte (`movl $0` at `0x14002d9a5` and `0x14002d9ac`). `index + 1 >= count` returns with no strategy multiply (`jge` at `0x14002de8f`). `r:0` takes that return. A greater count recurses and `vmulss` the child's `xmm0` into `xmm6` only. That scalar is not a per-hand product, and this printer discards it. Type 0 or 1 calls `0x14013c9a0` when the dword at `0x1403950d0` or the qword at `0x1403950e0` is zero, or when the indirect call returns zero (`0x14002db1c`). It then `vmulps` plane `type * 0x14b8` by strategy row `record[index] * 0x14b8` for every lane through `0x14a0`, then the tail at `0x14a0` and `0x14b0` (`0x14002ddea`). Type 0 is plane 0 and type 1 is plane 1. `index + 1 < count` recurses into that child (`jl` at `0x14002de4d`). hiros expands `average()` of `strat_sum` by `combo_index` and leaves a missing lane at 0. A zero sum is uniform `1/n` on every action, including the last. Type 2 calls `0x1400b4970` (`0x14002dee8`) and then dispatches on the child. A path that selects a chance child calls `0x1400b4970`. The deal-table qwords stay 0 on a hiros tree, so `0x1400b3d20` returns 0, the call stores nothing, and the `1.0` it returns is discarded. A path that stops on the chance node does not call it. `0x14002df60` walks the stored indices to the named node. `0x1401e96a0` (`ret` `0x1401e99f5`) prints the requested plane. Street 4 or 5 calls `0x140120f70`. Both selector dwords 0 take the ordered copy. A selector in `1..=6` writes `dest[combo_image(selector, i)] = src[i]`. Street 4 uses the first selector only. Any other street applies the second, then the first. `0x140121b70` (`ret` `0x140121d79`) leaves the board bytes unchanged at selector 0. A nonzero selector replaces board byte 3 through the first row and, when the count is above 4, board byte 4 through the second row and then the first. The zero uses that rewritten board. `0x140026560` (`ret` `0x1400265eb`, `0x1400265f5`, `0x140026602`) returns 1 when a combo card equals a board byte, and that lane is stored 0. Street 3 and a type other than 4 zeros those lanes before the print. Street 0 prints with a null iso and no board zero. Street 1 or 2, and a street above 5, print nothing. A heads-up postflop node is street 3, 4, or 5, so the printed line is the build-time plane, times each later action's combo-order row on the acting player, with a combo that shares a final-board card stored as 0. A fold or showdown keeps the parent board. `rebuild_tree` does not recopy the planes. A later `set_range` changes the no-path line only. There is no `ok!`. [assembly]
- `0x1400b4970` (`ret` `0x1400b4caa`; the arms through `0x1400b4f66` jump back to `0x1400b4c98`) is the type-2 body of that fill. On the `show_range` call, `rcx` is the chance record at `node+0x20`, `rdx` is the child record, and the four plane pointers are the two destination halves (`r8` equals arg5, `r9` equals arg6). A null return from `0x1400b3d20` (`je` `0x1400b4e69`) copies a plane only when the pointers differ, so this call stores nothing and returns the `1.0` at `0x1403596a8`. A non-null return reads the dealt card as the byte at `child_record[parent_street]` (`movzbl (%r13,%rax)` at `0x1400b49ff`). A combo card equal to that byte multiplies both planes by `1.0` (`0x1400b4cab`). Any other combo multiplies both planes by the float at the returned pointer. The head of `0x1400b3d20` matches the earlier read. The lea at `0x1400b3f53` compares `r10` with `0x1403b3998` and the equal arm returns 0 with no store. The non-null factor stays uninstalled because those qwords are still 0. The street-0 to street-3 arm at `0x1400b4e9e` is not a postflop chance. [assembly]
- The only rip-relative stores of the deal-table qwords are inside `0x1400b5850`. `movq %r9, 0x1403b3c58` at `0x1400b5c9e` precedes `call 0x140308bb8` at `0x1400b5ca5` (`ecx = 0x5654`, `edx = 8`), and `movq %rax, 0x1403b3c50` at `0x1400b5caa` stores that return. `cmpq $0, 0xd240(%r9)` / `je` at `0x1400b681d` reaches `0x1400b684e` when that qword is 0. That arm calls `0x140308bb8` at `0x1400b685d` with the same two arguments and stores `%rax` at `0x1403b3c40` (`0x1400b6862`). `0x1403b3a70` has no rip-relative store. It is `0x1403b3998 + 0xd8`. The call at `0x1400b6ef4` passes `leaq 0x1403b3998, %r8` to `0x1400b2790`, which stores its `calloc` at `[output + 0xd8]`. The other caller, `0x1400b2d88`, passes a fresh `calloc` and writes that pointer into `qword[0x1403b3c50][rbp]`. No raw section holds an imm64 of these four addresses. `0x1400b5850` returns at `0x1400b58c3` before any store when the node is null, byte `+0x26` is not 4, or bit 1 of `+0x1c` is clear. Its only direct caller is `0x1400f02e5`. The wrapper `0x1400f0290` is called from `0x14007cd55` (`convert_save_file`, `edx = 0`) and from `0x1400f5b20` (`edx = 2`, no rebuild). `build_tree` does not call it. A hiros root is not type 4, so `show_range` still sees the three qwords as 0. [assembly]
- The heads-up arm of `0x1401e9d00` (`je` at `0x1401e9dee`, bit `0x200000` clear) calls `0x14002d660`, then `0x14002d740`, then `0x14002d680`. `0x14002d660` (`ret` `0x14002d678`) jumps through `qword[0x1403950d8]` with `ecx = 1` only when that qword is nonzero. `0x14002d680` (`ret` `0x14002d6ac`) calls the same qword with `ecx = 0` on the same test, then stores 0 at `0x1403950d0` and `0x1403950c0`. The qword is in `.bss` and starts 0, so both calls return and the two dwords stay 0. The type 0 or 1 fill therefore still calls `0x14013c9a0`. `0x14002d6b0` (`ret` `0x14002d6d8` and `0x14002d6f0`) returns the ushort at `(node+8)+0x52e` when the type byte is at most 1 and `node+8` is non-null, and 0 otherwise, unless dword `0x1403950c0` and qword `0x1403950c8` are both nonzero. Those start 0. Its only direct call is `0x14008e2f5`. [assembly]
- `show_tree_params` (`0x14035beb0`, sole `lea` at `0x1400f2e24`, body `0x1400f31bf`) has no tree check and no running check. It prints `board: ` (`0x14035bec1`). `0x14002a830` (`ret` `0x14002a8bf`, `0x14002a8c2`, and `0x14002a8c8`) returns 0 unless the street byte is 3, 4, or 5, the used cards are unique, and each used card is `<= 0x33`. That 0 prints `not set` (`0x14035bec9`). Otherwise each card byte indexes `qword[*(0x1403700c0) + id*8]` (`movq` at `0x1400f3202`, `movq (%r12,%r8,8)` at `0x1400f3225`) and prints `%s ` (`0x14035bce8`). The pointer at `0x1403700c0` is `0x14033cf80`. Slot 0 is `As` and slot 51 is `2c`, suit order `shdc`. A newline follows (`movl $0xa` / `call 0x140308a48` at `0x1400f323b`). `0x1401ed670` then prints `pot: ` (`0x140364c24`) and the first three ushorts at `0x1403401d8` with `%d ` (`0x140364a4c`), then the same newline. `bet_sizes: ` (`0x14035bed1`) is followed by `%d ` (`0x14035bedd`) of each int at `0x1403401a8` while the index is below the signed count at `0x1403401d0` (`jle` at `0x1400f3265` skips a count `<= 0`). Another newline. A nonzero dword at `0x1403401d4` selects `TRUE` (`0x14035ba9f`); zero selects `FALSE` (`0x14035baa4`). Both print `donk_bet: %s\n` (`0x14035bee1`) and jump to `0x1400f26f1`. There is no `ok!`. `set_donk_bet` (`strcmp` at `0x1400f46e8`, body `0x1400f54fc`) parses one token through `0x1400bede0` (`ret` `0x1400bee0a` and `0x1400bee2a`) into that dword. A null token or a value outside signed i32 returns 0 and jumps to `0x1400f2b07`. A stored value leaves `eax == 1` and jumps to `0x1400f2bde`. The image dword is 0. [assembly]
- The preflop sibling compare is `cmpw %ax, 0x2e(%rbx,%r13,2)` at `0x1400560ec` with `%eax = pot[r15]`. `jae 0x140056327` skips when `pot[r13] >= pot[r15]`. `+0x2e < +0x30` sets `r15 = 1`, `r13 = 0`. `+0x30 < +0x2e` sets `r15 = 0`, `r13 = 1`. Both unequal arms fail the `jae` and append the type-3 sibling. Equal ushorts take the `jae`. `0x140055f2d` loads `chips[count - 1]` (`movslq %edi`, and `%edi` is the count). The limit word is that int only when the stack ushort is 0. [assembly]
- Hold'em `pf_tables.dat` is `re/bin/pf_tables.dat` and stays git-ignored. `gen_pf_tables` (`0x14014c010`, `ret` `0x14014c39b`) writes it. The two `fwrite`s are `0x14014c345` and `0x14014c35b`: `%r14` then `%r15`, each `0x6f91` units of 8 bytes. The task pointer is `0x14014a800` (`leaq` at `0x14014c2e4`). `0x1402ca500` was not entered. `%rsi` is the first buffer (`movq (%r13), %rsi` at `0x14014a8af`) and `%rdi` is the second (`0x14014a8bb`). `imull $0xa9, %r14d, %ebx` at `0x14014a89b` is `hero_class * 169`. `addl %ebx, %r11d` at `0x14014aad6` adds the combo's class id, and `shlq $3` at `0x14014aae9` indexes the f64. Plane 0 gets arg3 of `0x14001f2e0` (`movq %r8, %rbx` at `0x14001f333`, `vmovss` at `0x14001f5bd`): `old + xmm3 - (side[c0] + side[c1])`. Plane 1 gets arg4 (`movq %r9, %rsi` at `0x14001f2fb`, `vmovss` at `0x14001f5d7`): `old + reach + group_sum - (bin[c0] + bin[c1])`. `vmulss` at `0x14014aac7` scales both by the board weight in `xmm7`. The sixth dword of that call and which side of a tie `xmm3` holds were not re-reduced. On `pf_tables_6plus.dat`, plane 0 `[0][3]` is 1,805,004 and `[3][0]` is 5,369,004. The same 36-card enumeration under holdem ranks gives 1,805,040 and 5,359,968, so `[row][col]` counts the column beating the row, and the residual is the short-deck straight. All 169 class-pair totals match that file. AA against AA matches the split as well: 20,796 and 1,166,664. AsAh against KsKh is 1,410,336 wins, 292,660 losses, and 9,308 ties out of 1,712,304. `crates/hiros-core/examples/gen_pf_tables.rs` writes the 52-card file to `re/bin/pf_tables.dat`, which stays git-ignored. The class mean, the street-0 card removal, the null-table matchup products, the bit-`0x1000`-clear terminal, the street-0 strategy rows, and the acting-lane store are in `crates/hiros-cli/src/street0.rs`. `build_preflop_tree` still prints nothing, and `go` still does not call them. [assembly, data]
- `check_tree_health` (`0x1400f9073`, body `0x140043b60`) is installed for the header rejects and stays out of help. No tree check and no running check. One token. A null token jumps to `0x1400f2b07`. `strlen` above `0x3ff` prints `ERROR: %s the file name is longer than %d characters\n` (`0x14035e568`, limit `0x3ff`) and aborts at `0x1400f26d8`. `fopen` (`0x140357303`, mode `rb`) failure prints `ERROR: check_tree_health couldn't open %s: %s\n` (`0x140357318`) and `File CORRUPTED` (`0x14035cddc`). `0x140074510` (`ret` `0x140074558`) zeros the offset, the length, and the qword, seeks to 8, and `fread`s 8 bytes into the offset. The length is stored only after that read returns 1. The caller ignores the return and `jb`s at `0x140043baa` when the stored length is below the stored offset, which `puts` `INFO: Invalid File size!` (`0x140357338`). A short read leaves the copied bytes in the zeroed offset and leaves the length 0, so a nonzero tail below 16 bytes takes that line and a zero tail does not. `0x1400750f0` with `r8` 0 reads 8 bytes at offset 0 into a zeroed slot and does not test `fread`. A low dword of `0x48134ade`, or one of the nine magics at `0x14033d700`, enters `0x140075287`. Anything else returns `0xe` (`The file is not a Pio save.`). `0x140074740` (`ret` `0x1400747bd` and `0x1400747f0`) on that recognized magic stores 2 at struct+8 and returns 0 when the length is 8 through `0xfff` (`jbe` at `0x140074935`). The caller then returns `0x11` at `0x140075651` without calling `0x140072de0`. A longer file does the same when the u64 at offset 8 is in `1..=0x1000`, when fewer than 8 bytes follow it, or when the qword there is above `0x6400000` or does not fit (`ja` at `0x140074e86`, `jb` at `0x140074e98`). A length below 8, a zero offset, an offset equal to the length, and a qword that fits leave struct+8 at 0 and join `0x140072de0`. Zero from that loader can return `0x12` at `0x1400754cc` or reach `0x140075405`. `File OK` also needs `0x140043350` to return 0. Those returns are not installed: a file that reaches `0x140072de0` does not print `File OK` and does not take a guessed code. Each installed failure is followed by `File CORRUPTED` and `0x1400f26f1` (no `ok!`, no script abort). Test: `session::tests::check_tree_health_reports_the_open_and_the_header`. [assembly]
