#!/bin/bash
# theta architecture check (docs/ARCHITECTURE.md, docs/REFACTOR_2026-12.md).
#
#   scripts/check-arch.sh [--strict] [--out FILE]
#
# Prints every place where today's code breaks the target architecture, grouped by rule, as the
# refactor's checklist:
#   1 deps        dependency direction between crates (Cargo.toml, mapped to the TARGET layers)
#   2 dup         a second definition of a foundation concept outside its home crate (cards, card
#                 parsing, range, evaluator, suit isomorphism, card removal / bunching, ICM, bounties,
#                 runtime)
#   3 api-solver  solver state or algorithm modules inside theta-api
#   4 unsafe      `unsafe` outside the allowed modules (ALLOWED below; docs/ARCHITECTURE.md, "Guardrails")
#   5 size        source files over 3,000 lines, except the documented exceptions (SIZE_EXCEPTIONS below)
#   6 compat      an engine or foundation crate reading the process-wide HRC mode (`theta_runtime::compat`'s
#                 hrc / mode / set / name / from_env): HRC mode is an explicit option there (refactor phase 6)
#   7 programs    a program name that disagrees with programs.toml (scripts/rename-programs.sh --check)
#   8 unsafe-gate every `unsafe` site listed in safety/unsafe_sites.toml with its SAFETY note, safe variant,
#                 differential test, Miri / Kani proof or reason and AddressSanitizer coverage, or still on the
#                 burn-down list (safety/burndown.txt, which may only shrink): scripts/check_unsafe.py; and every
#                 Kani harness listed in safety/kani_harnesses.toml with code that exists: scripts/kani_plan.py check
#   9 gpu-wait    a Metal command buffer committed or waited for outside theta-runtime's metal_submit.rs, which reads its
#                 status and error (`waitUntilCompleted` returns for a failed command too)
#  10 windows     what works on macOS and Linux and fails on Windows (scripts/check-windows.sh --rules)
#  11 setup       a postflop spot given its tree, rake, payoffs, bunching or trust outside the one setup (scripts/check-setup.sh,
#                 scripts/setup_places.txt: the places that still do may only get fewer)
#  12 desktop     the desktop app's lock file out of date (scripts/check-desktop-lock.sh)
#  13 file-words  a word of a .theta file looked up by text outside the module that knows it (scripts/check-file-words.sh,
#                 scripts/file_words_places.txt: the places that may, with the reason)
#  14 repeats     more values looked up by text, text choices or written-out lists of positions than a crate had
#                 (scripts/check-repeats.sh, scripts/repeats_counts.txt: the counts may only fall)
#  15 copies      a copy of code that is new since origin/main, renamed copies too, or a place that docs/ONE_PLACE.md names and is not
#                 there (scripts/check-copies.mjs). What main has of copies is counted in group 14
# Report mode (default) exits 0. --strict exits 1 when there is any violation: a gate of
# scripts/integrate.sh, scripts/test-affected.sh and CI since refactor phase 6. --out FILE also writes the
# report to FILE.
# Plain bash 3.2 / grep / awk / sed (macOS and Linux); builds nothing (group 12 asks cargo, which needs no network). Group 8 runs scripts/check_unsafe.py with snake
# (python3 where snake is not installed: CI).
set -u
STRICT=0
OUT=""
while [ $# -gt 0 ]; do
  case $1 in
    --strict) STRICT=1 ;;
    --out) OUT=$2; shift ;;
    -h|--help) sed -n '2,37p' "$0"; exit 0 ;;
    *) echo "unknown argument $1" >&2; exit 2 ;;
  esac
  shift
done
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT" || exit 2
REPORT=$(mktemp "${TMPDIR:-/tmp}/check_arch.XXXXXX")
trap 'rm -f "$REPORT"' EXIT
say() { printf '%s\n' "$*" >> "$REPORT"; }

# What a check says, as items of the report ("note:" lines as they are). One that failed without a word has crashed: that is an item too.
ran() {
  local out rc
  out=$("$@" 2>&1); rc=$?
  [ -z "$out" ] || printf '%s\n' "$out" | sed -e '/^note:/s/^/  /' -e t -e 's/^/  [ ] /'
  if [ "$rc" != 0 ] && ! printf '%s\n' "$out" | grep -qv '^note:'; then echo "  [ ] $* did not run (exit $rc)"; fi
}
# The same of a self-test that says ": ok" COUNT times.
self_test() {
  local want=$1 out; shift
  out=$("$@" 2>&1)
  [ "$(printf '%s\n' "$out" | grep -c ': ok$')" = "$want" ] || printf '%s\n' "$out" | grep -v ': ok$' | sed 's/^/  [ ] /' | grep . || echo "  [ ] $*: not every case was run"
}

