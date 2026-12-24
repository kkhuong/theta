#!/usr/bin/env python3
"""Plant one bug at a time in a throw-away worktree and say which of the two quick random tests notices (they must).

    python3 results/reference_fuzz_2026-12-23/mutations/run.py WORKTREE [name ...]

WORKTREE: a git worktree of this branch made for this (its files are changed and restored; it has its own build folder).
Each mutation is (name, what, file, old text, new text); m1-m7 are the patches of results/reference_solver_2026-12-23.
g1-g3 (GPU kernels) only when named.
"""
import re
import subprocess
import sys
import time

P = "crates/theta-postflop/src/"
OLD = "results/reference_solver_2026-12-23/mutations/"
MUTATIONS = [
    ("m6", "3-way chance weight (m6's patch no longer applies)", P + "multiway/solver.rs", "board.count_ones() as usize - 2 * ctx.n) as f32", "board.count_ones() as usize - 2 * ctx.n + 1) as f32"),
    ("n1", "donk menu offered after the OOP player's own aggression", P + "tree.rs", "s.last_aggressor_prev == Some(IP)", "s.last_aggressor_prev == Some(OOP)"),
    ("n2", "rake cap ignored", P + "solver.rs", "(base * self.fraction).min(self.cap)", "base * self.fraction"),
    ("n3", "16-bit regrets decoded 0.1 % short", P + "tree.rs", "let dec = self.regret_scale / i16::MAX as f32;", "let dec = self.regret_scale * 0.999 / i16::MAX as f32;"),
    ("n4", "a split bounty goes to one of the winners", P + "multiway/payoff.rs", "busted_by[p] = Some(winners.clone());", "busted_by[p] = Some(vec![winners[0]]);"),
    ("n5", "suit isomorphism kept after a card of the suit was dealt (the bug of 2026-12-21)", P + "tree.rs", "sym[k] && dealt.iter().all(|&c| c & 3 != SUIT_PAIRS[k].0 && c & 3 != SUIT_PAIRS[k].1)", "{ let _ = dealt; sym[k] }"),
    ("n6", "separable bunching: the hand's own combo not added back in the cross terms", P + "bunching.rs", "+ back * 2.0 * kab;", "+ 0.0 * back * kab;"),
    ("n7", "ICM: a busted player gets the last prize instead of the busted players' share", "crates/theta-payout/src/equity.rs", "let share = (m..n).map(prize).sum::<f64>() / (n - m) as f64;", "let share = prize(n - 1);"),
    ("n8", "a nodelock that tells suits apart kept on the reduced tree", P + "symmetry.rs", "if !keeps {", "if false && !keeps {"),
    ("n9", "a multiway save loses its nodelocks", P + "multiway/save.rs", "a.lock = d.lock.map(Box::new);", "a.lock = None;"),
    ("n10", "all-in threshold taken of the pot before the bet", P + "tree.rs", "self.cfg.allin_threshold * (after_pot + (t - s.street_bet[p]))", "self.cfg.allin_threshold * after_pot"),
    ("n11", "3-way rake cap applied per side pot", P + "multiway/payoff.rs", "raked += fee;", "raked += 0 * fee;"),
    ("n12", "the odd chip of a split 3-way pot vanishes", P + "multiway/payoff.rs", "stacks[order[i].player] += pot % ties as i64;", ""),
]

# The GPU kernels (CubeCL), judged by the GPU search: THETA_GPU_TEST=1 and THETA_CUBECL_RUNTIME set by the caller
# (THETA_FUZZ_SEEDS: 40 of each kind unless set).
GPU = [
    ("g1", "heads-up kernel: ties pay 1 % less (the plain f32 path, which software Vulkan runs)", P + "gpu_cubecl/sweep.rs", "m * matched.hi", "m * 0.99f32 * matched.hi"),
    ("g2", "3-way kernel, two hands live: the hand's own combo not added back", P + "gpu_multiway_cubecl.rs", "let nb = radd(Df { hi: bh.hi, lo: bh.lo }, rv(reach[(rk + kh) as usize]), df);", "let nb = radd(Df { hi: bh.hi, lo: bh.lo }, rv(0.0f32 * reach[(rk + kh) as usize]), df);"),
    ("g3", "3-way kernel, three hands live: a combo all three share not added back", P + "gpu_multiway_cubecl.rs", "rmul(rv(rjh), rv(rkh), df), df);\n            set(&mut meh", "rmul(rv(0.0f32 * rjh), rv(rkh), df), df);\n            set(&mut meh"),
]
CPU_TEST = "cargo test -p theta-postflop --profile fast-test --lib reference::tests::fuzzed::random_"
GPU_TEST = "cargo test -p theta-postflop --profile fast-test --features gpu-cubecl,reference --lib reference::fuzz::gpu -- --test-threads 1"


def main():
    tree, names = sys.argv[1], sys.argv[2:]
    theta = tree + "/theta"
    jobs = [(f"m{i}", None) for i in range(1, 8) if i != 6] + [(m[0], m) for m in MUTATIONS + (GPU if names else [])]
    for name, m in jobs:
        if names and name not in names:
            continue
        if m is None:
            patch = subprocess.run(f"ls {OLD}{name}_*.patch", shell=True, cwd=theta, capture_output=True, text=True).stdout.strip()
            what = patch.rsplit("/", 1)[-1]
            if subprocess.run(["git", "apply", "-C1", "--recount", "theta/" + patch], cwd=tree).returncode:
                print(f"{name} {what}: does not apply", flush=True)
                continue
        else:
            _, what, path, old, new = m
            text = open(f"{theta}/{path}").read()
            if text.count(old) != 1:
                print(f"{name} {what}: the text to change is there {text.count(old)} times", flush=True)
                continue
            open(f"{theta}/{path}", "w").write(text.replace(old, new))
        t0 = time.time()
        r = subprocess.run(GPU_TEST if name[0] == "g" else CPU_TEST, shell=True, cwd=theta, capture_output=True, text=True)
        out = r.stdout + r.stderr
        hits = re.findall(r"(heads-up|multiway): (\d+) of (\d+) spots with mismatches", out)
        hits += [(w, n, "the") for w, n in re.findall(r"((?:3-way )?GPU) fuzz: (\d+) mismatches", out)]
        checks = sorted(set(re.findall(r"^ *\[([^\]]+)\]", out, re.M)))[:6]
        if "could not compile" in out:
            verdict = "DID NOT COMPILE"
        elif hits:
            verdict = "CAUGHT: " + ", ".join(f"{n} of {k} {w} spots" for w, n, k in hits) + f" (first by: {', '.join(checks)})"
        else:
            verdict = "NOT CAUGHT" if r.returncode == 0 else "test run failed: " + out[-300:]
        print(f"{name} {what}: {verdict} [{time.time() - t0:.0f} s]", flush=True)
        subprocess.run(["git", "checkout", "--", "."], cwd=tree)


main()
