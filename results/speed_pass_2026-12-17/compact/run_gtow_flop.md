# Solving the GTO Wizard-exact Ks7d2c flop tree in compact storage

Needs about 14 GB free (theta's estimate 14.05 GB; ~12.5 GB expected from the `--light` calibration). Close other
large programs first and check `memory_pressure` / `sysctl vm.swapusage`.

    node scripts/compare_gtow.js fixtures/gtow/postflop_lib_8max_40bb_btn_bb_Ks7d2c.json --flop --no-river \
        --solve-only --storage compact --accuracy 0.3 --memory-mb 16000 --theta target/release/theta --out OUT

`--solve-only` skips the node reads (each would load the saved tree again); the solve's own result has the root.
Estimated 12.3 s per iteration on 11 threads (more for compact's encoding), about 240-300 iterations to 0.3 %.
Structure: GTOW MTTGeneral 40.125, ChipEV, ante 0.125bb from every player from the stack, BTN 2.3 open, BB call,
pot 6.1bb, 37.7bb behind.