# Source files of the crates (no tests, examples, benches or build output).
rs_files() {
  find crates/*/src -name '*.rs' -not -path '*/target*' 2>/dev/null | grep -v -e '_tests\.rs$' -e '/tests\.rs$' | sort
}

# ---------------------------------------------------------------------------------------------
# Crate -> target crate and layer. Layers: 0 foundations, 1 engines, 2 compatibility, 3 services,
# 4 interfaces, 5 tools (may use anything below interfaces). Engine "kind" for the same-layer
# rules: pre (theta-preflop), post (theta-postflop); services: study, play.
#
#   today's crate   target             layer  note
#   theta-runtime   theta-runtime      0      foundation (phase 1); uses no other theta crate
#   theta-cards     theta-cards        0      foundation (phase 1); may use theta-runtime only
#   theta-payout    theta-payout       0      foundation (phase 1); may use theta-runtime only
#   theta-preflop   theta-preflop      1      the preflop engine (hand histories moved to theta-history in
#                                             phase 4); it re-exports the foundations under their old paths
#   (theta-realize was merged into theta-preflop as `realize` in phase 2)
#   theta-postflop  theta-postflop     1
#   (theta-multiway became theta-postflop's 3-player mode `multiway` in phase 2)
#   theta-pio       theta-pio          2      was theta-upi (renamed in phase 3; the program is still `theta-upi`)
#   theta-save      theta-save         1      theta's own save of a Monte Carlo hand (the save model, .theta);
#                                             beside the preflop engine, as theta-postflop's own save is in it
#   theta-hrc       theta-hrc          2      HRC's .hrcz / .hrcv saves and settings, conversion to and from
#                                             theta-save, HRC's data files, the port's side of the HRC comparisons
#   theta-script    theta-hrc          2      HRC's tree-building scripts (HRC-exact behaviour)
#   theta-history   theta-history      2      hand histories, tracker rows, the VAULT reader (phase 4)
#   theta-library   theta-study        3      range library, structures, units, exports
#   theta-study     theta-study        3      study services (phase 4)
#   theta-play      theta-play         3      Play vs theta (phase 4); must not use theta-api
#   theta-api       theta-api          4
#   theta-cli       theta-cli          4
#   theta-server    theta-server       4
#   theta-desktop   theta-desktop      4
#   theta-tracker   theta-tracker      4      HRC's tracker import program, on top of theta-api
#   theta-update    theta-update       0*     tool, but a leaf used by the interfaces (no deps)
#   theta-check     theta-check        5      tool
#   theta-data      theta-data         5      tool (builds the preflop tables)
map_crate() { # prints "target layer kind"
  case $1 in
    theta-runtime|theta-cards|theta-payout) echo "$1 0 found" ;;
    theta-preflop) echo "theta-preflop 1 pre" ;;
    theta-postflop) echo "theta-postflop 1 post" ;;
    theta-pio) echo "theta-pio 2 compat" ;;
    theta-save) echo "theta-save 1 pre" ;;
    theta-hrc|theta-script) echo "theta-hrc 2 compat" ;;
    theta-history) echo "theta-history 2 compat" ;;
    theta-library|theta-study) echo "theta-study 3 study" ;;
    theta-play) echo "theta-play 3 play" ;;
    theta-api|theta-cli|theta-server|theta-desktop|theta-tracker) echo "$1 4 iface" ;;
    theta-update) echo "theta-update 0 tool" ;;
    theta-check|theta-data) echo "$1 5 tool" ;;
    *) echo "unknown 9 unknown" ;;
  esac
}

N_DEPS=0 N_DUP=0 N_API=0 N_UNSAFE=0 N_SIZE=0 N_GATE=0
TMPL=$(mktemp "${TMPDIR:-/tmp}/check_arch_l.XXXXXX")
trap 'rm -f "$REPORT" "$TMPL"' EXIT

