# Leaf-net data fleet

Machines that make leaf-net training records (theta's learned flop values, `theta_preflop::realize::leafnet`) with
no collisions, into one Hugging Face dataset, with a fleet page. Commands: docs/USAGE.md section 21. Code:
crates/theta-api/src/datagen/, scripts/datagen/, scripts/gpu-cloud/datagen_pod.sh, datagen/space/ (the fleet page), .github/workflows/fleet-resolve.yml.
Ideas from GTOpen's tools/cloud-datagen (Apache-2.0; blocks of 2^24 numbers per contributor, slot stride, skip and
resume, STOP files), re-implemented in theta's own design.

## Files here

- `mixes.json`: the mixes. A mix is a frozen recipe: `kind` (hu_chips, hu_icm, import; legacy for mix 0), `tags`,
  `draw` (integer parameters and the frozen class order), `solve` (theta-preflop realization's Settings, every
  field listed), `accuracy_target_pct`, `retry_max_iterations`, `record_schema`; imports have `source` (dataset,
  revision, license, attribution, url) instead of draw and solve. `sha256` is SHA-256 of the canonical recipe (keys
  sorted, compact JSON); a load refuses a mismatch, so a changed recipe is a new mix once it opens. A proposed
  recipe may still change (its targets are provisional until the pilot). `status` (proposed, open, closed) and
  `target_records` sit outside the recipe. Workers refuse closed, legacy and import mixes, proposed ones without
  `--allow-proposed`, and open ones while the pre-flight gate fails.
- `blocks.json`: `block_size` (2^24), the listed blocks (0 the owner's Mac, 1 Runpod, 2 Colab, 3 datagen-ci, 4
  imports, 5+ collaborators, each listed before it runs) and the reserved ranges (never made, accepted or trained;
  the pilot draws its spots from 9,050,000 inside them).
- `preflight.json`: the pre-flight gate (below).
- `combo_order.txt`: the 1,326 combos in the order every per-combo array uses (`theta datagen combo-order`).
- `fixtures/draw_fixture.txt`: SHA-256 of the canonical spot of 1,000 numbers per drawn mix (500 from 0, 500
  spread over blocks 0-3). The test `the_draw_is_byte_identical_to_the_fixture` runs on every CI platform (macOS
  arm64, Linux and Windows x86-64): the cross-chip check. Regenerate (`DATAGEN_WRITE_FIXTURE=1`) only for a new
  draw version.
- `fixtures/draw_v3_fixture.txt`: the same for the int-v3 mixes 6-8 (300 numbers in a row, 200 spread over blocks 0-3);
  test `the_v3_draw_is_byte_identical_to_the_fixture` in `tests/datagen_v3.rs`.
- `ladders/`, `antes/`, `field_stacks/`: the data files int-v3 reads (placeholders marked; sha256 pinned in the recipe).
- `dataset_card.md`: the dataset's README (to upload when the owner says so).

## The draws (int-v1, int-v2)

Integers only: SplitMix64 seeded by (mix seed, number), uniform integers by multiply-high, and no floating point
anywhere, so the same number is the same spot on every chip. Shapes follow leafnet_data (mix 0): each range takes
the top 6-65 % of combos in the frozen strength order (all-in equity against a random hand), capped (the top 2-10 %
taken out) with chance 40 % out of position and 15 % in position, the last tenth at half weight, 30 % of classes
times 0.5-1.0; weights in 1/10,000. SPR log-uniform on 0.60-15.00 in hundredths (each value weighted 2^40 / v). ICM
mixes add a tournament: 3-9 players, final table / bubble / satellite / winner-take-all (40 / 35 / 17 / 8 %), who
covers whom by 1 + 2 u1 u2, the others log-normal around an 8-60 bb average (e^x in fixed point), stacks in
hundredths of a big blind, payouts as integer weights.

- int-v1 (mixes 1-2): one of the 44 flop classes of realization by weight; class ranges (169 weights).
- int-v2 (mixes 3-4, record v1): one of all 1,755 canonical flops by its count (4, 12 or 24 of the 22,100 flops),
  dealt under one of the 24 suit permutations (`board`, `canonical`, `suit_perm`); per-combo ranges (1,326): each
  combo its class's weight, and in `combo_noise_permille` of the spots (500) a suit-dependent noise on top: per
  player each suit an offset of +-`suit_offset_permille` (15 %), a combo takes both its suits', plus +-10 % per
  combo. Exact combos matter on a board (flush draws, blockers), so the nets see ranges that are not class-flat.

