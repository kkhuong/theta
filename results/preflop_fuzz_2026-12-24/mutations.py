#!/usr/bin/env python3
"""Plant one bug at a time and say whether the quick random tests notice (they must).

    python3 results/preflop_fuzz_2026-12-24/mutations.py WORKTREE [name ...]

WORKTREE: a git worktree of this branch made for this; its files are changed and restored, it has its own build folder.
"""
import re
import subprocess
import sys
import time

P = "crates/theta-preflop/src/"
Q = "crates/theta-payout/src/"
MUTATIONS = [
    ("p1", "the big blind's ante is paid out again in every side pot", P + "betting.rs", "let mut pot = if i == 0 { final_state.dead } else { 0 };", "let mut pot = final_state.dead;"),
    ("p2", "a caller behind a short big blind pays only the short bet", P + "betting.rs", "self.state.max_bet().max(self.setup.big_blind)", "self.state.max_bet()"),
    ("p3", "the smallest re-raise adds one big blind, not the last raise", P + "betting.rs", "next = 2 * act.amount - level;", "next = act.amount + blind;"),
    ("p4", "two bust at once: the smaller stack finishes higher", Q + "equity.rs", "start_stacks[j] > start_stacks[i]", "start_stacks[j] < start_stacks[i]"),
    ("p5", "a dead small blind also with two players left", Q + "equity.rs", "next_skip_sb = bb_busted && order.len() > 2;", "next_skip_sb = bb_busted;"),
    ("p6", "progressive bounty: the winner's own bounty grows by the share paid out", Q + "bounty.rs", "bounties[loser] * (1.0 - factor)", "bounties[loser] * factor"),
    ("p7", "a three-way showdown reads the third player's table in another seat order", P + "nash.rs", "(0, 1, Order::P312)]", "(0, 1, Order::P123)]"),
    ("p8", "a showdown after a third player folded forgets that player's cards", P + "nash.rs", "                    evs.weight = triple.weights(player);\n                    evs.kind = 3;", ""),
    ("p9", "the best response moves nodelocked hands", P + "nash.rs", "                if !d.locked[i] {\n                    if best == usize::MAX || better(", "                if true {\n                    if best == usize::MAX || better("),
    ("p10", "FGS: the next hand never has a dead small blind", P + "fgs.rs", "        setup.skip_sb = skip_sb;\n", "        setup.skip_sb = false;\n        let _ = skip_sb;\n"),
    ("p11", "Monte Carlo: a player level with the best is ranked above", P + "mc.rs", "            if relation > 0 {\n                rank -= 1;", "            if relation >= 0 {\n                rank -= 1;"),
    ("p12", "milestone satellite: a seat won in the hand is still there for the others", Q + "satellite.rs", "        seats -= won;", "        seats -= won.min(k);"),
    ("p13", "tournament ICM of large fields cut off too early", Q + "mtt_de.rs", "const TAIL: f64 = 44.0;", "const TAIL: f64 = 12.0;"),
    ("p14", "ICM of many tables at once: the last prize is lost", Q + "equity.rs", "            if place > places {\n                continue;\n            }\n            let rest = self.rest", "            if place >= places {\n                continue;\n            }\n            let rest = self.rest"),
    ("p15", "FGS: the next hand is played without antes", P + "fgs.rs", "        setup.splash = 0;\n", "        setup.splash = 0;\n        setup.ante = 0;\n"),
]
TEST = "cargo test -p theta-preflop --profile fast-test --test preflop_fuzz -- --nocapture"


def main():
    tree, names = sys.argv[1], sys.argv[2:]
    theta = tree + "/theta"
    for name, what, path, old, new in MUTATIONS:
        if names and name not in names:
            continue
        text = open(f"{theta}/{path}").read()
        if text.count(old) != 1:
            print(f"{name} {what}: the text to change is there {text.count(old)} times", flush=True)
            continue
        open(f"{theta}/{path}", "w").write(text.replace(old, new))
        start = time.time()
        r = subprocess.run(TEST, shell=True, cwd=theta, capture_output=True, text=True)
        out = r.stdout + r.stderr
        failed = sorted(set(re.findall(r"^test (\w+) \.\.\. FAILED", out, re.M)) | set(re.findall(r"^    (random_\w+)$", out, re.M)))
        hands = sum(int(n) for n in re.findall(r"^(\d+) times: ", out, re.M))
        if "could not compile" in out:
            verdict = "DID NOT COMPILE " + out[-600:]
        elif failed:
            verdict = f"CAUGHT by {', '.join(failed)}" + (f" ({hands} hands)" if hands else "")
        else:
            verdict = "NOT CAUGHT"
        print(f"{name} {what}: {verdict} [{time.time() - start:.0f} s]", flush=True)
        subprocess.run(["git", "checkout", "--", path], cwd=theta, check=True)


main()