# ---------------------------------------------------------------------------------------------
say "theta architecture check ($(date +%Y-%m-%d), $(git rev-parse --short HEAD 2>/dev/null || echo no-git))"
say "Rules: docs/ARCHITECTURE.md. Report only unless --strict."
say ""
say "== 1 deps: dependency direction (today's crates mapped to their target layer) =="
: > "$TMPL"
for toml in crates/*/Cargo.toml; do
  from=$(basename "$(dirname "$toml")")
  set -- $(map_crate "$from"); ft=$1 fl=$2 fk=$3
  # Normal, build and target-specific dependencies; not dev-dependencies.
  for to in $(awk '/^\[/{ok = ($0 ~ /dependencies\]$/ && $0 !~ /dev-dependencies/)} ok && /^theta-[a-z-]+ *=/{sub(/ *=.*/, ""); print}' "$toml"); do
    set -- $(map_crate "$to"); tt=$1 tl=$2 tk=$3
    why=""
    if [ "$tl" -gt "$fl" ] && [ "$fk" != tool ]; then
      why="points up (layer $fl -> $tl)"
    elif [ "$fk" = found ] && [ "$tk" = found ] && [ "$to" != theta-runtime ]; then
      why="foundation -> foundation other than theta-runtime ($from -> $to)"
    elif [ "$tl" = "$fl" ] && [ "$ft" != "$tt" ]; then
      case "$fk>$tk" in
        pre\>post|post\>pre) why="engine -> engine ($ft -> $tt; preflop and postflop meet only in theta-study / theta-api)" ;;
        study\>play|play\>study) why="theta-study <-> theta-play" ;;
      esac
    fi
    [ -n "$why" ] && echo "  [ ] $from -> $to: $why" >> "$TMPL"
  done
done
# Structure: today's crates that the target splits or merges.
{
  [ -d crates/theta-preflop/src/history ] && echo "  [ ] theta-preflop mixes layers: the preflop engine and hand histories (theta-history) in one crate"
  [ -d crates/theta-multiway ] && echo "  [ ] theta-multiway is a second postflop engine (own tree, solver, showdown, saves): merge into theta-postflop"
  for t in theta-cards theta-payout theta-runtime theta-preflop theta-pio theta-hrc theta-history theta-study theta-play; do
    [ -d "crates/$t" ] || echo "  [ ] target crate $t does not exist yet"
  done
} >> "$TMPL"
n=$(wc -l < "$TMPL" | tr -d ' ')
N_DEPS=$n
cat "$TMPL" >> "$REPORT"
pio_files=$(grep -rli 'pio' crates/theta-postflop/src --include='*.rs' 2>/dev/null | wc -l | tr -d ' ')
pio_lines=$(grep -rhi 'pio' crates/theta-postflop/src --include='*.rs' 2>/dev/null | wc -l | tr -d ' ')
pio_code=$(grep -rhi 'pio' crates/theta-postflop/src --include='*.rs' 2>/dev/null | grep -cv '^ *//')
say "  (info: theta-postflop mentions Pio in $pio_files files, $pio_lines lines, $pio_code outside comments)"
# Refactor phase 3: the engine's node types hold no Pio fields (they are theta-pio's, beside the tree).
pio_fields=$(awk '/^pub (struct|enum) (ActionNode|ChanceNode|Node) /{on=1} on && /^}/{on=0} on' crates/theta-postflop/src/tree.rs 2>/dev/null |
  grep -cE '^\s*(pub(\([a-z]+\))? )?(pio|marked|dead_branch|v4|v4_large|combo_lock)\s*:')
if [ "$pio_fields" -gt 0 ]; then
  echo "  [ ] theta-postflop's node types hold $pio_fields Pio fields (theta-pio keeps Pio state beside the tree)" >> "$TMPL"
  N_DEPS=$((N_DEPS + 1))
  tail -1 "$TMPL" >> "$REPORT"
fi
say "  count: $N_DEPS"
say ""