Every spot carries its provenance (`width_bp`, `cap_bp`, class noise count, combo noise and the suit offsets, the
flop's weight and the list's total, the tournament kind): how it was drawn, for reweighting and coverage audits.

## The int-v3 draw and record v2 (mixes 6-8, proposed)

Design and the owner's decisions of 2026-12-23: `icm_data_design.md` (branch `theta-fleet-schedule`). Code:
`crates/theta-api/src/datagen/draw_v3.rs`; tests `crates/theta-api/tests/datagen_v3.rs`; coverage of 100,000 draws:
`results/datagen_draw_v3_2026-12-23/`. int-v3 takes int-v2's flop, ranges and SPR unchanged (same code, mix seed) and
draws the tournament around the spot from a second integer stream, so a spot's cards do not depend on it.

- **Stage and share of the field left**: nine stages (early 15, middle 12, approaching the money 10, bubble 10, just in the
  money 12, deep 12, 3-2 tables 12, final table 14, heads-up 3 %; draft starting shares), players left log-uniform inside
  a stage; field 1,000 or 2,000, 12.5 % or 15 % paid, min cash about 2 buy-ins. Stage boundaries follow the places paid
  (`stage_range`).
- **Live / online** half and half: live BB ante 1 bb; online every player antes, a share of the big blind by stage from
  `antes/online_antes.json` (**placeholder**: the owner's hand-history medians, to be replaced by ACR structure sheets).
- **Table**: format (live 9/8/6-max 50/30/20, online 5/55/40) and seats taken (full 60 / one empty 20 / two or more empty
  20 live; 50/25/25 online; down to 5 seated, 6-max 4); final tables and heads-up keep their format and seat everyone left.
- **Ladders**: `ladders/ladders.json`, one source per ladder and a `placeholder` flag; today theta-payout's standard fitted
  ladder per field and share paid (**placeholder**). Real ladders are new rows, no code change; a changed data file is a new
  mix (the recipe pins the sha256 of `ladders.json`, `online_antes.json` and `field_stacks/field_stacks.json`).
- **Stacks of the others**: quantiles by stage from `field_stacks/field_stacks.json` (the owner's online hands); int-v2's
  log-normal where a stage's data is thin (fewer than 5 tournaments or 100 hands; recorded per spot in `stack_source`). The
  two in the pot keep int-v2's rule: pot 10 bb of dead money, SPR x 10 bb behind, one covers the other by 1 + 2 u1 u2.
- **Recipes**: `icm` (mix 6), `chip` (mix 7: the same stage draw valued in chips, no ladder), `invented` (mix 8: chip
  leaders, micro stacks, everyone short or deep, wide spreads, flat / top-heavy / satellite-like / small-bubble / winner-take-all
  ladders, unusual antes, 3- to 9-handed). Bounties: record fields only (`bounty_kind` "none", empty `bounties_centi`).
- **ICM model** (`context.icm_model`): `malmuth-harville` when the table is the whole field left (final tables, heads-up,
  invented spots), `mtt-icm` otherwise (large fields): the spot also draws the stacks at the other tables, from the same
  stage shape as the table's, and the solve values the whole field left (`theta_payout::mtt_de`: DE-ICM above 10 players,
  exact up to 10). `payoff.stacks_bb` lists every player left, the table's first (`context.table_centi`), so a record can be
  solved again on its own; `Inputs::check` refuses a list that is shorter than `players_left` or differs from the table.
- **Record v2**: `schema` 2, `inputs.format` `theta-flop-spot-v2`, and `inputs.context` (stage, share left, players left,
  field size, places paid, venue, ante type and size, max seats, seats taken, ladder id / source / placeholder, ICM model,
  recipe version, stack source, every seated stack, places to the next pay jump, covering, bounty kind and bounties).
  Records of mixes 1-4 stay schema 1 and read as before; the validator takes both and checks the context
  (`SpotV3::check`), the redraw and the schema against the mix's `record_schema`.

## What kind of data (tags)

Every mix carries required `tags` in its recipe (frozen with it): `net` (flop-leaf), `pot_players` (2 or 3: who sees
the flop, whatever the table size), `table_size` (seats dealt preflop, or any), `payoff` (chip, icm, fgs,
value-curve) with `payoff_detail`, `players_left` and `others_stacks` (icm / fgs; null for chip), `game` (mtt, cash,
any; hu only for heads-up matches, table_size 2), `ante`, `blinds` (sizes, dead small blind, straddles, other dead
money, or "not modelled" when the flop pot is drawn directly), `spr`, `tree`, `solver`, `device_policy` (starts with
cpu, gpu or mixed; the worker refuses another device), `accuracy_target_pct`, `label_schema`. Loading refuses tags
that contradict the recipe. They are a summary for sorting and refusing, never solver input; every record, status
file and shard header copies them, and the dataset folders are named by them. `validate --net flop-leaf/2p/chip`
(and `Expect::net` in code) refuses records and shards of another net, pot size or payoff (`wrong_net`);
leafnet_train and leafnet3_train refuse input lines of another kind
(`theta_preflop::realize::leafnet::refuse_other_kinds`; leafnet_train's LEAFNET_NET=chip|icm|tour).

When mixes with realistic ranges (drawn from preflop solves) are added, their draw includes dead-small-blind
preflop solves, so the pot sizes and range shapes those produce are covered; `inputs.blinds` records it per spot.

## Records (record v1; RECORD_V1_SPEC.md)

One JSON line (src/datagen/record.rs): `schema` 1, `mix`, `mix_sha256`, `n`, `block`, `slot`, `of`, `tags`,
`inputs`, `outputs` (or `error`), `code` (`version`, `git`), `device` (cpu or gpu: what solved it), `precision`,
`gpu_refused` (the GPU's reason when it left a spot to the CPU), `gpu_sums` and `gpu_kernel` (GPU solves: f32 or
split sums, and the kernel, so GPU labels can be found later), `machine` (a class, never a host name), `started`,
`finished`, `source` (imports), `extras`. Unknown fields are refused.

`inputs` (src/datagen/inputs.rs, format theta-flop-spot-v1) is the source of truth: a record is solved again from
it alone, without the generator, the seed or mixes.json (`solve::solve_inputs`; the re-solve check does exactly
this, and a test makes records with the real solver and matches their outputs from `inputs` alone). Per-player
lists are in action order (`order`, 2 or 3 players). It holds `board` as dealt, `canonical_board`, `suit_perm`,
`behind_bb`, `pot_bb`, `dead_bb`, `ante`, `blinds`, `range_format` + `ranges` (base64 u16 in 1/10,000: class169
only for class-drawn mixes, else combo1326), `floor` and `solver_ranges` (the 1,326 f32 weights the solver read),
`tree` (menu name, sizes per street, raises, donks, all-in, cap, all-in threshold, chip unit), `solver` (algorithm,
target, iteration and retry caps, check interval), `payoff` (chip; icm with the prize `ladder`, `players_left`,
every `stacks_bb`, `bounties`, and per player `lose` / `swing`, the solver's map of $ to chips), `rake`, `draw` (the
draw's version and provenance). Derived numbers (ICM equities, risk premiums, EQR) are not stored.

`outputs` (src/datagen/solve.rs) are the raw per-combo values, f32 base64, one per combo the board does not block
in the theta-cards-v1 order (1,176 on a flop), per player: `ev`, `checkdown`, `br` (best response against the
other's strategy; br - ev is the error bar), `snap` (EV at the check nearest half the iterations), `chip_ev` (ICM
spots); range totals and the player's exploitability; `root` (out of position's first decision and in position's
reply to each action: u16 strategies and EV per action, in the units of `ev`); `exploitability_pct`, the check `curve`,
`iterations`, `converged`, `retried`, `seconds`, peak memory, tree bytes. Values are chips; under ICM chips of a
pot-sized swing ($ = v * swing / pot + lose), and `exploitability_pct`, which the solve stops on, is the larger of the two
players' gains, each as a share of its own swing (for chips the mean of the two). A failed solve is kept with `error`, an unconverged one with
`converged: false`: never dropped, so the data is not biased towards easy spots. Imports carry `level: class` (169
per player, `ev` and `checkdown` only).

The validator (`theta datagen validate`, and the worker before writing and before upload) refuses: schema errors;
a wrong mix (unknown, recipe differs, not the mix expected, an import without its source); tags that are not the
mix's (`wrong_tags`); another net (`wrong_net`, when one is expected); reserved numbers; the wrong block or slot;
inputs that do not redraw (`redraw_mismatch`: ranges, floored ranges, board, payoff and provenance included; only the last
digits of `lose` and `swing` may differ, since a large field's come from exponentials that machines round differently); a
lossy range format; non-finite values (`nan_label`); a converged claim above the target (`above_target`); broken
invariants (`invariant`: br at least ev, ev in [-behind, pot + behind], check-down in [0, pot], range EVs summing to
the pot within the exploitability and check-downs to the pot for chips, ICM values inside the prize pool, root
strategies summing to one); duplicates. A shard is refused as a whole when its header is missing (`schema`), lacks
the label schema, names another kind or mix than its folder (`wrong_tags`), other numbers than its name
(`wrong_block`), or (imports) not the source's licence attribution. Legacy lines (no `schema`) read as mix 0 with
the NaN, reserved and net checks only.

Every shard header carries `label_schema`: array names, units, dtypes, the combo and class orders.

## Dataset layout

    data/NET/Pp/PAYOFF/mix-M/block-B/slot-K/ofS-FIRST-LAST-COUNT.jsonl.zst   shards (zstd 9, ~400 MB of JSON lines)
    status/M-B-K.json                       one per worker: tags, state, rate, done, skips by reason, errors, heartbeat
    control/STOP, control/STOP-B-K          the owner's remote stop
    README.md                               dataset_card.md (its table: snake scripts/datagen/dataset_card.sn)

e.g. `data/flop-leaf/2p/icm/mix-2/block-1/slot-0/of4-0016777216-0016800000-5701.jsonl.zst`. Each shard starts with
a header in a zstd skippable frame (kind, tags, mix and sha256, block, slot, numbers): standard zstd readers skip
it, so the records read as plain JSON lines anywhere. A shard covers every number of slot K of S from FIRST to LAST
(reserved numbers have no record), so a worker knows what is done from the names alone. A block keeps one S: a
worker with another `--of` is refused (it would make the same numbers again); to change S, use a new block.

## Worker

    theta datagen worker --mix M --block B --slot K --of S --work DIR --machine CLASS [--device cpu|gpu] (--hub | --dry-run DIR)

Start: lists the block's shards (refuses a different S), drops waiting shards the dataset already has and uploads
the others, trims the partial shard (half-written last line, records already uploaded) and continues after the last
number done. Loop: STOP check (local each spot; the dataset every `--control-minutes`), the number, skip reserved,
draw, solve, record, own validation, append; close and upload the shard at `--shard-mb` / `--shard-minutes`;
status file every two minutes, uploaded with each shard and at least every `--status-upload-minutes`. End (STOP,
limit, block done): close and upload the partial shard and the status. A failed upload keeps the shard in
`ready/` for the next run. A lock file stops two processes on one slot folder.

## Uploads and secrets

The token: HF_TOKEN in the environment only (on Runpod a Runpod Secret, set by `runpod.sh --hf-secret NAME` as the
pod env placeholder `{{ RUNPOD_SECRET_NAME }}`; on the Mac read into HF_TOKEN by the command that needs it). Never
printed, logged, written, in argv or in a URL: requests go through `curl -q --config -` with the whole request on
standard input, the Authorization header only for HF_ENDPOINT itself (never the storage URLs of LFS), errors
redacted. The upload is the Hub's HTTP API: preupload (LFS or regular), the Git LFS batch (basic or multipart),
verify, then one commit per shard with the status file. Tested against a local mock (crates/theta-api/tests/
datagen.rs); no real upload has run yet.

`theta datagen check-secret [--write]` and `scripts/gpu-cloud/datagen_pod.sh --check-secret` print PASS / FAIL lines:
the token is set, expanded and starts with `hf_`; whoami-v2's account and the token's scoped repos; a read of the
file list; optionally the preupload step of a commit (nothing committed).

## Fleet page (Hugging Face static Space kkhuong/theta-fleet)

`space/` is the Space: README.md (metadata: `sdk: static`, `hf_oauth: true`, scope `read-repos`, 60-minute tokens),
index.html, app.js (the page), fleet.js (reading, sign-in, the numbers; shared with the tests), style.css,
config.json (dataset, endpoint, `checks_url`, stale minutes). `scripts/datagen/deploy_space.sh` copies it with
mixes.json and commits it to kkhuong/theta-fleet (prints the plan unless `--yes`; the target is hard-coded because the
token is account-wide; token from HF_SPACE_TOKEN or ~/.hf/theta-fleet-token; refuses to run in a pod or CI).

The page reads `status/*.json` from the dataset: directly when it is public; when it is private it shows "Sign in with
Hugging Face" (OAuth with PKCE, the client id from the static Space's `window.huggingface.variables`), keeps the
short-lived token in session storage only, and sends it only to huggingface.co. It shows progress per mix (from the
status files: numbers covered), rate and ETA per mix and per block and slot, stale workers (no heartbeat for 30
minutes), skip rates (by reason) and upload error rates, and the re-solve check. Read-only: no buttons that act;
STOP stays a Mac command. Relative links only. Inside the hf.co page (an iframe) the sign-in opens in a new tab;
on the Space's own host (`*.hf.space`) it stays in the tab.

## Re-solve check (1 %)

`theta datagen resolve-check` lists the shards the previous result has not checked (at most `--max-shards`),
validates every record (refusals counted by reason), re-solves the records whose SHA-256 of `mix:n` falls in the
first `--percent` (1 %) on `--device` (cpu, gpu, or other: the device that did not make the record), and counts a
disagreement when, for either player, the range-weighted mean |ev difference| exceeds the two solves' error bars
(mean br - ev of each) plus `--tolerance` (% of the pot), scaled by the recorded device and kernel (x2 for GPU f32
sums, x1.5 for split sums: `check::tolerance_for`); it keeps the five largest. The result is cumulative.
`.github/workflows/fleet-resolve.yml` (no schedule until enabled; secret HF_TOKEN_READ) runs it and force-pushes
latest.json to the branch fleet-checks, which the page reads.

## Pre-flight gate and device rules

`theta datagen preflight` reads `preflight.json`: every known label-corrupting issue, each `auto` (passes when its
commits are in this checkout's history), or open until set to passed with evidence; plus self-checks of the build.
A worker refuses an open mix while it fails, and no mix may open before it passes (a test checks). Device rules:
a spot the GPU refuses is solved on the CPU and recorded so, never skipped; status files count records per region
(SPR bucket / pot players / range size / payoff) and device (`device_by_region`, shown on the fleet page); every
mix fixes its device policy; a mixed mix must pass CPU-vs-GPU agreement per region; GPU pods run `theta datagen
gpu-check` at start and stop when the GPU is not usable (scripts/gpu-cloud/datagen_pod.sh); the re-solve tolerance
depends on device and kernel. Until theta-gpu-df's split sums pass their acceptance test, data solves are CPU only
(`--device gpu` is refused).

## datagen-ci

The job `datagen-ci` in `.github/workflows/ci.yml` runs on pushes to main and the nightly of kkhuong/theta only
(never ci/*, gpu/*, kani/* branches, pull requests or forks), when the repository variable DATAGEN_CI is 1. It uses
the GitHub Environment `datagen` (deployments from main only) whose secret HF_TOKEN_WRITE becomes HF_TOKEN in the
one step that uploads. `theta datagen ci --run N` solves one spot of the open mix in block 3 (slot N mod 4,096
of 4,096: a slot met again goes on after its uploaded numbers) on the CPU within 15 minutes, uploads it through the worker
(validator, one small shard, a status file), then re-solves one record of another block and compares it within the
error bars; it fails only on a disagreement (or a broken step). No mix open: nothing solved, still a pass. The job
is not required (not in main-report's needs) and has its own concurrency group.

## Imports (GTOpen)

`snake scripts/datagen/import_gtopen.sn --src RAW --out DIR --theta BIN` converts GTOpen's heads-up flop values
(MatthewPDingle/gtopen-leaf-values, CC BY 4.0) into mix 5 (gtopen-hu-import), block 4: class169 ranges,
class-level outputs (ev = value x pot, checkdown = eq x pot), the source's job and index per record, and the
licence attribution in every shard header (`theta datagen shard-header`). Then validate. Nothing is uploaded.

## Parquet and the pilot

`snake scripts/datagen/compact_parquet.sn OUT.parquet SHARDS...` writes training rows (zstd Parquet, per-combo
arrays as FixedSizeList<float32, 1176>, the rest of each record in `record_json`); `--check` reads it back and
rebuilds every record from its row exactly (`snake scripts/datagen/test_compact_parquet.sn`).
`theta datagen pilot-targets --mix M --out F` is pilot step 1 (200 spots at 2 / 0.5 / 0.1 / 0.05 % against a 0.01 %
reference: time, iterations, per-combo drift); `scripts/datagen/pilot_e2e.sh` is step 2 (1,000 spots end to end).
Both are ready and not run; the pilot sets the targets of mixes 3 and 4 before they open.

Tests: `cargo test -p theta-api --test datagen --test datagen_v3`, `node scripts/datagen/test_fleet_space.mjs` (public and private
datasets against a mock with fixture status files, the token only to the hub, PKCE, the Space folder, device
regions), `snake scripts/datagen/test_pod_check.sn`.

## Not done yet

A 3-way flop solver in datagen (the record format has per-player lists; `solvable` refuses 3 players); rake and
bounties in the solve; a portable binary cached by git sha; the Colab notebook; the scheduled 1 % re-solve; trainers
reading fleet records (Parquet is the bridge); GPU data solves (pre-flight gate); GTOpen's 3-way import (optional).