# ---------------------------------------------------------------------------------------------
say "== 2 dup: foundation concepts defined outside their one home crate (theta-cards / theta-payout / theta-runtime) =="
# Top-level definitions only (no indentation): methods and test functions are not concepts.
# concept@home crate@regex (extended, on the line)@file-name pattern ("-" for none)
CONCEPTS='card types (Card, CardSet, Board)@theta-cards@^(pub(\([a-z]+\))? )?(struct|type|enum) (Card|CardSet|Board)\b@-
card parsing (parse_card / parse_cards / parse_board)@theta-cards@^(pub(\([a-z]+\))? )?fn (parse_card|parse_cards|parse_board)\b@-
range type (Range)@theta-cards@^(pub(\([a-z]+\))? )?(struct|type|enum) Range\b@-
hand evaluator@theta-cards@^(pub(\([a-z]+\))? )?fn (evaluate|eval|eval5|eval6|eval7|eval_hand|evaluate7|hand_value)\((cards|hand|lanes|set|c|&self, suits):@/eval\.rs$
suit isomorphism@theta-cards@^(pub(\([a-z]+\))? )?fn (suit_iso|iso_profile|canonical_board|canonical_flop|canonical_boards|suit_order)\b@/iso\.rs$
card removal / bunching (the counting)@theta-cards@^(pub(\([a-z]+\))? )?(struct Bunching|fn rho_mask|fn baseline_density|fn baseline_remaining)\b@-
ICM / payoff maths@theta-payout@^(pub(\([a-z]+\))? )?fn (icm|icm_equity|icm_by_place[a-z_]*|icm_many|harville|malmuth[a-z_]*|icm_with_busted)\b@-
bounties@theta-payout@^(pub(\([a-z]+\))? )?(enum Bounty|fn mystery_knockout_value|fn add_bounty_pool)\b@-
runtime (tuning, system info, cache directory)@theta-runtime@^(pub(\([a-z]+\))? )?(struct Knob|fn cache_dir|fn available_memory|fn total_memory|fn threads_for|fn with_override)\b@-'
rs_files > "$TMPL.files"
printf '%s\n' "$CONCEPTS" | while IFS='@' read -r name homec re fre; do
  hits=""
  if [ "$re" != "-" ]; then
    hits=$(xargs grep -nE "$re" < "$TMPL.files" 2>/dev/null | sed 's/:\([0-9]*\):.*/:\1/')
  fi
  if [ "$fre" != "-" ]; then
    f=$(grep -E "$fre" "$TMPL.files" | grep -v -e '^crates/theta-api/' -e '/bin/')
    hits=$(printf '%s\n%s\n' "$hits" "$f" | grep -v '^$')
  fi
  # Pio's suit classes of a postflop board (Pio's profile and combo maps, a compatibility convention) are
  # theta-pio's own `iso` module (refactor phase 6): not a second theta suit isomorphism.
  [ "$name" = "suit isomorphism" ] && hits=$(printf '%s\n' "$hits" | grep -v '^crates/theta-pio/src/iso\.rs\(:\|$\)')
  # The reference solver's ICM is a second copy on purpose: it judges theta-payout's, so it shares no code with it
  # (results/reference_fuzz_2026-12-23). Built for tests and the `reference` feature only.
  [ "$name" = "ICM / payoff maths" ] && hits=$(printf '%s\n' "$hits" | grep -v '^crates/theta-postflop/src/reference/fuzz/model\.rs:')
  home=$(printf '%s\n' "$hits" | grep "^crates/$homec/" | sed 's/:[0-9]*$//' | sort -u | tr '\n' ' ')
  # One item per file, with the definition lines found in it.
  others=$(printf '%s\n' "$hits" | grep -v '^$' | grep -v "^crates/$homec/" | sort -t: -k1,1 -k2,2n |
    awk -F: '{if ($1 != f) {if (f != "") print f (l == "" ? "" : " (line" l ")"); f = $1; l = ""} if ($2 != "") l = l " " $2}
             END {if (f != "") print f (l == "" ? "" : " (line" l ")")}')
  k=$(printf '%s\n' "$others" | grep -c .)
  echo "  $name: home ${home:-(none in $homec)}; $k files elsewhere"
  printf '%s\n' "$others" | grep . | sed 's/^/    [ ] /'
done >> "$REPORT"
N_DUP=$(grep -c '^    \[ \]' "$REPORT")
say "  count: $N_DUP"
say ""

# ---------------------------------------------------------------------------------------------
say "== 3 api-solver: solver state and algorithms inside theta-api (they move to an engine or service) =="
: > "$TMPL"
# (a) Solver state in code: regret / strategy-sum identifiers outside strings and comments.
for f in $(grep -rlE '\b(regrets?|hand_regret|strategy_sums?|ssum|strat_sum)\b' crates/theta-api/src --include='*.rs' | sort); do
  c=$(grep -E '\b(regrets?|hand_regret|strategy_sums?|ssum|strat_sum)\b *(:|=|\[|\.)' "$f" | grep -v -e '^ *//' -e '"' | wc -l | tr -d ' ')
  [ "$c" -gt 0 ] && echo "$f|solver state (regrets / strategy sums), $c lines" >> "$TMPL"
done
# (b) Algorithm modules named by the 2026-12-15 audit (docs/REFACTOR_2026-12.md), while they exist.
# Moved in phase 2: play/matrix.rs (theta-preflop `play_matrix`), nash/rare.rs (theta-preflop `rare`; its JSON in
# nash/detail.rs), preflop_memory.rs (theta-preflop `memory`; the operation in nash/preview.rs), the Monte Carlo part
# of nash/live/mc.rs (theta-preflop `mc::live`; the session, channels, files and JSON stay), the maths of
# postflop/exploit.rs (theta-postflop `exploit`; the operations and JSON stay), and theta-realize (theta-preflop
# `realize`, its flop solve theta-postflop `realize`). Moved in phase 4: play/ (theta-play, with play/exact.rs),
# models/corrections.rs, models/preflop.rs (theta-study `models`; the preflop_trust operation stays in models.rs),
# the fitting of postflop/model.rs (theta-study `models::postflop`; the operation is postflop/as_model.rs).
for spec in \
  "crates/theta-api/src/postflop/model.rs|play-as-model fitting" \
  "crates/theta-api/src/models/preflop.rs|preflop model locks and preflop trust (RNR)" \
  "crates/theta-api/src/models/corrections.rs|raise-correction fitting" \
  "crates/theta-api/src/play/exact.rs|Play's exact street re-solve driver"; do
  f=${spec%%|*}
  [ -f "$f" ] && echo "$f|${spec#*|} ($(wc -l < "$f" | tr -d ' ') lines)" >> "$TMPL"
done
# (c) The moved algorithms must not come back under another name: their defining functions in theta-api.
for spec in \
  "fn fit(|a model fit (theta-study models)" \
  "fn tilt(|raise corrections (theta-study models::corrections)" \
  "lock_player_with|play-as-model locking (theta-study models::postflop)" \
  "struct ExactGame|Play's exact re-solve (theta-play)" \
  "fn range_vs_best_response(|nash's node plots (theta-study plots)" \
  "fn filter_by_edge(|Filter by Edge (theta-study rangeev)"; do
  pat=${spec%%|*}
  for f in $(grep -rlF "$pat" crates/theta-api/src --include='*.rs' 2>/dev/null | sort); do
    echo "$f|${spec#*|}" >> "$TMPL"
  done
done
# (d) Feature logic creeping back (refactor phase 6, API audit): an operation's glue is small, so a theta-api source
# file over API_MAX_LINES lines is feature logic to move to a service, engine or compatibility crate, unless it is
# listed in API_LARGE with its reason (file@reason, one per line).
API_MAX_LINES=1000
API_LARGE='crates/theta-api/src/nash/args.rs@the request types of nash (HRC'"'"'s whole hand setup) and their conversion to engine settings
crates/theta-api/src/nash/montecarlo.rs@the Monte Carlo operation (its options, nodelocks, sampling steps and report); the device decision and the GPU run are in theta-preflop (mc/gpu.rs), 1021 lines on 2026-12-23 of which the GPU wiring is about 25'
for f in $(find crates/theta-api/src -name '*.rs' | grep -v -e '_tests\.rs$' -e '/tests\.rs$' | sort); do
  n=$(wc -l < "$f" | tr -d ' ')
  [ "$n" -gt "$API_MAX_LINES" ] || continue
  printf '%s\n' "$API_LARGE" | grep -q "^$f@" && continue
  echo "$f|$n lines, over $API_MAX_LINES: operation glue is small; move the feature logic to a service, engine or compatibility crate (or list the file in API_LARGE with a reason)" >> "$TMPL"
done
# One line per file.
sort "$TMPL" | awk -F'|' '{if ($1 == last) {line = line "; " $2} else {if (last != "") print line; last = $1; line = "  [ ] " $1 ": " $2}} END {if (last != "") print line}' > "$TMPL.api"
N_API=$(wc -l < "$TMPL.api" | tr -d ' ')
cat "$TMPL.api" >> "$REPORT"
say "  count: $N_API"
say ""

# ---------------------------------------------------------------------------------------------
say "== 4 unsafe: outside the allowed modules (docs/ARCHITECTURE.md, Guardrails) =="
# The only files that may hold `unsafe` (refactor phase 6), each block with a `// SAFETY:` note and the module with
# tests (under Miri where Miri can run them; docs/agents.md section 9):
#   theta-postflop  arena.rs, simd.rs, avx_*.rs, gpu.rs           the solver's memory, SIMD kernels, GPU
#   theta-postflop  gpu_subtree.rs                                    the subtree-major Metal kernel (merged 2026-12-19)
#   theta-postflop  gpu_cubecl.rs                                     the CubeCL prototype (feature gpu-cubecl; 2026-12-20)
#   theta-postflop  sweep.rs                                          the showdown sweep's unchecked reads (measured faster)
#   theta-preflop   native/mapped.rs                                  the preflop tables' file mapping
#   theta-preflop   mc_gpu/metal.rs                                   the Monte Carlo kernel's Metal host (feature gpu, macOS; 2026-12-23)
#   theta-preflop   fgs/gpu/metal.rs                                  FGS's kernel's Metal host (feature gpu, macOS; 2026-12-24)
#   theta-runtime   cubecl_device.rs                                  CubeBuf::arg, the CubeCL buffer's one unsafe call (moved from theta-postflop 2026-12-23)
#   theta-runtime   os.rs                                             OS calls: memory, CPU time, stop signals
#   theta-runtime   scoped.rs                                         a borrowed callback lent to deeper calls
#   theta-pio       os.rs                                             the UPI session's OS calls (memory, cycles, strerror)
#   theta-script    snapshot.rs                                       a position that owns its hand setup (self-reference)
ALLOWED='^crates/theta-postflop/src/(arena|simd|avx_[a-z_]*|gpu|gpu_subtree|gpu_cubecl|gpu_cubecl/tests/mod|sweep)\.rs$|^crates/theta-preflop/src/native/mapped\.rs$|^crates/theta-preflop/src/nash_gpu/metal\.rs$|^crates/theta-preflop/src/(mc_gpu|fgs/gpu)/metal\.rs$|^crates/theta-runtime/src/(os|scoped|cubecl_device)\.rs$|^crates/theta-pio/src/os\.rs$|^crates/theta-script/src/snapshot\.rs$'
: > "$TMPL"
while read -r f; do
  c=$(grep -vE '^\s*//' "$f" | grep -cE '\bunsafe\s*(\{|fn\b|impl\b|extern\b|trait\b|$)|unsafe\(')
  [ "$c" -gt 0 ] || continue
  if printf '%s' "$f" | grep -qE "$ALLOWED"; then
    echo "  (allowed) $f: $c" >> "$TMPL.ok"
  else
    echo "  [ ] $f: $c unsafe" >> "$TMPL"
  fi
done < "$TMPL.files"
N_UNSAFE=$(wc -l < "$TMPL" | tr -d ' ')
cat "$TMPL" >> "$REPORT"
[ -f "$TMPL.ok" ] && cat "$TMPL.ok" >> "$REPORT"
say "  count: $N_UNSAFE"
say ""

# ---------------------------------------------------------------------------------------------
say "== 5 size: source files over 3,000 lines (split where natural, phase 6) =="
# Documented exceptions: file@reason. Each is listed in the report but not counted.
SIZE_EXCEPTIONS='crates/theta-pio/src/session.rs@the Pio command layer (UPI), compatibility code that changes rarely: stays one file (the owner 2026-12-16, docs/REFACTOR_2026-12.md "Phase 6 additions")'
: > "$TMPL"
find crates/*/src -name '*.rs' -not -path '*/target*' | xargs wc -l | awk '$2 != "total" && $1 > 3000 {print $2 " " $1}' | sort -k2 -rn |
  while read -r f n; do
    why=$(printf '%s\n' "$SIZE_EXCEPTIONS" | awk -F'@' -v f="$f" '$1 == f {print $2}')
    if [ -n "$why" ]; then
      echo "  (exception) $f: $n lines; $why" >> "$TMPL.exc"
    else
      echo "  [ ] $f: $n lines" >> "$TMPL"
    fi
  done
N_SIZE=$(wc -l < "$TMPL" | tr -d ' ')
cat "$TMPL" >> "$REPORT"
[ -f "$TMPL.exc" ] && cat "$TMPL.exc" >> "$REPORT"
web=$(find crates/*/web crates/*/src -type f \( -name '*.js' -o -name '*.html' -o -name '*.css' \) -not -path '*/target*' -not -path '*/node_modules/*' 2>/dev/null | xargs wc -l 2>/dev/null | awk '$2 != "total" && $1 > 3000 {print "  [ ] " $2 ": " $1 " lines"}')
if [ -n "$web" ]; then
  printf '%s\n' "$web" >> "$REPORT"
  N_SIZE=$((N_SIZE + $(printf '%s\n' "$web" | wc -l | tr -d ' ')))
else
  say "  (web assets .js / .html / .css: none over 3,000 lines)"
fi
say "  count: $N_SIZE"
say ""

# ---------------------------------------------------------------------------------------------
say "== 6 compat: engines and foundations reading the process-wide HRC mode =="
# HRC mode is an explicit option of the engines (refactor phase 6, results/refactor_phase6_hrc_option_2026-12-17):
# the hand's `HandSetup::compat`, a solver's or table's field, or an argument (`theta_runtime::compat::Compat`). Only
# the edges (programs, server, API, services, compatibility crates, tests and examples) read the process-wide mode
# (`compat::hrc()`, `mode()`, `set()`, `name()`, `from_env()`) and pass it in. theta-runtime's compat.rs defines it.
COMPAT_CRATES='^crates/(theta-runtime|theta-cards|theta-payout|theta-preflop|theta-postflop|theta-save)/src/'
: > "$TMPL"
while read -r f; do
  printf '%s' "$f" | grep -qE "$COMPAT_CRATES" || continue
  [ "$f" = crates/theta-runtime/src/compat.rs ] && continue
  grep -nE '\bcompat::(\{[^}]*)?\b(hrc|mode|set|name|from_env)\b|\bcompat::\*' "$f" | grep -vE '^[0-9]+:\s*//' |
    while IFS= read -r hit; do
      echo "  [ ] $f:${hit%%:*}: reads the process-wide HRC mode (take a Compat from the caller)" >> "$TMPL"
    done
done < "$TMPL.files"
# Setting it is the start of a program's, before its threads: a test beside the code that sets it changes the rules under the tests that run with it
# (until 2026-12-30 three of theta-api's failed so, now and then). Such a test is a program of its own, in tests/.
grep -rnE '\bcompat::set\(|\bset\(Compat::' crates/*/src --include=*.rs | grep -vE '^crates/[a-z-]+/src/(main\.rs|bin/)|^[^:]+:[0-9]+:\s*//' |
  while IFS= read -r hit; do echo "  [ ] ${hit%%:*}: sets the whole process's HRC mode (a program's start or a test in tests/ may)"; done >> "$TMPL"
N_COMPAT=$(wc -l < "$TMPL" | tr -d ' ')
cat "$TMPL" >> "$REPORT"
say "  count: $N_COMPAT"
say ""

# ---------------------------------------------------------------------------------------------
say "== 7 programs: program names that disagree with programs.toml =="
# programs.toml holds the prefix and every program name; scripts/rename-programs.sh --check compares the generated
# constants, the [[bin]] names, the desktop config, the CLI golden command lines and the retired names.
: > "$TMPL"
scripts/rename-programs.sh --check 2>&1 | grep -vE "^program names agree|^[0-9]+ stale program names" | sed "s/^/  [ ] /" >> "$TMPL"
N_PROG=$(wc -l < "$TMPL" | tr -d " ")
cat "$TMPL" >> "$REPORT"
say "  count: $N_PROG"
say ""

say "== 8 unsafe-gate: every unsafe site listed with its proof (safety/unsafe_sites.toml; burn-down safety/burndown.txt) =="
# the owner 2026-12-17 (docs/ROADMAP.md, "Order after the refactor", item 1). The burn-down list may only shrink: it is
# compared with the merge base of HEAD and origin/main (main where there is no origin).
PY=$(for p in snake python3 python; do "$p" -c '' 2> /dev/null && { echo "$p"; break; }; done)
if [ -z "$PY" ]; then
  echo "  [ ] scripts/check_unsafe.py not run: no Python that runs (snake, python3, python)" >> "$REPORT"
  N_GATE=1
else
  GBASE=$(git merge-base HEAD origin/main 2>/dev/null || git merge-base HEAD main 2>/dev/null || echo main)
  gate_out=$("$PY" scripts/check_unsafe.py check --base "$GBASE" 2>&1)
  printf '%s\n' "$gate_out" | sed 's/^unsafe gate:/  unsafe gate:/' >> "$REPORT"
  N_GATE=$(printf '%s\n' "$gate_out" | grep -c '^  \[ \]' || true)
  if ! printf '%s\n' "$gate_out" | grep -q '^unsafe gate:'; then
    N_GATE=$((N_GATE + 1))
  fi
  kani_out=$("$PY" scripts/kani_plan.py check 2>&1)
  printf '%s\n' "$kani_out" | sed 's/^kani plan:/  kani plan:/' >> "$REPORT"
  N_GATE=$((N_GATE + $(printf '%s\n' "$kani_out" | grep -c '^  \[ \]' || true)))
  if ! printf '%s\n' "$kani_out" | grep -q '^kani plan:'; then
    N_GATE=$((N_GATE + 1))
  fi
fi
say "  count: $N_GATE"
say ""

# ---------------------------------------------------------------------------------------------
say "== 9 gpu-wait: Metal command buffers committed or waited for outside theta-runtime's metal_submit.rs (the failure check, 2026-12-21) =="
: > "$TMPL"
grep -rnE 'waitUntilCompleted|waitUntilScheduled|addCompletedHandler|\.commit\(\)|\.commandBuffer(WithUnretainedReferences)?\(\)' crates --include='*.rs' 2>/dev/null |
  grep -v '^crates/theta-runtime/src/metal_submit\.rs:' | grep -vE '^[^:]+:[0-9]+:\s*//' |
  while IFS=: read -r f n _; do
    echo "  [ ] $f:$n: go through theta_runtime::metal_submit (command_buffer, commit, Submitted::wait), so a failed command is an error" >> "$TMPL"
  done
N_WAIT=$(wc -l < "$TMPL" | tr -d ' ')
cat "$TMPL" >> "$REPORT"
say "  count: $N_WAIT"
say ""

# ---------------------------------------------------------------------------------------------
say "== 10 windows: what fails only on Windows (scripts/check-windows.sh; results/windows_kinds_2026-12-24) =="
{ bash scripts/check-windows.sh --self-test | grep -v ': ok$'; bash scripts/check-windows.sh 2> /dev/null
  [ $? -le 1 ] || echo "scripts/check-windows.sh did not run"; } | sed 's/^/  [ ] /' > "$TMPL"
N_WIN=$(wc -l < "$TMPL" | tr -d ' ')
cat "$TMPL" >> "$REPORT"
say "  count: $N_WIN"
say ""

# ---------------------------------------------------------------------------------------------
say "== 11 setup: a postflop spot set up outside the one setup (scripts/check-setup.sh, scripts/setup_places.txt) =="
{ bash scripts/check-setup.sh --self-test | grep -v ': ok$'; bash scripts/check-setup.sh; } | sed 's/^/  [ ] /' > "$TMPL"
N_SETUP=$(wc -l < "$TMPL" | tr -d ' ')
cat "$TMPL" >> "$REPORT"
say "  count: $N_SETUP"
say ""

# ---------------------------------------------------------------------------------------------
say "== 12 desktop: the desktop app's lock file (scripts/check-desktop-lock.sh) =="
bash scripts/check-desktop-lock.sh | sed 's/^/  [ ] /' > "$TMPL"
N_LOCK=$(wc -l < "$TMPL" | tr -d ' ')
cat "$TMPL" >> "$REPORT"
say "  count: $N_LOCK"
say ""

# ---------------------------------------------------------------------------------------------
say "== 13 file-words: a .theta file's words looked up by text (scripts/check-file-words.sh, scripts/file_words_places.txt) =="
{ bash scripts/check-file-words.sh --self-test | grep -v ': ok$'; bash scripts/check-file-words.sh; } | sed 's/^/  [ ] /' > "$TMPL"
N_WORDS=$(wc -l < "$TMPL" | tr -d ' ')
cat "$TMPL" >> "$REPORT"
say "  count: $N_WORDS"
say ""

# ---------------------------------------------------------------------------------------------
say "== 14 repeats: text lookups, text choices and copied lists may only get fewer (scripts/check-repeats.sh, scripts/repeats_counts.txt) =="
{ self_test 4 bash scripts/check-repeats.sh --self-test; ran bash scripts/check-repeats.sh; } > "$TMPL"
N_REPEATS=$(grep -c '^  \[ \]' "$TMPL")
cat "$TMPL" >> "$REPORT"
say "  count: $N_REPEATS"
say ""

# ---------------------------------------------------------------------------------------------
say "== 15 copies: no copied code is new, and docs/ONE_PLACE.md is right (scripts/check-copies.mjs, scripts/copies_kept.txt) =="
{ self_test 1 node scripts/check-copies.mjs --self-test; ran node scripts/check-copies.mjs; } > "$TMPL"
N_COPIES=$(grep -c '^  \[ \]' "$TMPL")
cat "$TMPL" >> "$REPORT"
say "  count: $N_COPIES"
say ""

TOTAL=$((N_DEPS + N_DUP + N_API + N_UNSAFE + N_SIZE + N_COMPAT + N_PROG + N_GATE + N_WAIT + N_WIN + N_SETUP + N_LOCK + N_WORDS + N_REPEATS + N_COPIES))
say "arch violations: $TOTAL (deps $N_DEPS, dup $N_DUP, api-solver $N_API, unsafe $N_UNSAFE, size $N_SIZE, compat $N_COMPAT, programs $N_PROG, unsafe-gate $N_GATE, gpu-wait $N_WAIT, windows $N_WIN, setup $N_SETUP, desktop $N_LOCK, file-words $N_WORDS, repeats $N_REPEATS, copies $N_COPIES)"
rm -f "$TMPL.files" "$TMPL.api" "$TMPL.ok" "$TMPL.exc"

cat "$REPORT"
[ -n "$OUT" ] && { mkdir -p "$(dirname "$OUT")"; cp "$REPORT" "$OUT"; }
if [ "$STRICT" = 1 ] && [ "$TOTAL" -gt 0 ]; then
  exit 1
fi
exit 0
